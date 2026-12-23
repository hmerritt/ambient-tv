//! Vulkan 1.1 backend. Every call (including resource destruction) stays on the
//! window thread. Frame slots pin sampled textures until their GPU fence signals.
mod frame;
mod gpu;
mod pipeline;
mod texture;

use crate::{android::log, Rect};
use ash::vk;
use frame::Frame;
use gpu::Gpu;
use pipeline::Pipeline;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
pub use texture::Texture;
type Result<T> = std::result::Result<T, vk::Result>;

struct Target {
    view: vk::ImageView,
    framebuffer: vk::Framebuffer,
    complete: vk::Semaphore,
}
struct Swapchain {
    gpu: Rc<Gpu>,
    raw: vk::SwapchainKHR,
    extent: vk::Extent2D,
    targets: Vec<Target>,
}
impl Swapchain {
    unsafe fn new(gpu: Rc<Gpu>, size: [u32; 2], old: vk::SwapchainKHR) -> Result<Self> {
        let surface = &gpu.surface;
        let caps = surface
            .api
            .get_physical_device_surface_capabilities(gpu.physical, surface.raw)?;
        if !caps
            .supported_transforms
            .contains(vk::SurfaceTransformFlagsKHR::IDENTITY)
        {
            return Err(vk::Result::ERROR_FEATURE_NOT_PRESENT);
        }
        let extent = vk::Extent2D {
            width: size[0].clamp(caps.min_image_extent.width, caps.max_image_extent.width),
            height: size[1].clamp(caps.min_image_extent.height, caps.max_image_extent.height),
        };
        let count = if caps.max_image_count == 0 {
            3.max(caps.min_image_count)
        } else {
            3.clamp(caps.min_image_count, caps.max_image_count)
        };
        let alpha = [
            vk::CompositeAlphaFlagsKHR::OPAQUE,
            vk::CompositeAlphaFlagsKHR::INHERIT,
            vk::CompositeAlphaFlagsKHR::PRE_MULTIPLIED,
        ]
        .into_iter()
        .find(|x| caps.supported_composite_alpha.contains(*x))
        .ok_or(vk::Result::ERROR_FEATURE_NOT_PRESENT)?;
        let info = vk::SwapchainCreateInfoKHR::default()
            .surface(surface.raw)
            .min_image_count(count)
            .image_format(gpu.format.format)
            .image_color_space(gpu.format.color_space)
            .image_extent(extent)
            .image_array_layers(1)
            .image_usage(vk::ImageUsageFlags::COLOR_ATTACHMENT)
            .pre_transform(vk::SurfaceTransformFlagsKHR::IDENTITY)
            .composite_alpha(alpha)
            .present_mode(vk::PresentModeKHR::FIFO)
            .clipped(true)
            .old_swapchain(old);
        let raw = gpu.swap.create_swapchain(&info, None)?;
        let mut s = Self {
            gpu,
            raw,
            extent,
            targets: Vec::new(),
        };
        let d = &s.gpu.dev;
        for image in s.gpu.swap.get_swapchain_images(raw)? {
            let view = d.create_image_view(
                &vk::ImageViewCreateInfo::default()
                    .image(image)
                    .format(s.gpu.format.format)
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .subresource_range(texture::RANGE),
                None,
            )?;
            s.targets.push(Target {
                view,
                framebuffer: Default::default(),
                complete: Default::default(),
            });
            let t = s.targets.last_mut().unwrap();
            t.framebuffer = d.create_framebuffer(
                &vk::FramebufferCreateInfo::default()
                    .render_pass(s.gpu.pass)
                    .attachments(&[view])
                    .width(extent.width)
                    .height(extent.height)
                    .layers(1),
                None,
            )?;
            // Presentation owns this until this particular swapchain image returns.
            t.complete = d.create_semaphore(&Default::default(), None)?;
        }
        log(&format!(
            "Vulkan swapchain {}x{} images={}",
            extent.width,
            extent.height,
            s.targets.len()
        ));
        Ok(s)
    }
}
impl Drop for Swapchain {
    fn drop(&mut self) {
        unsafe {
            let d = &self.gpu.dev;
            for t in self.targets.drain(..) {
                d.destroy_framebuffer(t.framebuffer, None);
                d.destroy_image_view(t.view, None);
                d.destroy_semaphore(t.complete, None);
            }
            self.gpu.swap.destroy_swapchain(self.raw, None)
        }
    }
}
struct Quad {
    texture: Rc<Texture>,
    params: [f32; 20],
}
pub struct Device {
    gpu: Rc<Gpu>,
    swap: Swapchain,
    pipe: Rc<Pipeline>,
    #[cfg(feature = "media-codec")]
    video_pipes: RefCell<std::collections::HashMap<(u64, i32, i32), Rc<Pipeline>>>,
    frames: [Frame; 2],
    slot: usize,
    clear: Cell<[f32; 4]>,
    draws: RefCell<Vec<Quad>>,
    size: [u32; 2],
    rebuild: bool,
}
impl Device {
    pub unsafe fn new(window: *mut ndk_sys::ANativeWindow) -> Result<Self> {
        let gpu = Gpu::open(window)?;
        let size = [
            ndk_sys::ANativeWindow_getWidth(window).max(1) as u32,
            ndk_sys::ANativeWindow_getHeight(window).max(1) as u32,
        ];
        let pipe = Pipeline::new(gpu.clone(), None)?;
        let frames = [Frame::new(gpu.clone())?, Frame::new(gpu.clone())?];
        let swap = Swapchain::new(gpu.clone(), size, vk::SwapchainKHR::null())?;
        Ok(Self {
            gpu,
            swap,
            pipe,
            frames,
            slot: 0,
            size,
            rebuild: false,
            clear: Cell::new([0.; 4]),
            draws: Default::default(),
            #[cfg(feature = "media-codec")]
            video_pipes: Default::default(),
        })
    }
    pub fn resize(&mut self, w: i32, h: i32) {
        let size = [w as u32, h as u32];
        if size != self.size {
            self.size = size;
            self.rebuild = true
        }
    }
    pub unsafe fn pixels(
        &self,
        w: i32,
        h: i32,
        data: *const std::ffi::c_void,
    ) -> Result<Rc<Texture>> {
        Texture::pixels(self.pipe.clone(), w as u32, h as u32, data)
    }
    pub fn clear(&self, rgb: u32) {
        let [r, g, b] = super::gl::rgb(rgb);
        self.clear.set([r, g, b, 1.]);
        self.draws.borrow_mut().clear();
    }
    #[allow(clippy::too_many_arguments)]
    pub fn quad(
        &self,
        t: &Rc<Texture>,
        Rect(x, y, w, h): Rect,
        Rect(u, v, du, dv): Rect,
        rgb: u32,
        top: f32,
        bottom: f32,
        [sw, sh]: [f32; 2],
    ) {
        let [r, g, b] = super::gl::rgb(rgb);
        let [cx, cy, cw, ch] = t.crop;
        self.draws.borrow_mut().push(Quad {
            texture: t.clone(),
            params: [
                x * 2. / sw - 1.,
                y * 2. / sh - 1.,
                w * 2. / sw,
                h * 2. / sh,
                u,
                v,
                du,
                dv,
                r,
                g,
                b,
                1.,
                top,
                bottom,
                t.rotation,
                0.,
                cx,
                cy,
                cw,
                ch,
            ],
        })
    }
    pub fn reset(&mut self) {
        unsafe {
            let _ = self.gpu.dev.device_wait_idle();
            self.draws.get_mut().clear();
            for f in &mut self.frames {
                f.release();
            }
        }
    }
    unsafe fn recreate(&mut self) -> Result<()> {
        self.gpu.dev.device_wait_idle()?;
        self.swap = Swapchain::new(self.gpu.clone(), self.size, self.swap.raw)?;
        self.rebuild = false;
        Ok(())
    }
    /// False means the window changed during presentation. Even an idle app
    /// must redraw once after the replacement swapchain has been created.
    pub unsafe fn present(&mut self) -> Result<bool> {
        if self.rebuild {
            self.recreate()?
        }
        let idx = self.slot;
        self.frames[idx].wait()?;
        let available = self.frames[idx].available;
        let acquire = |s: &Swapchain| {
            s.gpu
                .swap
                .acquire_next_image(s.raw, 1_000_000_000, available, vk::Fence::null())
        };
        let (image, _) = match acquire(&self.swap) {
            Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
                self.recreate()?;
                acquire(&self.swap)?
            }
            result => result?,
        };
        let target = &self.swap.targets[image as usize];
        self.frames[idx].submit(
            target,
            self.swap.extent,
            self.clear.get(),
            self.draws.get_mut(),
        )?;
        self.slot = (idx + 1) % self.frames.len();
        let info = vk::PresentInfoKHR::default()
            .wait_semaphores(std::slice::from_ref(&target.complete))
            .swapchains(std::slice::from_ref(&self.swap.raw))
            .image_indices(std::slice::from_ref(&image));
        match self.gpu.swap.queue_present(self.gpu.queue, &info) {
            Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
                self.rebuild = true;
                Ok(false)
            }
            other => other.map(|_| true),
        }
    }
}
impl Drop for Device {
    fn drop(&mut self) {
        self.reset()
    }
}
