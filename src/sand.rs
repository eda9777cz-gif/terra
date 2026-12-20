//! Písek kolem hráče jako fyzikálně simulovaný sypký materiál – simulace běží na GPU
//! (`shaders/sand_sim.wgsl`, řízení v `render.rs`), tady je jen okno a fronta „razítek“ (zatížení).
//!
//! Výšková mapa odchylek od terénu (m) a vlhkosti v okně `N × CELL` (1024² × 2,5 cm = 25,6 m) kolem
//! hráče, adresovaná toroidně. Každý snímek na GPU:
//! 1. zatížení: chodidla (tlak ~29 kPa proti únosnosti podle vlhkosti), dopady kamenů (kráter ~ E^1/3),
//!    nory krabů; vytlačený písek do valu, zbytek zhutnění;
//! 2. vlhkost: podzemní voda u břehu, voda z příboje (simulace surf.rs), déšť; osychání podle slunce;
//! 3. sesuv (3 iterace): mezi sousedy se přesype písek nad úhlem vnitřního tření, který závisí na
//!    vlhkosti jako u skutečného písku – suchý ~33° (tan 0,65), vlhký drží díky kapilárním můstkům
//!    i strmé stěny (tan ~1,7), nasycený vodou ztrácí soudržnost a teče (tan ~0,3);
//! 4. vítr: saltace suchého písku nad prahovou rychlostí (~5 m/s), tok ~ u³ (Bagnold), náveterné svahy
//!    eroduje, v závětří se ukládá – stopy postupně zavěje a vznikají čeřiny;
//! 5. voda: eroze a usazování z příboje (surf.rs) se přičítá jako změna dna.

use crate::gen::Terrain;
use glam::{Vec2, Vec3};

pub const N: usize = 1024;
pub const CELL: f32 = 0.025;
/// nejvýš razítek za snímek
pub const MAX_STAMPS: usize = 32;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SandU {
    /// x, y = buňka středu okna (celá čísla jako f32), z = velikost buňky (m), w = N
    pub window: [f32; 4],
}

/// Zatížení povrchu pro GPU: a = (x, z, směr x, směr z), b = (druh, zatížení, poloměr, energie)
/// druh: 0 = chodidlo levé, 1 = chodidlo pravé, 2 = kráter, 3 = nora kraba
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable, Default)]
pub struct Stamp {
    pub a: [f32; 4],
    pub b: [f32; 4],
}

pub struct Sand {
    /// buňka středu okna
    center: (i64, i64),
    /// střed okna při posledním kroku simulace (GPU podle něj vynuluje buňky, které vstoupily)
    pub sim_center: (i64, i64),
    pub stamps: Vec<Stamp>,
}

impl Sand {
    pub fn new() -> Sand {
        Sand { center: (0, 0), sim_center: (i64::MIN / 8, 0), stamps: Vec::new() }
    }

    pub fn uniform(&self) -> SandU {
        SandU { window: [self.center.0 as f32, self.center.1 as f32, CELL, N as f32] }
    }

    pub fn center(&self) -> (i64, i64) {
        self.center
    }

    /// Posune okno na nový střed (nové buňky vynuluje GPU).
    pub fn recenter(&mut self, pos: Vec3) {
        self.center = ((pos.x / CELL).floor() as i64, (pos.z / CELL).floor() as i64);
    }

    fn push(&mut self, s: Stamp) {
        if self.stamps.len() < MAX_STAMPS {
            self.stamps.push(s);
        }
    }

    /// Otisk bosého chodidla (osa `dir`, střed `at`); `load` = podíl váhy (1 stoj, ~1,5 běh, ~2,5 doskok).
    pub fn footprint(&mut self, terrain: &Terrain, at: Vec3, dir: Vec2, left: bool, load: f32, _rain: f32) {
        if terrain.rock_at(at.x, at.z) > 0.45 || terrain.height_at(at.x, at.z) < -0.4 {
            return;
        }
        let d = dir.normalize_or_zero();
        self.push(Stamp { a: [at.x, at.z, d.x, d.y], b: [if left { 0.0 } else { 1.0 }, load.min(3.0), 0.0, 0.0] });
    }

    /// Kráter po dopadu kamene (poloměr kamene, energie dopadu v J).
    pub fn crater(&mut self, terrain: &Terrain, at: Vec3, radius: f32, energy_j: f32, _rain: f32) {
        if terrain.rock_at(at.x, at.z) > 0.45 || terrain.height_at(at.x, at.z) < -0.4 {
            return;
        }
        self.push(Stamp { a: [at.x, at.z, 0.0, 0.0], b: [2.0, 0.0, radius, energy_j] });
    }

    /// Ústí nory kraba a vějíř vyhrabaného písku směrem `fan_dir`.
    pub fn burrow(&mut self, _terrain: &Terrain, at: Vec3, width: f32, fan_dir: Vec2) {
        let d = fan_dir.normalize_or_zero();
        self.push(Stamp { a: [at.x, at.z, d.x, d.y], b: [3.0, 0.0, width, 0.0] });
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn razitka_se_zaradi_a_omezi() {
        let t = Terrain::flat(64.0, 64, 1.5);
        let mut s = Sand::new();
        s.recenter(Vec3::new(1.0, 1.5, 1.0));
        for _ in 0..40 {
            s.footprint(&t, Vec3::new(1.0, 1.5, 1.0), Vec2::new(0.0, 1.0), true, 1.0, 0.0);
        }
        s.crater(&t, Vec3::new(2.0, 1.5, 1.0), 0.04, 5.0, 0.0);
        assert_eq!(s.stamps.len(), MAX_STAMPS);
        assert_eq!(s.uniform().window[2], CELL);
    }
}
