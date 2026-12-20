//! terra-water: FFT oceán. Počáteční spektrum JONSWAP s kosinovým rozptylem směru (CPU),
//! vývoj v čase a inverzní FFT 256² na GPU (compute, Stockham radix-2, 16 průchodů).

use bytemuck::{Pod, Zeroable};

pub const N: u32 = 256;
/// Velikost dlaždice oceánu v metrech (rozlišení 0.86 m/texel); druhá oktáva se vzorkuje v shaderu.
pub const PATCH: f32 = 220.0;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct OceanParams {
    time: f32,
    n: u32,
    p: u32,
    dir: u32,
    size: f32,
    pad: [f32; 3],
}

pub struct Ocean {
    h0: wgpu::Buffer,
    params: Vec<wgpu::Buffer>,
    spectrum_pipe: wgpu::ComputePipeline,
    fft_pipe: wgpu::ComputePipeline,
    finish_pipe: wgpu::ComputePipeline,
    spectrum_bg: wgpu::BindGroup,
    fft_bg: Vec<wgpu::BindGroup>,
    finish_bg: wgpu::BindGroup,
    _tex: wgpu::Texture,
    pub view: wgpu::TextureView,
    last_wind: (f32, f32),
}

/// JONSWAP spektrum S(w) (m²·s), vítr `u10` (m/s), délka rozběhu `fetch` (m).
fn jonswap(w: f32, u10: f32, fetch: f32) -> f32 {
    let g = 9.81f32;
    let wp = 22.0 * (g * g / (u10 * fetch)).powf(1.0 / 3.0);
    let alpha = 0.076 * (u10 * u10 / (fetch * g)).powf(0.22);
    let sigma = if w <= wp { 0.07 } else { 0.09 };
    let r = (-(w - wp).powi(2) / (2.0 * sigma * sigma * wp * wp)).exp();
    alpha * g * g / w.powi(5) * (-1.25 * (wp / w).powi(4)).exp() * 3.3f32.powf(r)
}

/// h0(k) a conj(h0(-k)) pro každý texel, uspořádání indexů jako v shaderu (bez posunu středu).
pub fn initial_spectrum(wind: f32, wind_dir: f32, seed: u32) -> Vec<[f32; 4]> {
    let n = N as i32;
    let dk = 2.0 * std::f32::consts::PI / PATCH;
    let u10 = wind.max(0.5);
    let fetch = 120_000.0;
    let mut state = seed.wrapping_mul(2654435761) | 1;
    let mut gauss = || {
        let mut rnd = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            (state as f32 + 1.0) / (u32::MAX as f32 + 2.0)
        };
        let (a, b) = (rnd(), rnd());
        let r = (-2.0 * a.ln()).sqrt();
        (r * (6.2831853 * b).cos(), r * (6.2831853 * b).sin())
    };
    let mut h0 = vec![[0.0f32; 2]; (n * n) as usize];
    let idx = |m: i32| if m < 0 { m + n } else { m };
    for z in 0..n {
        for x in 0..n {
            let mx = if x >= n / 2 { x - n } else { x };
            let mz = if z >= n / 2 { z - n } else { z };
            let kx = mx as f32 * dk;
            let kz = mz as f32 * dk;
            let k = (kx * kx + kz * kz).sqrt();
            if k < 1e-6 {
                continue;
            }
            let w = (9.81 * k).sqrt();
            let theta = kz.atan2(kx) - wind_dir;
            let c = theta.cos();
            // kosinový rozptyl směru, malý zbytek proti větru (odražené a zbytkové vlny)
            let spread = if c > 0.0 { 2.0 / std::f32::consts::PI * c * c } else { 0.03 * c * c };
            // přepočet S(w) -> S(kx,kz): dw/dk = g/(2w), Jacobián 1/k
            let s = jonswap(w, u10, fetch) * (9.81 / (2.0 * w)) / k * spread;
            // potlačení vln kratších než ~2 texely (aliasing) a delších než dlaždice
            let amp = (s * dk * dk * 0.5).sqrt() * (-(k * 0.86 / 2.5).powi(2)).exp();
            let (gr, gi) = gauss();
            h0[(z * n + x) as usize] = [gr * amp, gi * amp];
        }
    }
    let mut out = vec![[0.0f32; 4]; (n * n) as usize];
    for z in 0..n {
        for x in 0..n {
            let mx = if x >= n / 2 { x - n } else { x };
            let mz = if z >= n / 2 { z - n } else { z };
            let neg = h0[(idx(-mz) % n * n + idx(-mx) % n) as usize];
            let a = h0[(z * n + x) as usize];
            out[(z * n + x) as usize] = [a[0], a[1], neg[0], -neg[1]];
        }
    }
    out
}

impl Ocean {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, common: &str) -> Ocean {
        let nn = (N * N) as u64 * 16;
        let storage = |label: &str| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: nn,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let h0 = storage("ocean h0");
        let a = storage("ocean a");
        let b = storage("ocean b");
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ocean"),
            size: wgpu::Extent3d { width: N, height: N, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = tex.create_view(&Default::default());
        let _ = common;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ocean"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/ocean.wgsl").into()),
        });
        let pipe = |entry: &str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: None,
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let spectrum_pipe = pipe("spectrum");
        let fft_pipe = pipe("fft");
        let finish_pipe = pipe("finish");
        // 0 = spektrum (s časem), 1..16 = stupně FFT, 17 = finish
        let mut params = Vec::new();
        for i in 0..18u32 {
            let (p, dir) = if (1..=16).contains(&i) { (1u32 << ((i - 1) % 8), (i - 1) / 8) } else { (1, 0) };
            let pr = OceanParams { time: 0.0, n: N, p, dir, size: PATCH, pad: [0.0; 3] };
            let buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: 32,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            queue.write_buffer(&buf, 0, bytemuck::bytes_of(&pr));
            params.push(buf);
        }
        let spectrum_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &spectrum_pipe.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: params[0].as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: h0.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: a.as_entire_binding() },
            ],
        });
        // stupeň s: sudý čte A píše B, lichý čte B píše A -> po 16 stupních je výsledek v A
        let fft_bg = (0..16)
            .map(|s| {
                let (src, dst) = if s % 2 == 0 { (&a, &b) } else { (&b, &a) };
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &fft_pipe.get_bind_group_layout(0),
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: params[s + 1].as_entire_binding() },
                        wgpu::BindGroupEntry { binding: 1, resource: src.as_entire_binding() },
                        wgpu::BindGroupEntry { binding: 2, resource: dst.as_entire_binding() },
                    ],
                })
            })
            .collect();
        let finish_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &finish_pipe.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: params[17].as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: a.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&view) },
            ],
        });
        Ocean {
            h0,
            params,
            spectrum_pipe,
            fft_pipe,
            finish_pipe,
            spectrum_bg,
            fft_bg,
            finish_bg,
            _tex: tex,
            view,
            last_wind: (-1.0, 0.0),
        }
    }

    /// Zakóduje vývoj oceánu pro čas `time`; spektrum se přegeneruje při změně větru.
    pub fn encode(
        &mut self,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        time: f32,
        wind: f32,
        wind_dir: f32,
        ts: Option<wgpu::ComputePassTimestampWrites>,
    ) {
        if (wind - self.last_wind.0).abs() > 0.4 || (wind_dir - self.last_wind.1).abs() > 0.05 {
            let data = initial_spectrum(wind, wind_dir, 1234);
            queue.write_buffer(&self.h0, 0, bytemuck::cast_slice(&data));
            self.last_wind = (wind, wind_dir);
        }
        let pr = OceanParams { time, n: N, p: 1, dir: 0, size: PATCH, pad: [0.0; 3] };
        queue.write_buffer(&self.params[0], 0, bytemuck::bytes_of(&pr));
        let mut cp = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("ocean"), timestamp_writes: ts });
        cp.set_pipeline(&self.spectrum_pipe);
        cp.set_bind_group(0, &self.spectrum_bg, &[]);
        cp.dispatch_workgroups(N / 16, N / 16, 1);
        cp.set_pipeline(&self.fft_pipe);
        for bg in &self.fft_bg {
            cp.set_bind_group(0, bg, &[]);
            cp.dispatch_workgroups(N / 2 * N / 64, 1, 1);
        }
        cp.set_pipeline(&self.finish_pipe);
        cp.set_bind_group(0, &self.finish_bg, &[]);
        cp.dispatch_workgroups(N / 16, N / 16, 1);
    }
}

#[cfg(test)]
mod tests {
    /// Stockham radix-2 ze shaderu proti přímé DFT (stejný algoritmus na CPU).
    #[test]
    fn stockham_matches_dft() {
        let n = 16usize;
        let x: Vec<(f32, f32)> = (0..n).map(|i| ((i as f32 * 0.7).sin(), (i as f32 * 1.3).cos())).collect();
        let mut a = x.clone();
        let mut p = 1;
        while p < n {
            let mut b = vec![(0.0, 0.0); n];
            for j in 0..n / 2 {
                let k = j & (p - 1);
                let ang = std::f32::consts::PI * k as f32 / p as f32;
                let (wr, wi) = (ang.cos(), ang.sin());
                let u = a[j];
                let v = a[j + n / 2];
                let wv = (wr * v.0 - wi * v.1, wr * v.1 + wi * v.0);
                b[(j - k) * 2 + k] = (u.0 + wv.0, u.1 + wv.1);
                b[(j - k) * 2 + k + p] = (u.0 - wv.0, u.1 - wv.1);
            }
            a = b;
            p *= 2;
        }
        for m in 0..n {
            let mut s = (0.0f32, 0.0f32);
            for (i, v) in x.iter().enumerate() {
                let ang = 2.0 * std::f32::consts::PI * (m * i) as f32 / n as f32;
                s.0 += v.0 * ang.cos() - v.1 * ang.sin();
                s.1 += v.0 * ang.sin() + v.1 * ang.cos();
            }
            assert!((s.0 - a[m].0).abs() < 1e-3 && (s.1 - a[m].1).abs() < 1e-3, "bin {m}");
        }
    }
}
