use super::*;

pub struct Pipeline {
    pub gpu: Rc<Gpu>,
    pub raw: vk::Pipeline,
    pub layout: vk::PipelineLayout,
    pub sets: vk::DescriptorSetLayout,
    pub conversion: vk::SamplerYcbcrConversion,
    pub sampler: vk::Sampler,
}
impl Pipeline {
    // A YCbCr conversion requires an immutable sampler and a matching image view.
    // Reuse one pipeline across all buffers of the same decoder format.
    pub unsafe fn new(
        gpu: Rc<Gpu>,
        format: Option<&vk::AndroidHardwareBufferFormatPropertiesANDROID>,
    ) -> Result<Rc<Self>> {
        let mut p = Self {
            gpu,
            raw: Default::default(),
            layout: Default::default(),
            sets: Default::default(),
            sampler: Default::default(),
            conversion: Default::default(),
        };
        let d = &p.gpu.dev;
        let mut filter = vk::Filter::LINEAR;
        if let Some(f) = format {
            if !f
                .format_features
                .contains(vk::FormatFeatureFlags::SAMPLED_IMAGE_FILTER_LINEAR)
            {
                filter = vk::Filter::NEAREST;
            }
            let chroma = if f
                .format_features
                .contains(vk::FormatFeatureFlags::SAMPLED_IMAGE_YCBCR_CONVERSION_LINEAR_FILTER)
            {
                filter
            } else {
                let separate = vk::FormatFeatureFlags::SAMPLED_IMAGE_YCBCR_CONVERSION_SEPARATE_RECONSTRUCTION_FILTER;
                if !f.format_features.contains(separate) {
                    filter = vk::Filter::NEAREST;
                }
                vk::Filter::NEAREST
            };
            let mut external =
                vk::ExternalFormatANDROID::default().external_format(f.external_format);
            let conversion = vk::SamplerYcbcrConversionCreateInfo::default()
                .format(vk::Format::UNDEFINED)
                .ycbcr_model(f.suggested_ycbcr_model)
                .ycbcr_range(f.suggested_ycbcr_range)
                .components(f.sampler_ycbcr_conversion_components)
                .x_chroma_offset(f.suggested_x_chroma_offset)
                .y_chroma_offset(f.suggested_y_chroma_offset)
                .chroma_filter(chroma)
                .push_next(&mut external);
            p.conversion = d.create_sampler_ycbcr_conversion(&conversion, None)?;
        }
        let mut conversion = vk::SamplerYcbcrConversionInfo::default().conversion(p.conversion);
        let mut sampler = vk::SamplerCreateInfo::default()
            .mag_filter(filter)
            .min_filter(filter)
            .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE);
        if format.is_some() {
            sampler = sampler.push_next(&mut conversion)
        }
        p.sampler = d.create_sampler(&sampler, None)?;
        let samplers = [p.sampler];
        let bindings = [vk::DescriptorSetLayoutBinding::default()
            .binding(0)
            .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
            .stage_flags(vk::ShaderStageFlags::FRAGMENT)
            .immutable_samplers(&samplers)];
        p.sets = d.create_descriptor_set_layout(
            &vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings),
            None,
        )?;
        let sets = [p.sets];
        let ranges = [vk::PushConstantRange {
            stage_flags: vk::ShaderStageFlags::VERTEX,
            offset: 0,
            size: 80,
        }];
        p.layout = d.create_pipeline_layout(
            &vk::PipelineLayoutCreateInfo::default()
                .set_layouts(&sets)
                .push_constant_ranges(&ranges),
            None,
        )?;
        let shader = |bytes: &[u8]| {
            let words = ash::util::read_spv(&mut std::io::Cursor::new(bytes))
                .map_err(|_| vk::Result::ERROR_INITIALIZATION_FAILED)?;
            d.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&words), None)
        };
        let vs = shader(include_bytes!(concat!(env!("OUT_DIR"), "/quad.vert.spv")))?;
        let fs = shader(include_bytes!(concat!(env!("OUT_DIR"), "/quad.frag.spv")))
            .inspect_err(|_| d.destroy_shader_module(vs, None))?;
        let stages = [
            (vs, vk::ShaderStageFlags::VERTEX),
            (fs, vk::ShaderStageFlags::FRAGMENT),
        ]
        .map(|(m, s)| {
            vk::PipelineShaderStageCreateInfo::default()
                .module(m)
                .stage(s)
                .name(c"main")
        });
        let vertex = vk::PipelineVertexInputStateCreateInfo::default();
        let assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_STRIP);
        let viewport = vk::PipelineViewportStateCreateInfo::default()
            .viewport_count(1)
            .scissor_count(1);
        let raster = vk::PipelineRasterizationStateCreateInfo::default()
            .line_width(1.)
            .cull_mode(vk::CullModeFlags::NONE);
        let ms = vk::PipelineMultisampleStateCreateInfo::default()
            .rasterization_samples(vk::SampleCountFlags::TYPE_1);
        let attachments = [vk::PipelineColorBlendAttachmentState::default()
            .blend_enable(true)
            .src_color_blend_factor(vk::BlendFactor::ONE)
            .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
            .src_alpha_blend_factor(vk::BlendFactor::ONE)
            .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
            .color_write_mask(vk::ColorComponentFlags::RGBA)];
        let blend = vk::PipelineColorBlendStateCreateInfo::default().attachments(&attachments);
        let dynamic = vk::PipelineDynamicStateCreateInfo::default()
            .dynamic_states(&[vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR]);
        let info = vk::GraphicsPipelineCreateInfo::default()
            .stages(&stages)
            .vertex_input_state(&vertex)
            .input_assembly_state(&assembly)
            .viewport_state(&viewport)
            .rasterization_state(&raster)
            .multisample_state(&ms)
            .color_blend_state(&blend)
            .dynamic_state(&dynamic)
            .layout(p.layout)
            .render_pass(p.gpu.pass);
        let pipelines = d.create_graphics_pipelines(vk::PipelineCache::null(), &[info], None);
        d.destroy_shader_module(vs, None);
        d.destroy_shader_module(fs, None);
        p.raw = pipelines.map_err(|(_, e)| e)?[0];
        Ok(Rc::new(p))
    }
}
impl Drop for Pipeline {
    fn drop(&mut self) {
        unsafe {
            let d = &self.gpu.dev;
            d.destroy_pipeline(self.raw, None);
            d.destroy_pipeline_layout(self.layout, None);
            d.destroy_descriptor_set_layout(self.sets, None);
            d.destroy_sampler(self.sampler, None);
            if self.conversion != vk::SamplerYcbcrConversion::null() {
                d.destroy_sampler_ycbcr_conversion(self.conversion, None);
            }
        }
    }
}
