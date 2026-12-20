//! Řízení simulace písku na GPU (shaders/sand_sim.wgsl). Stav je ve dvou texturách RGBA32F (ping-pong),
//! po sudém počtu průchodů je výsledek vždy v `a`, kterou čte scéna.

use crate::sand::{Sand, Stamp, CELL, MAX_STAMPS, N};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SimU {
    center: [f32; 4],
    p0: [f32; 4],
    wind: [f32; 4],
    world: [f32; 4],
    surf: [f32; 4],
    bed: [f32; 4],
    flags: [f32; 4],
}

pub struct SandGpu {
    _a: wgpu::Texture,
    _b: wgpu::Texture,
    pub view_a: wgpu::TextureView,
    bed_tex: wgpu::Texture,
    stamp_buf: wgpu::Buffer,
    /// uniformy pro 4 průchody (razítka, sesuv, sesuv, sesuv + vítr)
    ubuf: [wgpu::Buffer; 4],
    stamp_pipe: wgpu::ComputePipeline,
    relax_pipe: wgpu::ComputePipeline,
    /// [průchod] -> bind group (0: a->b, 1: b->a, 2: a->b, 3: b->a)
    bg: [wgpu::BindGroup; 4],
}

impl SandGpu {
    pub fn new(device: &wgpu::Device, terrain_view: &wgpu::TextureView, surf_view: &wgpu::TextureView) -> SandGpu {
        let mk = |label: &str| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: N as u32, height: N as u32, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba32Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        let a = mk("pisek a");
        let b = mk("pisek b");
        let view_a = a.create_view(&Default::default());
        let view_b = b.create_view(&Default::default());
        let m = crate::surf::M as u32;
        let bed_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("zmeny dna"),
            size: wgpu::Extent3d { width: m, height: m, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let bed_view = bed_tex.create_view(&Default::default());
        let stamp_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("pisek razitka"),
            size: (MAX_STAMPS * std::mem::size_of::<Stamp>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let ubuf = [0, 1, 2, 3].map(|_| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("pisek u"),
                size: std::mem::size_of::<SimU>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        });
        let src = format!("{}", include_str!("shaders/sand_sim.wgsl"));
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("pisek sim"), source: wgpu::ShaderSource::Wgsl(src.into()) });
        let cs = wgpu::ShaderStages::COMPUTE;
        let tex = |b: u32| wgpu::BindGroupLayoutEntry {
            binding: b,
            visibility: cs,
            ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("pisek sim"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: cs, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
                tex(1),
                tex(2),
                tex(3),
                wgpu::BindGroupLayoutEntry { binding: 4, visibility: cs, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None }, count: None },
                tex(5),
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: cs,
                    ty: wgpu::BindingType::StorageTexture { access: wgpu::StorageTextureAccess::WriteOnly, format: wgpu::TextureFormat::Rgba32Float, view_dimension: wgpu::TextureViewDimension::D2 },
                    count: None,
                },
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("pisek sim"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let pipe = |entry: &str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&pl),
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let stamp_pipe = pipe("cs_stamp");
        let relax_pipe = pipe("cs_relax");
        let mkbg = |k: usize, s: &wgpu::TextureView, d: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("pisek sim"),
                layout: &layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: ubuf[k].as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(terrain_view) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(surf_view) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&bed_view) },
                    wgpu::BindGroupEntry { binding: 4, resource: stamp_buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(s) },
                    wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(d) },
                ],
            })
        };
        let bg = [mkbg(0, &view_a, &view_b), mkbg(1, &view_b, &view_a), mkbg(2, &view_a, &view_b), mkbg(3, &view_b, &view_a)];
        SandGpu { _a: a, _b: b, view_a, bed_tex, stamp_buf, ubuf, stamp_pipe, relax_pipe, bg }
    }

    /// Jeden krok simulace (odešle vlastní příkazy).
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        sand: &mut Sand,
        surf: &mut crate::surf::Surf,
        world_size: f32,
        terrain_n: f32,
        dt: f32,
        wind_dir: f32,
        wind: f32,
        rain: f32,
        sun: f32,
    ) {
        let c = sand.center();
        let first = sand.sim_center.0 == i64::MIN / 8;
        let old = if first { (c.0 + 100_000, c.1) } else { sand.sim_center };
        sand.sim_center = c;
        let ns = sand.stamps.len().min(MAX_STAMPS);
        if ns > 0 {
            queue.write_buffer(&self.stamp_buf, 0, bytemuck::cast_slice(&sand.stamps[..ns]));
        }
        sand.stamps.clear();
        // změny dna od vody
        let mut bed_apply = 0.0;
        let mut bed_win = [0.0; 4];
        if let Some((bc, data)) = surf.bed_gpu.take() {
            let m = crate::surf::M as u32;
            queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &self.bed_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                bytemuck::cast_slice(&data),
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(m * 4), rows_per_image: Some(m) },
                wgpu::Extent3d { width: m, height: m, depth_or_array_layers: 1 },
            );
            bed_apply = 1.0;
            bed_win = [bc.0 as f32, bc.1 as f32, crate::surf::D, m as f32];
        }
        let su = surf.uniform().window;
        let wd = [wind_dir.cos(), wind_dir.sin()];
        let base = SimU {
            center: [c.0 as f32, c.1 as f32, old.0 as f32, old.1 as f32],
            p0: [CELL, N as f32, dt.min(0.1), ns as f32],
            wind: [wd[0], wd[1], wind, rain],
            world: [world_size, terrain_n, sun, bed_apply],
            surf: su,
            bed: bed_win,
            flags: [0.0; 4],
        };
        for k in 0..4 {
            let mut u = base;
            if k > 0 {
                u.center[2] = u.center[0];
                u.center[3] = u.center[1];
            }
            u.flags[0] = if k == 3 { 1.0 } else { 0.0 };
            queue.write_buffer(&self.ubuf[k], 0, bytemuck::bytes_of(&u));
        }
        let mut enc = device.create_command_encoder(&Default::default());
        {
            let mut cp = enc.begin_compute_pass(&Default::default());
            let g = (N as u32).div_ceil(8);
            for k in 0..4 {
                cp.set_pipeline(if k == 0 { &self.stamp_pipe } else { &self.relax_pipe });
                cp.set_bind_group(0, &self.bg[k], &[]);
                cp.dispatch_workgroups(g, g, 1);
            }
        }
        queue.submit([enc.finish()]);
    }

    /// ladění: přečte stav (min, max výšky, průměrná vlhkost)
    pub fn debug_stats(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> (f32, f32, f32) {
        let bpr = N as u32 * 16;
        let buf = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (bpr * N as u32) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        let mut enc = device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: &self._a, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(bpr), rows_per_image: Some(N as u32) } },
            wgpu::Extent3d { width: N as u32, height: N as u32, depth_or_array_layers: 1 },
        );
        queue.submit([enc.finish()]);
        buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        let v = buf.slice(..).get_mapped_range().unwrap();
        let f: &[f32] = bytemuck::cast_slice(&v);
        let (mut lo, mut hi, mut m) = (0.0f32, 0.0f32, 0.0f32);
        for c in f.chunks(4) {
            lo = lo.min(c[0]);
            hi = hi.max(c[0]);
            m += c[1];
        }
        (lo, hi, m / (N * N) as f32)
    }
}
