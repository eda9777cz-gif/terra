//! Fauna – první vlna: krab duch (*Ocypode*) na pláži. Návrh celé fauny: `docs/fauna.md`.
//!
//! Data druhu z `data/fauna/species/*.ron` (zdroje, odhady). Jedinci se generují deterministicky
//! v buňkách kolem hráče podle hustoty a stanoviště (suchý písek horní pláže), každý má svou noru.
//! Chování: noční aktivita, toulání kolem nory, vlhčení žaber v příboji, útěk bokem do nory před
//! hráčem (rychlost podle velikosti, max. 2,1 m/s – Burrows & Hoyle 1973), schování v noře.
//! Tělo se generuje procedurálně každý snímek (krunýř, oči na stopkách, 4 páry nohou, klepeta)
//! s krokovým cyklem: trojnožka při chůzi, při sprintu jen 1. a 2. pár nohou.

use crate::body::{ik2, limb};
use crate::eco::shape::{blob, PlantMesh};
use crate::gen::Terrain;
use glam::Vec3;
use serde::Deserialize;

// Datový model nese i pole pro budoucí systémy (názvy pro UI, barvy pro shader, citace pro dokumentaci).

pub const MAT_SHELL: u32 = 7;

#[derive(Debug, Clone, Deserialize)]
pub enum BodyPlan {
    Decapod,
    Pagurid,
    Bird,
    Fish,
    Tetrapod,
    Cephalopod,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize)]
pub struct FSource {
    pub key: String,
    pub cite: String,
    pub url: String,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize)]
pub struct FEstimate {
    pub field: String,
    pub odhad: bool,
    pub reason: String,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize)]
pub struct CrabColors {
    pub carapace: (f32, f32, f32),
    pub legs: (f32, f32, f32),
    pub claws: (f32, f32, f32),
    pub eyes: (f32, f32, f32),
}

#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize)]
pub struct AnimalSpecies {
    pub id: String,
    pub latin: String,
    pub name_cs: String,
    pub name_en: String,
    pub family: String,
    pub body_plan: BodyPlan,
    pub sources: Vec<FSource>,
    pub estimates: Vec<FEstimate>,
    pub carapace_width_m: (f32, f32),
    pub max_speed_m_s: f32,
    pub walk_speed_m_s: f32,
    pub max_leg_freq_hz: f32,
    pub nocturnal: bool,
    /// podíl jedinců aktivních ve dne (mladí krabi nevydrží dlouho v noře)
    pub day_active_frac: f32,
    pub flee_distance_m: f32,
    pub density_per_100m2: f32,
    pub elevation_m: (f32, f32),
    pub colors: CrabColors,
}

impl AnimalSpecies {
    pub fn validate(&self) -> Vec<String> {
        let mut e = Vec::new();
        if self.sources.is_empty() {
            e.push(format!("{}: chybi zdroje", self.id));
        }
        if self.estimates.iter().any(|x| !x.odhad || x.reason.is_empty()) {
            e.push(format!("{}: odhad bez oznaceni nebo duvodu", self.id));
        }
        if !(self.carapace_width_m.0 > 0.0 && self.carapace_width_m.0 <= self.carapace_width_m.1) {
            e.push(format!("{}: rozmer krunyre", self.id));
        }
        if self.max_speed_m_s <= self.walk_speed_m_s || self.max_leg_freq_hz <= 0.0 {
            e.push(format!("{}: rychlosti", self.id));
        }
        e
    }
}

pub fn load_species() -> Result<Vec<AnimalSpecies>, String> {
    let dirs = [std::path::PathBuf::from("data/fauna/species"), std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("data/fauna/species")];
    let dir = dirs.iter().find(|d| d.exists()).ok_or("slozka data/fauna/species nenalezena")?;
    let mut out = Vec::new();
    let mut files: Vec<_> = std::fs::read_dir(dir).map_err(|e| e.to_string())?.filter_map(|e| e.ok().map(|e| e.path())).collect();
    files.sort();
    for f in files {
        if f.extension().map(|x| x == "ron").unwrap_or(false) {
            let t = std::fs::read_to_string(&f).map_err(|e| e.to_string())?;
            out.push(ron::from_str::<AnimalSpecies>(&t).map_err(|e| format!("{}: {e}", f.display()))?);
        }
    }
    Ok(out)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum CrabState {
    InBurrow,
    Wander,
    ToSurf,
    Flee,
}

#[derive(Clone, Debug)]
pub struct Crab {
    pub cell: (i32, i32),
    pub pos: Vec3,
    pub burrow: Vec3,
    /// směr osy těla (kam „kouká“); krab se pohybuje bokem, kolmo na ni
    pub heading: f32,
    pub width: f32,
    pub state: CrabState,
    pub timer: f32,
    pub target: Vec3,
    pub speed: f32,
    pub phase: f32,
    pub seed: u32,
    pub big_right: bool,
    pub wet: f32,
    /// ústí nory je otištěné do mapy deformace písku
    pub stamped: bool,
}

fn hash(a: i32, b: i32, k: u32) -> f32 {
    let mut h = (a as u32).wrapping_mul(0x9E37_79B1) ^ (b as u32).wrapping_mul(0x85EB_CA77) ^ k.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    (h & 0xFF_FFFF) as f32 / 16_777_216.0
}

const CELL: f32 = 6.0;
const RADIUS: f32 = 45.0;

pub struct Fauna {
    pub species: Vec<AnimalSpecies>,
    pub crabs: Vec<Crab>,
    rng: u64,
}

impl Fauna {
    pub fn new() -> Fauna {
        let species = match load_species() {
            Ok(s) => s,
            Err(e) => {
                log::error!("fauna: {e}");
                Vec::new()
            }
        };
        for s in &species {
            for e in s.validate() {
                log::warn!("fauna: {e}");
            }
        }
        log::info!("fauna: {} druhu", species.len());
        Fauna { species, crabs: Vec::new(), rng: 0x1234_5678 }
    }

    fn rand(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 40) as f32 / (1u64 << 24) as f32
    }

    fn crab_species(&self) -> Option<&AnimalSpecies> {
        self.species.iter().find(|s| matches!(s.body_plan, BodyPlan::Decapod))
    }

    /// Doplní jedince v buňkách kolem hráče a odebere vzdálené (deterministicky podle buňky).
    fn populate(&mut self, terrain: &Terrain, center: Vec3) {
        let Some(sp) = self.crab_species().cloned() else { return };
        self.crabs.retain(|c| (c.burrow - center).length() < RADIUS + CELL);
        let r = (RADIUS / CELL).ceil() as i32;
        let (cx, cz) = ((center.x / CELL).floor() as i32, (center.z / CELL).floor() as i32);
        for dz in -r..=r {
            for dx in -r..=r {
                let cell = (cx + dx, cz + dz);
                let cc = Vec3::new((cell.0 as f32 + 0.5) * CELL, 0.0, (cell.1 as f32 + 0.5) * CELL);
                if (cc - center).length() > RADIUS || self.crabs.iter().any(|c| c.cell == cell) {
                    continue;
                }
                let expected = sp.density_per_100m2 * CELL * CELL / 100.0;
                let n = (expected + hash(cell.0, cell.1, 1)).floor() as i32;
                for k in 0..n {
                    let x = (cell.0 as f32 + hash(cell.0, cell.1, 10 + k as u32)) * CELL;
                    let z = (cell.1 as f32 + hash(cell.0, cell.1, 20 + k as u32)) * CELL;
                    let y = terrain.height_at(x, z);
                    if y < sp.elevation_m.0 || y > sp.elevation_m.1 || terrain.rock_at(x, z) > 0.3 {
                        continue;
                    }
                    let w = sp.carapace_width_m.0 + (sp.carapace_width_m.1 - sp.carapace_width_m.0) * hash(cell.0, cell.1, 30 + k as u32);
                    let b = Vec3::new(x, y, z);
                    self.crabs.push(Crab {
                        cell,
                        pos: b,
                        burrow: b,
                        heading: hash(cell.0, cell.1, 40 + k as u32) * std::f32::consts::TAU,
                        width: w,
                        state: CrabState::InBurrow,
                        timer: 2.0 + 20.0 * hash(cell.0, cell.1, 50 + k as u32),
                        target: b,
                        speed: 0.0,
                        phase: 0.0,
                        seed: (hash(cell.0, cell.1, 60 + k as u32) * 1e6) as u32,
                        big_right: hash(cell.0, cell.1, 70 + k as u32) > 0.5,
                        wet: 1.0,
                        stamped: false,
                    });
                }
            }
        }
    }

    /// Krok simulace. `sun_y` = výška slunce (aktivita v noci), hráč = poloha a rychlost.
    pub fn step(&mut self, dt: f32, terrain: &Terrain, player: Vec3, player_speed: f32, sun_y: f32) {
        self.populate(terrain, player);
        let Some(sp) = self.crab_species().cloned() else { return };
        let night = (-sun_y * 8.0 + 0.5).clamp(0.0, 1.0);
        let active_frac = if sp.nocturnal { sp.day_active_frac + (1.0 - sp.day_active_frac) * night } else { 1.0 };
        let mut crabs = std::mem::take(&mut self.crabs);
        for c in crabs.iter_mut() {
            let to_player = player - c.pos;
            let dp = Vec3::new(to_player.x, 0.0, to_player.z).length();
            // úniková vzdálenost roste s rychlostí hráče (běžící člověk vyplaší dřív)
            let flee_d = sp.flee_distance_m * (1.0 + 0.25 * player_speed);
            let active = hash(c.cell.0, c.cell.1, c.seed) < active_frac;
            c.timer -= dt;
            c.wet = (c.wet - dt / 240.0).max(0.0);
            match c.state {
                CrabState::InBurrow => {
                    c.speed = 0.0;
                    if c.timer <= 0.0 {
                        if active && dp > flee_d * 1.4 {
                            c.state = CrabState::Wander;
                            c.pos = c.burrow;
                            c.timer = 2.0;
                        } else {
                            c.timer = 5.0 + 10.0 * self.rand();
                        }
                    }
                }
                CrabState::Wander | CrabState::ToSurf => {
                    if dp < flee_d {
                        c.state = CrabState::Flee;
                    } else if c.state == CrabState::Wander && c.wet < 0.2 {
                        // žábry je potřeba navlhčit: cesta k čáře vody (k nižšímu terénu)
                        let mut best = c.pos;
                        for k in 0..12 {
                            let a = k as f32 / 12.0 * std::f32::consts::TAU;
                            let p = c.pos + Vec3::new(a.cos(), 0.0, a.sin()) * 8.0;
                            if terrain.height_at(p.x, p.z) < terrain.height_at(best.x, best.z) {
                                best = p;
                            }
                        }
                        c.target = best;
                        c.state = CrabState::ToSurf;
                    } else if c.timer <= 0.0 {
                        if !active && c.state == CrabState::Wander {
                            c.target = c.burrow;
                        } else {
                            let a = self.rand() * std::f32::consts::TAU;
                            let r = 0.5 + 3.5 * self.rand();
                            c.target = c.burrow + Vec3::new(a.cos(), 0.0, a.sin()) * r;
                        }
                        c.timer = 1.5 + 4.0 * self.rand();
                    }
                    let d = c.target - c.pos;
                    let dist = Vec3::new(d.x, 0.0, d.z).length();
                    let want = if dist > 0.05 && c.timer > 0.8 { sp.walk_speed_m_s * (0.6 + 0.8 * hash(c.seed as i32, 0, 3)) } else { 0.0 };
                    c.speed += (want - c.speed) * (1.0 - (-dt * 6.0).exp());
                    if dist > 1e-3 {
                        let dir = Vec3::new(d.x, 0.0, d.z) / dist;
                        c.pos += dir * c.speed * dt;
                        // osa těla kolmo na pohyb (krab jde bokem)
                        let want_h = dir.z.atan2(dir.x) + std::f32::consts::FRAC_PI_2;
                        c.heading = lerp_angle(c.heading, want_h, 1.0 - (-dt * 3.0).exp());
                    }
                    if c.state == CrabState::ToSurf && (dist < 0.2 || terrain.height_at(c.pos.x, c.pos.z) < 0.3) {
                        c.wet = 1.0;
                        c.state = CrabState::Wander;
                        c.target = c.burrow;
                    }
                    if !active && (c.pos - c.burrow).length() < 0.1 {
                        c.state = CrabState::InBurrow;
                        c.timer = 30.0;
                    }
                }
                CrabState::Flee => {
                    // sprint k noře; rychlost roste s velikostí do ~4 cm (Burrows & Hoyle 1973)
                    let vmax = sp.max_speed_m_s * (c.width / 0.04).clamp(0.45, 1.0);
                    c.speed += (vmax - c.speed) * (1.0 - (-dt * 12.0).exp());
                    let d = c.burrow - c.pos;
                    let dist = Vec3::new(d.x, 0.0, d.z).length();
                    if dist < 0.06 {
                        c.state = CrabState::InBurrow;
                        c.timer = 15.0 + 25.0 * self.rand();
                    } else {
                        let dir = Vec3::new(d.x, 0.0, d.z) / dist;
                        c.pos += dir * (c.speed * dt).min(dist);
                        let want_h = dir.z.atan2(dir.x) + std::f32::consts::FRAC_PI_2;
                        c.heading = lerp_angle(c.heading, want_h, 1.0 - (-dt * 10.0).exp());
                    }
                }
            }
            c.pos.y = terrain.height_at(c.pos.x, c.pos.z);
            // krokový cyklus: délka kroku ~2,5 × šířka krunýře, frekvence max. podle druhu (20 Hz)
            let freq = (c.speed / (2.5 * c.width)).min(sp.max_leg_freq_hz);
            c.phase += dt * freq * std::f32::consts::TAU;
        }
        self.crabs = crabs;
    }

    /// Otiskne ústí nor do deformace písku v okolí hráče (a znovu, když se nora vrátí do okna).
    pub fn stamp_burrows(&mut self, sand: &mut crate::sand::Sand, terrain: &Terrain, player: Vec3) {
        let win = crate::sand::N as f32 * crate::sand::CELL * 0.5;
        for c in self.crabs.iter_mut() {
            let d = Vec3::new(c.burrow.x - player.x, 0.0, c.burrow.z - player.z).length();
            if d > win * 0.95 {
                c.stamped = false;
            } else if !c.stamped && d < win * 0.85 {
                // vějíř směrem z kopce (krab vynáší písek dolů po svahu)
                let gx = terrain.height_at(c.burrow.x + 0.3, c.burrow.z) - terrain.height_at(c.burrow.x - 0.3, c.burrow.z);
                let gz = terrain.height_at(c.burrow.x, c.burrow.z + 0.3) - terrain.height_at(c.burrow.x, c.burrow.z - 0.3);
                let fan = glam::Vec2::new(-gx, -gz);
                let fan = if fan.length() < 1e-4 { glam::Vec2::new(c.heading.cos(), c.heading.sin()) } else { fan };
                sand.burrow(terrain, c.burrow, c.width, fan);
                c.stamped = true;
            }
        }
    }

    /// Síť všech viditelných krabů (světové souřadnice).
    pub fn mesh(&self, terrain: &Terrain, cam: Vec3) -> PlantMesh {
        let mut m = PlantMesh::default();
        for c in &self.crabs {
            if c.state == CrabState::InBurrow || (c.pos - cam).length() > 40.0 {
                continue;
            }
            crab_mesh(&mut m, c, terrain);
        }
        m
    }
}

fn lerp_angle(a: f32, b: f32, t: f32) -> f32 {
    let mut d = (b - a) % std::f32::consts::TAU;
    if d > std::f32::consts::PI {
        d -= std::f32::consts::TAU;
    }
    if d < -std::f32::consts::PI {
        d += std::f32::consts::TAU;
    }
    a + d * t
}

/// Procedurální tělo kraba: čočkovitý krunýř, oči na stopkách s „rohy“, 4 páry kráčivých nohou
/// (trojnožka / sprint na 1.–2. páru), dvě nestejná klepeta.
fn crab_mesh(m: &mut PlantMesh, c: &Crab, terrain: &Terrain) {
    let w = c.width;
    let fwd = Vec3::new(c.heading.cos(), 0.0, c.heading.sin()); // přední strana krunýře (oči)
    let side = Vec3::new(-fwd.z, 0.0, fwd.x); // osa pohybu bokem
    let sprint = (c.speed / 1.0).clamp(0.0, 1.0);
    let body_h = w * (0.55 - 0.1 * sprint);
    let center = c.pos + Vec3::Y * body_h;
    // krunýř: zobecněný válec přes šířku s profilem do čočky, plošší než široký
    let k_shell = MAT_SHELL | (130 << 8) | (220 << 16);
    let _ = k_shell;
    // (osa válce = šířka těla, plný poloměr dopředu/dozadu, zploštění 0,45 svisle)
    limb(m, center - side * (w * 0.5), center + side * (w * 0.5), fwd, 0.45, &|t| w * 0.42 * (std::f32::consts::PI * t).sin().max(0.05).sqrt(), 8, MAT_SHELL);
    // oči na stopkách (stopky podél předního okraje, černé oči s „rohem“)
    for k in [-1.0f32, 1.0] {
        let base = center + fwd * (w * 0.33) + side * (k * w * 0.18) + Vec3::Y * (w * 0.08);
        let top = base + Vec3::Y * (w * 0.28) + side * (k * w * 0.08);
        limb(m, base, top, fwd, 1.0, &|_| w * 0.035, 2, MAT_SHELL);
        blob(m, top, Vec3::splat(w * 0.06), MAT_SHELL, 0.0, 0.8, 4);
        limb(m, top, top + Vec3::Y * (w * 0.12), fwd, 1.0, &|t| w * 0.02 * (1.0 - t), 2, MAT_SHELL);
    }
    // kráčivé nohy: 4 páry, kořeny podél boků, chodidla na terénu
    let stride = 1.1 * w;
    for (si, s) in [-1.0f32, 1.0].iter().enumerate() {
        for l in 0..4 {
            let along = (l as f32 - 1.5) * 0.22 * w;
            let root = center + side * (s * w * 0.42) + fwd * along - Vec3::Y * (w * 0.05);
            // trojnožka: sousední nohy v protifázi, druhá strana posunutá o π
            let ph = c.phase + if (l + si) % 2 == 0 { 0.0 } else { std::f32::consts::PI };
            // při sprintu jsou 3. a 4. pár zvednuté (Pfeiffenberger & Hsieh 2021)
            let raised = if l >= 2 { sprint } else { 0.0 };
            let swing = ph.sin() * stride * 0.5 * (c.speed > 0.01) as i32 as f32;
            let lift = ph.cos().max(0.0) * w * 0.35 * (c.speed > 0.01) as i32 as f32 + raised * w * 0.8;
            let reach = w * (1.05 + 0.15 * (1.5 - (l as f32 - 1.5).abs()));
            let mut foot = c.pos + side * (s * reach) + fwd * (along * 1.6) + side * swing;
            foot.y = terrain.height_at(foot.x, foot.z) + lift;
            let pole = Vec3::Y + side * (s * 0.3);
            let (knee, tip) = ik2(root, foot, w * 0.62, w * 0.72, pole);
            limb(m, root, knee, Vec3::Y, 0.6, &|t| w * (0.055 - 0.015 * t), 2, MAT_SHELL);
            limb(m, knee, tip, Vec3::Y, 0.7, &|t| w * (0.04 - 0.03 * t), 2, MAT_SHELL);
        }
    }
    // klepeta: ohnutá před tělem, jedno větší
    for k in [-1.0f32, 1.0] {
        let big = (k > 0.0) == c.big_right;
        let sc = if big { 1.0 } else { 0.7 };
        let root = center + fwd * (w * 0.38) + side * (k * w * 0.3) - Vec3::Y * (w * 0.05);
        let elbow = root + fwd * (w * 0.25 * sc) + side * (k * w * 0.2 * sc) - Vec3::Y * (w * 0.08);
        let hand = elbow + fwd * (w * 0.12) - side * (k * w * 0.18 * sc) - Vec3::Y * (w * 0.06);
        limb(m, root, elbow, Vec3::Y, 0.7, &|_| w * 0.05 * sc, 2, MAT_SHELL);
        limb(m, elbow, hand, Vec3::Y, 0.6, &|t| w * (0.09 - 0.03 * t) * sc, 3, MAT_SHELL);
        limb(m, hand, hand - side * (k * w * 0.14 * sc) + fwd * (w * 0.03), Vec3::Y, 0.6, &|t| w * 0.04 * (1.0 - 0.7 * t) * sc, 2, MAT_SHELL);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn krab_data_a_utek() {
        let sp = load_species().expect("data fauny");
        assert!(!sp.is_empty());
        for s in &sp {
            assert!(s.validate().is_empty(), "{:?}", s.validate());
        }
        let t = Terrain::generate(7, 1024.0, 512);
        let mut f = Fauna { species: sp, crabs: Vec::new(), rng: 1 };
        // najít pláž a postavit hráče na ni v noci
        let mut at = Vec3::ZERO;
        'h: for z in -500..500 {
            for x in -500..500 {
                let y = t.height_at(x as f32, z as f32);
                if (1.0..1.8).contains(&y) {
                    at = Vec3::new(x as f32, y, z as f32);
                    break 'h;
                }
            }
        }
        let far = at + Vec3::new(30.0, 0.0, 30.0);
        for _ in 0..1200 {
            f.step(1.0 / 30.0, &t, far, 0.0, -0.3);
        }
        assert!(!f.crabs.is_empty(), "zadni krabi na plazi");
        let out = f.crabs.iter().filter(|c| c.state != CrabState::InBurrow).count();
        assert!(out > 0, "v noci by meli byt krabi venku");
        // hráč přiběhne ke krabovi -> uteče do nory
        let c0 = f.crabs.iter().find(|c| c.state != CrabState::InBurrow).unwrap().clone();
        let near = c0.pos + Vec3::new(2.0, 0.0, 0.0);
        let mut max_speed = 0.0f32;
        for _ in 0..90 {
            f.step(1.0 / 30.0, &t, near, 4.0, -0.3);
            if let Some(c) = f.crabs.iter().find(|c| c.seed == c0.seed) {
                max_speed = max_speed.max(c.speed);
            }
        }
        let c1 = f.crabs.iter().find(|c| c.seed == c0.seed).unwrap();
        assert!(c1.state == CrabState::InBurrow || c1.state == CrabState::Flee, "{:?}", c1.state);
        assert!(max_speed <= 2.1 + 1e-3 && max_speed > 0.5, "rychlost {max_speed}");
        let m = f.mesh(&t, near);
        assert!(m.verts.iter().all(|v| v.pos.iter().all(|x| x.is_finite())));
    }
}

#[cfg(test)]
mod normaly {
    use super::*;
    #[test]
    fn normaly_krunyre_miri_ven() {
        let t = Terrain::generate(7, 1024.0, 256);
        let c = Crab { cell: (0, 0), pos: Vec3::new(0.0, 5.0, 0.0), burrow: Vec3::ZERO, heading: 0.3, width: 0.04, state: CrabState::Wander, timer: 0.0, target: Vec3::ZERO, speed: 0.0, phase: 0.0, seed: 1, big_right: true, wet: 1.0, stamped: false };
        let mut m = PlantMesh::default();
        crab_mesh(&mut m, &c, &t);
        let center = c.pos + Vec3::Y * 0.022;
        let mut out = 0;
        let mut tot = 0;
        for v in m.verts.iter().take(200) {
            let p = Vec3::from(v.pos);
            let x = (v.nrm & 0xFFFF) as u16 as i16 as f32 / 32767.0;
            let y = (v.nrm >> 16) as u16 as i16 as f32 / 32767.0;
            let mut n = Vec3::new(x, y, 1.0 - x.abs() - y.abs());
            if n.z < 0.0 {
                let (ox, oy) = (n.x, n.y);
                n.x = (1.0 - oy.abs()) * ox.signum();
                n.y = (1.0 - ox.abs()) * oy.signum();
            }
            let n = n.normalize();
            tot += 1;
            if n.dot(p - center) > 0.0 { out += 1; }
        }
        println!("ven {out}/{tot}");
        assert!(out * 10 > tot * 8);
    }
}
