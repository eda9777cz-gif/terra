//! Procedurální tělo hráče pro pohled z první osoby.
//!
//! Rozměry z antropometrie: délky segmentů jako podíl výšky postavy H (Drillis & Contini 1966,
//! shrnuto ve Winter: Biomechanics and Motor Control of Human Movement). Pohyb: krokový cyklus
//! s IK nohou na skutečný terén, ruce v protifázi k nohám, pravá ruka drží kámen (IK k poloze kamene).
//! Hlava se nekreslí (kamera je v očích), krk a ramena ano.

use crate::eco::shape::{blob, PlantMesh, MAT_CLOTH, MAT_SKIN};
use crate::gen::Terrain;
use crate::player::Player;
use glam::Vec3;

/// Výška postavy (m) – oči jsou v 0,936 H ≈ 1,685 m.
pub const HEIGHT: f32 = 1.8;

/// Dvoukloubová IK: z kořene `a` k cíli `t` se segmenty `l1`, `l2`, koleno/loket směrem k `pole`.
fn ik2(a: Vec3, t: Vec3, l1: f32, l2: f32, pole: Vec3) -> (Vec3, Vec3) {
    let d = t - a;
    let dist = d.length().clamp(0.01, (l1 + l2) * 0.999);
    let dir = d.normalize_or_zero();
    let end = a + dir * dist;
    // zákon kosinů
    let cos_a = ((l1 * l1 + dist * dist - l2 * l2) / (2.0 * l1 * dist)).clamp(-1.0, 1.0);
    let sin_a = (1.0 - cos_a * cos_a).sqrt();
    let side = (pole - dir * pole.dot(dir)).normalize_or_zero();
    let mid = a + dir * (l1 * cos_a) + side * (l1 * sin_a);
    (mid, end)
}

/// Sestaví síť těla ve světových souřadnicích.
pub fn build(p: &Player, terrain: &Terrain, held_stone: Option<(Vec3, f32)>, charge: f32) -> PlantMesh {
    let h = HEIGHT;
    let mut m = PlantMesh::default();
    let fwd = Vec3::new(p.yaw.sin(), 0.0, -p.yaw.cos());
    let right = Vec3::new(p.yaw.cos(), 0.0, p.yaw.sin());
    let speed = Vec3::new(p.vel.x, 0.0, p.vel.z).length();
    let walk = (speed / 1.5).min(1.0);
    let run = ((speed - 1.6) / 4.0).clamp(0.0, 1.0);
    let ph = p.step_phase;
    let crouch = p.crouch;
    // pánev: v dřepu níž, při chůzi se pohupuje (2× za krokový cyklus)
    let bob = 0.02 * (2.0 * ph).cos() * walk;
    let hip_h = 0.53 * h * (1.0 - 0.38 * crouch) + bob;
    // oči jsou ~10 cm před osou páteře: tělo leží za kamerou
    let pelvis = p.pos - fwd * 0.11 + Vec3::Y * hip_h;
    let lean_fwd = 0.08 * run + 0.25 * crouch; // předklon trupu
    let up_t = (Vec3::Y + fwd * lean_fwd).normalize();
    let shoulder_c = pelvis + up_t * (0.29 * h);
    let neck = shoulder_c + up_t * (0.06 * h);
    // trup (tílko) a krk – kůže/oblečení
    let sw = 0.259 * h * 0.5;
    let hw = 0.191 * h * 0.5;
    // pánev a trup: hrudník je plochý (hloubka ~0,22 m, šířka ~0,33 m) -> dva válce vedle sebe;
    // krk ani hlava se nekreslí (kamera je v očích)
    let _ = neck;
    for k in [-1.0f32, 1.0] {
        let o = right * (k * 0.075);
        m.tube(pelvis - Vec3::Y * 0.05 + o, pelvis + up_t * 0.12 + o, 0.11, 0.105, 10, MAT_CLOTH, 0.4, (0.7, 0.8));
        m.tube(pelvis + up_t * 0.12 + o, shoulder_c - up_t * 0.06 + o * 1.3, 0.1, 0.105, 10, MAT_SKIN, 0.5, (0.8, 0.9));
        // zaoblení hrudníku a ramen (uzavře válce shora)
        blob(&mut m, shoulder_c - up_t * 0.06 + o * 1.3, Vec3::new(0.105, 0.07, 0.105), MAT_SKIN, 0.5, 0.9, 6);
        blob(&mut m, shoulder_c + right * (k * sw * 0.92) - up_t * 0.03, Vec3::splat(0.06), MAT_SKIN, 0.5, 0.9, 5);
    }
    blob(&mut m, pelvis - Vec3::Y * 0.05, Vec3::new(0.19, 0.06, 0.12), MAT_CLOTH, 0.4, 0.6, 6);
    // nohy: chodidla na terénu, švih nohy nad zemí
    let thigh = 0.245 * h;
    let shank = 0.246 * h;
    let stride = (0.35 + 0.45 * run) * walk;
    for (k, side) in [(-1.0f32, 0.0f32), (1.0, std::f32::consts::PI)] {
        let phl = ph + side;
        let hip = pelvis + right * (k * hw * 0.75);
        let swing = phl.sin(); // -1..1 vpřed/vzad
        let lift = (phl.cos().max(0.0)) * (0.08 + 0.12 * run) * walk; // zvednutí ve švihu
        let mut foot = hip + fwd * (swing * stride * 0.5) + right * (k * 0.03);
        if crouch > 0.3 {
            foot += fwd * 0.15 * crouch;
        }
        let gy = terrain.height_at(foot.x, foot.z);
        foot.y = gy + 0.06 + lift;
        let pole = fwd + right * (k * 0.15);
        let (knee, ankle) = ik2(hip, foot, thigh, shank, pole);
        m.tube(hip, knee, 0.075, 0.055, 10, MAT_CLOTH, 0.4, (0.75, 0.8));
        m.tube(knee, ankle, 0.05, 0.036, 9, MAT_SKIN, 0.5, (0.8, 0.85));
        // chodidlo (bosé): pata -> špička po terénu
        let toe = ankle + fwd * (0.152 * h * 0.8) - Vec3::Y * 0.04;
        m.tube(ankle - fwd * 0.04 - Vec3::Y * 0.03, toe, 0.04, 0.03, 8, MAT_SKIN, 0.5, (0.7, 0.75));
    }
    // ruce: rameno -> loket -> zápěstí, v protifázi k nohám; pravá drží kámen
    let ua = 0.186 * h;
    let fa = 0.146 * h;
    for k in [-1.0f32, 1.0] {
        let sh = shoulder_c + right * (k * sw * 0.92) - up_t * 0.02;
        let swing = (ph + if k < 0.0 { std::f32::consts::PI } else { 0.0 }).sin() * (0.25 + 0.35 * run) * walk;
        let mut target = sh - Vec3::Y * (ua + fa) * 0.92 + fwd * (swing * 0.35 + 0.05) + right * (k * 0.06);
        if crouch > 0.2 {
            target += fwd * 0.25 * crouch + Vec3::Y * 0.2 * crouch;
        }
        let mut hand_dir = (target - sh).normalize_or_zero();
        if k > 0.0 {
            if let Some((sp, r)) = held_stone {
                // nápřah při nabíjení hodu: ruka jde dozadu a nahoru
                target = sp - Vec3::Y * r * 0.8 - fwd * (0.35 * charge) + Vec3::Y * (0.2 * charge);
                hand_dir = (fwd * 0.8 - Vec3::Y * 0.2).normalize();
            }
        }
        let pole = -fwd * 0.6 - Vec3::Y * 0.3 + right * (k * 0.8);
        let (elbow, wrist) = ik2(sh, target, ua, fa, pole);
        m.tube(sh, elbow, 0.05, 0.04, 9, MAT_SKIN, 0.5, (0.8, 0.85));
        m.tube(elbow, wrist, 0.04, 0.03, 9, MAT_SKIN, 0.5, (0.85, 0.9));
        // dlaň a prsty (pokrčené kolem kamene, jinak volně)
        let hd = if hand_dir.length_squared() > 0.0 { hand_dir } else { (wrist - elbow).normalize_or_zero() };
        let side = hd.cross(Vec3::Y).normalize_or_zero() * k;
        let palm_c = wrist + hd * 0.045;
        blob(&mut m, palm_c, Vec3::new(0.042, 0.022, 0.05), MAT_SKIN, 0.5, 0.85, 5);
        let curl = if k > 0.0 && held_stone.is_some() { 0.8 } else { 0.35 };
        for f in 0..4 {
            let off = side * (-0.027 + 0.018 * f as f32);
            let base = palm_c + hd * 0.045 + off;
            let len = [0.045, 0.05, 0.048, 0.038][f];
            let mid = base + hd * len * 0.55;
            let tip = mid + (hd * (1.0 - curl) - Vec3::Y * curl).normalize_or_zero() * len * 0.45;
            m.tube(base, mid, 0.0095, 0.0085, 5, MAT_SKIN, 0.5, (0.85, 0.85));
            m.tube(mid, tip, 0.0085, 0.007, 5, MAT_SKIN, 0.5, (0.85, 0.8));
        }
        // palec
        let tb = palm_c - side * 0.035 - hd * 0.01;
        let tt = tb + (hd * 0.6 - side * 0.5 - Vec3::Y * 0.2 * curl).normalize_or_zero() * 0.05;
        m.tube(tb, tt, 0.011, 0.009, 5, MAT_SKIN, 0.5, (0.85, 0.85));
    }
    m
}

/// Poloha došlapu chodidla (střed otisku) a směr chůze – shodná s krokovým cyklem v `build`.
pub fn foot_strike(p: &Player, left: bool) -> (Vec3, glam::Vec2) {
    let h = HEIGHT;
    let fwd = Vec3::new(p.yaw.sin(), 0.0, -p.yaw.cos());
    let right = Vec3::new(p.yaw.cos(), 0.0, p.yaw.sin());
    let speed = Vec3::new(p.vel.x, 0.0, p.vel.z).length();
    let walk = (speed / 1.5).min(1.0);
    let run = ((speed - 1.6) / 4.0).clamp(0.0, 1.0);
    let stride = (0.35 + 0.45 * run) * walk;
    let hw = 0.191 * h * 0.5;
    let k = if left { -1.0 } else { 1.0 };
    let at = p.pos - fwd * 0.11 + right * (k * hw * 0.75 + k * 0.03) + fwd * (stride * 0.5 + 0.03);
    let dir = Vec3::new(p.vel.x, 0.0, p.vel.z).normalize_or(fwd);
    (at, glam::Vec2::new(dir.x, dir.z))
}
