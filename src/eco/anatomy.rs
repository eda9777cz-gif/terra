//! Vnitřní stavba rostlin jako objemový procedurální materiál.
//!
//! `f(bod uvnitř, věk, seed) -> materiál`: renderer i fyzika ho vyhodnotí v libovolném místě
//! nového řezu (sekera, štípání, rozbitý kokos). Tato CPU verze slouží fyzice, testům a náhledům;
//! WGSL verze se stejnými vzorci je v `src/shaders/anatomy.wgsl`.
//!
//! Souřadnice kmene: osa kmene = +Y, `p = (x, y, z)` v metrech od osy, `y` od báze.
//! Souřadnice plodu: dlouhá osa = +Y, střed plodu v počátku, stopka na −Y.

use super::species::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tissue {
    Void,
    OuterBark,
    InnerBark,
    Cambium,
    Sapwood,
    Heartwood,
    Pith,
    Knot,
    /// cévní svazek palmy (vlákna + xylém + floém)
    Bundle,
    /// měkký parenchym mezi svazky
    Parenchyma,
    /// kůra (kortex) jednoděložných
    Cortex,
    /// dužnaté / bylinné pletivo
    Herb,
    /// vrstva plodu (index vrstvy)
    FruitLayer(u8),
    /// tekutina v dutině plodu (kokosová voda)
    Liquid,
    /// klíční pór („očko“) kokosu
    Pore,
}

#[derive(Clone, Copy, Debug)]
pub struct Material {
    pub rgb: [f32; 3],
    /// hustota sušiny (kg/m³)
    pub density: f32,
    /// vlhkost (% sušiny)
    pub moisture: f32,
    pub tissue: Tissue,
}

const VOID: Material = Material { rgb: [0.0; 3], density: 0.0, moisture: 0.0, tissue: Tissue::Void };

fn hash3(x: i64, y: i64, z: u32) -> f32 {
    let mut h = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ (z as u64).wrapping_mul(0x1656_67B1_9E37_79F9);
    h ^= h >> 31;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 29;
    (h >> 40) as f32 / (1u64 << 24) as f32
}

/// hladký 1D šum na kružnici (periodický v úhlu)
fn noise_angle(a: f32, freq: u32, seed: u32) -> f32 {
    let t = a / std::f32::consts::TAU * freq as f32;
    let i = t.floor();
    let f = t - i;
    let i0 = (i as i64).rem_euclid(freq as i64);
    let i1 = (i0 + 1) % freq as i64;
    let u = f * f * (3.0 - 2.0 * f);
    let a0 = hash3(i0, 0, seed);
    let a1 = hash3(i1, 0, seed);
    a0 + (a1 - a0) * u
}

fn noise2(x: f32, y: f32, seed: u32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (x - ix, y - iy);
    let (ux, uy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let (i, j) = (ix as i64, iy as i64);
    let a = hash3(i, j, seed);
    let b = hash3(i + 1, j, seed);
    let c = hash3(i, j + 1, seed);
    let d = hash3(i + 1, j + 1, seed);
    a + (b - a) * ux + (c - a) * uy + (a - b - c + d) * ux * uy
}

fn mixc(a: Rgb, b: Rgb, t: f32) -> [f32; 3] {
    [a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t]
}
fn scale(c: [f32; 3], k: f32) -> [f32; 3] {
    [c[0] * k, c[1] * k, c[2] * k]
}
fn c3(c: Rgb) -> [f32; 3] {
    [c.0, c.1, c.2]
}

/// Materiál kmene v bodě `p`. `radius` = vnější poloměr kmene v dané výšce (m),
/// `height_frac` = relativní výška v kmeni 0 (báze) .. 1 (vrchol), `age` v letech.
pub fn stem(an: &StemAnatomy, p: [f32; 3], radius: f32, height_frac: f32, age: f32, seed: u32) -> Material {
    let r = (p[0] * p[0] + p[2] * p[2]).sqrt();
    if r > radius {
        return VOID;
    }
    let ang = p[2].atan2(p[0]);
    match an {
        StemAnatomy::Dicot {
            bark_outer_mm,
            bark_inner_mm,
            bark_rgb,
            inner_bark_rgb,
            sapwood_frac,
            sapwood_rgb,
            heartwood_rgb,
            sapwood_moisture_pct,
            heartwood_moisture_pct,
            ring_width_mm,
            ring_contrast,
            ring_irregularity,
            rays_per_mm,
            vessel_diam_um,
            vessels_per_mm2,
            knots_per_m,
        } => {
            // borka s prasklinami: tloušťka kolísá po obvodu
            let crack = noise_angle(ang, 37, seed ^ 11) * 0.6 + noise_angle(ang, 113, seed ^ 12) * 0.4;
            let bo = bark_outer_mm / 1000.0 * (0.35 + 0.9 * crack);
            let bi = bark_inner_mm / 1000.0;
            let rw = (radius - bark_outer_mm / 1000.0 - bi).max(radius * 0.3);
            if r > radius - bo {
                let k = 0.75 + 0.35 * noise2(ang * 40.0, p[1] * 60.0, seed ^ 13);
                return Material { rgb: scale(c3(*bark_rgb), k), density: 450.0, moisture: 25.0, tissue: Tissue::OuterBark };
            }
            if r > rw + 0.0006 {
                return Material { rgb: c3(*inner_bark_rgb), density: 500.0, moisture: 120.0, tissue: Tissue::InnerBark };
            }
            if r > rw {
                return Material { rgb: [0.75, 0.78, 0.55], density: 350.0, moisture: 200.0, tissue: Tissue::Cambium };
            }
            if r < 0.0025 {
                return Material { rgb: scale(c3(*heartwood_rgb), 0.6), density: 300.0, moisture: 40.0, tissue: Tissue::Pith };
            }
            // suky: větve vyrůstají ze dřeně, rozestup podle knots_per_m
            if *knots_per_m > 0.0 {
                let spacing = 1.0 / knots_per_m;
                let ky = (p[1] / spacing).round();
                let ka = hash3(ky as i64, 7, seed) * std::f32::consts::TAU;
                let dir = [ka.cos(), ka.sin()];
                // osa větve stoupá pod úhlem ~60° od kmene
                let along = p[0] * dir[0] + p[2] * dir[1];
                let perp = (p[0] * dir[1] - p[2] * dir[0]).abs();
                let dy = p[1] - (ky * spacing + along * 0.55);
                let kr = 0.012 + 0.02 * hash3(ky as i64, 9, seed);
                if along > 0.0 && (perp * perp + dy * dy).sqrt() < kr * (along / rw).min(1.0).sqrt() {
                    return Material { rgb: scale(c3(*heartwood_rgb), 0.55), density: 900.0, moisture: 30.0, tissue: Tissue::Knot };
                }
            }
            // přírůstkové zóny se zvlněním (nepravidelnost) a tmavším pozdním dřevem
            let wobble = 1.0 + ring_irregularity * 0.1 * (noise_angle(ang, 5, seed ^ 21) - 0.5) + ring_irregularity * 0.04 * (noise_angle(ang, 17, seed ^ 22) - 0.5);
            let rr = r * wobble * 1000.0; // mm
            let ring = rr / ring_width_mm;
            let ring_i = ring.floor();
            let width_var = 0.7 + 0.6 * hash3(ring_i as i64, 3, seed ^ 23) * ring_irregularity + (1.0 - ring_irregularity) * 0.3;
            let phase = (ring - ring_i) / width_var.max(0.3);
            let late = smooth(0.72, 0.98, phase.min(1.0));
            let n_rings_total = (rw * 1000.0 / ring_width_mm).max(1.0);
            let _ = age.min(n_rings_total);
            // hranice jádra a běle (nepravidelná)
            let hw_edge = rw * (1.0 - sapwood_frac) * (1.0 + 0.06 * (noise_angle(ang, 7, seed ^ 31) - 0.5));
            let is_heart = r < hw_edge;
            // přechodová zóna
            let tz = smooth(hw_edge - 0.004, hw_edge + 0.004, r);
            let mut col = mixc(
                (heartwood_rgb.0, heartwood_rgb.1, heartwood_rgb.2),
                (sapwood_rgb.0, sapwood_rgb.1, sapwood_rgb.2),
                tz,
            );
            col = scale(col, 1.0 - ring_contrast * 0.45 * late);
            // dřeňové paprsky: světlejší úzké radiální proužky
            let circ_mm = r * 1000.0 * ang;
            let ray_coord = circ_mm * rays_per_mm.max(0.1) * 0.25;
            let ray_i = ray_coord.floor();
            if (ray_coord - ray_i) < 0.18 && hash3(ray_i as i64, (rr / 3.0) as i64, seed ^ 41) > 0.35 {
                col = scale(col, 1.12);
            }
            // cévy (póry): tmavé tečky
            if *vessels_per_mm2 > 0.0 {
                let cell = 1.0 / vessels_per_mm2.sqrt(); // mm
                let u = r * 1000.0 / cell;
                let v = ang * r * 1000.0 / cell;
                let (iu, iv) = (u.floor(), v.floor());
                let jx = hash3(iu as i64, iv as i64, seed ^ 51);
                let jy = hash3(iu as i64, iv as i64, seed ^ 52);
                let du = (u - iu - jx) * cell;
                let dv = (v - iv - jy) * cell;
                if (du * du + dv * dv).sqrt() < vessel_diam_um / 2000.0 {
                    col = scale(col, 0.55);
                }
            }
            let (dens, moist) = if is_heart { (1.0, *heartwood_moisture_pct) } else { (0.92, *sapwood_moisture_pct) };
            Material { rgb: col, density: dens, moisture: moist, tissue: if is_heart { Tissue::Heartwood } else { Tissue::Sapwood } }
        }
        StemAnatomy::Monocot {
            bundles_core_per_cm2,
            bundles_periphery_per_cm2,
            bundle_diam_mm,
            fiber_rgb,
            parenchyma_rgb,
            cortex_mm,
            dermal_frac,
            density_core_kg_m3,
            density_periphery_kg_m3,
            moisture_core_pct,
            moisture_periphery_pct,
            ..
        } => {
            let cortex = cortex_mm / 1000.0;
            if r > radius - cortex {
                let k = 0.8 + 0.3 * noise2(ang * 60.0, p[1] * 30.0, seed ^ 61);
                return Material { rgb: scale(mixc(*fiber_rgb, *parenchyma_rgb, 0.25), k), density: *density_periphery_kg_m3, moisture: *moisture_periphery_pct, tissue: Tissue::Cortex };
            }
            let rc = radius - cortex;
            let t = (r / rc).clamp(0.0, 1.0);
            // Rich (1987): hustota roste ~ (r/R)²; k bázi hustší (Meylan 1978, FAO)
            let base = 1.0 + 0.6 * (1.0 - height_frac);
            let dermal = smooth(1.0 - dermal_frac - 0.05, 1.0 - dermal_frac + 0.05, t);
            let rho_b = (bundles_core_per_cm2 + (bundles_periphery_per_cm2 - bundles_core_per_cm2) * (t * t * 0.6 + dermal * 0.4)) * base;
            let dens = density_core_kg_m3 + (density_periphery_kg_m3 - density_core_kg_m3) * (t * t * 0.5 + dermal * 0.5) * (0.55 + 0.45 * base / 1.6);
            let moist = moisture_core_pct + (moisture_periphery_pct - moisture_core_pct) * (t * t * 0.5 + dermal * 0.5);
            // svazky jako Poissonovo pole na jemné mřížce (pravděpodobnost = hustota × plocha buňky)
            let cell = 10.0 / (bundles_periphery_per_cm2 * 1.6).sqrt() * 0.98; // mm
            let (xm, zm) = (p[0] * 1000.0, p[2] * 1000.0);
            let (gx, gz) = ((xm / cell).floor(), (zm / cell).floor());
            let mut col = scale(c3(*parenchyma_rgb), 1.0 - 0.25 * t * t);
            let mut tissue = Tissue::Parenchyma;
            let prob = (rho_b * (cell / 10.0).powi(2)).min(1.0);
            let br = bundle_diam_mm * 0.5 * (0.8 + 0.4 * t);
            'outer: for oz in -1..=1 {
                for ox in -1..=1 {
                    let (cx, cz) = (gx as i64 + ox, gz as i64 + oz);
                    if hash3(cx, cz, seed ^ 71) > prob {
                        continue;
                    }
                    let px = (cx as f32 + hash3(cx, cz, seed ^ 72)) * cell;
                    let pz = (cz as f32 + hash3(cx, cz, seed ^ 73)) * cell;
                    let d = ((xm - px).powi(2) + (zm - pz).powi(2)).sqrt();
                    if d < br {
                        // vláknitá pochva na straně k obvodu, světlejší xylém/floém uprostřed
                        let rp = (px * px + pz * pz).sqrt().max(1e-3);
                        let outward = ((xm - px) * px + (zm - pz) * pz) / rp / br;
                        let core = d < br * 0.45 && outward < 0.2;
                        col = if core { mixc(*fiber_rgb, *parenchyma_rgb, 0.55) } else { scale(c3(*fiber_rgb), 0.85 + 0.3 * t) };
                        tissue = Tissue::Bundle;
                        break 'outer;
                    }
                }
            }
            Material { rgb: col, density: dens, moisture: moist, tissue }
        }
        StemAnatomy::Herbaceous { stem_diam_mm, rgb, hollow, succulent } => {
            let rs = (stem_diam_mm / 2000.0).min(radius);
            if r > rs {
                return VOID;
            }
            if *hollow && r < rs * 0.55 {
                return VOID;
            }
            let k = if *succulent { 1.15 - 0.3 * (r / rs) } else { 0.9 + 0.2 * (r / rs) };
            Material { rgb: scale(c3(*rgb), k), density: if *succulent { 60.0 } else { 200.0 }, moisture: if *succulent { 1500.0 } else { 300.0 }, tissue: Tissue::Herb }
        }
    }
}

fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Materiál plodu v bodě `p` (m, dlouhá osa = Y). `maturity` 0..1 mění tloušťku poslední vrstvy
/// (u kokosu dužina: mladý ořech má tenkou rosolovitou dužinu a víc vody).
pub fn fruit(fr: &FruitAnatomy, p: [f32; 3], maturity: f32, seed: u32) -> Material {
    let a = fr.diameter_m * 0.5;
    let b = fr.length_m * 0.5;
    let q = [p[0] / a, p[1] / b, p[2] / a];
    let len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2]).sqrt();
    if len > 1.0 {
        return VOID;
    }
    // přibližná hloubka pod povrchem v metrech
    let depth = (1.0 - len) * (a * (1.0 - q[1].abs()) + b * q[1].abs()).max(a.min(b) * 0.7);
    let n = fr.layers.len();
    let mut acc = 0.0;
    for (i, l) in fr.layers.iter().enumerate() {
        let mut th = l.thickness_mm / 1000.0;
        if i == n - 1 && fr.cavity_frac > 0.0 {
            th *= 0.25 + 0.75 * maturity;
        }
        // mezokarp kokosu je silnější u báze (stopky)
        if l.fibrous && p[1] < 0.0 {
            th *= 1.0 + 0.6 * (-p[1] / b);
        }
        acc += th;
        if depth < acc {
            let mut col = c3(l.rgb);
            if l.fibrous {
                // vlákna podél dlouhé osy: šum protažený v Y
                // vlákna běží podél dlouhé osy: šum hustý napříč, řídký podél (bez švu atan2)
                let f = noise2((p[0] + 0.7 * p[2]) * 1500.0, p[1] * 40.0, seed ^ 81 ^ i as u32);
                // mladý plod má vlákno smetanově bílé, zralý rezavě hnědé (podle fotografií)
                let young = [0.83, 0.75, 0.52];
                col = [young[0] + (col[0] - young[0]) * maturity, young[1] + (col[1] - young[1]) * maturity, young[2] + (col[2] - young[2]) * maturity];
                col = scale(col, 0.7 + 0.55 * f);
            }
            // klíční póry v endokarpu (nejtvrdší tenká vrstva s hustotou > 1200)
            if l.density_kg_m3 > 1200.0 && p[1] > b * 0.45 {
                for k in 0..3 {
                    let pa = k as f32 * std::f32::consts::TAU / 3.0 + 0.3;
                    let pr = a * 0.35;
                    let c = [pa.cos() * pr, pa.sin() * pr];
                    let d = ((p[0] - c[0]).powi(2) + (p[2] - c[1]).powi(2)).sqrt();
                    if d < 0.006 {
                        return Material { rgb: [0.08, 0.05, 0.03], density: 600.0, moisture: 20.0, tissue: Tissue::Pore };
                    }
                }
            }
            return Material { rgb: col, density: l.density_kg_m3, moisture: if l.fibrous { 30.0 } else { 80.0 }, tissue: Tissue::FruitLayer(i as u8) };
        }
    }
    if fr.cavity_frac > 0.0 {
        return Material { rgb: c3(fr.cavity_rgb), density: 1020.0, moisture: 2000.0, tissue: Tissue::Liquid };
    }
    let l = fr.layers.last().unwrap();
    Material { rgb: c3(l.rgb), density: l.density_kg_m3, moisture: 80.0, tissue: Tissue::FruitLayer((n - 1) as u8) }
}

fn to_srgb(c: f32) -> u8 {
    let c = c.clamp(0.0, 1.0);
    let s = if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
    (s * 255.0 + 0.5) as u8
}

/// Řez kmenem do obrázku: vlevo příčný řez, vpravo podélný řez osou (výška `2·radius`).
/// Každý pixel je průměr 3×3 vzorků (antialiasing jemných struktur).
pub fn stem_section_image(an: &StemAnatomy, radius: f32, age: f32, seed: u32, px: u32) -> image::RgbImage {
    let w = px * 2;
    let mut img = image::RgbImage::from_pixel(w, px, image::Rgb([30, 30, 34]));
    let m = radius * 1.08;
    for y in 0..px {
        for x in 0..w {
            let mut acc = [0.0f32; 3];
            let mut hits = 0;
            for sy in 0..3 {
                for sx in 0..3 {
                    let fx = ((x % px) as f32 + (sx as f32 + 0.5) / 3.0) / px as f32 * 2.0 - 1.0;
                    let fy = (y as f32 + (sy as f32 + 0.5) / 3.0) / px as f32 * 2.0 - 1.0;
                    let mat = if x < px {
                        stem(an, [fx * m, 1.3, fy * m], radius, 0.15, age, seed)
                    } else {
                        // podélný řez: x = radiální, y = výška kmene 0.9..1.7 m
                        stem(an, [fx * m, 1.3 - fy * radius * 1.0, 0.0], radius, 0.15, age, seed)
                    };
                    if mat.tissue != Tissue::Void {
                        acc[0] += mat.rgb[0];
                        acc[1] += mat.rgb[1];
                        acc[2] += mat.rgb[2];
                        hits += 1;
                    }
                }
            }
            if hits > 0 {
                let k = 1.0 / 9.0;
                let bg = 30.0f32 / 255.0;
                let bgl = bg.powf(2.2) * (9 - hits) as f32;
                img.put_pixel(x, y, image::Rgb([to_srgb((acc[0] + bgl) * k), to_srgb((acc[1] + bgl) * k), to_srgb((acc[2] + bgl * 1.1) * k)]));
            }
        }
    }
    img
}

/// Podélný řez plodem (rovina XY).
pub fn fruit_section_image(fr: &FruitAnatomy, maturity: f32, seed: u32, px: u32) -> image::RgbImage {
    let mut img = image::RgbImage::from_pixel(px, px, image::Rgb([30, 30, 34]));
    let m = fr.length_m.max(fr.diameter_m) * 0.55;
    for y in 0..px {
        for x in 0..px {
            let mut acc = [0.0f32; 3];
            let mut hits = 0;
            for s in 0..4 {
                let fx = (x as f32 + 0.25 + 0.5 * (s & 1) as f32) / px as f32 * 2.0 - 1.0;
                let fy = (y as f32 + 0.25 + 0.5 * (s >> 1) as f32) / px as f32 * 2.0 - 1.0;
                let mat = fruit(fr, [fx * m, -fy * m, 0.0], maturity, seed);
                if mat.tissue != Tissue::Void {
                    for c in 0..3 {
                        acc[c] += mat.rgb[c];
                    }
                    hits += 1;
                }
            }
            if hits > 0 {
                let bg = (30.0f32 / 255.0).powf(2.2) * (4 - hits) as f32;
                img.put_pixel(x, y, image::Rgb([to_srgb((acc[0] + bg) / 4.0), to_srgb((acc[1] + bg) / 4.0), to_srgb((acc[2] + bg) / 4.0)]));
            }
        }
    }
    img
}
