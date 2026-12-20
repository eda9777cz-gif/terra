//! Procedurální geometrie rostlin z růstu: kmen, větve, větvičky a jednotlivé listy.
//!
//! Tvar se vždy generuje z parametrů druhu (`species.form`, `forms.ron`) a seedu, nikdy se neukládá.
//! - Stromy a keře: kolonizace prostoru (Runions, Lane, Prusinkiewicz 2007) v obalu koruny podle
//!   architektonického modelu; *Aubréville* (Terminalia) má explicitní patra větví.
//! - Tloušťka větví: pravidlo da Vinciho / pipe model r^n = Σ r_i^n.
//! - Větve jako zobecněné válce, listy jako jednotlivé tvarované polygony (obrys podle typu listu,
//!   prohnutí podél žilky, prověšení).
//! - Pandán: vidličnaté větvení, spirální trsy mečovitých listů, suknice suchých listů, opěrné kořeny.
//! - Mangrove (kořenovník): chůdovité kořeny jako oblouky.
//! Reference: `docs/reference_vegetace.md`.

use super::species::*;
use glam::Vec3;

/// Materiál vrcholu (čte ho shader vegetace).
pub const MAT_BARK: u32 = 0;
pub const MAT_LEAF: u32 = 1;
pub const MAT_DEAD: u32 = 2;
pub const MAT_ROOT: u32 = 3;
pub const MAT_FRUIT: u32 = 4;
pub const MAT_SKIN: u32 = 5;
pub const MAT_CLOTH: u32 = 6;
pub const MAT_FLOWER: u32 = 10;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable, Debug)]
pub struct Vertex {
    pub pos: [f32; 3],
    /// normála v oktaedrickém kódování, 2 × snorm16
    pub nrm: u32,
    /// materiál (8 b) | variace barvy (8 b) | okluze (8 b) | poloha podél listu 0..1 (8 b)
    pub packed: u32,
}

/// Oktaedrické zakódování jednotkové normály do 2 × snorm16.
pub fn oct_encode(n: Vec3) -> u32 {
    let n = n / (n.x.abs() + n.y.abs() + n.z.abs()).max(1e-6);
    let (mut x, mut y) = (n.x, n.y);
    if n.z < 0.0 {
        let (ox, oy) = (x, y);
        x = (1.0 - oy.abs()) * ox.signum();
        y = (1.0 - ox.abs()) * oy.signum();
    }
    let q = |v: f32| ((v.clamp(-1.0, 1.0) * 32767.0).round() as i16) as u16 as u32;
    q(x) | (q(y) << 16)
}

#[derive(Default)]
pub struct PlantMesh {
    pub verts: Vec<Vertex>,
    pub idx: Vec<u32>,
    /// výška a poloměr prototypu (pro budoucí LOD a ořez podle zakrytí)
    #[allow(dead_code)]
    pub height: f32,
    #[allow(dead_code)]
    pub radius: f32,
}

/// deterministický generátor (xorshift)
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn f(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
    pub fn range(&mut self, r: Range) -> f32 {
        r.0 + (r.1 - r.0) * self.f()
    }
    fn unit(&mut self) -> Vec3 {
        loop {
            let v = Vec3::new(self.f() * 2.0 - 1.0, self.f() * 2.0 - 1.0, self.f() * 2.0 - 1.0);
            let l = v.length_squared();
            if l > 1e-4 && l <= 1.0 {
                return v;
            }
        }
    }
}

fn pack(mat: u32, var: f32, ao: f32) -> u32 {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    mat | (q(var) << 8) | (q(ao) << 16)
}

/// Balení vrcholu listu: variace a okluze po 4 bitech, třetí bajt = poloha napříč čepelí 0..1
/// (shader z ní kreslí střední žebro, žilky a okraj).
fn pack_leaf(mat: u32, var: f32, ao: f32, across: f32) -> u32 {
    let q4 = |v: f32| (v.clamp(0.0, 1.0) * 15.0 + 0.5) as u32;
    let q8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    mat | (((q4(var) << 4) | q4(ao)) << 8) | (q8(across) << 16)
}

fn perp(d: Vec3) -> Vec3 {
    let d = d.try_normalize().unwrap_or(Vec3::Y);
    let a = if d.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
    d.cross(a).normalize()
}

impl PlantMesh {
    /// Připojí jinou síť (indexy se posunou).
    pub fn append(&mut self, o: &PlantMesh) {
        let base = self.verts.len() as u32;
        self.verts.extend_from_slice(&o.verts);
        self.idx.extend(o.idx.iter().map(|i| i + base));
    }

    pub(crate) fn push(&mut self, pos: Vec3, nrm: Vec3, packed: u32, t: f32) -> u32 {
        let tq = ((t.clamp(0.0, 1.0) * 255.0 + 0.5) as u32) << 24;
        self.verts.push(Vertex { pos: pos.to_array(), nrm: oct_encode(nrm.try_normalize().unwrap_or(Vec3::Y)), packed: (packed & 0x00FF_FFFF) | tq });
        (self.verts.len() - 1) as u32
    }

    /// Zobecněný válec mezi dvěma body (prstence se `sides` vrcholy).
    pub(crate) fn tube(&mut self, a: Vec3, b: Vec3, ra: f32, rb: f32, sides: u32, mat: u32, var: f32, ao: (f32, f32)) {
        let d = b - a;
        let len = d.length();
        if len < 1e-5 {
            return;
        }
        let dir = d / len;
        let u = perp(dir);
        let v = dir.cross(u);
        let base = self.verts.len() as u32;
        for (k, (c, r, o)) in [(a, ra, ao.0), (b, rb, ao.1)].into_iter().enumerate() {
            for s in 0..sides {
                let ang = s as f32 / sides as f32 * std::f32::consts::TAU;
                let n = u * ang.cos() + v * ang.sin();
                self.push(c + n * r, n, pack(mat, var, o), k as f32);
            }
        }
        for s in 0..sides {
            let s1 = (s + 1) % sides;
            let (i0, i1, j0, j1) = (base + s, base + s1, base + sides + s, base + sides + s1);
            self.idx.extend_from_slice(&[i0, j0, i1, i1, j0, j1]);
        }
    }

    /// Jeden list: obrys podle typu, prohnutí podél střední žilky (V průřez) a prověšení.
    /// `base` = řapík, `dir` = směr listu, `up` = normála čepele.
    #[allow(clippy::too_many_arguments)]
    fn leaf(&mut self, kind: LeafKind, base: Vec3, dir: Vec3, up: Vec3, len: f32, width: f32, droop: f32, fold: f32, segs: u32, mat: u32, var: f32, ao: f32) {
        let side = dir.cross(up).normalize_or_zero();
        let up = side.cross(dir).normalize_or_zero();
        let b0 = self.verts.len() as u32;
        let n = segs.max(2);
        for i in 0..=n {
            // hustší dělení u báze a u špičky (kosinové rozložení), aby špička i báze byly zaoblené
            let s = i as f32 / n as f32;
            let t = if matches!(kind, LeafKind::Needle) { s } else { 0.5 - 0.5 * (std::f32::consts::PI * s).cos() };
            // obrys: poloviční šířka v místě t
            let w = match kind {
                LeafKind::Sword | LeafKind::Linear => width * 0.5 * (1.0 - t * t).max(0.0).sqrt() * (0.4 + 0.6 * (t * 8.0).min(1.0)),
                LeafKind::Needle => width * 0.5,
                // obvejčitý / lopatkovitý: nejširší za polovinou
                LeafKind::Succulent => width * 0.5 * (std::f32::consts::PI * t.powf(0.6)).sin().max(0.0),
                // jednoduchý list: obvejčitý až eliptický, zaoblená špička, zúžení do řapíku
                // jednoduchý list: eliptický až obvejčitý (nejširší kousek za polovinou), zaoblená špička
                // (eliptická čepička, ne trojúhelník), krátké zúžení do řapíku
                _ => {
                    let c = 0.55;
                    let x = if t < c { (c - t) / c } else { (t - c) / (1.0 - c) };
                    let body = (1.0 - x * x).max(0.0).sqrt();
                    let base = (t / 0.12).clamp(0.0, 1.0);
                    width * 0.5 * body * (0.15 + 0.85 * base * base * (3.0 - 2.0 * base))
                }
            };
            // prověšení: list se ohýbá dolů úměrně t²
            let center = base + dir * (len * t) - Vec3::Y * (droop * len * t * t);
            let tang = (dir * len - Vec3::Y * (2.0 * droop * len * t)).normalize_or_zero();
            let s2 = tang.cross(up).normalize_or_zero();
            let nup = s2.cross(tang).normalize_or_zero();
            let lift = nup * (w * fold);
            self.push(center + s2 * w + lift, (nup - s2 * fold).normalize_or_zero(), pack_leaf(mat, var, ao, 0.0), t);
            self.push(center, nup, pack_leaf(mat, var, ao, 0.5), t);
            self.push(center - s2 * w + lift, (nup + s2 * fold).normalize_or_zero(), pack_leaf(mat, var, ao, 1.0), t);
        }
        for i in 0..n {
            let r0 = b0 + i * 3;
            let r1 = r0 + 3;
            self.idx.extend_from_slice(&[r0, r1, r0 + 1, r0 + 1, r1, r1 + 1, r0 + 1, r1 + 1, r0 + 2, r0 + 2, r1 + 1, r1 + 2]);
        }
        let _ = side;
    }
}

struct Skeleton {
    nodes: Vec<Node>,
    center: Vec3,
    extent: f32,
}

#[derive(Clone)]
struct Node {
    pos: Vec3,
    parent: Option<usize>,
    children: u32,
    radius: f32,
    /// hloubka od báze koruny (pro okluzi uvnitř koruny)
    depth: u32,
}

/// Úroveň detailu: 0 = každý list, 1 = méně a větších listů, 2 = jen silueta.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lod {
    Full,
    Mid,
    Far,
}

impl Lod {
    fn leaf_keep(self) -> f32 {
        match self {
            Lod::Full => 1.0,
            Lod::Mid => 0.3,
            Lod::Far => 0.1,
        }
    }
    /// násobek listové plochy na růžici kvůli menšímu počtu olistěných větviček (4 / (1 + větvičky))
    fn area_mul(self) -> f32 {
        match self {
            Lod::Full => 1.0,
            Lod::Mid => 2.0,
            Lod::Far => 4.0,
        }
    }
    fn sides(self, r: f32) -> u32 {
        let base = if r > 0.12 { 10 } else if r > 0.04 { 6 } else { 4 };
        match self {
            Lod::Full => base,
            Lod::Mid => (base / 2).max(3),
            Lod::Far => 3,
        }
    }
    fn min_branch_r(self) -> f32 {
        match self {
            Lod::Full => 0.0,
            Lod::Mid => 0.012,
            Lod::Far => 0.035,
        }
    }
}

/// Vygeneruje rostlinu ve výchozí velikosti druhu (`height`, `crown`, `trunk_r`) ve třech úrovních
/// detailu se stejnou kostrou. Pozice v metrech, pata kmene v počátku, osa Y nahoru.
pub fn generate_lods(sp: &Species, forms: &FormsFile, seed: u64, height: f32, crown: f32, trunk_r: f32) -> [PlantMesh; 3] {
    let mut rng = Rng::new(seed ^ 0xA5A5_1234);
    let skeleton = match sp.form.kind {
        FormKind::Pandan | FormKind::Palm => None,
        FormKind::Shrub => Some(colonize(sp, forms, &mut rng, height, crown, true)),
        _ if sp.form.architecture == "Aubréville" => Some(tiered(&mut rng, height, crown)),
        _ => Some(colonize(sp, forms, &mut rng, height, crown, false)),
    };
    let mut radii: Option<Vec<Node>> = None;
    if let Some(sk) = &skeleton {
        let mut nodes = sk.nodes.clone();
        compute_radii(&mut nodes, trunk_r);
        radii = Some(nodes);
    }
    [Lod::Full, Lod::Mid, Lod::Far].map(|lod| {
        // stejný seed pro každou úroveň -> listy na stejných místech, jen jich je méně
        let mut r2 = Rng::new(seed ^ 0x5EED_0F11);
        let mut m = PlantMesh { height, radius: crown, ..Default::default() };
        match (&skeleton, &radii) {
            (Some(sk), Some(nodes)) => {
                finish_tree(&mut m, sp, &mut r2, nodes, lod, sk.center, sk.extent);
                if sp.form.kind == FormKind::Mangrove && sp.anatomy.root.kind.contains("chůdovit") {
                    stilt_roots(&mut m, forms, &mut r2, height, crown, trunk_r, lod);
                }
            }
            _ if sp.form.kind == FormKind::Palm => palm(&mut m, sp, forms, &mut r2, height, crown, trunk_r, lod),
            _ => pandan(&mut m, sp, forms, &mut r2, height, crown, trunk_r, lod),
        }
        m
    })
}

/// Barevná variace listu: mladé světlé na povrchu, starší tmavší uvnitř, náhodně žloutnoucí.
fn leaf_var(rng: &mut Rng, outer: f32) -> f32 {
    (0.25 + 0.5 * outer + 0.25 * rng.f()).clamp(0.0, 1.0)
}

fn leaf_dims(sp: &Species, rng: &mut Rng) -> (f32, f32) {
    let l = rng.range(sp.form.leaf.length_m).max(0.01);
    let w = rng.range(sp.form.leaf.width_m).max(0.002);
    (l, w)
}

/// Růžice listů na konci větvičky (obvejčité listy *Terminalia*, *Scaevola*, ...).
#[allow(clippy::too_many_arguments)]
fn rosette(m: &mut PlantMesh, sp: &Species, rng: &mut Rng, tip: Vec3, dir: Vec3, count: u32, lod: Lod, outer: f32, ao: f32) {
    let keep = lod.leaf_keep();
    let kind = sp.form.leaf.kind;
    // počet listů v růžici z listové plochy: stejná plocha listí na růžici pro všechny druhy
    // (~0,17 m², u mandlovníku ~7 listů); drobnolisté druhy mají strop 36 listů a listy se
    // pak úměrně zvětší, aby koruna zůstala stejně hustá
    let (lm, wm) = ((sp.form.leaf.length_m.0 + sp.form.leaf.length_m.1) * 0.5, (sp.form.leaf.width_m.0 + sp.form.leaf.width_m.1) * 0.5);
    let area = (lm * wm * 0.7).max(1e-5);
    let want = if count > 0 { count as f32 } else { 0.17 / area };
    let count = want.clamp(5.0, 36.0) as u32;
    let boost = (want / count as f32).max(1.0).sqrt().min(3.0);
    let n = ((count as f32 * keep).round() as u32).max(1);
    // méně listů -> úměrně větší, aby zůstala stejná listová plocha (a tedy silueta, barva i stín)
    let scale = (count as f32 / n as f32 * lod.area_mul()).sqrt() * boost;
    let u = perp(dir);
    let v = dir.cross(u);
    let segs = if lod == Lod::Full { 5 } else { 2 };
    for k in 0..n {
        let a = k as f32 * 2.39996 + rng.f() * 0.4;
        let spread = 0.45 + 0.45 * rng.f(); // úhel od osy větvičky
        let radial = u * a.cos() + v * a.sin();
        let ldir = (dir * spread.cos() + radial * spread.sin() + Vec3::Y * 0.15).normalize();
        let (l, w) = leaf_dims(sp, rng);
        let up = ((Vec3::Y - ldir * ldir.y).normalize_or_zero() * 0.85 + radial * 0.15).normalize_or_zero();
        let droop = 0.15 + 0.25 * rng.f();
        m.leaf(kind, tip, ldir, up, l * scale, w * scale, droop, 0.12, segs, MAT_LEAF, leaf_var(rng, outer), ao);
    }
}

/// Jehlicovité větévky přesličníku: svazky převislých tenkých článkovaných větévek.
fn needles(m: &mut PlantMesh, sp: &Species, rng: &mut Rng, tip: Vec3, dir: Vec3, lod: Lod, outer: f32, ao: f32) {
    // přesličník: husté svazky převislých článkovaných větévek (20–35 cm), splývají dolů
    // větévky jsou tenké (~1 mm): zblízka mnoho úzkých pásků (3 mm), do dálky méně a širších;
    // nesmí vypadat jako ploché „cáry“
    let base_n = 48.0;
    let n = ((base_n * lod.leaf_keep()).round() as u32).max(1);
    let scale = (base_n / n as f32 * lod.area_mul()).sqrt();
    for _ in 0..n {
        let d = (dir * 0.45 + rng.unit() * 0.55 - Vec3::Y * 0.6).normalize();
        let (l, _) = leaf_dims(sp, rng);
        let up = perp(d);
        let width = if lod == Lod::Full { 0.003 } else { 0.004 * scale * scale };
        m.leaf(LeafKind::Needle, tip, d, up, l * 1.3, width, 0.45 + 0.3 * rng.f(), 0.0, 3, MAT_LEAF, leaf_var(rng, outer), ao);
    }
}

fn foliage(m: &mut PlantMesh, sp: &Species, rng: &mut Rng, tip: Vec3, dir: Vec3, lod: Lod, outer: f32, ao: f32) {
    match sp.form.leaf.kind {
        LeafKind::Needle => needles(m, sp, rng, tip, dir, lod, outer, ao),
        LeafKind::Succulent => rosette(m, sp, rng, tip, dir, 0, lod, outer, ao),
        LeafKind::Compound => {
            // složený list: lístky podél řapíku
            let (l, _) = leaf_dims(sp, rng);
            let n = ((7.0 * lod.leaf_keep()).round() as u32).max(1);
            for k in 0..n {
                let p = tip + dir * (l * 1.5 * k as f32 / n as f32);
                let side = perp(dir) * if k % 2 == 0 { 1.0 } else { -1.0 };
                let d = (side + dir * 0.3).normalize();
                let (ll, ww) = leaf_dims(sp, rng);
                m.leaf(LeafKind::Simple, p, d, Vec3::Y, ll * 0.5, ww * 0.5, 0.15, 0.15, 2, MAT_LEAF, leaf_var(rng, outer), ao);
            }
        }
        LeafKind::None => {}
        _ => rosette(m, sp, rng, tip, dir, 0, lod, outer, ao),
    }
}

/// Kmen jako lomená čára od paty do `top` s mírným zakřivením a nepravidelností.
fn trunk_line(rng: &mut Rng, top: Vec3, segs: usize) -> Vec<Vec3> {
    let wob = Vec3::new(rng.f() - 0.5, 0.0, rng.f() - 0.5) * 0.08 * top.y;
    (0..=segs)
        .map(|i| {
            let t = i as f32 / segs as f32;
            Vec3::new(top.x * t * t, top.y * t, top.z * t * t) + wob * (std::f32::consts::PI * t).sin()
        })
        .collect()
}

/// Kolonizace prostoru v obalu koruny (stromy) nebo kopule (keře).
#[allow(clippy::too_many_arguments)]
fn colonize(sp: &Species, forms: &FormsFile, rng: &mut Rng, height: f32, crown: f32, shrub: bool) -> Skeleton {
    let tg = &forms.tree;
    let lean = Vec3::new(rng.f() - 0.5, 0.0, rng.f() - 0.5) * 0.15 * height;
    let crown_base = if shrub { 0.15 * height } else { height * match sp.form.architecture.as_str() {
        "Massart" => 0.25,
        "Rauh" | "Attims" => 0.4,
        _ => 0.45,
    } };
    let mut nodes: Vec<Node> = Vec::new();
    if shrub {
        // keř: více stonků od země
        let stems = rng.range((forms.shrub.stems.0 as f32, forms.shrub.stems.1 as f32)) as usize;
        for _ in 0..stems.max(2) {
            let a = rng.f() * std::f32::consts::TAU;
            let d = Vec3::new(a.cos() * 0.6, 1.0, a.sin() * 0.6).normalize();
            nodes.push(Node { pos: Vec3::ZERO, parent: None, children: 0, radius: 0.0, depth: 0 });
            let root = nodes.len() - 1;
            nodes.push(Node { pos: d * crown_base.max(0.3), parent: Some(root), children: 0, radius: 0.0, depth: 1 });
            nodes[root].children += 1;
        }
    } else {
        let top = Vec3::new(lean.x * crown_base / height, crown_base, lean.z * crown_base / height);
        let line = trunk_line(rng, top, 6);
        for (i, p) in line.iter().enumerate() {
            let parent = if i == 0 { None } else { Some(i - 1) };
            nodes.push(Node { pos: *p, parent, children: 0, radius: 0.0, depth: 0 });
            if let Some(pi) = parent {
                nodes[pi].children += 1;
            }
        }
    }
    // body přitažlivosti v obalu koruny
    let center = if shrub { Vec3::new(0.0, height * 0.45, 0.0) } else { lean + Vec3::new(0.0, crown_base + (height - crown_base) * 0.5, 0.0) };
    let ry = if shrub { height * 0.55 } else { ((height - crown_base) * 0.5).max(0.5) };
    let n_attr = if shrub { 500 } else { tg.attraction_points.1.min(1200) as usize };
    let mut attr: Vec<Vec3> = Vec::with_capacity(n_attr);
    while attr.len() < n_attr {
        let mut p = rng.unit();
        if shrub && p.y < -0.3 {
            continue;
        }
        if sp.form.architecture == "Massart" {
            // kuželovitá koruna: užší nahoře
            let k = 1.0 - (p.y * 0.5 + 0.5);
            p.x *= 0.3 + 0.7 * k;
            p.z *= 0.3 + 0.7 * k;
        }
        attr.push(center + Vec3::new(p.x * crown, p.y * ry, p.z * crown));
    }
    let seg = (crown.max(ry) * 0.09).clamp(0.12, 0.45);
    let influence = seg * 9.0;
    let kill = seg * 1.8;
    let tropism = Vec3::Y * 0.25;
    for _iter in 0..90 {
        if attr.is_empty() {
            break;
        }
        let mut grow: Vec<Vec3> = vec![Vec3::ZERO; nodes.len()];
        let mut cnt = vec![0u32; nodes.len()];
        // prostorová mřížka uzlů (buňka = poloměr vlivu) – nejbližší uzel hledáme jen v okolí 3×3×3
        let cell = influence;
        let key = |p: Vec3| ((p.x / cell).floor() as i32, (p.y / cell).floor() as i32, (p.z / cell).floor() as i32);
        let mut grid: std::collections::HashMap<(i32, i32, i32), Vec<usize>> = std::collections::HashMap::new();
        for (i, n) in nodes.iter().enumerate() {
            grid.entry(key(n.pos)).or_default().push(i);
        }
        for a in &attr {
            let mut best = usize::MAX;
            let mut bd = influence * influence;
            let (kx, ky, kz) = key(*a);
            for dz in -1..=1 {
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        if let Some(list) = grid.get(&(kx + dx, ky + dy, kz + dz)) {
                            for &i in list {
                                let d2 = nodes[i].pos.distance_squared(*a);
                                if d2 < bd {
                                    bd = d2;
                                    best = i;
                                }
                            }
                        }
                    }
                }
            }
            if best != usize::MAX {
                grow[best] += (*a - nodes[best].pos).normalize_or_zero();
                cnt[best] += 1;
            }
        }
        let mut added = 0;
        let len0 = nodes.len();
        for i in 0..len0 {
            if cnt[i] == 0 || nodes[i].children >= 3 {
                continue;
            }
            let d = (grow[i] / cnt[i] as f32 + tropism + rng.unit() * 0.15).normalize_or_zero();
            let p = nodes[i].pos + d * seg;
            let depth = nodes[i].depth + 1;
            nodes.push(Node { pos: p, parent: Some(i), children: 0, radius: 0.0, depth });
            nodes[i].children += 1;
            added += 1;
        }
        if added == 0 {
            break;
        }
        // odstranit body v dosahu nových uzlů (přes mřížku nových uzlů)
        let mut fresh: std::collections::HashMap<(i32, i32, i32), Vec<usize>> = std::collections::HashMap::new();
        for i in len0..nodes.len() {
            fresh.entry(key(nodes[i].pos)).or_default().push(i);
        }
        attr.retain(|a| {
            let (kx, ky, kz) = key(*a);
            for dz in -1..=1 {
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        if let Some(list) = fresh.get(&(kx + dx, ky + dy, kz + dz)) {
                            if list.iter().any(|&i| nodes[i].pos.distance_squared(*a) < kill * kill) {
                                return false;
                            }
                        }
                    }
                }
            }
            true
        });
    }
    Skeleton { nodes, center, extent: crown.max(ry) }
}

/// Patrová architektura (Aubréville): průběžný kmen, přesleny vodorovných větví, růžice na koncích.
fn tiered(rng: &mut Rng, height: f32, crown: f32) -> Skeleton {
    let mut nodes: Vec<Node> = Vec::new();
    let line = trunk_line(rng, Vec3::new(0.0, height, 0.0), 12);
    for (i, p) in line.iter().enumerate() {
        nodes.push(Node { pos: *p, parent: if i == 0 { None } else { Some(i - 1) }, children: if i < 12 { 1 } else { 0 }, radius: 0.0, depth: 0 });
    }
    let first = height * 0.4;
    let spacing = (height * 0.09).clamp(0.9, 1.6);
    let mut y = first;
    let mut tier = 0.0f32;
    let mut ang = rng.f() * 6.28;
    while y < height * 0.97 {
        let ti = ((y / height) * 12.0).round() as usize;
        let frac = (y - first) / (height - first).max(0.1);
        let blen = crown * (1.0 - 0.75 * frac) * (0.85 + 0.3 * rng.f()); // pagoda: kratší nahoře
        let nb = 4 + (rng.f() * 2.0) as usize;
        for _ in 0..nb {
            ang += 2.39996;
            let dir = Vec3::new(ang.cos(), 0.08 + 0.1 * rng.f(), ang.sin()).normalize();
            let mut parent = ti.min(12);
            let mut pos = nodes[parent].pos;
            let steps = ((blen / 0.4).ceil() as usize).max(2);
            for s in 0..steps {
                let t = (s + 1) as f32 / steps as f32;
                // větev se ke konci mírně zvedá
                let p = pos + dir * (blen / steps as f32) + Vec3::Y * (0.1 * t * t * blen / steps as f32 * 3.0);
                nodes.push(Node { pos: p, parent: Some(parent), children: 0, radius: 0.0, depth: 1 + s as u32 });
                nodes[parent].children += 1;
                parent = nodes.len() - 1;
                pos = p;
            }
            // sympodiální vidličky na konci větve
            for f in 0..3 {
                let fa = ang + (f as f32 - 1.0) * 0.6;
                let fd = Vec3::new(fa.cos(), 0.25, fa.sin()).normalize();
                let p = pos + fd * (0.35 + 0.3 * rng.f()) * crown / 6.0;
                nodes.push(Node { pos: p, parent: Some(parent), children: 0, radius: 0.0, depth: 10 });
                nodes[parent].children += 1;
            }
        }
        y += spacing * (0.85 + 0.3 * rng.f());
        tier += 1.0;
    }
    let _ = tier;
    Skeleton { nodes, center: Vec3::new(0.0, height * 0.7, 0.0), extent: crown }
}

/// Poloměry podle pipe modelu (r^n = Σ r_i^n, n = 2,3), měřítko podle poloměru kmene druhu.
fn compute_radii(nodes: &mut [Node], trunk_r: f32) {
    let n = nodes.len();
    let tip_r = 0.006f32;
    let expo = 2.3f32;
    // od konců k bázi (potomci mají vždy vyšší index než rodič)
    let mut acc = vec![0.0f32; n];
    for i in (0..n).rev() {
        if nodes[i].children == 0 {
            acc[i] += tip_r.powf(expo);
        }
        nodes[i].radius = acc[i].powf(1.0 / expo);
        if let Some(p) = nodes[i].parent {
            acc[p] += acc[i];
        }
    }
    let base_r = nodes.iter().filter(|nd| nd.parent.is_none()).map(|nd| nd.radius).fold(0.0, f32::max).max(1e-4);
    let k = trunk_r / base_r;
    for nd in nodes.iter_mut() {
        // koncové větvičky nikdy pod 4 mm
        nd.radius = (nd.radius * k).max(0.004);
    }
}

/// Válce větví a listy na koncích.
fn finish_tree(m: &mut PlantMesh, sp: &Species, rng: &mut Rng, nodes: &[Node], lod: Lod, center: Vec3, extent: f32) {
    let n = nodes.len();
    let mut kids_dir: Vec<Vec3> = vec![Vec3::ZERO; n];
    for i in 0..n {
        let Some(p) = nodes[i].parent else { continue };
        let r1 = nodes[i].radius;
        let r0 = nodes[p].radius;
        if r1 < lod.min_branch_r() && nodes[i].children > 0 {
            continue;
        }
        let a = nodes[p].pos;
        let b = nodes[i].pos;
        kids_dir[i] = (b - a).normalize_or_zero();
        let rel = ((b - center).length() / extent).clamp(0.0, 1.0);
        let ao = 0.35 + 0.65 * rel;
        // kořenový náběh u paty kmene
        let ra = if nodes[p].parent.is_none() { r0 * 1.35 } else { r0 };
        m.tube(a, b, ra.max(r1), r1, lod.sides(r1), MAT_BARK, rng.f(), (ao, ao));
    }
    // Hierarchie jako u skutečného stromu: větev -> větvička (≤ ~1 cm) -> drobná větvička (~3 mm)
    // -> listy. Na silné větvi list nikdy neroste; z uzlů ve vnějším plášti koruny vyrážejí větvičky.
    let thin = (nodes.iter().map(|nd| nd.radius).fold(0.0, f32::max) * 0.08).clamp(0.01, 0.04);
    // nižší LOD: méně větviček, jejich listová plocha se dorovná většími listy (Lod::area_mul)
    let twigs_per = 1;
    for i in 0..n {
        let Some(p) = nodes[i].parent else { continue };
        let tip = nodes[i].children == 0;
        let rel = ((nodes[i].pos - center).length() / extent).clamp(0.0, 1.2);
        let shell = rel > 0.5 && nodes[i].radius < thin * 3.0;
        // patrové stromy (Aubréville, Terminalia): větvičky i podél vnější poloviny vodorovných větví
        let tier = sp.form.architecture == "Aubréville" && nodes[i].depth >= 2;
        if !(tip || nodes[i].radius < thin || shell || tier) {
            continue;
        }
        let relc = rel.min(1.0);
        let ao = 0.35 + 0.65 * relc;
        let dir = (nodes[i].pos - nodes[p].pos).try_normalize().unwrap_or(Vec3::Y);
        let _ = &kids_dir;
        let outward = (nodes[i].pos - center).try_normalize().unwrap_or(Vec3::Y);
        // větvička vyrůstá z boku větve (ne z její osy): bod na povrchu segmentu
        let r_parent = nodes[i].radius;
        let k = if tip { twigs_per + 1 } else { twigs_per };
        for _ in 0..k {
            let t = if tip { 0.4 + 0.6 * rng.f() } else { 0.15 + 0.8 * rng.f() };
            let axis_pt = nodes[p].pos + (nodes[i].pos - nodes[p].pos) * t;
            let side = (perp(dir) * (rng.f() - 0.5) + dir.cross(perp(dir)) * (rng.f() - 0.5) + outward * 0.6).normalize_or_zero();
            let start = axis_pt + side * r_parent * 0.8;
            let d2 = (outward * 0.5 + side * 0.45 + dir * 0.35 + Vec3::Y * 0.2).normalize_or_zero();
            let len = (extent * 0.12).clamp(0.25, 1.0) * (0.6 + 0.6 * rng.f());
            let r0 = (r_parent * 0.5).clamp(0.004, 0.012);
            twig(m, sp, rng, start, d2, len, r0, lod, relc, ao, 0);
        }
    }
}

/// Větvička: zúžený válec, na konci růžice listů, z boku 1–2 drobné větvičky (rekurzivně, 2 úrovně),
/// podél ní jednotlivé listy. Listy rostou jen na větvičkách.
#[allow(clippy::too_many_arguments)]
fn twig(m: &mut PlantMesh, sp: &Species, rng: &mut Rng, start: Vec3, dir: Vec3, len: f32, r0: f32, lod: Lod, outer: f32, ao: f32, level: u32) {
    // větvička se stáčí ke světlu a na konci se mírně prohne pod váhou listů
    let mid = start + dir * (len * 0.5) + Vec3::Y * (len * 0.07);
    let end = start + dir * len + Vec3::Y * (len * 0.06);
    let r1 = (r0 * 0.5).max(0.002);
    if lod != Lod::Far {
        let sides = if lod == Lod::Full { 4 } else { 3 };
        m.tube(start, mid, r0, (r0 + r1) * 0.5, sides, MAT_BARK, rng.f(), (ao, ao));
        m.tube(mid, end, (r0 + r1) * 0.5, r1, sides, MAT_BARK, rng.f(), (ao, ao));
    }
    let tdir = (end - mid).normalize_or_zero();
    foliage(m, sp, rng, end, tdir, lod, outer, ao);
    // střídavé listy podél větvičky (spirála 137,5°), každých ~8 cm ve vnější polovině
    let keep = lod.leaf_keep();
    let spacing = 0.08;
    let n_along = ((len * 0.55 / spacing) * keep).round() as u32;
    let scale = (1.0 / keep * lod.area_mul()).sqrt().min(3.0);
    let u = perp(tdir);
    let v = tdir.cross(u);
    let mut ang = rng.f() * 6.28;
    for k in 0..n_along {
        let t = 0.45 + 0.5 * (k as f32 + 0.5) / n_along.max(1) as f32;
        let p0 = start + (end - start) * t;
        ang += 2.39996;
        let radial = u * ang.cos() + v * ang.sin();
        let ld = (tdir * 0.45 + radial * 0.8 + Vec3::Y * 0.15).normalize_or_zero();
        let up = ((Vec3::Y - ld * ld.y).normalize_or_zero() * 0.85 + radial * 0.15).normalize_or_zero();
        let (l, w) = leaf_dims(sp, rng);
        let kind = if sp.form.leaf.kind == LeafKind::Needle { LeafKind::Needle } else { LeafKind::Simple };
        if sp.form.leaf.kind == LeafKind::Needle || sp.form.leaf.kind == LeafKind::None {
            continue;
        }
        let segs = if lod == Lod::Full { 5 } else { 2 };
        m.leaf(kind, p0, ld, up, l * scale.min(1.8), w * scale.min(1.8), 0.15 + 0.25 * rng.f(), 0.12, segs, MAT_LEAF, leaf_var(rng, outer), ao);
    }
    if level < 1 {
        let n_side = if lod == Lod::Full { 2 } else { 1 };
        for k in 0..n_side {
            let t = 0.3 + 0.45 * (k as f32 + rng.f()) / n_side as f32;
            let p = start + (end - start) * t;
            let s = (perp(tdir) * (if k % 2 == 0 { 1.0 } else { -1.0 }) + rng.unit() * 0.3).normalize_or_zero();
            let d = (tdir * 0.55 + s * 0.65 + Vec3::Y * 0.15).normalize_or_zero();
            twig(m, sp, rng, p, d, len * 0.6, (r0 * 0.6).max(0.002), lod, outer, ao, level + 1);
        }
    }
}

/// Pandán: kmen, vidličnaté větvení, trsy mečovitých listů, suknice suchých listů, opěrné kořeny.
#[allow(clippy::too_many_arguments)]
fn pandan(m: &mut PlantMesh, sp: &Species, forms: &FormsFile, rng: &mut Rng, height: f32, crown: f32, trunk_r: f32, lod: Lod) {
    let pg = &forms.pandan;
    let lean = Vec3::new(rng.f() - 0.5, 0.0, rng.f() - 0.5) * 0.25;
    let trunk_top = Vec3::new(lean.x * height * 0.5, height * 0.5, lean.z * height * 0.5);
    let line = trunk_line(rng, trunk_top, 6);
    for w in line.windows(2) {
        let t = w[0].y / height;
        m.tube(w[0], w[1], trunk_r * (1.0 - 0.3 * t), trunk_r * (1.0 - 0.3 * (w[1].y / height)), lod.sides(trunk_r), MAT_BARK, 0.5, (0.7, 0.8));
    }
    // vidličnaté větvení
    let levels = rng.range((pg.branch_levels.0 as f32, pg.branch_levels.1 as f32 + 0.99)) as u32;
    let mut tips: Vec<(Vec3, Vec3, f32)> = vec![(trunk_top, Vec3::Y, trunk_r * 0.7)];
    let seg_len = (height - trunk_top.y) / (levels.max(1) as f32);
    for _ in 0..levels {
        let mut next = Vec::new();
        for (p, d, r) in &tips {
            let u = perp(*d);
            let rot = rng.f() * 6.28;
            let side = u * rot.cos() + d.cross(u) * rot.sin();
            for s in [-1.0f32, 1.0] {
                let nd = (*d + side * (0.55 * s) + Vec3::Y * 0.3).normalize();
                let q = *p + nd * seg_len * (0.8 + 0.4 * rng.f());
                m.tube(*p, q, *r, r * 0.8, lod.sides(*r), MAT_BARK, 0.5, (0.75, 0.85));
                next.push((q, nd, r * 0.8));
            }
        }
        tips = next;
    }
    // trsy listů na koncích: 3 spirální řady, obloukovité mečovité listy s kýlem
    let per = rng.range((pg.leaves_per_tuft.0 as f32, pg.leaves_per_tuft.1 as f32)) * lod.leaf_keep();
    let per = (per.round() as u32).max(3);
    let tuft_scale = (crown / sp.form.crown_radius_m.1.max(0.5)).clamp(0.6, 1.3);
    for (p, d, _) in &tips {
        for k in 0..per {
            let a = k as f32 * (std::f32::consts::TAU / 3.0 + 0.05) + rng.f() * 0.1;
            let elev = 0.9 - 0.9 * (k as f32 / per as f32); // mladé listy nahoru, starší do stran
            let dir = (Vec3::new(a.cos(), 0.0, a.sin()) * (1.0 - elev * 0.6) + Vec3::Y * elev + *d * 0.2).normalize();
            let (l, w) = leaf_dims(sp, rng);
            let up = perp(dir).cross(dir).normalize_or_zero();
            let up = if up.y < 0.0 { -up } else { up };
            let segs = if lod == Lod::Full { 8 } else { 3 };
            m.leaf(LeafKind::Sword, *p, dir, up, l * tuft_scale, w, 0.35 + 0.25 * (1.0 - elev), 0.45, segs, MAT_LEAF, leaf_var(rng, 0.7 + 0.3 * elev), 0.8);
        }
        // suknice suchých listů visících pod trsem
        let dead = ((per as f32 * 0.25).round() as u32).max(1);
        for k in 0..dead {
            let a = k as f32 * 2.4 + rng.f();
            let dir = (Vec3::new(a.cos() * 0.35, -1.0, a.sin() * 0.35)).normalize();
            let (l, w) = leaf_dims(sp, rng);
            m.leaf(LeafKind::Sword, *p - Vec3::Y * 0.1, dir, perp(dir), l * 0.8 * tuft_scale, w * 0.8, 0.05, 0.3, 3, MAT_DEAD, rng.f(), 0.6);
        }
    }
    // opěrné kořeny: šikmé, mírně prohnuté, od kmene k zemi
    let nr = rng.range((pg.prop_roots.0 as f32, pg.prop_roots.1 as f32)) as u32;
    let nr = match lod {
        Lod::Full => nr,
        Lod::Mid => nr / 2,
        Lod::Far => 3,
    }
    .max(3);
    for k in 0..nr {
        let a = k as f32 * 2.39996 + rng.f() * 0.3;
        let h0 = rng.range(pg.prop_root_height_m).min(height * 0.35);
        let start = Vec3::new(lean.x * h0 * h0 / height, h0, lean.z * h0 * h0 / height);
        let foot = Vec3::new(a.cos(), 0.0, a.sin()) * (0.35 + 0.5 * h0) + Vec3::Y * -0.15;
        let mid = (start + foot) * 0.5 + Vec3::new(a.cos(), 0.0, a.sin()) * 0.12 * h0 + Vec3::Y * 0.1;
        let r = trunk_r * (0.18 + 0.1 * rng.f());
        m.tube(start, mid, r, r * 0.95, lod.sides(r), MAT_ROOT, rng.f(), (0.7, 0.6));
        m.tube(mid, foot, r * 0.95, r * 0.85, lod.sides(r), MAT_ROOT, rng.f(), (0.6, 0.45));
    }
}


/// Elipsoid (plod) jako hrubá UV koule.
pub(crate) fn blob(m: &mut PlantMesh, c: Vec3, r: Vec3, mat: u32, var: f32, ao: f32, rows: u32) {
    let cols = rows * 2;
    let b = m.verts.len() as u32;
    for i in 0..=rows {
        let th = std::f32::consts::PI * i as f32 / rows as f32;
        for j in 0..cols {
            let ph = std::f32::consts::TAU * j as f32 / cols as f32;
            let n = Vec3::new(th.sin() * ph.cos(), th.cos(), th.sin() * ph.sin());
            m.push(c + n * r, n / r, pack(mat, var, ao), 0.0);
        }
    }
    for i in 0..rows {
        for j in 0..cols {
            let j1 = (j + 1) % cols;
            let (a, bb, cc, d) = (b + i * cols + j, b + i * cols + j1, b + (i + 1) * cols + j, b + (i + 1) * cols + j1);
            m.idx.extend_from_slice(&[a, cc, bb, bb, cc, d]);
        }
    }
}

/// Kokosová palma: prstencovaný kmen se zesílenou bází, koruna zpeřených listů s lístky,
/// suché visící listy a trs ořechů. Kmen je ve vlastních souřadnicích rovný; náklon (kvadratický,
/// stejně jako SDF a kolize) dodá shader podle instance.
#[allow(clippy::too_many_arguments)]
fn palm(m: &mut PlantMesh, sp: &Species, forms: &FormsFile, rng: &mut Rng, height: f32, crown: f32, trunk_r: f32, lod: Lod) {
    let pg = &forms.palm;
    // kmen: segmenty po prstencích (listové jizvy), báze rozšířená, vrchol užší
    let segs = match lod {
        Lod::Full => 40,
        Lod::Mid => 14,
        Lod::Far => 6,
    };
    let taper = rng.range(pg.taper);
    let ring = rng.range(pg.ring_spacing_m);
    let radius_at = |y: f32| {
        let t = y / height;
        let bole = 1.0 + 0.45 * (-y / 0.6).exp(); // rozšířená báze
        trunk_r * (1.0 - taper * t) * bole
    };
    let wob = Vec3::new(rng.f() - 0.5, 0.0, rng.f() - 0.5) * 0.03 * height;
    let axis = |y: f32| Vec3::new(0.0, y, 0.0) + wob * (std::f32::consts::PI * y / height).sin();
    let sides = lod.sides(trunk_r).max(5) + if lod == Lod::Full { 4 } else { 0 };
    for k in 0..segs {
        let y0 = height * k as f32 / segs as f32;
        let y1 = height * (k + 1) as f32 / segs as f32;
        // tmavší rýhy prstenců: okluze podle fáze prstence
        let ph0 = (y0 / ring).fract();
        let ph1 = (y1 / ring).fract();
        let ao0 = 0.6 + 0.4 * (std::f32::consts::PI * ph0).sin();
        let ao1 = 0.6 + 0.4 * (std::f32::consts::PI * ph1).sin();
        m.tube(axis(y0), axis(y1), radius_at(y0), radius_at(y1), sides, MAT_BARK, 0.4 + 0.2 * rng.f(), (ao0, ao1));
    }
    let top = axis(height);
    // listy: mladé vzhůru, staré do stran a dolů; rotace po spirále (fylotaxe 137,5°)
    let n_fronds = rng.range((pg.frond_count.0 as f32, pg.frond_count.1 as f32)) as u32;
    let n_fronds = match lod {
        Lod::Full | Lod::Mid => n_fronds,
        Lod::Far => (n_fronds / 2).max(8),
    };
    let lf_scale = (crown / ((sp.form.crown_radius_m.0 + sp.form.crown_radius_m.1) * 0.5).max(0.5)).clamp(0.7, 1.3);
    let per_side = match lod {
        Lod::Full => rng.range((pg.leaflets_per_side.0 as f32, pg.leaflets_per_side.1 as f32)) as u32 * 2 / 3,
        Lod::Mid => 22,
        Lod::Far => 7,
    };
    let leaflet_area_k = ((pg.leaflets_per_side.0 as f32 * 0.66) / per_side as f32).sqrt();
    let mut ang = rng.f() * std::f32::consts::TAU;
    for f in 0..n_fronds {
        ang += 2.39996;
        let age = f as f32 / n_fronds as f32; // 0 = nejmladší
        let elev = 1.1 - 1.5 * age + (rng.f() - 0.5) * 0.25; // rad nad vodorovnou
        let dir0 = Vec3::new(ang.cos() * elev.cos(), elev.sin(), ang.sin() * elev.cos()).normalize();
        let len = rng.range(pg.frond_length_m) * lf_scale * (0.75 + 0.25 * (1.0 - (age - 0.3).abs()));
        // oblouk vřetena: starší listy se prohýbají víc (váha lístků)
        let droop = rng.range(pg.frond_droop) * (0.9 + 1.3 * age);
        let side = Vec3::new(-ang.sin(), 0.0, ang.cos());
        // vřeteno listu jako lomená čára s prověšením
        let rs = match lod {
            Lod::Full => 10,
            Lod::Mid => 6,
            Lod::Far => 4,
        };
        let mut pts = Vec::with_capacity(rs + 1);
        for i in 0..=rs {
            let t = i as f32 / rs as f32;
            pts.push(top + dir0 * (len * t) - Vec3::Y * (droop * len * t * t));
        }
        let pet_r = 0.05 * lf_scale;
        if lod != Lod::Far {
            for i in 0..rs {
                let t = i as f32 / rs as f32;
                m.tube(pts[i], pts[i + 1], pet_r * (1.0 - 0.8 * t), pet_r * (1.0 - 0.8 * (t + 1.0 / rs as f32)), 4, MAT_LEAF, 0.3, (0.6, 0.8));
            }
        }
        // lístky: od 20 % délky vřetene, nejdelší uprostřed, visí dolů do V
        let start = 0.15;
        for k in 0..per_side {
            let t = start + (1.0 - start) * (k as f32 + 0.5) / per_side as f32;
            let fi = t * rs as f32;
            let i0 = (fi as usize).min(rs - 1);
            let ft = fi - i0 as f32;
            let p = pts[i0].lerp(pts[i0 + 1], ft);
            let tang = (pts[i0 + 1] - pts[i0]).normalize_or_zero();
            let ll = (0.95 * (std::f32::consts::PI * (t - 0.05).clamp(0.0, 1.0)).sin().max(0.15) * len / 5.0).max(0.12) * if lod == Lod::Full { 1.0 } else { 1.1 };
            let lw = 0.035 * lf_scale * leaflet_area_k;
            let var = leaf_var(rng, 0.6 + 0.4 * (1.0 - age));
            let dead = age > 0.92 && rng.f() < 0.5;
            for sgn in [-1.0f32, 1.0] {
                // lístky visí z vřetena dolů do V (u kokosovníku typický „převislý“ vzhled)
                let sdir = (side * sgn * 0.7 + tang * 0.4 - Vec3::Y * (0.55 + 0.35 * age)).normalize_or_zero();
                let up = tang.cross(sdir).normalize_or_zero();
                let up = if up.y < 0.0 { -up } else { up };
                m.leaf(LeafKind::Linear, p, sdir, up, ll, lw * 1.15, 0.55 + 0.3 * rng.f(), 0.3, 2, if dead { MAT_DEAD } else { MAT_LEAF }, var, 0.5 + 0.5 * (1.0 - age));
            }
        }
    }
    // suché listy visící podél kmene
    let dead_n = match lod {
        Lod::Full => 2 + (rng.f() * 3.0) as u32,
        Lod::Mid => 2,
        Lod::Far => 1,
    };
    let dfrac = rng.range(pg.frond_dead_frac);
    for k in 0..dead_n {
        if rng.f() > dfrac * 6.0 {
            continue;
        }
        let a = rng.f() * std::f32::consts::TAU + k as f32;
        let dir = Vec3::new(a.cos() * 0.25, -1.0, a.sin() * 0.25).normalize();
        let len = rng.range(pg.frond_length_m) * 0.6 * lf_scale;
        m.leaf(LeafKind::Sword, top - Vec3::Y * 0.2, dir, Vec3::new(a.cos(), 0.0, a.sin()), len, 0.35 * lf_scale, 0.0, 0.5, 3, MAT_DEAD, rng.f(), 0.5);
    }
    // trs ořechů pod korunou
    if lod != Lod::Far {
        let nuts = 4 + (rng.f() * 8.0) as u32;
        for k in 0..nuts {
            let a = k as f32 * 2.39996 + rng.f();
            let r = 0.25 + 0.15 * rng.f();
            let c = top + Vec3::new(a.cos() * r, -0.35 - 0.25 * rng.f(), a.sin() * r);
            blob(m, c, Vec3::new(0.1, 0.13, 0.1), MAT_FRUIT, rng.f(), 0.5, if lod == Lod::Full { 5 } else { 3 });
        }
    }
}

/// Chůdovité kořeny kořenovníku: oblouky od kmene do bahna.
fn stilt_roots(m: &mut PlantMesh, forms: &FormsFile, rng: &mut Rng, height: f32, crown: f32, trunk_r: f32, lod: Lod) {
    let mg = &forms.mangrove;
    let n = rng.range((mg.stilt_roots.0 as f32, mg.stilt_roots.1 as f32 * 0.6)) as u32;
    let n = match lod {
        Lod::Full => n,
        Lod::Mid => n / 2,
        Lod::Far => 4,
    }
    .max(3);
    for k in 0..n {
        let a = k as f32 * 2.39996 + rng.f() * 0.4;
        let h0 = rng.range(mg.stilt_height_m).min(height * 0.4);
        let out = Vec3::new(a.cos(), 0.0, a.sin());
        let reach = (0.6 + 0.6 * rng.f()) * crown * 0.45 + h0 * 0.4;
        let mut prev = Vec3::new(0.0, h0, 0.0);
        let segs = if lod == Lod::Full { 5 } else { 3 };
        let r = trunk_r * 0.22;
        for s in 1..=segs {
            let t = s as f32 / segs as f32;
            // oblouk: nejdřív ven a mírně nahoru, pak dolů do bahna
            let p = out * (reach * t) + Vec3::Y * (h0 * (1.0 - t * t) + 0.35 * h0 * (std::f32::consts::PI * t).sin() - 0.2 * t);
            m.tube(prev, p, r * (1.0 - 0.3 * t + 0.3 * (s - 1) as f32 / segs as f32), r * (1.0 - 0.3 * t), lod.sides(r), MAT_ROOT, rng.f(), (0.7, 0.55));
            prev = p;
        }
    }
}


/// Prototyp trsu trávy v jednotkové velikosti (výška 1 m, poloměr trsu ~0,1 m): `blades` stébel
/// s prohnutím a zúžením ke špičce. Shader trs zmenší podle druhu a pokryvu a ohne ve větru.
pub fn grass_tuft(blades: u32, seed: u64, width: f32, segs: u32) -> PlantMesh {
    let mut rng = Rng::new(seed);
    let mut m = PlantMesh { height: 1.0, radius: 0.15, ..Default::default() };
    for _ in 0..blades {
        let a = rng.f() * std::f32::consts::TAU;
        let r = 0.11 * rng.f().sqrt();
        let base = Vec3::new(a.cos() * r, 0.0, a.sin() * r);
        let lean = 0.15 + 0.45 * rng.f();
        let dir = (Vec3::Y + Vec3::new(a.cos(), 0.0, a.sin()) * lean).normalize();
        let up = Vec3::new(a.cos(), 0.0, a.sin()).cross(Vec3::Y).normalize_or_zero();
        let len = 0.55 + 0.45 * rng.f();
        m.leaf(LeafKind::Linear, base, dir, up, len, width * (0.7 + 0.6 * rng.f()), 0.25 + 0.3 * rng.f(), 0.3, segs, MAT_LEAF, rng.f(), 0.55 + 0.45 * rng.f());
    }
    m
}

/// Prototyp porostu plazivky (Ipomoea pes-caprae, Vigna): výběžky po zemi s listy na řapících.
/// Jednotková velikost ~1 m; shader ho otočí a položí na terén.
pub fn creeper_patch(seed: u64) -> PlantMesh {
    let mut rng = Rng::new(seed);
    let mut m = PlantMesh { height: 0.15, radius: 0.6, ..Default::default() };
    for r in 0..3 {
        let a = r as f32 * 2.1 + rng.f() * 0.8;
        let mut p = Vec3::new(0.0, 0.01, 0.0);
        let mut d = Vec3::new(a.cos(), 0.0, a.sin());
        for k in 0..7 {
            // výběžek se mírně vlní po písku
            let nd = (d + Vec3::new(rng.f() - 0.5, 0.0, rng.f() - 0.5) * 0.5).normalize_or_zero();
            let q = p + nd * 0.13;
            m.tube(p, q, 0.004, 0.0035, 3, MAT_BARK, 0.3, (0.8, 0.8));
            // list na řapíku: dvoulaločný (široký) list zvednutý nad písek
            let side = nd.cross(Vec3::Y).normalize_or_zero() * if k % 2 == 0 { 1.0 } else { -1.0 };
            let stalk = q + Vec3::Y * (0.04 + 0.05 * rng.f()) + side * 0.03;
            m.tube(q, stalk, 0.0025, 0.002, 3, MAT_LEAF, 0.5, (0.8, 0.8));
            let ld = (side * 0.6 + nd * 0.3 + Vec3::Y * 0.4).normalize_or_zero();
            let up = (Vec3::Y - ld * ld.y).normalize_or_zero();
            let sz = 0.06 + 0.04 * rng.f();
            m.leaf(LeafKind::Succulent, stalk, ld, up, sz, sz * 0.95, 0.15, 0.35, 2, MAT_LEAF, 0.4 + 0.5 * rng.f(), 0.8);
            // květ na kratší stopce (barvu určí shader podle druhu v buňce)
            if k % 3 == 1 {
                let fp = q + Vec3::Y * (0.05 + 0.03 * rng.f()) - side * 0.025;
                m.tube(q, fp, 0.0018, 0.0015, 3, MAT_LEAF, 0.5, (0.8, 0.8));
                for pk in 0..5 {
                    let a = pk as f32 * 1.2566 + rng.f() * 0.2;
                    let pd = Vec3::new(a.cos(), 0.35, a.sin()).normalize();
                    m.leaf(LeafKind::Succulent, fp, pd, Vec3::Y, 0.018, 0.014, 0.1, 0.2, 2, MAT_FLOWER, 0.5, 0.9);
                }
            }
            p = q;
            d = nd;
        }
    }
    m
}

/// Kapradina (Nephrolepis, Microsorum): trs 8–12 obloukovitých zpeřených listů z oddenku.
/// Jednotková velikost ~1 m; shader ji zmenší podle druhu a pokryvu.
pub fn fern_clump(seed: u64) -> PlantMesh {
    let mut rng = Rng::new(seed);
    let mut m = PlantMesh { height: 1.0, radius: 0.6, ..Default::default() };
    let n = 10;
    for k in 0..n {
        let a = k as f32 * 2.39996 + rng.f() * 0.3;
        let elev = 0.6 + 0.5 * rng.f();
        let dir0 = Vec3::new(a.cos() * elev.cos(), elev.sin(), a.sin() * elev.cos());
        let len = 0.7 + 0.35 * rng.f();
        let segs = 8;
        let mut pts = Vec::new();
        for i in 0..=segs {
            let t = i as f32 / segs as f32;
            // oblouk: list stoupá a ke špičce se sklání
            pts.push(dir0 * (len * t) - Vec3::Y * (0.55 * len * t * t));
        }
        for i in 0..segs {
            m.tube(pts[i], pts[i + 1], 0.004 * (1.0 - 0.6 * i as f32 / segs as f32), 0.003, 3, MAT_LEAF, 0.3, (0.6, 0.8));
        }
        // lístky (pinny) střídavě na obou stranách, nejdelší uprostřed
        let side = Vec3::new(-a.sin(), 0.0, a.cos());
        let pinnae = 18;
        for j in 1..pinnae {
            let t = j as f32 / pinnae as f32;
            let fi = t * segs as f32;
            let i0 = (fi as usize).min(segs - 1);
            let p = pts[i0].lerp(pts[i0 + 1], fi - i0 as f32);
            let tang = (pts[i0 + 1] - pts[i0]).normalize_or_zero();
            let pl = 0.09 * (std::f32::consts::PI * t).sin().max(0.25);
            for sgn in [-1.0f32, 1.0] {
                let d = (side * sgn + tang * 0.35 - Vec3::Y * 0.1).normalize_or_zero();
                let up = tang.cross(d).normalize_or_zero();
                let up = if up.y < 0.0 { -up } else { up };
                m.leaf(LeafKind::Simple, p, d, up, pl, pl * 0.28, 0.1, 0.1, 2, MAT_LEAF, leaf_var(&mut rng, 0.6), 0.6 + 0.4 * t);
            }
        }
    }
    m
}

/// Bylinná růžice (Euphorbia hirta, Portulaca): větvené poléhavé stonky s drobnými listy.
pub fn herb_rosette(seed: u64) -> PlantMesh {
    let mut rng = Rng::new(seed);
    let mut m = PlantMesh { height: 0.3, radius: 0.25, ..Default::default() };
    for k in 0..7 {
        let a = k as f32 * 0.9 + rng.f() * 0.4;
        let d = Vec3::new(a.cos(), 0.55 + 0.3 * rng.f(), a.sin()).normalize();
        let end = d * (0.18 + 0.1 * rng.f());
        m.tube(Vec3::ZERO, end, 0.003, 0.002, 3, MAT_BARK, 0.6, (0.7, 0.8));
        for j in 1..6 {
            let p = end * (j as f32 / 6.0);
            let s = d.cross(Vec3::Y).normalize_or_zero() * if j % 2 == 0 { 1.0 } else { -1.0 };
            let ld = (s + d * 0.4 + Vec3::Y * 0.2).normalize_or_zero();
            m.leaf(LeafKind::Simple, p, ld, Vec3::Y, 0.03, 0.013, 0.1, 0.1, 2, MAT_LEAF, leaf_var(&mut rng, 0.5), 0.8);
        }
    }
    m
}
