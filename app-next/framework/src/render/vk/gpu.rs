use super::*;
use ash::{khr, Entry};
use std::ffi::CStr;

pub struct Surface {
    _entry: Entry,
    pub instance: ash::Instance,
    pub api: khr::surface::Instance,
    pub raw: vk::SurfaceKHR,
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            self.api.destroy_surface(self.raw, None);
            self.instance.destroy_instance(None)
        }
    }
}

pub struct Gpu {
    pub surface: Surface,
    pub physical: vk::PhysicalDevice,
    pub dev: ash::Device,
    pub swap: khr::swapchain::Device,
    pub queue: vk::Queue,
    #[cfg(feature = "media-codec")]
    pub family: u32,
    pub pass: vk::RenderPass,
    pub pool: vk::DescriptorPool,
    pub commands: vk::CommandPool,
    pub format: vk::SurfaceFormatKHR,
    memory: vk::PhysicalDeviceMemoryProperties,
    #[cfg(feature = "media-codec")]
    pub ahb: ash::android::external_memory_android_hardware_buffer::Device,
    #[cfg(feature = "media-codec")]
    pub sync: khr::external_semaphore_fd::Device,
}
impl Gpu {
    pub unsafe fn open(window: *mut ndk_sys::ANativeWindow) -> Result<Rc<Self>> {
        let entry = Entry::load().map_err(|_| vk::Result::ERROR_INCOMPATIBLE_DRIVER)?;
        if entry.try_enumerate_instance_version()?.unwrap_or(0) < vk::API_VERSION_1_1 {
            return Err(vk::Result::ERROR_INCOMPATIBLE_DRIVER);
        }
        let names = [
            khr::surface::NAME.as_ptr(),
            khr::android_surface::NAME.as_ptr(),
        ];
        let app = vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_1);
        let instance = entry.create_instance(
            &vk::InstanceCreateInfo::default()
                .application_info(&app)
                .enabled_extension_names(&names),
            None,
        )?;
        let api = khr::surface::Instance::new(&entry, &instance);
        let android = khr::android_surface::Instance::new(&entry, &instance);
        let mut surface = Surface {
            _entry: entry,
            instance,
            api,
            raw: vk::SurfaceKHR::null(),
        };
        surface.raw = android.create_android_surface(
            &vk::AndroidSurfaceCreateInfoKHR::default().window(window.cast()),
            None,
        )?;
        let ins = &surface.instance;
        let required = [
            khr::swapchain::NAME,
            #[cfg(feature = "media-codec")]
            ash::android::external_memory_android_hardware_buffer::NAME,
            #[cfg(feature = "media-codec")]
            ash::ext::queue_family_foreign::NAME,
            #[cfg(feature = "media-codec")]
            khr::external_semaphore_fd::NAME,
        ];
        let mut chosen = None;
        for physical in ins.enumerate_physical_devices()? {
            let props = ins.get_physical_device_properties(physical);
            if props.api_version < vk::API_VERSION_1_1 {
                continue;
            }
            let ext = ins.enumerate_device_extension_properties(physical)?;
            if !required.iter().all(|name| {
                ext.iter()
                    .any(|e| CStr::from_ptr(e.extension_name.as_ptr()) == *name)
            }) {
                continue;
            }
            #[cfg(feature = "media-codec")]
            {
                let mut flags = vk::PhysicalDeviceSamplerYcbcrConversionFeatures::default();
                ins.get_physical_device_features2(
                    physical,
                    &mut vk::PhysicalDeviceFeatures2::default().push_next(&mut flags),
                );
                let mut props = vk::ExternalSemaphoreProperties::default();
                ins.get_physical_device_external_semaphore_properties(
                    physical,
                    &vk::PhysicalDeviceExternalSemaphoreInfo::default()
                        .handle_type(vk::ExternalSemaphoreHandleTypeFlags::SYNC_FD),
                    &mut props,
                );
                if flags.sampler_ycbcr_conversion == 0
                    || !props
                        .external_semaphore_features
                        .contains(vk::ExternalSemaphoreFeatureFlags::IMPORTABLE)
                    || !crate::media::reader::available()
                {
                    continue;
                }
            }
            if let Some(family) = ins
                .get_physical_device_queue_family_properties(physical)
                .iter()
                .enumerate()
                .position(|(i, q)| {
                    q.queue_flags.contains(vk::QueueFlags::GRAPHICS)
                        && surface
                            .api
                            .get_physical_device_surface_support(physical, i as u32, surface.raw)
                            .unwrap_or(false)
                })
            {
                chosen = Some((physical, family as u32));
                break;
            }
        }
        let (physical, family) = chosen.ok_or(vk::Result::ERROR_FEATURE_NOT_PRESENT)?;
        let format = surface
            .api
            .get_physical_device_surface_formats(physical, surface.raw)?
            .into_iter()
            .find(|f| {
                matches!(
                    f.format,
                    vk::Format::R8G8B8A8_UNORM | vk::Format::B8G8R8A8_UNORM
                ) && f.color_space == vk::ColorSpaceKHR::SRGB_NONLINEAR
            })
            .ok_or(vk::Result::ERROR_FORMAT_NOT_SUPPORTED)?;
        let queues = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(family)
            .queue_priorities(&[1.])];
        let names = required.map(|s| s.as_ptr());
        let config = vk::DeviceCreateInfo::default()
            .queue_create_infos(&queues)
            .enabled_extension_names(&names);
        #[cfg(feature = "media-codec")]
        let mut ycbcr = vk::PhysicalDeviceSamplerYcbcrConversionFeatures::default()
            .sampler_ycbcr_conversion(true);
        #[cfg(feature = "media-codec")]
        let config = config.push_next(&mut ycbcr);
        let dev = ins.create_device(physical, &config, None)?;
        let mut g = Self {
            physical,
            queue: dev.get_device_queue(family, 0),
            #[cfg(feature = "media-codec")]
            family,
            format,
            swap: khr::swapchain::Device::new(ins, &dev),
            #[cfg(feature = "media-codec")]
            ahb: ash::android::external_memory_android_hardware_buffer::Device::new(ins, &dev),
            #[cfg(feature = "media-codec")]
            sync: khr::external_semaphore_fd::Device::new(ins, &dev),
            memory: ins.get_physical_device_memory_properties(physical),
            pass: Default::default(),
            pool: Default::default(),
            commands: Default::default(),
            dev,
            surface,
        };
        g.commands = g.dev.create_command_pool(
            &vk::CommandPoolCreateInfo::default()
                .queue_family_index(family)
                .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER),
            None,
        )?;
        let sizes = [vk::DescriptorPoolSize {
            ty: vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
            descriptor_count: 768,
        }];
        g.pool = g.dev.create_descriptor_pool(
            &vk::DescriptorPoolCreateInfo::default()
                .pool_sizes(&sizes)
                .max_sets(256)
                .flags(vk::DescriptorPoolCreateFlags::FREE_DESCRIPTOR_SET),
            None,
        )?;
        let attachments = [vk::AttachmentDescription::default()
            .format(format.format)
            .samples(vk::SampleCountFlags::TYPE_1)
            .load_op(vk::AttachmentLoadOp::CLEAR)
            .store_op(vk::AttachmentStoreOp::STORE)
            .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
            .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
            .initial_layout(vk::ImageLayout::UNDEFINED)
            .final_layout(vk::ImageLayout::PRESENT_SRC_KHR)];
        let refs = [vk::AttachmentReference {
            attachment: 0,
            layout: vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
        }];
        let sub = [vk::SubpassDescription::default()
            .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
            .color_attachments(&refs)];
        let deps = [vk::SubpassDependency::default()
            .src_subpass(vk::SUBPASS_EXTERNAL)
            .dst_subpass(0)
            .src_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
            .dst_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
            .dst_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)];
        g.pass = g.dev.create_render_pass(
            &vk::RenderPassCreateInfo::default()
                .attachments(&attachments)
                .subpasses(&sub)
                .dependencies(&deps),
            None,
        )?;
        Ok(Rc::new(g))
    }
    pub fn memory_type(&self, bits: u32, flags: vk::MemoryPropertyFlags) -> Result<u32> {
        (0..self.memory.memory_type_count)
            .find(|&i| {
                bits & (1 << i) != 0
                    && self.memory.memory_types[i as usize]
                        .property_flags
                        .contains(flags)
            })
            .ok_or(vk::Result::ERROR_FEATURE_NOT_PRESENT)
    }
}
impl Drop for Gpu {
    fn drop(&mut self) {
        unsafe {
            self.dev.destroy_render_pass(self.pass, None);
            self.dev.destroy_descriptor_pool(self.pool, None);
            self.dev.destroy_command_pool(self.commands, None);
            self.dev.destroy_device(None);
        }
    }
}
