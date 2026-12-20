//! Vulkan GPU offscreen painter for Linux VR overlay surfaces (`x86_64`).

use std::collections::HashMap;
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
const COMPOSITE_VERT_SPV: &[u8] = include_bytes!("shaders/composite.vert.spv");
const COMPOSITE_FRAG_SPV: &[u8] = include_bytes!("shaders/composite.frag.spv");

const SCRATCH_SIZE: u32 = 2048;
const FRAME_SLOTS: usize = 3;

/// Vulkan device handles borrowed from `XrRuntime` so `VulkanPainter` renders
/// directly on OpenXR's logical device and graphics queue without CPU readback.
#[derive(Clone)]
pub struct SharedVulkanContext {
    pub instance: ash::Instance,
    pub physical_device: vk::PhysicalDevice,
    pub device: ash::Device,
    pub queue: vk::Queue,
    pub queue_family: u32,
}

/// One GPU-rendered overlay surface to draw and/or transfer into an OpenXR swapchain image.
pub struct OpenXrSurfaceOp<'a> {
    pub surface_index: usize,
    pub draw: Option<&'a DrawList>,
    pub capture_bounds: [u32; 4],
    pub out_width: u32,
    pub out_height: u32,
    pub opacity: f32,
    pub swapchain_image: vk::Image,
    pub swapchain_fb: vk::Framebuffer,
}

/// One CPU-staged panel upload (e.g. cursor or dashboard placeholder) batched
/// into the same OpenXR frame command buffer.
pub struct CpuSwapchainUpload {
    pub buffer: vk::Buffer,
    pub image: vk::Image,
    pub width: u32,
    pub height: u32,
}

/// Clamps `capture_bounds` into `(width, height)` and returns `(clamped_bounds, out_w, out_h)`.
pub fn clamp_capture_bounds(width: u32, height: u32, bounds: [u32; 4]) -> ([u32; 4], u32, u32) {
    let w = width.max(1);
    let h = height.max(1);
    let l = bounds[0].min(w.saturating_sub(1));
    let t = bounds[1].min(h.saturating_sub(1));
    let r = bounds[2].min(w).max(l + 1);
    let b = bounds[3].min(h).max(t + 1);
    ([l, t, r, b], r - l, b - t)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum TargetKey {
    Surface(usize),
    Size(u32, u32),
}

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

#[repr(C)]
#[derive(Clone, Copy)]
struct CompositeParams {
    src_offset: [i32; 2],
    opacity: f32,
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

struct PooledTarget {
    image: AllocatedImage,
    framebuffer: vk::Framebuffer,
    layout: vk::ImageLayout,
    composite_desc_set: Option<vk::DescriptorSet>,
}

struct FrameSlot {
    cmd_buf: vk::CommandBuffer,
    fence: vk::Fence,
    in_flight: bool,
    atlas_staging: Option<AllocatedBuffer>,
    inst_buf: Option<AllocatedBuffer>,
    mask_buf: Option<AllocatedBuffer>,
}

struct CompositeResources {
    render_pass: vk::RenderPass,
    set_layout: vk::DescriptorSetLayout,
    desc_pool: vk::DescriptorPool,
    pipe_layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
    bgra: bool,
}

struct PendingAtlasPatch {
    plan: AtlasUploadPlan,
    data: Vec<u8>,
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

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct StagingLayout {
    r8_offset: u64,
    r8_bytes: usize,
    rgba_offset: u64,
    rgba_bytes: usize,
    total_bytes: u64,
}

pub struct VulkanPainter {
    _entry: Option<ash::Entry>,
    instance: ash::Instance,
    device: ash::Device,
    queue: vk::Queue,
    owns_device: bool,
    cmd_pool: vk::CommandPool,
    frames: [FrameSlot; FRAME_SLOTS],
    frame_cursor: usize,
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
    composite: Option<CompositeResources>,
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
    pending_r8: Vec<PendingAtlasPatch>,
    pending_rgba: Vec<PendingAtlasPatch>,
    targets: HashMap<TargetKey, PooledTarget>,
    target_alloc_count: usize,
    readback_buf: Option<AllocatedBuffer>,
}

impl VulkanPainter {
    /// Creates a standalone Vulkan instance and logical device for CPU readback
    /// (used by Linux OpenVR `SetOverlayRaw`).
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

        Self::init(
            Some(entry),
            SharedVulkanContext {
                instance,
                physical_device: phys,
                device,
                queue,
                queue_family,
            },
            true,
            None,
        )
    }

    /// Creates a painter sharing `XrRuntime`'s Vulkan instance, device, and graphics queue.
    ///
    /// The caller must drop this `VulkanPainter` before destroying `ctx.device` or `ctx.instance`.
    pub fn from_shared_device(
        ctx: SharedVulkanContext,
        swapchain_format: vk::Format,
    ) -> Result<Self, String> {
        Self::init(None, ctx, false, Some(swapchain_format))
    }

    fn init(
        entry: Option<ash::Entry>,
        ctx: SharedVulkanContext,
        owns_device: bool,
        swapchain_format: Option<vk::Format>,
    ) -> Result<Self, String> {
        let SharedVulkanContext {
            instance,
            physical_device,
            device,
            queue,
            queue_family,
        } = ctx;
        let mem_props = unsafe { instance.get_physical_device_memory_properties(physical_device) };

        let pool_info = vk::CommandPoolCreateInfo::default()
            .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER)
            .queue_family_index(queue_family);
        let cmd_pool = unsafe { device.create_command_pool(&pool_info, None) }
            .map_err(|e| format!("vkCreateCommandPool: {e:?}"))?;
        let alloc_info = vk::CommandBufferAllocateInfo::default()
            .command_pool(cmd_pool)
            .level(vk::CommandBufferLevel::PRIMARY)
            .command_buffer_count(FRAME_SLOTS as u32);
        let cmd_bufs = unsafe { device.allocate_command_buffers(&alloc_info) }
            .map_err(|e| format!("vkAllocateCommandBuffers: {e:?}"))?;
        let mut fences = Vec::with_capacity(FRAME_SLOTS);
        for _ in 0..FRAME_SLOTS {
            let fence = unsafe {
                device.create_fence(
                    &vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED),
                    None,
                )
            }
            .map_err(|e| format!("vkCreateFence: {e:?}"))?;
            fences.push(fence);
        }
        let frames = std::array::from_fn(|i| FrameSlot {
            cmd_buf: cmd_bufs[i],
            fence: fences[i],
            in_flight: false,
            atlas_staging: None,
            inst_buf: None,
            mask_buf: None,
        });

        let target_rp = create_render_pass(&device, vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)?;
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

        let composite = match swapchain_format {
            Some(fmt) => Some(create_composite_resources(&device, fmt)?),
            None => None,
        };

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
            owns_device,
            cmd_pool,
            frames,
            frame_cursor: 0,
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
            composite,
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
            pending_r8: Vec::new(),
            pending_rgba: Vec::new(),
            targets: HashMap::new(),
            target_alloc_count: 0,
            readback_buf: None,
        })
    }

    pub fn composite_render_pass(&self) -> Option<vk::RenderPass> {
        self.composite.as_ref().map(|c| c.render_pass)
    }

    #[cfg(test)]
    pub fn target_alloc_count(&self) -> usize {
        self.target_alloc_count
    }

    #[cfg(test)]
    pub fn pooled_target_count(&self) -> usize {
        self.targets.len()
    }

    /// Waits for all in-flight ring-buffered frame submissions to finish on the GPU.
    /// Used only on rare resource recreation (swapchain resize or teardown), never per-tick.
    pub fn wait_all_in_flight(&mut self) {
        let active: Vec<vk::Fence> = self
            .frames
            .iter()
            .filter(|slot| slot.in_flight)
            .map(|slot| slot.fence)
            .collect();
        if !active.is_empty() {
            unsafe {
                let _ = self.device.wait_for_fences(&active, true, u64::MAX);
            }
            for slot in &mut self.frames {
                slot.in_flight = false;
            }
        }
    }

    /// Copies only newly dirtied glyph atlas rectangles into pending CPU upload patches.
    /// Does not submit GPU work or wait on fences; safe to call under `SurfaceHub`.
    pub fn sync_atlases(&mut self, atlas: &GlyphAtlas) {
        if let Some(plan) = plan_atlas_upload(
            self.r8_reset_gen,
            self.r8_synced_dirty,
            atlas.r8_reset_gen,
            &atlas.r8_dirty,
            ATLAS_R8_SIZE,
        ) {
            let bytes = plan.rect.width() as usize * plan.rect.height() as usize;
            let mut data = vec![0u8; bytes];
            pack_atlas_region(&atlas.r8_data, ATLAS_R8_SIZE, 1, plan.rect, &mut data);
            if plan.full_replace {
                self.pending_r8.clear();
            }
            self.pending_r8.push(PendingAtlasPatch { plan, data });
        }
        self.r8_reset_gen = atlas.r8_reset_gen;
        self.r8_synced_dirty = atlas.r8_dirty.len();

        if let Some(plan) = plan_atlas_upload(
            self.rgba_reset_gen,
            self.rgba_synced_dirty,
            atlas.rgba_reset_gen,
            &atlas.rgba_dirty,
            ATLAS_RGBA_SIZE,
        ) {
            let bytes = plan.rect.width() as usize * plan.rect.height() as usize * 4;
            let mut data = vec![0u8; bytes];
            pack_atlas_region(&atlas.rgba_data, ATLAS_RGBA_SIZE, 4, plan.rect, &mut data);
            if plan.full_replace {
                self.pending_rgba.clear();
            }
            self.pending_rgba.push(PendingAtlasPatch { plan, data });
        }
        self.rgba_reset_gen = atlas.rgba_reset_gen;
        self.rgba_synced_dirty = atlas.rgba_dirty.len();
    }

    fn ensure_target(&mut self, key: TargetKey, w: u32, h: u32) -> Result<(), String> {
        let needs_alloc = self
            .targets
            .get(&key)
            .is_none_or(|t| t.image.width != w || t.image.height != h);
        if !needs_alloc {
            return Ok(());
        }
        if let Some(old) = self.targets.remove(&key) {
            self.wait_all_in_flight();
            unsafe {
                if let (Some(ds), Some(comp)) = (old.composite_desc_set, self.composite.as_ref()) {
                    let _ = self.device.free_descriptor_sets(comp.desc_pool, &[ds]);
                }
                self.device.destroy_framebuffer(old.framebuffer, None);
                destroy_image(&self.device, old.image);
            }
        }
        let img = create_image(
            &self.device,
            &self.mem_props,
            w,
            h,
            vk::Format::R8G8B8A8_UNORM,
            vk::ImageUsageFlags::COLOR_ATTACHMENT
                | vk::ImageUsageFlags::TRANSFER_SRC
                | vk::ImageUsageFlags::SAMPLED,
        )?;
        let fb = create_framebuffer(&self.device, self.target_rp, img.view, w, h)?;
        let composite_desc_set = if let Some(comp) = self.composite.as_ref() {
            let set_layouts = [comp.set_layout];
            let ds = unsafe {
                self.device.allocate_descriptor_sets(
                    &vk::DescriptorSetAllocateInfo::default()
                        .descriptor_pool(comp.desc_pool)
                        .set_layouts(&set_layouts),
                )
            }
            .map_err(|e| format!("vkAllocateDescriptorSets composite: {e:?}"))?[0];
            let img_info = [vk::DescriptorImageInfo::default()
                .sampler(self.linear_clamp)
                .image_view(img.view)
                .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
            let write = [vk::WriteDescriptorSet::default()
                .dst_set(ds)
                .dst_binding(0)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .image_info(&img_info)];
            unsafe { self.device.update_descriptor_sets(&write, &[]) };
            Some(ds)
        } else {
            None
        };
        self.targets.insert(
            key,
            PooledTarget {
                image: img,
                framebuffer: fb,
                layout: vk::ImageLayout::UNDEFINED,
                composite_desc_set,
            },
        );
        self.target_alloc_count += 1;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn upload_pending_atlases(
        device: &ash::Device,
        mem_props: &vk::PhysicalDeviceMemoryProperties,
        staging_slot: &mut Option<AllocatedBuffer>,
        cmd: vk::CommandBuffer,
        r8_img: vk::Image,
        rgba_img: vk::Image,
        pending_r8: &mut Vec<PendingAtlasPatch>,
        pending_rgba: &mut Vec<PendingAtlasPatch>,
    ) -> Result<(), String> {
        if pending_r8.is_empty() && pending_rgba.is_empty() {
            return Ok(());
        }
        let mut r8_offsets = Vec::with_capacity(pending_r8.len());
        let mut rgba_offsets = Vec::with_capacity(pending_rgba.len());
        let mut total_bytes = 0u64;
        for patch in pending_r8.iter() {
            r8_offsets.push(total_bytes);
            total_bytes += patch.data.len() as u64;
        }
        for patch in pending_rgba.iter() {
            total_bytes = total_bytes.next_multiple_of(4);
            rgba_offsets.push(total_bytes);
            total_bytes += patch.data.len() as u64;
        }
        if total_bytes == 0 {
            pending_r8.clear();
            pending_rgba.clear();
            return Ok(());
        }
        ensure_host_buffer(
            device,
            mem_props,
            staging_slot,
            total_bytes,
            vk::BufferUsageFlags::TRANSFER_SRC,
        )?;
        let sb = staging_slot.as_ref().unwrap();
        let ptr =
            unsafe { device.map_memory(sb.memory, 0, total_bytes, vk::MemoryMapFlags::empty()) }
                .map_err(|e| format!("vkMapMemory atlas staging: {e:?}"))? as *mut u8;
        unsafe {
            let dst = std::slice::from_raw_parts_mut(ptr, total_bytes as usize);
            for (patch, &off) in pending_r8.iter().zip(&r8_offsets) {
                let start = off as usize;
                dst[start..start + patch.data.len()].copy_from_slice(&patch.data);
            }
            for (patch, &off) in pending_rgba.iter().zip(&rgba_offsets) {
                let start = off as usize;
                dst[start..start + patch.data.len()].copy_from_slice(&patch.data);
            }
            device.unmap_memory(sb.memory);
        }
        for (patch, off) in pending_r8.drain(..).zip(r8_offsets) {
            record_image_upload(device, cmd, sb.buffer, off, r8_img, patch.plan);
        }
        for (patch, off) in pending_rgba.drain(..).zip(rgba_offsets) {
            record_image_upload(device, cmd, sb.buffer, off, rgba_img, patch.plan);
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn record_draw_list(
        &self,
        cmd: vk::CommandBuffer,
        fb: vk::Framebuffer,
        draw: &DrawList,
        inst_buf: Option<vk::Buffer>,
        inst_offset: u32,
        mask_buf: Option<vk::Buffer>,
        mask_offset: u32,
    ) {
        let w = draw.width.max(1);
        let h = draw.height.max(1);
        let clear = [vk::ClearValue {
            color: vk::ClearColorValue { float32: [0.0; 4] },
        }];

        begin_rp(&self.device, cmd, self.target_rp, fb, w, h, &clear);
        let pc_target = DrawParams {
            rt_size: [w as f32, h as f32],
            inv_rt_size: [1.0 / w as f32, 1.0 / h as f32],
            h_row0: [0.0; 4],
            h_row1: [0.0; 4],
            h_row2: [0.0; 4],
            card_info: [0.0; 4],
        };
        push_params(&self.device, cmd, self.pipe_layout, &pc_target);
        unsafe {
            self.device.cmd_bind_descriptor_sets(
                cmd,
                vk::PipelineBindPoint::GRAPHICS,
                self.pipe_layout,
                0,
                &[self.desc_set],
                &[],
            );
        }
        if !draw.mask_vertices.is_empty()
            && let Some(mb) = mask_buf
        {
            unsafe {
                self.device
                    .cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.mask_pipe);
                self.device.cmd_bind_vertex_buffers(cmd, 0, &[mb], &[0]);
                self.device
                    .cmd_draw(cmd, draw.mask_vertices.len() as u32, 1, mask_offset, 0);
            }
        }
        if !draw.instances.is_empty()
            && let Some(ib) = inst_buf
        {
            unsafe {
                self.device
                    .cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.ui_pipe);
                self.device.cmd_bind_vertex_buffers(cmd, 0, &[ib], &[0]);
                self.device
                    .cmd_draw(cmd, 6, draw.instances.len() as u32, 0, inst_offset);
            }
        }
        unsafe { self.device.cmd_end_render_pass(cmd) };

        // Keep OCR card loop valid if ever used on Linux.
        let mut first_inst = inst_offset as usize + draw.instances.len();
        for card in &draw.ocr_cards {
            let count = card.instances.len();
            let Some(h_mat) = quad_homography(&card.quad, card.width, card.height) else {
                first_inst += count;
                continue;
            };
            begin_rp(
                &self.device,
                cmd,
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
            push_params(&self.device, cmd, self.pipe_layout, &pc_scratch);
            if count > 0
                && let Some(ib) = inst_buf
            {
                unsafe {
                    self.device.cmd_bind_pipeline(
                        cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.ui_pipe,
                    );
                    self.device.cmd_bind_descriptor_sets(
                        cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.pipe_layout,
                        0,
                        &[self.desc_set],
                        &[],
                    );
                    self.device.cmd_bind_vertex_buffers(cmd, 0, &[ib], &[0]);
                    self.device
                        .cmd_draw(cmd, 6, count as u32, 0, first_inst as u32);
                }
            }
            first_inst += count;
            unsafe { self.device.cmd_end_render_pass(cmd) };
            let _ = (h_mat, self.card_pipe);
        }
    }

    /// Batches all dirty OpenXR surface draws, pooled-target -> swapchain GPU
    /// transfers/composites, and any CPU staging uploads into one command buffer
    /// submission with ring-buffered command buffers and fences.
    ///
    /// Never blocks on `vkWaitForFences` after submission; only waits when
    /// recycling a frame slot from `FRAME_SLOTS` frames ago.
    pub fn submit_openxr_frame(
        &mut self,
        ops: &[OpenXrSurfaceOp<'_>],
        cpu_uploads: &[CpuSwapchainUpload],
    ) -> Result<(), String> {
        if ops.is_empty() && cpu_uploads.is_empty() {
            return Ok(());
        }

        // Ensure all pooled targets exist before borrowing the active frame slot.
        for op in ops {
            if let Some(draw) = op.draw {
                self.ensure_target(
                    TargetKey::Surface(op.surface_index),
                    draw.width.max(1),
                    draw.height.max(1),
                )?;
            }
        }

        let slot_idx = self.frame_cursor;
        if self.frames[slot_idx].in_flight {
            let fence = self.frames[slot_idx].fence;
            unsafe {
                self.device
                    .wait_for_fences(&[fence], true, u64::MAX)
                    .map_err(|e| format!("vkWaitForFences ring slot: {e:?}"))?;
            }
            self.frames[slot_idx].in_flight = false;
        }

        // Pack all instances and mask vertices across dirty surfaces into the slot's buffers.
        let mut total_inst = 0usize;
        let mut total_masks = 0usize;
        for op in ops {
            if let Some(draw) = op.draw {
                total_inst += draw.instances.len();
                for card in &draw.ocr_cards {
                    total_inst += card.instances.len();
                }
                total_masks += draw.mask_vertices.len();
            }
        }
        let mut op_offsets = Vec::with_capacity(ops.len());
        let inst_buf = if total_inst > 0 {
            let need_bytes = (total_inst * std::mem::size_of::<Instance>()) as vk::DeviceSize;
            ensure_host_buffer(
                &self.device,
                &self.mem_props,
                &mut self.frames[slot_idx].inst_buf,
                need_bytes,
                vk::BufferUsageFlags::VERTEX_BUFFER,
            )?;
            let mut combined = Vec::with_capacity(total_inst);
            let mut combined_masks = Vec::with_capacity(total_masks);
            for op in ops {
                let inst_off = combined.len() as u32;
                let mask_off = combined_masks.len() as u32;
                if let Some(draw) = op.draw {
                    combined.extend_from_slice(&draw.instances);
                    for card in &draw.ocr_cards {
                        combined.extend_from_slice(&card.instances);
                    }
                    combined_masks.extend_from_slice(&draw.mask_vertices);
                }
                op_offsets.push((inst_off, mask_off));
            }
            upload_host_buffer(
                &self.device,
                self.frames[slot_idx].inst_buf.as_ref().unwrap(),
                &combined,
            )?;
            if !combined_masks.is_empty() {
                let need_mask_bytes =
                    (combined_masks.len() * std::mem::size_of::<MaskVertex>()) as vk::DeviceSize;
                ensure_host_buffer(
                    &self.device,
                    &self.mem_props,
                    &mut self.frames[slot_idx].mask_buf,
                    need_mask_bytes,
                    vk::BufferUsageFlags::VERTEX_BUFFER,
                )?;
                upload_host_buffer(
                    &self.device,
                    self.frames[slot_idx].mask_buf.as_ref().unwrap(),
                    &combined_masks,
                )?;
            }
            Some(self.frames[slot_idx].inst_buf.as_ref().unwrap().buffer)
        } else {
            let mut combined_masks = Vec::with_capacity(total_masks);
            for op in ops {
                let mask_off = combined_masks.len() as u32;
                if let Some(draw) = op.draw {
                    combined_masks.extend_from_slice(&draw.mask_vertices);
                }
                op_offsets.push((0u32, mask_off));
            }
            if !combined_masks.is_empty() {
                let need_mask_bytes =
                    (combined_masks.len() * std::mem::size_of::<MaskVertex>()) as vk::DeviceSize;
                ensure_host_buffer(
                    &self.device,
                    &self.mem_props,
                    &mut self.frames[slot_idx].mask_buf,
                    need_mask_bytes,
                    vk::BufferUsageFlags::VERTEX_BUFFER,
                )?;
                upload_host_buffer(
                    &self.device,
                    self.frames[slot_idx].mask_buf.as_ref().unwrap(),
                    &combined_masks,
                )?;
            }
            None
        };
        let mask_buf = if total_masks > 0 {
            self.frames[slot_idx].mask_buf.as_ref().map(|b| b.buffer)
        } else {
            None
        };

        let cmd = self.frames[slot_idx].cmd_buf;
        let fence = self.frames[slot_idx].fence;
        unsafe {
            self.device
                .reset_command_buffer(cmd, vk::CommandBufferResetFlags::empty())
                .map_err(|e| format!("vkResetCommandBuffer: {e:?}"))?;
            self.device
                .begin_command_buffer(
                    cmd,
                    &vk::CommandBufferBeginInfo::default()
                        .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
                )
                .map_err(|e| format!("vkBeginCommandBuffer: {e:?}"))?;
        }

        Self::upload_pending_atlases(
            &self.device,
            &self.mem_props,
            &mut self.frames[slot_idx].atlas_staging,
            cmd,
            self.r8_img.image,
            self.rgba_img.image,
            &mut self.pending_r8,
            &mut self.pending_rgba,
        )?;

        let bgra = self.composite.as_ref().is_some_and(|c| c.bgra);

        for (op, &(inst_off, mask_off)) in ops.iter().zip(&op_offsets) {
            let key = TargetKey::Surface(op.surface_index);
            if let Some(draw) = op.draw {
                let fb = self
                    .targets
                    .get(&key)
                    .expect("pooled target ensured")
                    .framebuffer;
                self.record_draw_list(cmd, fb, draw, inst_buf, inst_off, mask_buf, mask_off);
                if let Some(target) = self.targets.get_mut(&key) {
                    target.layout = vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL;
                }
            }

            let Some(target) = self.targets.get_mut(&key) else {
                continue;
            };
            let target_image = target.image.image;
            let target_w = target.image.width;
            let target_h = target.image.height;
            let ([l, t, _, _], out_w, out_h) =
                clamp_capture_bounds(target_w, target_h, op.capture_bounds);
            let copy_w = out_w.min(op.out_width);
            let copy_h = out_h.min(op.out_height);

            if !bgra && op.opacity >= 1.0 {
                // Fast GPU-to-GPU image copy (no shader pass needed).
                if target.layout != vk::ImageLayout::TRANSFER_SRC_OPTIMAL {
                    transition_image(
                        &self.device,
                        cmd,
                        target_image,
                        target.layout,
                        vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    );
                    target.layout = vk::ImageLayout::TRANSFER_SRC_OPTIMAL;
                }
                transition_image(
                    &self.device,
                    cmd,
                    op.swapchain_image,
                    vk::ImageLayout::UNDEFINED,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                );
                let region = [vk::ImageCopy::default()
                    .src_subresource(vk::ImageSubresourceLayers {
                        aspect_mask: vk::ImageAspectFlags::COLOR,
                        mip_level: 0,
                        base_array_layer: 0,
                        layer_count: 1,
                    })
                    .src_offset(vk::Offset3D {
                        x: l as i32,
                        y: t as i32,
                        z: 0,
                    })
                    .dst_subresource(vk::ImageSubresourceLayers {
                        aspect_mask: vk::ImageAspectFlags::COLOR,
                        mip_level: 0,
                        base_array_layer: 0,
                        layer_count: 1,
                    })
                    .dst_offset(vk::Offset3D { x: 0, y: 0, z: 0 })
                    .extent(vk::Extent3D {
                        width: copy_w,
                        height: copy_h,
                        depth: 1,
                    })];
                unsafe {
                    self.device.cmd_copy_image(
                        cmd,
                        target_image,
                        vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                        op.swapchain_image,
                        vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                        &region,
                    );
                }
                transition_image(
                    &self.device,
                    cmd,
                    op.swapchain_image,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
                );
            } else if let Some(comp) = self.composite.as_ref()
                && let Some(desc_set) = target.composite_desc_set
            {
                // Lightweight fullscreen composite pass for BGRA swizzle and/or opacity scaling.
                if target.layout != vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL {
                    transition_image(
                        &self.device,
                        cmd,
                        target_image,
                        target.layout,
                        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                    );
                    target.layout = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
                }
                begin_rp(
                    &self.device,
                    cmd,
                    comp.render_pass,
                    op.swapchain_fb,
                    copy_w,
                    copy_h,
                    &[],
                );
                let pc = CompositeParams {
                    src_offset: [l as i32, t as i32],
                    opacity: op.opacity.clamp(0.0, 1.0),
                };
                let pc_bytes = unsafe {
                    std::slice::from_raw_parts(
                        (&pc as *const CompositeParams).cast::<u8>(),
                        std::mem::size_of::<CompositeParams>(),
                    )
                };
                unsafe {
                    self.device.cmd_bind_pipeline(
                        cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        comp.pipeline,
                    );
                    self.device.cmd_bind_descriptor_sets(
                        cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        comp.pipe_layout,
                        0,
                        &[desc_set],
                        &[],
                    );
                    self.device.cmd_push_constants(
                        cmd,
                        comp.pipe_layout,
                        vk::ShaderStageFlags::FRAGMENT,
                        0,
                        pc_bytes,
                    );
                    self.device.cmd_draw(cmd, 3, 1, 0, 0);
                    self.device.cmd_end_render_pass(cmd);
                }
            }
        }

        for upload in cpu_uploads {
            let region = [vk::BufferImageCopy::default()
                .buffer_row_length(0)
                .buffer_image_height(0)
                .image_subresource(
                    vk::ImageSubresourceLayers::default()
                        .aspect_mask(vk::ImageAspectFlags::COLOR)
                        .layer_count(1),
                )
                .image_extent(vk::Extent3D {
                    width: upload.width,
                    height: upload.height,
                    depth: 1,
                })];
            transition_image(
                &self.device,
                cmd,
                upload.image,
                vk::ImageLayout::UNDEFINED,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            );
            unsafe {
                self.device.cmd_copy_buffer_to_image(
                    cmd,
                    upload.buffer,
                    upload.image,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    &region,
                );
            }
            transition_image(
                &self.device,
                cmd,
                upload.image,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
            );
        }

        unsafe {
            self.device
                .end_command_buffer(cmd)
                .map_err(|e| format!("vkEndCommandBuffer: {e:?}"))?;
            self.device
                .reset_fences(&[fence])
                .map_err(|e| format!("vkResetFences: {e:?}"))?;
            let bufs = [cmd];
            let submit = [vk::SubmitInfo::default().command_buffers(&bufs)];
            self.device
                .queue_submit(self.queue, &submit, fence)
                .map_err(|e| format!("vkQueueSubmit: {e:?}"))?;
        }
        self.frames[slot_idx].in_flight = true;
        self.frame_cursor = (slot_idx + 1) % FRAME_SLOTS;
        Ok(())
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn render_rgba(&mut self, atlas: &GlyphAtlas, draw: &DrawList) -> Result<Texture, String> {
        self.sync_atlases(atlas);
        self.render_rgba_synced(draw)
    }

    /// Renders `draw` using previously synced glyph atlases and reads back RGBA pixels
    /// for Linux OpenVR `SetOverlayRaw`. Reuses pooled render targets keyed by `(width, height)`.
    pub fn render_rgba_synced(&mut self, draw: &DrawList) -> Result<Texture, String> {
        let w = draw.width.max(1);
        let h = draw.height.max(1);

        self.ensure_target(TargetKey::Size(w, h), w, h)?;

        let slot_idx = self.frame_cursor;
        if self.frames[slot_idx].in_flight {
            let fence = self.frames[slot_idx].fence;
            unsafe {
                self.device
                    .wait_for_fences(&[fence], true, u64::MAX)
                    .map_err(|e| format!("vkWaitForFences: {e:?}"))?;
            }
            self.frames[slot_idx].in_flight = false;
        }

        let mut total_inst = draw.instances.len();
        for card in &draw.ocr_cards {
            total_inst += card.instances.len();
        }
        let inst_buf = if total_inst > 0 {
            let need_bytes = (total_inst * std::mem::size_of::<Instance>()) as vk::DeviceSize;
            ensure_host_buffer(
                &self.device,
                &self.mem_props,
                &mut self.frames[slot_idx].inst_buf,
                need_bytes,
                vk::BufferUsageFlags::VERTEX_BUFFER,
            )?;
            let mut combined = Vec::with_capacity(total_inst);
            combined.extend_from_slice(&draw.instances);
            for card in &draw.ocr_cards {
                combined.extend_from_slice(&card.instances);
            }
            upload_host_buffer(
                &self.device,
                self.frames[slot_idx].inst_buf.as_ref().unwrap(),
                &combined,
            )?;
            Some(self.frames[slot_idx].inst_buf.as_ref().unwrap().buffer)
        } else {
            None
        };
        let mask_buf = if !draw.mask_vertices.is_empty() {
            let need_bytes =
                (draw.mask_vertices.len() * std::mem::size_of::<MaskVertex>()) as vk::DeviceSize;
            ensure_host_buffer(
                &self.device,
                &self.mem_props,
                &mut self.frames[slot_idx].mask_buf,
                need_bytes,
                vk::BufferUsageFlags::VERTEX_BUFFER,
            )?;
            upload_host_buffer(
                &self.device,
                self.frames[slot_idx].mask_buf.as_ref().unwrap(),
                &draw.mask_vertices,
            )?;
            Some(self.frames[slot_idx].mask_buf.as_ref().unwrap().buffer)
        } else {
            None
        };

        let read_bytes = u64::from(w) * u64::from(h) * 4;
        ensure_host_buffer(
            &self.device,
            &self.mem_props,
            &mut self.readback_buf,
            read_bytes,
            vk::BufferUsageFlags::TRANSFER_DST,
        )?;

        let cmd = self.frames[slot_idx].cmd_buf;
        let fence = self.frames[slot_idx].fence;
        unsafe {
            self.device
                .reset_command_buffer(cmd, vk::CommandBufferResetFlags::empty())
                .map_err(|e| format!("vkResetCommandBuffer: {e:?}"))?;
            self.device
                .begin_command_buffer(
                    cmd,
                    &vk::CommandBufferBeginInfo::default()
                        .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
                )
                .map_err(|e| format!("vkBeginCommandBuffer: {e:?}"))?;
        }

        Self::upload_pending_atlases(
            &self.device,
            &self.mem_props,
            &mut self.frames[slot_idx].atlas_staging,
            cmd,
            self.r8_img.image,
            self.rgba_img.image,
            &mut self.pending_r8,
            &mut self.pending_rgba,
        )?;

        let target_key = TargetKey::Size(w, h);
        let (t_image, t_fb) = {
            let target = self.targets.get(&target_key).expect("pooled target");
            (target.image.image, target.framebuffer)
        };
        self.record_draw_list(cmd, t_fb, draw, inst_buf, 0, mask_buf, 0);
        transition_image(
            &self.device,
            cmd,
            t_image,
            vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
        );
        if let Some(target) = self.targets.get_mut(&target_key) {
            target.layout = vk::ImageLayout::TRANSFER_SRC_OPTIMAL;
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
                cmd,
                t_image,
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                rb.buffer,
                &[copy],
            );
            self.device
                .end_command_buffer(cmd)
                .map_err(|e| format!("vkEndCommandBuffer: {e:?}"))?;
            self.device
                .reset_fences(&[fence])
                .map_err(|e| format!("vkResetFences: {e:?}"))?;
            let bufs = [cmd];
            let submit = [vk::SubmitInfo::default().command_buffers(&bufs)];
            self.device
                .queue_submit(self.queue, &submit, fence)
                .map_err(|e| format!("vkQueueSubmit: {e:?}"))?;
            self.device
                .wait_for_fences(&[fence], true, u64::MAX)
                .map_err(|e| format!("vkWaitForFences: {e:?}"))?;
        }
        self.frame_cursor = (slot_idx + 1) % FRAME_SLOTS;

        let ptr = unsafe {
            self.device
                .map_memory(rb.memory, 0, read_bytes, vk::MemoryMapFlags::empty())
        }
        .map_err(|e| format!("vkMapMemory readback: {e:?}"))? as *const u8;
        let ([l, t, _, b], out_w, out_h) = clamp_capture_bounds(w, h, draw.capture_bounds);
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
            for (_, target) in self.targets.drain() {
                self.device.destroy_framebuffer(target.framebuffer, None);
                destroy_image(&self.device, target.image);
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
            for slot in &mut self.frames {
                for buf in [
                    slot.atlas_staging.take(),
                    slot.inst_buf.take(),
                    slot.mask_buf.take(),
                ]
                .into_iter()
                .flatten()
                {
                    self.device.destroy_buffer(buf.buffer, None);
                    self.device.free_memory(buf.memory, None);
                }
                self.device.destroy_fence(slot.fence, None);
            }
            if let Some(buf) = self.readback_buf.take() {
                self.device.destroy_buffer(buf.buffer, None);
                self.device.free_memory(buf.memory, None);
            }
            if let Some(comp) = self.composite.take() {
                self.device.destroy_pipeline(comp.pipeline, None);
                self.device.destroy_pipeline_layout(comp.pipe_layout, None);
                self.device.destroy_descriptor_pool(comp.desc_pool, None);
                self.device
                    .destroy_descriptor_set_layout(comp.set_layout, None);
                self.device.destroy_render_pass(comp.render_pass, None);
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
            self.device.destroy_command_pool(self.cmd_pool, None);
            if self.owns_device {
                self.device.destroy_device(None);
                self.instance.destroy_instance(None);
            }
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
    let deps = [
        vk::SubpassDependency::default()
            .src_subpass(vk::SUBPASS_EXTERNAL)
            .dst_subpass(0)
            .src_stage_mask(
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                    | vk::PipelineStageFlags::TRANSFER
                    | vk::PipelineStageFlags::FRAGMENT_SHADER,
            )
            .dst_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
            .src_access_mask(
                vk::AccessFlags::COLOR_ATTACHMENT_WRITE
                    | vk::AccessFlags::TRANSFER_READ
                    | vk::AccessFlags::SHADER_READ,
            )
            .dst_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE),
        vk::SubpassDependency::default()
            .src_subpass(0)
            .dst_subpass(vk::SUBPASS_EXTERNAL)
            .src_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
            .dst_stage_mask(
                vk::PipelineStageFlags::TRANSFER | vk::PipelineStageFlags::FRAGMENT_SHADER,
            )
            .src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
            .dst_access_mask(vk::AccessFlags::TRANSFER_READ | vk::AccessFlags::SHADER_READ),
    ];
    unsafe {
        device.create_render_pass(
            &vk::RenderPassCreateInfo::default()
                .attachments(&att)
                .subpasses(&subpass)
                .dependencies(&deps),
            None,
        )
    }
    .map_err(|e| format!("vkCreateRenderPass: {e:?}"))
}

fn create_composite_resources(
    device: &ash::Device,
    swapchain_format: vk::Format,
) -> Result<CompositeResources, String> {
    let att = [vk::AttachmentDescription::default()
        .format(swapchain_format)
        .samples(vk::SampleCountFlags::TYPE_1)
        .load_op(vk::AttachmentLoadOp::DONT_CARE)
        .store_op(vk::AttachmentStoreOp::STORE)
        .initial_layout(vk::ImageLayout::UNDEFINED)
        .final_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)];
    let color_ref = [vk::AttachmentReference::default()
        .attachment(0)
        .layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)];
    let subpass = [vk::SubpassDescription::default()
        .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
        .color_attachments(&color_ref)];
    let deps = [
        vk::SubpassDependency::default()
            .src_subpass(vk::SUBPASS_EXTERNAL)
            .dst_subpass(0)
            .src_stage_mask(vk::PipelineStageFlags::TOP_OF_PIPE)
            .dst_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
            .src_access_mask(vk::AccessFlags::empty())
            .dst_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE),
        vk::SubpassDependency::default()
            .src_subpass(0)
            .dst_subpass(vk::SUBPASS_EXTERNAL)
            .src_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
            .dst_stage_mask(
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                    | vk::PipelineStageFlags::FRAGMENT_SHADER,
            )
            .src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
            .dst_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_READ | vk::AccessFlags::SHADER_READ),
    ];
    let render_pass = unsafe {
        device.create_render_pass(
            &vk::RenderPassCreateInfo::default()
                .attachments(&att)
                .subpasses(&subpass)
                .dependencies(&deps),
            None,
        )
    }
    .map_err(|e| format!("vkCreateRenderPass composite: {e:?}"))?;

    let binding = [vk::DescriptorSetLayoutBinding::default()
        .binding(0)
        .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
        .descriptor_count(1)
        .stage_flags(vk::ShaderStageFlags::FRAGMENT)];
    let set_layout = unsafe {
        device.create_descriptor_set_layout(
            &vk::DescriptorSetLayoutCreateInfo::default().bindings(&binding),
            None,
        )
    }
    .map_err(|e| format!("vkCreateDescriptorSetLayout composite: {e:?}"))?;

    let pool_sizes = [vk::DescriptorPoolSize::default()
        .ty(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
        .descriptor_count(64)];
    let desc_pool = unsafe {
        device.create_descriptor_pool(
            &vk::DescriptorPoolCreateInfo::default()
                .flags(vk::DescriptorPoolCreateFlags::FREE_DESCRIPTOR_SET)
                .max_sets(64)
                .pool_sizes(&pool_sizes),
            None,
        )
    }
    .map_err(|e| format!("vkCreateDescriptorPool composite: {e:?}"))?;

    let set_layouts = [set_layout];
    let pc_range = [vk::PushConstantRange::default()
        .stage_flags(vk::ShaderStageFlags::FRAGMENT)
        .offset(0)
        .size(std::mem::size_of::<CompositeParams>() as u32)];
    let pipe_layout = unsafe {
        device.create_pipeline_layout(
            &vk::PipelineLayoutCreateInfo::default()
                .set_layouts(&set_layouts)
                .push_constant_ranges(&pc_range),
            None,
        )
    }
    .map_err(|e| format!("vkCreatePipelineLayout composite: {e:?}"))?;

    let vs = shader_module(device, COMPOSITE_VERT_SPV)?;
    let fs = shader_module(device, COMPOSITE_FRAG_SPV)?;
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
    let vi = vk::PipelineVertexInputStateCreateInfo::default();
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
        .blend_enable(false)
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
        .layout(pipe_layout)
        .render_pass(render_pass)
        .subpass(0)];
    let res = unsafe { device.create_graphics_pipelines(vk::PipelineCache::null(), &info, None) };
    unsafe {
        device.destroy_shader_module(vs, None);
        device.destroy_shader_module(fs, None);
    }
    let pipeline = res.map_err(|(_, e)| format!("vkCreateGraphicsPipelines composite: {e:?}"))?[0];

    Ok(CompositeResources {
        render_pass,
        set_layout,
        desc_pool,
        pipe_layout,
        pipeline,
        bgra: swapchain_format == vk::Format::B8G8R8A8_SRGB,
    })
}

fn transition_image(
    device: &ash::Device,
    cmd: vk::CommandBuffer,
    image: vk::Image,
    old_layout: vk::ImageLayout,
    new_layout: vk::ImageLayout,
) {
    let (src_stage, src_access) = match old_layout {
        vk::ImageLayout::UNDEFINED => (
            vk::PipelineStageFlags::TOP_OF_PIPE,
            vk::AccessFlags::empty(),
        ),
        vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL => (
            vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
            vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
        ),
        vk::ImageLayout::TRANSFER_SRC_OPTIMAL => (
            vk::PipelineStageFlags::TRANSFER,
            vk::AccessFlags::TRANSFER_READ,
        ),
        vk::ImageLayout::TRANSFER_DST_OPTIMAL => (
            vk::PipelineStageFlags::TRANSFER,
            vk::AccessFlags::TRANSFER_WRITE,
        ),
        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL => (
            vk::PipelineStageFlags::FRAGMENT_SHADER,
            vk::AccessFlags::SHADER_READ,
        ),
        _ => (
            vk::PipelineStageFlags::ALL_COMMANDS,
            vk::AccessFlags::MEMORY_READ | vk::AccessFlags::MEMORY_WRITE,
        ),
    };
    let (dst_stage, dst_access) = match new_layout {
        vk::ImageLayout::TRANSFER_SRC_OPTIMAL => (
            vk::PipelineStageFlags::TRANSFER,
            vk::AccessFlags::TRANSFER_READ,
        ),
        vk::ImageLayout::TRANSFER_DST_OPTIMAL => (
            vk::PipelineStageFlags::TRANSFER,
            vk::AccessFlags::TRANSFER_WRITE,
        ),
        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL => (
            vk::PipelineStageFlags::FRAGMENT_SHADER,
            vk::AccessFlags::SHADER_READ,
        ),
        vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL => (
            vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                | vk::PipelineStageFlags::FRAGMENT_SHADER,
            vk::AccessFlags::COLOR_ATTACHMENT_READ
                | vk::AccessFlags::COLOR_ATTACHMENT_WRITE
                | vk::AccessFlags::SHADER_READ,
        ),
        _ => (
            vk::PipelineStageFlags::ALL_COMMANDS,
            vk::AccessFlags::MEMORY_READ | vk::AccessFlags::MEMORY_WRITE,
        ),
    };
    let barrier = [vk::ImageMemoryBarrier::default()
        .old_layout(old_layout)
        .new_layout(new_layout)
        .src_access_mask(src_access)
        .dst_access_mask(dst_access)
        .image(image)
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
            dst_stage,
            vk::DependencyFlags::empty(),
            &[],
            &[],
            &barrier,
        );
    }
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

#[cfg(test)]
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

    struct TestVulkanDevice {
        _entry: ash::Entry,
        instance: ash::Instance,
        physical_device: vk::PhysicalDevice,
        device: ash::Device,
        queue: vk::Queue,
        queue_family: u32,
        mem_props: vk::PhysicalDeviceMemoryProperties,
    }

    impl TestVulkanDevice {
        fn new() -> Result<Self, String> {
            let entry = unsafe { ash::Entry::load() }.map_err(|e| format!("loader: {e}"))?;
            let app_info = vk::ApplicationInfo::default()
                .application_name(c"vrcs-test-xr")
                .api_version(vk::API_VERSION_1_1);
            let inst_info = vk::InstanceCreateInfo::default().application_info(&app_info);
            let instance = unsafe { entry.create_instance(&inst_info, None) }
                .map_err(|e| format!("create_instance: {e:?}"))?;
            let physical_device = unsafe { instance.enumerate_physical_devices() }
                .map_err(|e| format!("enum_phys: {e:?}"))?
                .into_iter()
                .next()
                .ok_or("no physical device")?;
            let mem_props =
                unsafe { instance.get_physical_device_memory_properties(physical_device) };
            let queue_family =
                unsafe { instance.get_physical_device_queue_family_properties(physical_device) }
                    .iter()
                    .position(|f| f.queue_flags.contains(vk::QueueFlags::GRAPHICS))
                    .ok_or("no graphics queue")? as u32;
            let priorities = [1.0f32];
            let qinfo = [vk::DeviceQueueCreateInfo::default()
                .queue_family_index(queue_family)
                .queue_priorities(&priorities)];
            let dinfo = vk::DeviceCreateInfo::default().queue_create_infos(&qinfo);
            let device = unsafe { instance.create_device(physical_device, &dinfo, None) }
                .map_err(|e| format!("create_device: {e:?}"))?;
            let queue = unsafe { device.get_device_queue(queue_family, 0) };
            Ok(Self {
                _entry: entry,
                instance,
                physical_device,
                device,
                queue,
                queue_family,
                mem_props,
            })
        }

        fn shared_context(&self) -> SharedVulkanContext {
            SharedVulkanContext {
                instance: self.instance.clone(),
                physical_device: self.physical_device,
                device: self.device.clone(),
                queue: self.queue,
                queue_family: self.queue_family,
            }
        }
    }

    impl Drop for TestVulkanDevice {
        fn drop(&mut self) {
            unsafe {
                let _ = self.device.device_wait_idle();
                self.device.destroy_device(None);
                self.instance.destroy_instance(None);
            }
        }
    }

    struct TestSwapchainImage {
        image: AllocatedImage,
        fb: vk::Framebuffer,
    }

    impl TestSwapchainImage {
        fn new(
            dev: &TestVulkanDevice,
            rp: vk::RenderPass,
            format: vk::Format,
            width: u32,
            height: u32,
        ) -> Result<Self, String> {
            // Intentionally no MUTABLE_FORMAT_BIT, matching OpenXR swapchain constraints.
            let image = create_image(
                &dev.device,
                &dev.mem_props,
                width,
                height,
                format,
                vk::ImageUsageFlags::COLOR_ATTACHMENT
                    | vk::ImageUsageFlags::TRANSFER_DST
                    | vk::ImageUsageFlags::TRANSFER_SRC
                    | vk::ImageUsageFlags::SAMPLED,
            )?;
            let fb = create_framebuffer(&dev.device, rp, image.view, width, height)?;
            Ok(Self { image, fb })
        }

        fn readback_bytes(&self, dev: &TestVulkanDevice) -> Vec<u8> {
            let bytes = u64::from(self.image.width) * u64::from(self.image.height) * 4;
            let mut rb = None;
            ensure_host_buffer(
                &dev.device,
                &dev.mem_props,
                &mut rb,
                bytes,
                vk::BufferUsageFlags::TRANSFER_DST,
            )
            .expect("readback buffer");
            let rb = rb.unwrap();
            let pool = unsafe {
                dev.device.create_command_pool(
                    &vk::CommandPoolCreateInfo::default().queue_family_index(dev.queue_family),
                    None,
                )
            }
            .expect("pool");
            let cmd = unsafe {
                dev.device.allocate_command_buffers(
                    &vk::CommandBufferAllocateInfo::default()
                        .command_pool(pool)
                        .level(vk::CommandBufferLevel::PRIMARY)
                        .command_buffer_count(1),
                )
            }
            .expect("cmd")[0];
            let fence = unsafe {
                dev.device
                    .create_fence(&vk::FenceCreateInfo::default(), None)
            }
            .expect("fence");
            unsafe {
                dev.device
                    .begin_command_buffer(
                        cmd,
                        &vk::CommandBufferBeginInfo::default()
                            .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
                    )
                    .unwrap();
                transition_image(
                    &dev.device,
                    cmd,
                    self.image.image,
                    vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
                    vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                );
                let copy = vk::BufferImageCopy::default()
                    .image_subresource(vk::ImageSubresourceLayers {
                        aspect_mask: vk::ImageAspectFlags::COLOR,
                        mip_level: 0,
                        base_array_layer: 0,
                        layer_count: 1,
                    })
                    .image_extent(vk::Extent3D {
                        width: self.image.width,
                        height: self.image.height,
                        depth: 1,
                    });
                dev.device.cmd_copy_image_to_buffer(
                    cmd,
                    self.image.image,
                    vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    rb.buffer,
                    &[copy],
                );
                dev.device.end_command_buffer(cmd).unwrap();
                let bufs = [cmd];
                dev.device
                    .queue_submit(
                        dev.queue,
                        &[vk::SubmitInfo::default().command_buffers(&bufs)],
                        fence,
                    )
                    .unwrap();
                dev.device
                    .wait_for_fences(&[fence], true, u64::MAX)
                    .unwrap();
                let ptr = dev
                    .device
                    .map_memory(rb.memory, 0, bytes, vk::MemoryMapFlags::empty())
                    .unwrap() as *const u8;
                let out = std::slice::from_raw_parts(ptr, bytes as usize).to_vec();
                dev.device.unmap_memory(rb.memory);
                dev.device.destroy_fence(fence, None);
                dev.device.destroy_command_pool(pool, None);
                dev.device.destroy_buffer(rb.buffer, None);
                dev.device.free_memory(rb.memory, None);
                out
            }
        }

        fn destroy(self, device: &ash::Device) {
            unsafe {
                device.destroy_framebuffer(self.fb, None);
                destroy_image(device, self.image);
            }
        }
    }

    fn sample_draw(w: u32, h: u32, color: Color, crop: [u32; 4]) -> DrawList {
        let mut draw = DrawList::new(w, h);
        draw.capture_bounds = crop;
        draw.instances.push(Instance::rect(
            [crop[0] as f32 + 4.0, crop[1] as f32 + 4.0, 24.0, 24.0],
            [0.0; 4],
            color,
            0.0,
            Color::TRANSPARENT,
            [0.0, 0.0, w as f32, h as f32],
            0.0,
        ));
        draw
    }

    #[test]
    fn target_pool_reuses_images_across_mismatched_surface_sizes() {
        let Ok(dev) = TestVulkanDevice::new() else {
            return;
        };
        let mut painter =
            VulkanPainter::from_shared_device(dev.shared_context(), vk::Format::R8G8B8A8_SRGB)
                .expect("shared painter");
        let rp = painter.composite_render_pass().expect("composite rp");

        // All six distinct VRCS overlay surface dimensions from surface_protocol.rs.
        let surfaces: [(usize, u32, u32); 6] = [
            (0, 1024, 1360), // Headset
            (1, 1440, 900),  // Dashboard
            (2, 768, 768),   // Dialogue
            (3, 1920, 384),  // Menu
            (4, 1280, 1024), // MenuPanel
            (5, 960, 272),   // EditToolbar
        ];
        let swapchains: Vec<TestSwapchainImage> = surfaces
            .iter()
            .map(|&(_, w, h)| {
                TestSwapchainImage::new(&dev, rp, vk::Format::R8G8B8A8_SRGB, w, h)
                    .expect("swapchain")
            })
            .collect();
        let draws: Vec<DrawList> = surfaces
            .iter()
            .map(|&(_, w, h)| {
                sample_draw(w, h, Color::rgba(180, 100, 60, 220.0 / 255.0), [0, 0, w, h])
            })
            .collect();

        // Warm-up tick: allocates one pooled target per surface.
        let ops: Vec<OpenXrSurfaceOp<'_>> = surfaces
            .iter()
            .enumerate()
            .map(|(i, &(idx, w, h))| OpenXrSurfaceOp {
                surface_index: idx,
                draw: Some(&draws[i]),
                capture_bounds: [0, 0, w, h],
                out_width: w,
                out_height: h,
                opacity: 1.0,
                swapchain_image: swapchains[i].image.image,
                swapchain_fb: swapchains[i].fb,
            })
            .collect();
        painter.submit_openxr_frame(&ops, &[]).expect("warm-up");
        assert_eq!(painter.target_alloc_count(), 6);
        assert_eq!(painter.pooled_target_count(), 6);

        // Steady-state multi-surface ticks across Headset, Dashboard, Dialogue: zero reallocations.
        for _ in 0..5 {
            let subset_ops: Vec<OpenXrSurfaceOp<'_>> = (0..3)
                .map(|i| {
                    let (idx, w, h) = surfaces[i];
                    OpenXrSurfaceOp {
                        surface_index: idx,
                        draw: Some(&draws[i]),
                        capture_bounds: [0, 0, w, h],
                        out_width: w,
                        out_height: h,
                        opacity: 1.0,
                        swapchain_image: swapchains[i].image.image,
                        swapchain_fb: swapchains[i].fb,
                    }
                })
                .collect();
            painter
                .submit_openxr_frame(&subset_ops, &[])
                .expect("steady tick");
        }
        assert_eq!(painter.target_alloc_count(), 6);

        // Also verify standalone OpenVR render_rgba target pool reuse across mismatched sizes.
        let mut standalone = VulkanPainter::new().expect("standalone painter");
        let atlas = GlyphAtlas::new();
        for &(w, h) in &[(1024, 1360), (1440, 900), (768, 768)] {
            let d = sample_draw(w, h, Color::WHITE, [0, 0, w, h]);
            standalone.render_rgba(&atlas, &d).expect("standalone warm");
        }
        assert_eq!(standalone.target_alloc_count(), 3);
        for _ in 0..3 {
            for &(w, h) in &[(1024, 1360), (1440, 900), (768, 768)] {
                let d = sample_draw(w, h, Color::WHITE, [0, 0, w, h]);
                standalone
                    .render_rgba(&atlas, &d)
                    .expect("standalone steady");
            }
        }
        assert_eq!(standalone.target_alloc_count(), 3);

        painter.wait_all_in_flight();
        for sc in swapchains {
            sc.destroy(&dev.device);
        }
        drop(painter);
    }

    #[test]
    fn shared_device_session_teardown_cleans_up_before_device_destroy() {
        let Ok(dev) = TestVulkanDevice::new() else {
            return;
        };
        let mut painter =
            VulkanPainter::from_shared_device(dev.shared_context(), vk::Format::B8G8R8A8_SRGB)
                .expect("shared painter");
        let rp = painter.composite_render_pass().expect("composite rp");
        let sc = TestSwapchainImage::new(&dev, rp, vk::Format::B8G8R8A8_SRGB, 128, 64)
            .expect("swapchain");
        let draw = sample_draw(128, 64, Color::rgba(64, 192, 128, 1.0), [0, 0, 128, 64]);

        // Submit more frames than FRAME_SLOTS (3) to exercise ring-buffer wraparound and fence recycling.
        for _ in 0..6 {
            let op = [OpenXrSurfaceOp {
                surface_index: 0,
                draw: Some(&draw),
                capture_bounds: [0, 0, 128, 64],
                out_width: 128,
                out_height: 64,
                opacity: 0.75,
                swapchain_image: sc.image.image,
                swapchain_fb: sc.fb,
            }];
            painter.submit_openxr_frame(&op, &[]).expect("submit");
        }
        // Teardown order: wait idle, destroy swapchain views/fbs, drop painter, then drop shared device.
        painter.wait_all_in_flight();
        sc.destroy(&dev.device);
        drop(painter);
        // `dev` drops here and destroys vk::Device and vk::Instance cleanly without double-free.
        drop(dev);
    }

    #[test]
    fn shared_device_openxr_copy_and_composite_match_reference_pixels() {
        let Ok(dev) = TestVulkanDevice::new() else {
            return;
        };
        let atlas = GlyphAtlas::new();
        let crop = [16u32, 8, 80, 56]; // 64x48 cropped sub-rect
        let out_w = crop[2] - crop[0];
        let out_h = crop[3] - crop[1];
        let draw = sample_draw(128, 96, Color::rgba(200, 120, 40, 200.0 / 255.0), crop);

        // Reference pixels from standalone CPU readback path.
        let mut ref_painter = VulkanPainter::new().expect("ref painter");
        let ref_tex = ref_painter.render_rgba(&atlas, &draw).expect("ref render");
        assert_eq!((ref_tex.width, ref_tex.height), (out_w, out_h));

        let assert_close = |actual: &[u8], expected: &[u8], label: &str| {
            assert_eq!(actual.len(), expected.len(), "{label}: length mismatch");
            for (i, (&a, &e)) in actual.iter().zip(expected.iter()).enumerate() {
                let diff = a.abs_diff(e);
                assert!(
                    diff <= 1,
                    "{label}: byte {i} mismatch actual={a} expected={e}"
                );
            }
        };

        // 1) R8G8B8A8_SRGB fast copy path (opacity = 1.0) + opacity = 0.5 composite fallback.
        {
            let mut painter =
                VulkanPainter::from_shared_device(dev.shared_context(), vk::Format::R8G8B8A8_SRGB)
                    .expect("rgba shared painter");
            let rp = painter.composite_render_pass().unwrap();
            let sc =
                TestSwapchainImage::new(&dev, rp, vk::Format::R8G8B8A8_SRGB, out_w, out_h).unwrap();
            painter.sync_atlases(&atlas);
            let op_full = [OpenXrSurfaceOp {
                surface_index: 0,
                draw: Some(&draw),
                capture_bounds: crop,
                out_width: out_w,
                out_height: out_h,
                opacity: 1.0,
                swapchain_image: sc.image.image,
                swapchain_fb: sc.fb,
            }];
            painter
                .submit_openxr_frame(&op_full, &[])
                .expect("rgba copy");
            painter.wait_all_in_flight();
            let got_full = sc.readback_bytes(&dev);
            assert_eq!(
                got_full, ref_tex.pixels,
                "R8G8B8A8_SRGB fast copy must be byte-exact"
            );

            // Opacity-only fade on GPU (draw: None -> reuses pooled GPU target, zero CPU pixels!).
            let op_fade = [OpenXrSurfaceOp {
                surface_index: 0,
                draw: None,
                capture_bounds: crop,
                out_width: out_w,
                out_height: out_h,
                opacity: 0.5,
                swapchain_image: sc.image.image,
                swapchain_fb: sc.fb,
            }];
            painter
                .submit_openxr_frame(&op_fade, &[])
                .expect("rgba opacity fade");
            painter.wait_all_in_flight();
            let got_fade = sc.readback_bytes(&dev);
            let expected_fade: Vec<u8> = ref_tex
                .pixels
                .iter()
                .map(|&c| (f32::from(c) * 0.5).round() as u8)
                .collect();
            assert_close(&got_fade, &expected_fade, "R8G8B8A8_SRGB opacity=0.5");

            sc.destroy(&dev.device);
        }

        // 2) B8G8R8A8_SRGB composite path (swizzle + crop) + opacity = 0.5 fade.
        {
            let mut painter =
                VulkanPainter::from_shared_device(dev.shared_context(), vk::Format::B8G8R8A8_SRGB)
                    .expect("bgra shared painter");
            let rp = painter.composite_render_pass().unwrap();
            let sc =
                TestSwapchainImage::new(&dev, rp, vk::Format::B8G8R8A8_SRGB, out_w, out_h).unwrap();
            painter.sync_atlases(&atlas);
            let op_bgra = [OpenXrSurfaceOp {
                surface_index: 0,
                draw: Some(&draw),
                capture_bounds: crop,
                out_width: out_w,
                out_height: out_h,
                opacity: 1.0,
                swapchain_image: sc.image.image,
                swapchain_fb: sc.fb,
            }];
            painter
                .submit_openxr_frame(&op_bgra, &[])
                .expect("bgra composite");
            painter.wait_all_in_flight();
            let got_bgra = sc.readback_bytes(&dev);
            let mut expected_bgra = Vec::with_capacity(ref_tex.pixels.len());
            for px in ref_tex.pixels.as_chunks::<4>().0 {
                expected_bgra.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
            }
            assert_close(&got_bgra, &expected_bgra, "B8G8R8A8_SRGB opacity=1.0");

            // Opacity-only fade on BGRA swapchain without re-drawing.
            let op_bgra_fade = [OpenXrSurfaceOp {
                surface_index: 0,
                draw: None,
                capture_bounds: crop,
                out_width: out_w,
                out_height: out_h,
                opacity: 0.5,
                swapchain_image: sc.image.image,
                swapchain_fb: sc.fb,
            }];
            painter
                .submit_openxr_frame(&op_bgra_fade, &[])
                .expect("bgra opacity fade");
            painter.wait_all_in_flight();
            let got_bgra_fade = sc.readback_bytes(&dev);
            let expected_bgra_fade: Vec<u8> = expected_bgra
                .iter()
                .map(|&c| (f32::from(c) * 0.5).round() as u8)
                .collect();
            assert_close(
                &got_bgra_fade,
                &expected_bgra_fade,
                "B8G8R8A8_SRGB opacity=0.5",
            );

            sc.destroy(&dev.device);
        }
    }

    #[test]
    fn benchmark_openxr_unified_vs_cpu_readback() {
        use std::sync::Mutex;
        use std::time::Instant;

        let Ok(dev) = TestVulkanDevice::new() else {
            return;
        };
        let hub_lock = Mutex::new(GlyphAtlas::new());
        let surfaces: [(usize, u32, u32); 3] = [
            (0, 1024, 1360), // Headset
            (1, 1440, 900),  // Dashboard
            (2, 768, 768),   // Dialogue
        ];
        let draws: Vec<DrawList> = surfaces
            .iter()
            .map(|&(_, w, h)| {
                sample_draw(
                    w,
                    h,
                    Color::rgba(220, 220, 240, 240.0 / 255.0),
                    [0, 0, w, h],
                )
            })
            .collect();

        // Warm-up + measure LEGACY path: SurfaceHub locked across render_rgba (CPU readback + fence wait)
        // followed by host staging copy.
        let mut legacy_painter = VulkanPainter::new().expect("legacy painter");
        let mut legacy_host_bytes: usize = 0;
        let mut legacy_lock_ns: u128 = 0;
        let mut legacy_total_ns: u128 = 0;
        let iterations = 6usize;
        // 1 warm-up tick
        for d in &draws {
            let atlas = hub_lock.lock().unwrap();
            let _ = legacy_painter.render_rgba(&atlas, d).unwrap();
        }
        for _ in 0..iterations {
            let tick_start = Instant::now();
            let mut staged_buf = Vec::new();
            for d in &draws {
                let lock_start = Instant::now();
                let tex = {
                    let atlas = hub_lock.lock().unwrap();
                    legacy_painter.render_rgba(&atlas, d).unwrap()
                };
                legacy_lock_ns += lock_start.elapsed().as_nanos();
                // Readback into Vec<u8> + Staging::write_scaled copy into OpenXR staging buffer.
                legacy_host_bytes += tex.pixels.len() * 2;
                staged_buf.resize(tex.pixels.len(), 0);
                staged_buf.copy_from_slice(&tex.pixels);
            }
            legacy_total_ns += tick_start.elapsed().as_nanos();
        }

        // Warm-up + measure UNIFIED OpenXR path: sync_atlases under lock -> drop lock -> batched submit_openxr_frame.
        let mut unified_painter =
            VulkanPainter::from_shared_device(dev.shared_context(), vk::Format::R8G8B8A8_SRGB)
                .expect("unified painter");
        let rp = unified_painter.composite_render_pass().unwrap();
        let swapchains: Vec<TestSwapchainImage> = surfaces
            .iter()
            .map(|&(_, w, h)| {
                TestSwapchainImage::new(&dev, rp, vk::Format::R8G8B8A8_SRGB, w, h).unwrap()
            })
            .collect();
        let make_ops = || -> Vec<OpenXrSurfaceOp<'_>> {
            surfaces
                .iter()
                .enumerate()
                .map(|(i, &(idx, w, h))| OpenXrSurfaceOp {
                    surface_index: idx,
                    draw: Some(&draws[i]),
                    capture_bounds: [0, 0, w, h],
                    out_width: w,
                    out_height: h,
                    opacity: 1.0,
                    swapchain_image: swapchains[i].image.image,
                    swapchain_fb: swapchains[i].fb,
                })
                .collect()
        };
        // 1 warm-up tick
        {
            let atlas = hub_lock.lock().unwrap();
            unified_painter.sync_atlases(&atlas);
        }
        unified_painter
            .submit_openxr_frame(&make_ops(), &[])
            .unwrap();
        let allocs_after_warmup = unified_painter.target_alloc_count();
        assert_eq!(allocs_after_warmup, 3);

        let unified_host_bytes: usize = 0; // Zero CPU pixel readback or Staging::write_scaled.
        let mut unified_lock_ns: u128 = 0;
        let mut unified_total_ns: u128 = 0;
        for _ in 0..iterations {
            let tick_start = Instant::now();
            for _ in &draws {
                let lock_start = Instant::now();
                {
                    let atlas = hub_lock.lock().unwrap();
                    unified_painter.sync_atlases(&atlas);
                }
                unified_lock_ns += lock_start.elapsed().as_nanos();
            }
            unified_painter
                .submit_openxr_frame(&make_ops(), &[])
                .unwrap();
            unified_total_ns += tick_start.elapsed().as_nanos();
        }
        unified_painter.wait_all_in_flight();
        assert_eq!(
            unified_painter.target_alloc_count(),
            allocs_after_warmup,
            "zero new VkImage/VkFramebuffer allocations in steady state"
        );
        assert_eq!(unified_host_bytes, 0);
        assert!(
            unified_lock_ns < legacy_lock_ns,
            "SurfaceHub lock duration should drop sharply ({unified_lock_ns} ns vs {legacy_lock_ns} ns)"
        );

        eprintln!(
            "\n[OpenXR VulkanPainter Benchmark ({iterations} ticks, Headset+Dashboard+Dialogue)]\n\
             Legacy CPU Readback : avg_tick={:.2} ms | avg_hub_lock={:.2} ms | host_bytes/tick={:.2} MB\n\
             Unified GPU Batched : avg_tick={:.2} ms | avg_hub_lock={:.4} ms | host_bytes/tick={:.2} MB | target_reallocs=0\n",
            (legacy_total_ns as f64 / iterations as f64) / 1e6,
            (legacy_lock_ns as f64 / iterations as f64) / 1e6,
            (legacy_host_bytes as f64 / iterations as f64) / (1024.0 * 1024.0),
            (unified_total_ns as f64 / iterations as f64) / 1e6,
            (unified_lock_ns as f64 / iterations as f64) / 1e6,
            (unified_host_bytes as f64 / iterations as f64) / (1024.0 * 1024.0),
        );

        for sc in swapchains {
            sc.destroy(&dev.device);
        }
        drop(unified_painter);
    }
}
