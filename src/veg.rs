//! Vykreslení vegetace jako skutečné geometrie (stromy, keře, pandány, mangrovy).
//!
//! - Prototypy: pro každý druh 3 varianty tvaru (`eco::shape`), každá ve 3 úrovních detailu.
//! - Instance: transformace (otočení, měřítko, smyk podle náklonu) + barvy druhu.
//! - Každý snímek na CPU: ořez pohledovým jehlanem, volba LOD podle vzdálenosti, seznamy viditelných
//!   instancí pro hlavní průchod a pro stínovou mapu.
//! - Hlavní průchod: rasterizace do `veg_tex` (rgb = zář bez mlhy, a = vzdálenost od kamery);
//!   scene.wgsl ji složí s ray-marchovanou scénou podle vzdálenosti.
//! - Stínová mapa: ortografická z pohledu slunce přes celý ostrov, přepočet jen při pohybu slunce.

use crate::eco::shape::{self, PlantMesh, Vertex};
use crate::eco::species::FormKind;
use crate::eco::{Flora, Vegetation};
#[allow(unused_imports)]
use crate::eco::placement::PlantInstance;
use glam::{Mat4, Vec3, Vec4};

pub const VEG_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
pub const SHADOW_SIZE: u32 = 2048;
const VARIANTS: u32 = 2;
/// hranice LOD (m): do první plný detail, do druhé střední, dál siluetní
const LOD_DIST: [f32; 2] = [26.0, 95.0];

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct VegU {
    pub vp: [[f32; 4]; 4],
    pub cam: [f32; 4],
    /// hranice LOD a šířky pásem přechodu (m): x = LOD0→1, y = LOD1→2, z, w = poloviční šířky pásem
    pub lod: [f32; 4],
}

/// poloviční šířky pásem plynulého přechodu mezi LOD (m)
const LOD_BAND: [f32; 2] = [4.0, 12.0];

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ShadowU {
    /// kaskáda 0: celý ostrov (přepočet při pohybu slunce)
    pub vp0: [[f32; 4]; 4],
    /// kaskáda 1: okolí kamery ±NEAR_HALF m (ostré stíny listí zblízka)
    pub vp1: [[f32; 4]; 4],
    /// x = texel kaskády 0 (m), y = bias 0, z = 1 zapnuto, w = palmy jako geometrie
    pub p0: [f32; 4],
    /// x = texel kaskády 1 (m), y = bias 1, z = 1 zapnuto, w = rezerva
    pub p1: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct PassU {
    vp: [[f32; 4]; 4],
}

/// polovina strany blízké kaskády stínů (m)
const NEAR_HALF: f32 = 36.0;

struct Part {
    index_start: u32,
    index_count: u32,
    base_vertex: i32,
    /// listy kreslené z popisu (vertex pulling): první list a počet
    leaf_start: u32,
    leaf_count: u32,
}

/// úseků listu podle LOD (řapík + čepel) a pro stínovou mapu
const LEAF_SEGS: [u32; 3] = [5, 3, 3];
const LEAF_SEGS_SHADOW: u32 = 3;

struct Inst {
    center: Vec3,
    radius: f32,
    /// index prototypu (druh × varianta)
    proto: usize,
}

pub struct VegRenderer {
    vbuf: wgpu::Buffer,
    ibuf: wgpu::Buffer,
    /// parts[proto][lod]
    parts: Vec<[Part; 3]>,
    insts: Vec<Inst>,
    inst_buf: wgpu::Buffer,
    vis_buf: wgpu::Buffer,
    pub veg_u: wgpu::Buffer,
    pub shadow_u: wgpu::Buffer,
    /// pohled pro čtení (pole 2 vrstev: ostrov, okolí kamery)
    pub shadow_view: wgpu::TextureView,
    shadow_layers: [wgpu::TextureView; 2],
    _shadow_tex: wgpu::Texture,
    pass_u: [wgpu::Buffer; 2],
    near_center: Vec3,
    near_sun: Vec3,
    cur: ShadowU,
    pub shadow_sampler: wgpu::Sampler,
    pipe: wgpu::RenderPipeline,
    body_slot: u32,
    body_vbuf: wgpu::Buffer,
    body_ibuf: wgpu::Buffer,
    grass_pipe: wgpu::RenderPipeline,
    grass_part: Part,
    grass_far_part: Part,
    creeper_pipe: wgpu::RenderPipeline,
    creeper_part: Part,
    fern_pipe: wgpu::RenderPipeline,
    fern_part: Part,
    herb_pipe: wgpu::RenderPipeline,
    herb_part: Part,
    /// zobrazovat stébla trávy kolem kamery
    pub grass: bool,
    shadow_pipe: wgpu::RenderPipeline,
    leaf_pipes: [wgpu::RenderPipeline; 3],
    shadow_leaf_pipe: wgpu::RenderPipeline,
    /// listů v bufferu (pro statistiky)
    #[allow(dead_code)]
    leaf_total: usize,
    g2: wgpu::BindGroup,
    shadow_bg: [wgpu::BindGroup; 2],
    last_sun: Vec3,
    pub enabled: bool,
    /// měřítko vzdáleností LOD a dosahu stébel 0,45..1 (řídí ho rozpočet GPU v main.rs)
    pub lod_scale: f32,
    /// palmy se kreslí jako geometrie (scéna pak vypne SDF palmy v primárním pohledu a jejich stíny)
    pub palms_geom: bool,
    /// počty z posledního snímku: viditelné instance, trojúhelníky
    pub stats: (usize, u64),
    /// index instance pro rostlinu z Vegetation (u32::MAX = nekreslí se)
    plant_inst: Vec<u32>,
    /// výchozí transformace instance (3 sloupce + posun) – pro skácené stromy
    base_m: Vec<[[f32; 4]; 3]>,
    base_center: Vec<Vec3>,
}

impl VegRenderer {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        veg_flora: Option<(&Vegetation, &Flora)>,
        scene_layout0: &wgpu::BindGroupLayout,
        scene_layout1: &wgpu::BindGroupLayout,
        module_src: &str,
    ) -> VegRenderer {
        let t0 = std::time::Instant::now();
        // ------------------------------------------------ prototypy
        let mut verts: Vec<Vertex> = Vec::new();
        let mut idx: Vec<u32> = Vec::new();
        let mut leaf_data: Vec<shape::LeafRec> = Vec::new();
        let mut parts: Vec<[Part; 3]> = Vec::new();
        let empty_v: Vec<crate::eco::placement::PlantInstance> = Vec::new();
        let (instances, species): (&[crate::eco::placement::PlantInstance], &[crate::eco::species::Species]) = match veg_flora {
            Some((v, f)) => (&v.instances, &f.species),
            None => (&empty_v, &[]),
        };
        let forms = veg_flora.map(|(_, f)| &f.forms);
        let mut proto_of: Vec<Option<usize>> = vec![None; species.len()];
        let mut proto_meta: Vec<(f32, f32)> = Vec::new(); // výška, koruna prototypu
        let mut used = vec![false; species.len()];
        for p in instances {
            used[p.species as usize] = true;
        }
        for (si, s) in species.iter().enumerate() {
            if !used[si] || !s.form.kind.is_instance() {
                continue;
            }
            proto_of[si] = Some(parts.len());
            let h = (s.form.height_m.0 + s.form.height_m.1) * 0.5;
            let c = (s.form.crown_radius_m.0 + s.form.crown_radius_m.1) * 0.5;
            let tr = (s.form.trunk_diameter_m.0 + s.form.trunk_diameter_m.1) * 0.25;
            for v in 0..VARIANTS {
                let lods: [PlantMesh; 3] = shape::generate_lods(s, forms.unwrap(), (si as u64) << 8 | v as u64, h, c, tr);
                if v == 0 {
                    log::info!("  {:<28} {:>7} {:>6} {:>5} troj., listy {:>6} {:>5} {:>4} (skutecny pocet ~{})", s.id, lods[0].idx.len() / 3, lods[1].idx.len() / 3, lods[2].idx.len() / 3, lods[0].leaves.len(), lods[1].leaves.len(), lods[2].leaves.len(), lods[0].leaf_count_real);
                }
                let ps = lods.map(|m| {
                    let part = Part {
                        index_start: idx.len() as u32,
                        index_count: m.idx.len() as u32,
                        base_vertex: verts.len() as i32,
                        leaf_start: leaf_data.len() as u32,
                        leaf_count: m.leaves.len() as u32,
                    };
                    verts.extend_from_slice(&m.verts);
                    idx.extend_from_slice(&m.idx);
                    leaf_data.extend_from_slice(&m.leaves);
                    part
                });
                parts.push(ps);
                proto_meta.push((h, c));
            }
        }
        // trs trávy (sdílený prototyp pro všechna stébla kolem kamery)
        // blízký trs: 13 stébel, 3 segmenty; vzdálený: 6 širších stébel, 2 segmenty (stejná plocha listů)
        let tuft = shape::grass_tuft(18, 77, 0.011, 3);
        let grass_part = Part { index_start: idx.len() as u32, index_count: tuft.idx.len() as u32, base_vertex: verts.len() as i32, leaf_start: 0, leaf_count: 0 };
        verts.extend_from_slice(&tuft.verts);
        idx.extend_from_slice(&tuft.idx);
        let tuft_far = shape::grass_tuft(7, 78, 0.026, 2);
        let grass_far_part = Part { index_start: idx.len() as u32, index_count: tuft_far.idx.len() as u32, base_vertex: verts.len() as i32, leaf_start: 0, leaf_count: 0 };
        verts.extend_from_slice(&tuft_far.verts);
        idx.extend_from_slice(&tuft_far.idx);
        let fern = shape::fern_clump(33);
        let fern_part = Part { index_start: idx.len() as u32, index_count: fern.idx.len() as u32, base_vertex: verts.len() as i32, leaf_start: 0, leaf_count: 0 };
        verts.extend_from_slice(&fern.verts);
        idx.extend_from_slice(&fern.idx);
        let herb = shape::herb_rosette(44);
        let herb_part = Part { index_start: idx.len() as u32, index_count: herb.idx.len() as u32, base_vertex: verts.len() as i32, leaf_start: 0, leaf_count: 0 };
        verts.extend_from_slice(&herb.verts);
        idx.extend_from_slice(&herb.idx);
        let patch = shape::creeper_patch(91);
        let creeper_part = Part { index_start: idx.len() as u32, index_count: patch.idx.len() as u32, base_vertex: verts.len() as i32, leaf_start: 0, leaf_count: 0 };
        verts.extend_from_slice(&patch.verts);
        idx.extend_from_slice(&patch.idx);
        // ------------------------------------------------ instance
        let avg = |a: (f32, f32, f32), b: (f32, f32, f32)| [(a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5, (a.2 + b.2) * 0.5];
        let mut idata: Vec<[f32; 4]> = Vec::new();
        let mut insts = Vec::new();
        let mut has_palms = false;
        let mut plant_inst: Vec<u32> = vec![u32::MAX; instances.len()];
        for (pi, p) in instances.iter().enumerate() {
            let Some(base) = proto_of[p.species as usize] else { continue };
            plant_inst[pi] = (idata.len() / 7) as u32;
            let s = &species[p.species as usize];
            let variant = (p.seed % VARIANTS) as usize;
            let proto = base + variant;
            let (ph, pc) = proto_meta[proto];
            let sy = p.height / ph;
            let sxz = ((p.crown_radius / pc).max(0.2) * sy).sqrt();
            let rot = (p.seed >> 8) as f32 / (1u32 << 24) as f32 * std::f32::consts::TAU;
            let (sn, cs) = rot.sin_cos();
            // sloupce matice: otočení kolem Y × měřítko, pak smyk podle náklonu (x' = x + lean·y);
            // palmy mají náklon kvadratický (x' = x + lean·y²/h) – ten přidá shader, smyk je nulový
            let palm = s.form.kind == FormKind::Palm;
            let lean = if palm { [0.0, 0.0] } else { [p.lean[0] * 0.5, p.lean[1] * 0.5] };
            let c0 = Vec3::new(cs * sxz, 0.0, -sn * sxz);
            let c1 = Vec3::new(lean[0] * sy, sy, lean[1] * sy);
            let c2 = Vec3::new(sn * sxz, 0.0, cs * sxz);
            let pos = Vec3::new(p.pos[0], p.pos[1] - if palm { 0.0 } else { 0.08 }, p.pos[2]);
            idata.push([c0.x, c0.y, c0.z, pos.x]);
            idata.push([c1.x, c1.y, c1.z, pos.y]);
            idata.push([c2.x, c2.y, c2.z, pos.z]);
            let leaf = avg(s.appearance.leaf_rgb.0, s.appearance.leaf_rgb.1);
            let bark = avg(s.appearance.bark_rgb.0, s.appearance.bark_rgb.1);
            idata.push([leaf[0], leaf[1], leaf[2], s.appearance.leaf_transmittance]);
            idata.push([bark[0], bark[1], bark[2], s.appearance.leaf_gloss]);
            idata.push([p.lean[0], p.lean[1], p.height.max(0.5), if palm { 1.0 } else { 0.0 }]);
            let b = &s.appearance.bark;
            let pat = match b.pattern {
                crate::eco::species::BarkPattern::Fissured => 0.0,
                crate::eco::species::BarkPattern::Diamond => 1.0,
                crate::eco::species::BarkPattern::Smooth => 2.0,
                crate::eco::species::BarkPattern::Plated => 3.0,
                crate::eco::species::BarkPattern::Ringed => 4.0,
                crate::eco::species::BarkPattern::Scaly => 5.0,
            };
            idata.push([pat, b.scale_m.max(0.005) / sy.max(0.1), b.depth, b.lichen]);
            let r = (p.height * 0.6).max(p.crown_radius * 1.2) + 1.0 + if palm { 5.0 } else { 0.0 };
            let lc = if palm { Vec3::new(p.lean[0], 0.0, p.lean[1]) * p.height * 0.4 } else { Vec3::ZERO };
            let _ = lc;
            insts.push(Inst { center: pos + Vec3::new(0.0, p.height * 0.5, 0.0), radius: r + if palm { p.height * 0.5 } else { 0.0 }, proto });
            has_palms |= palm;
        }
        // vyhrazený slot pro tělo hráče: jednotková transformace, bez větru (režim 2), barva kůže a oblečení
        let body_slot = (idata.len() / 7) as u32;
        idata.push([1.0, 0.0, 0.0, 0.0]);
        idata.push([0.0, 1.0, 0.0, 0.0]);
        idata.push([0.0, 0.0, 1.0, 0.0]);
        idata.push([0.34, 0.2, 0.13, 0.35]); // opálená kůže (lineární RGB), průsvit
        idata.push([0.11, 0.12, 0.14, 0.1]); // tmavé šortky / tílko
        idata.push([0.0, 0.0, 1.0, 2.0]);
        idata.push([0.0, 0.05, 0.0, 0.0]);
        if leaf_data.is_empty() {
            leaf_data.push(shape::LeafRec::default());
        }
        log::info!(
            "vegetace (geometrie): {} prototypu, {} vrcholu, {} trojuhelniku, {} listu (GPU), {} instanci, {:.2} s",
            parts.len(),
            verts.len(),
            idx.len() / 3,
            leaf_data.len(),
            insts.len(),
            t0.elapsed().as_secs_f32()
        );
        let mk = |label: &str, data: &[u8], usage: wgpu::BufferUsages| {
            let b = device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: data.len().max(16) as u64, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
            queue.write_buffer(&b, 0, data);
            b
        };
        let vbuf = mk("veg vrcholy", bytemuck::cast_slice(&verts), wgpu::BufferUsages::VERTEX);
        let ibuf = mk("veg indexy", bytemuck::cast_slice(&idx), wgpu::BufferUsages::INDEX);
        let inst_buf = mk("veg instance", bytemuck::cast_slice(&idata), wgpu::BufferUsages::STORAGE);
        let leaf_buf = mk("veg listy", bytemuck::cast_slice(&leaf_data), wgpu::BufferUsages::STORAGE);
        let leaf_total = leaf_data.len();
        let base_m: Vec<[[f32; 4]; 3]> = (0..insts.len()).map(|k| [idata[k * 7], idata[k * 7 + 1], idata[k * 7 + 2]]).collect();
        let base_center: Vec<Vec3> = insts.iter().map(|i| i.center).collect();
        let vis_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("veg viditelne"),
            size: ((insts.len().max(1) * 5 + 4) * 4) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let veg_u = device.create_buffer(&wgpu::BufferDescriptor { label: Some("veg u"), size: std::mem::size_of::<VegU>() as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let shadow_u = device.create_buffer(&wgpu::BufferDescriptor { label: Some("stin u"), size: std::mem::size_of::<ShadowU>() as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let shadow_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("stinova mapa vegetace"),
            size: wgpu::Extent3d { width: SHADOW_SIZE, height: SHADOW_SIZE, depth_or_array_layers: 2 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let shadow_view = shadow_tex.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() });
        let shadow_layers = [0u32, 1].map(|l| {
            shadow_tex.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: l,
                array_layer_count: Some(1),
                ..Default::default()
            })
        });
        let pass_u = [0, 1].map(|_| device.create_buffer(&wgpu::BufferDescriptor { label: Some("stin pruchod"), size: 64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false }));
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("stin"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });

        // ------------------------------------------------ pipeline
        let vlayout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Snorm16x2, 2 => Uint32, 3 => Float32x3],
        };
        let storage = |b: u32, vis: wgpu::ShaderStages| wgpu::BindGroupLayoutEntry {
            binding: b,
            visibility: vis,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        let uniform = |b: u32, vis: wgpu::ShaderStages| wgpu::BindGroupLayoutEntry {
            binding: b,
            visibility: vis,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        let l2 = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("veg g2"),
            entries: &[storage(0, wgpu::ShaderStages::VERTEX), storage(1, wgpu::ShaderStages::VERTEX), uniform(2, wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT), storage(3, wgpu::ShaderStages::VERTEX)],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("veg"), source: wgpu::ShaderSource::Wgsl(module_src.into()) });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("veg"),
            bind_group_layouts: &[Some(scene_layout0), Some(scene_layout1), Some(&l2)],
            immediate_size: 0,
        });
        let pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("veg"),
            layout: Some(&layout),
            vertex: wgpu::VertexState { module: &module, entry_point: Some("vs_veg"), buffers: &[Some(vlayout.clone())], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_veg"),
                targets: &[Some(wgpu::ColorTargetState { format: VEG_FORMAT, blend: None, write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Greater), // reverse-Z
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let grass_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("trava"),
            layout: Some(&layout),
            vertex: wgpu::VertexState { module: &module, entry_point: Some("vs_grass"), buffers: &[Some(vlayout.clone())], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_veg"),
                targets: &[Some(wgpu::ColorTargetState { format: VEG_FORMAT, blend: None, write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Greater),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let ground_pipe = |entry: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry),
                layout: Some(&layout),
                vertex: wgpu::VertexState { module: &module, entry_point: Some(entry), buffers: &[Some(vlayout.clone())], compilation_options: Default::default() },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs_veg"),
                    targets: &[Some(wgpu::ColorTargetState { format: VEG_FORMAT, blend: None, write_mask: wgpu::ColorWrites::ALL })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Greater),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let fern_pipe = ground_pipe("vs_fern");
        let herb_pipe = ground_pipe("vs_herb");
        let creeper_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("plazivky"),
            layout: Some(&layout),
            vertex: wgpu::VertexState { module: &module, entry_point: Some("vs_creeper"), buffers: &[Some(vlayout.clone())], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_veg"),
                targets: &[Some(wgpu::ColorTargetState { format: VEG_FORMAT, blend: None, write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Greater),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        // stínový průchod: samostatný malý shader (jen poloha)
        let smod = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("veg stin"), source: wgpu::ShaderSource::Wgsl(format!("{}\n{}", include_str!("shaders/leaf.wgsl"), include_str!("shaders/veg_shadow.wgsl")).into()) });
        let ls = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("veg stin"),
            entries: &[storage(0, wgpu::ShaderStages::VERTEX), storage(1, wgpu::ShaderStages::VERTEX), uniform(2, wgpu::ShaderStages::VERTEX), storage(3, wgpu::ShaderStages::VERTEX)],
        });
        let slayout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("veg stin"), bind_group_layouts: &[Some(&ls)], immediate_size: 0 });
        let shadow_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("veg stin"),
            layout: Some(&slayout),
            vertex: wgpu::VertexState { module: &smod, entry_point: Some("vs_shadow"), buffers: &[Some(vlayout)], compilation_options: Default::default() },
            fragment: None,
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: wgpu::DepthBiasState { constant: 2, slope_scale: 2.0, clamp: 0.0 },
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let leaf_pipes = LEAF_SEGS.map(|segs| {
            let dbg = if std::env::var("TERRA_LEAF_DEBUG").is_ok() { 1.0 } else { 0.0 };
            let consts = [("LEAF_SEGS", segs as f64), ("LEAF_DEBUG", dbg)];
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("listy"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_leaf"),
                    buffers: &[],
                    compilation_options: wgpu::PipelineCompilationOptions { constants: &consts, ..Default::default() },
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs_veg"),
                    targets: &[Some(wgpu::ColorTargetState { format: VEG_FORMAT, blend: None, write_mask: wgpu::ColorWrites::ALL })],
                    compilation_options: wgpu::PipelineCompilationOptions { constants: &consts, ..Default::default() },
                }),
                primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Greater),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        });
        let sconsts = [("LEAF_SEGS", LEAF_SEGS_SHADOW as f64)];
        let shadow_leaf_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("listy stin"),
            layout: Some(&slayout),
            vertex: wgpu::VertexState { module: &smod, entry_point: Some("vs_shadow_leaf"), buffers: &[], compilation_options: wgpu::PipelineCompilationOptions { constants: &sconsts, ..Default::default() } },
            fragment: None,
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: wgpu::DepthBiasState { constant: 2, slope_scale: 2.0, clamp: 0.0 },
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let body_vbuf = device.create_buffer(&wgpu::BufferDescriptor { label: Some("telo vrcholy"), size: 60_000 * std::mem::size_of::<Vertex>() as u64, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let body_ibuf = device.create_buffer(&wgpu::BufferDescriptor { label: Some("telo indexy"), size: 180_000 * 4, usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let g2 = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("veg g2"),
            layout: &l2,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: inst_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: vis_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: veg_u.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: leaf_buf.as_entire_binding() },
            ],
        });
        let shadow_bg = [0usize, 1].map(|k| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("veg stin"),
                layout: &ls,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: inst_buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: vis_buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: pass_u[k].as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 3, resource: leaf_buf.as_entire_binding() },
                ],
            })
        });
        VegRenderer {
            vbuf,
            ibuf,
            parts,
            insts,
            inst_buf,
            plant_inst,
            base_m,
            base_center,
            vis_buf,
            veg_u,
            shadow_u,
            shadow_view,
            shadow_layers,
            _shadow_tex: shadow_tex,
            pass_u,
            near_center: Vec3::splat(1e9),
            near_sun: Vec3::ZERO,
            cur: ShadowU { vp0: Mat4::IDENTITY.to_cols_array_2d(), vp1: Mat4::IDENTITY.to_cols_array_2d(), p0: [1.0, 0.0, 0.0, 0.0], p1: [1.0, 0.0, 0.0, 0.0] },
            shadow_sampler,
            pipe,
            body_slot,
            body_vbuf,
            body_ibuf,
            grass_pipe,
            grass_part,
            grass_far_part,
            creeper_pipe,
            creeper_part,
            fern_pipe,
            fern_part,
            herb_pipe,
            herb_part,
            grass: true,
            shadow_pipe,
            leaf_pipes,
            shadow_leaf_pipe,
            leaf_total,
            g2,
            shadow_bg,
            last_sun: Vec3::ZERO,
            enabled: true,
            lod_scale: 1.0,
            palms_geom: has_palms,
            stats: (0, 0),
        }
    }

    /// Matice kamery shodná s paprsky ray marcheru včetně jitteru TAA (reverse-Z, nekonečná vzdálená rovina).
    pub fn camera_matrix(pos: Vec3, fwd: Vec3, up: Vec3, tanf: f32, aspect: f32, jitter: [f32; 2], w: u32, h: u32) -> Mat4 {
        let view = Mat4::look_to_rh(pos, fwd, up);
        let proj = Mat4::perspective_infinite_reverse_rh(2.0 * tanf.atan(), aspect, 0.05);
        // ray marcher vzorkuje pixel p ve směru ndc(p + jitter) -> posun obrazu o −jitter
        let jx = -2.0 * jitter[0] / w as f32;
        let jy = 2.0 * jitter[1] / h as f32;
        let jm = Mat4::from_cols(Vec4::X, Vec4::Y, Vec4::Z, Vec4::new(jx, jy, 0.0, 1.0));
        jm * proj * view
    }

    /// Blízká kaskáda: ortografická kolem kamery, střed zarovnaný na texely (bez blikání při pohybu).
    fn near_matrix(sun: Vec3, cam: Vec3) -> (Mat4, Vec3) {
        let up = if sun.y.abs() > 0.95 { Vec3::Z } else { Vec3::Y };
        let fwd = -sun;
        let right = fwd.cross(up).normalize();
        let up2 = right.cross(fwd);
        let texel = 2.0 * NEAR_HALF / SHADOW_SIZE as f32;
        let snap = |v: f32| (v / texel).round() * texel;
        let c = right * snap(cam.dot(right)) + up2 * snap(cam.dot(up2)) + fwd * cam.dot(fwd);
        let view = Mat4::look_to_rh(c + sun * 300.0, fwd, up);
        let proj = Mat4::orthographic_rh(-NEAR_HALF, NEAR_HALF, -NEAR_HALF, NEAR_HALF, 1.0, 700.0);
        (proj * view, c)
    }

    fn shadow_matrix(sun: Vec3, world: f32) -> Mat4 {
        let half = world * 0.5 + 8.0;
        let center = Vec3::new(0.0, 10.0, 0.0);
        let up = if sun.y.abs() > 0.95 { Vec3::Z } else { Vec3::Y };
        let view = Mat4::look_to_rh(center + sun * 800.0, -sun, up);
        let proj = Mat4::orthographic_rh(-half, half, -half, half, 1.0, 1700.0);
        proj * view
    }

    /// Připraví seznamy viditelných instancí a zakóduje stínový a hlavní průchod.
    #[allow(clippy::too_many_arguments)]
    pub fn encode(
        &mut self,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        vp: Mat4,
        cam: Vec3,
        sun: Vec3,
        world_size: f32,
        color: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        g0: &wgpu::BindGroup,
        g1_veg: &wgpu::BindGroup,
        timestamps: Option<wgpu::RenderPassTimestampWrites>,
        body: Option<&PlantMesh>,
    ) {
        // tělo hráče: nahrát síť (do kapacity bufferu)
        let mut body_idx = 0u32;
        if let Some(b) = body {
            if b.verts.len() <= 60_000 && b.idx.len() <= 180_000 && !b.idx.is_empty() {
                queue.write_buffer(&self.body_vbuf, 0, bytemuck::cast_slice(&b.verts));
                queue.write_buffer(&self.body_ibuf, 0, bytemuck::cast_slice(&b.idx));
                body_idx = b.idx.len() as u32;
            }
        }
        // ořez: roviny jehlanu z matice (Gribb-Hartmann), reverse-Z -> blízká rovina je řádek 3 − řádek 2
        let m = vp.transpose();
        let rows = [m.x_axis, m.y_axis, m.z_axis, m.w_axis];
        let planes = [rows[3] + rows[0], rows[3] - rows[0], rows[3] + rows[1], rows[3] - rows[1], rows[3] - rows[2]];
        let np = self.parts.len();
        let mut lists: Vec<Vec<u32>> = vec![Vec::new(); np * 3];
        let mut shadow_lists: Vec<Vec<u32>> = vec![Vec::new(); np];
        let mut near_lists: Vec<Vec<u32>> = vec![Vec::new(); np];
        let sun_up = sun.y > 0.02;
        let redo_shadow = self.enabled && sun_up && (sun - self.last_sun).length() > 0.0015;
        let (nvp, ncenter) = Self::near_matrix(sun, cam);
        let redo_near = sun_up && (body.is_some() || (self.enabled && ((ncenter - self.near_center).length() > 0.75 || (sun - self.near_sun).length() > 0.0008)));
        for (i, it) in self.insts.iter().enumerate() {
            if redo_shadow {
                shadow_lists[it.proto].push(i as u32);
            }
            if redo_near {
                let dxz = Vec3::new(it.center.x - cam.x, 0.0, it.center.z - cam.z).length();
                if dxz < NEAR_HALF * 1.5 + it.radius {
                    near_lists[it.proto].push(i as u32);
                }
            }
            if !self.enabled {
                continue;
            }
            let c = it.center.extend(1.0);
            if planes.iter().any(|p| {
                let l = Vec3::new(p.x, p.y, p.z).length();
                p.dot(c) / l < -it.radius
            }) {
                continue;
            }
            // vzdálenost středu instance (stejný vzorec počítá shader pro prolnutí)
            let d = (it.center - cam).length();
            let (d0, d1) = (LOD_DIST[0] * self.lod_scale, LOD_DIST[1] * self.lod_scale);
            let (b0, b1) = (LOD_BAND[0] * self.lod_scale, LOD_BAND[1] * self.lod_scale);
            // v pásmu přechodu se instance kreslí v obou sousedních LOD (horní 2 bity = LOD)
            if d < d0 + b0 {
                lists[it.proto * 3].push(i as u32);
            }
            if d > d0 - b0 && d < d1 + b1 {
                lists[it.proto * 3 + 1].push(i as u32 | 1 << 30);
            }
            if d > d1 - b1 {
                lists[it.proto * 3 + 2].push(i as u32 | 2 << 30);
            }
        }
        // jeden buffer: hlavní seznamy, stínové (ostrov), stínové (okolí kamery)
        let mut vis: Vec<u32> = Vec::with_capacity(self.insts.len() * 5);
        let mut ranges: Vec<(usize, usize, u32, u32)> = Vec::new(); // (proto, lod, start, count)
        for p in 0..np {
            for l in 0..3 {
                let li = &lists[p * 3 + l];
                if !li.is_empty() {
                    ranges.push((p, l, vis.len() as u32, li.len() as u32));
                    vis.extend_from_slice(li);
                }
            }
        }
        let mut sranges: [Vec<(usize, u32, u32)>; 2] = [Vec::new(), Vec::new()];
        for (k, lists) in [&shadow_lists, &near_lists].into_iter().enumerate() {
            for (p, li) in lists.iter().enumerate() {
                if !li.is_empty() {
                    sranges[k].push((p, vis.len() as u32, li.len() as u32));
                    vis.extend_from_slice(li);
                }
            }
        }
        let body_vis = vis.len() as u32;
        vis.push(self.body_slot);
        queue.write_buffer(&self.vis_buf, 0, bytemuck::cast_slice(&vis));
        queue.write_buffer(
            &self.veg_u,
            0,
            bytemuck::bytes_of(&VegU {
                vp: vp.to_cols_array_2d(),
                cam: [cam.x, cam.y, cam.z, self.lod_scale],
                lod: [LOD_DIST[0] * self.lod_scale, LOD_DIST[1] * self.lod_scale, LOD_BAND[0] * self.lod_scale, LOD_BAND[1] * self.lod_scale],
            }),
        );
        let palms = if self.palms_geom && self.enabled { 1.0 } else { 0.0 };
        if !sun_up {
            self.cur.p0 = [1.0, 0.0, 0.0, palms];
            self.cur.p1 = [1.0, 0.0, 0.0, 0.0];
            self.last_sun = Vec3::ZERO;
            self.near_center = Vec3::splat(1e9);
        }
        self.cur.p0[3] = palms;
        // kaskáda 0 (ostrov) – jen když se slunce posunulo; siluetní LOD se stejnou listovou plochou
        // kaskáda 1 (okolí kamery) – při posunu kamery o > 0,75 m; střední LOD
        for k in 0..2 {
            let redo = if k == 0 { redo_shadow } else { redo_near };
            if !redo {
                continue;
            }
            let svp = if k == 0 { Self::shadow_matrix(sun, world_size) } else { nvp };
            queue.write_buffer(&self.pass_u[k], 0, bytemuck::bytes_of(&PassU { vp: svp.to_cols_array_2d() }));
            if k == 0 {
                self.cur.vp0 = svp.to_cols_array_2d();
                self.cur.p0 = [(world_size + 16.0) / SHADOW_SIZE as f32, 0.00025, 1.0, palms];
                self.last_sun = sun;
            } else {
                self.cur.vp1 = svp.to_cols_array_2d();
                self.cur.p1 = [2.0 * NEAR_HALF / SHADOW_SIZE as f32, 0.0002, 1.0, 0.0];
                self.near_center = ncenter;
                self.near_sun = sun;
            }
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("veg stin"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_layers[k],
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            rp.set_pipeline(&self.shadow_pipe);
            rp.set_bind_group(0, &self.shadow_bg[k], &[]);
            rp.set_vertex_buffer(0, self.vbuf.slice(..));
            rp.set_index_buffer(self.ibuf.slice(..), wgpu::IndexFormat::Uint32);
            let lod = if k == 0 { 2 } else { 1 };
            for (p, start, count) in &sranges[k] {
                let part = &self.parts[*p][lod];
                rp.draw_indexed(part.index_start..part.index_start + part.index_count, part.base_vertex, *start..*start + *count);
            }
            rp.set_pipeline(&self.shadow_leaf_pipe);
            let per = 12 * LEAF_SEGS_SHADOW;
            for (p, start, count) in &sranges[k] {
                let part = &self.parts[*p][lod];
                if part.leaf_count > 0 {
                    rp.draw(part.leaf_start * per..(part.leaf_start + part.leaf_count) * per, *start..*start + *count);
                }
            }
            if k == 1 && body_idx > 0 {
                rp.set_vertex_buffer(0, self.body_vbuf.slice(..));
                rp.set_index_buffer(self.body_ibuf.slice(..), wgpu::IndexFormat::Uint32);
                rp.draw_indexed(0..body_idx, 0, body_vis..body_vis + 1);
            }
        }
        queue.write_buffer(&self.shadow_u, 0, bytemuck::bytes_of(&self.cur));
        // hlavní průchod
        let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("veg"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: color,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.0, g: 0.0, b: 0.0, a: 60000.0 }), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: depth,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }),
                stencil_ops: None,
            }),
            timestamp_writes: timestamps,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        let mut tris = 0u64;
        let mut n = 0usize;
        if !ranges.is_empty() {
            rp.set_pipeline(&self.pipe);
            rp.set_bind_group(0, g0, &[]);
            rp.set_bind_group(1, g1_veg, &[]);
            rp.set_bind_group(2, &self.g2, &[]);
            rp.set_vertex_buffer(0, self.vbuf.slice(..));
            rp.set_index_buffer(self.ibuf.slice(..), wgpu::IndexFormat::Uint32);
            for (p, l, start, count) in &ranges {
                let part = &self.parts[*p][*l];
                rp.draw_indexed(part.index_start..part.index_start + part.index_count, part.base_vertex, *start..*start + *count);
                tris += part.index_count as u64 / 3 * *count as u64;
                n += *count as usize;
            }
            // listy z popisu, po úrovních detailu (jedna pipeline na počet úseků listu)
            for lod in 0..3 {
                rp.set_pipeline(&self.leaf_pipes[lod]);
                let per = 12 * LEAF_SEGS[lod];
                for (p, l, start, count) in &ranges {
                    let part = &self.parts[*p][*l];
                    if *l != lod || part.leaf_count == 0 {
                        continue;
                    }
                    rp.draw(part.leaf_start * per..(part.leaf_start + part.leaf_count) * per, *start..*start + *count);
                    tris += (part.leaf_count * per / 3) as u64 * *count as u64;
                }
            }
        }
        // tělo hráče
        if body_idx > 0 {
            rp.set_pipeline(&self.pipe);
            rp.set_bind_group(0, g0, &[]);
            rp.set_bind_group(1, g1_veg, &[]);
            rp.set_bind_group(2, &self.g2, &[]);
            rp.set_vertex_buffer(0, self.body_vbuf.slice(..));
            rp.set_index_buffer(self.body_ibuf.slice(..), wgpu::IndexFormat::Uint32);
            rp.draw_indexed(0..body_idx, 0, body_vis..body_vis + 1);
        }
        // stébla trávy kolem kamery
        if self.grass && self.enabled {
            const NN: u32 = 128;
            const FN: u32 = 144;
            rp.set_pipeline(&self.grass_pipe);
            rp.set_bind_group(0, g0, &[]);
            rp.set_bind_group(1, g1_veg, &[]);
            rp.set_bind_group(2, &self.g2, &[]);
            rp.set_vertex_buffer(0, self.vbuf.slice(..));
            rp.set_index_buffer(self.ibuf.slice(..), wgpu::IndexFormat::Uint32);
            let gp = &self.grass_part;
            rp.draw_indexed(gp.index_start..gp.index_start + gp.index_count, gp.base_vertex, 0..NN * NN);
            let gf = &self.grass_far_part;
            rp.draw_indexed(gf.index_start..gf.index_start + gf.index_count, gf.base_vertex, NN * NN..NN * NN + FN * FN);
            // plazivky na písku kolem kamery (do ~25 m)
            const CN: u32 = 96;
            rp.set_pipeline(&self.creeper_pipe);
            let cp = &self.creeper_part;
            rp.draw_indexed(cp.index_start..cp.index_start + cp.index_count, cp.base_vertex, 0..CN * CN);
            // kapradiny (do ~29 m) a byliny (do ~18 m) z druhé mapy pokryvu
            rp.set_pipeline(&self.fern_pipe);
            let fp = &self.fern_part;
            rp.draw_indexed(fp.index_start..fp.index_start + fp.index_count, fp.base_vertex, 0..64 * 64);
            rp.set_pipeline(&self.herb_pipe);
            let hp = &self.herb_part;
            rp.draw_indexed(hp.index_start..hp.index_start + hp.index_count, hp.base_vertex, 0..80 * 80);
        }
        self.stats = (n, tris);
        let _ = &self.inst_buf;
    }

    /// Natočí instanci rostliny (kácení): otočení `rot` kolem bodu `pivot` (pata kmene).
    pub fn set_plant_rotation(&mut self, queue: &wgpu::Queue, plant: usize, rot: glam::Quat, pivot: Vec3) {
        let Some(&k) = self.plant_inst.get(plant) else { return };
        if k == u32::MAX {
            return;
        }
        let k = k as usize;
        let m = self.base_m[k];
        let col = |c: [f32; 4]| rot * Vec3::new(c[0], c[1], c[2]);
        let t = Vec3::new(m[0][3], m[1][3], m[2][3]);
        let nt = pivot + rot * (t - pivot);
        let (c0, c1, c2) = (col(m[0]), col(m[1]), col(m[2]));
        let data: [[f32; 4]; 3] = [[c0.x, c0.y, c0.z, nt.x], [c1.x, c1.y, c1.z, nt.y], [c2.x, c2.y, c2.z, nt.z]];
        queue.write_buffer(&self.inst_buf, (k * 7 * 16) as u64, bytemuck::cast_slice(&data));
        self.insts[k].center = pivot + rot * (self.base_center[k] - pivot);
        // stín ostrovní kaskády přepočítat
        self.last_sun = Vec3::ZERO;
    }
}
