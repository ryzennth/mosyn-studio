use std::collections::HashMap;
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use dm_core::{
    BlendingMode, Color, EffectParamValue, EffectRef, EffectSchema, FillType, GradientType,
    GroupMode, Mat4, Scene, SceneElement, SceneElementType, TextureCropMode,
};
use wgpu::util::DeviceExt;

use crate::error::RenderError;
use crate::pipeline::{
    blend_mode_id, BASE_WGSL, BLEND_WGSL, EDGE_BLUR_WGSL, KAWASE_BLUR_WGSL, OUTPUT_TEXTURE_FORMAT,
    PRESENT_WGSL, WORK_TEXTURE_FORMAT,
};
use crate::tessellate::{
    tessellate_drawing, tessellate_live_shape_scaled, tessellate_spline_fill, Mesh2D, Vertex2D,
};
use crate::text::{bucket_font_px, recommended_atlas_size, FontAtlas};

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct BaseUniforms {
    mvp: [[f32; 4]; 4],
    solid_color: [f32; 4],
    grad_start_end: [f32; 4],
    params: [f32; 4],       // x=fill_mode, y=crop_mode, z=opacity, w=stop_count
    media_aspect: [f32; 4], // x=target_aspect, y=media_aspect, z=is_alpha_mask, w=is_srgb_tex
    stop_offsets: [[f32; 4]; 2],
    stop_colors: [[f32; 4]; 8],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct BlendUniforms {
    mode: u32,
    opacity: f32,
    _pad0: u32,
    _pad1: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct BlurUniforms {
    direction: [f32; 2],
    radius: f32,
    tint_strength: f32,
    tint_color: [f32; 4],
    offset: [f32; 2],
    _pad: [f32; 2],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct KawaseUniforms {
    texel_size: [f32; 2],
    offset: f32,
    tint_strength: f32,
    tint_color: [f32; 4],
    uv_offset: [f32; 2],
    _pad: [f32; 2],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct EffectUniforms {
    resolution_time: [f32; 4],
    p0: [f32; 4],
    p1: [f32; 4],
    p2: [f32; 4],
    p3: [f32; 4],
    color0: [f32; 4],
    color1: [f32; 4],
}

/// Offscreen texture wrapper used for ping-pong compositing and zero-copy preview.
pub struct OffscreenTarget {
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub width: u32,
    pub height: u32,
    pub format: wgpu::TextureFormat,
}

impl OffscreenTarget {
    pub fn new(
        device: &wgpu::Device,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
        label: &str,
    ) -> Result<Self, RenderError> {
        if width == 0 || height == 0 {
            return Err(RenderError::InvalidDimensions { width, height });
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Ok(Self {
            texture,
            view,
            width,
            height,
            format,
        })
    }

    pub fn new_msaa(
        device: &wgpu::Device,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
        sample_count: u32,
        label: &str,
    ) -> Result<Self, RenderError> {
        if width == 0 || height == 0 {
            return Err(RenderError::InvalidDimensions { width, height });
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Ok(Self {
            texture,
            view,
            width,
            height,
            format,
        })
    }
}

/// Offscreen ping-pong texture pair (`A`/`B`) for arbitrary blend modes and multi-pass effects.
pub struct PingPongTargets {
    pub a: OffscreenTarget,
    pub b: OffscreenTarget,
    pub layer: OffscreenTarget,
    pub layer_msaa: OffscreenTarget,
    pub blur_scratch: OffscreenTarget,
    pub group_a: OffscreenTarget,
    pub group_b: OffscreenTarget,
    pub group_mask: OffscreenTarget,
    pub kawase_levels: Vec<OffscreenTarget>,
    pub present_srgb: OffscreenTarget,
    current_is_a: bool,
}

impl PingPongTargets {
    pub fn new(device: &wgpu::Device, width: u32, height: u32) -> Result<Self, RenderError> {
        let mut kawase_levels = Vec::with_capacity(5);
        let mut lw = width;
        let mut lh = height;
        for i in 0..5 {
            lw = (lw / 2).max(1);
            lh = (lh / 2).max(1);
            kawase_levels.push(OffscreenTarget::new(
                device,
                lw,
                lh,
                WORK_TEXTURE_FORMAT,
                &format!("dm_kawase_l{i}"),
            )?);
        }
        Ok(Self {
            a: OffscreenTarget::new(device, width, height, WORK_TEXTURE_FORMAT, "dm_pingpong_a")?,
            b: OffscreenTarget::new(device, width, height, WORK_TEXTURE_FORMAT, "dm_pingpong_b")?,
            layer: OffscreenTarget::new(device, width, height, WORK_TEXTURE_FORMAT, "dm_layer")?,
            layer_msaa: OffscreenTarget::new_msaa(
                device,
                width,
                height,
                WORK_TEXTURE_FORMAT,
                4,
                "dm_layer_msaa4",
            )?,
            blur_scratch: OffscreenTarget::new(
                device,
                width,
                height,
                WORK_TEXTURE_FORMAT,
                "dm_blur_scratch",
            )?,
            group_a: OffscreenTarget::new(device, width, height, WORK_TEXTURE_FORMAT, "dm_group_a")?,
            group_b: OffscreenTarget::new(device, width, height, WORK_TEXTURE_FORMAT, "dm_group_b")?,
            group_mask: OffscreenTarget::new(
                device,
                width,
                height,
                WORK_TEXTURE_FORMAT,
                "dm_group_mask",
            )?,
            kawase_levels,
            present_srgb: OffscreenTarget::new(
                device,
                width,
                height,
                OUTPUT_TEXTURE_FORMAT,
                "dm_present_srgb",
            )?,
            current_is_a: true,
        })
    }

    pub fn width(&self) -> u32 {
        self.a.width
    }

    pub fn height(&self) -> u32 {
        self.a.height
    }

    pub fn active(&self) -> &OffscreenTarget {
        if self.current_is_a {
            &self.a
        } else {
            &self.b
        }
    }

    pub fn inactive(&self) -> &OffscreenTarget {
        if self.current_is_a {
            &self.b
        } else {
            &self.a
        }
    }

    pub fn swap(&mut self) {
        self.current_is_a = !self.current_is_a;
    }

    pub fn reset_active(&mut self) {
        self.current_is_a = true;
    }
}

struct GpuPipelines {
    device: Arc<wgpu::Device>,
    queue: Arc<wgpu::Queue>,
    base_pipeline: wgpu::RenderPipeline,
    base_bgl: wgpu::BindGroupLayout,
    blend_pipeline: wgpu::RenderPipeline,
    blend_bgl: wgpu::BindGroupLayout,
    blur_pipeline: wgpu::RenderPipeline,
    blur_bgl: wgpu::BindGroupLayout,
    kawase_down_pipeline: wgpu::RenderPipeline,
    kawase_up_pipeline: wgpu::RenderPipeline,
    kawase_bgl: wgpu::BindGroupLayout,
    effect_bgl: wgpu::BindGroupLayout,
    effect_pl: wgpu::PipelineLayout,
    effect_backdrop_bgl: wgpu::BindGroupLayout,
    effect_backdrop_pl: wgpu::PipelineLayout,
    effect_pipelines: HashMap<String, wgpu::RenderPipeline>,
    effect_sources: HashMap<String, String>,
    effect_schemas: HashMap<String, EffectSchema>,
    present_pipeline: wgpu::RenderPipeline,
    present_bgl: wgpu::BindGroupLayout,
    linear_sampler: wgpu::Sampler,
    white_tex_view: wgpu::TextureView,
}

struct GpuFontAtlas {
    atlas: FontAtlas,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

/// GPU compositor operating strictly in **linear color space + premultiplied alpha**
/// using offscreen ping-pong render passes for all 29 [`BlendingMode`]s.
///
/// Can run headless (export/thumbnails/tests) or share an `egui-wgpu` device for zero-copy preview.
struct GpuMediaTexture {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    width: u32,
    height: u32,
}

pub struct OffscreenRenderer {
    gpu: GpuPipelines,
    targets: Option<PingPongTargets>,
    font_bytes: HashMap<String, Vec<u8>>,
    font_atlases: HashMap<(String, u32), GpuFontAtlas>,
    media_textures: HashMap<String, GpuMediaTexture>,
}

impl OffscreenRenderer {
    /// Creates a headless `wgpu` instance/device for offscreen export, thumbnails, or tests.
    pub fn new_headless() -> Result<Self, RenderError> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .map_err(|_| RenderError::NoAdapter)?;

        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("dm-render-headless"),
            ..Default::default()
        }))
        .map_err(|e| RenderError::RequestDevice(e.to_string()))?;

        Ok(Self::from_device(Arc::new(device), Arc::new(queue)))
    }

    /// Creates a renderer sharing an existing `egui-wgpu` [`wgpu::Device`] and [`wgpu::Queue`]
    /// so preview textures can be sampled directly without CPU readback (**zero-copy**).
    pub fn from_device(device: Arc<wgpu::Device>, queue: Arc<wgpu::Queue>) -> Self {
        let linear_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("dm_linear_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let white_tex = device.create_texture_with_data(
            &queue,
            &wgpu::TextureDescriptor {
                label: Some("dm_white_fallback"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &[255, 255, 255, 255],
        );
        let white_tex_view = white_tex.create_view(&wgpu::TextureViewDescriptor::default());

        // --- Base geometry pipeline ---
        let base_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("dm_base_wgsl"),
            source: wgpu::ShaderSource::Wgsl(BASE_WGSL.into()),
        });
        let base_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("dm_base_bgl"),
            entries: &[
                uniform_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT),
                tex_entry(1),
                sampler_entry(2),
            ],
        });
        let base_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("dm_base_pl"),
            bind_group_layouts: &[Some(&base_bgl)],
            immediate_size: 0,
        });
        let base_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("dm_base_pipeline"),
            layout: Some(&base_pl),
            vertex: wgpu::VertexState {
                module: &base_shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(Vertex2D::layout())],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &base_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: WORK_TEXTURE_FORMAT,
                    // Hardware overwrite inside isolated layer buffer; all blending runs in blend.wgsl.
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState {
                count: 4,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview_mask: None,
            cache: None,
        });

        // --- Ping-pong blend pipeline (all 29 BlendingModes) ---
        let blend_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("dm_blend_wgsl"),
            source: wgpu::ShaderSource::Wgsl(BLEND_WGSL.into()),
        });
        let blend_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("dm_blend_bgl"),
            entries: &[
                uniform_entry(0, wgpu::ShaderStages::FRAGMENT),
                tex_entry(1),
                tex_entry(2),
                sampler_entry(3),
            ],
        });
        let blend_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("dm_blend_pl"),
            bind_group_layouts: &[Some(&blend_bgl)],
            immediate_size: 0,
        });
        let blend_pipeline = fullscreen_pipeline(
            &device,
            "dm_blend_pipeline",
            &blend_pl,
            &blend_shader,
            "fs_blend",
            WORK_TEXTURE_FORMAT,
        );

        // --- Edge blur / shadow / glow pipeline ---
        let blur_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("dm_edge_blur_wgsl"),
            source: wgpu::ShaderSource::Wgsl(EDGE_BLUR_WGSL.into()),
        });
        let blur_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("dm_blur_bgl"),
            entries: &[
                uniform_entry(0, wgpu::ShaderStages::FRAGMENT),
                tex_entry(1),
                sampler_entry(2),
            ],
        });
        let blur_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("dm_blur_pl"),
            bind_group_layouts: &[Some(&blur_bgl)],
            immediate_size: 0,
        });
        let blur_pipeline = fullscreen_pipeline(
            &device,
            "dm_blur_pipeline",
            &blur_pl,
            &blur_shader,
            "fs_blur",
            WORK_TEXTURE_FORMAT,
        );

        // --- Dual Kawase multi-pass blur pyramid pipelines ---
        let kawase_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("dm_kawase_blur_wgsl"),
            source: wgpu::ShaderSource::Wgsl(KAWASE_BLUR_WGSL.into()),
        });
        let kawase_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("dm_kawase_bgl"),
            entries: &[
                uniform_entry(0, wgpu::ShaderStages::FRAGMENT),
                tex_entry(1),
                sampler_entry(2),
            ],
        });
        let kawase_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("dm_kawase_pl"),
            bind_group_layouts: &[Some(&kawase_bgl)],
            immediate_size: 0,
        });
        let kawase_down_pipeline = fullscreen_pipeline(
            &device,
            "dm_kawase_down_pipeline",
            &kawase_pl,
            &kawase_shader,
            "fs_downsample",
            WORK_TEXTURE_FORMAT,
        );
        let kawase_up_pipeline = fullscreen_pipeline(
            &device,
            "dm_kawase_up_pipeline",
            &kawase_pl,
            &kawase_shader,
            "fs_upsample",
            WORK_TEXTURE_FORMAT,
        );

        // --- Data-driven effect layout ---
        let effect_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("dm_effect_bgl"),
            entries: &[
                uniform_entry(0, wgpu::ShaderStages::FRAGMENT),
                tex_entry(1),
                sampler_entry(2),
            ],
        });
        let effect_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("dm_effect_pl"),
            bind_group_layouts: &[Some(&effect_bgl)],
            immediate_size: 0,
        });
        let effect_backdrop_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("dm_effect_backdrop_bgl"),
            entries: &[
                uniform_entry(0, wgpu::ShaderStages::FRAGMENT),
                tex_entry(1),
                sampler_entry(2),
                tex_entry(3),
            ],
        });
        let effect_backdrop_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("dm_effect_backdrop_pl"),
            bind_group_layouts: &[Some(&effect_backdrop_bgl)],
            immediate_size: 0,
        });

        // --- Output boundary present pipeline (Linear premul -> sRGB) ---
        let present_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("dm_present_wgsl"),
            source: wgpu::ShaderSource::Wgsl(PRESENT_WGSL.into()),
        });
        let present_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("dm_present_bgl"),
            entries: &[tex_entry(0), sampler_entry(1)],
        });
        let present_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("dm_present_pl"),
            bind_group_layouts: &[Some(&present_bgl)],
            immediate_size: 0,
        });
        let present_pipeline = fullscreen_pipeline(
            &device,
            "dm_present_pipeline",
            &present_pl,
            &present_shader,
            "fs_present",
            OUTPUT_TEXTURE_FORMAT,
        );

        Self {
            gpu: GpuPipelines {
                device,
                queue,
                base_pipeline,
                base_bgl,
                blend_pipeline,
                blend_bgl,
                blur_pipeline,
                blur_bgl,
                kawase_down_pipeline,
                kawase_up_pipeline,
                kawase_bgl,
                effect_bgl,
                effect_pl,
                effect_backdrop_bgl,
                effect_backdrop_pl,
                effect_pipelines: HashMap::new(),
                effect_sources: HashMap::new(),
                effect_schemas: HashMap::new(),
                present_pipeline,
                present_bgl,
                linear_sampler,
                white_tex_view,
            },
            targets: None,
            font_bytes: HashMap::new(),
            font_atlases: HashMap::new(),
            media_textures: HashMap::new(),
        }
    }

    /// Uploads or replaces a straight sRGB `RGBA8` media texture (PNG/JPG/decoded video frame).
    /// Shaders sample it with `is_srgb_tex = 1.0`, converting cleanly to linear premultiplied alpha.
    pub fn set_media_texture_rgba8(&mut self, key: String, width: u32, height: u32, rgba: &[u8]) {
        if width == 0 || height == 0 {
            return;
        }
        let expected = (width as usize)
            .saturating_mul(height as usize)
            .saturating_mul(4);
        if rgba.len() < expected {
            return;
        }
        let data = &rgba[..expected];
        let needs_alloc = self
            .media_textures
            .get(&key)
            .is_none_or(|t| t.width != width || t.height != height);
        if needs_alloc {
            let texture = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("dm_media_texture"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            self.gpu.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(width * 4),
                    rows_per_image: Some(height),
                },
                wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
            self.media_textures.insert(
                key,
                GpuMediaTexture {
                    texture,
                    view,
                    width,
                    height,
                },
            );
        } else if let Some(existing) = self.media_textures.get(&key) {
            self.gpu.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &existing.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(width * 4),
                    rows_per_image: Some(height),
                },
                wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
        }
    }

    pub fn has_media_texture(&self, key: &str) -> bool {
        self.media_textures.contains_key(key)
    }

    pub fn clear_media_textures(&mut self) {
        self.media_textures.clear();
    }

    /// Registers raw `.ttf`/`.otf` font bytes under a key (e.g. `"family::style"` or `"__default__"`).
    /// Atlases are created lazily on first GPU render of a `Text` layer using that font.
    pub fn register_font_bytes(&mut self, key: String, bytes: Vec<u8>) {
        if self.font_bytes.get(&key).is_some_and(|existing| existing.len() == bytes.len() && existing == &bytes) {
            return;
        }
        self.font_atlases.retain(|(k, _), _| k != &key);
        self.font_bytes.insert(key, bytes);
    }

    pub fn has_font(&self, key: &str) -> bool {
        self.font_bytes.contains_key(key)
    }

    #[allow(clippy::type_complexity)]
    fn collect_text_draws(
        &mut self,
        scene: &Scene,
        time_ms: f64,
        preview_dpr: f32,
        depth: usize,
        out: &mut HashMap<u64, ((String, u32), Mesh2D, Option<(Mesh2D, Color, [f32; 2])>)>,
    ) {
        if depth > 8 {
            return;
        }
        for el in &scene.elements {
            if !el.is_active_at(time_ms) {
                continue;
            }
            if el.element_type == SceneElementType::Scene {
                if let Some(sub) = el.nested_scene.as_deref() {
                    let lt = el.local_time_ms(time_ms);
                    self.collect_text_draws(sub, lt, preview_dpr, depth + 1, out);
                }
                continue;
            }
            if el.element_type != SceneElementType::Text {
                continue;
            }
            let Some(txt) = &el.text else {
                continue;
            };
            let local_t = el.local_time_ms(time_ms);
            let font_size = txt.size.evaluate(local_t).clamp(8.0, 512.0);
            let world = scene
                .resolve_world_matrix(el.id, time_ms)
                .unwrap_or(Mat4::IDENTITY);
            let (wsx, wsy) = matrix_scale_xy(&world);
            let effective_px = (font_size * wsx.max(wsy).max(0.1) * preview_dpr).clamp(16.0, 384.0);
            let bucket_px = bucket_font_px(effective_px);
            let fk = format!("{}::{}", txt.font_family.to_lowercase(), txt.font_style.to_lowercase());
            let resolved = if self.font_bytes.contains_key(&fk) {
                fk
            } else {
                "__default__".to_string()
            };
            let queue = self.gpu.queue.clone();
            let Some(gpu_atlas) = self.ensure_font_atlas(&resolved, bucket_px) else {
                continue;
            };
            let layout = gpu_atlas.atlas.layout_text_at(txt, local_t);
            if gpu_atlas.atlas.take_dirty() {
                let sz = gpu_atlas.atlas.width();
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &gpu_atlas.texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    gpu_atlas.atlas.r8_pixels(),
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(sz),
                        rows_per_image: Some(sz),
                    },
                    wgpu::Extent3d {
                        width: sz,
                        height: sz,
                        depth_or_array_layers: 1,
                    },
                );
            }
            let pill = if txt.bg_highlight_enabled && layout.has_content {
                let w = (layout.max[0] - layout.min[0]).max(4.0) + txt.bg_highlight_pad_x * 2.0;
                let h = (layout.max[1] - layout.min[1]).max(4.0) + txt.bg_highlight_pad_y * 2.0;
                let cx = (layout.min[0] + layout.max[0]) * 0.5;
                let cy = (layout.min[1] + layout.max[1]) * 0.5;
                let mut params = std::collections::BTreeMap::new();
                params.insert(
                    "radius".to_string(),
                    dm_core::Keyable::constant(txt.bg_highlight_radius.clamp(0.0, 200.0)),
                );
                let live = dm_core::LiveShapeRef {
                    kind: dm_core::LiveShapeKind::RoundRect,
                    params,
                };
                tessellate_live_shape_scaled(&live, w, h, wsx, wsy)
                    .ok()
                    .map(|m| (m, txt.bg_highlight_color, [cx, cy]))
            } else {
                None
            };
            out.insert(el.id, ((resolved, bucket_px), layout.mesh, pill));
        }
    }

    fn precompile_scene_effects(&mut self, scene: &Scene, time_ms: f64, depth: usize) {
        if depth > 8 {
            return;
        }
        for el in &scene.elements {
            if !el.is_active_at(time_ms) || !el.element_type.is_renderable() {
                continue;
            }
            if el.element_type == SceneElementType::Scene {
                if let Some(sub) = el.nested_scene.as_deref() {
                    self.precompile_scene_effects(sub, el.local_time_ms(time_ms), depth + 1);
                }
            }
            for fx in &el.effects {
                if fx.enabled && !is_scene_time_utility_effect(&fx.effect_id) {
                    let _ = self.gpu.ensure_effect_compiled(&fx.effect_id);
                }
            }
        }
    }

    fn ensure_font_atlas(&mut self, key: &str, bucket_px: u32) -> Option<&mut GpuFontAtlas> {
        let resolved_key = if self.font_bytes.contains_key(key) {
            key
        } else if self.font_bytes.contains_key("__default__") {
            "__default__"
        } else {
            return None;
        };
        let atlas_key = (resolved_key.to_string(), bucket_px);
        if !self.font_atlases.contains_key(&atlas_key) {
            // Keep atlas cache bounded if user zooms across many sizes.
            if self.font_atlases.len() >= 20 {
                self.font_atlases.retain(|(k, _), _| k == resolved_key);
            }
            let bytes = self.font_bytes.get(resolved_key)?.clone();
            let atlas_size = recommended_atlas_size(bucket_px);
            let atlas = FontAtlas::from_font_bytes(bytes, bucket_px as f32, atlas_size).ok()?;
            let size = atlas.width();
            let texture = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("dm_font_atlas"),
                size: wgpu::Extent3d {
                    width: size,
                    height: size,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            self.font_atlases.insert(
                atlas_key.clone(),
                GpuFontAtlas {
                    atlas,
                    texture,
                    view,
                },
            );
        }
        self.font_atlases.get_mut(&atlas_key)
    }

    pub fn ensure_targets(&mut self, width: u32, height: u32) -> Result<bool, RenderError> {
        let needs_alloc = match &self.targets {
            Some(t) => t.width() != width || t.height() != height,
            None => true,
        };
        if needs_alloc {
            self.targets = Some(PingPongTargets::new(&self.gpu.device, width, height)?);
        }
        Ok(needs_alloc)
    }

    pub fn targets_size(&self) -> Option<(u32, u32)> {
        self.targets.as_ref().map(|t| (t.width(), t.height()))
    }

    /// Registers an effect lazily: stores only metadata & WGSL source without compiling a GPU pipeline.
    ///
    /// The `wgpu::RenderPipeline` is compiled on-demand the first time an active layer uses this effect
    /// and cached in `effect_pipelines`.
    pub fn register_effect_lazy(&mut self, schema: EffectSchema, wgsl_source: String) {
        self.gpu.effect_sources.insert(schema.id.clone(), wgsl_source);
        self.gpu.effect_schemas.insert(schema.id.clone(), schema);
    }

    /// Registers and immediately compiles a data-driven WGSL effect shader (eager mode).
    pub fn register_effect(&mut self, schema: EffectSchema, wgsl_source: &str) {
        self.gpu
            .effect_sources
            .insert(schema.id.clone(), wgsl_source.to_string());
        self.gpu.effect_schemas.insert(schema.id.clone(), schema.clone());
        let _ = self.gpu.ensure_effect_compiled(&schema.id);
    }

    /// Returns the number of effects registered (metadata loaded).
    pub fn registered_effect_count(&self) -> usize {
        self.gpu.effect_schemas.len()
    }

    /// Returns the number of effect `wgpu::RenderPipeline`s actually compiled on the GPU so far.
    pub fn compiled_effect_count(&self) -> usize {
        self.gpu.effect_pipelines.len()
    }

    pub fn present_srgb_view(&self) -> Option<&wgpu::TextureView> {
        self.targets.as_ref().map(|t| &t.present_srgb.view)
    }

    pub fn present_srgb_texture(&self) -> Option<&wgpu::Texture> {
        self.targets.as_ref().map(|t| &t.present_srgb.texture)
    }

    /// Samples a single pixel from the linear premultiplied working buffer at normalized UV `[0..1]`
    /// and converts it accurately from **linear -> sRGB** (un-premultiplied) for the Eyedropper tool.
    pub fn sample_pixel_srgb(&self, u: f32, v: f32) -> Option<Color> {
        let targets = self.targets.as_ref()?;
        let w = targets.width();
        let h = targets.height();
        if w == 0 || h == 0 {
            return None;
        }
        let px = ((u.clamp(0.0, 1.0) * (w - 1) as f32).round() as u32).min(w - 1);
        let py = ((v.clamp(0.0, 1.0) * (h - 1) as f32).round() as u32).min(h - 1);

        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let staging = self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("dm_eyedropper_1x1"),
            size: u64::from(align),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("dm_eyedropper_copy"),
            });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &targets.active().texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x: px, y: py, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(align),
                    rows_per_image: Some(1),
                },
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        self.gpu.queue.submit(std::iter::once(encoder.finish()));

        let slice = staging.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        let _ = self.gpu.device.poll(wgpu::PollType::wait_indefinitely());
        rx.recv().ok()?.ok()?;
        let mapped = slice.get_mapped_range().ok()?;
        let r_lin = f16_to_f32(u16::from_le_bytes([mapped[0], mapped[1]]));
        let g_lin = f16_to_f32(u16::from_le_bytes([mapped[2], mapped[3]]));
        let b_lin = f16_to_f32(u16::from_le_bytes([mapped[4], mapped[5]]));
        let a = f16_to_f32(u16::from_le_bytes([mapped[6], mapped[7]])).clamp(0.0, 1.0);
        drop(mapped);
        staging.unmap();

        let (r_u, g_u, b_u) = if a > 1e-4 {
            (r_lin / a, g_lin / a, b_lin / a)
        } else {
            (0.0, 0.0, 0.0)
        };
        Some(Color::rgba(
            linear_to_srgb_f32(r_u),
            linear_to_srgb_f32(g_u),
            linear_to_srgb_f32(b_u),
            a,
        ))
    }

    /// Reads back 8-bit sRGB RGBA bytes (`width * height * 4`) from `present_srgb`.
    pub fn readback_present_rgba8(&self) -> Result<Vec<u8>, RenderError> {
        let targets = self
            .targets
            .as_ref()
            .ok_or(RenderError::InvalidDimensions { width: 0, height: 0 })?;
        self.gpu
            .readback_rgba8(&targets.present_srgb.texture, targets.width(), targets.height())
    }

    /// Reads back the linear premultiplied `Rgba16Float` active frame buffer and converts it
    /// cleanly to **straight (unpremultiplied) sRGB `RGBA8`** bytes (`width * height * 4`)
    /// suitable for lossless PNG encoding with zero dark fringe on transparent edges.
    pub fn readback_linear_srgb_straight_rgba8(&self) -> Result<Vec<u8>, RenderError> {
        let targets = self
            .targets
            .as_ref()
            .ok_or(RenderError::InvalidDimensions { width: 0, height: 0 })?;
        let linear_pixels = self.gpu.readback_rgba16f(
            &targets.active().texture,
            targets.width(),
            targets.height(),
        )?;
        Ok(linear_premul_to_srgb_straight_rgba8(&linear_pixels))
    }

    pub fn linear_view(&self) -> Option<&wgpu::TextureView> {
        self.targets.as_ref().map(|t| &t.active().view)
    }

    /// Renders a [`Scene`] at `time_ms` into the offscreen ping-pong compositor
    /// and presents the final frame to `present_srgb`.
    pub fn render_scene(
        &mut self,
        scene: &Scene,
        time_ms: f64,
        width: u32,
        height: u32,
    ) -> Result<&wgpu::TextureView, RenderError> {
        self.ensure_targets(width, height)?;
        // Pre-build scale-aware font atlases & text layouts for active Text layers before borrowing `self.gpu`.
        let mut text_draws: HashMap<
            u64,
            (
                (String, u32),
                Mesh2D,
                Option<(Mesh2D, Color, [f32; 2])>,
            ),
        > = HashMap::new();
        let preview_dpr = (width as f32 / scene.width.max(1) as f32)
            .max(height as f32 / scene.height.max(1) as f32)
            .max(0.25);
        self.collect_text_draws(scene, time_ms, preview_dpr, 0, &mut text_draws);
        // Pre-compile only the effects actually enabled in this frame (recursing into groups).
        self.precompile_scene_effects(scene, time_ms, 0);

        let targets = self
            .targets
            .as_mut()
            .ok_or(RenderError::InvalidDimensions { width, height })?;
        targets.reset_active();
        let gpu = &self.gpu;
        let font_atlases = &self.font_atlases;
        let media_textures = &self.media_textures;

        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("dm_render_scene"),
            });

        // 1. Clear active backing store with linear premultiplied scene background.
        let bg = scene.background.to_linear_premultiplied();
        {
            let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("dm_clear_bg"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &targets.active().view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: f64::from(bg[0]),
                            g: f64::from(bg[1]),
                            b: f64::from(bg[2]),
                            a: f64::from(bg[3]),
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                ..Default::default()
            });
        }

        // Projection matrix: use active Camera layer (2.5D/3D Perspective/Ortho) when present,
        // otherwise fall back cleanly to centered 2D orthographic projection.
        let active_camera = scene
            .elements
            .iter()
            .find(|e| e.is_active_at(time_ms) && e.element_type == SceneElementType::Camera)
            .and_then(|cam_el| {
                cam_el.camera_properties.as_ref().map(|props| {
                    let lt = cam_el.local_time_ms(time_ms);
                    let tr = cam_el.transform.evaluate(lt);
                    (props.clone(), tr, lt)
                })
            });

        let sw = scene.width.max(1) as f32;
        let sh = scene.height.max(1) as f32;
        let proj = if let Some((ref cam_props, ref cam_tr, cam_lt)) = active_camera {
            match cam_props.camera_type {
                dm_core::CameraType::Orthographic => Mat4::scale(2.0 / sw, -2.0 / sh, -1.0 / 10000.0)
                    .mul(Mat4::translation(-cam_tr.location.x, -cam_tr.location.y, 0.0)),
                dm_core::CameraType::Perspective => {
                    let fov = cam_props.fov.evaluate(cam_lt);
                    let base_dist = dm_core::CameraProperties::plane_distance(sh, fov);
                    let persp = Mat4::perspective(fov, sw / sh, 1.0, base_dist * 20.0);
                    let view = Mat4::translation(
                        -cam_tr.location.x,
                        -cam_tr.location.y,
                        -(base_dist + cam_tr.location.z),
                    )
                    .mul(Mat4::rotation_z(-cam_tr.rotation.to_radians()));
                    persp.mul(view)
                }
            }
        } else {
            Mat4::scale(2.0 / sw, -2.0 / sh, 1.0)
        };

        // 2. Render back-to-front so `scene.elements[0]` (top row in Layers & Timeline) is frontmost.
        for el in scene.elements.iter().rev() {
            if !el.is_active_at(time_ms) || !el.element_type.is_renderable() {
                continue;
            }
            let eval_time_ms = dm_core::quantize_layer_time_ms(el, time_ms);
            let (echo_behind, echo_front) = dm_core::echo_keyframe_samples(el, eval_time_ms);

            encode_echo_samples(
                gpu,
                &mut encoder,
                targets,
                scene,
                el,
                proj,
                &echo_behind,
            )?;

            let world = scene.resolve_world_matrix(el.id, eval_time_ms)?;
            let mvp = proj.mul(world);
            let local_t = el.local_time_ms(eval_time_ms);
            let opacity = el.transform.opacity.evaluate(local_t).clamp(0.0, 1.0);
            if opacity <= 0.001 {
                encode_echo_samples(gpu, &mut encoder, targets, scene, el, proj, &echo_front)?;
                continue;
            }

            if el.element_type == SceneElementType::Scene {
                let Some(sub_scene) = el.nested_scene.as_deref() else {
                    continue;
                };
                let ok = encode_group_into_layer(
                    gpu,
                    &mut encoder,
                    targets,
                    sub_scene,
                    local_t,
                    el.group_mode,
                    mvp,
                    opacity,
                    font_atlases,
                    media_textures,
                    &text_draws,
                )?;
                if !ok {
                    continue;
                }
            } else if el.element_type == SceneElementType::Text {
                let Some((atlas_key, text_mesh, pill_opt)) = text_draws.get(&el.id) else {
                    continue;
                };
                if text_mesh.is_empty() && pill_opt.is_none() {
                    continue;
                }
                let mut cleared_msaa = false;
                // Optional background highlight / pill behind text (rendered with 4x MSAA)
                if let Some((pill_mesh, pill_color, [cx, cy])) = pill_opt {
                    let pill_mvp = mvp.mul(Mat4::translation(*cx, *cy, 0.0));
                    let pill_u = BaseUniforms {
                        mvp: pill_mvp.cols,
                        solid_color: pill_color.to_linear_premultiplied(),
                        grad_start_end: [0.0, 0.0, 0.0, 1.0],
                        params: [0.0, 0.0, opacity, 0.0],
                        media_aspect: [1.0, 1.0, 0.0, 0.0],
                        stop_offsets: [[0.0; 4]; 2],
                        stop_colors: [[0.0; 4]; 8],
                    };
                    gpu.encode_mesh_draw(
                        &mut encoder,
                        &targets.layer_msaa.view,
                        &targets.layer.view,
                        true,
                        pill_mesh,
                        &pill_u,
                    );
                    cleared_msaa = true;
                }
                if !text_mesh.is_empty() {
                    if let Some(ga) = font_atlases.get(atlas_key) {
                        let mut text_u = build_element_uniforms(el, local_t, mvp, opacity);
                        text_u.params[0] = 4.0; // textured / alpha mask mode
                        text_u.params[1] = 0.0; // stretch = raw UV
                        text_u.media_aspect = [1.0, 1.0, 1.0, 0.0]; // is_alpha_mask = 1.0
                        gpu.encode_mesh_draw_with_tex(
                            &mut encoder,
                            &targets.layer_msaa.view,
                            &targets.layer.view,
                            !cleared_msaa,
                            text_mesh,
                            &text_u,
                            &ga.view,
                        );
                    }
                }
            } else {
                let (wsx, wsy) = matrix_scale_xy(&world);
                let mesh = build_element_mesh(el, wsx, wsy)?;
                if mesh.is_empty() {
                    continue;
                }
                let mut uniforms = build_element_uniforms(el, local_t, mvp, opacity);
                if el.fill_type == FillType::Media {
                    if let Some(mt) = el.fill_media.as_deref().and_then(|k| media_textures.get(k)) {
                        uniforms.params[0] = 4.0;
                        let media_aspect = mt.width.max(1) as f32 / mt.height.max(1) as f32;
                        uniforms.media_aspect = [1.0, media_aspect, 0.0, 1.0];
                        gpu.encode_mesh_draw_with_tex(
                            &mut encoder,
                            &targets.layer_msaa.view,
                            &targets.layer.view,
                            true,
                            &mesh,
                            &uniforms,
                            &mt.view,
                        );
                    } else {
                        // Missing or unloaded media: draw nothing rather than a misleading solid white box.
                        continue;
                    }
                } else {
                    gpu.encode_mesh_draw(
                        &mut encoder,
                        &targets.layer_msaa.view,
                        &targets.layer.view,
                        true,
                        &mesh,
                        &uniforms,
                    );
                }
            }

            // Execute applied data-driven effects via ping-pong passes (`layer` <-> `blur_scratch`).
            let mut layer_in_scratch = false;
            for fx in &el.effects {
                if !fx.enabled || is_scene_time_utility_effect(&fx.effect_id) {
                    continue;
                }
                let schema_opt = gpu.effect_schemas.get(&fx.effect_id);
                let fx_u = pack_effect_uniforms(schema_opt, fx, local_t, width, height);
                let (in_view, out_view) = if layer_in_scratch {
                    (&targets.blur_scratch.view, &targets.layer.view)
                } else {
                    (&targets.layer.view, &targets.blur_scratch.view)
                };

                // Upgrade `blur_gaussian` to multi-pass Dual Kawase pyramid for artifact-free large radii
                if fx.effect_id == "blur_gaussian" {
                    let radius = fx_u.p0[0].max(0.0);
                    if radius > 3.0 {
                        gpu.encode_kawase_blur(
                            &mut encoder,
                            in_view,
                            out_view,
                            &targets.kawase_levels,
                            radius,
                            0.0,
                            [0.0; 4],
                            [0.0, 0.0],
                        );
                        layer_in_scratch = !layer_in_scratch;
                        continue;
                    } else {
                        gpu.encode_edge_blur(
                            &mut encoder,
                            in_view,
                            &targets.inactive().view,
                            out_view,
                            width,
                            height,
                            radius,
                            0.0,
                            [0.0; 4],
                            [0.0, 0.0],
                        );
                        layer_in_scratch = !layer_in_scratch;
                        continue;
                    }
                }

                if !gpu.effect_pipelines.contains_key(&fx.effect_id) {
                    continue;
                }
                let reads_backdrop = schema_opt
                    .and_then(|s| s.passes.first())
                    .is_some_and(|p| p.reads_backdrop);
                gpu.encode_effect_pass(
                    &mut encoder,
                    &fx.effect_id,
                    in_view,
                    out_view,
                    if reads_backdrop {
                        Some(&targets.active().view)
                    } else {
                        None
                    },
                    &fx_u,
                );
                layer_in_scratch = !layer_in_scratch;
            }
            // Optional Camera 2.5D/3D Depth-of-Field blur & linear premultiplied Fog pass.
            let mut cam_layer_in_scratch = layer_in_scratch;
            if let Some((ref cam_props, ref cam_tr, cam_lt)) = active_camera {
                let layer_z = el.transform.location.evaluate(local_t).z;
                let dof_radius = cam_props.dof_blur_radius(cam_lt, layer_z);
                if dof_radius > 0.4 {
                    let (in_v, out_v) = if cam_layer_in_scratch {
                        (&targets.blur_scratch.view, &targets.layer.view)
                    } else {
                        (&targets.layer.view, &targets.blur_scratch.view)
                    };
                    if dof_radius > 4.0 {
                        gpu.encode_kawase_blur(
                            &mut encoder,
                            in_v,
                            out_v,
                            &targets.kawase_levels,
                            dof_radius.min(120.0),
                            0.0,
                            [0.0; 4],
                            [0.0, 0.0],
                        );
                    } else {
                        gpu.encode_edge_blur(
                            &mut encoder,
                            in_v,
                            &targets.inactive().view,
                            out_v,
                            width,
                            height,
                            dof_radius,
                            0.0,
                            [0.0; 4],
                            [0.0, 0.0],
                        );
                    }
                    cam_layer_in_scratch = !cam_layer_in_scratch;
                }
                let depth = (layer_z - cam_tr.location.z).abs();
                let fog_t = cam_props.fog_factor(cam_lt, depth);
                if fog_t > 0.01 {
                    let fog_col = cam_props.fog_color.evaluate(cam_lt).to_linear_premultiplied();
                    let (in_v, out_v) = if cam_layer_in_scratch {
                        (&targets.blur_scratch.view, &targets.layer.view)
                    } else {
                        (&targets.layer.view, &targets.blur_scratch.view)
                    };
                    gpu.encode_edge_blur(
                        &mut encoder,
                        in_v,
                        &targets.inactive().view,
                        out_v,
                        width,
                        height,
                        0.5,
                        fog_t,
                        fog_col,
                        [0.0, 0.0],
                    );
                    cam_layer_in_scratch = !cam_layer_in_scratch;
                }
            }
            let layer_in_scratch = cam_layer_in_scratch;
            let final_layer_view = if layer_in_scratch {
                &targets.blur_scratch.view
            } else {
                &targets.layer.view
            };

            // Optional drop shadow rendered via Dual Kawase (large) or separable Gaussian (small) in linear premul alpha.
            if let Some(shadow_keyable) = &el.drop_shadow {
                let shadow = shadow_keyable.evaluate(local_t);
                if shadow.enabled && shadow.alpha > 0.001 {
                    let tint = Color::rgba(
                        shadow.color.r,
                        shadow.color.g,
                        shadow.color.b,
                        shadow.color.a * shadow.alpha,
                    )
                    .to_linear_premultiplied();
                    let offset = [
                        shadow.offset.x / scene.width.max(1) as f32,
                        shadow.offset.y / scene.height.max(1) as f32,
                    ];
                    let scratch_tmp = if layer_in_scratch {
                        &targets.layer.view
                    } else {
                        &targets.blur_scratch.view
                    };
                    if shadow.size > 4.0 {
                        gpu.encode_kawase_blur(
                            &mut encoder,
                            final_layer_view,
                            &targets.inactive().view,
                            &targets.kawase_levels,
                            shadow.size,
                            1.0,
                            tint,
                            offset,
                        );
                    } else {
                        gpu.encode_edge_blur(
                            &mut encoder,
                            final_layer_view,
                            scratch_tmp,
                            &targets.inactive().view,
                            width,
                            height,
                            shadow.size.max(1.0),
                            1.0,
                            tint,
                            offset,
                        );
                    }
                    gpu.encode_blend_pass(
                        &mut encoder,
                        &targets.active().view,
                        &targets.inactive().view,
                        scratch_tmp,
                        BlendingMode::Normal,
                        1.0,
                    );
                    gpu.encode_blend_pass(
                        &mut encoder,
                        scratch_tmp,
                        final_layer_view,
                        &targets.inactive().view,
                        el.blending_mode,
                        1.0,
                    );
                    targets.swap();
                    continue;
                }
            }

            // Ping-pong blend final layer onto `active`, writing to `inactive`, then swap.
            gpu.encode_blend_pass(
                &mut encoder,
                &targets.active().view,
                final_layer_view,
                &targets.inactive().view,
                el.blending_mode,
                1.0,
            );
            targets.swap();
            encode_echo_samples(gpu, &mut encoder, targets, scene, el, proj, &echo_front)?;
        }

        // 3. Output boundary pass: convert linear premultiplied `active` -> sRGB `present_srgb`.
        gpu.encode_present_pass(&mut encoder, &targets.active().view, &targets.present_srgb.view);

        gpu.queue.submit(std::iter::once(encoder.finish()));
        Ok(&targets.present_srgb.view)
    }

    /// Executes a single ping-pong blend pass on two linear premultiplied RGBA pixels/textures.
    /// Useful for verifying all 29 blend equations deterministically on the GPU.
    pub fn test_blend_colors(
        &mut self,
        dst_linear_premul: [f32; 4],
        src_linear_premul: [f32; 4],
        mode: BlendingMode,
        opacity: f32,
    ) -> Result<[f32; 4], RenderError> {
        self.ensure_targets(1, 1)?;
        let gpu = &self.gpu;
        let targets = self
            .targets
            .as_mut()
            .ok_or(RenderError::InvalidDimensions { width: 1, height: 1 })?;

        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("dm_test_blend"),
            });

        let to_color = |c: [f32; 4]| wgpu::Color {
            r: f64::from(c[0]),
            g: f64::from(c[1]),
            b: f64::from(c[2]),
            a: f64::from(c[3]),
        };

        {
            let _p = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("dm_clear_dst"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &targets.a.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(to_color(dst_linear_premul)),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                ..Default::default()
            });
        }
        {
            let _p = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("dm_clear_src"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &targets.layer.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(to_color(src_linear_premul)),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                ..Default::default()
            });
        }

        gpu.encode_blend_pass(
            &mut encoder,
            &targets.a.view,
            &targets.layer.view,
            &targets.b.view,
            mode,
            opacity,
        );
        gpu.queue.submit(std::iter::once(encoder.finish()));

        let pixels = gpu.readback_rgba16f(&targets.b.texture, 1, 1)?;
        Ok(pixels[0])
    }

    /// Reads back linear premultiplied RGBA (`[f32; 4]`) from an `Rgba16Float` target.
    pub fn readback_rgba16f(
        &self,
        texture: &wgpu::Texture,
        width: u32,
        height: u32,
    ) -> Result<Vec<[f32; 4]>, RenderError> {
        self.gpu.readback_rgba16f(texture, width, height)
    }
}

impl GpuPipelines {
    fn readback_rgba16f(
        &self,
        texture: &wgpu::Texture,
        width: u32,
        height: u32,
    ) -> Result<Vec<[f32; 4]>, RenderError> {
        let bytes_per_pixel = 8_u32; // 4 x f16
        let unpadded_row = width * bytes_per_pixel;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_row = unpadded_row.div_ceil(align) * align;
        let buffer_size = u64::from(padded_row) * u64::from(height);

        let staging = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("dm_readback_f16"),
            size: buffer_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("dm_copy_f16"),
            });
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(std::iter::once(encoder.finish()));

        let slice = staging.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        rx.recv()
            .map_err(|_| RenderError::BufferMapFailed)?
            .map_err(|_| RenderError::BufferMapFailed)?;

        let mapped = slice
            .get_mapped_range()
            .map_err(|_| RenderError::BufferMapFailed)?;
        let mut out = Vec::with_capacity((width * height) as usize);
        for y in 0..height as usize {
            let row_start = y * padded_row as usize;
            for x in 0..width as usize {
                let off = row_start + x * 8;
                let r = f16_to_f32(u16::from_le_bytes([mapped[off], mapped[off + 1]]));
                let g = f16_to_f32(u16::from_le_bytes([mapped[off + 2], mapped[off + 3]]));
                let b = f16_to_f32(u16::from_le_bytes([mapped[off + 4], mapped[off + 5]]));
                let a = f16_to_f32(u16::from_le_bytes([mapped[off + 6], mapped[off + 7]]));
                out.push([r, g, b, a]);
            }
        }
        drop(mapped);
        staging.unmap();
        Ok(out)
    }

    fn readback_rgba8(
        &self,
        texture: &wgpu::Texture,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, RenderError> {
        let unpadded_row = width * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_row = unpadded_row.div_ceil(align) * align;
        let buffer_size = u64::from(padded_row) * u64::from(height);

        let staging = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("dm_readback_rgba8"),
            size: buffer_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("dm_copy_rgba8"),
            });
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(std::iter::once(encoder.finish()));

        let slice = staging.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        rx.recv()
            .map_err(|_| RenderError::BufferMapFailed)?
            .map_err(|_| RenderError::BufferMapFailed)?;

        let mapped = slice
            .get_mapped_range()
            .map_err(|_| RenderError::BufferMapFailed)?;
        let mut out = Vec::with_capacity((unpadded_row * height) as usize);
        for y in 0..height as usize {
            let start = y * padded_row as usize;
            out.extend_from_slice(&mapped[start..start + unpadded_row as usize]);
        }
        drop(mapped);
        staging.unmap();
        Ok(out)
    }

    fn encode_mesh_draw(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        msaa_view: &wgpu::TextureView,
        resolve_view: &wgpu::TextureView,
        clear_first: bool,
        mesh: &Mesh2D,
        uniforms: &BaseUniforms,
    ) {
        self.encode_mesh_draw_with_tex(
            encoder,
            msaa_view,
            resolve_view,
            clear_first,
            mesh,
            uniforms,
            &self.white_tex_view,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn encode_mesh_draw_with_tex(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        msaa_view: &wgpu::TextureView,
        resolve_view: &wgpu::TextureView,
        clear_first: bool,
        mesh: &Mesh2D,
        uniforms: &BaseUniforms,
        tex_view: &wgpu::TextureView,
    ) {
        let vbuf = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("dm_vbuf"),
                contents: bytemuck::cast_slice(&mesh.vertices),
                usage: wgpu::BufferUsages::VERTEX,
            });
        let ibuf = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("dm_ibuf"),
                contents: bytemuck::cast_slice(&mesh.indices),
                usage: wgpu::BufferUsages::INDEX,
            });
        let ubuf = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("dm_base_ubuf"),
                contents: bytemuck::bytes_of(uniforms),
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("dm_base_bg"),
            layout: &self.base_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: ubuf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(tex_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.linear_sampler),
                },
            ],
        });

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("dm_draw_layer_msaa4"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: msaa_view,
                depth_slice: None,
                resolve_target: Some(resolve_view),
                ops: wgpu::Operations {
                    load: if clear_first {
                        wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                    } else {
                        wgpu::LoadOp::Load
                    },
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            ..Default::default()
        });
        pass.set_pipeline(&self.base_pipeline);
        pass.set_bind_group(0, &bg, &[]);
        pass.set_vertex_buffer(0, vbuf.slice(..));
        pass.set_index_buffer(ibuf.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..mesh.indices.len() as u32, 0, 0..1);
    }

    fn encode_blend_pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        dst_view: &wgpu::TextureView,
        src_view: &wgpu::TextureView,
        out_view: &wgpu::TextureView,
        mode: BlendingMode,
        opacity: f32,
    ) {
        let u = BlendUniforms {
            mode: blend_mode_id(mode),
            opacity,
            _pad0: 0,
            _pad1: 0,
        };
        let ubuf = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("dm_blend_ubuf"),
                contents: bytemuck::bytes_of(&u),
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("dm_blend_bg"),
            layout: &self.blend_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: ubuf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(dst_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(src_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&self.linear_sampler),
                },
            ],
        });

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("dm_blend_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: out_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            ..Default::default()
        });
        pass.set_pipeline(&self.blend_pipeline);
        pass.set_bind_group(0, &bg, &[]);
        pass.draw(0..3, 0..1);
    }

    #[allow(clippy::too_many_arguments)]
    fn encode_edge_blur(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        input_view: &wgpu::TextureView,
        scratch_view: &wgpu::TextureView,
        out_view: &wgpu::TextureView,
        width: u32,
        height: u32,
        radius: f32,
        tint_strength: f32,
        tint_color: [f32; 4],
        offset: [f32; 2],
    ) {
        let horiz = BlurUniforms {
            direction: [1.0 / width.max(1) as f32, 0.0],
            radius,
            tint_strength: 0.0,
            tint_color,
            offset: [0.0, 0.0],
            _pad: [0.0, 0.0],
        };
        let vert = BlurUniforms {
            direction: [0.0, 1.0 / height.max(1) as f32],
            radius,
            tint_strength,
            tint_color,
            offset,
            _pad: [0.0, 0.0],
        };
        self.encode_single_blur(encoder, input_view, scratch_view, &horiz);
        self.encode_single_blur(encoder, scratch_view, out_view, &vert);
    }

    fn encode_single_blur(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        input_view: &wgpu::TextureView,
        out_view: &wgpu::TextureView,
        u: &BlurUniforms,
    ) {
        let ubuf = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("dm_blur_ubuf"),
                contents: bytemuck::bytes_of(u),
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("dm_blur_bg"),
            layout: &self.blur_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: ubuf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(input_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.linear_sampler),
                },
            ],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("dm_blur_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: out_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            ..Default::default()
        });
        pass.set_pipeline(&self.blur_pipeline);
        pass.set_bind_group(0, &bg, &[]);
        pass.draw(0..3, 0..1);
    }

    #[allow(clippy::too_many_arguments)]
    fn encode_kawase_blur(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        input_view: &wgpu::TextureView,
        out_view: &wgpu::TextureView,
        levels: &[OffscreenTarget],
        radius: f32,
        tint_strength: f32,
        tint_color: [f32; 4],
        uv_offset: [f32; 2],
    ) {
        if levels.is_empty() {
            return;
        }
        let r = radius.clamp(0.5, 200.0);
        // Smooth continuous pyramid level count + fractional sample offset (0 -> 150+ px)
        let active_levels = if r <= 7.0 {
            1
        } else if r <= 16.0 {
            2
        } else if r <= 36.0 {
            3
        } else if r <= 80.0 {
            4
        } else {
            5
        }
        .min(levels.len());

        let (lo, hi) = match active_levels {
            1 => (3.0, 7.0),
            2 => (7.0, 16.0),
            3 => (16.0, 36.0),
            4 => (36.0, 80.0),
            _ => (80.0, 150.0),
        };
        let t = ((r - lo) / (hi - lo)).clamp(0.0, 1.0);
        let offset = 0.75 + t * 1.15;

        // Downsample chain: input -> levels[0] -> ... -> levels[active_levels - 1]
        for i in 0..active_levels {
            let (src_view, src_w, src_h) = if i == 0 {
                (input_view, levels[0].width.saturating_mul(2).max(1), levels[0].height.saturating_mul(2).max(1))
            } else {
                (&levels[i - 1].view, levels[i - 1].width, levels[i - 1].height)
            };
            let u = KawaseUniforms {
                texel_size: [1.0 / src_w.max(1) as f32, 1.0 / src_h.max(1) as f32],
                offset,
                tint_strength: 0.0,
                tint_color,
                uv_offset: [0.0, 0.0],
                _pad: [0.0, 0.0],
            };
            self.encode_kawase_pass(encoder, &self.kawase_down_pipeline, src_view, &levels[i].view, &u);
        }

        // Upsample chain: levels[active_levels - 1] -> ... -> out_view
        for i in (0..active_levels).rev() {
            let is_final = i == 0;
            let dst_view = if is_final { out_view } else { &levels[i - 1].view };
            let src = &levels[i];
            let u = KawaseUniforms {
                texel_size: [1.0 / src.width.max(1) as f32, 1.0 / src.height.max(1) as f32],
                offset,
                tint_strength: if is_final { tint_strength } else { 0.0 },
                tint_color,
                uv_offset: if is_final { uv_offset } else { [0.0, 0.0] },
                _pad: [0.0, 0.0],
            };
            self.encode_kawase_pass(encoder, &self.kawase_up_pipeline, &src.view, dst_view, &u);
        }
    }

    fn encode_kawase_pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        pipeline: &wgpu::RenderPipeline,
        input_view: &wgpu::TextureView,
        out_view: &wgpu::TextureView,
        u: &KawaseUniforms,
    ) {
        let ubuf = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("dm_kawase_ubuf"),
                contents: bytemuck::bytes_of(u),
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("dm_kawase_bg"),
            layout: &self.kawase_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: ubuf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(input_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.linear_sampler),
                },
            ],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("dm_kawase_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: out_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            ..Default::default()
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &bg, &[]);
        pass.draw(0..3, 0..1);
    }

    fn ensure_effect_compiled(&mut self, effect_id: &str) -> bool {
        if self.effect_pipelines.contains_key(effect_id) {
            return true;
        }
        let Some(wgsl_source) = self.effect_sources.get(effect_id) else {
            return false;
        };
        let module = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(effect_id),
            source: wgpu::ShaderSource::Wgsl(wgsl_source.as_str().into()),
        });
        let reads_backdrop = self
            .effect_schemas
            .get(effect_id)
            .and_then(|s| s.passes.first())
            .is_some_and(|p| p.reads_backdrop);
        let pl = if reads_backdrop {
            &self.effect_backdrop_pl
        } else {
            &self.effect_pl
        };
        let pipeline = fullscreen_pipeline(
            &self.device,
            &format!("dm_fx_{effect_id}"),
            pl,
            &module,
            "fs_effect",
            WORK_TEXTURE_FORMAT,
        );
        self.effect_pipelines.insert(effect_id.to_string(), pipeline);
        true
    }

    fn encode_effect_pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        effect_id: &str,
        input_view: &wgpu::TextureView,
        out_view: &wgpu::TextureView,
        backdrop_view: Option<&wgpu::TextureView>,
        u: &EffectUniforms,
    ) {
        let Some(pipeline) = self.effect_pipelines.get(effect_id) else {
            return;
        };
        let ubuf = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("dm_fx_ubuf"),
                contents: bytemuck::bytes_of(u),
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let bg = if let Some(bview) = backdrop_view {
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("dm_fx_backdrop_bg"),
                layout: &self.effect_backdrop_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: ubuf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(input_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.linear_sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(bview),
                    },
                ],
            })
        } else {
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("dm_fx_bg"),
                layout: &self.effect_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: ubuf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(input_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.linear_sampler),
                    },
                ],
            })
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("dm_fx_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: out_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            ..Default::default()
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &bg, &[]);
        pass.draw(0..3, 0..1);
    }

    fn encode_present_pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        src_linear: &wgpu::TextureView,
        out_srgb: &wgpu::TextureView,
    ) {
        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("dm_present_bg"),
            layout: &self.present_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(src_linear),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.linear_sampler),
                },
            ],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("dm_present_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: out_srgb,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            ..Default::default()
        });
        pass.set_pipeline(&self.present_pipeline);
        pass.set_bind_group(0, &bg, &[]);
        pass.draw(0..3, 0..1);
    }
}

fn matrix_scale_xy(m: &Mat4) -> (f32, f32) {
    let sx = (m.cols[0][0] * m.cols[0][0] + m.cols[0][1] * m.cols[0][1]).sqrt();
    let sy = (m.cols[1][0] * m.cols[1][0] + m.cols[1][1] * m.cols[1][1]).sqrt();
    (sx.max(0.01), sy.max(0.01))
}

/// Converts linear premultiplied RGBA pixels (`[r*a, g*a, b*a, a]`) directly into
/// **straight (unpremultiplied) sRGB `RGBA8`** bytes for PNG export.
/// Prevents dark fringes around semi-transparent edges and zeroes RGB when `alpha <= 1e-6`.
pub fn linear_premul_to_srgb_straight_rgba8(pixels: &[[f32; 4]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(pixels.len() * 4);
    for px in pixels {
        let a = if px[3].is_finite() {
            px[3].clamp(0.0, 1.0)
        } else {
            0.0
        };
        if a <= 1e-6 {
            out.extend_from_slice(&[0, 0, 0, 0]);
            continue;
        }
        let unpremul = |c: f32| -> f32 {
            if c.is_finite() {
                (c / a).clamp(0.0, 1.0)
            } else {
                0.0
            }
        };
        let r = (linear_to_srgb_f32(unpremul(px[0])) * 255.0).round() as u8;
        let g = (linear_to_srgb_f32(unpremul(px[1])) * 255.0).round() as u8;
        let b = (linear_to_srgb_f32(unpremul(px[2])) * 255.0).round() as u8;
        let a8 = (a * 255.0).round() as u8;
        out.extend_from_slice(&[r, g, b, a8]);
    }
    out
}

fn linear_to_srgb_f32(c: f32) -> f32 {
    let x = c.clamp(0.0, 1.0);
    if x <= 0.003_130_8 {
        x * 12.92
    } else {
        1.055 * x.powf(1.0 / 2.4) - 0.055
    }
}

fn build_element_mesh(el: &SceneElement, scale_x: f32, scale_y: f32) -> Result<Mesh2D, RenderError> {
    if el.element_type == SceneElementType::Drawing {
        if let Some(drawing) = &el.drawing {
            return tessellate_drawing(drawing);
        }
    }
    if let Some(spline) = &el.outline {
        return tessellate_spline_fill(spline);
    }
    if let Some(live) = &el.live_shape {
        return tessellate_live_shape_scaled(live, 200.0, 200.0, scale_x, scale_y);
    }
    match el.element_type {
        SceneElementType::Shape => Ok(Mesh2D::quad(200.0, 200.0)),
        _ => Ok(Mesh2D::default()),
    }
}

/// Composites a nested `SceneElementType::Scene` group (`Normal`, `Mask`, or `Exclude`)
/// inside isolated transparent offscreen buffers and writes the final result into `targets.layer`.
/// Guarantees `Mask` / `Exclude` effects NEVER leak to layers outside the group.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn encode_group_into_layer(
    gpu: &GpuPipelines,
    encoder: &mut wgpu::CommandEncoder,
    targets: &mut PingPongTargets,
    sub_scene: &Scene,
    sub_time_ms: f64,
    mode: GroupMode,
    group_mvp: Mat4,
    group_opacity: f32,
    font_atlases: &HashMap<(String, u32), GpuFontAtlas>,
    media_textures: &HashMap<String, GpuMediaTexture>,
    text_draws: &HashMap<u64, ((String, u32), Mesh2D, Option<(Mesh2D, Color, [f32; 2])>)>,
) -> Result<bool, RenderError> {
    if sub_scene.elements.is_empty() {
        return Ok(false);
    }

    let clear_view = |enc: &mut wgpu::CommandEncoder, view: &wgpu::TextureView, label: &str| {
        let _p = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(label),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            ..Default::default()
        });
    };

    let draw_child_to_mask_or_layer = |enc: &mut wgpu::CommandEncoder,
                                       msaa_v: &wgpu::TextureView,
                                       resolve_v: &wgpu::TextureView,
                                       child: &SceneElement|
     -> Result<bool, RenderError> {
        if !child.is_active_at(sub_time_ms) || !child.element_type.is_renderable() {
            return Ok(false);
        }
        let child_world = sub_scene.resolve_world_matrix(child.id, sub_time_ms)?;
        let child_mvp = group_mvp.mul(child_world);
        let child_lt = child.local_time_ms(sub_time_ms);
        let child_op = child.transform.opacity.evaluate(child_lt).clamp(0.0, 1.0);
        if child_op <= 0.001 {
            return Ok(false);
        }
        if child.element_type == SceneElementType::Text {
            let Some((atlas_key, text_mesh, pill_opt)) = text_draws.get(&child.id) else {
                return Ok(false);
            };
            if text_mesh.is_empty() && pill_opt.is_none() {
                return Ok(false);
            }
            let mut cleared = false;
            if let Some((pill_mesh, pill_color, [cx, cy])) = pill_opt {
                let pill_mvp = child_mvp.mul(Mat4::translation(*cx, *cy, 0.0));
                let pill_u = BaseUniforms {
                    mvp: pill_mvp.cols,
                    solid_color: pill_color.to_linear_premultiplied(),
                    grad_start_end: [0.0, 0.0, 0.0, 1.0],
                    params: [0.0, 0.0, child_op, 0.0],
                    media_aspect: [1.0, 1.0, 0.0, 0.0],
                    stop_offsets: [[0.0; 4]; 2],
                    stop_colors: [[0.0; 4]; 8],
                };
                gpu.encode_mesh_draw(enc, msaa_v, resolve_v, true, pill_mesh, &pill_u);
                cleared = true;
            }
            if !text_mesh.is_empty() {
                if let Some(ga) = font_atlases.get(atlas_key) {
                    let mut text_u = build_element_uniforms(child, child_lt, child_mvp, child_op);
                    text_u.params[0] = 4.0;
                    text_u.params[1] = 0.0;
                    text_u.media_aspect = [1.0, 1.0, 1.0, 0.0];
                    gpu.encode_mesh_draw_with_tex(
                        enc,
                        msaa_v,
                        resolve_v,
                        !cleared,
                        text_mesh,
                        &text_u,
                        &ga.view,
                    );
                }
            }
            Ok(true)
        } else {
            let (wsx, wsy) = matrix_scale_xy(&child_world);
            let mesh = build_element_mesh(child, wsx, wsy)?;
            if mesh.is_empty() {
                return Ok(false);
            }
            let mut u = build_element_uniforms(child, child_lt, child_mvp, child_op);
            if child.fill_type == FillType::Media {
                if let Some(mt) = child.fill_media.as_deref().and_then(|k| media_textures.get(k)) {
                    u.params[0] = 4.0;
                    let media_aspect = mt.width.max(1) as f32 / mt.height.max(1) as f32;
                    u.media_aspect = [1.0, media_aspect, 0.0, 1.0];
                    gpu.encode_mesh_draw_with_tex(enc, msaa_v, resolve_v, true, &mesh, &u, &mt.view);
                } else {
                    return Ok(false);
                }
            } else {
                gpu.encode_mesh_draw(enc, msaa_v, resolve_v, true, &mesh, &u);
            }
            Ok(true)
        }
    };

    let width = targets.width();
    let height = targets.height();
    // Helper to apply a child's effect stack inside `group_mask` <-> `blur_scratch`.
    // Returns `true` if the final output view is `targets.blur_scratch.view`, `false` if `targets.group_mask.view`.
    let apply_child_effects = |enc: &mut wgpu::CommandEncoder,
                               child: &SceneElement,
                               backdrop_view: &wgpu::TextureView|
     -> bool {
        let child_lt = child.local_time_ms(sub_time_ms);
        let mut in_scratch = false;
        for fx in &child.effects {
            if !fx.enabled || is_scene_time_utility_effect(&fx.effect_id) {
                continue;
            }
            let schema_opt = gpu.effect_schemas.get(&fx.effect_id);
            let fx_u = pack_effect_uniforms(schema_opt, fx, child_lt, width, height);
            let (in_view, out_view) = if in_scratch {
                (&targets.blur_scratch.view, &targets.group_mask.view)
            } else {
                (&targets.group_mask.view, &targets.blur_scratch.view)
            };
            if fx.effect_id == "blur_gaussian" {
                let radius = fx_u.p0[0].max(0.0);
                if radius > 3.0 {
                    gpu.encode_kawase_blur(
                        enc,
                        in_view,
                        out_view,
                        &targets.kawase_levels,
                        radius,
                        0.0,
                        [0.0; 4],
                        [0.0, 0.0],
                    );
                } else {
                    gpu.encode_edge_blur(
                        enc,
                        in_view,
                        &targets.inactive().view,
                        out_view,
                        width,
                        height,
                        radius,
                        0.0,
                        [0.0; 4],
                        [0.0, 0.0],
                    );
                }
                in_scratch = !in_scratch;
                continue;
            }
            if !gpu.effect_pipelines.contains_key(&fx.effect_id) {
                continue;
            }
            let reads_backdrop = schema_opt
                .and_then(|s| s.passes.first())
                .is_some_and(|p| p.reads_backdrop);
            gpu.encode_effect_pass(
                enc,
                &fx.effect_id,
                in_view,
                out_view,
                if reads_backdrop {
                    Some(backdrop_view)
                } else {
                    None
                },
                &fx_u,
            );
            in_scratch = !in_scratch;
        }
        in_scratch
    };

    // For Mask/Exclude with >= 2 children: topmost element (`elements[0]`) is the matte mask,
    // remaining elements (`elements[1..]`) are rendered back-to-front as the content.
    let is_masked = matches!(mode, GroupMode::Mask | GroupMode::Exclude) && sub_scene.elements.len() >= 2;
    let content_slice = if is_masked {
        &sub_scene.elements[1..]
    } else {
        &sub_scene.elements[..]
    };

    clear_view(encoder, &targets.group_a.view, "dm_clear_group_a");
    let mut active_is_a = true;
    let mut drew_any = false;
    for child in content_slice.iter().rev() {
        let drawn = draw_child_to_mask_or_layer(
            encoder,
            &targets.layer_msaa.view,
            &targets.group_mask.view,
            child,
        )?;
        if !drawn {
            continue;
        }
        let (dst_v, out_v) = if active_is_a {
            (&targets.group_a.view, &targets.group_b.view)
        } else {
            (&targets.group_b.view, &targets.group_a.view)
        };
        let child_in_scratch = apply_child_effects(encoder, child, dst_v);
        let src_v = if child_in_scratch {
            &targets.blur_scratch.view
        } else {
            &targets.group_mask.view
        };
        gpu.encode_blend_pass(
            encoder,
            dst_v,
            src_v,
            out_v,
            child.blending_mode,
            1.0,
        );
        active_is_a = !active_is_a;
        drew_any = true;
    }

    if !drew_any {
        return Ok(false);
    }
    let content_view = if active_is_a {
        &targets.group_a.view
    } else {
        &targets.group_b.view
    };

    if is_masked {
        let mask_child = &sub_scene.elements[0];
        let mask_drawn = draw_child_to_mask_or_layer(
            encoder,
            &targets.layer_msaa.view,
            &targets.group_mask.view,
            mask_child,
        )?;
        if !mask_drawn {
            // If mask is hidden/inactive: Mask hides content, Exclude leaves content untouched.
            if mode == GroupMode::Mask {
                return Ok(false);
            }
            let tmp_clear = if active_is_a {
                &targets.group_b.view
            } else {
                &targets.group_a.view
            };
            clear_view(encoder, tmp_clear, "dm_clear_group_tmp");
            gpu.encode_blend_pass(
                encoder,
                tmp_clear,
                content_view,
                &targets.layer.view,
                BlendingMode::Normal,
                group_opacity,
            );
            return Ok(true);
        }
        let mask_in_scratch = apply_child_effects(encoder, mask_child, content_view);
        let mask_src_v = if mask_in_scratch {
            &targets.blur_scratch.view
        } else {
            &targets.group_mask.view
        };
        let blend_mode = if mode == GroupMode::Mask {
            BlendingMode::Mask
        } else {
            BlendingMode::Exclude
        };
        gpu.encode_blend_pass(
            encoder,
            content_view,
            mask_src_v,
            &targets.layer.view,
            blend_mode,
            group_opacity,
        );
        Ok(true)
    } else {
        let tmp_clear = if active_is_a {
            &targets.group_b.view
        } else {
            &targets.group_a.view
        };
        clear_view(encoder, tmp_clear, "dm_clear_group_tmp");
        gpu.encode_blend_pass(
            encoder,
            tmp_clear,
            content_view,
            &targets.layer.view,
            BlendingMode::Normal,
            group_opacity,
        );
        Ok(true)
    }
}

fn encode_echo_samples(
    gpu: &GpuPipelines,
    encoder: &mut wgpu::CommandEncoder,
    targets: &mut PingPongTargets,
    scene: &Scene,
    el: &SceneElement,
    proj: Mat4,
    samples: &[(f64, f32)],
) -> Result<(), RenderError> {
    if samples.is_empty() || el.element_type == SceneElementType::Text {
        return Ok(());
    }
    for &(sample_t, alpha_mult) in samples {
        let s_world = scene.resolve_world_matrix(el.id, sample_t)?;
        let (wsx, wsy) = matrix_scale_xy(&s_world);
        let echo_mesh = build_element_mesh(el, wsx, wsy)?;
        if echo_mesh.is_empty() {
            continue;
        }
        let s_mvp = proj.mul(s_world);
        let s_lt = el.local_time_ms(sample_t);
        let s_op = (el.transform.opacity.evaluate(s_lt) * alpha_mult).clamp(0.0, 1.0);
        if s_op <= 0.002 {
            continue;
        }
        let s_u = build_element_uniforms(el, s_lt, s_mvp, s_op);
        gpu.encode_mesh_draw(
            encoder,
            &targets.layer_msaa.view,
            &targets.layer.view,
            true,
            &echo_mesh,
            &s_u,
        );
        gpu.encode_blend_pass(
            encoder,
            &targets.active().view,
            &targets.layer.view,
            &targets.inactive().view,
            el.blending_mode,
            1.0,
        );
        targets.swap();
    }
    Ok(())
}

fn is_scene_time_utility_effect(id: &str) -> bool {
    matches!(
        id,
        "util_echo_keyframes" | "util_time_quantization" | "util_parenting_helper"
    )
}

fn pack_effect_uniforms(
    schema: Option<&EffectSchema>,
    fx: &EffectRef,
    local_t: f64,
    width: u32,
    height: u32,
) -> EffectUniforms {
    let mut scalars = [0.0_f32; 16];
    let mut colors = [[0.0_f32; 4]; 2];
    let mut s_idx = 0_usize;
    let mut c_idx = 0_usize;

    if let Some(sch) = schema {
        for def in &sch.params {
            let val = fx.params.get(&def.id).unwrap_or(&def.default_value);
            match val {
                EffectParamValue::Float(k) if s_idx < 16 => {
                    scalars[s_idx] = k.evaluate(local_t);
                    s_idx += 1;
                }
                EffectParamValue::Int(i) if s_idx < 16 => {
                    scalars[s_idx] = *i as f32;
                    s_idx += 1;
                }
                EffectParamValue::Bool(b) if s_idx < 16 => {
                    scalars[s_idx] = if *b { 1.0 } else { 0.0 };
                    s_idx += 1;
                }
                EffectParamValue::Color(k) if c_idx < 2 => {
                    colors[c_idx] = k.evaluate(local_t).to_linear_premultiplied();
                    c_idx += 1;
                }
                EffectParamValue::Vec2(k) if s_idx + 1 < 16 => {
                    let v = k.evaluate(local_t);
                    scalars[s_idx] = v.x;
                    scalars[s_idx + 1] = v.y;
                    s_idx += 2;
                }
                _ => {}
            }
        }
    }

    EffectUniforms {
        resolution_time: [width as f32, height as f32, (local_t / 1000.0) as f32, 1.0],
        p0: [scalars[0], scalars[1], scalars[2], scalars[3]],
        p1: [scalars[4], scalars[5], scalars[6], scalars[7]],
        p2: [scalars[8], scalars[9], scalars[10], scalars[11]],
        p3: [scalars[12], scalars[13], scalars[14], scalars[15]],
        color0: colors[0],
        color1: colors[1],
    }
}

fn build_element_uniforms(el: &SceneElement, local_t: f64, mvp: Mat4, opacity: f32) -> BaseUniforms {
    let solid = el.fill_color.evaluate(local_t).to_linear_premultiplied();
    let mut fill_mode = 0.0;
    let crop_mode = match el.media_fill_mode {
        TextureCropMode::Stretch => 0.0,
        TextureCropMode::Fit => 1.0,
        TextureCropMode::Fill => 2.0,
    };
    let mut grad_start_end = [0.0, 0.0, 0.0, 1.0];
    let mut stop_offsets = [[0.0_f32; 4]; 2];
    let mut stop_colors = [[0.0_f32; 4]; 8];
    let mut stop_count = 0.0;

    match el.fill_type {
        FillType::Gradient => {
            if let Some(grad) = &el.fill_gradient {
                fill_mode = match grad.gradient_type {
                    GradientType::Linear => 1.0,
                    GradientType::Radial => 2.0,
                    GradientType::Sweep => 3.0,
                };
                let s = grad.start.evaluate(local_t);
                let e = grad.end.evaluate(local_t);
                grad_start_end = [s.x, s.y, e.x, e.y];
                let n = grad.stops.len().min(8);
                stop_count = n as f32;
                for (i, stop) in grad.stops.iter().take(n).enumerate() {
                    stop_offsets[i / 4][i % 4] = stop.offset;
                    stop_colors[i] = stop.color.to_linear_premultiplied();
                }
            }
        }
        FillType::Media => fill_mode = 4.0,
        FillType::None => fill_mode = 0.0,
        _ => fill_mode = 0.0,
    }

    BaseUniforms {
        mvp: mvp.cols,
        solid_color: solid,
        grad_start_end,
        params: [fill_mode, crop_mode, opacity, stop_count],
        media_aspect: [1.0, 1.0, 0.0, 1.0],
        stop_offsets,
        stop_colors,
    }
}

fn uniform_entry(binding: u32, visibility: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn tex_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn sampler_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}

fn fullscreen_pipeline(
    device: &wgpu::Device,
    label: &str,
    layout: &wgpu::PipelineLayout,
    module: &wgpu::ShaderModule,
    fs_entry: &str,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vs_fullscreen"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(fs_entry),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: None, // Explicit overwrite: ping-pong compositor handles all blending in WGSL.
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

/// Converts IEEE-754 half-precision float (`u16`) to `f32` without extra dependencies.
fn f16_to_f32(bits: u16) -> f32 {
    let sign = ((bits & 0x8000) as u32) << 16;
    let exp = ((bits >> 10) & 0x1f) as i32;
    let mant = (bits & 0x03ff) as u32;
    if exp == 0 {
        if mant == 0 {
            return f32::from_bits(sign);
        }
        let mut m = mant;
        let mut e = -14_i32;
        while (m & 0x0400) == 0 {
            m <<= 1;
            e -= 1;
        }
        m &= 0x03ff;
        let out_exp = ((e + 127) as u32) << 23;
        return f32::from_bits(sign | out_exp | (m << 13));
    }
    if exp == 31 {
        return f32::from_bits(sign | 0x7f80_0000 | (mant << 13));
    }
    let out_exp = ((exp - 15 + 127) as u32) << 23;
    f32::from_bits(sign | out_exp | (mant << 13))
}
