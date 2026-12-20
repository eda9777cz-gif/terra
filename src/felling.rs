//! Kácení stromů kamenem v ruce.
//!
//! Úder: kinetická energie kamene E = ½·m·v² (rychlost ruky ~8 m/s při seku). Odebrané dřevo je
//! úměrné energii (~0,5 cm² průřezu na joule u měkkého dřeva tropických stromů; tvrdé dřevo méně),
//! takže kmen o průměru 20 cm vyžaduje desítky úderů – jako u skutečného pěstního klínu.
//! Pád: když zbývá méně než ~20 % průřezu, zbytek se zlomí a strom padá jako tuhá tyč otáčející
//! se kolem paty: θ'' = (3g / 2L)·sin θ (moment setrvačnosti tyče kolem konce mL²/3). Směr pádu je
//! od strany zářezu (od hráče) s vlivem náklonu kmene. Po dopadu se kmen odrazí a zůstane ležet.

use crate::obstacles::Obstacles;
use glam::{Quat, Vec3};
use std::collections::HashMap;

pub struct Falling {
    pub plant: usize,
    pub pivot: Vec3,
    /// vodorovná osa otáčení
    pub axis: Vec3,
    pub angle: f32,
    pub omega: f32,
    pub length: f32,
    /// úhel, při kterém se koruna dotkne země
    pub rest: f32,
    pub done: bool,
    pub bounces: u32,
}

impl Falling {
    pub fn rotation(&self) -> Quat {
        Quat::from_axis_angle(self.axis, self.angle)
    }
}

#[derive(Default)]
pub struct Felling {
    /// odebraný podíl průřezu kmene (index kmene v Obstacles)
    pub cut: HashMap<usize, f32>,
    /// strana zářezu (vodorovný směr od hráče ke kmeni)
    side: HashMap<usize, Vec3>,
    pub falling: Vec<Falling>,
    cooldown: f32,
}

pub enum Event {
    /// úder do dřeva (hlasitost 0..1, poloha)
    Chop(f32, Vec3),
    /// praskání a pád (poloha paty)
    Crack(Vec3),
    /// dopad kmene a koruny na zem (energie 0..1, poloha)
    Thud(f32, Vec3),
}

impl Felling {
    /// úder kamenem o poloměru `stone_r` do kmene, na který hráč míří
    pub fn strike(&mut self, obs: &mut Obstacles, terrain: &crate::gen::Terrain, eye: Vec3, fwd: Vec3, stone_r: f32) -> Vec<Event> {
        let mut ev = Vec::new();
        if self.cooldown > 0.0 {
            return ev;
        }
        let Some((ti, hit)) = obs.trunk_hit(eye, fwd, 1.5) else { return ev };
        self.cooldown = 0.45;
        let t = obs.trunks[ti];
        // kámen: čedič/korál ~2700 kg/m³, tvar nepravidelný (0,79 koule)
        let mass = 2700.0 * 4.0 / 3.0 * std::f32::consts::PI * stone_r.powi(3) * 0.79;
        let e = 0.5 * mass * 8.0f32.powi(2);
        let area = std::f32::consts::PI * t.radius * t.radius;
        let c = self.cut.entry(ti).or_insert(0.0);
        *c += e * 4.9e-5 / area;
        let mut side = Vec3::new(hit.x - eye.x, 0.0, hit.z - eye.z).normalize_or_zero();
        if side == Vec3::ZERO {
            side = Vec3::X;
        }
        self.side.insert(ti, side);
        ev.push(Event::Chop((e / 30.0).min(1.0), hit));
        if *c >= 0.8 {
            obs.trunks[ti].radius = 0.0; // kolize kmene zmizí (leží)
            // směr pádu: od hráče + náklon kmene
            let lean = Vec3::new(t.lean[0], 0.0, t.lean[1]);
            let dir = (side + lean * 3.0).normalize_or_zero();
            let axis = Vec3::Y.cross(dir).normalize_or_zero();
            // výška koruny nad zemí ~ celková výška stromu (překážka má 0,55 výšky)
            let length = t.height / 0.55;
            // dopad: kde je terén ve vzdálenosti ~ délky ve směru pádu
            let tip_ground = terrain.height_at(t.base.x + dir.x * length, t.base.z + dir.z * length);
            let drop = (t.base.y - tip_ground).clamp(-length * 0.5, length * 0.5);
            let rest = std::f32::consts::FRAC_PI_2 + (drop / length).asin() - 0.08;
            self.falling.push(Falling { plant: t.plant as usize, pivot: t.base, axis, angle: 0.02, omega: 0.05, length, rest, done: false, bounces: 0 });
            ev.push(Event::Crack(t.base));
        }
        ev
    }

    pub fn step(&mut self, dt: f32) -> Vec<Event> {
        self.cooldown = (self.cooldown - dt).max(0.0);
        let mut ev = Vec::new();
        for f in self.falling.iter_mut().filter(|f| !f.done) {
            // tuhá tyč kolem konce + odpor koruny ve vzduchu (úměrný ω²)
            let alpha = 1.5 * 9.81 / f.length * f.angle.sin() - 0.08 * f.omega * f.omega.abs();
            f.omega += alpha * dt;
            f.angle += f.omega * dt;
            if f.angle >= f.rest {
                f.angle = f.rest;
                let impact = f.omega;
                if f.bounces < 2 && impact > 0.3 {
                    // pružné větve: malý odraz
                    f.omega = -impact * 0.18;
                    f.bounces += 1;
                    let tip = f.pivot + f.rotation() * Vec3::Y * f.length * 0.6;
                    ev.push(Event::Thud((impact / 2.5).min(1.0), tip));
                } else {
                    f.omega = 0.0;
                    f.done = true;
                }
            }
        }
        ev
    }
}
