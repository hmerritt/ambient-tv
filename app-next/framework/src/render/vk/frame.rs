use super::*;
use vk::{AccessFlags as Access, ImageLayout as Layout, PipelineStageFlags as Stage};

pub(super) struct Frame {
    gpu: Rc<Gpu>,
    cmd: vk::CommandBuffer,
    done: vk::Fence,
    pub available: vk::Semaphore,
    draws: Vec<Quad>,
    uploads: Vec<texture::Staging>,
    waits: Vec<vk::Semaphore>,
    stages: Vec<Stage>,
}
impl Frame {
    pub unsafe fn new(gpu: Rc<Gpu>) -> Result<Self> {
        let cmd = gpu.dev.allocate_command_buffers(
            &vk::CommandBufferAllocateInfo::default()
                .command_pool(gpu.commands)
                .level(vk::CommandBufferLevel::PRIMARY)
                .command_buffer_count(1),
        )?[0];
        let mut frame = Self {
            gpu,
            cmd,
            done: Default::default(),
            available: Default::default(),
            draws: Vec::new(),
            uploads: Vec::new(),
            waits: Vec::new(),
            stages: Vec::new(),
        };
        frame.done = frame.gpu.dev.create_fence(
            &vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED),
            None,
        )?;
        frame.available = frame.gpu.dev.create_semaphore(&Default::default(), None)?;
        Ok(frame)
    }
    pub unsafe fn release(&mut self) {
        self.draws.clear();
        self.uploads.clear();
        for sem in self.waits.drain(..).skip(1) {
            self.gpu.dev.destroy_semaphore(sem, None)
        }
        self.stages.clear()
    }
    pub unsafe fn wait(&mut self) -> Result<()> {
        self.gpu
            .dev
            .wait_for_fences(&[self.done], true, 1_000_000_000)?;
        self.release();
        self.gpu
            .dev
            .reset_command_buffer(self.cmd, vk::CommandBufferResetFlags::empty())
    }
    unsafe fn barrier(
        &self,
        image: vk::Image,
        src: (Stage, Access, Layout, u32),
        dst: (Stage, Access, Layout, u32),
    ) {
        let b = vk::ImageMemoryBarrier::default()
            .image(image)
            .subresource_range(texture::RANGE)
            .old_layout(src.2)
            .new_layout(dst.2)
            .src_access_mask(src.1)
            .dst_access_mask(dst.1)
            .src_queue_family_index(src.3)
            .dst_queue_family_index(dst.3);
        self.gpu.dev.cmd_pipeline_barrier(
            self.cmd,
            src.0,
            dst.0,
            vk::DependencyFlags::empty(),
            &[],
            &[],
            &[b],
        );
    }
    unsafe fn upload(&self, image: vk::Image, stage: &texture::Staging) {
        let copy = (
            Stage::TRANSFER,
            Access::TRANSFER_WRITE,
            Layout::TRANSFER_DST_OPTIMAL,
            vk::QUEUE_FAMILY_IGNORED,
        );
        self.barrier(
            image,
            (
                Stage::TOP_OF_PIPE,
                Access::empty(),
                Layout::UNDEFINED,
                vk::QUEUE_FAMILY_IGNORED,
            ),
            copy,
        );
        let region = vk::BufferImageCopy::default()
            .image_extent(stage.extent)
            .image_subresource(
                vk::ImageSubresourceLayers::default()
                    .aspect_mask(vk::ImageAspectFlags::COLOR)
                    .layer_count(1),
            );
        self.gpu.dev.cmd_copy_buffer_to_image(
            self.cmd,
            stage.buffer,
            image,
            Layout::TRANSFER_DST_OPTIMAL,
            &[region],
        );
        self.barrier(
            image,
            copy,
            (
                Stage::FRAGMENT_SHADER,
                Access::SHADER_READ,
                Layout::SHADER_READ_ONLY_OPTIMAL,
                vk::QUEUE_FAMILY_IGNORED,
            ),
        );
    }
    #[cfg(feature = "media-codec")]
    unsafe fn external(&self, index: usize, acquire: bool) {
        let t = &self.draws[index].texture;
        if t.video.is_none()
            || self.draws[..index]
                .iter()
                .any(|q| Rc::ptr_eq(&q.texture, t))
        {
            return;
        }
        let graphics = (
            Stage::FRAGMENT_SHADER,
            Access::SHADER_READ,
            Layout::SHADER_READ_ONLY_OPTIMAL,
            self.gpu.family,
        );
        let foreign = (
            if acquire {
                Stage::TOP_OF_PIPE
            } else {
                Stage::BOTTOM_OF_PIPE
            },
            Access::empty(),
            Layout::GENERAL,
            vk::QUEUE_FAMILY_FOREIGN_EXT,
        );
        if acquire {
            self.barrier(t.image, foreign, graphics)
        } else {
            self.barrier(t.image, graphics, foreign)
        }
    }
    pub unsafe fn submit(
        &mut self,
        target: &Target,
        extent: vk::Extent2D,
        clear: [f32; 4],
        draws: &mut Vec<Quad>,
    ) -> Result<()> {
        std::mem::swap(draws, &mut self.draws);
        let g = &self.gpu;
        let d = &g.dev;
        let cmd = self.cmd;
        d.begin_command_buffer(
            cmd,
            &vk::CommandBufferBeginInfo::default()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
        )?;
        self.waits.push(self.available);
        self.stages.push(Stage::COLOR_ATTACHMENT_OUTPUT);
        for i in 0..self.draws.len() {
            let t = &self.draws[i].texture;
            if let Some(staging) = t.upload.borrow_mut().take() {
                self.upload(t.image, &staging);
                self.uploads.push(staging);
            }
            #[cfg(feature = "media-codec")]
            {
                let sem = t.acquire.take();
                if sem != vk::Semaphore::null() {
                    self.waits.push(sem);
                    self.stages.push(Stage::ALL_COMMANDS)
                }
                self.external(i, true);
            }
        }
        let rect = vk::Rect2D {
            offset: Default::default(),
            extent,
        };
        let values = [vk::ClearValue {
            color: vk::ClearColorValue { float32: clear },
        }];
        let begin = vk::RenderPassBeginInfo::default()
            .render_pass(g.pass)
            .framebuffer(target.framebuffer)
            .render_area(rect)
            .clear_values(&values);
        d.cmd_begin_render_pass(cmd, &begin, vk::SubpassContents::INLINE);
        d.cmd_set_viewport(
            cmd,
            0,
            &[vk::Viewport {
                width: extent.width as f32,
                height: extent.height as f32,
                max_depth: 1.,
                ..Default::default()
            }],
        );
        d.cmd_set_scissor(cmd, 0, &[rect]);
        let mut bound = vk::Pipeline::null();
        for quad in &self.draws {
            let p = &quad.texture.pipe;
            if bound != p.raw {
                d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, p.raw);
                bound = p.raw;
            }
            d.cmd_bind_descriptor_sets(
                cmd,
                vk::PipelineBindPoint::GRAPHICS,
                p.layout,
                0,
                &[quad.texture.set],
                &[],
            );
            let bytes = std::slice::from_raw_parts(
                quad.params.as_ptr().cast::<u8>(),
                std::mem::size_of_val(&quad.params),
            );
            d.cmd_push_constants(cmd, p.layout, vk::ShaderStageFlags::VERTEX, 0, bytes);
            d.cmd_draw(cmd, 4, 1, 0, 0);
        }
        d.cmd_end_render_pass(cmd);
        #[cfg(feature = "media-codec")]
        for i in 0..self.draws.len() {
            self.external(i, false)
        }
        d.end_command_buffer(cmd)?;
        d.reset_fences(&[self.done])?;
        let submit = vk::SubmitInfo::default()
            .wait_semaphores(&self.waits)
            .wait_dst_stage_mask(&self.stages)
            .command_buffers(std::slice::from_ref(&cmd))
            .signal_semaphores(std::slice::from_ref(&target.complete));
        d.queue_submit(g.queue, &[submit], self.done)
    }
}
impl Drop for Frame {
    fn drop(&mut self) {
        unsafe {
            self.release();
            let g = &self.gpu;
            g.dev.destroy_fence(self.done, None);
            g.dev.destroy_semaphore(self.available, None);
            g.dev.free_command_buffers(g.commands, &[self.cmd])
        }
    }
}
