//! Pečená krajka pěny (jednou při startu na GPU, `shaders/foam_bake.wgsl`).
//!
//! Postup převzat z projektu Swash (github.com/Zicore/swash, `src/render/foam/foamTextures.ts`,
//! Zicore, licence MIT): disky různých velikostí se nejdřív poskládají jako bubliny (relaxace),
//! z nich se vykreslí síť otvorů a pole se převede na gaussovské pořadí G (průměr 0, odchylka 1).
//! Ve scéně se pak tloušťka pěny T = střední(D) − rozptyl(D)·G porovná s nulou: „práh“ tak znamená
//! podíl plochy a pěna se trhá na krajku s otvory přirozených velikostí (5–38 cm).
//! Výstup: RGBA16F s mipmapami, x = G, yz = gradient G na metr, w = G² (pro rozptyl uvnitř pixelu).

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FoamBake {
    grid: u32,
    size: u32,
    salt: u32,
    tile: f32,
    r_min: f32,
    r_max: f32,
    r_pow: f32,
    keep: f32,
    contact: f32,
    attract: f32,
    reach: f32,
    roam: f32,
    cluster: f32,
    cluster_freq: f32,
    smoothing: f32,
    solid_only: f32,
}

/// Velikost dlaždice krajky v metrech (shodně s `FOAM_LACE_TILE` ve scene.wgsl).
pub const LACE_TILE: f32 = 6.4;
const BINS: u64 = 4096;

pub struct FoamTex {
    _lace: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub sampler: wgpu::Sampler,
}

pub fn bake(device: &wgpu::Device, queue: &wgpu::Queue, size: u32) -> FoamTex {
    let t0 = std::time::Instant::now();
    let p = FoamBake {
        grid: 48,
        size,
        salt: 3,
        tile: LACE_TILE,
        r_min: 0.20,
        r_max: 1.45,
        r_pow: 2.2,
        keep: 1.0,
        contact: 0.97,
        attract: 0.1,
        reach: 0.3,
        roam: 1.2,
        cluster: 0.4,
        cluster_freq: 8.0,
        smoothing: 12.0,
        solid_only: 0.0,
    };
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("pena krajka"), source: wgpu::ShaderSource::Wgsl(include_str!("shaders/foam_bake.wgsl").into()) });
    let pipe = |e: &str| device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: Some(e), layout: None, module: &module, entry_point: Some(e), compilation_options: Default::default(), cache: None });
    let ubuf = device.create_buffer(&wgpu::BufferDescriptor { label: Some("pena u"), size: std::mem::size_of::<FoamBake>() as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
    queue.write_buffer(&ubuf, 0, bytemuck::bytes_of(&p));
    let g = p.grid as u64;
    let sbuf = |label: &str, bytes: u64| device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: bytes, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
    let discs = [sbuf("disky a", g * g * 16), sbuf("disky b", g * g * 16)];
    let bins = sbuf("pena biny", BINS * 4);
    let cdf = sbuf("pena cdf", (BINS + 1) * 4);
    let levels = 32 - size.leading_zeros();
    let tex = |label: &str, fmt: wgpu::TextureFormat, mips: u32| {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
            mip_level_count: mips,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: fmt,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::STORAGE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
    };
    let raw = tex("krajka surova", wgpu::TextureFormat::Rgba32Float, 1);
    let ranked = tex("krajka poradi", wgpu::TextureFormat::Rgba32Float, 1);
    let lace = tex("krajka pena", wgpu::TextureFormat::Rgba16Float, levels);
    let rawv = raw.create_view(&Default::default());
    let rankedv = ranked.create_view(&Default::default());
    let level = |i: u32| lace.create_view(&wgpu::TextureViewDescriptor { base_mip_level: i, mip_level_count: Some(1), ..Default::default() });

    // pomocník: skupina z automatického rozložení (jen vazby, které vstupní bod používá)
    let run = |enc: &mut wgpu::CommandEncoder, pl: &wgpu::ComputePipeline, entries: &[(u32, wgpu::BindingResource)], n: u32, wg: u32| {
        let e: Vec<wgpu::BindGroupEntry> = entries.iter().map(|(b, r)| wgpu::BindGroupEntry { binding: *b, resource: r.clone() }).collect();
        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &pl.get_bind_group_layout(0), entries: &e });
        let mut cp = enc.begin_compute_pass(&Default::default());
        cp.set_pipeline(pl);
        cp.set_bind_group(0, &bg, &[]);
        let k = n.div_ceil(wg);
        cp.dispatch_workgroups(k, k, 1);
    };
    let u = || wgpu::BindingResource::Buffer(ubuf.as_entire_buffer_binding());
    fn b(x: &wgpu::Buffer) -> wgpu::BindingResource<'_> {
        wgpu::BindingResource::Buffer(x.as_entire_buffer_binding())
    }
    fn tv(v: &wgpu::TextureView) -> wgpu::BindingResource<'_> {
        wgpu::BindingResource::TextureView(v)
    }

    // jedno odeslání na fázi: pomalý (softwarový) GPU pak nepracuje dlouho na jediném příkazu
    let submit = |f: &dyn Fn(&mut wgpu::CommandEncoder)| {
        let mut enc = device.create_command_encoder(&Default::default());
        f(&mut enc);
        queue.submit([enc.finish()]);
    };
    let (seed, relax, raster, hist, cumul, rank, finish, mip) =
        (pipe("seed"), pipe("relax"), pipe("raster_lace"), pipe("histogram"), pipe("cumulate"), pipe("rank_lace"), pipe("finish_lace"), pipe("mip"));
    submit(&|enc| {
        run(enc, &seed, &[(0, u()), (2, b(&discs[0]))], p.grid, 8);
        for i in 0..60 {
            let (a, o) = (i % 2, 1 - i % 2);
            run(enc, &relax, &[(0, u()), (1, b(&discs[a])), (2, b(&discs[o]))], p.grid, 8);
        }
    });
    // po 60 krocích (sudý počet) jsou disky zpět v bufferu 0
    submit(&|enc| run(enc, &raster, &[(0, u()), (1, b(&discs[0])), (4, tv(&rawv))], size, 8));
    submit(&|enc| {
        enc.clear_buffer(&bins, 0, None);
        run(enc, &hist, &[(0, u()), (3, tv(&rawv)), (5, b(&bins))], size, 8);
        run(enc, &cumul, &[(5, b(&bins)), (6, b(&cdf))], 1, 1);
    });
    submit(&|enc| run(enc, &rank, &[(0, u()), (3, tv(&rawv)), (4, tv(&rankedv)), (7, b(&cdf))], size, 8));
    submit(&|enc| {
        let l0 = level(0);
        run(enc, &finish, &[(0, u()), (3, tv(&rankedv)), (8, tv(&l0))], size, 8);
        for i in 1..levels {
            let src = level(i - 1);
            let dst = level(i);
            run(enc, &mip, &[(8, tv(&dst)), (9, tv(&src))], (size >> i).max(1), 8);
        }
    });
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    log::info!("pena: krajka {size}² upecena za {:.2} s", t0.elapsed().as_secs_f32());
    let view = lace.create_view(&Default::default());
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("pena"),
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::Repeat,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        anisotropy_clamp: 8,
        ..Default::default()
    });
    FoamTex { _lace: lace, view, sampler }
}
