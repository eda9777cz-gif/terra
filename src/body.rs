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

/// Končetina jako zobecněný válec s anatomickým profilem: poloměr podél segmentu `prof(t)`,
/// eliptický průřez (poměr `flat` ve směru `side`), hustší prstence pro hladký obrys.
#[allow(clippy::too_many_arguments)]
pub(crate) fn limb(m: &mut PlantMesh, a: Vec3, b: Vec3, side: Vec3, flat: f32, prof: &dyn Fn(f32) -> f32, rings: u32, mat: u32) {
    let d = b - a;
    let len = d.length();
    if len < 1e-4 {
        return;
    }
    let dir = d / len;
    let u = (side - dir * side.dot(dir)).normalize_or_zero();
    let u = if u.length_squared() < 0.5 { dir.any_orthonormal_vector() } else { u };
    let v = dir.cross(u);
    let sides = 20u32;
    let base = m.verts.len() as u32;
    for r in 0..=rings {
        let t = r as f32 / rings as f32;
        let c = a + d * t;
        let rad = prof(t);
        for k in 0..sides {
            let ang = k as f32 / sides as f32 * std::f32::consts::TAU;
            let (ca, sa) = (ang.cos(), ang.sin());
            let off = u * (ca * rad) + v * (sa * rad * flat);
            let n = (u * (ca / 1.0) + v * (sa / flat.max(0.3))).normalize_or_zero();
            m.push(c + off, n, (mat) | (128 << 8) | (230 << 16), t);
        }
    }
    for r in 0..rings {
        for k in 0..sides {
            let k1 = (k + 1) % sides;
            let (i0, i1) = (base + r * sides + k, base + r * sides + k1);
            let (j0, j1) = (i0 + sides, i1 + sides);
            m.idx.extend_from_slice(&[i0, j0, i1, i1, j0, j1]);
        }
    }
}

/// Dvoukloubová IK: z kořene `a` k cíli `t` se segmenty `l1`, `l2`, koleno/loket směrem k `pole`.
pub(crate) fn ik2(a: Vec3, t: Vec3, l1: f32, l2: f32, pole: Vec3) -> (Vec3, Vec3) {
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
    // oči jsou ~10 cm před osou páteře; při pohledu dolů se hlava předkloní a oči se posunou
    // o dalších ~12 cm dopředu (předklon krční páteře) – trup je pak víc pod kamerou a za ní
    let neck_flex = (-p.pitch).clamp(0.0, 1.4) / 1.4;
    let pelvis = p.pos - fwd * (0.11 + 0.13 * neck_flex) + Vec3::Y * hip_h;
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
    // trup: eliptický průřez (šířka ~0,34 m, hloubka ~0,2 m), pas užší, hrudník a lopatky širší
    let waist = pelvis + up_t * 0.14;
    limb(&mut m, pelvis - Vec3::Y * 0.04, waist, right, 0.62, &|t| 0.16 - 0.015 * t, 4, MAT_CLOTH);
    limb(&mut m, waist, shoulder_c - up_t * 0.03, right, 0.6, &|t| 0.145 + 0.03 * (t * 1.4).min(1.0) - 0.02 * (t - 0.8).max(0.0) * 5.0, 8, MAT_SKIN);
    // ramena a horní část hrudníku (zaoblení)
    blob(&mut m, shoulder_c - up_t * 0.03, Vec3::new(0.155, 0.05, 0.095), MAT_SKIN, 0.5, 0.9, 7);
    for k in [-1.0f32, 1.0] {
        blob(&mut m, shoulder_c + right * (k * sw * 0.92) - up_t * 0.03, Vec3::splat(0.058), MAT_SKIN, 0.5, 0.9, 6);
    }
    blob(&mut m, pelvis - Vec3::Y * 0.04, Vec3::new(0.16, 0.05, 0.1), MAT_CLOTH, 0.4, 0.6, 6);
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
        // stehno: široké u kyčle, zužuje se ke koleni; šortky do poloviny stehna
        let mid_thigh = hip.lerp(knee, 0.55);
        limb(&mut m, hip, mid_thigh, right, 0.92, &|t| 0.085 - 0.012 * t, 6, MAT_CLOTH);
        limb(&mut m, mid_thigh, knee, right, 0.9, &|t| 0.066 - 0.016 * t * t, 6, MAT_SKIN);
        blob(&mut m, knee, Vec3::splat(0.05), MAT_SKIN, 0.5, 0.85, 6);
        // bérec: lýtko (m. gastrocnemius) nejširší ve ~30 % pod kolenem, štíhlý kotník
        limb(&mut m, knee, ankle, right, 0.85, &|t| 0.046 + 0.012 * (std::f32::consts::PI * (t / 0.6).min(1.0)).sin() * (1.0 - t) - 0.018 * t, 10, MAT_SKIN);
        blob(&mut m, ankle, Vec3::new(0.034, 0.03, 0.034), MAT_SKIN, 0.5, 0.8, 5);
        // chodidlo (bosé): pata -> špička po terénu
        // chodidlo: pata, klenba, nárt a prsty (plochý průřez)
        let heel = ankle - fwd * 0.045 - Vec3::Y * 0.035;
        let ball = ankle + fwd * (0.152 * h * 0.62) - Vec3::Y * 0.05;
        limb(&mut m, heel, ball, Vec3::Y, 0.55, &|t| 0.036 + 0.012 * t, 6, MAT_SKIN);
        blob(&mut m, heel, Vec3::new(0.033, 0.028, 0.035), MAT_SKIN, 0.5, 0.7, 5);
        for t in 0..5 {
            let o = right * (k * (-0.028 + 0.014 * t as f32));
            let len = [0.045, 0.035, 0.03, 0.026, 0.022][t];
            let r0 = [0.013, 0.009, 0.008, 0.0075, 0.007][t];
            let tb = ball + o + fwd * 0.01;
            limb(&mut m, tb, tb + fwd * len - Vec3::Y * 0.005, Vec3::Y, 0.75, &|tt| r0 * (1.0 - 0.25 * tt), 3, MAT_SKIN);
        }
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
        // paže: deltový sval u ramene, biceps/triceps, loket; předloktí širší u lokte, ploché zápěstí
        limb(&mut m, sh, elbow, right, 0.9, &|t| 0.052 + 0.008 * (std::f32::consts::PI * t).sin() - 0.014 * t, 8, MAT_SKIN);
        blob(&mut m, elbow, Vec3::splat(0.037), MAT_SKIN, 0.5, 0.85, 5);
        let fside = (wrist - elbow).cross(Vec3::Y).normalize_or_zero();
        limb(&mut m, elbow, wrist, fside, 0.7, &|t| 0.04 + 0.006 * (1.0 - t) * (std::f32::consts::PI * (t / 0.5).min(1.0)).sin() - 0.016 * t, 8, MAT_SKIN);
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
