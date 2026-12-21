//! Geometrie stromu z růstové simulace jako jeden hladký povrch.
//!
//! - **Osy**: kostra se rozloží na osy (kmen, větve 1., 2., … řádu); každá osa je jedna spojitá trubice
//!   po Catmull-Rom spline přes uzly s rámcem paralelního přenosu – žádné válcové články ani zlomy.
//! - **Spoje větví bez švů**: vrcholy začátku postranní osy se promítají na izoplochu hladkého
//!   sjednocení (polynomiální smooth-min, Quilez) vlastního povrchu a povrchu mateřské osy. Vzniká límec
//!   větve (branch collar), který tečně přechází do mateřského povrchu; část „pod“ mateřskou kůrou se
//!   složí do okraje límce (degenerované trojúhelníky). Mateřská osa svůj povrch nemění, takže se
//!   plochy nepřekrývají (žádný z-fighting) a normály na okraji límce splývají.
//! - **Kmen**: kořenový náběh a opěrné kořeny (laloky), nepravidelný průřez (nízkofrekvenční harmonické),
//!   kůra parametrizovaná podél každé osy (úhel, délka, poloměr) – vzor trhlin počítá shader.
//! - **Listy**: počet z listové plochy koruny (LAI × průmět koruny / plocha listu), postavení podle
//!   fylotaxe druhu na mladých letorostech, tvar čepele kreslí GPU (`LeafRec`, vertex pulling).
use super::growth::{GSeg, Grown};
use super::shape::{oct_encode, pack, Lod, LeafRec, PlantMesh, Rng, Vertex, MAT_BARK};
use super::species::*;
use glam::Vec3;

/// Ostrost hladkého sjednocení vůči poloměru dceřiné větve (velikost límce).
const COLLAR_K: f32 = 0.6;

fn perp(d: Vec3) -> Vec3 {
    let a = if d.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
    d.cross(a).normalize()
}

/// polynomiální smooth-min (Quilez)
fn smin(a: f32, b: f32, k: f32) -> f32 {
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}

struct Axis {
    parent: Option<usize>,
    /// index vzorku mateřské osy v místě odbočení
    attach: usize,
    c: Vec<Vec3>,
    t: Vec<Vec3>,
    u: Vec<Vec3>,
    v: Vec<Vec3>,
    s: Vec<f32>,
    r: Vec<f32>,
    /// fáze harmonických nepravidelnosti průřezu
    ph: [f32; 4],
    irr: f32,
    trunk: bool,
    /// výška terénu na ose (s, kde osa protíná y = 0), pro kořenový náběh
    s_ground: f32,
    buttress: f32,
    lobes: f32,
}

impl Axis {
    /// poloměr povrchu ve vzorku `k` (interpolace mezi k a k+1 parametrem `f`) a úhlu `a`
    fn rho(&self, s: f32, r: f32, a: f32) -> f32 {
        let irr = 1.0
            + self.irr
                * (0.5 * (2.0 * a + self.ph[0] + 0.35 * s).sin() + 0.3 * (3.0 * a + self.ph[1] - 0.5 * s).sin() + 0.2 * (5.0 * a + self.ph[2] + 0.8 * s).sin());
        let mut f = 1.0;
        if self.trunk {
            let h = (s - self.s_ground).max(0.0);
            let fl = (-h / (r * 1.6).max(0.05)).exp();
            let lob = (self.lobes * a + self.ph[3]).cos().max(0.0).powi(3);
            f += fl * (0.45 + self.buttress * lob) + (-h / (r * 5.0).max(0.1)).exp() * 0.12;
        }
        r * irr * f
    }

    /// vzdálenost bodu od povrchu osy (záporná uvnitř) – hledá nejbližší úsek v okně kolem `hint`
    fn dist(&self, p: Vec3, hint: usize, win: usize) -> f32 {
        let n = self.c.len();
        let lo = hint.saturating_sub(win);
        let hi = (hint + win).min(n - 1);
        let mut best = f32::MAX;
        let mut bk = (lo, 0.0f32);
        for k in lo..hi.max(lo + 1).min(n - 1) {
            let a = self.c[k];
            let b = self.c[k + 1];
            let ab = b - a;
            let f = ((p - a).dot(ab) / ab.length_squared().max(1e-12)).clamp(0.0, 1.0);
            let d = (p - (a + ab * f)).length_squared();
            if d < best {
                best = d;
                bk = (k, f);
            }
        }
        if n == 1 {
            return (p - self.c[0]).length() - self.r[0];
        }
        let (k, f) = bk;
        let k1 = (k + 1).min(n - 1);
        let c = self.c[k].lerp(self.c[k1], f);
        let u = self.u[k].lerp(self.u[k1], f);
        let v = self.v[k].lerp(self.v[k1], f);
        let q = p - c;
        let a = q.dot(v).atan2(q.dot(u));
        let s = self.s[k] + (self.s[k1] - self.s[k]) * f;
        let r = self.r[k] + (self.r[k1] - self.r[k]) * f;
        q.length() - self.rho(s, r, a)
    }
}

/// Osy z kostry: řetězce segmentů, kde pokračování nese `main`.
fn chains(segs: &[GSeg]) -> Vec<Vec<usize>> {
    let n = segs.len();
    let mut main_kid = vec![usize::MAX; n];
    for (i, s) in segs.iter().enumerate() {
        if let Some(p) = s.parent {
            if s.main && main_kid[p] == usize::MAX {
                main_kid[p] = i;
            }
        }
    }
    let mut out = Vec::new();
    for (i, s) in segs.iter().enumerate() {
        let starts = match s.parent {
            None => true,
            Some(p) => main_kid[p] != i,
        };
        if !starts {
            continue;
        }
        let mut ch = vec![i];
        let mut k = i;
        while main_kid[k] != usize::MAX {
            k = main_kid[k];
            ch.push(k);
        }
        out.push(ch);
    }
    out
}

fn catmull(p0: Vec3, p1: Vec3, p2: Vec3, p3: Vec3, t: f32) -> Vec3 {
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * ((2.0 * p1) + (-p0 + p2) * t + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2 + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3)
}

fn sides_for(lod: Lod, r: f32) -> u32 {
    let base = if r > 0.25 {
        28
    } else if r > 0.12 {
        20
    } else if r > 0.05 {
        12
    } else if r > 0.02 {
        8
    } else if r > 0.008 {
        5
    } else if r > 0.0055 {
        4
    } else {
        3
    };
    match lod {
        Lod::Full => base,
        Lod::Mid => (base / 2).max(4),
        Lod::Far => (base / 4).max(3),
    }
}

fn min_r(lod: Lod) -> f32 {
    match lod {
        Lod::Full => 0.0,
        Lod::Mid => 0.02,
        Lod::Far => 0.05,
    }
}

/// Vytvoří kůru (hladký povrch os) a listy stromu z růstové simulace.
pub fn build(m: &mut PlantMesh, sp: &Species, g: &Grown, lod: Lod, seed: u64) {
    let mut rng = Rng::new(seed ^ 0x7EE_5EED);
    let segs = &g.segs;
    let ch = chains(segs);
    // segment -> (osa, index kontrolního bodu jeho konce)
    let mut seg_axis = vec![(usize::MAX, 0usize); segs.len()];
    let mut axes: Vec<Axis> = Vec::new();
    // kontrolní body -> index vzorku (pro odbočení)
    let mut ctrl_sample: Vec<Vec<usize>> = Vec::new();
    let buttress = match sp.id.as_str() {
        "terminalia_catappa" | "barringtonia_asiatica" | "pisonia_grandis" | "calophyllum_inophyllum" | "hernandia_nymphaeifolia" => 0.55,
        "artocarpus_altilis" | "ficus_tinctoria" | "bruguiera_gymnorrhiza" => 0.4,
        _ => 0.15,
    };
    let mr = min_r(lod);
    let center = g.center;
    let extent = g.extent;
    for chain in &ch {
        let first = &segs[chain[0]];
        let parent_axis = first.parent.map(|p| seg_axis[p].0);
        if let Some(pa) = parent_axis {
            if pa == usize::MAX {
                // mateřská osa vynechána (LOD) -> i tato
                for &k in chain {
                    seg_axis[k] = (usize::MAX, 0);
                }
                continue;
            }
        }
        if first.radius < mr && first.parent.is_some() {
            continue;
        }
        let trunk = first.parent.is_none();
        // kontrolní body a poloměry
        let mut pts: Vec<Vec3> = Vec::new();
        let mut rad: Vec<f32> = Vec::new();
        if trunk {
            let d = (first.b - first.a).normalize_or_zero();
            pts.push(first.a - d * 0.45);
            rad.push(first.radius);
        }
        pts.push(first.a);
        rad.push(first.radius);
        let mut used = 0;
        for &k in chain {
            if segs[k].radius < mr && used > 0 {
                break;
            }
            pts.push(segs[k].b);
            rad.push(segs[k].radius);
            used += 1;
        }
        // hladký průběh poloměru (pipe model dává skoky v místech odbočení)
        for i in (0..rad.len().saturating_sub(1)).rev() {
            rad[i] = rad[i].max(rad[i + 1]);
        }
        let tip_r = rad[rad.len() - 1];
        let np = pts.len();
        // vzorkování spline
        let mut c = Vec::new();
        let mut rr = Vec::new();
        let mut ctrl_idx = vec![0usize; np];
        let attach = first.parent.map(|p| {
            let (pa, ci) = seg_axis[p];
            ctrl_sample[pa][ci]
        });
        let parent_r = match (parent_axis, attach) {
            (Some(pa), Some(at)) => axes[pa].r[at.min(axes[pa].r.len() - 1)],
            _ => 0.0,
        };
        for i in 0..np - 1 {
            let p0 = if i == 0 { pts[0] * 2.0 - pts[1] } else { pts[i - 1] };
            let p3 = if i + 2 < np { pts[i + 2] } else { pts[np - 1] * 2.0 - pts[np - 2] };
            let len = (pts[i + 1] - pts[i]).length();
            let rm = (rad[i] + rad[i + 1]) * 0.5;
            let mut spacing = match lod {
                Lod::Full => (rm * 2.0).max(len / 3.0).clamp(0.05, 0.45),
                Lod::Mid => (rm * 3.5).max(len / 2.0).clamp(0.15, 0.8),
                Lod::Far => (rm * 5.0).max(len).clamp(0.3, 1.5),
            };
            if trunk && i <= 1 {
                spacing = spacing.min((rm * 0.25).max(0.03));
            }
            // jemnější vzorkování jen v oblasti límce u báze postranní osy (do vzdálenosti ~ poloměr
            // mateřské osy + několik poloměrů vlastních)
            let fine = if parent_axis.is_some() && i == 0 && rm > 0.009 { ((parent_r * 1.3 + rm * 3.0) / len.max(1e-4)).min(1.0) } else { 0.0 };
            let fine_sp = (rm * 0.5).max(0.006).min(parent_r * 0.3 + 0.006);
            let mut ts: Vec<f32> = Vec::new();
            let mut tcur = 0.0f32;
            while tcur < 1.0 - 1e-4 && ts.len() < 160 {
                ts.push(tcur);
                let sp_here = if tcur < fine { fine_sp } else { spacing };
                tcur += sp_here / len.max(1e-4);
            }
            ctrl_idx[i] = c.len();
            for &t in &ts {
                c.push(catmull(p0, pts[i], pts[i + 1], p3, t));
                rr.push(rad[i] + (rad[i + 1] - rad[i]) * t);
            }
        }
        ctrl_idx[np - 1] = c.len();
        c.push(pts[np - 1]);
        rr.push(tip_r);
        // tečny, délka, rámec paralelního přenosu
        let ns = c.len();
        let mut t = vec![Vec3::Y; ns];
        for k in 0..ns {
            let a = c[k.saturating_sub(1)];
            let b = c[(k + 1).min(ns - 1)];
            t[k] = (b - a).try_normalize().unwrap_or(if k > 0 { t[k - 1] } else { Vec3::Y });
        }
        let mut s = vec![0.0f32; ns];
        for k in 1..ns {
            s[k] = s[k - 1] + (c[k] - c[k - 1]).length();
        }
        let mut u = vec![Vec3::X; ns];
        let mut v = vec![Vec3::Z; ns];
        u[0] = perp(t[0]);
        for k in 0..ns {
            if k > 0 {
                let pu = u[k - 1];
                u[k] = (pu - t[k] * pu.dot(t[k])).try_normalize().unwrap_or_else(|| perp(t[k]));
            }
            v[k] = t[k].cross(u[k]);
        }
        let s_ground = if trunk { (0..ns).find(|&k| c[k].y >= 0.0).map(|k| s[k]).unwrap_or(0.0) } else { 0.0 };
        let ai = axes.len();
        let r0 = rr[0];
        axes.push(Axis {
            parent: parent_axis,
            attach: attach.unwrap_or(0),
            c,
            t,
            u,
            v,
            s,
            r: rr,
            ph: [rng.f() * 6.28, rng.f() * 6.28, rng.f() * 6.28, rng.f() * 6.28],
            irr: if r0 > 0.06 { 0.06 } else if r0 > 0.02 { 0.035 } else { 0.0 },
            trunk,
            s_ground,
            buttress,
            lobes: (4.0 + rng.f() * 3.0).floor(),
        });
        // mapování segment -> osa/kontrolní bod (kontrolní bod konce segmentu chain[j] je j+1 (+1 u kmene))
        let off = if trunk { 2 } else { 1 };
        for (j, &k) in chain.iter().enumerate().take(used) {
            seg_axis[k] = (ai, (j + off).min(np - 1));
        }
        ctrl_sample.push(ctrl_idx);
    }
    // -------------------------------------------------- povrch
    let mut stat = [(0usize, 0usize); 4];
    for ai in 0..axes.len() {
        let t0 = m.idx.len();
        mesh_axis(m, &axes, ai, lod, center, extent, &mut rng);
        let r0 = axes[ai].r[0];
        let cl = if r0 < 0.01 { 0 } else if r0 < 0.03 { 1 } else if r0 < 0.1 { 2 } else { 3 };
        stat[cl].0 += 1;
        stat[cl].1 += (m.idx.len() - t0) / 3;
    }
    if std::env::var("TERRA_COLLAR_DEBUG").is_ok() {
        eprintln!("{:?}: osy/trojuhelniky podle polomeru <1cm, <3cm, <10cm, vic: {:?}", lod, stat);
    }
    // -------------------------------------------------- listy
    leaves(m, sp, g, lod, &mut rng);
}

#[allow(clippy::too_many_arguments)]
fn mesh_axis(m: &mut PlantMesh, axes: &[Axis], ai: usize, lod: Lod, center: Vec3, extent: f32, rng: &mut Rng) {
    let ax = &axes[ai];
    let ns = ax.c.len();
    if ns < 2 {
        return;
    }
    let n = sides_for(lod, ax.r[0]);
    let cols = n + 1;
    let par = ax.parent.map(|p| &axes[p]);
    let k_col = |r: f32| (COLLAR_K * r).max(0.003);
    let var = rng.f();
    // okno hledání na mateřské ose: kolem místa odbočení
    let win = 24usize;
    let kk = k_col(ax.r[0]);
    // průmět vrcholu sloupce `j` z obecného místa osy (střed, rámec, poloměr, délka) na izoplochu
    // hladkého sjednocení s mateřskou osou; vrací (bod, leží pod mateřskou kůrou)
    let project = |c: Vec3, u: Vec3, v: Vec3, r: f32, s: f32, j: u32| -> (Vec3, bool) {
        let a = j as f32 / n as f32 * std::f32::consts::TAU;
        let d = u * a.cos() + v * a.sin();
        let rho = ax.rho(s, r, a);
        let Some(pa) = par else { return (c + d * rho, false) };
        if pa.dist(c, ax.attach, win) > kk + 2.5 * r {
            return (c + d * rho, false);
        }
        let f = |t: f32| smin(t - rho, pa.dist(c + d * t, ax.attach, win), kk);
        let step = (rho * 0.2).max(0.0015);
        let tmax = rho * 6.0 + kk * 4.0;
        let mut t0 = 0.0;
        let mut t1 = step;
        let mut found = false;
        while t1 < tmax {
            if f(t1) >= 0.0 {
                found = true;
                break;
            }
            t0 = t1;
            t1 += step;
        }
        if !found {
            // paprsek celý uvnitř mateřské osy (rovnoběžně s ní) -> pod kůrou
            return (c + d * rho, true);
        }
        for _ in 0..16 {
            let tm = 0.5 * (t0 + t1);
            if f(tm) >= 0.0 {
                t1 = tm;
            } else {
                t0 = tm;
            }
        }
        let tt = 0.5 * (t0 + t1);
        let p = c + d * tt;
        // čistě mateřský povrch (dceřiná osa daleko) -> pod kůrou
        (p, (tt - rho) - pa.dist(p, ax.attach, win) > 0.95 * kk)
    };
    let mut pos = vec![Vec3::ZERO; ns * cols as usize];
    let mut rim = vec![0usize; cols as usize];
    let mut in_collar = vec![false; ns * cols as usize];
    for k in 0..ns {
        for j in 0..cols {
            let (p, under) = project(ax.c[k], ax.u[k], ax.v[k], ax.r[k], ax.s[k], j);
            pos[k * cols as usize + j as usize] = p;
            in_collar[k * cols as usize + j as usize] = under;
        }
    }
    // okraj límce: první prstenec za posledním vrcholem pod kůrou; přesný přechod dohledá půlení
    // mezi prstenci, dřívější vrcholy sloupce se složí do okraje
    for j in 0..cols as usize {
        let mut first = 0;
        for k in (0..ns).rev() {
            if in_collar[k * cols as usize + j] {
                first = k + 1;
                break;
            }
        }
        let first = first.min(ns - 1);
        rim[j] = first;
        let mut p_rim = pos[first * cols as usize + j];
        if first > 0 {
            let (k0, k1) = (first - 1, first);
            let (mut l0, mut l1) = (0.0f32, 1.0f32);
            for _ in 0..12 {
                let lm = 0.5 * (l0 + l1);
                let c = ax.c[k0].lerp(ax.c[k1], lm);
                let t = ax.t[k0].lerp(ax.t[k1], lm).normalize_or_zero();
                let u = (ax.u[k0].lerp(ax.u[k1], lm) - t * 0.0).normalize_or_zero();
                let v = t.cross(u).normalize_or_zero();
                let r = ax.r[k0] + (ax.r[k1] - ax.r[k0]) * lm;
                let sv = ax.s[k0] + (ax.s[k1] - ax.s[k0]) * lm;
                let (p, under) = project(c, u, v, r, sv, j as u32);
                if under {
                    l0 = lm;
                } else {
                    l1 = lm;
                    p_rim = p;
                }
            }
        }
        pos[first * cols as usize + j] = p_rim;
        for k in 0..first {
            pos[k * cols as usize + j] = p_rim;
        }
    }
    if std::env::var("TERRA_COLLAR_DEBUG").is_ok() && ai < 40 {
        if let Some(pa) = par {
            let ds: Vec<f32> = (0..cols as usize).step_by(2).map(|j| pa.dist(pos[rim[j] * cols as usize + j], ax.attach, win)).collect();
            let ca: Vec<f32> = (0..ns.min(12)).map(|k| pa.dist(ax.c[k], ax.attach, win)).collect();
            eprintln!("osa {ai} r0 {:.3} rpar {:.3} attach {} rim {:?}\n  dist okraje {:?}\n  stred {:?}", ax.r[0], pa.r[ax.attach.min(pa.r.len()-1)], ax.attach, rim, ds, ca);
        }
    }
    let min_rim = *rim.iter().min().unwrap_or(&0);
    let k_start = min_rim.min(ns - 2);
    // vrcholy
    let base = m.verts.len() as u32;
    let rel = ((ax.c[ns / 2] - center).length() / extent).clamp(0.0, 1.0);
    for k in k_start..ns {
        let kp = k.saturating_sub(1).max(k_start);
        let kn = (k + 1).min(ns - 1);
        for j in 0..cols as usize {
            let p = pos[k * cols as usize + j];
            let jp = if j == 0 { n as usize - 1 } else { j - 1 };
            let jn = if j == n as usize { 1 } else { j + 1 };
            let ds = pos[kn * cols as usize + j] - pos[kp * cols as usize + j];
            let dt = pos[k * cols as usize + jn] - pos[k * cols as usize + jp];
            let radial = (p - ax.c[k]).normalize_or_zero();
            let mut nrm = dt.cross(ds).try_normalize().unwrap_or(radial);
            if nrm.dot(radial) < 0.0 {
                nrm = -nrm;
            }
            if ds.length_squared() < 1e-10 {
                nrm = radial;
            }
            // váha límce pro shader (zvrásnění kůry v límci, slábnoucí vzor trhlin)
            let srim = ax.s[rim[j]];
            let collar = if ax.parent.is_some() { (1.0 - (ax.s[k] - srim) / (ax.r[0] * 2.5).max(0.01)).clamp(0.0, 1.0) } else { 0.0 };
            // okluze: uvnitř koruny a u paty kmene tmavší
            let ao = (0.4 + 0.6 * rel) * if ax.trunk { 0.75 + 0.25 * ((p.y + 0.2) / 1.5).clamp(0.0, 1.0) } else { 1.0 };
            let tq = ((collar.clamp(0.0, 1.0) * 255.0 + 0.5) as u32) << 24;
            m.verts.push(Vertex {
                pos: p.to_array(),
                nrm: oct_encode(nrm),
                packed: (pack(MAT_BARK, var, ao) & 0x00FF_FFFF) | tq,
                bk: [j as f32 / n as f32, ax.s[k] + var * 17.0, ax.r[k]],
            });
        }
    }
    let rows = ns - k_start;
    for k in 0..rows - 1 {
        for j in 0..n {
            let i0 = base + (k as u32) * cols + j;
            let i1 = i0 + 1;
            let j0 = i0 + cols;
            let j1 = j0 + 1;
            // degenerované trojúhelníky (složené pod mateřskou kůrou) vynechat
            let pa = pos[(k + k_start) * cols as usize + j as usize];
            let pb = pos[(k + k_start + 1) * cols as usize + j as usize];
            let pc = pos[(k + k_start) * cols as usize + j as usize + 1];
            let pd = pos[(k + k_start + 1) * cols as usize + j as usize + 1];
            if (pb - pa).length_squared() + (pd - pc).length_squared() < 1e-12 {
                continue;
            }
            m.idx.extend_from_slice(&[i0, j0, i1, i1, j0, j1]);
        }
    }
    // čepička na konci osy
    let kl = ns - 1;
    let tip = ax.c[kl] + ax.t[kl] * ax.r[kl] * 0.6;
    let ti = m.verts.len() as u32;
    let ao = 0.4 + 0.6 * rel;
    m.verts.push(Vertex { pos: tip.to_array(), nrm: oct_encode(ax.t[kl]), packed: pack(MAT_BARK, var, ao), bk: [0.0, ax.s[kl] + var * 17.0 + ax.r[kl] * 0.6, ax.r[kl] * 0.5] });
    let last = base + ((kl - k_start) as u32) * cols;
    for j in 0..n {
        m.idx.extend_from_slice(&[last + j, ti, last + j + 1]);
    }
}

// ------------------------------------------------------------------ listy

/// kód tvaru pro shader (leaf.wgsl)
fn shape_code(sp: &Species) -> u32 {
    if sp.form.leaf.kind == LeafKind::Needle {
        return 8;
    }
    match sp.form.leaf.shape {
        LeafShape::Elliptic => 0,
        LeafShape::Obovate => 1,
        LeafShape::Ovate => 2,
        LeafShape::Cordate => 3,
        LeafShape::Orbicular => 4,
        LeafShape::Lanceolate => 5,
        LeafShape::Spatulate => 6,
        LeafShape::Lobed => 7,
    }
}

/// Zabalí list: tvar 4 b | variace 4 b | okluze 4 b | prověšení 8 b | prohnutí 4 b | řapík 4 b | tloušťka 4 b
#[allow(clippy::too_many_arguments)]
pub fn leaf_rec(base: Vec3, dir: Vec3, up: Vec3, len: f32, width: f32, shape: u32, var: f32, ao: f32, droop: f32, fold: f32, petiole: f32) -> LeafRec {
    let q4 = |v: f32| (v.clamp(0.0, 1.0) * 15.0 + 0.5) as u32;
    let q8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    let misc = (shape & 15) | (q4(var) << 4) | (q4(ao) << 8) | (q8(droop) << 12) | (q4(fold * 2.0) << 20) | (q4(petiole / 0.5) << 24);
    LeafRec { a: [base.x, base.y, base.z, len], b: [oct_encode(dir), oct_encode(up), width.to_bits(), misc] }
}

fn leaves(m: &mut PlantMesh, sp: &Species, g: &Grown, lod: Lod, rng: &mut Rng) {
    let lf = &sp.form.leaf;
    if lf.kind == LeafKind::None {
        return;
    }
    let segs = &g.segs;
    let n = segs.len();
    let mut has_kid = vec![false; n];
    for s in segs {
        if let Some(p) = s.parent {
            has_kid[p] = true;
        }
    }
    // olistěné letorosty: posledních ~2 přírůstků a koncové výhony
    let young: Vec<usize> = (0..n).filter(|&i| (segs[i].born + 1 >= g.years || (!has_kid[i] && segs[i].born + 3 >= g.years)) && segs[i].light > 0.02).collect();
    if young.is_empty() {
        return;
    }
    let lm = (lf.length_m.0 + lf.length_m.1) * 0.5;
    let wm = (lf.width_m.0 + lf.width_m.1) * 0.5;
    let shape = shape_code(sp);
    // skutečný počet listů: LAI × průmět koruny / plocha listu (tvarový faktor čepele ~0,65)
    let lai = if lf.lai > 0.0 { lf.lai } else { 3.0 };
    let crown_r = {
        let mut r: f32 = 0.0;
        for s in segs {
            r = r.max((s.b.x * s.b.x + s.b.z * s.b.z).sqrt());
        }
        r.max(0.3) * 0.85
    };
    let (area, w_eff) = if shape == 8 {
        // přesličník: „listy“ jsou zelené článkované větévky (fotosyntetizují místo šupinovitých listů)
        (lm * 0.0012, 0.0012)
    } else if lf.kind == LeafKind::Compound {
        (lm * wm * 0.65 * 0.5, wm)
    } else {
        (lm * wm * 0.65, wm)
    };
    let real = lai * std::f32::consts::PI * crown_r * crown_r / area.max(1e-6);
    // GPU strop pro prototyp: zbytek plochy se dorovná zvětšením listů (stejná listová plocha)
    let cap = if shape == 8 { 30_000.0 } else { 16_000.0 };
    let n_full = real.min(cap).max(40.0);
    let boost_full = (real / n_full).sqrt();
    let keep = match lod {
        Lod::Full => 1.0,
        Lod::Mid => 0.14,
        Lod::Far => 0.035,
    };
    let n_lod = (n_full * keep).max(12.0);
    let scale = boost_full * (n_full / n_lod).sqrt();
    m.leaf_count_real = real as u32;
    // rozdělit listy mezi letorosty podle světla
    let wsum: f32 = young.iter().map(|&i| segs[i].light.max(0.05)).sum();
    let div = sp.form.branching.phyllotaxis_deg.to_radians();
    let arr = lf.arrangement;
    let petiole = match lf.shape {
        LeafShape::Cordate | LeafShape::Orbicular => 0.32,
        LeafShape::Lobed => 0.2,
        _ => 0.1,
    } * if shape == 8 { 0.0 } else { 1.0 };
    let c = g.center;
    let ext = g.extent;
    let mut carry = 0.0f32;
    let mut carry_full = 0.0f32;
    let lat_ang = sp.form.branching.angle_deg.clamp(25.0, 70.0).to_radians();
    let weeping = sp.form.architecture == "Champagnat";
    // listů na jeden letorost (větvičku pod úrovní metameru kostry)
    let per_twig = match arr {
        LeafArrangement::Clustered => 9.0,
        LeafArrangement::Opposite => 8.0,
        LeafArrangement::Whorled => 9.0,
        LeafArrangement::Alternate => 7.0,
    } * (0.12 / lm.max(0.02)).clamp(0.5, 1.6);
    // zachování stejných listů napříč LOD: rozvržení letorostů závisí jen na plném počtu listů
    for &i in &young {
        let sgm = &segs[i];
        let wl = sgm.light.max(0.05) / wsum;
        carry += n_lod * wl;
        let cnt = carry.floor() as u32;
        carry -= cnt as f32;
        carry_full += n_full * wl;
        let cnt_full = carry_full.floor() as u32;
        carry_full -= cnt_full as f32;
        if cnt == 0 {
            continue;
        }
        let sdir = (sgm.b - sgm.a).normalize_or_zero();
        let su = perp(sdir);
        let sv = sdir.cross(su);
        let outer = ((sgm.b - c).length() / ext).clamp(0.0, 1.0);
        let ao = 0.35 + 0.65 * outer;
        // Letorosty: krátké tenké větvičky z uzlů mladého segmentu kostry; listy sedí na nich, ne přímo
        // na metru dlouhém článku kostry (jinak koruna vypadá jako „bambule“ na holých prutech).
        let twigs: Vec<Twig> = if shape == 8 {
            vec![Twig { p0: sgm.a, p1: sgm.a.lerp(sgm.b, 0.5), p2: sgm.b, r: sgm.radius }]
        } else {
            let mut tr = Rng::new(0x7_1A6 ^ (i as u64).wrapping_mul(0x9E37_79B9) ^ (sgm.b.x.to_bits() as u64) << 21);
            let n_tw = ((cnt_full.max(cnt) as f32 / per_twig).round() as usize).clamp(1, 10);
            let terminal = !has_kid[i];
            let ph = tr.f() * 6.28;
            (0..n_tw)
                .map(|tw| {
                    let clustered = arr == LeafArrangement::Clustered;
                    let rnd = tr.f();
                    let lt = if clustered { (lm * 0.9).clamp(0.04, 0.22) } else { (lm * 2.4).clamp(0.07, 0.5) } * (0.7 + 0.6 * rnd);
                    let (p0, d) = if terminal && tw + 1 == n_tw {
                        // vrcholový letorost prodlužuje osu
                        (sgm.b, (sdir + tr.unit() * 0.15).normalize_or_zero())
                    } else {
                        let f = if clustered { 0.7 + 0.3 * (tw as f32 + 0.5) / n_tw as f32 } else { 0.3 + 0.65 * (tw as f32 + 0.5) / n_tw as f32 };
                        let az = tw as f32 * div.max(1.4) + ph;
                        let radial = su * az.cos() + sv * az.sin();
                        let a = lat_ang * (0.8 + 0.4 * tr.f());
                        let up = if weeping { -0.25 } else { 0.25 };
                        (sgm.a.lerp(sgm.b, f), (sdir * a.cos() + radial * a.sin() + Vec3::Y * up).normalize_or_zero())
                    };
                    let p2 = p0 + d * lt - Vec3::Y * (lt * lt * if weeping { 0.8 } else { 0.25 });
                    let p1 = p0 + d * (lt * 0.5) + tr.unit() * (lt * 0.08);
                    let r = (sgm.radius * 0.5).min(0.0012 + lt * 0.008).max(0.001);
                    Twig { p0, p1, p2, r }
                })
                .collect()
        };
        if lod == Lod::Full && shape != 8 {
            for tw in &twigs {
                twig_mesh(m, tw, ao, rng.f());
            }
        }
        let n_tw = twigs.len() as u32;
        let mut phase = rng.f() * 6.28;
        for kk in 0..cnt {
            // letorost tohoto listu (souvislé bloky) a pořadí listu na něm
            let tw = ((kk * n_tw) / cnt).min(n_tw - 1);
            let k0 = (tw * cnt).div_ceil(n_tw);
            let k1 = ((tw + 1) * cnt).div_ceil(n_tw).max(k0 + 1);
            let k = kk - k0;
            let cnt = k1 - k0;
            let twg = &twigs[tw as usize];
            let (sgm_a, sgm_b) = (twg.p0, twg.p2);
            let _ = sgm_a;
            let dir = (sgm_b - twg.p0).normalize_or_zero();
            let u = perp(dir);
            let v = dir.cross(u);
            let rr = twg.r;
            // poloha podél letorostu a azimut podle fylotaxe
            let (f, az, spread) = match arr {
                LeafArrangement::Clustered => {
                    let f = 0.82 + 0.18 * (k as f32 + rng.f()) / cnt as f32;
                    (f, k as f32 * 2.39996 + phase, 0.75 + 0.45 * rng.f())
                }
                LeafArrangement::Opposite => {
                    let node = k / 2;
                    let nodes = cnt.div_ceil(2);
                    let f = 0.25 + 0.75 * (node as f32 + 0.5) / nodes as f32;
                    (f, node as f32 * std::f32::consts::FRAC_PI_2 + (k % 2) as f32 * std::f32::consts::PI + phase, 0.8 + 0.4 * rng.f())
                }
                LeafArrangement::Whorled => {
                    let node = k / 3;
                    let nodes = cnt.div_ceil(3);
                    let f = 0.25 + 0.75 * (node as f32 + 0.5) / nodes as f32;
                    (f, node as f32 * 1.0472 + (k % 3) as f32 * 2.0944 + phase, 0.8 + 0.4 * rng.f())
                }
                LeafArrangement::Alternate => {
                    let f = 0.15 + 0.85 * (k as f32 + 0.5) / cnt as f32;
                    (f, k as f32 * div + phase, 0.8 + 0.4 * rng.f())
                }
            };
            phase += 0.0;
            let radial = u * az.cos() + v * az.sin();
            let p = twg.at(f) + radial * rr;
            let dir = if shape == 8 { dir } else { twg.tangent(f) };
            let (ld, up, droop, fold);
            if shape == 8 {
                // převislé zelené větévky přesličníku
                ld = (dir * 0.35 + radial * 0.6 - Vec3::Y * 0.7 + rng.unit() * 0.25).normalize_or_zero();
                up = perp(ld);
                droop = 0.4 + 0.3 * rng.f();
                fold = 0.0;
            } else {
                // řapík odstává od letorostu, čepel se natáčí ke světlu (fototropismus listu)
                let d0 = (dir * spread.cos() + radial * spread.sin()).normalize_or_zero();
                // řapík natočí čepel skoro vodorovně (diaheliotropismus): list nikdy nevisí kolmo dolů
                let mut hz = Vec3::new(d0.x, 0.0, d0.z);
                if hz.length() < 0.3 {
                    hz += Vec3::new(radial.x, 0.0, radial.z) + Vec3::new(dir.x, 0.0, dir.z) * 0.5;
                }
                let hz = hz.normalize_or_zero();
                ld = (hz + Vec3::Y * (d0.y.clamp(-0.35, 0.6) + 0.1 * rng.f())).normalize_or_zero();
                let sky = (Vec3::Y - ld * ld.y).normalize_or_zero();
                up = (sky * 0.8 + radial * 0.2 + rng.unit() * 0.15).normalize_or_zero();
                droop = 0.1 + 0.25 * rng.f();
                fold = 0.08 + 0.12 * rng.f();
            }
            let (l, w) = (rng.range(lf.length_m).max(0.01), if shape == 8 { w_eff } else { rng.range(lf.width_m).max(0.003) });
            // výběr pro nižší LOD je deterministický (stejné listy se jen zvětší)
            // větévky přesličníku jsou tenké (~1 mm); kreslí se jich jen ~3 % (strop GPU), proto zblízka 5 mm
            // (průsvitná šedozelená „mlha“ koruny),
            // do dálky širší pásky se stejnou plochou
            let w_draw = if shape == 8 { match lod { Lod::Full => 0.005, Lod::Mid => 0.014, Lod::Far => 0.03 } } else { w * scale };
            let l_draw = if shape == 8 { l * scale.min(1.6) } else { l * scale };
            let var = (0.25 + 0.5 * outer + 0.25 * rng.f()).clamp(0.0, 1.0);
            if lf.kind == LeafKind::Compound {
                // lichozpeřený list: lístky podél vřetene
                let pairs = 4;
                for q in 0..pairs * 2 + 1 {
                    let t = (q / 2) as f32 / pairs as f32;
                    let side = if q == pairs * 2 { 0.0 } else if q % 2 == 0 { 1.0 } else { -1.0 };
                    let sd = ld.cross(up).normalize_or_zero();
                    let pb = p + ld * (l_draw * 1.6 * t);
                    let d2 = if side == 0.0 { ld } else { (sd * side + ld * 0.35).normalize_or_zero() };
                    m.leaves.push(leaf_rec(pb, d2, up, l_draw * 0.45, w_draw * 0.5, 0, var, ao, droop * 0.5, fold, 0.05));
                }
            } else {
                m.leaves.push(leaf_rec(p, ld, up, l_draw, w_draw, shape, var, ao, droop, fold, petiole));
            }
        }
    }
}

/// Letorost: kvadratická Bézierova křivka s poloměrem u báze.
struct Twig {
    p0: Vec3,
    p1: Vec3,
    p2: Vec3,
    r: f32,
}

impl Twig {
    fn at(&self, t: f32) -> Vec3 {
        let s = 1.0 - t;
        self.p0 * (s * s) + self.p1 * (2.0 * s * t) + self.p2 * (t * t)
    }
    fn tangent(&self, t: f32) -> Vec3 {
        ((self.p1 - self.p0) * (1.0 - t) + (self.p2 - self.p1) * t).normalize_or_zero()
    }
}

/// Tenká zúžená trubice letorostu (jen plný LOD; dál jsou větvičky menší než pixel).
fn twig_mesh(m: &mut PlantMesh, tw: &Twig, ao: f32, var: f32) {
    const SIDES: u32 = 4;
    const RINGS: u32 = 3;
    let base = m.verts.len() as u32;
    let len = (tw.p1 - tw.p0).length() + (tw.p2 - tw.p1).length();
    let mut u = perp(tw.tangent(0.0));
    for k in 0..RINGS {
        let t = k as f32 / (RINGS - 1) as f32;
        let c = tw.at(t);
        let d = tw.tangent(t);
        u = (u - d * u.dot(d)).try_normalize().unwrap_or_else(|| perp(d));
        let v = d.cross(u);
        let r = tw.r * (1.0 - 0.55 * t);
        for j in 0..=SIDES {
            let a = j as f32 / SIDES as f32 * std::f32::consts::TAU;
            let nrm = u * a.cos() + v * a.sin();
            m.verts.push(Vertex {
                pos: (c + nrm * r).to_array(),
                nrm: oct_encode(nrm),
                packed: pack(MAT_BARK, var, ao),
                bk: [j as f32 / SIDES as f32, len * t + var * 17.0, r],
            });
        }
    }
    let cols = SIDES + 1;
    for k in 0..RINGS - 1 {
        for j in 0..SIDES {
            let i0 = base + k * cols + j;
            let j0 = i0 + cols;
            m.idx.extend_from_slice(&[i0, j0, i0 + 1, i0 + 1, j0, j0 + 1]);
        }
    }
    // špička
    let ti = m.verts.len() as u32;
    let d = tw.tangent(1.0);
    m.verts.push(Vertex { pos: (tw.p2 + d * tw.r * 0.5).to_array(), nrm: oct_encode(d), packed: pack(MAT_BARK, var, ao), bk: [0.0, len + var * 17.0, tw.r * 0.3] });
    let last = base + (RINGS - 1) * cols;
    for j in 0..SIDES {
        m.idx.extend_from_slice(&[last + j, ti, last + j + 1]);
    }
}
