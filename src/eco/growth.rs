//! Simulace růstu stromu: samoorganizující se model soutěže pupenů o světlo.
//!
//! Postup podle Palubicki et al. 2009 („Self-organizing tree models for image synthesis“,
//! ACM SIGGRAPH): strom je soustava metamerů (internodium + list + úžlabní pupen). Každý rok (přírůstek):
//! 1. **Světlo** – stínová mřížka (shadow propagation): každý pupen a olistěný uzel vrhá stín do
//!    jehlanu buněk pod sebou s útlumem `a·b^-q`; expozice pupenu Q = max(C − s + a, 0) / C.
//!    Mimo prostor koruny (sousední stromy, porost) dostane pupen méně světla (obal koruny).
//! 2. **Zdroje** – Q se sčítá od pupenů k bázi (basipetálně), u báze vznikne v = α·Q a dělí se
//!    k pupenům podle Borchert–Honda (1984): v hlavní ose λ·Q_m, v postranní (1−λ)·Q_l.
//! 3. **Růst** – pupen s v ≥ 1 vyžene letorost o ⌊v⌋ metamerech. Směr = dosavadní směr + směr
//!    k nejmenšímu stínu (fototropismus) + gravitropismus/plagiotropie podle architektury druhu.
//!    Nové pupeny podle fylotaxe (střídavé 137,5°, vstřícné, přeslenité) a rytmu růstu (patra).
//! 4. **Opad větví** – větev, jejíž světlo na metamer klesne pod práh, uschne a odpadne
//!    (samočištění kmene – vzniká holý kmen pod korunou). Spící pupeny po několika letech odumřou.
//!
//! Architektura (Hallé, Oldeman & Tomlinson 1978) určuje parametry: Aubréville/Massart (rytmická
//! patra vodorovných větví), Roux (spojité větvení, vodorovné větve), Rauh/Attims (vystoupavé větve),
//! Troll (oblouky os, rozložitá koruna), Leeuwenberg/Champagnat (sympodiální moduly).
//! Výsledek je kostra (segmenty) s tloušťkami podle pipe modelu (Shinozaki et al. 1964).
use super::shape::Rng;
use super::species::*;
use glam::Vec3;

/// Segment kostry (jedno internodium).
#[derive(Clone, Debug)]
pub struct GSeg {
    pub a: Vec3,
    pub b: Vec3,
    pub parent: Option<usize>,
    /// pokračování osy rodiče (terminální pupen); false = začátek postranní větve
    pub main: bool,
    /// řád větvení (0 = kmen)
    pub order: u32,
    /// rok vzniku
    pub born: u32,
    /// poloměr (m) podle pipe modelu
    pub radius: f32,
    /// světelná expozice (0..1) – listy jen na osvětlených letorostech
    pub light: f32,
}

pub struct Grown {
    pub segs: Vec<GSeg>,
    /// poslední rok simulace (letorosty s `born >= years-1` nesou listy)
    pub years: u32,
    #[allow(dead_code)]
    pub internode: f32,
    pub center: Vec3,
    pub extent: f32,
}

/// Parametry růstu odvozené z druhu a jeho architektonického modelu.
#[derive(Clone, Debug)]
pub struct Params {
    pub height: f32,
    pub crown: f32,
    pub crown_base: f32,
    pub internode: f32,
    /// apikální kontrola Borchert–Honda (0,5 = vyrovnané, 0,7 = silná hlavní osa)
    pub lambda: f32,
    pub alpha: f32,
    pub branch_angle: f32,
    pub divergence: f32,
    /// pupenů v uzlu (1 střídavé, 2 vstřícné, 3+ přeslen)
    pub buds_per_node: u32,
    /// pupenů v uzlu postranních os (rytmické větve: kolik nových os vyrazí na konci přírůstku)
    pub lat_buds: u32,
    /// apikální kontrola v uzlech kmene (monopodiální kmen = silná)
    pub lambda_trunk: f32,
    /// rytmický růst: postranní pupeny jen v posledním uzlu přírůstku (patra)
    pub rhythmic: bool,
    /// postranní osy rostou spojitě i u rytmického kmene (Massart: patra větví, větve s jemnými větévkami)
    pub lat_continuous: bool,
    pub flush: u32,
    /// sympodiální růst: vrchol po přírůstku odumře (květenství), pokračují postranní pupeny
    pub sympodial: bool,
    /// plagiotropie postranních os 0..1 (tah k vodorovné)
    pub plagio: f32,
    pub gravi_main: f32,
    pub gravi_lat: f32,
    /// převisání koncových letorostů (Champagnat, převislé větve)
    pub weep: f32,
    /// váha fototropismu (směr k nejmenšímu stínu)
    pub photo: f32,
    /// práh opadu větve (světlo na metamer)
    pub shed: f32,
    pub stems: u32,
    pub shrub: bool,
    /// hustota stínu olistění (jemné jehlicovité větévky Casuariny stíní málo)
    pub shade: f32,
    /// tvar obalu koruny: 0 elipsoid, 1 kužel (Massart), 2 pagoda (Aubréville), 3 deštník (Troll)
    pub envelope: u32,
}

impl Params {
    pub fn from_species(sp: &Species, height: f32, crown: f32) -> Params {
        let arch = sp.form.architecture.as_str();
        let shrub = sp.form.kind == FormKind::Shrub;
        let lb = &sp.form.branching;
        let arr = sp.form.leaf.arrangement;
        let buds = match arr {
            LeafArrangement::Opposite => 2,
            LeafArrangement::Whorled => 3,
            _ => 1,
        };
        // délka metameru: kostra má ~25–35 metamerů na výšku stromu (jemnější větvičky nese olistění)
        let internode = (height / 30.0).clamp(0.12, 0.55);
        let mut p = Params {
            height,
            crown,
            crown_base: 0.4,
            internode,
            lambda: 0.56,
            alpha: 3.5,
            branch_angle: lb.angle_deg.clamp(25.0, 80.0).to_radians(),
            divergence: lb.phyllotaxis_deg.to_radians(),
            buds_per_node: buds,
            lat_buds: buds,
            lambda_trunk: 0.68,
            rhythmic: false,
            lat_continuous: false,
            flush: 3,
            sympodial: false,
            plagio: 0.3,
            gravi_main: 0.5,
            gravi_lat: 0.06,
            weep: 0.0,
            photo: 0.25,
            shed: 0.1,
            stems: 1,
            shrub,
            shade: 1.0,
            envelope: 0,
        };
        let tier = |len: f32| ((lb.internode_m.max(0.3) / len).round() as u32).clamp(2, 5);
        match arch {
            "Aubréville" => {
                // průběžný kmen s rytmickými patry 4–6 vodorovných větví, větve sympodiální s růžicemi
                p.rhythmic = true;
                p.flush = tier(internode);
                p.buds_per_node = 5;
                p.lat_buds = 2;
                p.lambda_trunk = 0.75;
                p.plagio = 0.9;
                p.gravi_lat = 0.0;
                p.lambda = 0.62;
                p.crown_base = 0.35;
                p.envelope = 2;
                p.branch_angle = 80f32.to_radians();
            }
            "Massart" => {
                p.rhythmic = true;
                p.flush = tier(internode);
                p.buds_per_node = 4;
                p.lat_buds = 1;
                p.lat_continuous = true;
                p.lambda_trunk = 0.66;
                p.shade = 0.4;
                p.shed = 0.04;
                p.plagio = 0.7;
                p.gravi_main = 0.9;
                p.lambda = 0.68;
                p.crown_base = 0.25;
                p.envelope = 1;
                p.branch_angle = 70f32.to_radians();
            }
            "Rauh" => {
                p.rhythmic = true;
                p.flush = tier(internode);
                p.buds_per_node = 3;
                p.plagio = 0.0;
                p.gravi_lat = 0.25;
                p.lambda = 0.55;
                p.branch_angle = 45f32.to_radians();
            }
            "Roux" => {
                p.plagio = 0.65;
                p.lambda = 0.6;
                p.crown_base = 0.35;
                p.branch_angle = p.branch_angle.max(55f32.to_radians());
            }
            "Attims" => {
                p.plagio = 0.05;
                p.gravi_lat = 0.22;
                p.lambda = 0.55;
                p.crown_base = 0.3;
            }
            "Troll" => {
                // všechny osy plagiotropní: kmen vzniká vzpřimováním bází, koruna rozložitá
                p.plagio = 0.55;
                p.lambda_trunk = 0.56;
                p.gravi_main = 0.3;
                p.gravi_lat = 0.04;
                p.lambda = 0.52;
                p.crown_base = 0.3;
                p.envelope = 3;
            }
            "Champagnat" => {
                p.sympodial = true;
                p.plagio = 0.0;
                p.gravi_lat = 0.15;
                p.weep = 0.35;
                p.lambda = 0.5;
                p.lambda_trunk = 0.6;
                p.envelope = 3;
            }
            "Leeuwenberg" => {
                p.sympodial = true;
                p.rhythmic = true;
                p.flush = 2;
                p.buds_per_node = 3;
                p.lat_buds = 3;
                p.lambda_trunk = 0.5;
                p.plagio = 0.0;
                p.gravi_main = 0.25;
                p.gravi_lat = 0.2;
                p.lambda = 0.5;
                p.branch_angle = 40f32.to_radians();
            }
            _ => {}
        }
        if shrub {
            p.crown_base = 0.08;
            p.stems = 3;
            p.internode = (height / 16.0).clamp(0.08, 0.3);
            p.shed = 0.12;
        }
        if sp.form.kind == FormKind::Mangrove {
            p.crown_base = p.crown_base.min(0.3);
        }
        p
    }
}

#[derive(Clone)]
struct Bud {
    seg: usize,
    dir: Vec3,
    terminal: bool,
    alive: bool,
    order: u32,
    q: f32,
    v: f32,
    opt: Vec3,
    sleep: u32,
}

/// Stínová mřížka (Palubicki 2009, „shadow propagation“).
struct Shadow {
    n: [i32; 3],
    org: Vec3,
    cell: f32,
    s: Vec<f32>,
}

const SH_A: f32 = 1.0;
const SH_B: f32 = 1.9;
const SH_Q: i32 = 6;

impl Shadow {
    fn idx(&self, p: Vec3) -> Option<usize> {
        let c = ((p - self.org) / self.cell).floor();
        let (x, y, z) = (c.x as i32, c.y as i32, c.z as i32);
        if x < 0 || y < 0 || z < 0 || x >= self.n[0] || y >= self.n[1] || z >= self.n[2] {
            return None;
        }
        Some(((z * self.n[1] + y) * self.n[0] + x) as usize)
    }
    fn get(&self, p: Vec3) -> f32 {
        self.idx(p).map(|i| self.s[i]).unwrap_or(0.0)
    }
    fn cast(&mut self, p: Vec3, k: f32) {
        let c = ((p - self.org) / self.cell).floor();
        let (x0, y0, z0) = (c.x as i32, c.y as i32, c.z as i32);
        for q in 0..=SH_Q {
            let y = y0 - q;
            if y < 0 {
                break;
            }
            if y >= self.n[1] {
                continue;
            }
            let add = k * SH_A * SH_B.powi(-q);
            for z in (z0 - q).max(0)..=(z0 + q).min(self.n[2] - 1) {
                for x in (x0 - q).max(0)..=(x0 + q).min(self.n[0] - 1) {
                    self.s[((z * self.n[1] + y) * self.n[0] + x) as usize] += add;
                }
            }
        }
    }
}

/// Faktor prostoru obalu koruny 0..1 (zastoupení sousedního porostu a dostupného prostoru).
fn envelope(p: &Params, pos: Vec3) -> f32 {
    let h = p.height;
    let cb = p.crown_base * h;
    if pos.y > h * 1.02 {
        return 0.0;
    }
    let ry = ((h - cb) * 0.5).max(0.3);
    let cy = cb + ry;
    let rxz = (pos.x * pos.x + pos.z * pos.z).sqrt();
    let t = ((pos.y - cb) / (h - cb).max(0.1)).clamp(0.0, 1.0);
    let rmax = match p.envelope {
        1 => p.crown * (1.0 - t).powf(0.9).max(0.08) * 1.1,
        2 => p.crown * (1.0 - 0.72 * t) * (0.9 + 0.1 * (1.0 - t)),
        3 => p.crown * (1.0 - (2.0 * t - 1.0).max(0.0).powi(2)).max(0.0).sqrt().max(0.1),
        _ => {
            let dy = (pos.y - cy) / ry;
            p.crown * (1.0 - dy * dy).max(0.0).sqrt()
        }
    };
    let below = if pos.y < cb { ((pos.y - cb * 0.75) / (cb * 0.25).max(0.05)).clamp(0.0, 1.0) } else { 1.0 };
    let side = 1.0 - ((rxz - rmax) / (p.crown * 0.15)).clamp(0.0, 1.0);
    below * side
}

fn b_order(b: &Bud) -> u32 {
    b.order
}

fn perp(d: Vec3) -> Vec3 {
    let a = if d.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
    d.cross(a).normalize()
}

fn rotate(v: Vec3, axis: Vec3, ang: f32) -> Vec3 {
    let (s, c) = ang.sin_cos();
    v * c + axis.cross(v) * s + axis * axis.dot(v) * (1.0 - c)
}

/// Spustí simulaci růstu a vrátí kostru s tloušťkami.
pub fn grow(p: &Params, seed: u64, trunk_r: f32) -> Grown {
    let mut rng = Rng::new(seed ^ 0x6A0F_17EE);
    let l = p.internode;
    let mut segs: Vec<GSeg> = Vec::new();
    let mut alive: Vec<bool> = Vec::new();
    let mut buds: Vec<Bud> = Vec::new();
    // semenáček: kmen (u keřů několik stonků od země)
    for s in 0..p.stems {
        let dir = if p.stems > 1 {
            let a = s as f32 / p.stems as f32 * std::f32::consts::TAU + rng.f();
            Vec3::new(a.cos() * 0.45, 1.0, a.sin() * 0.45).normalize()
        } else {
            Vec3::new(rng.f() - 0.5, 8.0, rng.f() - 0.5).normalize()
        };
        segs.push(GSeg { a: Vec3::ZERO, b: dir * l, parent: None, main: true, order: 0, born: 0, radius: 0.0, light: 1.0 });
        alive.push(true);
        buds.push(Bud { seg: segs.len() - 1, dir, terminal: true, alive: true, order: 0, q: 0.0, v: 0.0, opt: dir, sleep: 0 });
    }
    let cell = l;
    let half = p.crown * 1.4 + 2.0 * l;
    let nxz = ((2.0 * half) / cell).ceil() as i32 + 1;
    let ny = ((p.height * 1.15 + 2.0 * l) / cell).ceil() as i32 + 1;
    let mut node_count: u32 = 0;
    let max_years = 60u32;
    let mut year = 0;
    while year < max_years {
        year += 1;
        // 1) světlo: stínová mřížka z živých pupenů a olistěných (mladých) uzlů
        let mut sh = Shadow { n: [nxz, ny, nxz], org: Vec3::new(-half, -l, -half), cell, s: vec![0.0; (nxz * ny * nxz) as usize] };
        for (i, s) in segs.iter().enumerate() {
            if alive[i] && s.born + 2 >= year {
                sh.cast(s.b, p.shade);
            }
        }
        let c_full = 4.0f32;
        for b in buds.iter_mut().filter(|b| b.alive) {
            let pos = segs[b.seg].b;
            let s = sh.get(pos);
            // kmen roste vzhůru i pásmem pod korunou (světlo shora), postranní pupeny tam živoří
            let env = if b.order == 0 && b.terminal && pos.y < p.height * 0.9 { envelope(p, pos).max(1.0) } else { envelope(p, pos) };
            b.q = ((c_full - s + SH_A) / c_full).clamp(0.0, 1.0) * env;
            // optimální směr: sousední buňka s nejmenším stínem v kuželu kolem směru pupenu
            let mut best = f32::MAX;
            let mut bd = b.dir;
            for dz in -1..=1 {
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        if dx == 0 && dy == 0 && dz == 0 {
                            continue;
                        }
                        let d = Vec3::new(dx as f32, dy as f32, dz as f32).normalize();
                        if d.dot(b.dir) < 0.2 {
                            continue;
                        }
                        let v = sh.get(pos + d * cell) + 0.15 * d.dot(b.dir).max(0.0).mul_add(-1.0, 1.0);
                        if v < best {
                            best = v;
                            bd = d;
                        }
                    }
                }
            }
            b.opt = bd;
        }
        // 2) basipetální součet světla
        let n = segs.len();
        let mut q = vec![0.0f32; n];
        let mut size = vec![0u32; n];
        let mut bud_at: Vec<Vec<usize>> = vec![Vec::new(); n];
        for (bi, b) in buds.iter().enumerate() {
            if b.alive {
                bud_at[b.seg].push(bi);
                q[b.seg] += b.q;
            }
        }
        let mut kids: Vec<Vec<usize>> = vec![Vec::new(); n];
        for i in 0..n {
            if alive[i] {
                if let Some(pa) = segs[i].parent {
                    kids[pa].push(i);
                }
            }
        }
        for i in (0..n).rev() {
            if !alive[i] {
                continue;
            }
            size[i] += 1;
            if let Some(pa) = segs[i].parent {
                q[pa] += q[i];
                size[pa] += size[i];
            }
        }
        // 4) opad: postranní větve s malým světlem na metamer (od 3. roku) uschnou
        let mut shed_any = false;
        for i in 0..n {
            if alive[i] && !segs[i].main && year > segs[i].born + 2 && size[i] >= 2 {
                let ratio = q[i] / size[i] as f32;
                if ratio < p.shed * 0.5 {
                    // celý podstrom
                    let mut stack = vec![i];
                    while let Some(k) = stack.pop() {
                        alive[k] = false;
                        stack.extend(kids[k].iter().copied());
                        for &bi in &bud_at[k] {
                            buds[bi].alive = false;
                        }
                    }
                    shed_any = true;
                }
            }
        }
        if shed_any {
            for i in 0..n {
                if !alive[i] {
                    q[i] = 0.0;
                }
            }
        }
        // 3) Borchert–Honda: zdroje od báze k pupenům
        let mut vin = vec![0.0f32; n];
        for i in 0..n {
            if alive[i] && segs[i].parent.is_none() {
                vin[i] = p.alpha * q[i];
            }
        }
        for i in 0..n {
            if !alive[i] || vin[i] <= 0.0 {
                continue;
            }
            // položky na konci segmentu: dětské segmenty a pupeny
            let lam = if segs[i].order == 0 { p.lambda_trunk } else { p.lambda };
            let mut w_sum = 0.0;
            let mut items: Vec<(bool, usize, f32)> = Vec::new(); // (je_segment, index, váha)
            for &k in &kids[i] {
                let w = if segs[k].main { lam } else { 1.0 - lam } * q[k];
                items.push((true, k, w));
                w_sum += w;
            }
            for &bi in &bud_at[i] {
                if !buds[bi].alive {
                    continue;
                }
                let w = if buds[bi].terminal { lam } else { 1.0 - lam } * buds[bi].q;
                items.push((false, bi, w));
                w_sum += w;
            }
            if w_sum <= 1e-6 {
                continue;
            }
            for (is_seg, k, w) in items {
                let v = vin[i] * w / w_sum;
                if is_seg {
                    vin[k] = v;
                } else {
                    buds[k].v = v;
                }
            }
        }
        // 5) růst pupenů
        let nb = buds.len();
        let mut grew = 0;
        for bi in 0..nb {
            if !buds[bi].alive {
                continue;
            }
            let mut v = buds[bi].v;
            buds[bi].v = 0.0;
            // rytmická patra: pupeny přeslenu na kmeni jsou preformované a vyraší hned příští rok
            if p.rhythmic && buds[bi].order == 1 && buds[bi].sleep == 0 && buds[bi].q > 0.15 {
                v = v.max(1.0);
            }
            let rhythm = p.rhythmic && !(p.lat_continuous && b_order(&buds[bi]) > 0);
            let max_m = if rhythm { p.flush } else { 3 };
            let nm = (v.floor() as u32).min(max_m);
            if nm == 0 {
                buds[bi].sleep += 1;
                if !buds[bi].terminal && buds[bi].sleep > 4 {
                    buds[bi].alive = false;
                }
                continue;
            }
            // rytmický růst: přírůstek má vždy celou délku (preformované metamery)
            let nm = if rhythm { max_m } else { nm };
            let b = buds[bi].clone();
            buds[bi].alive = false;
            grew += 1;
            let mut parent = b.seg;
            let mut dir = b.dir;
            let mut pos = segs[b.seg].b;
            let order = b.order;
            for m in 0..nm {
                // tropismy
                let trop = if order == 0 && !p.shrub {
                    Vec3::Y * p.gravi_main
                } else {
                    Vec3::Y * (p.gravi_lat - p.weep * (year.saturating_sub(segs[parent].born)) as f32 * 0.02) - Vec3::Y * (p.plagio * dir.y * 0.9)
                };
                let photo = b.opt * p.photo * if order == 0 { 0.4 } else { 1.0 };
                dir = (dir + photo + trop + (rng.unit()) * 0.12).normalize_or_zero();
                if dir == Vec3::ZERO {
                    dir = Vec3::Y;
                }
                let np = pos + dir * l * (0.85 + 0.3 * rng.f());
                segs.push(GSeg { a: pos, b: np, parent: Some(parent), main: m > 0 || b.terminal, order, born: year, radius: 0.0, light: b.q });
                alive.push(true);
                let si = segs.len() - 1;
                parent = si;
                pos = np;
                node_count += 1;
                // postranní pupeny v uzlu
                let last = m + 1 == nm;
                let per = if order == 0 { p.buds_per_node } else { p.lat_buds };
                let k = if rhythm { if last { per } else { 0 } } else { per };
                let u0 = perp(dir);
                for j in 0..k {
                    let az = node_count as f32 * p.divergence + j as f32 * std::f32::consts::TAU / k as f32 + rng.f() * 0.3;
                    let side = rotate(u0, dir, az);
                    let mut bd = (dir * p.branch_angle.cos() + side * p.branch_angle.sin()).normalize();
                    if p.plagio > 0.5 && order == 0 {
                        // patrové větve vyrážejí skoro vodorovně
                        bd = Vec3::new(bd.x, bd.y * 0.35, bd.z).normalize();
                    }
                    buds.push(Bud { seg: si, dir: bd, terminal: false, alive: true, order: order + 1, q: 0.0, v: 0.0, opt: bd, sleep: 0 });
                }
            }
            // terminální pupen (u sympodiálních os po přírůstku odumře – květenství)
            let sympod = p.sympodial && (order > 0 || p.shrub);
            if !sympod {
                buds.push(Bud { seg: parent, dir, terminal: true, alive: true, order, q: 0.0, v: 0.0, opt: dir, sleep: 0 });
            }
        }
        // konec: dosažena výška a koruna, nebo nic neroste
        if std::env::var("TERRA_GROWTH_DEBUG").is_ok() {
            let nb = buds.iter().filter(|b| b.alive).count();
            let qs: f32 = buds.iter().filter(|b| b.alive).map(|b| b.q).sum();
            eprintln!("rok {year}: segmentu {}, pupenu {nb}, sum Q {qs:.1}, rostlo {grew}", segs.len());
        }
        let top = segs.iter().zip(&alive).filter(|(_, a)| **a).map(|(s, _)| s.b.y).fold(0.0, f32::max);
        if grew == 0 || (top > p.height * 0.97 && year > 8) || segs.len() > if p.shrub { 2200 } else { 6000 } {
            break;
        }
    }
    // jen živé segmenty, nové indexy (rodič má vždy nižší index)
    let mut remap = vec![usize::MAX; segs.len()];
    let mut out: Vec<GSeg> = Vec::new();
    for (i, s) in segs.iter().enumerate() {
        if !alive[i] {
            continue;
        }
        let parent = s.parent.map(|pa| remap[pa]);
        if parent == Some(usize::MAX) {
            continue;
        }
        remap[i] = out.len();
        let mut g = s.clone();
        g.parent = parent;
        out.push(g);
    }
    compute_radii(&mut out, trunk_r, year);
    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for s in &out {
        lo = lo.min(s.b);
        hi = hi.max(s.b);
    }
    let center = (lo + hi) * 0.5;
    let extent = ((hi - lo) * 0.5).max_element().max(0.5);
    Grown { segs: out, years: year, internode: l, center, extent }
}

/// Tloušťky podle pipe modelu: r^e = Σ r_i^e (Shinozaki 1964; da Vinci e = 2, měřené stromy 2–3, zde 2,5).
/// Koncový letorost má r_tip; báze se škáluje na poloměr kmene druhu.
fn compute_radii(segs: &mut [GSeg], trunk_r: f32, years: u32) {
    let n = segs.len();
    // da Vinci / pipe model s exponentem 2: průřez větve = součet průřezů dceřiných větví
    let e = 2.5f32;
    let mut acc = vec![0.0f32; n];
    let mut has_kid = vec![false; n];
    for i in 0..n {
        if let Some(pa) = segs[i].parent {
            has_kid[pa] = true;
        }
    }
    for i in (0..n).rev() {
        if !has_kid[i] {
            acc[i] += 1.0;
        }
        if let Some(pa) = segs[i].parent {
            acc[pa] += acc[i];
        }
    }
    let total = (0..n).filter(|&i| segs[i].parent.is_none()).map(|i| acc[i]).fold(0.0, f32::max).max(1.0);
    for i in 0..n {
        let pipe = trunk_r * (acc[i] / total).powf(1.0 / e);
        // kostra je hrubší než skutečný strom (koncový výhon zastupuje svazek letorostů), proto mladé
        // osy omezuje i jejich stáří: letorost ~4 mm, každý rok druhotného tloustnutí ~+6 mm
        let age = years.saturating_sub(segs[i].born);
        let a = age as f32;
        let cap = 0.004 + 0.006 * a.powf(1.3);
        let w = ((a - 2.0) / 4.0).clamp(0.0, 1.0);
        let w = w * w * (3.0 - 2.0 * w);
        segs[i].radius = (pipe.min(cap) * (1.0 - w) + pipe * w).max(0.0035);
    }
}
