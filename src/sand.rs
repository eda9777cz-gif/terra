//! Deformace písku kolem hráče: stopy chodidel, sesuv podle úhlu vnitřního tření, smývání vlnami.
//!
//! Výšková mapa odchylek (m) v okně `N × CELL` kolem hráče, adresovaná toroidně (index = buňka mod N),
//! takže se obsah při pohybu nekopíruje – jen buňky, které do okna nově vstoupí, se vynulují.
//! Hloubka otisku: tlak chodidla p = m·g / A_chodidla (75 kg, ~0,025 m² → ~29 kPa) vůči únosnosti
//! povrchu písku; suchý sypký písek se boří víc a okraje se sesypou, vlhký písek je díky kapilární
//! soudržnosti pevnější (mělčí ostrý otisk) a drží strmější stěny. Vytlačený objem se přesune do valu.
//! Sesuv: kde sklon mezi sousedy překročí tan(úhlu vnitřního tření), přesype se polovina přebytku.

use crate::gen::Terrain;
use glam::{Vec2, Vec3};

pub const N: usize = 1024;
pub const CELL: f32 = 0.025;

/// úhel vnitřního tření suchého křemitého/korálového písku ~33° (tan ≈ 0.65)
const TAN_REPOSE_DRY: f32 = 0.65;
/// vlhký písek drží díky kapilární soudržnosti strmější stěny (~60°)
const TAN_REPOSE_WET: f32 = 1.7;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SandU {
    /// x, y = buňka středu okna (celá čísla jako f32), z = velikost buňky (m), w = N
    pub window: [f32; 4],
}

pub struct Sand {
    pub h: Vec<f32>,
    /// buňka středu okna
    center: (i64, i64),
    /// změněná oblast od posledního nahrání (v indexech toroidu, celé řádky)
    pub dirty: bool,
    dirty_rows: Vec<bool>,
    /// buňky s nenulovou odchylkou (pro smývání a sesuv jen tam, kde se něco děje)
    active: Vec<(i64, i64)>,
}

fn wrap(c: i64) -> usize {
    c.rem_euclid(N as i64) as usize
}

impl Sand {
    pub fn new() -> Sand {
        Sand { h: vec![0.0; N * N], center: (0, 0), dirty: true, dirty_rows: vec![true; N], active: Vec::new() }
    }

    pub fn uniform(&self) -> SandU {
        SandU { window: [self.center.0 as f32, self.center.1 as f32, CELL, N as f32] }
    }

    fn idx(cx: i64, cz: i64) -> usize {
        wrap(cz) * N + wrap(cx)
    }

    /// Posune okno na nový střed; vynuluje sloupce a řádky, které do okna vstoupily.
    pub fn recenter(&mut self, pos: Vec3) {
        let c = ((pos.x / CELL).floor() as i64, (pos.z / CELL).floor() as i64);
        if c == self.center {
            return;
        }
        let half = (N / 2) as i64;
        let (ox, oz) = self.center;
        let (dx, dz) = (c.0 - ox, c.1 - oz);
        if dx.abs() >= N as i64 || dz.abs() >= N as i64 {
            self.h.iter_mut().for_each(|v| *v = 0.0);
            self.dirty_rows.iter_mut().for_each(|r| *r = true);
        } else {
            // nově vstupující sloupce (x)
            let xs: Vec<i64> = if dx > 0 { (ox + half..c.0 + half).collect() } else { (c.0 - half..ox - half).collect() };
            for x in xs {
                let col = wrap(x);
                for z in 0..N {
                    self.h[z * N + col] = 0.0;
                }
                self.dirty_rows.iter_mut().for_each(|r| *r = true);
            }
            let zs: Vec<i64> = if dz > 0 { (oz + half..c.1 + half).collect() } else { (c.1 - half..oz - half).collect() };
            for z in zs {
                let row = wrap(z);
                self.h[row * N..(row + 1) * N].iter_mut().for_each(|v| *v = 0.0);
                self.dirty_rows[row] = true;
            }
        }
        self.center = c;
        self.active.retain(|&(x, z)| (x - c.0).abs() < half && (z - c.1).abs() < half);
        self.dirty = true;
    }

    /// Vlhkost písku 0..1 podle výšky nad hladinou (stejně jako barva v shaderu terénu) a deště.
    pub fn moisture(terrain: &Terrain, x: f32, z: f32, rain_wetness: f32) -> f32 {
        let y = terrain.height_at(x, z);
        let w = ((0.9 - y) / 0.75).clamp(0.0, 1.0);
        let w = w * w * (3.0 - 2.0 * w);
        w.max(rain_wetness)
    }

    /// Otisk bosého chodidla: pata + klenba + přední část + prsty (elipsy), osa `dir`, střed `at`.
    /// `load` = podíl váhy na chodidle (1 = stoj, ~1.5 = dopad při běhu, ~2.5 = doskok).
    pub fn footprint(&mut self, terrain: &Terrain, at: Vec3, dir: Vec2, left: bool, load: f32, rain_wetness: f32) {
        if terrain.rock_at(at.x, at.z) > 0.45 {
            return; // na skále se nic neotiskne
        }
        let moist = Self::moisture(terrain, at.x, at.z, rain_wetness);
        if terrain.height_at(at.x, at.z) < -0.4 {
            return; // hlouběji pod vodou se neotiskne (rozmývání v mělčině řeší simulace příboje)
        }
        // hloubka: suchý sypký písek ~2,5 cm, vlhký zhutnělý ~0,8 cm (při plném zatížení)
        let depth = (0.025 * (1.0 - moist) + 0.008 * moist) * load.min(3.0);
        let d = dir.normalize_or_zero();
        let side = Vec2::new(-d.y, d.x) * if left { -1.0 } else { 1.0 };
        // tvar chodidla (m, v souřadnicích chodidla: u = vpřed, v = do strany ven)
        let blobs: [(f32, f32, f32, f32); 7] = [
            (-0.085, 0.0, 0.035, 0.03),  // pata
            (-0.02, 0.012, 0.03, 0.022), // vnější klenba (vnitřní klenba se neotiskne)
            (0.045, 0.004, 0.04, 0.036), // přední část
            (0.098, -0.022, 0.014, 0.013), // palec
            (0.093, 0.0, 0.01, 0.009),
            (0.087, 0.016, 0.009, 0.008),
            (0.078, 0.03, 0.008, 0.007),
        ];
        let r = 0.14;
        let (cx0, cz0) = (((at.x - r) / CELL).floor() as i64, ((at.z - r) / CELL).floor() as i64);
        let (cx1, cz1) = (((at.x + r) / CELL).ceil() as i64, ((at.z + r) / CELL).ceil() as i64);
        let half = (N / 2) as i64;
        let mut removed = 0.0f32;
        let mut rim_cells: Vec<(usize, f32)> = Vec::new();
        for cz in cz0..=cz1 {
            for cx in cx0..=cx1 {
                if (cx - self.center.0).abs() >= half - 1 || (cz - self.center.1).abs() >= half - 1 {
                    continue;
                }
                let p = Vec2::new((cx as f32 + 0.5) * CELL - at.x, (cz as f32 + 0.5) * CELL - at.z);
                let u = p.dot(d);
                let v = p.dot(side);
                // hladká příslušnost k tvaru chodidla (max přes elipsy)
                let mut m = 0.0f32;
                for (bu, bv, ru, rv) in blobs {
                    let q = ((u - bu) / ru).powi(2) + ((v - bv) / rv).powi(2);
                    m = m.max((1.0 - q).clamp(0.0, 1.0));
                }
                let i = Self::idx(cx, cz);
                if m > 0.0 {
                    // vlhký písek: ostrý okraj; suchý: zaoblený
                    let shape = if moist > 0.5 { m.powf(0.35) } else { m.powf(0.8) };
                    let target = -depth * shape;
                    if self.h[i] > target {
                        removed += self.h[i] - target;
                        self.h[i] = target;
                    }
                    self.active.push((cx, cz));
                } else {
                    // val kolem otisku: vzdálenost od tvaru ~ podle nejbližší elipsy
                    let mut q = f32::MAX;
                    for (bu, bv, ru, rv) in blobs {
                        q = q.min((((u - bu) / ru).powi(2) + ((v - bv) / rv).powi(2)).sqrt());
                    }
                    if q < 1.8 {
                        rim_cells.push((i, (1.8 - q) / 0.8));
                        self.active.push((cx, cz));
                    }
                }
                self.dirty_rows[wrap(cz)] = true;
            }
        }
        // zachování objemu: vytlačený písek do valu (u suchého písku část zůstane zhutněná)
        let wsum: f32 = rim_cells.iter().map(|c| c.1).sum();
        if wsum > 0.0 {
            let keep = 0.7 + 0.2 * (1.0 - moist);
            for (i, w) in rim_cells {
                self.h[i] += removed * keep * w / wsum;
            }
        }
        self.relax(terrain, (cx0 - 2, cz0 - 2, cx1 + 2, cz1 + 2), rain_wetness, 6);
        self.dirty = true;
    }

    /// Kráter po dopadu kamene: objem vytlačeného písku ~ energie dopadu (penetrace do sypkého
    /// prostředí roste zhruba s E^(1/3)); val kolem okraje, sesuv stěn.
    pub fn crater(&mut self, terrain: &Terrain, at: Vec3, radius: f32, energy_j: f32, rain_wetness: f32) {
        if terrain.rock_at(at.x, at.z) > 0.45 || terrain.height_at(at.x, at.z) < -0.05 {
            return;
        }
        let moist = Self::moisture(terrain, at.x, at.z, rain_wetness);
        let depth = (0.012 * energy_j.max(0.0).powf(1.0 / 3.0) * (1.0 - 0.6 * moist)).min(radius * 1.2);
        if depth < 0.002 {
            return;
        }
        let r = radius * 1.3 + depth;
        let half = (N / 2) as i64;
        let (cx0, cz0) = (((at.x - 2.0 * r) / CELL).floor() as i64, ((at.z - 2.0 * r) / CELL).floor() as i64);
        let (cx1, cz1) = (((at.x + 2.0 * r) / CELL).ceil() as i64, ((at.z + 2.0 * r) / CELL).ceil() as i64);
        let mut removed = 0.0;
        let mut rim = Vec::new();
        for cz in cz0..=cz1 {
            for cx in cx0..=cx1 {
                if (cx - self.center.0).abs() >= half - 1 || (cz - self.center.1).abs() >= half - 1 {
                    continue;
                }
                let d = Vec2::new((cx as f32 + 0.5) * CELL - at.x, (cz as f32 + 0.5) * CELL - at.z).length() / r;
                let i = Self::idx(cx, cz);
                if d < 1.0 {
                    let target = -depth * (1.0 - d * d);
                    if self.h[i] > target {
                        removed += self.h[i] - target;
                        self.h[i] = target;
                    }
                } else if d < 1.8 {
                    rim.push((i, 1.0 - (d - 1.0) / 0.8));
                }
                self.active.push((cx, cz));
                self.dirty_rows[wrap(cz)] = true;
            }
        }
        let ws: f32 = rim.iter().map(|r| r.1).sum();
        if ws > 0.0 {
            for (i, w) in rim {
                self.h[i] += removed * 0.85 * w / ws;
            }
        }
        self.relax(terrain, (cx0 - 2, cz0 - 2, cx1 + 2, cz1 + 2), rain_wetness, 6);
        self.dirty = true;
    }

    /// Ústí nory kraba: úzká hluboká díra (průměr ~ šířka krunýře) a vějíř vyhrabaného písku na
    /// jednu stranu (krabi vynášejí písek z nory a odhazují ho do strany).
    pub fn burrow(&mut self, terrain: &Terrain, at: Vec3, width: f32, fan_dir: Vec2) {
        let r = width * 0.6;
        let half = (N / 2) as i64;
        let reach = r * 6.0;
        let (cx0, cz0) = (((at.x - reach) / CELL).floor() as i64, ((at.z - reach) / CELL).floor() as i64);
        let (cx1, cz1) = (((at.x + reach) / CELL).ceil() as i64, ((at.z + reach) / CELL).ceil() as i64);
        let fd = fan_dir.normalize_or_zero();
        for cz in cz0..=cz1 {
            for cx in cx0..=cx1 {
                if (cx - self.center.0).abs() >= half - 1 || (cz - self.center.1).abs() >= half - 1 {
                    continue;
                }
                let p = Vec2::new((cx as f32 + 0.5) * CELL - at.x, (cz as f32 + 0.5) * CELL - at.z);
                let d = p.length();
                let i = Self::idx(cx, cz);
                if d < r * 1.4 {
                    // díra: strmé stěny, dno mimo dohled (mapa drží jen mělkou část)
                    self.h[i] = self.h[i].min(-0.07 * (1.0 - (d / (r * 1.4)).powi(4)));
                } else {
                    // vějíř vyhrabaného písku: na straně `fan_dir`, nejvyšší ~3 cm
                    let along = p.dot(fd);
                    let lat = (p - fd * along).length();
                    if along > 0.0 && along < reach && lat < reach * 0.6 * (along / reach + 0.3) {
                        let k = (1.0 - along / reach) * (1.0 - lat / (reach * 0.6 * (along / reach + 0.3)));
                        self.h[i] = self.h[i].max(0.03 * k * k);
                    }
                }
                self.active.push((cx, cz));
                self.dirty_rows[wrap(cz)] = true;
            }
        }
        // stěny nory se nesesypou: krab je zpevňuje a písek v hloubce je vlhký (kapilární soudržnost)
        let _ = terrain;
        self.dirty = true;
    }

    /// Sesuv: přebytek sklonu nad úhlem vnitřního tření se přesype k nižšímu sousedovi.
    fn relax(&mut self, terrain: &Terrain, (x0, z0, x1, z1): (i64, i64, i64, i64), rain: f32, iters: u32) {
        for _ in 0..iters {
            for cz in z0..=z1 {
                for cx in x0..=x1 {
                    let i = Self::idx(cx, cz);
                    let moist = Self::moisture(terrain, (cx as f32 + 0.5) * CELL, (cz as f32 + 0.5) * CELL, rain);
                    let limit = (TAN_REPOSE_DRY + (TAN_REPOSE_WET - TAN_REPOSE_DRY) * moist) * CELL;
                    for (ox, oz) in [(1i64, 0i64), (0, 1)] {
                        let j = Self::idx(cx + ox, cz + oz);
                        let diff = self.h[i] - self.h[j];
                        if diff.abs() > limit {
                            let mv = (diff.abs() - limit) * 0.5 * diff.signum();
                            self.h[i] -= mv;
                            self.h[j] += mv;
                        }
                    }
                }
            }
        }
    }

    /// Smývání stop vlnami u čáry vody (vyrovnání k nule) – volá se několikrát za sekundu.
    pub fn step(&mut self, terrain: &Terrain, dt: f32, swash: f32) {
        if self.active.is_empty() {
            return;
        }
        let mut keep = Vec::with_capacity(self.active.len());
        self.active.sort_unstable();
        self.active.dedup();
        for &(cx, cz) in &self.active {
            let i = Self::idx(cx, cz);
            let y = terrain.height_at((cx as f32 + 0.5) * CELL, (cz as f32 + 0.5) * CELL);
            // zóna příboje (swash): vlny dobíhají do výšky ~`swash` nad hladinu
            if y < swash {
                let k = (-dt * 0.012 * (1.0 + 3.0 * (swash - y).max(0.0))).exp(); // hlavní rozmývání dělá simulace příboje (surf.rs)
                self.h[i] *= k;
                self.dirty_rows[wrap(cz)] = true;
                self.dirty = true;
            }
            if self.h[i].abs() > 1e-4 {
                keep.push((cx, cz));
            } else {
                self.h[i] = 0.0;
            }
        }
        self.active = keep;
    }

    /// buňka uvnitř okna (s okrajem)
    pub fn in_window(&self, cx: i64, cz: i64) -> bool {
        let half = (N / 2) as i64 - 2;
        (cx - self.center.0).abs() < half && (cz - self.center.1).abs() < half
    }
    pub fn get(&self, cx: i64, cz: i64) -> f32 {
        if !self.in_window(cx, cz) {
            return 0.0;
        }
        self.h[Self::idx(cx, cz)]
    }
    /// přičte změnu výšky dna (eroze/usazení prouděním), omezeno na ±12 cm
    pub fn add(&mut self, cx: i64, cz: i64, dz: f32) {
        if !self.in_window(cx, cz) {
            return;
        }
        let i = Self::idx(cx, cz);
        let old = self.h[i];
        self.h[i] = (old + dz).clamp(-0.12, 0.12);
        if old.abs() <= 1e-4 {
            self.active.push((cx, cz));
        }
        self.dirty_rows[wrap(cz)] = true;
        self.dirty = true;
    }

    /// Řádky k nahrání do GPU (a vynulování příznaku).
    pub fn take_dirty_rows(&mut self) -> Vec<usize> {
        let rows: Vec<usize> = (0..N).filter(|&r| self.dirty_rows[r]).collect();
        self.dirty_rows.iter_mut().for_each(|r| *r = false);
        self.dirty = false;
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn otisk_zachova_objem_a_sesype_se() {
        let t = Terrain::generate(7, 1024.0, 512);
        let mut s = Sand::new();
        // najít suchý písek na pláži (výška 1..2 m, ne skála)
        let mut at = None;
        'search: for z in -500..500 {
            for x in -500..500 {
                let (fx, fz) = (x as f32, z as f32);
                let y = t.height_at(fx, fz);
                if (1.2..2.0).contains(&y) && t.rock_at(fx, fz) < 0.2 {
                    at = Some(Vec3::new(fx, y, fz));
                    break 'search;
                }
            }
        }
        let at = at.expect("plaz nenalezena");
        s.recenter(at);
        s.footprint(&t, at, Vec2::new(0.0, 1.0), true, 1.0, 0.0);
        let min = s.h.iter().cloned().fold(0.0f32, f32::min);
        let sum: f32 = s.h.iter().sum();
        let removed: f32 = s.h.iter().filter(|v| **v < 0.0).map(|v| -v).sum();
        assert!(min < -0.01 && min > -0.04, "hloubka otisku {min}");
        // val vrátí většinu objemu (zbytek je zhutnění)
        assert!(sum > -removed * 0.4, "objem {sum} vs odebrano {removed}");
        // žádný sklon výrazně nad úhlem vnitřního tření suchého písku
        let mut worst = 0.0f32;
        for z in 0..N - 1 {
            for x in 0..N - 1 {
                let d = (s.h[z * N + x] - s.h[z * N + x + 1]).abs().max((s.h[z * N + x] - s.h[(z + 1) * N + x]).abs());
                worst = worst.max(d / CELL);
            }
        }
        assert!(worst < TAN_REPOSE_DRY * 1.6, "nejstrmejsi sklon {worst}");
        // kráter po dopadu kamene: větší energie = hlubší
        let at2 = at + Vec3::new(1.0, 0.0, 0.0);
        let mut s2 = Sand::new();
        s2.recenter(at2);
        s2.crater(&t, at2, 0.04, 2.0, 0.0);
        let d1 = s2.h.iter().cloned().fold(0.0f32, f32::min);
        let mut s3 = Sand::new();
        s3.recenter(at2);
        s3.crater(&t, at2, 0.04, 20.0, 0.0);
        let d2 = s3.h.iter().cloned().fold(0.0f32, f32::min);
        assert!(d1 < -0.002 && d2 < d1, "krater {d1} {d2}");
    }
}

#[cfg(test)]
mod dbg {
    use super::*;
    #[test]
    #[ignore]
    fn hloubky_stop() {
        let t = Terrain::generate(7, 1024.0, 2048);
        let mut s = Sand::new();
        s.recenter(Vec3::new(10.0, 0.0, -156.0));
        for (l, x, z) in [(true, 10.16, -158.4), (false, 9.85, -157.38), (true, 10.16, -156.35)] {
            let y = t.height_at(x, z);
            s.footprint(&t, Vec3::new(x, y, z), Vec2::new(0.0, 1.0), l, 1.17, 0.0);
            let c = ((x / CELL) as i64, (z / CELL) as i64);
            let mut mn = 0.0f32;
            for dz in -6..6 { for dx in -6..6 { mn = mn.min(s.h[Sand::idx(c.0 + dx, c.1 + dz)]); } }
            println!("stopa {l} y {y:.2} vlhkost {:.2} rock {:.2} min {mn:.4}", Sand::moisture(&t, x, z, 0.0), t.rock_at(x, z));
        }
    }
}
