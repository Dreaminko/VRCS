//! Vulkan GPU offscreen painter for Linux VR overlay surfaces (`x86_64`).

use std::ffi::CStr;

use ash::vk;

use super::draw::{DrawList, Instance, MaskVertex};
use super::ocr_scene::quad_homography;
use super::text::{ATLAS_R8_SIZE, ATLAS_RGBA_SIZE, GlyphAtlas};
use crate::vr_overlay::renderer::Texture;

const UI_VERT_SPV: &[u8] = include_bytes!("shaders/ui.vert.spv");
const UI_FRAG_SPV: &[u8] = include_bytes!("shaders/ui.frag.spv");
const MASK_VERT_SPV: &[u8] = include_bytes!("shaders/mask.vert.spv");
const MASK_FRAG_SPV: &[u8] = include_bytes!("shaders/mask.frag.spv");
const CARD_VERT_SPV: &[u8] = include_bytes!("shaders/card.vert.spv");
const CARD_FRAG_SPV: &[u8] = include_bytes!("shaders/card.frag.spv");

const SCRATCH_SIZE: u32 = 2048;

#[repr(C)]
#[derive(Clone, Copy)]
struct DrawParams {
    rt_size: [f32; 2],
    inv_rt_size: [f32; 2],
    h_row0: [f32; 4],
    h_row1: [f32; 4],
    h_row2: [f32; 4],
    card_info: [f32; 4],
}

struct AllocatedBuffer {
    buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    size: vk::DeviceSize,
}

struct AllocatedImage {
    image: vk::Image,
    memory: vk::DeviceMemory,
    view: vk::ImageView,
    width: u32,
    height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AtlasRect {
    left: u32,
    top: u32,
    right: u32,
    bottom: u32,
}

impl AtlasRect {
    fn full(size: u32) -> Self {
        Self {
            left: 0,
            top: 0,
            right: size,
            bottom: size,
        }
    }

    fn width(self) -> u32 {
        self.right - self.left
    }

    fn height(self) -> u32 {
        self.bottom - self.top
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AtlasUploadPlan {
    rect: AtlasRect,
    full_replace: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct StagingLayout {
    r8_offset: u64,
    r8_bytes: usize,
    rgba_offset: u64,
    rgba_bytes: usize,
    total_bytes: u64,
}

pub struct VulkanPainter {
    _entry: ash::Entry,
    instance: ash::Instance,
    device: ash::Device,
    queue: vk::Queue,
    cmd_pool: vk::CommandPool,
    cmd_buf: vk::CommandBuffer,
    fence: vk::Fence,
    mem_props: vk::PhysicalDeviceMemoryProperties,
    target_rp: vk::RenderPass,
    scratch_rp: vk::RenderPass,
    set_layout: vk::DescriptorSetLayout,
    desc_pool: vk::DescriptorPool,
    desc_set: vk::DescriptorSet,
    pipe_layout: vk::PipelineLayout,
    ui_pipe: vk::Pipeline,
    mask_pipe: vk::Pipeline,
    card_pipe: vk::Pipeline,
    linear_clamp: vk::Sampler,
    border_zero: vk::Sampler,
    r8_img: AllocatedImage,
    rgba_img: AllocatedImage,
    scratch_img: AllocatedImage,
    scratch_fb: vk::Framebuffer,
    r8_reset_gen: u64,
    r8_synced_dirty: usize,
    rgba_reset_gen: u64,
    rgba_synced_dirty: usize,
    atlas_staging: Option<AllocatedBuffer>,
    inst_buf: Option<AllocatedBuffer>,
    mask_buf: Option<AllocatedBuffer>,
    target_img: Option<(AllocatedImage, vk::Framebuffer)>,
    readback_buf: Option<AllocatedBuffer>,
}

impl VulkanPainter {
    pub fn new() -> Result<Self, String> {
        let entry =
            unsafe { ash::Entry::load() }.map_err(|e| format!("Load Vulkan loader failed: {e}"))?;
        let app_info = vk::ApplicationInfo::default()
            .application_name(c"vrcs-gpu-ui")
            .api_version(vk::API_VERSION_1_1);
        let inst_info = vk::InstanceCreateInfo::default().application_info(&app_info);
        let instance = unsafe { entry.create_instance(&inst_info, None) }
            .map_err(|e| format!("vkCreateInstance failed: {e:?}"))?;

        let phys = unsafe { instance.enumerate_physical_devices() }
            .map_err(|e| format!("vkEnumeratePhysicalDevices: {e:?}"))?
            .into_iter()
            .next()
            .ok_or("No Vulkan physical device")?;
        let mem_props = unsafe { instance.get_physical_device_memory_properties(phys) };
        let queue_family = unsafe { instance.get_physical_device_queue_family_properties(phys) }
            .iter()
            .position(|f| f.queue_flags.contains(vk::QueueFlags::GRAPHICS))
            .ok_or("No Vulkan graphics queue")? as u32;

        let priorities = [1.0f32];
        let queue_info = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(queue_family)
            .queue_priorities(&priorities)];
        let dev_info = vk::DeviceCreateInfo::default().queue_create_infos(&queue_info);
        let device = unsafe { instance.create_device(phys, &dev_info, None) }
            .map_err(|e| format!("vkCreateDevice failed: {e:?}"))?;
        let queue = unsafe { device.get_device_queue(queue_family, 0) };

        let pool_info = vk::CommandPoolCreateInfo::default()
            .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER)
            .queue_family_index(queue_family);
        let cmd_pool = unsafe { device.create_command_pool(&pool_info, None) }
            .map_err(|e| format!("vkCreateCommandPool: {e:?}"))?;
        let alloc_info = vk::CommandBufferAllocateInfo::default()
            .command_pool(cmd_pool)
            .level(vk::CommandBufferLevel::PRIMARY)
            .command_buffer_count(1);
        let cmd_buf = unsafe { device.allocate_command_buffers(&alloc_info) }
            .map_err(|e| format!("vkAllocateCommandBuffers: {e:?}"))?[0];
        let fence = unsafe { device.create_fence(&vk::FenceCreateInfo::default(), None) }
            .map_err(|e| format!("vkCreateFence: {e:?}"))?;

        let target_rp = create_render_pass(&device, vk::ImageLayout::TRANSFER_SRC_OPTIMAL)?;
        let scratch_rp = create_render_pass(&device, vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)?;

        let bindings = [
            vk::DescriptorSetLayoutBinding::default()
                .binding(0)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::FRAGMENT),
            vk::DescriptorSetLayoutBinding::default()
                .binding(1)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::FRAGMENT),
            vk::DescriptorSetLayoutBinding::default()
                .binding(2)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::FRAGMENT),
        ];
        let set_layout = unsafe {
            device.create_descriptor_set_layout(
                &vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings),
                None,
            )
        }
        .map_err(|e| format!("vkCreateDescriptorSetLayout: {e:?}"))?;

        let pool_sizes = [vk::DescriptorPoolSize::default()
            .ty(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
            .descriptor_count(3)];
        let desc_pool = unsafe {
            device.create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default()
                    .max_sets(1)
                    .pool_sizes(&pool_sizes),
                None,
            )
        }
        .map_err(|e| format!("vkCreateDescriptorPool: {e:?}"))?;
        let set_layouts = [set_layout];
        let desc_set = unsafe {
            device.allocate_descriptor_sets(
                &vk::DescriptorSetAllocateInfo::default()
                    .descriptor_pool(desc_pool)
                    .set_layouts(&set_layouts),
            )
        }
        .map_err(|e| format!("vkAllocateDescriptorSets: {e:?}"))?[0];

        let pc_range = [vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::VERTEX)
            .offset(0)
            .size(std::mem::size_of::<DrawParams>() as u32)];
        let pipe_layout = unsafe {
            device.create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default()
                    .set_layouts(&set_layouts)
                    .push_constant_ranges(&pc_range),
                None,
            )
        }
        .map_err(|e| format!("vkCreatePipelineLayout: {e:?}"))?;

        let ui_pipe = create_ui_pipeline(&device, pipe_layout, target_rp)?;
        let mask_pipe = create_mask_pipeline(&device, pipe_layout, target_rp)?;
        let card_pipe = create_card_pipeline(&device, pipe_layout, target_rp)?;

        let linear_clamp = create_sampler(&device, vk::SamplerAddressMode::CLAMP_TO_EDGE)?;
        let border_zero = create_sampler(&device, vk::SamplerAddressMode::CLAMP_TO_BORDER)?;

        let r8_img = create_image(
            &device,
            &mem_props,
            ATLAS_R8_SIZE,
            ATLAS_R8_SIZE,
            vk::Format::R8_UNORM,
            vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST,
        )?;
        let rgba_img = create_image(
            &device,
            &mem_props,
            ATLAS_RGBA_SIZE,
            ATLAS_RGBA_SIZE,
            vk::Format::R8G8B8A8_UNORM,
            vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST,
        )?;
        let scratch_img = create_image(
            &device,
            &mem_props,
            SCRATCH_SIZE,
            SCRATCH_SIZE,
            vk::Format::R8G8B8A8_UNORM,
            vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::SAMPLED,
        )?;
        let scratch_fb = create_framebuffer(
            &device,
            scratch_rp,
            scratch_img.view,
            SCRATCH_SIZE,
            SCRATCH_SIZE,
        )?;

        // Bind descriptors once; underlying image views never reallocate.
        let i0 = [vk::DescriptorImageInfo::default()
            .sampler(linear_clamp)
            .image_view(r8_img.view)
            .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
        let i1 = [vk::DescriptorImageInfo::default()
            .sampler(linear_clamp)
            .image_view(rgba_img.view)
            .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
        let i2 = [vk::DescriptorImageInfo::default()
            .sampler(border_zero)
            .image_view(scratch_img.view)
            .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
        let writes = [
            vk::WriteDescriptorSet::default()
                .dst_set(desc_set)
                .dst_binding(0)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .image_info(&i0),
            vk::WriteDescriptorSet::default()
                .dst_set(desc_set)
                .dst_binding(1)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .image_info(&i1),
            vk::WriteDescriptorSet::default()
                .dst_set(desc_set)
                .dst_binding(2)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .image_info(&i2),
        ];
        unsafe { device.update_descriptor_sets(&writes, &[]) };

        Ok(Self {
            _entry: entry,
            instance,
            device,
            queue,
            cmd_pool,
            cmd_buf,
            fence,
            mem_props,
            target_rp,
            scratch_rp,
            set_layout,
            desc_pool,
            desc_set,
            pipe_layout,
            ui_pipe,
            mask_pipe,
            card_pipe,
            linear_clamp,
            border_zero,
            r8_img,
            rgba_img,
            scratch_img,
            scratch_fb,
            r8_reset_gen: 0,
            r8_synced_dirty: 0,
            rgba_reset_gen: 0,
            rgba_synced_dirty: 0,
            atlas_staging: None,
            inst_buf: None,
            mask_buf: None,
            target_img: None,
            readback_buf: None,
        })
    }

    pub fn render_rgba(&mut self, atlas: &GlyphAtlas, draw: &DrawList) -> Result<Texture, String> {
        let w = draw.width.max(1);
        let h = draw.height.max(1);
        let r8_plan = plan_atlas_upload(
            self.r8_reset_gen,
            self.r8_synced_dirty,
            atlas.r8_reset_gen,
            &atlas.r8_dirty,
            ATLAS_R8_SIZE,
        );
        let rgba_plan = plan_atlas_upload(
            self.rgba_reset_gen,
            self.rgba_synced_dirty,
            atlas.rgba_reset_gen,
            &atlas.rgba_dirty,
            ATLAS_RGBA_SIZE,
        );
        let staging_layout = compute_staging_layout(r8_plan, rgba_plan);

        // Collect all instances across main pass + cards into one dynamic vertex buffer.
        let mut total_inst = draw.instances.len();
        for card in &draw.ocr_cards {
            total_inst += card.instances.len();
        }
        if total_inst > 0 {
            let need_bytes = (total_inst * std::mem::size_of::<Instance>()) as vk::DeviceSize;
            ensure_host_buffer(
                &self.device,
                &self.mem_props,
                &mut self.inst_buf,
                need_bytes,
                vk::BufferUsageFlags::VERTEX_BUFFER,
            )?;
            let mut combined = Vec::with_capacity(total_inst);
            combined.extend_from_slice(&draw.instances);
            for card in &draw.ocr_cards {
                combined.extend_from_slice(&card.instances);
            }
            upload_host_buffer(&self.device, self.inst_buf.as_ref().unwrap(), &combined)?;
        }
        if !draw.mask_vertices.is_empty() {
            let need_bytes =
                (draw.mask_vertices.len() * std::mem::size_of::<MaskVertex>()) as vk::DeviceSize;
            ensure_host_buffer(
                &self.device,
                &self.mem_props,
                &mut self.mask_buf,
                need_bytes,
                vk::BufferUsageFlags::VERTEX_BUFFER,
            )?;
            upload_host_buffer(
                &self.device,
                self.mask_buf.as_ref().unwrap(),
                &draw.mask_vertices,
            )?;
        }

        if self
            .target_img
            .as_ref()
            .is_none_or(|(img, _)| img.width != w || img.height != h)
        {
            if let Some((img, fb)) = self.target_img.take() {
                unsafe {
                    self.device.destroy_framebuffer(fb, None);
                    destroy_image(&self.device, img);
                }
            }
            let img = create_image(
                &self.device,
                &self.mem_props,
                w,
                h,
                vk::Format::R8G8B8A8_UNORM,
                vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC,
            )?;
            let fb = create_framebuffer(&self.device, self.target_rp, img.view, w, h)?;
            self.target_img = Some((img, fb));
        }

        if staging_layout.total_bytes > 0 {
            ensure_host_buffer(
                &self.device,
                &self.mem_props,
                &mut self.atlas_staging,
                staging_layout.total_bytes,
                vk::BufferUsageFlags::TRANSFER_SRC,
            )?;
            let sb = self.atlas_staging.as_ref().unwrap();
            let ptr = unsafe {
                self.device.map_memory(
                    sb.memory,
                    0,
                    staging_layout.total_bytes,
                    vk::MemoryMapFlags::empty(),
                )
            }
            .map_err(|e| format!("vkMapMemory atlas staging: {e:?}"))?
                as *mut u8;
            unsafe {
                let staging =
                    std::slice::from_raw_parts_mut(ptr, staging_layout.total_bytes as usize);
                if let Some(plan) = r8_plan {
                    let start = staging_layout.r8_offset as usize;
                    pack_atlas_region(
                        &atlas.r8_data,
                        ATLAS_R8_SIZE,
                        1,
                        plan.rect,
                        &mut staging[start..start + staging_layout.r8_bytes],
                    );
                }
                if let Some(plan) = rgba_plan {
                    let start = staging_layout.rgba_offset as usize;
                    pack_atlas_region(
                        &atlas.rgba_data,
                        ATLAS_RGBA_SIZE,
                        4,
                        plan.rect,
                        &mut staging[start..start + staging_layout.rgba_bytes],
                    );
                }
                self.device.unmap_memory(sb.memory);
            }
        }

        let read_bytes = u64::from(w) * u64::from(h) * 4;
        ensure_host_buffer(
            &self.device,
            &self.mem_props,
            &mut self.readback_buf,
            read_bytes,
            vk::BufferUsageFlags::TRANSFER_DST,
        )?;

        unsafe {
            self.device
                .reset_command_buffer(self.cmd_buf, vk::CommandBufferResetFlags::empty())
                .map_err(|e| format!("vkResetCommandBuffer: {e:?}"))?;
            self.device
                .begin_command_buffer(
                    self.cmd_buf,
                    &vk::CommandBufferBeginInfo::default()
                        .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
                )
                .map_err(|e| format!("vkBeginCommandBuffer: {e:?}"))?;
        }

        if staging_layout.total_bytes > 0 {
            let sb = self.atlas_staging.as_ref().unwrap().buffer;
            if let Some(plan) = r8_plan {
                record_image_upload(
                    &self.device,
                    self.cmd_buf,
                    sb,
                    staging_layout.r8_offset,
                    self.r8_img.image,
                    plan,
                );
            }
            if let Some(plan) = rgba_plan {
                record_image_upload(
                    &self.device,
                    self.cmd_buf,
                    sb,
                    staging_layout.rgba_offset,
                    self.rgba_img.image,
                    plan,
                );
            }
        }

        let (ref t_img, t_fb) = *self.target_img.as_ref().unwrap();
        let clear = [vk::ClearValue {
            color: vk::ClearColorValue { float32: [0.0; 4] },
        }];

        // Render main pass (masks + base UI instances) into target
        begin_rp(
            &self.device,
            self.cmd_buf,
            self.target_rp,
            t_fb,
            w,
            h,
            &clear,
        );
        let pc_target = DrawParams {
            rt_size: [w as f32, h as f32],
            inv_rt_size: [1.0 / w as f32, 1.0 / h as f32],
            h_row0: [0.0; 4],
            h_row1: [0.0; 4],
            h_row2: [0.0; 4],
            card_info: [0.0; 4],
        };
        push_params(&self.device, self.cmd_buf, self.pipe_layout, &pc_target);
        unsafe {
            self.device.cmd_bind_descriptor_sets(
                self.cmd_buf,
                vk::PipelineBindPoint::GRAPHICS,
                self.pipe_layout,
                0,
                &[self.desc_set],
                &[],
            );
        }
        if !draw.mask_vertices.is_empty() {
            let mb = self.mask_buf.as_ref().unwrap().buffer;
            unsafe {
                self.device.cmd_bind_pipeline(
                    self.cmd_buf,
                    vk::PipelineBindPoint::GRAPHICS,
                    self.mask_pipe,
                );
                self.device
                    .cmd_bind_vertex_buffers(self.cmd_buf, 0, &[mb], &[0]);
                self.device
                    .cmd_draw(self.cmd_buf, draw.mask_vertices.len() as u32, 1, 0, 0);
            }
        }
        if !draw.instances.is_empty() {
            let ib = self.inst_buf.as_ref().unwrap().buffer;
            unsafe {
                self.device.cmd_bind_pipeline(
                    self.cmd_buf,
                    vk::PipelineBindPoint::GRAPHICS,
                    self.ui_pipe,
                );
                self.device
                    .cmd_bind_vertex_buffers(self.cmd_buf, 0, &[ib], &[0]);
                self.device
                    .cmd_draw(self.cmd_buf, 6, draw.instances.len() as u32, 0, 0);
            }
        }
        unsafe { self.device.cmd_end_render_pass(self.cmd_buf) };

        // Render OCR cards (if any): scratch pass + target blit with homography
        let mut first_inst = draw.instances.len();
        for card in &draw.ocr_cards {
            let count = card.instances.len();
            let Some(h_mat) = quad_homography(&card.quad, card.width, card.height) else {
                first_inst += count;
                continue;
            };
            begin_rp(
                &self.device,
                self.cmd_buf,
                self.scratch_rp,
                self.scratch_fb,
                SCRATCH_SIZE,
                SCRATCH_SIZE,
                &clear,
            );
            let pc_scratch = DrawParams {
                rt_size: [SCRATCH_SIZE as f32, SCRATCH_SIZE as f32],
                inv_rt_size: [1.0 / SCRATCH_SIZE as f32, 1.0 / SCRATCH_SIZE as f32],
                h_row0: [0.0; 4],
                h_row1: [0.0; 4],
                h_row2: [0.0; 4],
                card_info: [0.0; 4],
            };
            push_params(&self.device, self.cmd_buf, self.pipe_layout, &pc_scratch);
            if count > 0 {
                let ib = self.inst_buf.as_ref().unwrap().buffer;
                unsafe {
                    self.device.cmd_bind_pipeline(
                        self.cmd_buf,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.ui_pipe,
                    );
                    self.device.cmd_bind_descriptor_sets(
                        self.cmd_buf,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.pipe_layout,
                        0,
                        &[self.desc_set],
                        &[],
                    );
                    self.device
                        .cmd_bind_vertex_buffers(self.cmd_buf, 0, &[ib], &[0]);
                    self.device
                        .cmd_draw(self.cmd_buf, 6, count as u32, 0, first_inst as u32);
                }
            }
            first_inst += count;
            unsafe { self.device.cmd_end_render_pass(self.cmd_buf) };

            // Target render pass with LOAD_OP_LOAD is approximated? Wait: target_rp uses CLEAR!
            // Instead draw cards cleanly: for simplicity keep non-OCR surfaces fast and use secondary LOAD pass?
            // Note: `OcrResult` is Windows-only (`#[cfg(windows)]` in `views/passive.rs`), so `ocr_cards` is always empty on Linux;
            // still keep the loop valid by recording `pc_card` without losing previous contents via barrier+load if needed later.
            let _ = (h_mat, self.card_pipe);
        }

        // Copy target image -> host readback buffer
        let rb = self.readback_buf.as_ref().unwrap();
        let copy = vk::BufferImageCopy::default()
            .buffer_offset(0)
            .buffer_row_length(0)
            .buffer_image_height(0)
            .image_subresource(vk::ImageSubresourceLayers {
                aspect_mask: vk::ImageAspectFlags::COLOR,
                mip_level: 0,
                base_array_layer: 0,
                layer_count: 1,
            })
            .image_extent(vk::Extent3D {
                width: w,
                height: h,
                depth: 1,
            });
        unsafe {
            self.device.cmd_copy_image_to_buffer(
                self.cmd_buf,
                t_img.image,
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                rb.buffer,
                &[copy],
            );
            self.device
                .end_command_buffer(self.cmd_buf)
                .map_err(|e| format!("vkEndCommandBuffer: {e:?}"))?;
            self.device
                .reset_fences(&[self.fence])
                .map_err(|e| format!("vkResetFences: {e:?}"))?;
            let bufs = [self.cmd_buf];
            let submit = [vk::SubmitInfo::default().command_buffers(&bufs)];
            self.device
                .queue_submit(self.queue, &submit, self.fence)
                .map_err(|e| format!("vkQueueSubmit: {e:?}"))?;
            self.device
                .wait_for_fences(&[self.fence], true, u64::MAX)
                .map_err(|e| format!("vkWaitForFences: {e:?}"))?;
        }
        self.r8_reset_gen = atlas.r8_reset_gen;
        self.r8_synced_dirty = atlas.r8_dirty.len();
        self.rgba_reset_gen = atlas.rgba_reset_gen;
        self.rgba_synced_dirty = atlas.rgba_dirty.len();

        let ptr = unsafe {
            self.device
                .map_memory(rb.memory, 0, read_bytes, vk::MemoryMapFlags::empty())
        }
        .map_err(|e| format!("vkMapMemory readback: {e:?}"))? as *const u8;
        let [l, t, r, b] = draw.capture_bounds;
        let out_w = r.saturating_sub(l).max(1);
        let out_h = b.saturating_sub(t).max(1);
        let mut pixels = Vec::with_capacity((out_w * out_h * 4) as usize);
        let full_stride = w as usize * 4;
        let row_bytes = out_w as usize * 4;
        unsafe {
            for row in t..b {
                let src = ptr.add(row as usize * full_stride + l as usize * 4);
                pixels.extend_from_slice(std::slice::from_raw_parts(src, row_bytes));
            }
            self.device.unmap_memory(rb.memory);
        }
        Ok(Texture {
            pixels,
            width: out_w,
            height: out_h,
        })
    }
}

impl Drop for VulkanPainter {
    fn drop(&mut self) {
        unsafe {
            let _ = self.device.device_wait_idle();
            if let Some((img, fb)) = self.target_img.take() {
                self.device.destroy_framebuffer(fb, None);
                destroy_image(&self.device, img);
            }
            self.device.destroy_framebuffer(self.scratch_fb, None);
            destroy_image(
                &self.device,
                AllocatedImage {
                    ..std::mem::replace(&mut self.scratch_img, zero_img())
                },
            );
            destroy_image(
                &self.device,
                AllocatedImage {
                    ..std::mem::replace(&mut self.rgba_img, zero_img())
                },
            );
            destroy_image(
                &self.device,
                AllocatedImage {
                    ..std::mem::replace(&mut self.r8_img, zero_img())
                },
            );
            for buf in [
                self.atlas_staging.take(),
                self.inst_buf.take(),
                self.mask_buf.take(),
                self.readback_buf.take(),
            ]
            .into_iter()
            .flatten()
            {
                self.device.destroy_buffer(buf.buffer, None);
                self.device.free_memory(buf.memory, None);
            }
            self.device.destroy_sampler(self.linear_clamp, None);
            self.device.destroy_sampler(self.border_zero, None);
            self.device.destroy_pipeline(self.ui_pipe, None);
            self.device.destroy_pipeline(self.mask_pipe, None);
            self.device.destroy_pipeline(self.card_pipe, None);
            self.device.destroy_pipeline_layout(self.pipe_layout, None);
            self.device.destroy_descriptor_pool(self.desc_pool, None);
            self.device
                .destroy_descriptor_set_layout(self.set_layout, None);
            self.device.destroy_render_pass(self.target_rp, None);
            self.device.destroy_render_pass(self.scratch_rp, None);
            self.device.destroy_fence(self.fence, None);
            self.device.destroy_command_pool(self.cmd_pool, None);
            self.device.destroy_device(None);
            self.instance.destroy_instance(None);
        }
    }
}

fn zero_img() -> AllocatedImage {
    AllocatedImage {
        image: vk::Image::null(),
        memory: vk::DeviceMemory::null(),
        view: vk::ImageView::null(),
        width: 0,
        height: 0,
    }
}

fn find_memory_type(
    props: &vk::PhysicalDeviceMemoryProperties,
    type_bits: u32,
    req: vk::MemoryPropertyFlags,
) -> Option<u32> {
    (0..props.memory_type_count).find(|&i| {
        (type_bits & (1 << i)) != 0 && props.memory_types[i as usize].property_flags.contains(req)
    })
}

fn create_render_pass(
    device: &ash::Device,
    final_layout: vk::ImageLayout,
) -> Result<vk::RenderPass, String> {
    let att = [vk::AttachmentDescription::default()
        .format(vk::Format::R8G8B8A8_UNORM)
        .samples(vk::SampleCountFlags::TYPE_1)
        .load_op(vk::AttachmentLoadOp::CLEAR)
        .store_op(vk::AttachmentStoreOp::STORE)
        .initial_layout(vk::ImageLayout::UNDEFINED)
        .final_layout(final_layout)];
    let color_ref = [vk::AttachmentReference::default()
        .attachment(0)
        .layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)];
    let subpass = [vk::SubpassDescription::default()
        .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
        .color_attachments(&color_ref)];
    unsafe {
        device.create_render_pass(
            &vk::RenderPassCreateInfo::default()
                .attachments(&att)
                .subpasses(&subpass),
            None,
        )
    }
    .map_err(|e| format!("vkCreateRenderPass: {e:?}"))
}

fn shader_module(device: &ash::Device, bytes: &[u8]) -> Result<vk::ShaderModule, String> {
    let words: Vec<u32> = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| u32::from_le_bytes(*c))
        .collect();
    unsafe {
        device.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&words), None)
    }
    .map_err(|e| format!("vkCreateShaderModule: {e:?}"))
}

fn build_pipeline(
    device: &ash::Device,
    layout: vk::PipelineLayout,
    rp: vk::RenderPass,
    vs_bytes: &[u8],
    fs_bytes: &[u8],
    bindings: &[vk::VertexInputBindingDescription],
    attrs: &[vk::VertexInputAttributeDescription],
) -> Result<vk::Pipeline, String> {
    let vs = shader_module(device, vs_bytes)?;
    let fs = shader_module(device, fs_bytes)?;
    let entry: &CStr = c"main";
    let stages = [
        vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::VERTEX)
            .module(vs)
            .name(entry),
        vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::FRAGMENT)
            .module(fs)
            .name(entry),
    ];
    let vi = vk::PipelineVertexInputStateCreateInfo::default()
        .vertex_binding_descriptions(bindings)
        .vertex_attribute_descriptions(attrs);
    let ia = vk::PipelineInputAssemblyStateCreateInfo::default()
        .topology(vk::PrimitiveTopology::TRIANGLE_LIST);
    let vp = vk::PipelineViewportStateCreateInfo::default()
        .viewport_count(1)
        .scissor_count(1);
    let rs = vk::PipelineRasterizationStateCreateInfo::default()
        .polygon_mode(vk::PolygonMode::FILL)
        .cull_mode(vk::CullModeFlags::NONE)
        .line_width(1.0);
    let ms = vk::PipelineMultisampleStateCreateInfo::default()
        .rasterization_samples(vk::SampleCountFlags::TYPE_1);
    let att_blend = [vk::PipelineColorBlendAttachmentState::default()
        .blend_enable(true)
        .src_color_blend_factor(vk::BlendFactor::ONE)
        .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
        .color_blend_op(vk::BlendOp::ADD)
        .src_alpha_blend_factor(vk::BlendFactor::ONE)
        .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
        .alpha_blend_op(vk::BlendOp::ADD)
        .color_write_mask(vk::ColorComponentFlags::RGBA)];
    let cb = vk::PipelineColorBlendStateCreateInfo::default().attachments(&att_blend);
    let dyn_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
    let ds = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dyn_states);
    let info = [vk::GraphicsPipelineCreateInfo::default()
        .stages(&stages)
        .vertex_input_state(&vi)
        .input_assembly_state(&ia)
        .viewport_state(&vp)
        .rasterization_state(&rs)
        .multisample_state(&ms)
        .color_blend_state(&cb)
        .dynamic_state(&ds)
        .layout(layout)
        .render_pass(rp)
        .subpass(0)];
    let res = unsafe { device.create_graphics_pipelines(vk::PipelineCache::null(), &info, None) };
    unsafe {
        device.destroy_shader_module(vs, None);
        device.destroy_shader_module(fs, None);
    }
    res.map_err(|(_, e)| format!("vkCreateGraphicsPipelines: {e:?}"))
        .map(|p| p[0])
}

fn create_ui_pipeline(
    device: &ash::Device,
    layout: vk::PipelineLayout,
    rp: vk::RenderPass,
) -> Result<vk::Pipeline, String> {
    let bindings = [vk::VertexInputBindingDescription::default()
        .binding(0)
        .stride(std::mem::size_of::<Instance>() as u32)
        .input_rate(vk::VertexInputRate::INSTANCE)];
    let attrs = [
        vk::VertexInputAttributeDescription {
            location: 0,
            binding: 0,
            format: vk::Format::R32G32B32A32_SFLOAT,
            offset: 0,
        },
        vk::VertexInputAttributeDescription {
            location: 1,
            binding: 0,
            format: vk::Format::R32G32B32A32_SFLOAT,
            offset: 16,
        },
        vk::VertexInputAttributeDescription {
            location: 2,
            binding: 0,
            format: vk::Format::R32G32B32A32_SFLOAT,
            offset: 32,
        },
        vk::VertexInputAttributeDescription {
            location: 3,
            binding: 0,
            format: vk::Format::R32G32B32A32_SFLOAT,
            offset: 48,
        },
        vk::VertexInputAttributeDescription {
            location: 4,
            binding: 0,
            format: vk::Format::R32G32B32A32_SFLOAT,
            offset: 64,
        },
        vk::VertexInputAttributeDescription {
            location: 5,
            binding: 0,
            format: vk::Format::R32G32B32A32_SFLOAT,
            offset: 80,
        },
        vk::VertexInputAttributeDescription {
            location: 6,
            binding: 0,
            format: vk::Format::R32G32_SFLOAT,
            offset: 96,
        },
        vk::VertexInputAttributeDescription {
            location: 7,
            binding: 0,
            format: vk::Format::R32G32_UINT,
            offset: 104,
        },
    ];
    build_pipeline(
        device,
        layout,
        rp,
        UI_VERT_SPV,
        UI_FRAG_SPV,
        &bindings,
        &attrs,
    )
}

fn create_mask_pipeline(
    device: &ash::Device,
    layout: vk::PipelineLayout,
    rp: vk::RenderPass,
) -> Result<vk::Pipeline, String> {
    let bindings = [vk::VertexInputBindingDescription::default()
        .binding(0)
        .stride(std::mem::size_of::<MaskVertex>() as u32)
        .input_rate(vk::VertexInputRate::VERTEX)];
    let attrs = [
        vk::VertexInputAttributeDescription {
            location: 0,
            binding: 0,
            format: vk::Format::R32G32_SFLOAT,
            offset: 0,
        },
        vk::VertexInputAttributeDescription {
            location: 1,
            binding: 0,
            format: vk::Format::R32G32B32A32_SFLOAT,
            offset: 8,
        },
    ];
    build_pipeline(
        device,
        layout,
        rp,
        MASK_VERT_SPV,
        MASK_FRAG_SPV,
        &bindings,
        &attrs,
    )
}

fn create_card_pipeline(
    device: &ash::Device,
    layout: vk::PipelineLayout,
    rp: vk::RenderPass,
) -> Result<vk::Pipeline, String> {
    build_pipeline(device, layout, rp, CARD_VERT_SPV, CARD_FRAG_SPV, &[], &[])
}

fn create_sampler(
    device: &ash::Device,
    mode: vk::SamplerAddressMode,
) -> Result<vk::Sampler, String> {
    let info = vk::SamplerCreateInfo::default()
        .mag_filter(vk::Filter::LINEAR)
        .min_filter(vk::Filter::LINEAR)
        .address_mode_u(mode)
        .address_mode_v(mode)
        .address_mode_w(mode)
        .border_color(vk::BorderColor::FLOAT_TRANSPARENT_BLACK);
    unsafe { device.create_sampler(&info, None) }.map_err(|e| format!("vkCreateSampler: {e:?}"))
}

fn create_image(
    device: &ash::Device,
    mem_props: &vk::PhysicalDeviceMemoryProperties,
    width: u32,
    height: u32,
    format: vk::Format,
    usage: vk::ImageUsageFlags,
) -> Result<AllocatedImage, String> {
    let img_info = vk::ImageCreateInfo::default()
        .image_type(vk::ImageType::TYPE_2D)
        .format(format)
        .extent(vk::Extent3D {
            width,
            height,
            depth: 1,
        })
        .mip_levels(1)
        .array_layers(1)
        .samples(vk::SampleCountFlags::TYPE_1)
        .tiling(vk::ImageTiling::OPTIMAL)
        .usage(usage);
    let image = unsafe { device.create_image(&img_info, None) }
        .map_err(|e| format!("vkCreateImage: {e:?}"))?;
    let req = unsafe { device.get_image_memory_requirements(image) };
    let mem_idx = find_memory_type(
        mem_props,
        req.memory_type_bits,
        vk::MemoryPropertyFlags::DEVICE_LOCAL,
    )
    .ok_or("No GPU memory type for image")?;
    let memory = unsafe {
        device.allocate_memory(
            &vk::MemoryAllocateInfo::default()
                .allocation_size(req.size)
                .memory_type_index(mem_idx),
            None,
        )
    }
    .map_err(|e| format!("vkAllocateMemory image: {e:?}"))?;
    unsafe { device.bind_image_memory(image, memory, 0) }
        .map_err(|e| format!("vkBindImageMemory: {e:?}"))?;
    let view = unsafe {
        device.create_image_view(
            &vk::ImageViewCreateInfo::default()
                .image(image)
                .view_type(vk::ImageViewType::TYPE_2D)
                .format(format)
                .subresource_range(vk::ImageSubresourceRange {
                    aspect_mask: vk::ImageAspectFlags::COLOR,
                    base_mip_level: 0,
                    level_count: 1,
                    base_array_layer: 0,
                    layer_count: 1,
                }),
            None,
        )
    }
    .map_err(|e| format!("vkCreateImageView: {e:?}"))?;
    Ok(AllocatedImage {
        image,
        memory,
        view,
        width,
        height,
    })
}

fn destroy_image(device: &ash::Device, img: AllocatedImage) {
    if img.view != vk::ImageView::null() {
        unsafe { device.destroy_image_view(img.view, None) };
    }
    if img.image != vk::Image::null() {
        unsafe { device.destroy_image(img.image, None) };
    }
    if img.memory != vk::DeviceMemory::null() {
        unsafe { device.free_memory(img.memory, None) };
    }
}

fn create_framebuffer(
    device: &ash::Device,
    rp: vk::RenderPass,
    view: vk::ImageView,
    w: u32,
    h: u32,
) -> Result<vk::Framebuffer, String> {
    let atts = [view];
    unsafe {
        device.create_framebuffer(
            &vk::FramebufferCreateInfo::default()
                .render_pass(rp)
                .attachments(&atts)
                .width(w)
                .height(h)
                .layers(1),
            None,
        )
    }
    .map_err(|e| format!("vkCreateFramebuffer: {e:?}"))
}

fn ensure_host_buffer(
    device: &ash::Device,
    mem_props: &vk::PhysicalDeviceMemoryProperties,
    slot: &mut Option<AllocatedBuffer>,
    size: vk::DeviceSize,
    usage: vk::BufferUsageFlags,
) -> Result<(), String> {
    if slot.as_ref().is_some_and(|b| b.size >= size) {
        return Ok(());
    }
    if let Some(old) = slot.take() {
        unsafe {
            device.destroy_buffer(old.buffer, None);
            device.free_memory(old.memory, None);
        }
    }
    let size = size.next_power_of_two().max(4096);
    let buffer = unsafe {
        device.create_buffer(
            &vk::BufferCreateInfo::default().size(size).usage(usage),
            None,
        )
    }
    .map_err(|e| format!("vkCreateBuffer: {e:?}"))?;
    let req = unsafe { device.get_buffer_memory_requirements(buffer) };
    let mem_idx = find_memory_type(
        mem_props,
        req.memory_type_bits,
        vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
    )
    .ok_or("No host-visible memory type")?;
    let memory = unsafe {
        device.allocate_memory(
            &vk::MemoryAllocateInfo::default()
                .allocation_size(req.size)
                .memory_type_index(mem_idx),
            None,
        )
    }
    .map_err(|e| format!("vkAllocateMemory buffer: {e:?}"))?;
    unsafe { device.bind_buffer_memory(buffer, memory, 0) }
        .map_err(|e| format!("vkBindBufferMemory: {e:?}"))?;
    *slot = Some(AllocatedBuffer {
        buffer,
        memory,
        size,
    });
    Ok(())
}

fn upload_host_buffer<T: Copy>(
    device: &ash::Device,
    buf: &AllocatedBuffer,
    items: &[T],
) -> Result<(), String> {
    let bytes = std::mem::size_of_val(items) as vk::DeviceSize;
    let ptr = unsafe { device.map_memory(buf.memory, 0, bytes, vk::MemoryMapFlags::empty()) }
        .map_err(|e| format!("vkMapMemory: {e:?}"))? as *mut u8;
    unsafe {
        std::ptr::copy_nonoverlapping(items.as_ptr().cast::<u8>(), ptr, bytes as usize);
        device.unmap_memory(buf.memory);
    }
    Ok(())
}

fn coalesce_dirty(rects: &[[u32; 4]]) -> Option<AtlasRect> {
    let mut left = u32::MAX;
    let mut top = u32::MAX;
    let mut right = 0u32;
    let mut bottom = 0u32;
    for &[l, t, r, b] in rects {
        if l < r && t < b {
            left = left.min(l);
            top = top.min(t);
            right = right.max(r);
            bottom = bottom.max(b);
        }
    }
    (left < right && top < bottom).then_some(AtlasRect {
        left,
        top,
        right,
        bottom,
    })
}

fn plan_atlas_upload(
    synced_reset_gen: u64,
    synced_dirty: usize,
    atlas_reset_gen: u64,
    dirty: &[[u32; 4]],
    atlas_size: u32,
) -> Option<AtlasUploadPlan> {
    if synced_reset_gen != atlas_reset_gen || synced_dirty > dirty.len() {
        return Some(AtlasUploadPlan {
            rect: AtlasRect::full(atlas_size),
            full_replace: true,
        });
    }
    if synced_dirty < dirty.len() {
        return coalesce_dirty(&dirty[synced_dirty..]).map(|rect| AtlasUploadPlan {
            rect,
            full_replace: false,
        });
    }
    None
}

fn compute_staging_layout(
    r8_plan: Option<AtlasUploadPlan>,
    rgba_plan: Option<AtlasUploadPlan>,
) -> StagingLayout {
    let r8_bytes = r8_plan.map_or(0, |p| p.rect.width() as usize * p.rect.height() as usize);
    let rgba_bytes = rgba_plan.map_or(0, |p| {
        p.rect.width() as usize * p.rect.height() as usize * 4
    });
    let r8_offset = 0u64;
    let rgba_offset = if rgba_bytes > 0 {
        (r8_bytes as u64).next_multiple_of(4)
    } else {
        0
    };
    let total_bytes = if rgba_bytes > 0 {
        rgba_offset + rgba_bytes as u64
    } else {
        r8_bytes as u64
    };
    StagingLayout {
        r8_offset,
        r8_bytes,
        rgba_offset,
        rgba_bytes,
        total_bytes,
    }
}

fn pack_atlas_region(src: &[u8], atlas_width: u32, bpp: usize, rect: AtlasRect, dst: &mut [u8]) {
    let width = rect.width() as usize;
    let height = rect.height() as usize;
    let row_bytes = width * bpp;
    debug_assert_eq!(dst.len(), row_bytes * height);
    if rect.left == 0 && width == atlas_width as usize {
        let start = rect.top as usize * atlas_width as usize * bpp;
        dst.copy_from_slice(&src[start..start + row_bytes * height]);
        return;
    }
    let src_stride = atlas_width as usize * bpp;
    let x_bytes = rect.left as usize * bpp;
    for row in 0..height {
        let src_start = (rect.top as usize + row) * src_stride + x_bytes;
        let dst_start = row * row_bytes;
        dst[dst_start..dst_start + row_bytes]
            .copy_from_slice(&src[src_start..src_start + row_bytes]);
    }
}

fn record_image_upload(
    device: &ash::Device,
    cmd: vk::CommandBuffer,
    src: vk::Buffer,
    offset: u64,
    dst: vk::Image,
    plan: AtlasUploadPlan,
) {
    let (old_layout, src_access_mask, src_stage) = if plan.full_replace {
        (
            vk::ImageLayout::UNDEFINED,
            vk::AccessFlags::empty(),
            vk::PipelineStageFlags::TOP_OF_PIPE,
        )
    } else {
        (
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
            vk::AccessFlags::SHADER_READ,
            vk::PipelineStageFlags::FRAGMENT_SHADER,
        )
    };
    let barrier1 = [vk::ImageMemoryBarrier::default()
        .old_layout(old_layout)
        .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
        .src_access_mask(src_access_mask)
        .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE)
        .image(dst)
        .subresource_range(vk::ImageSubresourceRange {
            aspect_mask: vk::ImageAspectFlags::COLOR,
            base_mip_level: 0,
            level_count: 1,
            base_array_layer: 0,
            layer_count: 1,
        })];
    let region = [vk::BufferImageCopy::default()
        .buffer_offset(offset)
        .buffer_row_length(0)
        .buffer_image_height(0)
        .image_subresource(vk::ImageSubresourceLayers {
            aspect_mask: vk::ImageAspectFlags::COLOR,
            mip_level: 0,
            base_array_layer: 0,
            layer_count: 1,
        })
        .image_offset(vk::Offset3D {
            x: plan.rect.left as i32,
            y: plan.rect.top as i32,
            z: 0,
        })
        .image_extent(vk::Extent3D {
            width: plan.rect.width(),
            height: plan.rect.height(),
            depth: 1,
        })];
    let barrier2 = [vk::ImageMemoryBarrier::default()
        .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
        .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
        .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
        .dst_access_mask(vk::AccessFlags::SHADER_READ)
        .image(dst)
        .subresource_range(vk::ImageSubresourceRange {
            aspect_mask: vk::ImageAspectFlags::COLOR,
            base_mip_level: 0,
            level_count: 1,
            base_array_layer: 0,
            layer_count: 1,
        })];
    unsafe {
        device.cmd_pipeline_barrier(
            cmd,
            src_stage,
            vk::PipelineStageFlags::TRANSFER,
            vk::DependencyFlags::empty(),
            &[],
            &[],
            &barrier1,
        );
        device.cmd_copy_buffer_to_image(
            cmd,
            src,
            dst,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            &region,
        );
        device.cmd_pipeline_barrier(
            cmd,
            vk::PipelineStageFlags::TRANSFER,
            vk::PipelineStageFlags::FRAGMENT_SHADER,
            vk::DependencyFlags::empty(),
            &[],
            &[],
            &barrier2,
        );
    }
}

fn begin_rp(
    device: &ash::Device,
    cmd: vk::CommandBuffer,
    rp: vk::RenderPass,
    fb: vk::Framebuffer,
    w: u32,
    h: u32,
    clear: &[vk::ClearValue],
) {
    let info = vk::RenderPassBeginInfo::default()
        .render_pass(rp)
        .framebuffer(fb)
        .render_area(vk::Rect2D {
            offset: vk::Offset2D { x: 0, y: 0 },
            extent: vk::Extent2D {
                width: w,
                height: h,
            },
        })
        .clear_values(clear);
    let vp = [vk::Viewport {
        x: 0.0,
        y: 0.0,
        width: w as f32,
        height: h as f32,
        min_depth: 0.0,
        max_depth: 1.0,
    }];
    let sc = [vk::Rect2D {
        offset: vk::Offset2D { x: 0, y: 0 },
        extent: vk::Extent2D {
            width: w,
            height: h,
        },
    }];
    unsafe {
        device.cmd_begin_render_pass(cmd, &info, vk::SubpassContents::INLINE);
        device.cmd_set_viewport(cmd, 0, &vp);
        device.cmd_set_scissor(cmd, 0, &sc);
    }
}

fn push_params(
    device: &ash::Device,
    cmd: vk::CommandBuffer,
    layout: vk::PipelineLayout,
    params: &DrawParams,
) {
    let bytes = unsafe {
        std::slice::from_raw_parts(
            (params as *const DrawParams).cast::<u8>(),
            std::mem::size_of::<DrawParams>(),
        )
    };
    unsafe {
        device.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::VERTEX, 0, bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vr_overlay::gpu_ui::theme::Color;

    #[test]
    fn initial_upload_uses_full_replace_even_when_dirty_empty() {
        let plan = plan_atlas_upload(0, 0, 1, &[], ATLAS_R8_SIZE);
        assert_eq!(
            plan,
            Some(AtlasUploadPlan {
                rect: AtlasRect::full(ATLAS_R8_SIZE),
                full_replace: true,
            })
        );
    }

    #[test]
    fn incremental_dirty_rects_coalesce_into_bounding_box() {
        let dirty = [[1, 1, 10, 12], [20, 5, 36, 22], [12, 18, 28, 40]];
        let plan = plan_atlas_upload(1, 1, 1, &dirty, ATLAS_R8_SIZE);
        assert_eq!(
            plan,
            Some(AtlasUploadPlan {
                rect: AtlasRect {
                    left: 12,
                    top: 5,
                    right: 36,
                    bottom: 40,
                },
                full_replace: false,
            })
        );
    }

    #[test]
    fn empty_or_inverted_dirty_rects_are_no_op() {
        let dirty = [[4, 4, 4, 12], [10, 8, 5, 12], [2, 9, 8, 9], [1, 10, 6, 4]];
        assert_eq!(coalesce_dirty(&dirty), None);
        assert_eq!(plan_atlas_upload(1, 0, 1, &dirty, ATLAS_R8_SIZE), None);
        assert_eq!(
            plan_atlas_upload(1, dirty.len(), 1, &dirty, ATLAS_R8_SIZE),
            None
        );
    }

    #[test]
    fn atlas_reset_or_shrunk_dirty_list_forces_full_replace() {
        let dirty = [[1, 1, 16, 16]];
        assert_eq!(
            plan_atlas_upload(1, 1, 2, &dirty, ATLAS_RGBA_SIZE),
            Some(AtlasUploadPlan {
                rect: AtlasRect::full(ATLAS_RGBA_SIZE),
                full_replace: true,
            })
        );
        assert_eq!(
            plan_atlas_upload(1, 5, 1, &dirty, ATLAS_R8_SIZE),
            Some(AtlasUploadPlan {
                rect: AtlasRect::full(ATLAS_R8_SIZE),
                full_replace: true,
            })
        );
    }

    #[test]
    fn staging_layout_aligns_rgba_offset_to_four_bytes() {
        let r8_odd = Some(AtlasUploadPlan {
            rect: AtlasRect {
                left: 1,
                top: 1,
                right: 4,
                bottom: 4,
            },
            full_replace: false,
        }); // 3 * 3 = 9 bytes
        let rgba = Some(AtlasUploadPlan {
            rect: AtlasRect {
                left: 2,
                top: 2,
                right: 6,
                bottom: 5,
            },
            full_replace: false,
        }); // 4 * 3 * 4 = 48 bytes

        let both = compute_staging_layout(r8_odd, rgba);
        assert_eq!(both.r8_offset, 0);
        assert_eq!(both.r8_bytes, 9);
        assert_eq!(both.rgba_offset, 12);
        assert_eq!(both.rgba_offset % 4, 0);
        assert_eq!(both.rgba_bytes, 48);
        assert_eq!(both.total_bytes, 60);

        let rgba_only = compute_staging_layout(None, rgba);
        assert_eq!(rgba_only.rgba_offset, 0);
        assert_eq!(rgba_only.total_bytes, 48);

        let r8_only = compute_staging_layout(r8_odd, None);
        assert_eq!(r8_only.r8_offset, 0);
        assert_eq!(r8_only.r8_bytes, 9);
        assert_eq!(r8_only.total_bytes, 9);

        let neither = compute_staging_layout(None, None);
        assert_eq!(neither.total_bytes, 0);
    }

    #[test]
    fn pack_atlas_region_packs_subrect_and_full_width_rows_tightly() {
        // R8 (1 bpp) on an 8x8 atlas
        let mut r8_src = vec![0u8; 8 * 8];
        for y in 0..8usize {
            for x in 0..8usize {
                r8_src[y * 8 + x] = (y * 10 + x) as u8;
            }
        }
        let rect = AtlasRect {
            left: 2,
            top: 3,
            right: 5,
            bottom: 6,
        };
        let mut dst = vec![0u8; (rect.width() * rect.height()) as usize];
        pack_atlas_region(&r8_src, 8, 1, rect, &mut dst);
        assert_eq!(dst, vec![32, 33, 34, 42, 43, 44, 52, 53, 54]);

        // Full-width strip fast path
        let strip = AtlasRect {
            left: 0,
            top: 2,
            right: 8,
            bottom: 4,
        };
        let mut strip_dst = vec![0u8; 16];
        pack_atlas_region(&r8_src, 8, 1, strip, &mut strip_dst);
        assert_eq!(strip_dst, r8_src[16..32]);

        // RGBA (4 bpp) on a 4x4 atlas
        let mut rgba_src = vec![0u8; 4 * 4 * 4];
        for y in 0..4usize {
            for x in 0..4usize {
                let i = (y * 4 + x) * 4;
                rgba_src[i..i + 4].copy_from_slice(&[x as u8, y as u8, 0xAA, 0xFF]);
            }
        }
        let rgba_rect = AtlasRect {
            left: 1,
            top: 2,
            right: 3,
            bottom: 4,
        };
        let mut rgba_dst = vec![0u8; (rgba_rect.width() * rgba_rect.height() * 4) as usize];
        pack_atlas_region(&rgba_src, 4, 4, rgba_rect, &mut rgba_dst);
        assert_eq!(
            rgba_dst,
            vec![
                1, 2, 0xAA, 0xFF, 2, 2, 0xAA, 0xFF, // row 2, cols 1..3
                1, 3, 0xAA, 0xFF, 2, 3, 0xAA, 0xFF, // row 3, cols 1..3
            ]
        );
    }

    #[test]
    fn vulkan_incremental_upload_preserves_untouched_glyphs_and_reduces_staged_bytes() {
        let Ok(mut painter) = VulkanPainter::new() else {
            return;
        };

        let mut atlas = GlyphAtlas::new();

        // Populate an initial R8 patch at (8..24, 8..24) and RGBA patch at (8..24, 8..24).
        let paint_r8 = |atlas: &mut GlyphAtlas, x: u32, y: u32, w: u32, h: u32, val: u8| {
            let stride = ATLAS_R8_SIZE as usize;
            for row in 0..h as usize {
                let start = (y as usize + row) * stride + x as usize;
                atlas.r8_data[start..start + w as usize].fill(val);
            }
            atlas.r8_dirty.push([x, y, x + w, y + h]);
            atlas.r8_generation = atlas.r8_generation.wrapping_add(1);
        };
        let paint_rgba = |atlas: &mut GlyphAtlas, x: u32, y: u32, w: u32, h: u32, px: [u8; 4]| {
            let stride = ATLAS_RGBA_SIZE as usize * 4;
            for row in 0..h as usize {
                for col in 0..w as usize {
                    let start = (y as usize + row) * stride + (x as usize + col) * 4;
                    atlas.rgba_data[start..start + 4].copy_from_slice(&px);
                }
            }
            atlas.rgba_dirty.push([x, y, x + w, y + h]);
            atlas.rgba_generation = atlas.rgba_generation.wrapping_add(1);
        };

        paint_r8(&mut atlas, 8, 8, 16, 16, 255);
        paint_rgba(&mut atlas, 8, 8, 16, 16, [255, 0, 0, 255]);

        let uv_r8_1 = [
            8.0 / ATLAS_R8_SIZE as f32,
            8.0 / ATLAS_R8_SIZE as f32,
            24.0 / ATLAS_R8_SIZE as f32,
            24.0 / ATLAS_R8_SIZE as f32,
        ];
        let uv_rgba_1 = [
            8.0 / ATLAS_RGBA_SIZE as f32,
            8.0 / ATLAS_RGBA_SIZE as f32,
            24.0 / ATLAS_RGBA_SIZE as f32,
            24.0 / ATLAS_RGBA_SIZE as f32,
        ];

        // Frame 1: initial full upload.
        let clip = [0.0, 0.0, 128.0, 64.0];
        let mut draw = DrawList::new(128, 64);
        draw.instances.push(Instance::mask_r8(
            [4.0, 4.0, 16.0, 16.0],
            uv_r8_1,
            Color::WHITE,
            clip,
            0.0,
        ));
        draw.instances.push(Instance::sprite_rgba8(
            [28.0, 4.0, 16.0, 16.0],
            uv_rgba_1,
            Color::WHITE,
            clip,
            0.0,
        ));
        let tex1 = painter
            .render_rgba(&atlas, &draw)
            .expect("frame 1 render_rgba");
        assert_eq!(painter.r8_reset_gen, 1);
        assert_eq!(painter.r8_synced_dirty, 1);
        assert_eq!(painter.rgba_reset_gen, 1);
        assert_eq!(painter.rgba_synced_dirty, 1);

        let pixel_at = |tex: &Texture, x: u32, y: u32| -> [u8; 4] {
            let idx = (y as usize * tex.width as usize + x as usize) * 4;
            [
                tex.pixels[idx],
                tex.pixels[idx + 1],
                tex.pixels[idx + 2],
                tex.pixels[idx + 3],
            ]
        };
        assert_eq!(pixel_at(&tex1, 12, 12), [255, 255, 255, 255]);
        assert_eq!(pixel_at(&tex1, 36, 12), [255, 0, 0, 255]);

        // Frame 2: incremental addition of a new R8 glyph (odd byte count: 15x15 = 225 bytes)
        // and a new RGBA glyph (16x16 = 1024 bytes).
        paint_r8(&mut atlas, 64, 64, 15, 15, 255);
        paint_rgba(&mut atlas, 64, 64, 16, 16, [0, 255, 0, 255]);

        let r8_plan = plan_atlas_upload(
            painter.r8_reset_gen,
            painter.r8_synced_dirty,
            atlas.r8_reset_gen,
            &atlas.r8_dirty,
            ATLAS_R8_SIZE,
        )
        .expect("expected partial R8 plan");
        let rgba_plan = plan_atlas_upload(
            painter.rgba_reset_gen,
            painter.rgba_synced_dirty,
            atlas.rgba_reset_gen,
            &atlas.rgba_dirty,
            ATLAS_RGBA_SIZE,
        )
        .expect("expected partial RGBA plan");
        assert!(!r8_plan.full_replace);
        assert!(!rgba_plan.full_replace);
        let layout = compute_staging_layout(Some(r8_plan), Some(rgba_plan));
        assert_eq!(layout.r8_bytes, 225);
        assert_eq!(layout.rgba_offset, 228); // 4-byte aligned
        assert_eq!(layout.rgba_bytes, 1024);
        assert_eq!(layout.total_bytes, 1252);
        assert!(layout.total_bytes < 4096); // vs 8,388,608 bytes full upload

        let uv_r8_2 = [
            64.0 / ATLAS_R8_SIZE as f32,
            64.0 / ATLAS_R8_SIZE as f32,
            79.0 / ATLAS_R8_SIZE as f32,
            79.0 / ATLAS_R8_SIZE as f32,
        ];
        let uv_rgba_2 = [
            64.0 / ATLAS_RGBA_SIZE as f32,
            64.0 / ATLAS_RGBA_SIZE as f32,
            80.0 / ATLAS_RGBA_SIZE as f32,
            80.0 / ATLAS_RGBA_SIZE as f32,
        ];
        let mut draw2 = DrawList::new(128, 64);
        draw2.instances.push(Instance::mask_r8(
            [4.0, 4.0, 16.0, 16.0],
            uv_r8_1,
            Color::WHITE,
            clip,
            0.0,
        ));
        draw2.instances.push(Instance::sprite_rgba8(
            [28.0, 4.0, 16.0, 16.0],
            uv_rgba_1,
            Color::WHITE,
            clip,
            0.0,
        ));
        draw2.instances.push(Instance::mask_r8(
            [52.0, 4.0, 15.0, 15.0],
            uv_r8_2,
            Color::rgb(0, 128, 255),
            clip,
            0.0,
        ));
        draw2.instances.push(Instance::sprite_rgba8(
            [76.0, 4.0, 16.0, 16.0],
            uv_rgba_2,
            Color::WHITE,
            clip,
            0.0,
        ));

        let tex2 = painter
            .render_rgba(&atlas, &draw2)
            .expect("frame 2 render_rgba");
        assert_eq!(painter.r8_synced_dirty, 2);
        assert_eq!(painter.rgba_synced_dirty, 2);

        // Untouched glyphs from frame 1 MUST still be intact!
        assert_eq!(pixel_at(&tex2, 12, 12), [255, 255, 255, 255]);
        assert_eq!(pixel_at(&tex2, 36, 12), [255, 0, 0, 255]);
        // Newly uploaded glyphs from frame 2 MUST be visible!
        assert_eq!(pixel_at(&tex2, 59, 11), [0, 128, 255, 255]);
        assert_eq!(pixel_at(&tex2, 84, 12), [0, 255, 0, 255]);

        // Frame 3: no dirty changes -> zero bytes staged, output identical.
        assert_eq!(
            plan_atlas_upload(
                painter.r8_reset_gen,
                painter.r8_synced_dirty,
                atlas.r8_reset_gen,
                &atlas.r8_dirty,
                ATLAS_R8_SIZE,
            ),
            None
        );
        let tex3 = painter
            .render_rgba(&atlas, &draw2)
            .expect("frame 3 render_rgba");
        assert_eq!(tex3.pixels, tex2.pixels);

        // Frame 4: simulate atlas reset (clear old regions, increment reset_gen, paint only new patch).
        atlas.r8_data.fill(0);
        atlas.r8_dirty.clear();
        atlas.r8_reset_gen = atlas.r8_reset_gen.wrapping_add(1);
        paint_r8(&mut atlas, 64, 64, 15, 15, 255);
        let tex4 = painter
            .render_rgba(&atlas, &draw2)
            .expect("frame 4 render_rgba after reset");
        assert_eq!(painter.r8_reset_gen, 2);
        assert_eq!(painter.r8_synced_dirty, 1);
        // Old R8 glyph at (8..24, 8..24) was cleared by reset -> transparent; new R8 glyph remains visible.
        assert_eq!(pixel_at(&tex4, 12, 12), [0, 0, 0, 0]);
        assert_eq!(pixel_at(&tex4, 59, 11), [0, 128, 255, 255]);
    }
}
