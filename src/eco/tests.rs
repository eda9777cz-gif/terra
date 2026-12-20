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
            assert_eq!(std::mem::size_of::<shape::Vertex>(), 20);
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
    let src = format!("{}\n{}\n{}", include_str!("../shaders/common.wgsl"), include_str!("../shaders/scene.wgsl"), include_str!("../shaders/veg.wgsl"));
    let module = match naga::front::wgsl::parse_str(&src) {
        Ok(m) => m,
        Err(e) => panic!("{}", e.emit_to_string(&src)),
    };
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .expect("validace veg.wgsl");
    let sh = include_str!("../shaders/veg_shadow.wgsl");
    let m2 = naga::front::wgsl::parse_str(sh).expect("veg_shadow.wgsl");
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all()).validate(&m2).expect("validace veg_shadow");
}
