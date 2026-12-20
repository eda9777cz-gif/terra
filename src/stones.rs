//! Volné kameny: zvednutí, hod s nabitím síly, kutálení po terénu, potápění a žabky po hladině.
//! Fyzika koule nad výškovou mapou (F1 nahradí obecným solverem tuhých těles).

use crate::gen::Terrain;
use crate::math::{hash2, smoothstep};
use glam::{Quat, Vec3};

pub const MAX_STONES: usize = 32;
const STONE_DENSITY: f32 = 2650.0; // žula kg/m³
const WATER_DENSITY: f32 = 1025.0;

#[derive(Clone, Copy)]
pub struct Stone {
    pub pos: Vec3,
    pub vel: Vec3,
    pub rot: Quat,
    pub ang: Vec3,
    pub radius: f32,
    #[allow(dead_code)]
    pub seed: f32,
    pub held: bool,
    pub sleeping: bool,
    /// počet odrazů od hladiny v aktuálním letu
    pub skips: u32,
    pub in_water: bool,
}

pub struct Stones {
    pub list: Vec<Stone>,
    pub held: Option<usize>,
    /// nabíjení hodu 0..1 (drží se levé tlačítko)
    pub charge: Option<f32>,
    /// poloha očí v předchozím kroku (rychlost nohy pro nakopnutí kamenů)
    last_eye: Option<Vec3>,
    /// poslední hod: počet žabek (pro titulek)
    pub last_skips: u32,
}

impl Stones {
    pub fn spawn(terrain: &Terrain, seed: u32) -> Stones {
        let mut list = Vec::new();
        let mut k = 0u32;
        while list.len() < MAX_STONES && k < 20_000 {
            k += 1;
            let x = (hash2(k as f32 * 2.3, seed as f32 + 31.0) - 0.5) * 460.0;
            let z = (hash2(k as f32 * 4.1, seed as f32 + 17.0) - 0.5) * 460.0;
            let h = terrain.height_at(x, z);
            if !(0.15..2.2).contains(&h) {
                continue;
            }
            let r = 0.05 + hash2(k as f32, 3.3).powi(2) * 0.16;
            list.push(Stone {
                pos: Vec3::new(x, h + r * 0.7, z),
                vel: Vec3::ZERO,
                rot: Quat::from_rotation_y(hash2(k as f32, 1.0) * 6.28),
                ang: Vec3::ZERO,
                radius: r,
                seed: hash2(k as f32, 7.7) * 100.0,
                held: false,
                sleeping: true,
                skips: 0,
                in_water: false,
            });
        }
        Stones { list, held: None, charge: None, last_eye: None, last_skips: 0 }
    }

    /// Zvedne nejbližší kámen, na který hráč míří (do 3 m).
    pub fn try_pick(&mut self, eye: Vec3, fwd: Vec3) {
        if self.held.is_some() {
            return;
        }
        let mut best: Option<(usize, f32)> = None;
        for (i, s) in self.list.iter().enumerate() {
            let to = s.pos - eye;
            let t = to.dot(fwd);
            if !(0.0..3.0).contains(&t) {
                continue;
            }
            let miss = (to - fwd * t).length();
            if miss < 0.45 + s.radius && best.map_or(true, |b| t < b.1) {
                best = Some((i, t));
            }
        }
        if let Some((i, _)) = best {
            self.held = Some(i);
            self.list[i].held = true;
            self.list[i].sleeping = false;
        }
    }

    /// Hod: síla podle nabití a hmotnosti (lehký oblázek doletí dál), plochá rotace pro žabky.
    pub fn throw(&mut self, fwd: Vec3, player_vel: Vec3) {
        let Some(i) = self.held.take() else { return };
        let c = self.charge.take().unwrap_or(0.3);
        let s = &mut self.list[i];
        let mass = STONE_DENSITY * 4.0 / 3.0 * std::f32::consts::PI * s.radius.powi(3) * 0.79;
        // energie paže ~ 60 J při plném nabití, strop rychlosti 30 m/s
        let energy = 8.0 + 52.0 * c;
        let speed = (2.0 * energy / mass.max(0.05)).sqrt().min(30.0);
        s.vel = fwd * speed + player_vel;
        s.ang = Vec3::Y * (20.0 + 40.0 * c); // rotace kolem svislé osy stabilizuje let
        s.held = false;
        s.sleeping = false;
        s.skips = 0;
        s.in_water = false;
    }

    /// Krok fyziky; vrací dopady do terénu (bod dotyku, poloměr kamene, energie J) pro deformaci písku.
    pub fn step(&mut self, dt: f32, terrain: &Terrain, eye: Vec3, fwd: Vec3, t: f32) -> Vec<(Vec3, f32, f32)> {
        let mut impacts = Vec::new();
        // nakopnutí kamenů při chůzi: rychlost nohy ~ rychlost hráče (z posunu očí mezi kroky)
        let feet = eye - Vec3::Y * 1.6;
        let pv = match self.last_eye {
            Some(le) => (eye - le) / dt.max(1e-4),
            None => Vec3::ZERO,
        };
        self.last_eye = Some(eye);
        let hv = Vec3::new(pv.x, 0.0, pv.z);
        if hv.length() > 0.6 && hv.length() < 12.0 {
            for (i, s) in self.list.iter_mut().enumerate() {
                if Some(i) == self.held {
                    continue;
                }
                let d = Vec3::new(s.pos.x - feet.x, 0.0, s.pos.z - feet.z);
                if d.length() < s.radius + 0.12 && (s.pos.y - feet.y).abs() < 0.4 && d.dot(hv) > 0.0 {
                    // malý kámen odletí, velký se jen posune (hmotnost ~ r³)
                    let k = (0.05 / s.radius.max(0.02)).min(1.5);
                    s.vel += hv * k * 0.8 + Vec3::Y * 0.6 * k;
                    s.ang = Vec3::Y.cross(hv) / s.radius.max(0.02) * 0.5;
                    s.sleeping = false;
                }
            }
        }
        if let Some(c) = &mut self.charge {
            *c = (*c + dt / 1.2).min(1.0);
        }
        let right = fwd.cross(Vec3::Y).normalize_or_zero();
        let up = right.cross(fwd);
        for s in self.list.iter_mut() {
            if s.held {
                s.pos = eye + fwd * 0.55 + right * 0.22 - up * 0.2;
                s.vel = Vec3::ZERO;
                s.rot = Quat::from_rotation_y(t * 0.3) * Quat::from_rotation_x(0.3);
                continue;
            }
            if s.sleeping {
                continue;
            }
            let water = 0.0;
            let was_above = s.pos.y > water;
            s.vel.y -= 9.81 * dt;
            // odpor vzduchu (koule, Cd ~0.47)
            let area = std::f32::consts::PI * s.radius * s.radius;
            let mass = STONE_DENSITY * 4.0 / 3.0 * std::f32::consts::PI * s.radius.powi(3) * 0.79;
            let sp = s.vel.length();
            s.vel -= s.vel * (0.5 * 1.2 * 0.47 * area * sp / mass) * dt;
            s.pos += s.vel * dt;

            // dopad na hladinu: žabka (Clanet et al. 2004). Ideální náběhový úhel kamene je ~20°,
            // přípustný úhel dráhy roste s vodorovnou rychlostí až k ~45°.
            if was_above && s.pos.y <= water && !s.in_water {
                let vh = Vec3::new(s.vel.x, 0.0, s.vel.z).length();
                let angle = (-s.vel.y).atan2(vh.max(1e-3)).to_degrees();
                let depth = water - terrain.height_at(s.pos.x, s.pos.z);
                let max_angle = (12.0 + 1.6 * vh).min(45.0);
                if angle < max_angle && vh > 3.0 && s.ang.length() > 8.0 && depth > 0.15 {
                    s.pos.y = water + 0.001;
                    s.vel.y = -s.vel.y * 0.55;
                    s.vel.x *= 0.82;
                    s.vel.z *= 0.82;
                    s.ang *= 0.9;
                    s.skips += 1;
                    self.last_skips = s.skips;
                } else {
                    s.in_water = true;
                }
            }
            if s.pos.y < water {
                s.in_water = true;
                // vztlak a silný odpor vody
                let g_eff = 9.81 * (WATER_DENSITY / STONE_DENSITY);
                s.vel.y += g_eff * dt;
                let sp = s.vel.length();
                s.vel -= s.vel * (0.5 * WATER_DENSITY * 0.47 * area * sp / mass * dt).min(0.9);
                s.ang *= 0.97;
            }
            // terén a balvany
            let h = terrain.ground_at(s.pos.x, s.pos.z);
            if s.pos.y - s.radius < h {
                let e = 0.25;
                let n = Vec3::new(
                    terrain.height_at(s.pos.x - e, s.pos.z) - terrain.height_at(s.pos.x + e, s.pos.z),
                    2.0 * e,
                    terrain.height_at(s.pos.x, s.pos.z - e) - terrain.height_at(s.pos.x, s.pos.z + e),
                )
                .normalize();
                s.pos.y = h + s.radius;
                let vn = s.vel.dot(n);
                if vn < -0.8 {
                    // dopad do písku: kinetická energie normálové složky -> kráter (zpracuje sand.rs)
                    let mass = STONE_DENSITY * 4.0 / 3.0 * std::f32::consts::PI * s.radius.powi(3) * 0.79;
                    impacts.push((s.pos - Vec3::Y * s.radius, s.radius, 0.5 * mass * vn * vn));
                }
                if vn < 0.0 {
                    let wet = smoothstep(0.3, -0.2, h);
                    let rest = 0.25 * (1.0 - wet); // písek pohltí většinu energie
                    s.vel -= n * vn * (1.0 + rest);
                    // tření a valení
                    let vt = s.vel - n * s.vel.dot(n);
                    s.vel = n * s.vel.dot(n) + vt * (1.0 - (6.0 * dt).min(1.0));
                    s.ang = n.cross(vt) / s.radius;
                }
                s.skips = 0;
            }
            // rotace
            let w = s.ang.length();
            if w > 1e-4 {
                s.rot = (Quat::from_axis_angle(s.ang / w, w * dt) * s.rot).normalize();
            }
            if s.vel.length() < 0.05 && s.pos.y - s.radius - h < 0.02 {
                s.sleeping = true;
                s.vel = Vec3::ZERO;
                s.ang = Vec3::ZERO;
            }
        }
        impacts
    }

    /// Data pro GPU: 2x vec4 na kámen (pozice + poloměr, kvaternion).
    pub fn gpu_data(&self) -> Vec<[f32; 4]> {
        let mut out = vec![[0.0f32; 4]; MAX_STONES * 2];
        for (i, s) in self.list.iter().enumerate().take(MAX_STONES) {
            out[i * 2] = [s.pos.x, s.pos.y, s.pos.z, s.radius];
            out[i * 2 + 1] = [s.rot.x, s.rot.y, s.rot.z, s.rot.w];
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(h: f32) -> Terrain {
        Terrain::flat(1024.0, 64, h)
    }

    fn fly(stones: &mut Stones, terrain: &Terrain) {
        for _ in 0..1200 {
            stones.step(1.0 / 120.0, terrain, Vec3::ZERO, Vec3::X, 0.0);
        }
    }

    #[test]
    fn flat_fast_throw_skips() {
        let t = flat(-3.0);
        let mut s = Stones::spawn(&flat(1.0), 1);
        s.list.truncate(1);
        s.list[0].radius = 0.05;
        s.list[0].pos = Vec3::new(0.0, 1.0, 0.0);
        s.held = Some(0);
        s.list[0].held = true;
        s.charge = Some(1.0);
        let dir = Vec3::new(1.0, -0.12, 0.0).normalize();
        s.throw(dir, Vec3::ZERO);
        s.list[0].pos = Vec3::new(0.0, 1.0, 0.0);
        fly(&mut s, &t);
        assert!(s.last_skips >= 2, "zabky: {}", s.last_skips);
        assert!(s.list[0].pos.y < 0.0, "kamen se nakonec potopi");
    }

    #[test]
    fn steep_throw_sinks_without_skip() {
        let t = flat(-3.0);
        let mut s = Stones::spawn(&flat(1.0), 1);
        s.list.truncate(1);
        s.list[0].pos = Vec3::new(0.0, 1.0, 0.0);
        s.held = Some(0);
        s.list[0].held = true;
        s.charge = Some(0.5);
        s.throw(Vec3::new(1.0, -1.0, 0.0).normalize(), Vec3::ZERO);
        s.list[0].pos = Vec3::new(0.0, 1.0, 0.0);
        fly(&mut s, &t);
        assert_eq!(s.last_skips, 0);
    }
}
