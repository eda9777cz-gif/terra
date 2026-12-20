//! Příboj u hráče: mělká voda 256 × 256 po 10 cm (okno 25,6 m) – simulace běží na GPU
//! (`shaders/water_sim.wgsl`, střídavá mřížka Stelling & Duinmeijer 2003, postup podle projektu Swash).
//! Tady je jen okno (posouvá se s hráčem po celých buňkách) a statické dno: terén a vršky balvanů
//! (`Terrain::ground_at`), počítané na CPU jen pro buňky, které do okna nově vstoupí. Písek (deformace,
//! eroze) přičítá GPU ze simulace písku a eroze vodou se vrací do písku (sand_sim.wgsl).

use crate::gen::Terrain;
use glam::Vec3;

pub const M: usize = 256;
pub const D: f32 = 0.1;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SurfU {
    /// x, y = buňka středu okna, z = velikost buňky, w = M (0 = simulace neaktivní)
    pub window: [f32; 4],
}

pub struct Surf {
    /// absolutní buňka levého dolního rohu okna
    origin: (i64, i64),
    /// dno pro GPU: (terén + balvany, jen terén) po buňkách okna
    pub bed: Vec<[f32; 2]>,
    pub bed_dirty: bool,
    /// posun okna od posledního kroku GPU (buňky) a příznak nového startu
    pub shift: (i32, i32),
    pub reset: bool,
    pub active: bool,
}

impl Surf {
    pub fn new() -> Surf {
        Surf { origin: (i64::MIN / 4, 0), bed: vec![[0.0; 2]; M * M], bed_dirty: true, shift: (0, 0), reset: true, active: false }
    }

    pub fn origin(&self) -> (i64, i64) {
        self.origin
    }

    pub fn uniform(&self) -> SurfU {
        let h = (M / 2) as f32;
        SurfU { window: [self.origin.0 as f32 + h, self.origin.1 as f32 + h, D, if self.active { M as f32 } else { 0.0 }] }
    }

    /// Posune okno, když se hráč vzdálí od středu o víc než 3 m; dopočítá dno nových buněk.
    pub fn step(&mut self, terrain: &Terrain, pos: Vec3) {
        let half = (M / 2) as i64;
        let want = ((pos.x / D).floor() as i64 - half, (pos.z / D).floor() as i64 - half);
        let far = (want.0 - self.origin.0).abs() >= M as i64 || (want.1 - self.origin.1).abs() >= M as i64;
        let moved = (want.0 - self.origin.0).abs().max((want.1 - self.origin.1).abs());
        if !far && moved < 30 {
            return;
        }
        let old = self.origin;
        let oldbed = std::mem::take(&mut self.bed);
        self.bed = vec![[0.0; 2]; M * M];
        let mut lo = f32::MAX;
        let mut hi = f32::MIN;
        for z in 0..M {
            for x in 0..M {
                let (ax, az) = (want.0 + x as i64, want.1 + z as i64);
                let (ox, oz) = (ax - old.0, az - old.1);
                let v = if !far && ox >= 0 && oz >= 0 && (ox as usize) < M && (oz as usize) < M {
                    oldbed[oz as usize * M + ox as usize]
                } else {
                    let (wx, wz) = ((ax as f32 + 0.5) * D, (az as f32 + 0.5) * D);
                    [terrain.ground_at(wx, wz), terrain.height_at(wx, wz)]
                };
                lo = lo.min(v[0]);
                hi = hi.max(v[0]);
                self.bed[z * M + x] = v;
            }
        }
        if far {
            self.reset = true;
            self.shift = (0, 0);
        } else {
            self.shift = (self.shift.0 + (want.0 - old.0) as i32, self.shift.1 + (want.1 - old.1) as i32);
        }
        self.origin = want;
        self.bed_dirty = true;
        // simulace jen tam, kde je v okně pobřeží
        self.active = lo < 0.0 && hi > 0.05 && std::env::var("TERRA_NO_SURF").is_err();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn okno_se_posouva_a_dno_zachova() {
        let t = Terrain::generate(7, 1024.0, 512);
        let mut s = Surf::new();
        s.step(&t, Vec3::new(10.0, 0.0, 10.0));
        assert!(s.reset);
        let b = s.bed[(M / 2) * M + M / 2 + 40];
        s.reset = false;
        s.shift = (0, 0);
        s.step(&t, Vec3::new(14.0, 0.0, 10.0));
        assert_eq!(s.shift, (40, 0));
        // buňka, která byla 40 buněk vpravo od středu, je teď uprostřed
        assert_eq!(s.bed[(M / 2) * M + M / 2], b);
    }
}
