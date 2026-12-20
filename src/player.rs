//! Hráč: kinematický controller nad výškovou mapou, plavání se vztlakem, volný let pro ladění.

use crate::gen::{Palm, Terrain};
use glam::Vec3;

#[derive(Default, Clone, Copy)]
pub struct Input {
    pub forward: f32,
    pub right: f32,
    pub up: bool,
    pub down: bool,
    pub sprint: bool,
    pub jump: bool,
}

#[derive(Clone)]
pub struct Player {
    /// pozice chodidel
    pub pos: Vec3,
    pub vel: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub fly: bool,
    pub on_ground: bool,
    pub eye_height: f32,
    /// přikrčení 0 (stoj) .. 1 (dřep), plynulé
    pub crouch: f32,
    /// fáze krokového cyklu (rad), jeden cyklus = dva kroky
    pub step_phase: f32,
}

impl Player {
    pub fn new(pos: Vec3, yaw: f32) -> Self {
        Player { pos, vel: Vec3::ZERO, yaw, pitch: -0.05, fly: false, on_ground: false, eye_height: 1.685, crouch: 0.0, step_phase: 0.0 }
    }

    /// Poloha očí: výška očí postavy + pohupování hlavy s krokem (2× za krokový cyklus,
    /// při chůzi ~2 cm, při běhu víc) a mírný boční výkyv.
    pub fn eye(&self) -> Vec3 {
        let speed = Vec3::new(self.vel.x, 0.0, self.vel.z).length();
        let k = if self.fly || !self.on_ground { 0.0 } else { (speed / 1.5).min(1.0) * (1.0 + 0.6 * ((speed - 1.6) / 4.0).clamp(0.0, 1.0)) };
        let bob = 0.02 * k * (2.0 * self.step_phase).cos();
        let sway = 0.012 * k * self.step_phase.sin();
        let right = Vec3::new(self.yaw.cos(), 0.0, self.yaw.sin());
        self.pos + Vec3::Y * (self.eye_height + bob) + right * sway
    }

    pub fn forward(&self) -> Vec3 {
        Vec3::new(self.yaw.sin() * self.pitch.cos(), self.pitch.sin(), -self.yaw.cos() * self.pitch.cos())
    }

    pub fn step(&mut self, dt: f32, inp: &Input, terrain: &Terrain, palms: &[Palm], obstacles: &crate::obstacles::Obstacles) {
        let flat_f = Vec3::new(self.yaw.sin(), 0.0, -self.yaw.cos());
        let flat_r = Vec3::new(self.yaw.cos(), 0.0, self.yaw.sin());
        let mut wish = flat_f * inp.forward + flat_r * inp.right;
        if wish.length_squared() > 1.0 {
            wish = wish.normalize();
        }
        if self.fly {
            let speed = if inp.sprint { 40.0 } else { 10.0 };
            let mut v = (self.forward() * inp.forward + flat_r * inp.right) * speed;
            if inp.up {
                v.y += speed;
            }
            if inp.down {
                v.y -= speed;
            }
            self.vel = v;
            self.pos += v * dt;
            return;
        }
        let ground = terrain.height_at(self.pos.x, self.pos.z);
        let water = 0.0;
        let depth = water - ground;
        let submerged = (water - self.pos.y).clamp(0.0, 1.8); // kolik těla je pod vodou
        let swimming = submerged > 1.25;

        if swimming {
            self.crouch *= (-dt / 0.15).exp();
            self.eye_height = 1.685 - 0.63 * self.crouch;
            // plavání: vztlak téměř vyrovná tíhu, silný odpor vody
            let speed = if inp.sprint { 2.2 } else { 1.4 };
            let target = wish * speed;
            self.vel.x += (target.x - self.vel.x) * (1.0 - (-dt * 3.0).exp());
            self.vel.z += (target.z - self.vel.z) * (1.0 - (-dt * 3.0).exp());
            let buoyancy = 9.81 * (submerged / 1.45); // hustota těla ~0.98 vody
            self.vel.y += (buoyancy - 9.81) * dt;
            if inp.jump || inp.up {
                self.vel.y += 6.0 * dt;
            }
            if inp.down {
                self.vel.y -= 6.0 * dt;
            }
            self.vel.y *= (-dt * 2.5).exp();
        } else {
            // přikrčení (C / Ctrl): oči ve stoje 1,70 m, v dřepu ~1,05 m (antropometrie dospělého 1,80 m),
            // přechod ~0,15 s, pomalejší chůze a bez sprintu
            let target_c = if inp.down { 1.0 } else { 0.0 };
            self.crouch += (target_c - self.crouch) * (1.0 - (-dt / 0.15).exp());
            self.eye_height = 1.685 - 0.63 * self.crouch;
            let wade = (submerged / 1.25).clamp(0.0, 1.0); // brodění zpomaluje
            // chůze ~1,5 m/s, běh ~5,5 m/s (běžný dospělý); v dřepu pomaleji
            let base = if inp.sprint && self.crouch < 0.3 { 5.5 } else { 1.5 };
            let speed = base * (1.0 - 0.6 * wade) * (1.0 - 0.55 * self.crouch);
            let target = wish * speed;
            let accel = if self.on_ground { 12.0 } else { 1.5 };
            self.vel.x += (target.x - self.vel.x) * (1.0 - (-dt * accel).exp());
            self.vel.z += (target.z - self.vel.z) * (1.0 - (-dt * accel).exp());
            self.vel.y -= 9.81 * dt;
            if self.on_ground && inp.jump {
                self.vel.y = 4.6 * (1.0 - 0.3 * self.crouch);
            }
        }
        let _ = depth;
        self.pos += self.vel * dt;
        // krokový cyklus: frekvence kroků roste s rychlostí (chůze ~0,9 cyklu/s, běh ~1,4)
        let hs = Vec3::new(self.vel.x, 0.0, self.vel.z).length();
        if self.on_ground && hs > 0.05 {
            self.step_phase += dt * std::f32::consts::TAU * (0.45 + 0.17 * hs).min(1.5);
        }

        // balvany: co je výš než krok (~0,45 m), to hráče zastaví; nižší vršek je podlaha
        if let Some(np) = terrain.boulder_push(self.pos, 0.3, 0.45) {
            let d = Vec3::new(np.x - self.pos.x, 0.0, np.z - self.pos.z);
            self.pos.x = np.x;
            self.pos.z = np.z;
            let l = d.length();
            if l > 1e-6 {
                let n = d / l;
                let vn = self.vel.x * n.x + self.vel.z * n.z;
                if vn < 0.0 {
                    self.vel.x -= vn * n.x;
                    self.vel.z -= vn * n.z;
                }
            }
        }
        // kolize s terénem (a vršky balvanů) + omezení na příliš strmý svah
        let g = terrain.ground_at(self.pos.x, self.pos.z);
        if self.pos.y <= g {
            self.pos.y = g;
            if self.vel.y < 0.0 {
                self.vel.y = 0.0;
            }
            self.on_ground = true;
        } else {
            self.on_ground = self.pos.y - g < 0.05;
        }
        // kmeny stromů, mangrovů a pandánů (i v letu); keře zpomalují chůzi
        {
            let (np, n, slow) = obstacles.collide(self.pos, 0.3);
            self.pos.x = np.x;
            self.pos.z = np.z;
            if let Some(n) = n {
                let vn = self.vel.x * n.x + self.vel.z * n.z;
                if vn < 0.0 {
                    self.vel.x -= vn * n.x;
                    self.vel.z -= vn * n.z;
                }
            }
            if slow < 1.0 && !self.fly {
                let k = 1.0 - (1.0 - slow) * (1.0 - (-dt * 8.0).exp());
                self.vel.x *= k;
                self.vel.z *= k;
            }
        }
        // kolize s kmeny palem podél zakřivené osy kmene po celé výšce
        // (stejná osa jako SDF v scene.wgsl: posun = lean * ty² * h, poloměr 0.21·(1 − 0.38·ty))
        for p in palms {
            let ty = (self.pos.y - p.base[1]) / p.height;
            if !(-0.05..=1.0).contains(&ty) {
                continue;
            }
            let t = ty.clamp(0.0, 1.0);
            let cx = p.base[0] + p.lean[0] * t * t * p.height;
            let cz = p.base[2] + p.lean[1] * t * t * p.height;
            let dx = self.pos.x - cx;
            let dz = self.pos.z - cz;
            let d2 = dx * dx + dz * dz;
            let r = 0.21 * (1.0 - 0.38 * t) + 0.05 * (1.0 - (t / 0.12).min(1.0)) + 0.35;
            if d2 < r * r {
                let d = d2.sqrt().max(1e-4);
                let (nx, nz) = if d2 > 1e-8 { (dx / d, dz / d) } else { (1.0, 0.0) };
                self.pos.x = cx + nx * r;
                self.pos.z = cz + nz * r;
                // zrušit složku rychlosti směrem do kmene
                let vn = self.vel.x * nx + self.vel.z * nz;
                if vn < 0.0 {
                    self.vel.x -= vn * nx;
                    self.vel.z -= vn * nz;
                }
            }
        }
        // hranice světa
        let lim = terrain.size * 0.48;
        self.pos.x = self.pos.x.clamp(-lim, lim);
        self.pos.z = self.pos.z.clamp(-lim, lim);
    }
}
