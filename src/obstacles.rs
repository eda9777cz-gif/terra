//! Překážky pro kolize hráče: kmeny stromů, mangrovů a pandánů (válce podél nakloněné osy)
//! a keře (zpomalení při prodírání). Odvozeno z rozmístěné vegetace, prostorová mřížka 8 m.

use crate::eco::species::FormKind;
use crate::eco::{Flora, Vegetation};
use glam::Vec3;

#[derive(Clone, Copy)]
pub struct Trunk {
    pub base: Vec3,
    pub height: f32,
    pub radius: f32,
    /// lineární náklon osy (posun xz na metr výšky) – shodný se smykem instance v src/veg.rs
    pub lean: [f32; 2],
    /// index rostliny ve Vegetation
    pub plant: u32,
}

#[derive(Clone, Copy)]
pub struct Bush {
    pub center: Vec3,
    pub radius: f32,
    pub height: f32,
}

const CELL: f32 = 8.0;

pub struct Obstacles {
    pub trunks: Vec<Trunk>,
    pub bushes: Vec<Bush>,
    grid: std::collections::HashMap<(i32, i32), (Vec<u32>, Vec<u32>)>,
}

fn key(x: f32, z: f32) -> (i32, i32) {
    ((x / CELL).floor() as i32, (z / CELL).floor() as i32)
}

impl Obstacles {
    pub fn empty() -> Obstacles {
        Obstacles { trunks: Vec::new(), bushes: Vec::new(), grid: Default::default() }
    }

    pub fn from_vegetation(veg: &Vegetation, flora: &Flora) -> Obstacles {
        let mut o = Obstacles::empty();
        for (pi, p) in veg.instances.iter().enumerate() {
            let s = &flora.species[p.species as usize];
            match s.form.kind {
                FormKind::Tree | FormKind::Mangrove | FormKind::Pandan => {
                    // poloměr kmene: geometrie má kmen podle druhu (src/veg.rs), minimum 4 cm
                    let r = (p.trunk_diameter * 0.5).clamp(0.04, 0.8);
                    o.trunks.push(Trunk {
                        base: Vec3::new(p.pos[0], p.pos[1] - 0.08, p.pos[2]),
                        height: p.height * if s.form.kind == FormKind::Pandan { 0.5 } else { 0.55 },
                        radius: r,
                        lean: [p.lean[0] * 0.5, p.lean[1] * 0.5],
                        plant: pi as u32,
                    });
                }
                FormKind::Shrub => o.bushes.push(Bush { center: Vec3::from(p.pos), radius: p.crown_radius.max(0.5) * 0.8, height: p.height }),
                _ => {}
            }
        }
        for (i, t) in o.trunks.iter().enumerate() {
            o.grid.entry(key(t.base.x, t.base.z)).or_default().0.push(i as u32);
        }
        for (i, b) in o.bushes.iter().enumerate() {
            o.grid.entry(key(b.center.x, b.center.z)).or_default().1.push(i as u32);
        }
        log::info!("prekazky: {} kmenu, {} keru", o.trunks.len(), o.bushes.len());
        o
    }

    /// Kmen, na který míří paprsek z očí (do vzdálenosti `reach`): index a bod zásahu.
    pub fn trunk_hit(&self, eye: Vec3, fwd: Vec3, reach: f32) -> Option<(usize, Vec3)> {
        let mut best: Option<(usize, Vec3, f32)> = None;
        let k = key(eye.x, eye.z);
        for dz in -1..=1 {
            for dx in -1..=1 {
                let Some((list, _)) = self.grid.get(&(k.0 + dx, k.1 + dz)) else { continue };
                for &ti in list {
                    let t = &self.trunks[ti as usize];
                    if t.radius <= 0.0 {
                        continue;
                    }
                    // vzorkování paprsku (kmen je skoro svislý válec s náklonem)
                    let mut s = 0.0;
                    while s < reach {
                        let p = eye + fwd * s;
                        let hy = p.y - t.base.y;
                        if hy > 0.0 && hy < t.height {
                            let ax = Vec3::new(t.base.x + t.lean[0] * hy, p.y, t.base.z + t.lean[1] * hy);
                            if (p - ax).length() < t.radius + 0.02 {
                                if best.map_or(true, |b| s < b.2) {
                                    best = Some((ti as usize, p, s));
                                }
                                break;
                            }
                        }
                        s += 0.03;
                    }
                }
            }
        }
        best.map(|b| (b.0, b.1))
    }

    /// Vytlačí hráče (válec poloměru `pr`) z kmenů; vrací korekci polohy a koeficient zpomalení v keřích.
    pub fn collide(&self, pos: Vec3, pr: f32) -> (Vec3, Option<Vec3>, f32) {
        let mut p = pos;
        let mut normal = None;
        let mut slow = 1.0f32;
        let (kx, kz) = key(pos.x, pos.z);
        for dz in -1..=1 {
            for dx in -1..=1 {
                let Some((ts, bs)) = self.grid.get(&(kx + dx, kz + dz)) else { continue };
                for &i in ts {
                    let t = &self.trunks[i as usize];
                    let hy = p.y - t.base.y;
                    if hy < -0.3 || hy > t.height {
                        continue;
                    }
                    let h = hy.max(0.0);
                    let cx = t.base.x + t.lean[0] * h;
                    let cz = t.base.z + t.lean[1] * h;
                    let d = Vec3::new(p.x - cx, 0.0, p.z - cz);
                    // kořenový náběh u paty
                    let r = t.radius * (1.0 + 0.35 * (-h / 0.5).exp()) + pr;
                    let l = d.length();
                    if l < r {
                        let n = if l > 1e-5 { d / l } else { Vec3::X };
                        p.x = cx + n.x * r;
                        p.z = cz + n.z * r;
                        normal = Some(n);
                    }
                }
                for &i in bs {
                    let b = &self.bushes[i as usize];
                    let d = Vec3::new(p.x - b.center.x, 0.0, p.z - b.center.z).length();
                    if d < b.radius && p.y - b.center.y < b.height {
                        // prodírání keřem: čím blíž středu, tím pomaleji (hustá spleť stonků)
                        slow = slow.min(0.25 + 0.75 * (d / b.radius));
                    }
                }
            }
        }
        (p, normal, slow)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn kmen_vytlaci_hrace() {
        let mut o = Obstacles::empty();
        o.trunks.push(Trunk { base: Vec3::new(10.0, 1.0, 5.0), height: 6.0, radius: 0.2, lean: [0.1, 0.0], plant: 0 });
        o.grid.entry(key(10.0, 5.0)).or_default().0.push(0);
        // hráč stojí uvnitř kmene ve výšce 2 m (osa je posunutá náklonem o 0,1 m)
        let (p, n, _) = o.collide(Vec3::new(10.1, 3.0, 5.05), 0.3);
        assert!(n.is_some());
        let d = Vec3::new(p.x - 10.2, 0.0, p.z - 5.0).length();
        assert!(d >= 0.5 - 1e-3, "{d}");
        // daleko od kmene nic
        let (_, n2, s) = o.collide(Vec3::new(14.0, 3.0, 5.0), 0.3);
        assert!(n2.is_none() && s == 1.0);
    }
}
