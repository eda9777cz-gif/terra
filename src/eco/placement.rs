//! Rozmístění rostlin na ostrov podle zón a nároků druhů.
//!
//! 1. Z terénu se spočítají pole stanoviště (mřížka 2 m): výška, sklon, znaménková vzdálenost
//!    od čáry přílivu, expozice vůči pasátu (délka otevřené vody proti větru), solná sprška,
//!    slanost půdy, vlhkost, živiny, skála a substrát.
//! 2. Pro každý bod a druh se spočítá vhodnost = příslušnost k zóně × nároky druhu × početnost v biomu.
//! 3. Instance (palmy, stromy, velké keře, mangrovy) se rozmisťují od nejvyšších druhů: jitterovaná
//!    mřížka kandidátů, akceptace podle hustoty, shlukování šumem, stín od již umístěných korun
//!    a minimální rozestupy. Celkový počet drží strop biomu (rozpočet RTX 3060, ~2000).
//! 4. Trávy, plazivky, byliny a mořské trávy jsou hustotní pole (pokryvnost 0..1), ne instance.
//!
//! DOČASNÉ: vlhkost a živiny jsou jednoduchá pole odvozená z terénu (sladkovodní čočka podle
//! Ghyben-Herzberga a akumulace odtoku); po dokončení půdního modelu z návrhu je nahradí jeho výstup.

use super::species::*;
use super::Flora;
use crate::gen::Terrain;
use crate::math::{fbm2, smoothstep};

/// Velikost buňky polí stanoviště (m).
pub const SITE_CELL: f32 = 2.0;
/// Hladina čáry přílivu nad střední hladinou (m) – zjednodušení, příliv zatím není simulován.
pub const TIDE_LINE_M: f32 = 0.0;

#[derive(Clone, Copy, Debug)]
pub struct Site {
    pub h: f32,
    pub slope: f32,
    /// znaménková vodorovná vzdálenost od čáry přílivu (+ vnitrozemí, − moře), m
    pub tide_dist: f32,
    /// expozice vůči větru a vlnám 0..1
    pub exposure: f32,
    /// solná sprška 0..1
    pub spray: f32,
    /// slanost půdy / vody, ‰
    pub salinity: f32,
    /// vlhkost půdy 0..1 (DOČASNÉ)
    pub moisture: f32,
    /// živiny 0..1 (DOČASNÉ)
    pub nutrients: f32,
    pub rock: f32,
    pub substrate: Substrate,
}

pub struct SiteFields {
    pub n: usize,
    pub size: f32,
    pub h: Vec<f32>,
    pub slope: Vec<f32>,
    pub tide_dist: Vec<f32>,
    pub exposure: Vec<f32>,
    pub spray: Vec<f32>,
    pub salinity: Vec<f32>,
    pub moisture: Vec<f32>,
    pub nutrients: Vec<f32>,
    pub rock: Vec<f32>,
    pub wind_dir: [f32; 2],
}

fn chamfer(mask: &[bool], n: usize, cell: f32) -> Vec<f32> {
    // vzdálenost k nejbližší buňce, kde mask == false (dvouprůchodový 8-okolí)
    let big = 1e9f32;
    let mut d: Vec<f32> = mask.iter().map(|&m| if m { big } else { 0.0 }).collect();
    let a = cell;
    let b = cell * std::f32::consts::SQRT_2;
    for z in 0..n {
        for x in 0..n {
            let i = z * n + x;
            if d[i] == 0.0 {
                continue;
            }
            let mut v = d[i];
            if x > 0 { v = v.min(d[i - 1] + a); }
            if z > 0 {
                v = v.min(d[i - n] + a);
                if x > 0 { v = v.min(d[i - n - 1] + b); }
                if x + 1 < n { v = v.min(d[i - n + 1] + b); }
            }
            d[i] = v;
        }
    }
    for z in (0..n).rev() {
        for x in (0..n).rev() {
            let i = z * n + x;
            if d[i] == 0.0 {
                continue;
            }
            let mut v = d[i];
            if x + 1 < n { v = v.min(d[i + 1] + a); }
            if z + 1 < n {
                v = v.min(d[i + n] + a);
                if x + 1 < n { v = v.min(d[i + n + 1] + b); }
                if x > 0 { v = v.min(d[i + n - 1] + b); }
            }
            d[i] = v;
        }
    }
    d
}

impl SiteFields {
    pub fn compute(t: &Terrain, wind_dir_rad: f32) -> SiteFields {
        let size = t.size;
        let n = (size / SITE_CELL) as usize;
        let org = -size * 0.5;
        let wc = |i: usize| org + (i as f32 + 0.5) * SITE_CELL;
        let mut h = vec![0.0f32; n * n];
        let mut rock = vec![0.0f32; n * n];
        let tn = t.n;
        for z in 0..n {
            for x in 0..n {
                h[z * n + x] = t.height_at(wc(x), wc(z));
                let tx = (((x as f32 + 0.5) / n as f32) * tn as f32) as usize;
                let tz = (((z as f32 + 0.5) / n as f32) * tn as f32) as usize;
                rock[z * n + x] = t.rock[tz.min(tn - 1) * tn + tx.min(tn - 1)];
            }
        }
        let mut slope = vec![0.0f32; n * n];
        for z in 0..n {
            for x in 0..n {
                let xl = x.saturating_sub(1);
                let xr = (x + 1).min(n - 1);
                let zl = z.saturating_sub(1);
                let zr = (z + 1).min(n - 1);
                let gx = (h[z * n + xr] - h[z * n + xl]) / ((xr - xl).max(1) as f32 * SITE_CELL);
                let gz = (h[zr * n + x] - h[zl * n + x]) / ((zr - zl).max(1) as f32 * SITE_CELL);
                slope[z * n + x] = (gx * gx + gz * gz).sqrt();
            }
        }
        // znaménková vzdálenost od čáry přílivu
        let land: Vec<bool> = h.iter().map(|&v| v > TIDE_LINE_M).collect();
        let water: Vec<bool> = land.iter().map(|&l| !l).collect();
        let d_land = chamfer(&land, n, SITE_CELL);
        let d_water = chamfer(&water, n, SITE_CELL);
        let tide_dist: Vec<f32> = (0..n * n).map(|i| if land[i] { d_land[i] } else { -d_water[i] }).collect();

        // expozice: délka otevřené vody proti větru (fetch) za první pevninou, ve 3 směrech ±25°
        let w = [wind_dir_rad.cos(), wind_dir_rad.sin()];
        let ec = 2usize; // počítá se na každé druhé buňce
        let ne = n / ec;
        let mut exp_c = vec![0.0f32; ne * ne];
        let mut land_run_c = vec![0.0f32; ne * ne];
        let sample_h = |x: f32, z: f32| -> f32 {
            let gx = ((x - org) / SITE_CELL) as isize;
            let gz = ((z - org) / SITE_CELL) as isize;
            if gx < 0 || gz < 0 || gx >= n as isize || gz >= n as isize {
                return -30.0;
            }
            h[gz as usize * n + gx as usize]
        };
        for zc in 0..ne {
            for xc in 0..ne {
                let px = org + (xc as f32 * ec as f32 + 1.0) * SITE_CELL;
                let pz = org + (zc as f32 * ec as f32 + 1.0) * SITE_CELL;
                let mut e_sum = 0.0;
                let mut lr_sum = 0.0;
                for a in [-0.44f32, 0.0, 0.44] {
                    let (ca, sa) = (a.cos(), a.sin());
                    // směr proti větru
                    let ux = -(w[0] * ca - w[1] * sa);
                    let uz = -(w[0] * sa + w[1] * ca);
                    let step = 4.0;
                    let mut land_run = 0.0;
                    let mut water_run = 0.0;
                    let mut phase = 0; // 0 = přes pevninu k pobřeží, 1 = přes vodu
                    let mut s = 0.0;
                    while s < 700.0 {
                        let hv = sample_h(px + ux * s, pz + uz * s);
                        if phase == 0 {
                            if hv > TIDE_LINE_M {
                                land_run += step;
                            } else {
                                phase = 1;
                            }
                        }
                        if phase == 1 {
                            if hv > TIDE_LINE_M {
                                break;
                            }
                            water_run += step;
                        }
                        s += step;
                    }
                    e_sum += smoothstep(30.0, 350.0, water_run);
                    lr_sum += land_run;
                }
                exp_c[zc * ne + xc] = e_sum / 3.0;
                land_run_c[zc * ne + xc] = lr_sum / 3.0;
            }
        }
        let mut exposure = vec![0.0f32; n * n];
        let mut spray = vec![0.0f32; n * n];
        let mut salinity = vec![0.0f32; n * n];
        for z in 0..n {
            for x in 0..n {
                let i = z * n + x;
                let ci = (z / ec).min(ne - 1) * ne + (x / ec).min(ne - 1);
                let e = exp_c[ci];
                exposure[i] = e;
                if !land[i] {
                    // nad vodou: sprška z lámání vln roste s expozicí (závětrná laguna je klidná)
                    spray[i] = e;
                    salinity[i] = 35.0;
                } else {
                    // sprška z příboje: návětrná strana daleko do vnitrozemí, závětrná jen u čáry
                    let directional = e * (-land_run_c[ci] / 35.0).exp();
                    let local = 0.55 * (-tide_dist[i] / 9.0).exp();
                    let sp = (directional + local).min(1.0);
                    spray[i] = sp;
                    let tidal = 35.0 * (-(h[i] - TIDE_LINE_M).max(0.0) / 0.6).exp() * (-tide_dist[i] / 6.0).exp();
                    salinity[i] = (tidal + 4.0 * sp).min(40.0);
                }
            }
        }

        // DOČASNÉ: akumulace odtoku D8 (vlhká údolí) + sladkovodní čočka
        let mut order: Vec<usize> = (0..n * n).filter(|&i| land[i]).collect();
        order.sort_by(|&a, &b| h[b].partial_cmp(&h[a]).unwrap());
        let mut acc = vec![1.0f32; n * n];
        for &i in &order {
            let (x, z) = (i % n, i / n);
            let mut best = i;
            let mut bh = h[i];
            for dz in -1i32..=1 {
                for dx in -1i32..=1 {
                    let (xx, zz) = (x as i32 + dx, z as i32 + dz);
                    if xx < 0 || zz < 0 || xx >= n as i32 || zz >= n as i32 {
                        continue;
                    }
                    let j = zz as usize * n + xx as usize;
                    if h[j] < bh {
                        bh = h[j];
                        best = j;
                    }
                }
            }
            if best != i {
                let a = acc[i];
                acc[best] += a;
            }
        }
        let mut moisture = vec![1.0f32; n * n];
        let mut nutrients = vec![0.3f32; n * n];
        for i in 0..n * n {
            if !land[i] {
                continue;
            }
            // hladina sladkovodní čočky stoupá od pobřeží (~1 m hlava uprostřed ostrova)
            let table = (tide_dist[i] * 0.01).min(1.0);
            let depth = (h[i] - table).max(0.0);
            let lens = (-depth / 1.2).exp();
            let wet = smoothstep(3.0, 12.0, acc[i].log2());
            // 2200 mm srážek: půdy jsou většinu roku vlhké, písek u pláže vysychá
            let m = 0.3 + 0.4 * lens + 0.45 * wet - 0.25 * smoothstep(0.3, 1.0, slope[i]) - 0.15 * (-tide_dist[i] / 15.0).exp();
            moisture[i] = m.clamp(0.0, 1.0);
            let soil_age = smoothstep(15.0, 160.0, tide_dist[i]);
            nutrients[i] = (0.1 + 0.55 * soil_age + 0.2 * wet - 0.25 * rock[i]).clamp(0.0, 1.0);
        }
        SiteFields { n, size, h, slope, tide_dist, exposure, spray, salinity, moisture, nutrients, rock, wind_dir: w }
    }

    fn idx(&self, x: f32, z: f32) -> usize {
        let org = -self.size * 0.5;
        let gx = (((x - org) / SITE_CELL) as isize).clamp(0, self.n as isize - 1) as usize;
        let gz = (((z - org) / SITE_CELL) as isize).clamp(0, self.n as isize - 1) as usize;
        gz * self.n + gx
    }

    pub fn site(&self, x: f32, z: f32) -> Site {
        let i = self.idx(x, z);
        let h = self.h[i];
        let rock = self.rock[i];
        let exposure = self.exposure[i];
        let moisture = self.moisture[i];
        let td = self.tide_dist[i];
        let substrate = if h < -0.15 {
            if h > -1.8 && exposure < 0.45 { Substrate::Mud } else { Substrate::Seabed }
        } else if rock > 0.45 {
            Substrate::Rock
        } else if td < 35.0 && h < 3.5 {
            if exposure > 0.6 { Substrate::CoralRubble } else { Substrate::Sand }
        } else if moisture > 0.78 {
            Substrate::Mud
        } else if td > 70.0 {
            Substrate::Loam
        } else {
            Substrate::Sand
        };
        Site {
            h,
            slope: self.slope[i],
            tide_dist: td,
            exposure,
            spray: self.spray[i],
            salinity: self.salinity[i],
            moisture,
            nutrients: self.nutrients[i],
            rock,
            substrate,
        }
    }
}

/// Měkká příslušnost hodnoty k rozsahu: uvnitř 1, vně klesá k 0 na šířce `w`.
fn soft_range(v: f32, r: Range, w: f32) -> f32 {
    let w = w.max(1e-3);
    smoothstep(r.0 - w, r.0, v) * (1.0 - smoothstep(r.1, r.1 + w, v))
}

pub fn zone_membership(z: &Zone, s: &Site) -> f32 {
    let sw = |r: Range, min_w: f32, max_w: f32| (z.softness * (r.1 - r.0)).clamp(min_w, max_w);
    let m = soft_range(s.h, z.elevation_m, sw(z.elevation_m, 0.1, 0.4))
        * soft_range(s.tide_dist, z.tide_dist_m, sw(z.tide_dist_m, 1.5, 12.0))
        * soft_range(s.exposure, z.exposure, sw(z.exposure, 0.03, 0.1))
        * soft_range(s.rock, z.rock, sw(z.rock, 0.03, 0.1))
        * soft_range(s.moisture, z.moisture, sw(z.moisture, 0.03, 0.1));
    m * smoothstep(z.max_slope * 1.25, z.max_slope * 0.8, s.slope)
}

/// Nároky druhu na stanoviště 0..1 (bez zóny a početnosti).
pub fn habitat_fit(sp: &Species, s: &Site) -> f32 {
    let h = &sp.habitat;
    let wr = |r: Range, k: f32, min_w: f32, max_w: f32| (k * (r.1 - r.0)).clamp(min_w, max_w);
    let mut f = soft_range(s.h, h.elevation_m, wr(h.elevation_m, 0.12, 0.1, 0.3))
        * soft_range(s.tide_dist, h.tide_dist_m, wr(h.tide_dist_m, 0.12, 1.5, 8.0))
        * soft_range(s.moisture, h.soil_moisture, 0.06);
    f *= smoothstep(h.salt_spray + 0.15, h.salt_spray - 0.05, s.spray);
    f *= smoothstep(h.soil_salinity_max_ppt * 1.25 + 1.0, h.soil_salinity_max_ppt * 0.8, s.salinity);
    f *= smoothstep(h.max_slope * 1.3, h.max_slope * 0.8, s.slope);
    if !h.substrates.contains(&s.substrate) {
        f *= 0.12;
    }
    // živiny: náročné druhy na chudých půdách slábnou
    let need = match h.nutrients.n {
        Need::Low => 0.0,
        Need::Medium => 0.25,
        Need::High => 0.5,
    };
    f *= 0.4 + 0.6 * smoothstep(need - 0.25, need + 0.15, s.nutrients);
    f
}

#[derive(Clone, Copy, Debug)]
pub struct PlantInstance {
    pub species: u16,
    pub zone: u8,
    pub pos: [f32; 3],
    pub height: f32,
    pub trunk_diameter: f32,
    pub crown_radius: f32,
    /// náklon (vodorovný posun vrcholu / výška)
    pub lean: [f32; 2],
    pub age_yr: f32,
    pub seed: u32,
}

/// Hustotní pole jednoho druhu (pokryvnost 0..1 na buňku `res` m).
pub struct DensityField {
    pub species: u16,
    pub cover: Vec<u8>,
}

#[derive(Clone, Debug, Default)]
pub struct SpeciesStats {
    pub instances: usize,
    /// plocha pokrytá porostem (m²) – u hustotních polí
    pub cover_m2: f32,
    /// odhad počtu jedinců/trsů/výhonů z pokryvnosti a hustoty
    pub individuals: f64,
}

pub struct Vegetation {
    pub instances: Vec<PlantInstance>,
    pub fields: Vec<DensityField>,
    pub field_n: usize,
    pub field_res: f32,
    pub stats: Vec<SpeciesStats>,
    pub site: SiteFields,
}

// deterministický hash (splitmix64)
fn mix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}
fn rnd(seed: u64, a: u64, b: u64) -> f32 {
    (mix(seed ^ mix(a.wrapping_mul(0x1000_0000_01B3) ^ mix(b))) >> 40) as f32 / (1u64 << 24) as f32
}

/// Mřížka pro kontrolu rozestupů a stínu.
struct Hash {
    cell: f32,
    n: usize,
    org: f32,
    cells: Vec<Vec<u32>>,
}
impl Hash {
    fn new(size: f32, cell: f32) -> Hash {
        let n = (size / cell).ceil() as usize;
        Hash { cell, n, org: -size * 0.5, cells: vec![Vec::new(); n * n] }
    }
    fn key(&self, x: f32, z: f32) -> (isize, isize) {
        (((x - self.org) / self.cell).floor() as isize, ((z - self.org) / self.cell).floor() as isize)
    }
    fn insert(&mut self, x: f32, z: f32, i: u32) {
        let (a, b) = self.key(x, z);
        if a >= 0 && b >= 0 && (a as usize) < self.n && (b as usize) < self.n {
            self.cells[b as usize * self.n + a as usize].push(i);
        }
    }
    fn near(&self, x: f32, z: f32, r: f32, out: &mut Vec<u32>) {
        out.clear();
        let (a0, b0) = self.key(x - r, z - r);
        let (a1, b1) = self.key(x + r, z + r);
        for b in b0.max(0)..=b1.min(self.n as isize - 1) {
            for a in a0.max(0)..=a1.min(self.n as isize - 1) {
                out.extend_from_slice(&self.cells[b as usize * self.n + a as usize]);
            }
        }
    }
}

/// Relativní světlo pod korunami již umístěných vyšších rostlin.
fn light_at(inst: &[PlantInstance], hash: &Hash, x: f32, z: f32, h: f32, buf: &mut Vec<u32>) -> f32 {
    hash.near(x, z, 14.0, buf);
    let mut light = 1.0f32;
    for &j in buf.iter() {
        let p = &inst[j as usize];
        if p.height <= h {
            continue;
        }
        let cx = p.pos[0] + p.lean[0] * p.height;
        let cz = p.pos[2] + p.lean[1] * p.height;
        let d2 = (cx - x).powi(2) + (cz - z).powi(2);
        let r2 = p.crown_radius * p.crown_radius;
        if d2 < r2 {
            light *= 1.0 - 0.7 * (1.0 - d2 / r2);
        }
    }
    light
}

/// Rozmístí vegetaci. Deterministické pro stejný terén, flóru a `seed`.
pub fn place_vegetation(terrain: &Terrain, flora: &Flora, seed: u32) -> Vegetation {
    let t0 = std::time::Instant::now();
    let biome = &flora.biome;
    let site = SiteFields::compute(terrain, biome.trade_wind_dir_rad);
    let size = terrain.size;
    let org = -size * 0.5;
    let seed64 = mix(seed as u64 ^ 0x7E44A);

    // druhy biomu: (index druhu, početnost, zóny)
    struct Entry {
        sp: usize,
        abundance: f32,
        zones: Vec<usize>,
    }
    let mut entries: Vec<Entry> = biome
        .entries
        .iter()
        .filter_map(|e| {
            let i = flora.index_of(&e.species)?;
            let s = &flora.species[i];
            let names = if e.zones.is_empty() { &s.distribution.zones } else { &e.zones };
            let zones = names.iter().filter_map(|z| flora.zone_index(z)).collect();
            Some(Entry { sp: i, abundance: e.abundance, zones })
        })
        .collect();
    let suit = |e: &Entry, st: &Site| -> (f32, usize) {
        let sp = &flora.species[e.sp];
        let mut zm = 0.0;
        let mut zi = 0;
        for &z in &e.zones {
            let m = zone_membership(&flora.zones[z], st);
            if m > zm {
                zm = m;
                zi = z;
            }
        }
        if zm <= 0.0 {
            return (0.0, zi);
        }
        (zm * habitat_fit(sp, st) * e.abundance, zi)
    };
    let cluster = |s: &Species, x: f32, z: f32, k: u64| -> f32 {
        let d = &s.distribution;
        let f = 1.0 / d.cluster_radius_m.max(1.0);
        let b = fbm2(x * f + k as f32 * 13.1, z * f - k as f32 * 7.7, 3);
        (1.0 - d.cluster_prob) + d.cluster_prob * 2.6 * smoothstep(0.42, 0.72, b)
    };

    // ---------------------------------------------------------------- instance
    let mut inst_entries: Vec<&Entry> = entries.iter().filter(|e| flora.species[e.sp].form.kind.is_instance()).collect();
    inst_entries.sort_by(|a, b| {
        let ha = flora.species[a.sp].form.height_m.1;
        let hb = flora.species[b.sp].form.height_m.1;
        hb.partial_cmp(&ha).unwrap().then(a.sp.cmp(&b.sp))
    });
    let step_of = |s: &Species| (s.distribution.min_spacing_m * 0.8).max(1.2);
    // 1. průchod: očekávaný počet bez stínu a rozestupů -> globální měřítko kvůli stropu
    let mut expected = 0.0f64;
    for e in &inst_entries {
        let s = &flora.species[e.sp];
        let step = step_of(s);
        let n = (size / step) as usize;
        let k = e.sp as u64;
        let mut sum = 0.0f64;
        let stride = 2; // řídký odhad
        for gz in (0..n).step_by(stride) {
            for gx in (0..n).step_by(stride) {
                let x = org + (gx as f32 + 0.5) * step;
                let z = org + (gz as f32 + 0.5) * step;
                let st = site.site(x, z);
                let (w, _) = suit(e, &st);
                if w > 0.0 {
                    sum += (s.distribution.density_per_100m2 / 100.0 * step * step * w * cluster(s, x, z, k)).min(1.0) as f64;
                }
            }
        }
        expected += sum * (stride * stride) as f64;
    }
    let cap = biome.instance_cap;
    // rozestupy a stín odfiltrují zhruba třetinu kandidátů
    let scale = if expected * 0.7 > cap as f64 { (cap as f64 / (expected * 0.7)) as f32 } else { 1.0 };

    let max_spacing = flora.species.iter().map(|s| s.distribution.min_spacing_m).fold(0.0, f32::max);
    let mut scale = scale;
    let mut buf = Vec::new();
    let (mut instances, mut hash, mut stats);
    let mut attempt = 0;
    loop {
    instances = Vec::<PlantInstance>::new();
    hash = Hash::new(size, 8.0);
    stats = vec![SpeciesStats::default(); flora.species.len()];
    let mut palm_cells = vec![0u8; crate::gen::PALM_GRID * crate::gen::PALM_GRID];
    let mut capped = false;
    'species: for e in &inst_entries {
        let s = &flora.species[e.sp];
        let f = &s.form;
        let d = &s.distribution;
        let step = step_of(s);
        let n = (size / step) as usize;
        let k = e.sp as u64;
        for gz in 0..n {
            for gx in 0..n {
                if instances.len() >= cap {
                    capped = true;
                    break 'species;
                }
                let ci = (gz * n + gx) as u64;
                let x = org + (gx as f32 + rnd(seed64, k, ci * 4)) * step;
                let z = org + (gz as f32 + rnd(seed64, k, ci * 4 + 1)) * step;
                let mut st = site.site(x, z);
                st.h = terrain.height_at(x, z);
                let (w, zi) = suit(e, &st);
                if w <= 0.002 {
                    continue;
                }
                let p = d.density_per_100m2 / 100.0 * step * step * w * cluster(s, x, z, k) * scale;
                if rnd(seed64, k, ci * 4 + 2) >= p {
                    continue;
                }
                // velikost podle věku a kvality stanoviště
                let u = rnd(seed64, k, ci * 4 + 3);
                let lf = &s.life;
                let juvenile = u < 0.15;
                let age = if juvenile {
                    lf.maturity_yr.max(1.0) * (0.25 + u / 0.15 * 0.75)
                } else {
                    lf.maturity_yr + (lf.lifespan_yr - lf.maturity_yr) * ((u - 0.15) / 0.85).powf(1.6)
                };
                let quality = 0.7 + 0.3 * w.min(1.0);
                let r2 = rnd(seed64, k ^ 0x55, ci);
                let mut height = f.height_m.0 + (f.height_m.1 - f.height_m.0) * (0.25 + 0.75 * r2) * quality;
                if juvenile {
                    height *= (age / lf.maturity_yr.max(1.0)).clamp(0.2, 1.0);
                }
                let gscale = height / f.height_m.1.max(0.01);
                let crown = (f.crown_radius_m.0 + (f.crown_radius_m.1 - f.crown_radius_m.0) * r2) * gscale.sqrt();
                let trunk = (f.trunk_diameter_m.0 + (f.trunk_diameter_m.1 - f.trunk_diameter_m.0) * r2) * gscale.sqrt();
                // stín od vyšších rostlin
                let light = light_at(&instances, &hash, x, z, height, &mut buf);
                if light < s.habitat.min_rel_light * (0.8 + 0.4 * rnd(seed64, k ^ 0x77, ci)) {
                    continue;
                }
                // rozestupy
                hash.near(x, z, max_spacing, &mut buf);
                let ok = buf.iter().all(|&j| {
                    let o = &instances[j as usize];
                    let os = &flora.species[o.species as usize];
                    let min_d = 0.5 * (d.min_spacing_m + os.distribution.min_spacing_m) * if o.species as usize == e.sp { 1.0 } else { 0.6 };
                    (o.pos[0] - x).powi(2) + (o.pos[2] - z).powi(2) >= min_d * min_d
                });
                if !ok {
                    continue;
                }
                // náklon: po větru a k moři, víc na exponovaných místech
                let rl = rnd(seed64, k ^ 0x99, ci);
                let ra = (rnd(seed64, k ^ 0xAA, ci) - 0.5) * 1.6;
                let i0 = site.idx(x, z);
                let (gxs, gzs) = {
                    let nn = site.n;
                    let (ix, iz) = (i0 % nn, i0 / nn);
                    let l = site.tide_dist[iz * nn + ix.saturating_sub(1)] - site.tide_dist[iz * nn + (ix + 1).min(nn - 1)];
                    let m = site.tide_dist[iz.saturating_sub(1) * nn + ix] - site.tide_dist[(iz + 1).min(nn - 1) * nn + ix];
                    (l, m)
                };
                let gl = (gxs * gxs + gzs * gzs).sqrt().max(1e-4);
                let (seaward_x, seaward_z) = (gxs / gl, gzs / gl);
                let wx = site.wind_dir[0] * 0.5 + seaward_x * 0.5;
                let wz = site.wind_dir[1] * 0.5 + seaward_z * 0.5;
                let (ca, sa) = (ra.cos(), ra.sin());
                let amount = f.lean_max * (0.15 + 0.85 * rl * rl) * (0.35 + 0.65 * st.exposure.max(st.spray)) * (0.5 + 0.5 * f.wind_response);
                let lean = [(wx * ca - wz * sa) * amount, (wx * sa + wz * ca) * amount];
                let mut y = terrain.height_at(x, z);
                if f.kind == FormKind::Palm {
                    // renderer: strop palem na buňku mřížky trasování (gen::PALM_PER_CELL)
                    height = height.clamp(4.0, 13.0);
                    let cx = x + lean[0] * height * 0.5;
                    let cz = z + lean[1] * height * 0.5;
                    let r = height * 0.55 + 5.5 + 0.5;
                    let pg = crate::gen::PALM_GRID as isize;
                    let pc = crate::gen::PALM_CELL;
                    let x0 = ((cx - r - org) / pc).floor().max(0.0) as isize;
                    let x1 = (((cx + r - org) / pc).floor() as isize).min(pg - 1);
                    let z0 = ((cz - r - org) / pc).floor().max(0.0) as isize;
                    let z1 = (((cz + r - org) / pc).floor() as isize).min(pg - 1);
                    let mut full = false;
                    for a in z0..=z1 {
                        for b in x0..=x1 {
                            if palm_cells[(a * pg + b) as usize] as usize >= crate::gen::PALM_PER_CELL {
                                full = true;
                            }
                        }
                    }
                    if full {
                        continue;
                    }
                    for a in z0..=z1 {
                        for b in x0..=x1 {
                            palm_cells[(a * pg + b) as usize] += 1;
                        }
                    }
                    y -= 0.15;
                }
                let idx = instances.len() as u32;
                instances.push(PlantInstance {
                    species: e.sp as u16,
                    zone: zi as u8,
                    pos: [x, y, z],
                    height,
                    trunk_diameter: trunk,
                    crown_radius: crown,
                    lean,
                    age_yr: age,
                    seed: (mix(seed64 ^ ci ^ (k << 32)) >> 32) as u32,
                });
                hash.insert(x, z, idx);
                stats[e.sp].instances += 1;
            }
        }
    }
    // strop zasáhl – všechny druhy dostanou stejně menší hustotu, ať nezmizí nejmenší keře
    attempt += 1;
    if !capped || attempt >= 6 {
        break;
    }
    scale *= 0.78;
    }

    // ---------------------------------------------------------------- hustotní pole
    let res = biome.field_res_m.max(1.0);
    let fnn = (size / res) as usize;
    // světlo pod korunami na mřížce polí
    let mut canopy = vec![1.0f32; fnn * fnn];
    for z in 0..fnn {
        for x in 0..fnn {
            let wx = org + (x as f32 + 0.5) * res;
            let wz = org + (z as f32 + 0.5) * res;
            canopy[z * fnn + x] = light_at(&instances, &hash, wx, wz, 0.5, &mut buf);
        }
    }
    entries.retain(|e| !flora.species[e.sp].form.kind.is_instance());
    let mut fields = Vec::new();
    for e in &entries {
        let s = &flora.species[e.sp];
        let k = e.sp as u64;
        let mut cover = vec![0u8; fnn * fnn];
        let mut area = 0.0f32;
        for z in 0..fnn {
            for x in 0..fnn {
                let wx = org + (x as f32 + 0.5) * res;
                let wz = org + (z as f32 + 0.5) * res;
                let mut st = site.site(wx, wz);
                st.h = terrain.height_at(wx, wz); // přesná výška (pole stanoviště má buňku 2 m)
                let (w, _) = suit(e, &st);
                if w <= 0.0 {
                    continue;
                }
                let light = canopy[z * fnn + x];
                let shade = smoothstep(s.habitat.min_rel_light - 0.1, s.habitat.min_rel_light + 0.15, light);
                let c = (w * cluster(s, wx, wz, k) * shade).clamp(0.0, 1.0);
                if c > 0.02 {
                    cover[z * fnn + x] = (c * 255.0) as u8;
                    area += c * res * res;
                }
            }
        }
        stats[e.sp].cover_m2 = area;
        stats[e.sp].individuals = area as f64 * s.distribution.density_per_100m2 as f64 / 100.0;
        fields.push(DensityField { species: e.sp as u16, cover });
    }
    log::info!(
        "vegetace rozmistena za {:.2} s: {} instanci (strop {}), {} hustotnich poli",
        t0.elapsed().as_secs_f32(),
        instances.len(),
        cap,
        fields.len()
    );
    Vegetation { instances, fields, field_n: fnn, field_res: res, stats, site }
}

impl Vegetation {
    /// Kokosové palmy jako instance stávajícího SDF rendereru (`gen::Palm`).
    pub fn palms(&self, flora: &Flora) -> Vec<crate::gen::Palm> {
        self.instances
            .iter()
            .filter(|p| flora.species[p.species as usize].form.kind == FormKind::Palm)
            .map(|p| {
                let s = &flora.species[p.species as usize];
                // délka listu: renderer kreslí vodorovný průmět listu (prověšený list je kratší)
                let leaf = s.form.leaf.length_m.0 + (s.form.leaf.length_m.1 - s.form.leaf.length_m.0) * ((p.seed & 0xFFFF) as f32 / 65535.0);
                // mladé palmy (pod věkem dospělosti) mají kratší listy
                let age_k = (p.age_yr / s.life.maturity_yr.max(1.0)).clamp(0.6, 1.0);
                crate::gen::Palm {
                    base: p.pos,
                    height: p.height,
                    lean: p.lean,
                    seed: (p.seed >> 16) as f32 / 65535.0 * std::f32::consts::TAU,
                    frond: (leaf * 0.85 * age_k).clamp(3.2, 5.2),
                }
            })
            .collect()
    }

    /// Souhrn do logu: počty podle druhů a zón a plán vykreslení ostatních forem.
    pub fn log_summary(&self, flora: &Flora) {
        let mut by_zone = vec![0usize; flora.zones.len()];
        for p in &self.instances {
            by_zone[p.zone as usize] += 1;
        }
        for (z, c) in flora.zones.iter().zip(&by_zone) {
            log::info!("  zona {:<14} {:>5} instanci", z.id, c);
        }
        let mut rows: Vec<(usize, &SpeciesStats)> = self.stats.iter().enumerate().filter(|(_, s)| s.instances > 0 || s.cover_m2 > 0.0).collect();
        rows.sort_by(|a, b| b.1.instances.cmp(&a.1.instances).then(b.1.cover_m2.partial_cmp(&a.1.cover_m2).unwrap()));
        for (i, st) in rows {
            let s = &flora.species[i];
            let render = match s.form.kind {
                FormKind::Palm => "vykresleno (SDF palmy)",
                // TODO(F1): vykreslení dalších forem – viz docs/flora.md, „Plán vykreslení“
                _ if s.form.kind.is_instance() => "TODO: SDF podle formy v mrizce bunek",
                _ => "TODO: hustotni pole -> instancovane trsy/karty",
            };
            if st.instances > 0 {
                log::info!("  {:<28} {:<9} {:>5} instanci  [{}]", s.id, s.form.kind.key(), st.instances, render);
            } else {
                log::info!("  {:<28} {:<9} {:>8.0} m² pokryvu, ~{:.0} jedincu  [{}]", s.id, s.form.kind.key(), st.cover_m2, st.individuals, render);
            }
        }
    }
}

impl Vegetation {
    /// Mapa pokryvu půdy pro renderer terénu (`field_n`², RGBA8):
    /// r = trávy, šáchory a byliny (pod vodou mořské trávy a řasy), g = plazivky a liány na písku,
    /// b = opad a stín pod korunami,
    /// a = vlhkost půdy (DOČASNÉ pole stanoviště).
    pub fn ground_map(&self, flora: &Flora) -> Vec<[u8; 4]> {
        let n = self.field_n;
        let res = self.field_res;
        let org = -self.site.size * 0.5;
        let mut grass = vec![0.0f32; n * n];
        let mut creep = vec![0.0f32; n * n];
        for f in &self.fields {
            let kind = flora.species[f.species as usize].form.kind;
            let dst = match kind {
                // mořské trávy a řasy leží pod vodou, trávy na souši – nepřekrývají se, sdílí kanál r
                FormKind::Grass | FormKind::Sedge | FormKind::Herb | FormKind::Fern | FormKind::Seagrass | FormKind::Alga => &mut grass,
                FormKind::Creeper | FormKind::Liana => &mut creep,
                _ => continue,
            };
            for (d, &c) in dst.iter_mut().zip(&f.cover) {
                // pokryvnosti se skládají jako nezávislé vrstvy
                *d = 1.0 - (1.0 - *d) * (1.0 - c as f32 / 255.0);
            }
        }
        let mut litter = vec![0.0f32; n * n];
        for p in &self.instances {
            let cx = p.pos[0] + p.lean[0] * p.height;
            let cz = p.pos[2] + p.lean[1] * p.height;
            let r = p.crown_radius * 1.15;
            let x0 = (((cx - r - org) / res).floor().max(0.0)) as usize;
            let x1 = (((cx + r - org) / res).ceil() as usize).min(n - 1);
            let z0 = (((cz - r - org) / res).floor().max(0.0)) as usize;
            let z1 = (((cz + r - org) / res).ceil() as usize).min(n - 1);
            for z in z0..=z1 {
                for x in x0..=x1 {
                    let wx = org + (x as f32 + 0.5) * res;
                    let wz = org + (z as f32 + 0.5) * res;
                    let d2 = ((wx - cx).powi(2) + (wz - cz).powi(2)) / (r * r);
                    if d2 < 1.0 {
                        let i = z * n + x;
                        litter[i] = 1.0 - (1.0 - litter[i]) * (1.0 - 0.8 * (1.0 - d2));
                    }
                }
            }
        }
        (0..n * n)
            .map(|i| {
                let x = org + ((i % n) as f32 + 0.5) * res;
                let z = org + ((i / n) as f32 + 0.5) * res;
                let m = self.site.site(x, z).moisture;
                let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                [q(grass[i]), q(creep[i]), q(litter[i]), q(m)]
            })
            .collect()
    }
}

/// Mřížka trasování ostatních rostlin (musí odpovídat QG/QCS/QPC v scene.wgsl).
pub const PLANT_GRID: usize = 64;
pub const PLANT_CELL: f32 = 16.0;
pub const PLANT_PER_CELL: usize = 24;

impl Vegetation {
    /// Data pro SDF renderer ostatních forem (strom, keř, pandán, mangrove): 5× vec4 na instanci
    /// a mřížka buněk `[počet, indexy…]`. Vrací i počet zahozených zápisů při přeplnění buňky.
    pub fn render_plants(&self, flora: &Flora) -> (Vec<[f32; 4]>, Vec<u32>, usize) {
        let mut data: Vec<[f32; 4]> = Vec::new();
        let mut cells = vec![0u32; PLANT_GRID * PLANT_GRID * (PLANT_PER_CELL + 1)];
        let org = -self.site.size * 0.5;
        let mut dropped = 0usize;
        let avg = |a: Rgb, b: Rgb| [(a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5, (a.2 + b.2) * 0.5];
        let mut n = 0u32;
        // nejdřív vyšší rostliny, aby se při přeplnění buňky zahodily nejmenší keře
        let mut order: Vec<&PlantInstance> = self.instances.iter().collect();
        order.sort_by(|a, b| b.height.partial_cmp(&a.height).unwrap());
        for p in order {
            let s = &flora.species[p.species as usize];
            let form = match s.form.kind {
                FormKind::Tree => 1.0,
                FormKind::Shrub => 2.0,
                FormKind::Pandan => 3.0,
                FormKind::Mangrove => 4.0,
                _ => continue, // palmy kreslí vlastní SDF
            };
            let leaf = avg(s.appearance.leaf_rgb.0, s.appearance.leaf_rgb.1);
            let bark = avg(s.appearance.bark_rgb.0, s.appearance.bark_rgb.1);
            let seed = (p.seed & 0xFFFF) as f32 / 65535.0 * 6.283;
            // začátek koruny a zploštění podle architektury (Aubréville = patrová plochá koruna)
            let (cb, flat) = match (s.form.kind, s.form.architecture.as_str()) {
                (FormKind::Pandan, _) => (0.85, 1.0),
                (FormKind::Mangrove, _) => (0.45, 0.9),
                (_, "Aubréville") => (0.55, 0.55),
                (_, "Massart") => (0.3, 1.6),
                _ => (0.45, 1.0),
            };
            let i = n;
            data.push([p.pos[0], p.pos[1] - 0.05, p.pos[2], p.height]);
            data.push([p.lean[0] * 0.6, p.lean[1] * 0.6, p.crown_radius.max(0.4), (p.trunk_diameter * 0.5).max(0.03)]);
            data.push([leaf[0], leaf[1], leaf[2], s.appearance.leaf_transmittance]);
            data.push([bark[0], bark[1], bark[2], form]);
            data.push([seed, cb, flat, 0.0]);
            n += 1;
            // stopa v mřížce: koule kolem rostliny
            let cx = p.pos[0] + p.lean[0] * 0.6 * p.height * 0.6;
            let cz = p.pos[2] + p.lean[1] * 0.6 * p.height * 0.6;
            let r = (p.height * 0.6).max(p.crown_radius) + p.crown_radius * 0.4 + 0.6;
            let x0 = ((cx - r - org) / PLANT_CELL).floor().max(0.0) as usize;
            let x1 = (((cx + r - org) / PLANT_CELL).floor() as usize).min(PLANT_GRID - 1);
            let z0 = ((cz - r - org) / PLANT_CELL).floor().max(0.0) as usize;
            let z1 = (((cz + r - org) / PLANT_CELL).floor() as usize).min(PLANT_GRID - 1);
            for z in z0..=z1 {
                for x in x0..=x1 {
                    let b = (z * PLANT_GRID + x) * (PLANT_PER_CELL + 1);
                    let c = cells[b] as usize;
                    if c < PLANT_PER_CELL {
                        cells[b + 1 + c] = i;
                        cells[b] += 1;
                    } else {
                        dropped += 1;
                    }
                }
            }
        }
        if data.is_empty() {
            data.extend_from_slice(&[[0.0; 4]; 5]);
        }
        (data, cells, dropped)
    }
}

impl Vegetation {
    /// Druhá mapa pokryvu (RGBA8, `field_n`²): r = kapradiny, g = byliny (růžice),
    /// b = barva květů převládající plazivky (0 bez květů, 0,33 žlutá, 0,66 fialová/růžová), a = rezerva.
    pub fn ground_map2(&self, flora: &Flora) -> Vec<[u8; 4]> {
        let n = self.field_n;
        let mut fern = vec![0.0f32; n * n];
        let mut herb = vec![0.0f32; n * n];
        let mut best = vec![(0u8, 0u8); n * n]; // (pokryv, barva) převládající plazivky
        for f in &self.fields {
            let s = &flora.species[f.species as usize];
            match s.form.kind {
                FormKind::Fern => {
                    for (d, &c) in fern.iter_mut().zip(&f.cover) {
                        *d = 1.0 - (1.0 - *d) * (1.0 - c as f32 / 255.0);
                    }
                }
                FormKind::Herb => {
                    for (d, &c) in herb.iter_mut().zip(&f.cover) {
                        *d = 1.0 - (1.0 - *d) * (1.0 - c as f32 / 255.0);
                    }
                }
                FormKind::Creeper => {
                    let code = match s.appearance.flower_rgb {
                        Some((r, g, b)) if b > 0.35 && r > g => 168u8, // fialová / růžová
                        Some((r, g, _)) if r > 0.5 && g > 0.4 => 84u8,  // žlutá
                        _ => 0u8,
                    };
                    for (d, &c) in best.iter_mut().zip(&f.cover) {
                        if c > d.0 {
                            *d = (c, code);
                        }
                    }
                }
                _ => {}
            }
        }
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        (0..n * n).map(|i| [q(fern[i]), q(herb[i]), best[i].1, 0]).collect()
    }
}
