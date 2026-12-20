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
        WaterGpu { timer: None, prepare: pipe("prepare"), momentum: pipe("momentum"), continuity: pipe("continuity"), finish: pipe("finish"), _s: s, _a: a, bed_tex, ubuf, bg, cur: 0 }
    }

    /// Krok simulace: `t` = čas vizuálu (fáze vln), `amp` = amplituda vln, okno písku pro dno.
    pub fn step(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, surf: &mut Surf, sand_window: [f32; 4], t: f32, amp: f32, dt: f32) {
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
