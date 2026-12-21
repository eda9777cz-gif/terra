use super::*;
use super::species::FormKind;
use crate::gen::Terrain;
use std::sync::OnceLock;

fn flora() -> &'static Flora {
    static F: OnceLock<Flora> = OnceLock::new();
    F.get_or_init(|| Flora::load_default().expect("nacteni data/flora"))
}

fn terrain() -> &'static Terrain {
    static T: OnceLock<Terrain> = OnceLock::new();
    // stejný ostrov jako ve hře (seed 7), jen hrubší mřížka kvůli rychlosti testu
    T.get_or_init(|| Terrain::generate(7, 1024.0, 1024))
}

fn veg() -> &'static Vegetation {
    static V: OnceLock<Vegetation> = OnceLock::new();
    V.get_or_init(|| place_vegetation(terrain(), flora(), 7))
}

#[test]
fn nacte_vsechny_soubory() {
    let f = flora();
    assert!(f.species.len() >= 30 && f.species.len() <= 60, "pocet druhu {}", f.species.len());
    assert!(f.species.iter().filter(|s| s.key_species).count() >= 15);
    assert_eq!(f.zones.len(), 8);
    assert!(f.get("cocos_nucifera").is_some());
    // každá forma z dat má generátor ve forms.ron (struktura FormsFile pokrývá všechny formy)
    for s in &f.species {
        let _ = s.form.kind.key();
    }
}

#[test]
fn validace_projde() {
    let errs = flora().validate();
    assert!(errs.is_empty(), "chyby validace:\n{}", errs.join("\n"));
}

#[test]
fn validace_odhali_chyby() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("data/flora");
    let mut f = Flora::load_dir(&dir).unwrap();
    f.species[0].distribution.zones.push("neexistujici".into());
    f.species[1].habitat.salt_spray = 2.0;
    f.species[2].form.height_m = (10.0, 5.0);
    let errs = f.validate();
    assert!(errs.len() >= 3, "{errs:?}");
}

#[test]
fn vyziva_je_konzistentni() {
    let coco = flora().get("cocos_nucifera").unwrap();
    let meat = coco.gameplay.nutrition.iter().find(|n| n.part.contains("dužina")).unwrap();
    assert!((meat.energy_kcal - 354.0).abs() < 0.5);
    assert!(!meat.odhad);
    let water = coco.gameplay.nutrition.iter().find(|n| n.part.contains("voda")).unwrap();
    assert!(water.water_g > 90.0 && water.potassium_mg.unwrap() > 200.0);
    // jedovaté druhy mají toxicitu a nejsou jedlé
    let m = flora().get("hippomane_mancinella").unwrap();
    assert!(m.gameplay.nutrition.iter().all(|n| n.prep == Prep::Inedible && n.toxicity > 0.9));
}

#[test]
fn rozmisteni_je_deterministicke() {
    let a = veg();
    let b = place_vegetation(terrain(), flora(), 7);
    assert_eq!(a.instances.len(), b.instances.len());
    for (x, y) in a.instances.iter().zip(&b.instances) {
        assert_eq!(x.species, y.species);
        assert_eq!(x.pos, y.pos);
        assert_eq!(x.height, y.height);
    }
    let c = place_vegetation(terrain(), flora(), 8);
    let same = a.instances.len() == c.instances.len() && a.instances.iter().zip(&c.instances).all(|(x, y)| x.pos == y.pos);
    assert!(!same, "jiny seed musi dat jine rozmisteni");
}

#[test]
fn rozpocet_instanci() {
    let v = veg();
    assert!(v.instances.len() <= flora().biome.instance_cap);
    assert!(v.instances.len() > 200, "malo instanci: {}", v.instances.len());
    // trávy a plazivky nejsou instance
    for p in &v.instances {
        assert!(flora().species[p.species as usize].form.kind.is_instance());
    }
}

#[test]
fn kokosove_palmy_v_pobrezni_zone() {
    let f = flora();
    let v = veg();
    let ci = f.index_of("cocos_nucifera").unwrap() as u16;
    let palms: Vec<_> = v.instances.iter().filter(|p| p.species == ci).collect();
    assert!(palms.len() >= 60, "malo kokosovniku: {}", palms.len());
    let coastal = [f.zone_index("pobrezni_les").unwrap(), f.zone_index("kerovy_pas").unwrap()];
    for p in &palms {
        assert!(coastal.contains(&(p.zone as usize)), "kokosovnik v zone {}", f.zones[p.zone as usize].id);
        let s = v.site.site(p.pos[0], p.pos[2]);
        assert!(s.h > 0.3 && s.tide_dist > 0.0, "kokosovnik mimo souš: {s:?}");
    }
    // a renderer je dostane jako Palm
    assert_eq!(v.palms(f).len(), palms.len());
}

#[test]
fn mangrovy_jen_v_melke_chranene_vode() {
    let f = flora();
    let v = veg();
    let mut n = 0;
    for p in &v.instances {
        let s = &f.species[p.species as usize];
        if s.form.kind != FormKind::Mangrove {
            continue;
        }
        n += 1;
        let st = v.site.site(p.pos[0], p.pos[2]);
        assert!(st.h > -1.6 && st.h < 1.6, "mangrove {} ve vysce {}", s.id, st.h);
        assert!(st.exposure < 0.55, "mangrove {} na exponovanem pobrezi ({})", s.id, st.exposure);
        assert!(st.tide_dist < 12.0, "mangrove {} daleko od vody ({} m)", s.id, st.tide_dist);
    }
    assert!(n > 0, "na ostrove nejsou zadne mangrovy");
}

#[test]
fn morske_travy_jen_pod_vodou() {
    let f = flora();
    let v = veg();
    let ti = f.index_of("thalassia_hemprichii").unwrap() as u16;
    let field = v.fields.iter().find(|d| d.species == ti).unwrap();
    let org = -terrain().size * 0.5;
    let mut covered = 0;
    for (i, &c) in field.cover.iter().enumerate() {
        if c == 0 {
            continue;
        }
        covered += 1;
        let x = org + ((i % v.field_n) as f32 + 0.5) * v.field_res;
        let z = org + ((i / v.field_n) as f32 + 0.5) * v.field_res;
        assert!(terrain().height_at(x, z) < 0.3, "morska trava na sousi");
    }
    assert!(covered > 100);
}

fn out_dir() -> std::path::PathBuf {
    let d = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/anatomy");
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn rez_kmenem_palmy_a_stromu_do_png() {
    let f = flora();
    let coco = f.get("cocos_nucifera").unwrap();
    let r = 0.17;
    // gradient hustoty: obvod hustší než střed (Rich 1987, FAO)
    let core = anatomy::stem(&coco.anatomy.stem, [0.01, 1.0, 0.0], r, 0.1, 40.0, 1);
    let rim = anatomy::stem(&coco.anatomy.stem, [r - 0.025, 1.0, 0.0], r, 0.1, 40.0, 1);
    assert!(rim.density > core.density * 2.0, "{} vs {}", rim.density, core.density);
    // podíl cévních svazků roste k obvodu
    let frac = |r0: f32, r1: f32| {
        let mut b = 0;
        let mut t = 0;
        for i in 0..4000 {
            let a = i as f32 * 2.399;
            let rr = r0 + (r1 - r0) * ((i * 7919) % 4000) as f32 / 4000.0;
            let m = anatomy::stem(&coco.anatomy.stem, [rr * a.cos(), 1.0, rr * a.sin()], r, 0.1, 40.0, 1);
            t += 1;
            if m.tissue == anatomy::Tissue::Bundle {
                b += 1;
            }
        }
        b as f32 / t as f32
    };
    assert!(frac(0.12, 0.15) > frac(0.0, 0.05) * 1.5);
    anatomy::stem_section_image(&coco.anatomy.stem, r, 40.0, 1, 384).save(out_dir().join("rez_kokosovnik.png")).unwrap();

    for id in ["calophyllum_inophyllum", "terminalia_catappa", "casuarina_equisetifolia", "cordia_subcordata", "pandanus_tectorius"] {
        let s = f.get(id).unwrap();
        let img = anatomy::stem_section_image(&s.anatomy.stem, 0.16, 60.0, 3, 384);
        img.save(out_dir().join(format!("rez_{id}.png"))).unwrap();
    }
    // u stromu: jádro tmavší než běl a kůra na obvodu
    let cal = f.get("calophyllum_inophyllum").unwrap();
    let heart = anatomy::stem(&cal.anatomy.stem, [0.03, 1.0, 0.01], 0.16, 0.1, 60.0, 3);
    let bark = anatomy::stem(&cal.anatomy.stem, [0.1595, 1.0, 0.0], 0.16, 0.1, 60.0, 3);
    assert_eq!(heart.tissue, anatomy::Tissue::Heartwood);
    assert_eq!(bark.tissue, anatomy::Tissue::OuterBark);
}

#[test]
fn rez_kokosem_do_png() {
    let coco = flora().get("cocos_nucifera").unwrap();
    let fr = coco.anatomy.fruit.as_ref().unwrap();
    // od povrchu dovnitř: vlákno -> skořápka -> dužina -> voda
    let a = fr.diameter_m * 0.5;
    let at = |r: f32| anatomy::fruit(fr, [r, 0.0, 0.0], 1.0, 1).tissue;
    assert_eq!(at(a - 0.01), anatomy::Tissue::FruitLayer(1));
    assert_eq!(at(0.0), anatomy::Tissue::Liquid);
    let mut seen_shell = false;
    let mut seen_meat = false;
    for i in 0..400 {
        let r = a * i as f32 / 400.0;
        match at(r) {
            anatomy::Tissue::FruitLayer(2) => seen_shell = true,
            anatomy::Tissue::FruitLayer(4) => seen_meat = true,
            _ => {}
        }
    }
    assert!(seen_shell && seen_meat);
    anatomy::fruit_section_image(fr, 1.0, 1, 384).save(out_dir().join("rez_kokos.png")).unwrap();
    anatomy::fruit_section_image(fr, 0.3, 1, 384).save(out_dir().join("rez_kokos_mlady.png")).unwrap();
}

#[test]
fn wgsl_anatomie_je_validni() {
    let src = include_str!("../shaders/anatomy.wgsl");
    let module = naga::front::wgsl::parse_str(src).expect("parse anatomy.wgsl");
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .expect("validace anatomy.wgsl");
}

#[test]
#[ignore]
fn diagnostika_poli() {
    let v = veg();
    let s = &v.site;
    let pct = |name: &str, vals: &mut Vec<f32>| {
        vals.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let q = |p: f32| vals[((vals.len() - 1) as f32 * p) as usize];
        println!("{name:<12} p5 {:>7.2} p25 {:>7.2} p50 {:>7.2} p75 {:>7.2} p95 {:>7.2}", q(0.05), q(0.25), q(0.5), q(0.75), q(0.95));
    };
    let land: Vec<usize> = (0..s.h.len()).filter(|&i| s.h[i] > 0.0).collect();
    let shallow: Vec<usize> = (0..s.h.len()).filter(|&i| s.h[i] <= 0.0 && s.h[i] > -1.5).collect();
    println!("souš {} buněk, mělčina {} buněk", land.len(), shallow.len());
    for (name, f) in [("h", &s.h), ("tide", &s.tide_dist), ("exposure", &s.exposure), ("spray", &s.spray), ("salinity", &s.salinity), ("moisture", &s.moisture), ("nutrients", &s.nutrients), ("slope", &s.slope), ("rock", &s.rock)] {
        pct(&format!("L {name}"), &mut land.iter().map(|&i| f[i]).collect());
    }
    for (name, f) in [("h", &s.h), ("tide", &s.tide_dist), ("exposure", &s.exposure)] {
        pct(&format!("W {name}"), &mut shallow.iter().map(|&i| f[i]).collect());
    }
    let f = flora();
    for z in &f.zones {
        let mut c = 0;
        for &i in land.iter().chain(shallow.iter()) {
            let n = s.n;
            let x = -s.size * 0.5 + ((i % n) as f32 + 0.5) * 2.0;
            let zz = -s.size * 0.5 + ((i / n) as f32 + 0.5) * 2.0;
            if placement::zone_membership(z, &s.site(x, zz)) > 0.5 { c += 1; }
        }
        println!("zona {:<14} {:>7} buněk > 0.5", z.id, c);
    }
}

#[test]
#[ignore]
fn diagnostika_pokryvu() {
    let v = veg();
    let g = v.ground_map(flora());
    for c in 0..4 {
        let n = g.iter().filter(|p| p[c] > 76).count();
        let m: f32 = g.iter().map(|p| p[c] as f32).sum::<f32>() / g.len() as f32;
        println!("kanal {c}: {:.1} % nad 0.3, prumer {:.1}", 100.0 * n as f32 / g.len() as f32, m);
    }
}

#[test]
fn geometrie_rostlin_rozpocet() {
    let f = flora();
    let mut total = [0usize; 3];
    let t0 = std::time::Instant::now();
    for s in &f.species {
        if !s.form.kind.is_instance() {
            continue;
        }
        let h = (s.form.height_m.0 + s.form.height_m.1) * 0.5;
        let c = (s.form.crown_radius_m.0 + s.form.crown_radius_m.1) * 0.5;
        let tr = (s.form.trunk_diameter_m.0 + s.form.trunk_diameter_m.1) * 0.25;
        let t1 = std::time::Instant::now();
        let lods = shape::generate_lods(s, &f.forms, 1, h, c, tr);
        let tris: Vec<usize> = lods.iter().map(|m| m.idx.len() / 3).collect();
        println!("{:<28} {:>7} {:>7} {:>6} troj.  {:>6.1} ms", s.id, tris[0], tris[1], tris[2], t1.elapsed().as_secs_f32() * 1000.0);
        for k in 0..3 {
            total[k] += tris[k];
            assert!(tris[k] > 0, "{} LOD {k} je prazdny", s.id);
            assert!(lods[k].verts.iter().all(|v| v.pos.iter().all(|x| x.is_finite())), "{}: NaN ve vrcholech", s.id);
            assert_eq!(std::mem::size_of::<shape::Vertex>(), 32);
        }
        assert!(tris[0] >= tris[1] && tris[1] >= tris[2], "{}: LOD neubývá {:?}", s.id, tris);
    }
    println!("celkem prototypu: {:?} trojuhelniku, {:.2} s", total, t0.elapsed().as_secs_f32());
    assert!(t0.elapsed().as_secs_f32() < 20.0);
}

#[test]
#[ignore]
fn vypis_palmy() {
    let f = flora();
    let v = place_vegetation(&Terrain::generate(7, 1024.0, 2048), f, 7);
    for p in v.palms(f).iter().take(5) {
        println!("palma {:?} h {} lean {:?}", p.base, p.height, p.lean);
    }
}

#[test]
fn wgsl_vegetace_je_validni() {
    let src = format!("{}\n{}\n{}\n{}", include_str!("../shaders/common.wgsl"), include_str!("../shaders/scene.wgsl"), include_str!("../shaders/leaf.wgsl"), include_str!("../shaders/veg.wgsl"));
    let module = match naga::front::wgsl::parse_str(&src) {
        Ok(m) => m,
        Err(e) => panic!("{}", e.emit_to_string(&src)),
    };
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .expect("validace veg.wgsl");
    let sh = &format!("{}\n{}", include_str!("../shaders/leaf.wgsl"), include_str!("../shaders/veg_shadow.wgsl"));
    let m2 = naga::front::wgsl::parse_str(sh).expect("veg_shadow.wgsl");
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all()).validate(&m2).expect("validace veg_shadow");
}

/// Náhled kostry ze simulace růstu (bokorys a půdorys) do target/growth/*.png.
#[test]
#[ignore]
fn rust_stromu_nahled() {
    use super::growth;
    let f = flora();
    let d = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/growth");
    std::fs::create_dir_all(&d).unwrap();
    let only = std::env::var("DRUH").ok();
    for s in &f.species {
        if !matches!(s.form.kind, FormKind::Tree | FormKind::Shrub | FormKind::Mangrove) {
            continue;
        }
        if let Some(o) = &only {
            if !s.id.contains(o.as_str()) {
                continue;
            }
        }
        let h = (s.form.height_m.0 + s.form.height_m.1) * 0.5;
        let c = (s.form.crown_radius_m.0 + s.form.crown_radius_m.1) * 0.5;
        let tr = (s.form.trunk_diameter_m.0 + s.form.trunk_diameter_m.1) * 0.25;
        let p = growth::Params::from_species(s, h, c);
        let t0 = std::time::Instant::now();
        let g = growth::grow(&p, 1, tr);
        println!("{:<28} {:>5} seg, {} let, {:.0} ms", s.id, g.segs.len(), g.years, t0.elapsed().as_secs_f32() * 1000.0);
        let (w, hh) = (900u32, 500u32);
        let mut img = image::RgbImage::from_pixel(w, hh, image::Rgb([235, 240, 245]));
        let sc = (hh as f32 - 20.0) / (h * 1.1).max(c * 1.1);
        for (view, ox) in [(0, 225.0f32), (1, 675.0)] {
            for sg in &g.segs {
                let pr = |q: glam::Vec3| if view == 0 { (ox + q.x * sc, hh as f32 - 10.0 - q.y * sc) } else { (ox + q.x * sc, hh as f32 * 0.5 + q.z * sc) };
                let (a, b) = (pr(sg.a), pr(sg.b));
                let rr = (sg.radius * sc).max(0.5);
                let young = sg.born + 2 >= g.years;
                let col = if young { image::Rgb([40, 140, 40]) } else { image::Rgb([90, 60, 40]) };
                let steps = ((b.0 - a.0).abs().max((b.1 - a.1).abs()) as i32).max(1);
                for k in 0..=steps {
                    let t = k as f32 / steps as f32;
                    let (x, y) = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
                    let ri = rr.ceil() as i32;
                    for dy in -ri..=ri {
                        for dx in -ri..=ri {
                            if (dx * dx + dy * dy) as f32 <= rr * rr + 0.3 {
                                let (px, py) = (x as i32 + dx, y as i32 + dy);
                                if px >= 0 && py >= 0 && (px as u32) < w && (py as u32) < hh {
                                    img.put_pixel(px as u32, py as u32, col);
                                }
                            }
                        }
                    }
                }
            }
        }
        img.save(d.join(format!("{}.png", s.id))).unwrap();
    }
}

/// Softwarový náhled hladkého povrchu kmene a větví (bez listů): target/growth/<druh>_mesh.png.
/// Proměnné: DRUH, ZOOM (střed x,y,z a poloviční šířka okna v m), YAW (rad).
#[test]
#[ignore]
fn nahled_povrchu_stromu() {
    use glam::Vec3;
    let f = flora();
    let d = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/growth");
    std::fs::create_dir_all(&d).unwrap();
    let druh = std::env::var("DRUH").unwrap_or("terminalia".into());
    let s = f.species.iter().find(|s| s.id.contains(druh.as_str())).unwrap();
    let h = (s.form.height_m.0 + s.form.height_m.1) * 0.5;
    let c = (s.form.crown_radius_m.0 + s.form.crown_radius_m.1) * 0.5;
    let tr = (s.form.trunk_diameter_m.0 + s.form.trunk_diameter_m.1) * 0.25;
    let t0 = std::time::Instant::now();
    let lods = shape::generate_lods(s, &f.forms, 1, h, c, tr);
    println!("{}: {:.0} ms, troj {:?}, listy {:?}, skutecny pocet listu {}", s.id, t0.elapsed().as_secs_f32() * 1e3,
        lods.iter().map(|m| m.idx.len() / 3).collect::<Vec<_>>(), lods.iter().map(|m| m.leaves.len()).collect::<Vec<_>>(), lods[0].leaf_count_real);
    for (k, m) in lods.iter().enumerate() {
        let ws: Vec<f32> = m.leaves.iter().map(|l| f32::from_bits(l.b[2])).collect();
        let ls: Vec<f32> = m.leaves.iter().map(|l| l.a[3]).collect();
        if !ws.is_empty() {
            println!("LOD{k}: sirka listu {:.4}..{:.4}, delka {:.3}..{:.3}", ws.iter().cloned().fold(f32::MAX, f32::min), ws.iter().cloned().fold(0.0, f32::max), ls.iter().cloned().fold(f32::MAX, f32::min), ls.iter().cloned().fold(0.0, f32::max));
        }
    }
    let lod: usize = std::env::var("LOD").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let m = &lods[lod];
    let zoom: Vec<f32> = std::env::var("ZOOM").unwrap_or(format!("0,{},0,{}", h * 0.5, h * 0.55)).split(',').map(|v| v.parse().unwrap()).collect();
    let yaw: f32 = std::env::var("YAW").ok().and_then(|v| v.parse().ok()).unwrap_or(0.0);
    let (w, hh) = (900usize, 900usize);
    let (cx, cy, cz, half) = (zoom[0], zoom[1], zoom[2], zoom[3]);
    let (sy, cyaw) = yaw.sin_cos();
    let proj = |p: Vec3| {
        let x = (p.x - cx) * cyaw - (p.z - cz) * sy;
        let z = (p.x - cx) * sy + (p.z - cz) * cyaw;
        ((x / half * 0.5 + 0.5) * w as f32, (0.5 - (p.y - cy) / half * 0.5) * hh as f32, z)
    };
    let mut zb = vec![f32::MAX; w * hh];
    let mut img = image::RgbImage::from_pixel(w as u32, hh as u32, image::Rgb([200, 215, 230]));
    let light = Vec3::new(0.5, 0.7, -0.5).normalize();
    let dec = |e: u32| {
        let x = (e & 0xFFFF) as u16 as i16 as f32 / 32767.0;
        let y = (e >> 16) as u16 as i16 as f32 / 32767.0;
        let mut n = Vec3::new(x, y, 1.0 - x.abs() - y.abs());
        if n.z < 0.0 {
            let (ox, oy) = (n.x, n.y);
            n.x = (1.0 - oy.abs()) * ox.signum();
            n.y = (1.0 - ox.abs()) * oy.signum();
        }
        n.normalize()
    };
    for tri in m.idx.chunks(3) {
        let v: Vec<_> = tri.iter().map(|&i| &m.verts[i as usize]).collect();
        let p: Vec<(f32, f32, f32)> = v.iter().map(|v| proj(Vec3::from(v.pos))).collect();
        let n: Vec<Vec3> = v.iter().map(|v| dec(v.nrm)).collect();
        if std::env::var("REZ").is_ok() && p.iter().all(|q| q.2 < 0.0) {
            continue;
        }
        let minx = p.iter().map(|q| q.0).fold(f32::MAX, f32::min).max(0.0) as i32;
        let maxx = p.iter().map(|q| q.0).fold(f32::MIN, f32::max).min(w as f32 - 1.0) as i32;
        let miny = p.iter().map(|q| q.1).fold(f32::MAX, f32::min).max(0.0) as i32;
        let maxy = p.iter().map(|q| q.1).fold(f32::MIN, f32::max).min(hh as f32 - 1.0) as i32;
        let area = (p[1].0 - p[0].0) * (p[2].1 - p[0].1) - (p[2].0 - p[0].0) * (p[1].1 - p[0].1);
        if area.abs() < 1e-9 {
            continue;
        }
        for y in miny..=maxy {
            for x in minx..=maxx {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let w0 = ((p[1].0 - px) * (p[2].1 - py) - (p[2].0 - px) * (p[1].1 - py)) / area;
                let w1 = ((p[2].0 - px) * (p[0].1 - py) - (p[0].0 - px) * (p[2].1 - py)) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let z = w0 * p[0].2 + w1 * p[1].2 + w2 * p[2].2;
                let k = y as usize * w + x as usize;
                if z < zb[k] {
                    zb[k] = z;
                    let nn = (n[0] * w0 + n[1] * w1 + n[2] * w2).normalize();
                    let l = 0.25 + 0.75 * nn.dot(light).max(0.0);
                    let cu = (v[0].bk[0] * w0 + v[1].bk[0] * w1 + v[2].bk[0] * w2) * 8.0;
                    let stripe = if (cu.fract() - 0.5).abs() < 0.04 { 0.8 } else { 1.0 };
                    let col = (l * stripe * 230.0) as u8;
                    let collar = (v[0].packed >> 24) as f32 / 255.0 * w0 + (v[1].packed >> 24) as f32 / 255.0 * w1 + (v[2].packed >> 24) as f32 / 255.0 * w2;
                    let back = nn.dot(Vec3::new(sy, 0.0, -cyaw)) > 0.0;
                    let g = if back { 0.4 } else { 1.0 };
                    img.put_pixel(x as u32, y as u32, image::Rgb([(col as f32 * g) as u8, (col as f32 * (0.85 - 0.4 * collar) * g) as u8, (col as f32 * 0.7 * g) as u8]));
                }
            }
        }
    }
    img.save(d.join(format!("{}_mesh.png", s.id))).unwrap();
}

#[test]
#[ignore]
fn vypis_stromu_druhu() {
    let f = flora();
    let druh = std::env::var("DRUH").unwrap_or("terminalia".into());
    let mut n = 0;
    for p in &veg().instances {
        let s = &f.species[p.species as usize];
        let near = std::env::var("BLIZKO").ok().map(|v| { let c: Vec<f32> = v.split(',').map(|x| x.parse().unwrap()).collect(); ((p.pos[0]-c[0]).powi(2)+(p.pos[2]-c[1]).powi(2)).sqrt() < 15.0 }).unwrap_or(true);
        if s.id.contains(druh.as_str()) && n < 12 && near {
            println!("{} pos {:?} h {:.1} crown {:.1}", s.id, p.pos, p.height, p.crown_radius);
            n += 1;
        }
    }
}
