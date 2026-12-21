//! terra-render (F0): průchody scéna -> TAA -> adaptace oka -> výstup oka.
//! Softwarové trasování výškového pole ve fragment shaderu; hardwarový ray tracing (ray query) přijde v F1.

use bytemuck::{Pod, Zeroable};
use glam::Vec3;

use crate::gen::Terrain;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
pub struct Globals {
    pub cam_pos: [f32; 4],
    pub cam_fwd: [f32; 4],
    pub cam_right: [f32; 4],
    pub cam_up: [f32; 4],
    pub prev_pos: [f32; 4],
    pub prev_fwd: [f32; 4],
    pub prev_right: [f32; 4],
    pub prev_up: [f32; 4],
    pub sun_dir: [f32; 4],
    pub sun_e: [f32; 4],
    pub moon_dir: [f32; 4],
    pub moon_e: [f32; 4],
    pub sky_amb: [f32; 4],
    pub weather: [f32; 4],
    pub world: [f32; 4],
    pub res: [f32; 4],
    pub misc: [f32; 4],
}

/// Kamera předaná rendereru (oko hráče).
#[derive(Clone, Copy)]
pub struct Camera {
    pub pos: Vec3,
    pub fwd: Vec3,
    pub fov_y: f32,
}

impl Camera {
    pub fn basis(&self) -> (Vec3, Vec3, Vec3) {
        let f = self.fwd.normalize();
        let r = f.cross(Vec3::Y).normalize();
        let u = r.cross(f);
        (f, r, u)
    }
}

const HDR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

pub struct Renderer {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    #[allow(dead_code)]
    pub out_format: wgpu::TextureFormat,
    uniform: wgpu::Buffer,
    eye_buf: wgpu::Buffer,
    terrain_view: wgpu::TextureView,
    sampler: wgpu::Sampler,
    scene_pipe: wgpu::RenderPipeline,
    taa_pipe: wgpu::RenderPipeline,
    post_pipe: wgpu::RenderPipeline,
    bloom_down: wgpu::RenderPipeline,
    bloom_up: wgpu::RenderPipeline,
    eye_pipe: wgpu::ComputePipeline,
    retina_pipe: wgpu::RenderPipeline,
    /// mapa vybělení sítnice (paobrazy), ping-pong
    retina_view: [wgpu::TextureView; 2],
    _retina: [wgpu::Texture; 2],
    scene_bg: wgpu::BindGroup,
    sky_pipe: wgpu::RenderPipeline,
    sky_bg: wgpu::BindGroup,
    _sky_lut: wgpu::Texture,
    sky_view: wgpu::TextureView,
    timer: Option<GpuTimer>,
    ocean: crate::ocean::Ocean,
    stone_buf: wgpu::Buffer,
    /// čas GPU posledního změřeného snímku (ms), 0 = nedostupné
    pub gpu_ms: f32,
    /// časy průchodů (ms): oceán, obloha, scéna, TAA, výstup, vegetace
    pub pass_ms: [f32; 6],
    sky_measured: bool,
    sky_measured_prev: bool,
    targets: Option<Targets>,
    pub internal_scale: f32,
    frame: u32,
    prev_cam: Option<Camera>,
    reset: bool,
    /// ladicí náhled rozmístění stromů a keřů jako SDF tvary (klávesa V)
    pub debug_plants: bool,
    /// vegetace jako geometrie (stromy, keře, pandány, mangrovy)
    pub veg: crate::veg::VegRenderer,
    veg_g1: wgpu::BindGroup,
    scene_l1: wgpu::BindGroupLayout,
    pub sand_gpu: crate::sandgpu::SandGpu,
    pub water_gpu: crate::watergpu::WaterGpu,
    foam: crate::foamgpu::FoamTex,
    _bed_out: wgpu::Texture,
    sand_u: wgpu::Buffer,
    _surf_tex: wgpu::Texture,
    surf_view: wgpu::TextureView,
    surf_u: wgpu::Buffer,
}

/// Měření času GPU přes timestamp queries (začátek prvního a konec posledního průchodu).
struct GpuTimer {
    qs: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    read: wgpu::Buffer,
    /// 0 = volno, 1 = čeká na mapování, 2 = data připravena
    state: std::sync::Arc<std::sync::atomic::AtomicU8>,
    period_ns: f32,
}

struct Targets {
    w: u32,
    h: u32,
    _veg_tex: wgpu::Texture,
    veg_view: wgpu::TextureView,
    _veg_depth: wgpu::Texture,
    veg_depth_view: wgpu::TextureView,
    scene_g1: wgpu::BindGroup,
    _hdr: wgpu::Texture,
    hdr_view: wgpu::TextureView,
    _hist: [wgpu::Texture; 2],
    hist_view: [wgpu::TextureView; 2],
    taa_bg: [wgpu::BindGroup; 2],
    eye_bg: [wgpu::BindGroup; 2],
    post_bg: [wgpu::BindGroup; 2],
    retina_bg: [wgpu::BindGroup; 2],
    // bloom: zmenšeniny (BL úrovní) a skládané úrovně
    _bloom: Vec<wgpu::Texture>,
    bloom_down_view: Vec<wgpu::TextureView>,
    bloom_up_view: Vec<wgpu::TextureView>,
    bloom_down_bg: Vec<wgpu::BindGroup>, // [0..1] = z historie (cur), pak úrovně 1..
    bloom_up_bg: Vec<wgpu::BindGroup>,
}
const BL: usize = 6;

fn shader(device: &wgpu::Device, label: &str, src: &str) -> wgpu::ShaderModule {
    let full = format!("{}\n{}", include_str!("shaders/common.wgsl"), src);
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(full.into()),
    })
}

fn fs_pipeline(
    device: &wgpu::Device,
    label: &str,
    module: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    fs_pipeline_entry(device, label, module, format, "fs")
}

fn fs_pipeline_entry(
    device: &wgpu::Device,
    label: &str,
    module: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
    entry: &str,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: None,
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vs"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(entry),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: None,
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

impl Renderer {
    pub fn new(device: wgpu::Device, queue: wgpu::Queue, out_format: wgpu::TextureFormat, world: &crate::world::World) -> Self {
        let terrain: &Terrain = &world.terrain;
        // výšková mapa + maska skály -> textura Rg32Float
        let n = terrain.n as u32;
        let mut data = Vec::with_capacity(terrain.n * terrain.n * 2);
        for i in 0..terrain.n * terrain.n {
            data.push(terrain.height[i]);
            data.push(terrain.rock[i]);
        }
        let terrain_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("teren"),
            size: wgpu::Extent3d { width: n, height: n, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rg32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &terrain_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(&data),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(n * 8), rows_per_image: Some(n) },
            wgpu::Extent3d { width: n, height: n, depth_or_array_layers: 1 },
        );
        let terrain_view = terrain_tex.create_view(&Default::default());
        // pokryv půdy ze systému rostlin (tráva, plazivky, opad, vlhkost) – RGBA8
        let (gn, gdata) = match (&world.vegetation, &world.flora) {
            (Some(v), Some(f)) => (v.field_n as u32, v.ground_map(f)),
            _ => (1, vec![[0u8; 4]]),
        };
        let ground_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("pokryv pudy"),
            size: wgpu::Extent3d { width: gn, height: gn, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &ground_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            bytemuck::cast_slice(&gdata),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(gn * 4), rows_per_image: Some(gn) },
            wgpu::Extent3d { width: gn, height: gn, depth_or_array_layers: 1 },
        );
        let ground_view = ground_tex.create_view(&Default::default());
        let gdata2 = match (&world.vegetation, &world.flora) {
            (Some(v), Some(f)) => v.ground_map2(f),
            _ => vec![[0u8; 4]],
        };
        let ground_tex2 = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("pokryv pudy 2"),
            size: wgpu::Extent3d { width: gn, height: gn, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &ground_tex2, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            bytemuck::cast_slice(&gdata2),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(gn * 4), rows_per_image: Some(gn) },
            wgpu::Extent3d { width: gn, height: gn, depth_or_array_layers: 1 },
        );
        let ground_view2 = ground_tex2.create_view(&Default::default());
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let eye_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("oko"),
            size: 16,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let scene_mod = shader(&device, "scene", include_str!("shaders/scene.wgsl"));
        let taa_mod = shader(&device, "taa", include_str!("shaders/taa.wgsl"));
        let post_mod = shader(&device, "post", include_str!("shaders/post.wgsl"));
        let eye_mod = shader(&device, "eye", include_str!("shaders/eye.wgsl"));
        // explicitní rozvržení skupin 0 a 1 scény – sdílí ho i průchod vegetace (src/veg.rs)
        let fr = wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::VERTEX;
        let tex = |b: u32, filterable: bool| wgpu::BindGroupLayoutEntry {
            binding: b,
            visibility: fr,
            ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
            count: None,
        };
        // úložné buffery scény čtou jen fragmentové shadery (limit buferů na fázi je 8)
        let stor = |b: u32| wgpu::BindGroupLayoutEntry {
            binding: b,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        let unif = |b: u32| wgpu::BindGroupLayoutEntry {
            binding: b,
            visibility: fr,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        let samp = |b: u32, t: wgpu::SamplerBindingType| wgpu::BindGroupLayoutEntry { binding: b, visibility: fr, ty: wgpu::BindingType::Sampler(t), count: None };
        let scene_l0 = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene g0"),
            entries: &[
                unif(0),
                tex(1, false),
                tex(2, true),
                samp(3, wgpu::SamplerBindingType::Filtering),
                tex(4, true),
                samp(5, wgpu::SamplerBindingType::Filtering),
                stor(6),
                stor(7),
                stor(8),
                tex(9, true),
                stor(10),
                stor(11),
                stor(12),
                stor(13),
                tex(14, true),
            ],
        });
        let scene_l1 = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene g1"),
            entries: &[
                tex(0, false),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: fr,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Depth, view_dimension: wgpu::TextureViewDimension::D2Array, multisampled: false },
                    count: None,
                },
                samp(2, wgpu::SamplerBindingType::Comparison),
                unif(3),
                unif(4),
                tex(5, false),
                tex(6, false),
                unif(7),
                tex(8, false),
                tex(9, false),
                tex(10, true),
                samp(11, wgpu::SamplerBindingType::Filtering),
                tex(12, true),
            ],
        });
        let scene_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene"),
            bind_group_layouts: &[Some(&scene_l0), Some(&scene_l1)],
            immediate_size: 0,
        });
        let scene_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("scene"),
            layout: Some(&scene_layout),
            vertex: wgpu::VertexState { module: &scene_mod, entry_point: Some("vs"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &scene_mod,
                entry_point: Some("fs"),
                targets: &[Some(wgpu::ColorTargetState { format: HDR_FORMAT, blend: None, write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let taa_pipe = fs_pipeline(&device, "taa", &taa_mod, HDR_FORMAT);
        let post_pipe = fs_pipeline(&device, "post", &post_mod, out_format);
        let bloom_mod = shader(&device, "bloom", include_str!("shaders/bloom.wgsl"));
        let bloom_down = fs_pipeline_entry(&device, "bloom dolu", &bloom_mod, HDR_FORMAT, "fs_down");
        let bloom_up = fs_pipeline_entry(&device, "bloom nahoru", &bloom_mod, HDR_FORMAT, "fs_up");
        let retina_mod = shader(&device, "sitnice", include_str!("shaders/retina.wgsl"));
        let retina_pipe = fs_pipeline(&device, "sitnice", &retina_mod, HDR_FORMAT);
        let retina = [0, 1].map(|_| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("sitnice"),
                size: wgpu::Extent3d { width: 192, height: 108, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: HDR_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        });
        let retina_view = [retina[0].create_view(&Default::default()), retina[1].create_view(&Default::default())];
        let eye_pipe = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("eye"),
            layout: None,
            module: &eye_mod,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let sky_lut = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sky-view LUT"),
            size: wgpu::Extent3d { width: 256, height: 128, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let sky_view = sky_lut.create_view(&Default::default());
        let sky_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let sky_pipe = fs_pipeline_entry(&device, "sky", &scene_mod, HDR_FORMAT, "fs_sky");
        let sky_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sky"),
            layout: &sky_pipe.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }],
        });
        let ocean = crate::ocean::Ocean::new(&device, &queue, "");
        // palmy: 2x vec4 na instanci + mřížka buněk pro trasování
        let mut pdata: Vec<[f32; 4]> = Vec::new();
        for p in &world.palms {
            pdata.push([p.base[0], p.base[1], p.base[2], p.height]);
            pdata.push([p.lean[0], p.lean[1], p.seed, p.frond]);
        }
        if pdata.is_empty() {
            pdata.push([0.0; 4]);
            pdata.push([0.0; 4]);
        }
        let palm_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("palmy"),
            size: (pdata.len() * 16) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&palm_buf, 0, bytemuck::cast_slice(&pdata));
        let stone_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("kameny"),
            size: (crate::stones::MAX_STONES * 32) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let grid = crate::gen::palm_grid(&world.palms, terrain.size);
        let grid_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("palmy mrizka"),
            size: (grid.len() * 4) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&grid_buf, 0, bytemuck::cast_slice(&grid));
        // ostatní rostliny (stromy, keře, pandány, mangrovy) – SDF podle formy
        let (pl_data, pl_cells, pl_drop) = match (&world.vegetation, &world.flora) {
            (Some(v), Some(f)) => v.render_plants(f),
            _ => (vec![[0.0f32; 4]; 5], vec![0u32; crate::eco::placement::PLANT_GRID * crate::eco::placement::PLANT_GRID * (crate::eco::placement::PLANT_PER_CELL + 1)], 0),
        };
        if pl_drop > 0 {
            log::warn!("mrizka rostlin: {pl_drop} zapisu se neveslo do bunek");
        }
        log::info!("rostlin k vykresleni (mimo palmy): {}", pl_data.len() / 5);
        let plant_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rostliny"),
            size: (pl_data.len() * 16) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&plant_buf, 0, bytemuck::cast_slice(&pl_data));
        let plant_grid_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rostliny mrizka"),
            size: (pl_cells.len() * 4) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&plant_grid_buf, 0, bytemuck::cast_slice(&pl_cells));
        // balvany (3D tělesa) + mřížka pro trasování
        let bdata = world.terrain.boulder_gpu();
        let boulder_buf = device.create_buffer(&wgpu::BufferDescriptor { label: Some("balvany"), size: (bdata.len() * 16) as u64, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        queue.write_buffer(&boulder_buf, 0, bytemuck::cast_slice(&bdata));
        let bcells = world.terrain.boulder_cells();
        let boulder_grid_buf = device.create_buffer(&wgpu::BufferDescriptor { label: Some("balvany mrizka"), size: (bcells.len() * 4) as u64, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        queue.write_buffer(&boulder_grid_buf, 0, bytemuck::cast_slice(&bcells));
        let ocean_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            ..Default::default()
        });
        let scene_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene"),
            layout: &scene_l0,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&terrain_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&sky_view) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&sky_sampler) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&ocean.view) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::Sampler(&ocean_sampler) },
                wgpu::BindGroupEntry { binding: 6, resource: palm_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 7, resource: grid_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 8, resource: stone_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 9, resource: wgpu::BindingResource::TextureView(&ground_view) },
                wgpu::BindGroupEntry { binding: 10, resource: plant_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 11, resource: plant_grid_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 12, resource: boulder_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 13, resource: boulder_grid_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 14, resource: wgpu::BindingResource::TextureView(&ground_view2) },
            ],
        });
        // vegetace jako geometrie: shader = common + scene (stíny, obloha, šum) + veg
        let veg_src = format!("{}\n{}\n{}\n{}", include_str!("shaders/common.wgsl"), include_str!("shaders/scene.wgsl"), include_str!("shaders/leaf.wgsl"), include_str!("shaders/veg.wgsl"));
        let veg = crate::veg::VegRenderer::new(
            &device,
            &queue,
            match (&world.vegetation, &world.flora) {
                (Some(v), Some(f)) => Some((v, f)),
                _ => None,
            },
            &scene_l0,
            &scene_l1,
            &veg_src,
        );
        // deformace písku kolem hráče (src/sand.rs): R32Float N×N + uniform okna
        // simulace příboje (src/surf.rs): RGBA32F M×M (hloubka, pěna, mokrost, sediment)
        let surf_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("prilboj"),
            size: wgpu::Extent3d { width: crate::surf::M as u32, height: crate::surf::M as u32, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let surf_view = surf_tex.create_view(&Default::default());
        let surf_u = device.create_buffer(&wgpu::BufferDescriptor { label: Some("prilboj u"), size: std::mem::size_of::<crate::watergpu::SceneSurfU>() as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        // písek: fyzikální simulace na GPU (src/sandgpu.rs)
        let bed_out = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("zmeny dna"),
            size: wgpu::Extent3d { width: crate::surf::M as u32, height: crate::surf::M as u32, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::STORAGE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let bed_out_view = bed_out.create_view(&Default::default());
        let sand_gpu = crate::sandgpu::SandGpu::new(&device, &terrain_view, &surf_view, &bed_out_view);
        // voda u hráče: mělká voda na GPU (src/watergpu.rs)
        let mut water_gpu = crate::watergpu::WaterGpu::new(&device, &sand_gpu.view_a, &surf_view, &bed_out_view);
        let mut sand_gpu = sand_gpu;
        sand_gpu.timer = crate::simtimer::SimTimer::new(&device, &queue);
        water_gpu.timer = crate::simtimer::SimTimer::new(&device, &queue);
        // pěna: pečená krajka (Swash, MIT) – jednou při startu
        let foam = crate::foamgpu::bake(&device, &queue, 1024);
        let sand_u = device.create_buffer(&wgpu::BufferDescriptor { label: Some("pisek u"), size: 16, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        // pro průchod vegetace: skupina 1 s náhradní texturou místo vegTex (do té se právě kreslí)
        let dummy = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("veg nahradni"),
            size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: crate::veg::VEG_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let dummy_view = dummy.create_view(&Default::default());
        let veg_g1 = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("veg g1"),
            layout: &scene_l1,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&dummy_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&veg.shadow_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&veg.shadow_sampler) },
                wgpu::BindGroupEntry { binding: 3, resource: veg.shadow_u.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 4, resource: sand_u.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&sand_gpu.view_a) },
                wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(&surf_view) },
                wgpu::BindGroupEntry { binding: 7, resource: surf_u.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 8, resource: wgpu::BindingResource::TextureView(&water_gpu.drift_view) },
                wgpu::BindGroupEntry { binding: 9, resource: wgpu::BindingResource::TextureView(&water_gpu.flow_view) },
                wgpu::BindGroupEntry { binding: 10, resource: wgpu::BindingResource::TextureView(&foam.view) },
                wgpu::BindGroupEntry { binding: 11, resource: wgpu::BindingResource::Sampler(&foam.sampler) },
                wgpu::BindGroupEntry { binding: 12, resource: wgpu::BindingResource::TextureView(&water_gpu.caus_view) },
            ],
        });
        let timer = if device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
            Some(GpuTimer {
                qs: device.create_query_set(&wgpu::QuerySetDescriptor { label: Some("cas"), ty: wgpu::QueryType::Timestamp, count: 12 }),
                resolve: device.create_buffer(&wgpu::BufferDescriptor {
                    label: None,
                    size: 96,
                    usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                    mapped_at_creation: false,
                }),
                read: device.create_buffer(&wgpu::BufferDescriptor {
                    label: None,
                    size: 96,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                }),
                state: Default::default(),
                period_ns: queue.get_timestamp_period(),
            })
        } else {
            log::warn!("GPU nepodporuje TIMESTAMP_QUERY, cas GPU nebude meren");
            None
        };
        Renderer {
            device,
            queue,
            out_format,
            uniform,
            eye_buf,
            terrain_view,
            sampler,
            scene_pipe,
            taa_pipe,
            post_pipe,
            bloom_down,
            bloom_up,
            eye_pipe,
            retina_pipe,
            retina_view,
            _retina: retina,
            scene_bg,
            sky_pipe,
            sky_bg,
            _sky_lut: sky_lut,
            sky_view,
            timer,
            ocean,
            stone_buf,
            gpu_ms: 0.0,
            pass_ms: [0.0; 6],
            sky_measured: false,
            sky_measured_prev: false,
            targets: None,
            internal_scale: 0.67,
            frame: 0,
            prev_cam: None,
            reset: true,
            debug_plants: false,
            veg,
            veg_g1,
            scene_l1,
            sand_gpu,
            water_gpu,
            foam,
            _bed_out: bed_out,
            sand_u,
            _surf_tex: surf_tex,
            surf_view,
            surf_u,
        }
    }

    fn ensure_targets(&mut self, out_w: u32, out_h: u32) {
        let w = ((out_w as f32 * self.internal_scale) as u32).max(64);
        let h = ((out_h as f32 * self.internal_scale) as u32).max(36);
        if let Some(t) = &self.targets {
            if t.w == w && t.h == h {
                return;
            }
        }
        let mk = |label: &str| {
            self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: HDR_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            texture_binding_view_dimension: None,
            })
        };
        let veg_tex = mk("vegetace");
        let veg_view = veg_tex.create_view(&Default::default());
        let veg_depth = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vegetace hloubka"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: crate::veg::DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let veg_depth_view = veg_depth.create_view(&Default::default());
        let scene_g1 = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene g1"),
            layout: &self.scene_l1,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&veg_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&self.veg.shadow_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.veg.shadow_sampler) },
                wgpu::BindGroupEntry { binding: 3, resource: self.veg.shadow_u.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 4, resource: self.sand_u.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&self.sand_gpu.view_a) },
                wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(&self.surf_view) },
                wgpu::BindGroupEntry { binding: 7, resource: self.surf_u.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 8, resource: wgpu::BindingResource::TextureView(&self.water_gpu.drift_view) },
                wgpu::BindGroupEntry { binding: 9, resource: wgpu::BindingResource::TextureView(&self.water_gpu.flow_view) },
                wgpu::BindGroupEntry { binding: 10, resource: wgpu::BindingResource::TextureView(&self.foam.view) },
                wgpu::BindGroupEntry { binding: 11, resource: wgpu::BindingResource::Sampler(&self.foam.sampler) },
                wgpu::BindGroupEntry { binding: 12, resource: wgpu::BindingResource::TextureView(&self.water_gpu.caus_view) },
            ],
        });
        let hdr = mk("hdr");
        let hist = [mk("hist0"), mk("hist1")];
        let hdr_view = hdr.create_view(&Default::default());
        let hist_view = [hist[0].create_view(&Default::default()), hist[1].create_view(&Default::default())];
        let d = &self.device;
        let taa_bg = [0usize, 1].map(|i| {
            d.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("taa"),
                layout: &self.taa_pipe.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: self.uniform.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&hdr_view) },
                    // čte předchozí historii (1-i), zapisuje do i
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&hist_view[1 - i]) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                ],
            })
        });
        let eye_bg = [0usize, 1].map(|i| {
            d.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("eye"),
                layout: &self.eye_pipe.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: self.uniform.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&hist_view[i]) },
                    wgpu::BindGroupEntry { binding: 2, resource: self.eye_buf.as_entire_binding() },
                ],
            })
        });
        // bloom pyramida: úroveň k má rozměr w/2^(k+1)
        let mut bloom = Vec::new();
        for k in 0..(2 * BL) {
            let lv = (k % BL) as u32 + 1;
            bloom.push(d.create_texture(&wgpu::TextureDescriptor {
                label: Some("bloom"),
                size: wgpu::Extent3d { width: (w >> lv).max(1), height: (h >> lv).max(1), depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: HDR_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            }));
        }
        let bloom_down_view: Vec<_> = (0..BL).map(|k| bloom[k].create_view(&Default::default())).collect();
        let bloom_up_view: Vec<_> = (0..BL).map(|k| bloom[BL + k].create_view(&Default::default())).collect();
        let bbg = |layout: &wgpu::BindGroupLayout, a: &wgpu::TextureView, b: &wgpu::TextureView| {
            let up = !std::ptr::eq(a, b);
            let mut e = vec![
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(a) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ];
            if up {
                e.push(wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(b) });
            }
            d.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("bloom"), layout, entries: &e })
        };
        let dl = self.bloom_down.get_bind_group_layout(0);
        let ul = self.bloom_up.get_bind_group_layout(0);
        let mut bloom_down_bg = vec![bbg(&dl, &hist_view[0], &hist_view[0]), bbg(&dl, &hist_view[1], &hist_view[1])];
        for k in 1..BL {
            bloom_down_bg.push(bbg(&dl, &bloom_down_view[k - 1], &bloom_down_view[k - 1]));
        }
        // up[k] = down[k] + zvětšené up[k+1]; nejnižší skládaná úroveň bere down[BL-1]
        let mut bloom_up_bg = Vec::new();
        for k in 0..BL - 1 {
            let lowv = if k + 1 == BL - 1 { &bloom_down_view[BL - 1] } else { &bloom_up_view[k + 1] };
            bloom_up_bg.push(bbg(&ul, &bloom_down_view[k], lowv));
        }
        let post_bg = [0usize, 1].map(|i| {
            d.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("post"),
                layout: &self.post_pipe.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: self.uniform.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&hist_view[i]) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    wgpu::BindGroupEntry { binding: 3, resource: self.eye_buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&self.retina_view[i]) },
                    wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&bloom_up_view[0]) },
                    wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(&bloom_up_view[1]) },
                ],
            })
        });
        // sítnice: čte aktuální obraz (historie i) a předchozí stav (1-i), zapisuje do i
        let retina_bg = [0usize, 1].map(|i| {
            d.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("sitnice"),
                layout: &self.retina_pipe.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: self.uniform.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&hist_view[i]) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&self.retina_view[1 - i]) },
                    wgpu::BindGroupEntry { binding: 3, resource: self.eye_buf.as_entire_binding() },
                ],
            })
        });
        self.targets = Some(Targets { w, h, _veg_tex: veg_tex, veg_view, _veg_depth: veg_depth, veg_depth_view, scene_g1, _hdr: hdr, hdr_view, _hist: hist, hist_view, taa_bg, eye_bg, post_bg, retina_bg, _bloom: bloom, bloom_down_view, bloom_up_view, bloom_down_bg, bloom_up_bg });
        self.reset = true;
    }

    pub fn reset_history(&mut self) {
        self.reset = true;
    }

    /// Vykreslí jeden snímek do `out` (swapchain nebo offscreen textura).
    /// Nahraje změněné řádky deformace písku a polohu okna.
    /// ladění: statistiky výstupu simulace vody (max hloubka, průměrná pěna, podíl mokrých buněk)
    pub fn surf_stats(&self) -> [f32; 4] {
        let m = crate::surf::M as u32;
        let bpr = m * 16;
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (bpr * m) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        let mut enc = self.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: &self._surf_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(bpr), rows_per_image: Some(m) } },
            wgpu::Extent3d { width: m, height: m, depth_or_array_layers: 1 },
        );
        self.queue.submit([enc.finish()]);
        buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        let v = buf.slice(..).get_mapped_range().unwrap();
        let f: &[f32] = bytemuck::cast_slice(&v);
        let mut o = [0.0f32; 4];
        let mut img = image::RgbaImage::new(m, m);
        for (i, c) in f.chunks(4).enumerate() {
            o[0] = o[0].max(c[0]);
            o[1] += c[1];
            o[2] += if c[0] > 0.002 { 1.0 } else { 0.0 };
            o[3] = o[3].max(c[1]);
            img.put_pixel(i as u32 % m, i as u32 / m, image::Rgba([if c[0] > 0.025 { 255 } else if c[0] > 0.002 { 120 } else { 0 }, (c[1] * 255.0) as u8, 0, 255]));
        }
        img.save("/tmp/surf_debug.png").ok();
        let n = (m * m) as f32;
        [o[0], o[1] / n, o[2] / n, o[3]]
    }

    /// krok simulace vody u hráče (GPU) a okno pro scénu
    #[allow(clippy::too_many_arguments)]
    pub fn step_water(&mut self, surf: &mut crate::surf::Surf, sand: &crate::sand::Sand, t: f32, amp: f32, dt: f32, sun: glam::Vec3, wind: f32) {
        let ripple = (0.35 + wind * 0.09).clamp(0.2, 1.6);
        self.water_gpu.step(&self.device, &self.queue, surf, sand.uniform().window, t, amp, dt, sun.to_array(), ripple);
        self.queue.write_buffer(&self.surf_u, 0, bytemuck::bytes_of(&self.water_gpu.scene_uniform(surf)));
    }

    /// krok fyzikální simulace písku na GPU a okno písku pro scénu
    #[allow(clippy::too_many_arguments)]
    pub fn step_sand(&mut self, sand: &mut crate::sand::Sand, surf: &crate::surf::Surf, terrain: &crate::gen::Terrain, w: &crate::world::Weather, sun_y: f32, dt: f32) {
        self.queue.write_buffer(&self.sand_u, 0, bytemuck::bytes_of(&sand.uniform()));
        let sun = (sun_y.max(0.0) * (1.0 - w.cloud * 0.7)).min(1.0);
        self.sand_gpu.step(&self.device, &self.queue, sand, surf, terrain.size, terrain.n as f32, dt, w.wind_dir, w.wind, w.wetness, sun);
    }

    pub fn render(
        &mut self,
        out: &wgpu::TextureView,
        out_w: u32,
        out_h: u32,
        cam: Camera,
        world: &crate::world::World,
        time_s: f32,
        dt: f32,
        body: Option<&crate::eco::shape::PlantMesh>,
    ) {
        self.ensure_targets(out_w, out_h);
        let t = self.targets.as_ref().unwrap();
        let (f, r, u) = cam.basis();
        let prev = self.prev_cam.unwrap_or(cam);
        let (pf, pr, pu) = prev.basis();
        // Halton(2,3) jitter pro TAA
        let halton = |mut i: u32, b: u32| {
            let (mut f, mut res) = (1.0f32, 0.0f32);
            while i > 0 {
                f /= b as f32;
                res += f * (i % b) as f32;
                i /= b;
            }
            res
        };
        let ji = self.frame % 16 + 1;
        let jitter = [halton(ji, 2) - 0.5, halton(ji, 3) - 0.5];
        let sky = &world.sky;
        let wth = &world.weather;
        let tanf = (cam.fov_y * 0.5).tan();
        let aspect = out_w as f32 / out_h as f32;
        let gl = Globals {
            cam_pos: [cam.pos.x, cam.pos.y, cam.pos.z, tanf],
            cam_fwd: [f.x, f.y, f.z, aspect],
            cam_right: [r.x, r.y, r.z, 0.0],
            cam_up: [u.x, u.y, u.z, 0.0],
            prev_pos: [prev.pos.x, prev.pos.y, prev.pos.z, 0.0],
            prev_fwd: [pf.x, pf.y, pf.z, 0.0],
            prev_right: [pr.x, pr.y, pr.z, 0.0],
            prev_up: [pu.x, pu.y, pu.z, 0.0],
            sun_dir: [sky.sun_dir.x, sky.sun_dir.y, sky.sun_dir.z, 0.0],
            sun_e: [sky.sun_e.x, sky.sun_e.y, sky.sun_e.z, 0.0],
            moon_dir: [sky.moon_dir.x, sky.moon_dir.y, sky.moon_dir.z, sky.moon_phase],
            moon_e: [sky.moon_e.x, sky.moon_e.y, sky.moon_e.z, 0.0],
            sky_amb: [sky.sky_ambient.x, sky.sky_ambient.y, sky.sky_ambient.z, wth.cloud],
            weather: [wth.wind, wth.wind_dir, wth.wave_amp, wth.haze],
            world: [world.terrain.size, world.terrain.n as f32, time_s, self.frame as f32],
            res: [t.w as f32, t.h as f32, jitter[0], jitter[1]],
            misc: [dt.max(1e-4), wth.wetness, if self.reset { 1.0 } else { 0.0 } + if self.debug_plants { 2.0 } else { 0.0 }, crate::ocean::PATCH],
        };
        self.queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&gl));
        self.queue.write_buffer(&self.stone_buf, 0, bytemuck::cast_slice(&world.stones.gpu_data()));
        let cur = (self.frame % 2) as usize;
        let mut enc = self.device.create_command_encoder(&Default::default());
        self.water_gpu.caustics(&mut enc);
        use std::sync::atomic::Ordering;
        let timing = self.timer.as_ref().filter(|t| t.state.load(Ordering::Acquire) == 0);
        let pass = |enc: &mut wgpu::CommandEncoder,
                    view: &wgpu::TextureView,
                    pipe: &wgpu::RenderPipeline,
                    bg: &wgpu::BindGroup,
                    ts: Option<wgpu::RenderPassTimestampWrites>| {
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: ts,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            rp.set_pipeline(pipe);
            rp.set_bind_group(0, bg, &[]);
            rp.draw(0..3, 0..1);
        };
        // indexy: oceán 0-1, obloha 2-3, scéna 4-5, TAA 6-7, výstup 8-9
        let ts = |i: u32| {
            timing.map(|tm| wgpu::RenderPassTimestampWrites {
                query_set: &tm.qs,
                beginning_of_pass_write_index: Some(i),
                end_of_pass_write_index: Some(i + 1),
            })
        };
        self.ocean.encode(
            &self.queue,
            &mut enc,
            time_s,
            wth.wind,
            wth.wind_dir,
            timing.map(|tm| wgpu::ComputePassTimestampWrites {
                query_set: &tm.qs,
                beginning_of_pass_write_index: Some(0),
                end_of_pass_write_index: Some(1),
            }),
        );
        // obloha se mění pomalu: LUT stačí přepočítat každý 8. snímek (a po resetu)
        let sky_now = self.reset || self.frame % 8 == 0;
        if sky_now {
            pass(&mut enc, &self.sky_view, &self.sky_pipe, &self.sky_bg, ts(2));
        }
        self.sky_measured = sky_now && timing.is_some();
        // vegetace (stínová mapa + rasterizace) před scénou, se stejnou kamerou a jitterem
        let vp = crate::veg::VegRenderer::camera_matrix(cam.pos, f, u, tanf, aspect, jitter, t.w, t.h);
        self.veg.encode(&self.queue, &mut enc, vp, cam.pos, sky.sun_dir, world.terrain.size, &t.veg_view, &t.veg_depth_view, &self.scene_bg, &self.veg_g1, ts(10), body);
        {
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scena"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &t.hdr_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: ts(4),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            rp.set_pipeline(&self.scene_pipe);
            rp.set_bind_group(0, &self.scene_bg, &[]);
            rp.set_bind_group(1, &t.scene_g1, &[]);
            rp.draw(0..3, 0..1);
        }
        pass(&mut enc, &t.hist_view[cur], &self.taa_pipe, &t.taa_bg[cur], ts(6));
        {
            let mut cp = enc.begin_compute_pass(&Default::default());
            cp.set_pipeline(&self.eye_pipe);
            cp.set_bind_group(0, &t.eye_bg[cur], &[]);
            cp.dispatch_workgroups(1, 1, 1);
        }
        pass(&mut enc, &self.retina_view[cur], &self.retina_pipe, &t.retina_bg[cur], None);
        pass(&mut enc, &t.bloom_down_view[0], &self.bloom_down, &t.bloom_down_bg[cur], None);
        for k in 1..BL {
            pass(&mut enc, &t.bloom_down_view[k], &self.bloom_down, &t.bloom_down_bg[k + 1], None);
        }
        for k in (0..BL - 1).rev() {
            pass(&mut enc, &t.bloom_up_view[k], &self.bloom_up, &t.bloom_up_bg[k], None);
        }
        pass(&mut enc, out, &self.post_pipe, &t.post_bg[cur], ts(8));
        if let Some(tm) = timing {
            enc.resolve_query_set(&tm.qs, 0..12, &tm.resolve, 0);
            enc.copy_buffer_to_buffer(&tm.resolve, 0, &tm.read, 0, 96);
        }
        self.queue.submit([enc.finish()]);
        if let Some(tm) = timing {
            self.sky_measured_prev = self.sky_measured;
            tm.state.store(1, Ordering::Release);
            let st = tm.state.clone();
            tm.read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
                st.store(if r.is_ok() { 2 } else { 0 }, Ordering::Release);
            });
        }
        let _ = self.device.poll(wgpu::PollType::Poll);
        if let Some(tm) = &self.timer {
            if tm.state.load(Ordering::Acquire) == 2 {
                if let Ok(v) = tm.read.slice(..).get_mapped_range() {
                    let ts: &[u64] = bytemuck::cast_slice(&v);
                    let ms = ts[9].saturating_sub(ts[0]) as f32 * tm.period_ns / 1.0e6;
                    if ms > 0.0 && ms < 1000.0 {
                        let k = if self.gpu_ms > 0.0 { 0.1 } else { 1.0 };
                        self.gpu_ms += (ms - self.gpu_ms) * k;
                        for i in 0..6 {
                            if i == 1 && !self.sky_measured_prev {
                                continue;
                            }
                            let p = ts[2 * i + 1].saturating_sub(ts[2 * i]) as f32 * tm.period_ns / 1.0e6;
                            self.pass_ms[i] += (p - self.pass_ms[i]) * k;
                        }
                    }
                }
                tm.read.unmap();
                tm.state.store(0, Ordering::Release);
                self.sky_measured_prev = false;
            }
        }
        let _ = (&self.terrain_view, &self.sky_view);
        self.prev_cam = Some(cam);
        self.frame += 1;
        self.reset = false;
    }
}
