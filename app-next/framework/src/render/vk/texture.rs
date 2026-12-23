use super::*;
use std::{cell::RefCell, ffi::c_void};

pub const RANGE: vk::ImageSubresourceRange = vk::ImageSubresourceRange {
    aspect_mask: vk::ImageAspectFlags::COLOR,
    base_mip_level: 0,
    level_count: 1,
    base_array_layer: 0,
    layer_count: 1,
};
pub struct Staging {
    gpu: Rc<Gpu>,
    pub buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    pub extent: vk::Extent3D,
}
impl Drop for Staging {
    fn drop(&mut self) {
        unsafe {
            let d = &self.gpu.dev;
            d.destroy_buffer(self.buffer, None);
            d.free_memory(self.memory, None);
        }
    }
}
impl Staging {
    unsafe fn new(gpu: Rc<Gpu>, extent: vk::Extent3D, bytes: *const c_void) -> Result<Self> {
        let size = extent.width as u64 * extent.height as u64 * 4;
        let mut s = Self {
            gpu,
            extent,
            buffer: Default::default(),
            memory: Default::default(),
        };
        let d = &s.gpu.dev;
        s.buffer = d.create_buffer(
            &vk::BufferCreateInfo::default()
                .size(size)
                .usage(vk::BufferUsageFlags::TRANSFER_SRC),
            None,
        )?;
        let req = d.get_buffer_memory_requirements(s.buffer);
        let ty = s.gpu.memory_type(
            req.memory_type_bits,
            vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
        )?;
        s.memory = d.allocate_memory(
            &vk::MemoryAllocateInfo::default()
                .allocation_size(req.size)
                .memory_type_index(ty),
            None,
        )?;
        d.bind_buffer_memory(s.buffer, s.memory, 0)?;
        let data = d.map_memory(s.memory, 0, size, vk::MemoryMapFlags::empty())?;
        std::ptr::copy_nonoverlapping(bytes.cast::<u8>(), data.cast(), size as usize);
        d.unmap_memory(s.memory);
        Ok(s)
    }
}
pub struct Texture {
    pub pipe: Rc<Pipeline>,
    pub image: vk::Image,
    memory: vk::DeviceMemory,
    view: vk::ImageView,
    pub set: vk::DescriptorSet,
    pub upload: RefCell<Option<Staging>>,
    pub extent: [f32; 2],
    pub crop: [f32; 4],
    pub rotation: f32,
    #[cfg(feature = "media-codec")]
    pub video: Option<crate::media::reader::Image>,
    #[cfg(feature = "media-codec")]
    pub acquire: std::cell::Cell<vk::Semaphore>,
}
impl Drop for Texture {
    fn drop(&mut self) {
        unsafe {
            let g = &self.pipe.gpu;
            if self.set != vk::DescriptorSet::null() {
                let _ = g.dev.free_descriptor_sets(g.pool, &[self.set]);
            }
            #[cfg(feature = "media-codec")]
            g.dev.destroy_semaphore(self.acquire.get(), None);
            g.dev.destroy_image_view(self.view, None);
            g.dev.destroy_image(self.image, None);
            g.dev.free_memory(self.memory, None);
        }
    }
}
impl Texture {
    fn empty(pipe: Rc<Pipeline>, w: u32, h: u32) -> Self {
        Self {
            pipe,
            image: Default::default(),
            memory: Default::default(),
            view: Default::default(),
            set: Default::default(),
            extent: [w as f32, h as f32],
            crop: [0., 0., 1., 1.],
            rotation: 0.,
            upload: Default::default(),
            #[cfg(feature = "media-codec")]
            video: None,
            #[cfg(feature = "media-codec")]
            acquire: Default::default(),
        }
    }
    unsafe fn finish(mut self, format: vk::Format) -> Result<Rc<Self>> {
        let g = &self.pipe.gpu;
        let d = &g.dev;
        d.bind_image_memory(self.image, self.memory, 0)?;
        let mut conversion =
            vk::SamplerYcbcrConversionInfo::default().conversion(self.pipe.conversion);
        let mut view = vk::ImageViewCreateInfo::default()
            .image(self.image)
            .view_type(vk::ImageViewType::TYPE_2D)
            .format(format)
            .subresource_range(RANGE);
        if self.pipe.conversion != vk::SamplerYcbcrConversion::null() {
            view = view.push_next(&mut conversion)
        }
        self.view = d.create_image_view(&view, None)?;
        self.set = d.allocate_descriptor_sets(
            &vk::DescriptorSetAllocateInfo::default()
                .descriptor_pool(g.pool)
                .set_layouts(&[self.pipe.sets]),
        )?[0];
        let images = [vk::DescriptorImageInfo::default()
            .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
            .image_view(self.view)];
        d.update_descriptor_sets(
            &[vk::WriteDescriptorSet::default()
                .dst_set(self.set)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .image_info(&images)],
            &[],
        );
        Ok(Rc::new(self))
    }
    pub unsafe fn pixels(
        pipe: Rc<Pipeline>,
        w: u32,
        h: u32,
        data: *const c_void,
    ) -> Result<Rc<Self>> {
        let mut t = Self::empty(pipe, w, h);
        let g = &t.pipe.gpu;
        let extent = vk::Extent3D {
            width: w,
            height: h,
            depth: 1,
        };
        let format = vk::Format::R8G8B8A8_UNORM;
        t.image = g.dev.create_image(
            &image_info(extent)
                .format(format)
                .usage(vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST),
            None,
        )?;
        let req = g.dev.get_image_memory_requirements(t.image);
        let ty = g.memory_type(req.memory_type_bits, vk::MemoryPropertyFlags::DEVICE_LOCAL)?;
        t.memory = g.dev.allocate_memory(
            &vk::MemoryAllocateInfo::default()
                .memory_type_index(ty)
                .allocation_size(req.size),
            None,
        )?;
        *t.upload.get_mut() = Some(Staging::new(g.clone(), extent, data)?);
        t.finish(format)
    }
}
fn image_info(extent: vk::Extent3D) -> vk::ImageCreateInfo<'static> {
    vk::ImageCreateInfo::default()
        .image_type(vk::ImageType::TYPE_2D)
        .extent(extent)
        .array_layers(1)
        .mip_levels(1)
        .samples(vk::SampleCountFlags::TYPE_1)
        .tiling(vk::ImageTiling::OPTIMAL)
        .usage(vk::ImageUsageFlags::SAMPLED)
}

#[cfg(feature = "media-codec")]
impl Device {
    pub unsafe fn import(&self, mut frame: crate::media::reader::Image) -> Result<Rc<Texture>> {
        use std::os::fd::AsRawFd;
        let g = &self.gpu;
        let mut format = vk::AndroidHardwareBufferFormatPropertiesANDROID::default();
        let mut properties =
            vk::AndroidHardwareBufferPropertiesANDROID::default().push_next(&mut format);
        let buffer = frame.buffer.cast::<vk::AHardwareBuffer>();
        g.ahb
            .get_android_hardware_buffer_properties(buffer, &mut properties)?;
        let (size, bits) = (properties.allocation_size, properties.memory_type_bits);
        if format.external_format == 0 || frame.desc.layers != 1 {
            return Err(vk::Result::ERROR_FORMAT_NOT_SUPPORTED);
        }
        let key = (
            format.external_format,
            format.suggested_ycbcr_model.as_raw(),
            format.suggested_ycbcr_range.as_raw(),
        );
        let mut pipes = self.video_pipes.borrow_mut();
        if let std::collections::hash_map::Entry::Vacant(v) = pipes.entry(key) {
            v.insert(Pipeline::new(g.clone(), Some(&format))?);
            crate::android::log(&format!(
                "Vulkan AHB {}x{} format={} model={} range={}",
                frame.desc.width, frame.desc.height, key.0, key.1, key.2
            ));
        }
        let (w, h) = (frame.desc.width, frame.desc.height);
        let mut t = Texture::empty(pipes[&key].clone(), w, h);
        let c = &frame.crop;
        let cw = (c.right - c.left) as f32;
        let ch = (c.bottom - c.top) as f32;
        if cw > 0. && ch > 0. {
            t.crop = [
                c.left as f32 / w as f32,
                c.top as f32 / h as f32,
                cw / w as f32,
                ch / h as f32,
            ];
            t.extent = [cw, ch];
        }
        t.rotation = frame.rotation.rem_euclid(360) as f32 / 90.;
        if frame.rotation % 180 != 0 {
            t.extent.swap(0, 1);
        }
        let mut external = vk::ExternalFormatANDROID::default().external_format(key.0);
        let mut handle = vk::ExternalMemoryImageCreateInfo::default()
            .handle_types(vk::ExternalMemoryHandleTypeFlags::ANDROID_HARDWARE_BUFFER_ANDROID);
        let info = image_info(vk::Extent3D {
            width: w,
            height: h,
            depth: 1,
        })
        .format(vk::Format::UNDEFINED)
        .push_next(&mut external)
        .push_next(&mut handle);
        t.image = g.dev.create_image(&info, None)?;
        let mut imported = vk::ImportAndroidHardwareBufferInfoANDROID::default().buffer(buffer);
        let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(t.image);
        let ty = g.memory_type(bits, vk::MemoryPropertyFlags::empty())?;
        let allocate = vk::MemoryAllocateInfo::default()
            .allocation_size(size)
            .memory_type_index(ty)
            .push_next(&mut dedicated)
            .push_next(&mut imported);
        t.memory = g.dev.allocate_memory(&allocate, None)?;
        if let Some(fd) = frame.fd.take() {
            let sem = g.dev.create_semaphore(&Default::default(), None)?;
            t.acquire.set(sem);
            g.sync.import_semaphore_fd(
                &vk::ImportSemaphoreFdInfoKHR::default()
                    .semaphore(sem)
                    .flags(vk::SemaphoreImportFlags::TEMPORARY)
                    .handle_type(vk::ExternalSemaphoreHandleTypeFlags::SYNC_FD)
                    .fd(fd.as_raw_fd()),
            )?;
            std::mem::forget(fd); // ownership transferred by a successful import
        }
        t.video = Some(frame);
        t.finish(vk::Format::UNDEFINED)
    }
}
