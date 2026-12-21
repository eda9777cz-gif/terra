//! Řízení simulace mělké vody u hráče na GPU (shaders/water_sim.wgsl).

use crate::surf::{Surf, D, M};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct WU {
    win: [f32; 4],
    shift: [f32; 4],
    sea: [f32; 4],
    sand: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct DU {
    win: [f32; 4],
    shift: [f32; 4],
    reset: [f32; 4],
    pad: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct CU {
    sun: [f32; 4],
    win: [f32; 4],
    map: [f32; 4],
    shear: [f32; 4],
}

/// Sekundy mezi nulováním jedné fáze unášení pěny (fáze jsou posunuté o půl periody), podle Swash.
pub const DRIFT_PERIOD: f32 = 2.4;
/// Rozlišení mapy kaustik a hustota promítané mřížky.
pub const CAUSTIC_SIZE: u32 = 512;
const CAUSTIC_GRID: u32 = 384;

/// Uniform okna simulace pro scénu (scene.wgsl SurfU).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SceneSurfU {
    pub window: [f32; 4],
    /// x = váha fáze B, y = čas
    pub drift: [f32; 4],
    /// xy = střed mapy kaustik, z = rozměr (m), w = zapnuto
    pub caus: [f32; 4],
    /// xy = zkosení kaustik
    pub caus2: [f32; 4],
}

pub struct WaterGpu {
    pub timer: Option<crate::simtimer::SimTimer>,
    _s: [wgpu::Texture; 2],
    _a: [wgpu::Texture; 2],
    bed_tex: wgpu::Texture,
    ubuf: wgpu::Buffer,
    prepare: wgpu::ComputePipeline,
    momentum: wgpu::ComputePipeline,
    continuity: wgpu::ComputePipeline,
    finish: wgpu::ComputePipeline,
    /// [s_in * 2 + a_in]
    bg: Vec<wgpu::BindGroup>,
    cur: usize,
    // unášení pěny (foam_drift.wgsl)
    _d: [wgpu::Texture; 2],
    _scene_tex: [wgpu::Texture; 2],
    pub drift_view: wgpu::TextureView,
    pub flow_view: wgpu::TextureView,
    dbuf: wgpu::Buffer,
    drift_pipe: wgpu::ComputePipeline,
    /// [s_latest * 2 + d_in]
    dbg: Vec<wgpu::BindGroup>,
    dcur: usize,
    clock: f32,
    weight_b: f32,
    // kaustiky (caustics.wgsl)
    _caus: wgpu::Texture,
    pub caus_view: wgpu::TextureView,
    cbuf: wgpu::Buffer,
    caus_pipe: wgpu::RenderPipeline,
    caus_bg: wgpu::BindGroup,
    caus_u: CU,
    caus_on: bool,
}

impl WaterGpu {
    pub fn new(device: &wgpu::Device, sand_view: &wgpu::TextureView, surf_view: &wgpu::TextureView, bed_out_view: &wgpu::TextureView) -> WaterGpu {
        let m = M as u32;
        let mk = |label: &str, fmt: wgpu::TextureFormat, usage: wgpu::TextureUsages| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: m, height: m, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: fmt,
                usage,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        let su = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::STORAGE_BINDING;
        let s = [mk("voda s0", wgpu::TextureFormat::Rgba32Float, su), mk("voda s1", wgpu::TextureFormat::Rgba32Float, su)];
        let a = [mk("voda a0", wgpu::TextureFormat::Rgba32Float, su), mk("voda a1", wgpu::TextureFormat::Rgba32Float, su)];
        let bed_tex = mk("voda dno", wgpu::TextureFormat::Rg32Float, wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST);
        let sv: Vec<_> = s.iter().map(|t| t.create_view(&Default::default())).collect();
        let av: Vec<_> = a.iter().map(|t| t.create_view(&Default::default())).collect();
        let bedv = bed_tex.create_view(&Default::default());
        let ubuf = device.create_buffer(&wgpu::BufferDescriptor { label: Some("voda u"), size: std::mem::size_of::<WU>() as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("voda sim"), source: wgpu::ShaderSource::Wgsl(include_str!("shaders/water_sim.wgsl").into()) });
        let cs = wgpu::ShaderStages::COMPUTE;
        let tex = |b: u32| wgpu::BindGroupLayoutEntry {
            binding: b,
            visibility: cs,
            ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
            count: None,
        };
        let st = |b: u32, f: wgpu::TextureFormat| wgpu::BindGroupLayoutEntry {
            binding: b,
            visibility: cs,
            ty: wgpu::BindingType::StorageTexture { access: wgpu::StorageTextureAccess::WriteOnly, format: f, view_dimension: wgpu::TextureViewDimension::D2 },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("voda sim"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: cs, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
                tex(1),
                st(2, wgpu::TextureFormat::Rgba32Float),
                tex(3),
                st(4, wgpu::TextureFormat::Rgba32Float),
                tex(5),
                tex(6),
                st(7, wgpu::TextureFormat::Rgba32Float),
                st(8, wgpu::TextureFormat::R32Float),
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("voda sim"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let pipe = |e: &str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: Some(e), layout: Some(&pl), module: &module, entry_point: Some(e), compilation_options: Default::default(), cache: None })
        };
        let mut bg = Vec::new();
        for si in 0..2 {
            for ai in 0..2 {
                bg.push(device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("voda sim"),
                    layout: &layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: ubuf.as_entire_binding() },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&sv[si]) },
                        wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&sv[1 - si]) },
                        wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&av[ai]) },
                        wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&av[1 - ai]) },
                        wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&bedv) },
                        wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(sand_view) },
                        wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::TextureView(surf_view) },
                        wgpu::BindGroupEntry { binding: 8, resource: wgpu::BindingResource::TextureView(bed_out_view) },
                    ],
                }));
            }
        }
        // ---- unášení pěny: posuny dvou fází (okno) + výstupy pro scénu (toroidní)
        let d = [mk("pena drift 0", wgpu::TextureFormat::Rgba32Float, su), mk("pena drift 1", wgpu::TextureFormat::Rgba32Float, su)];
        let dv: Vec<_> = d.iter().map(|t| t.create_view(&Default::default())).collect();
        let scene_tex = [mk("pena drift scena", wgpu::TextureFormat::Rgba32Float, su), mk("voda proud scena", wgpu::TextureFormat::Rgba32Float, su)];
        let drift_view = scene_tex[0].create_view(&Default::default());
        let flow_view = scene_tex[1].create_view(&Default::default());
        let dbuf = device.create_buffer(&wgpu::BufferDescriptor { label: Some("pena drift u"), size: std::mem::size_of::<DU>() as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let dmod = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("pena drift"), source: wgpu::ShaderSource::Wgsl(include_str!("shaders/foam_drift.wgsl").into()) });
        let dlayout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("pena drift"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: cs, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
                tex(1),
                tex(2),
                tex(3),
                tex(4),
                st(5, wgpu::TextureFormat::Rgba32Float),
                st(6, wgpu::TextureFormat::Rgba32Float),
                st(7, wgpu::TextureFormat::Rgba32Float),
            ],
        });
        let dpl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("pena drift"), bind_group_layouts: &[Some(&dlayout)], immediate_size: 0 });
        let drift_pipe = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: Some("drift"), layout: Some(&dpl), module: &dmod, entry_point: Some("drift"), compilation_options: Default::default(), cache: None });
        let mut dbg = Vec::new();
        for si in 0..2 {
            for di in 0..2 {
                dbg.push(device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("pena drift"),
                    layout: &dlayout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: dbuf.as_entire_binding() },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&sv[si]) },
                        wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&av[1]) },
                        wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&av[0]) },
                        wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&dv[di]) },
                        wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&dv[1 - di]) },
                        wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(&drift_view) },
                        wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::TextureView(&flow_view) },
                    ],
                }));
            }
        }
        // ---- kaustiky: hladina promítnutá na dno (render průchod, aditivně)
        let caus = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("kaustiky"),
            size: wgpu::Extent3d { width: CAUSTIC_SIZE, height: CAUSTIC_SIZE, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let caus_view = caus.create_view(&Default::default());
        let cbuf = device.create_buffer(&wgpu::BufferDescriptor { label: Some("kaustiky u"), size: std::mem::size_of::<CU>() as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let cmod = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("kaustiky"), source: wgpu::ShaderSource::Wgsl(include_str!("shaders/caustics.wgsl").into()) });
        let vs = wgpu::ShaderStages::VERTEX;
        let vtex = |b: u32| wgpu::BindGroupLayoutEntry {
            binding: b,
            visibility: vs,
            ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
            count: None,
        };
        let clayout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("kaustiky"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: vs | wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
                vtex(1),
                vtex(2),
            ],
        });
        let cpl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("kaustiky"), bind_group_layouts: &[Some(&clayout)], immediate_size: 0 });
        let add = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add };
        let caus_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("kaustiky"),
            layout: Some(&cpl),
            vertex: wgpu::VertexState { module: &cmod, entry_point: Some("vs"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &cmod,
                entry_point: Some("fs"),
                targets: &[Some(wgpu::ColorTargetState { format: wgpu::TextureFormat::R16Float, blend: Some(wgpu::BlendState { color: add, alpha: add }), write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let caus_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("kaustiky"),
            layout: &clayout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: cbuf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(surf_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&flow_view) },
            ],
        });
        let zero = CU { sun: [0.0; 4], win: [0.0; 4], map: [0.0; 4], shear: [0.0; 4] };
        WaterGpu {
            timer: None,
            prepare: pipe("prepare"),
            momentum: pipe("momentum"),
            continuity: pipe("continuity"),
            finish: pipe("finish"),
            _s: s,
            _a: a,
            bed_tex,
            ubuf,
            bg,
            cur: 0,
            _d: d,
            _scene_tex: scene_tex,
            drift_view,
            flow_view,
            dbuf,
            drift_pipe,
            dbg,
            dcur: 0,
            clock: 0.0,
            weight_b: 0.0,
            _caus: caus,
            caus_view,
            cbuf,
            caus_pipe,
            caus_bg,
            caus_u: zero,
            caus_on: false,
        }
    }

    /// Kaustiky: hladina promítnutá na dno (jednou za vykreslený snímek, ne v každém kroku simulace).
    pub fn caustics(&self, enc: &mut wgpu::CommandEncoder) {
        if self.caus_on {
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("kaustiky"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.caus_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            rp.set_pipeline(&self.caus_pipe);
            rp.set_bind_group(0, &self.caus_bg, &[]);
            rp.draw(0..CAUSTIC_GRID * CAUSTIC_GRID * 6, 0..1);
        }
    }

    /// Uniform pro scénu: okno simulace, váha fáze unášení pěny, mapa kaustik.
    pub fn scene_uniform(&self, surf: &Surf) -> SceneSurfU {
        let w = surf.uniform().window;
        SceneSurfU {
            window: w,
            drift: [self.weight_b, self.clock, 0.0, 0.0],
            caus: [self.caus_u.map[0], self.caus_u.map[1], self.caus_u.map[2], if self.caus_on && w[3] > 0.0 { 1.0 } else { 0.0 }],
            caus2: [self.caus_u.shear[0], self.caus_u.shear[1], 0.0, 0.0],
        }
    }

    /// Krok simulace: `t` = čas vizuálu (fáze vln), `amp` = amplituda vln, okno písku pro dno.
    pub fn step(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, surf: &mut Surf, sand_window: [f32; 4], t: f32, amp: f32, dt: f32, sun: [f32; 3], ripple: f32) {
        if !surf.active {
            return;
        }
        if surf.bed_dirty {
            let m = M as u32;
            queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &self.bed_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                bytemuck::cast_slice(&surf.bed),
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(m * 8), rows_per_image: Some(m) },
                wgpu::Extent3d { width: m, height: m, depth_or_array_layers: 1 },
            );
            surf.bed_dirty = false;
        }
        let frame = dt.clamp(1.0 / 240.0, 1.0 / 20.0);
        // časový krok: gravitační vlna v ~1,5 m vody nesmí přejít víc než ~0,6 buňky
        let n = ((frame / (0.6 * D / (9.81f32 * 1.6).sqrt())).ceil() as usize).clamp(1, 8);
        let o = surf.origin();
        let u = WU {
            win: [o.0 as f32, o.1 as f32, D, M as f32],
            shift: [surf.shift.0 as f32, surf.shift.1 as f32, if surf.reset { 1.0 } else { 0.0 }, frame / n as f32],
            sea: [t, amp, 0.0, frame],
            sand: sand_window,
        };
        // fáze unášení pěny: A se nuluje v sudých půlperiodách (tehdy má nulovou váhu), B v lichých
        let half = DRIFT_PERIOD * 0.5;
        let before = (self.clock / half).floor() as i64;
        self.clock += frame;
        let now = (self.clock / half).floor() as i64;
        let (ra, rb) = if surf.reset { (1.0, 1.0) } else if now != before { if now % 2 == 0 { (1.0, 0.0) } else { (0.0, 1.0) } } else { (0.0, 0.0) };
        let phase = (self.clock % DRIFT_PERIOD) / DRIFT_PERIOD;
        self.weight_b = (1.0 - 2.0 * phase).abs();
        let du = DU { win: u.win, shift: [surf.shift.0 as f32, surf.shift.1 as f32, if surf.reset { 1.0 } else { 0.0 }, frame], reset: [ra, rb, 0.0, 0.0], pad: [0.0; 4] };
        queue.write_buffer(&self.dbuf, 0, bytemuck::bytes_of(&du));
        // kaustiky: mapa přes okno simulace, přichycená na texely (vzor se při pohybu kamery neplazí)
        self.caus_on = sun[1] > 0.02;
        if self.caus_on {
            let ext = M as f32 * D;
            let texel = ext / CAUSTIC_SIZE as f32;
            let cx = ((o.0 as f32 + M as f32 * 0.5) * D / texel).round() * texel;
            let cz = ((o.1 as f32 + M as f32 * 0.5) * D / texel).round() * texel;
            let eta = 1.0 / 1.333f32;
            let hs = (sun[0] * sun[0] + sun[2] * sun[2]).sqrt().max(1e-4);
            let sin_t = eta * hs;
            let cos_t = (1.0 - sin_t * sin_t).sqrt();
            let shear = [(-sun[0] / hs) * (sin_t / -cos_t), (-sun[2] / hs) * (sin_t / -cos_t)];
            self.caus_u = CU { sun: [sun[0], sun[1], sun[2], t], win: u.win, map: [cx, cz, ext, CAUSTIC_SIZE as f32], shear: [shear[0], shear[1], CAUSTIC_GRID as f32, ripple] };
            queue.write_buffer(&self.cbuf, 0, bytemuck::bytes_of(&self.caus_u));
        }
        surf.shift = (0, 0);
        surf.reset = false;
        queue.write_buffer(&self.ubuf, 0, bytemuck::bytes_of(&u));
        let g = (M as u32).div_ceil(8);
        let mut enc = device.create_command_encoder(&Default::default());
        {
            let tw = self.timer.as_mut().and_then(|t| t.writes());
            let mut cp = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: None, timestamp_writes: tw });
            let (c, o2) = (self.cur, 1 - self.cur);
            cp.set_pipeline(&self.prepare);
            cp.set_bind_group(0, &self.bg[c * 2], &[]);
            cp.dispatch_workgroups(g, g, 1);
            for _ in 0..n {
                cp.set_pipeline(&self.momentum);
                cp.set_bind_group(0, &self.bg[o2 * 2], &[]);
                cp.dispatch_workgroups(g, g, 1);
                cp.set_pipeline(&self.continuity);
                cp.set_bind_group(0, &self.bg[c * 2], &[]);
                cp.dispatch_workgroups(g, g, 1);
            }
            cp.set_pipeline(&self.finish);
            cp.set_bind_group(0, &self.bg[o2 * 2 + 1], &[]);
            cp.dispatch_workgroups(g, g, 1);
            self.cur = o2;
            // unášení pěny a proud pro scénu (stav vody je teď v sv[o2])
            cp.set_pipeline(&self.drift_pipe);
            cp.set_bind_group(0, &self.dbg[o2 * 2 + self.dcur], &[]);
            cp.dispatch_workgroups(g, g, 1);
            self.dcur = 1 - self.dcur;
        }
        if let Some(t) = &self.timer {
            t.resolve(&mut enc);
        }
        queue.submit([enc.finish()]);
        if let Some(t) = self.timer.as_mut() {
            t.submitted();
        }
    }
}
