//! Procedurální zvuk (žádné nahrávky): příboj, šumění vody na pláži, praskání bublin, vítr a listí.
//!
//! Fyzikální základ:
//! - Lámání vlny: náraz masy vody (nízké dunění < 300 Hz) a rozpad hřebene na pěnu (širokopásmový šum
//!   1–4 kHz klesající s tím, jak se pěna uklidňuje). Doba a místo lámání se počítá ze stejné fáze příboje
//!   jako ve vizuálu (scene.wgsl, waterH), takže zvuk sedí na viditelné vlny.
//! - Pěna a dobíhající voda: tisíce praskajících bublin. Bublina o poloměru r kmitá na Minnaertově
//!   frekvenci f0 ≈ 3,26/r Hz (r v m), tlumení δ = 0,043·f0 + 0,0014·f0^1,5 (1/s) a frekvence při stoupání
//!   mírně roste (van den Doel 2005, „Physically based models for liquid sounds“). Poloměry 0,5–6 mm.
//! - Šíření: pokles 1/r, pohlcení vysokých frekvencí vzduchem a terénem (dolní propust podle vzdálenosti),
//!   zpoždění r/343 m/s, stereo podle směru ke zdroji.
//! - Vítr: hnědý šum s nárazy (pomalá modulace), u stromů šelest listí (vysoký šum s rychlou modulací).

use std::sync::{Arc, Mutex};

static SR_BITS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(48000);
#[allow(non_snake_case)]
#[inline]
fn SR() -> f32 {
    SR_BITS.load(std::sync::atomic::Ordering::Relaxed) as f32
}

#[derive(Clone, Copy, Default)]
pub struct Breaker {
    /// hlasitost u posluchače (už s poklesem vzdáleností)
    pub gain: f32,
    /// -1 vlevo .. 1 vpravo
    pub pan: f32,
    /// mezní frekvence dolní propusti (vzdálenost)
    pub cutoff: f32,
    /// zpoždění (s)
    pub delay: f32,
    /// velikost vlny 0..1 (délka a hloubka)
    pub size: f32,
}

/// krátké zvuky nárazů: 0 = úder do dřeva, 1 = praskání a lom, 2 = dopad stromu,
/// 3 = krok po suchém písku, 4 = krok po vlhkém písku, 5 = krok ve vodě, 6 = krok v trávě/listí
#[derive(Clone, Copy, Default)]
pub struct Impact {
    pub kind: u8,
    pub gain: f32,
    pub pan: f32,
    pub delay: f32,
}

#[derive(Clone, Default)]
pub struct Params {
    pub events: Vec<Breaker>,
    pub impacts: Vec<Impact>,
    /// spojitá hladina šumění dobíhající vody a pěny
    pub wash: f32,
    pub wash_pan: f32,
    pub wash_cutoff: f32,
    pub wind: f32,
    /// hustota vegetace v okolí 0..1 (šelest listí)
    pub leaves: f32,
    pub master: f32,
}

pub type Shared = Arc<Mutex<Params>>;

/// růžový šum (filtr P. Kelleta): energie klesá 3 dB/oktávu jako u přírodních šumů
#[derive(Clone, Copy, Default)]
struct Pink([f32; 7]);
impl Pink {
    #[inline]
    fn run(&mut self, w: f32) -> f32 {
        let b = &mut self.0;
        b[0] = 0.99886 * b[0] + w * 0.0555179;
        b[1] = 0.99332 * b[1] + w * 0.0750759;
        b[2] = 0.96900 * b[2] + w * 0.1538520;
        b[3] = 0.86650 * b[3] + w * 0.3104856;
        b[4] = 0.55000 * b[4] + w * 0.5329522;
        b[5] = -0.7616 * b[5] - w * 0.0168980;
        let o = b[0] + b[1] + b[2] + b[3] + b[4] + b[5] + b[6] + w * 0.5362;
        b[6] = w * 0.115926;
        o * 0.2
    }
}

struct Rng(u32);
impl Rng {
    #[inline]
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
    fn uni(&mut self) -> f32 {
        self.next() * 0.5 + 0.5
    }
}

/// jednopólový filtr
#[derive(Clone, Copy, Default)]
struct Lp(f32);
impl Lp {
    #[inline]
    fn run(&mut self, x: f32, fc: f32) -> f32 {
        let a = 1.0 - (-2.0 * std::f32::consts::PI * fc / SR()).exp();
        self.0 += (x - self.0) * a;
        self.0
    }
}

/// stavový filtr (Chamberlin): pásmová propust
#[derive(Clone, Copy, Default)]
struct Svf {
    lo: f32,
    bp: f32,
}
impl Svf {
    #[inline]
    fn bp(&mut self, x: f32, fc: f32, q: f32) -> f32 {
        let f = 2.0 * (std::f32::consts::PI * fc.min(SR() * 0.2) / SR()).sin();
        let hi = x - self.lo - self.bp / q;
        self.bp += f * hi;
        self.lo += f * self.bp;
        self.bp
    }
}

#[derive(Clone, Copy, Default)]
struct Voice {
    t: f32,
    delay: f32,
    ev: Breaker,
    rumble: [Lp; 2],
    crash: [Svf; 2],
    air: [Lp; 2],
    active: bool,
}

/// modální syntéza: tlumené vlastní kmity tělesa + šumová složka
#[derive(Clone, Copy, Default)]
struct Knock {
    t: f32,
    delay: f32,
    ev: Impact,
    modes: [(f32, f32, f32); 4], // frekvence, tlumení (1/s), amplituda
    ph: [f32; 4],
    nf: Svf,
    lp: Lp,
    active: bool,
}

#[derive(Clone, Copy, Default)]
struct Bubble {
    ph: f32,
    f: f32,
    rise: f32,
    damp: f32,
    amp: f32,
    pan: f32,
    active: bool,
}

pub struct Synth {
    rng: Rng,
    voices: [Voice; 24],
    bubbles: [Bubble; 64],
    p: Params,
    wash_s: f32,
    wash_f: [Svf; 2],
    wash_lp: [Lp; 2],
    brown: [f32; 2],
    wind_lp: [Lp; 2],
    gust: f32,
    gust_t: f32,
    leaf: [Svf; 2],
    leaf_mod: Lp,
    fizz: f32,
    pink: [Pink; 2],
    knocks: [Knock; 12],
    pub_events: Vec<Breaker>,
}

impl Synth {
    pub fn new() -> Synth {
        Synth {
            rng: Rng(0x9E3779B9),
            voices: [Voice::default(); 24],
            bubbles: [Bubble::default(); 64],
            p: Params { master: 0.2, wash_cutoff: 8000.0, ..Default::default() },
            wash_s: 0.0,
            wash_f: [Svf::default(); 2],
            wash_lp: [Lp::default(); 2],
            brown: [0.0; 2],
            wind_lp: [Lp::default(); 2],
            gust: 0.5,
            gust_t: 0.0,
            leaf: [Svf::default(); 2],
            leaf_mod: Lp::default(),
            fizz: 0.0,
            pink: [Pink::default(); 2],
            knocks: [Knock::default(); 12],
            pub_events: Vec::new(),
        }
    }

    pub fn update(&mut self, p: &mut Params) {
        for ev in p.impacts.drain(..) {
            let r = &mut self.rng;
            let j = |r: &mut Rng| 0.9 + 0.2 * r.uni();
            // vlastní kmity: dřevo (kmen) – nízké módy s rychlým útlumem; dopad – velmi nízký buch
            let modes = match ev.kind {
                0 => [(210.0 * j(r), 38.0, 1.0), (520.0 * j(r), 55.0, 0.6), (930.0 * j(r), 80.0, 0.35), (1650.0 * j(r), 120.0, 0.2)],
                1 => [(95.0 * j(r), 6.0, 0.25), (240.0 * j(r), 12.0, 0.2), (0.0, 1.0, 0.0), (0.0, 1.0, 0.0)],
                2 => [(52.0 * j(r), 7.0, 1.4), (85.0 * j(r), 10.0, 0.8), (160.0 * j(r), 18.0, 0.4), (0.0, 1.0, 0.0)],
                // krok: tlumený dopad paty na podložku (nízký buch, v písku silně tlumený)
                3 | 6 => [(70.0 * j(r), 45.0, 0.35), (0.0, 1.0, 0.0), (0.0, 1.0, 0.0), (0.0, 1.0, 0.0)],
                4 => [(85.0 * j(r), 30.0, 0.5), (190.0 * j(r), 60.0, 0.15), (0.0, 1.0, 0.0), (0.0, 1.0, 0.0)],
                _ => [(60.0 * j(r), 20.0, 0.3), (0.0, 1.0, 0.0), (0.0, 1.0, 0.0), (0.0, 1.0, 0.0)],
            };
            if let Some(k) = self.knocks.iter_mut().find(|k| !k.active) {
                *k = Knock { t: 0.0, delay: ev.delay, ev, modes, active: true, ..Default::default() };
            }
        }
        self.pub_events.append(&mut p.events);
        self.p = p.clone();
        for ev in self.pub_events.drain(..) {
            if let Some(v) = self.voices.iter_mut().find(|v| !v.active) {
                *v = Voice { t: 0.0, delay: ev.delay, ev, active: true, ..Default::default() };
            }
        }
    }

    fn spawn_bubble(&mut self, pan: f32, level: f32) {
        let r = &mut self.rng;
        // mocninné rozdělení poloměrů (víc malých bublin): 0,5–6 mm
        let u = r.uni();
        let rad = 0.0005 * (12.0f32).powf(u * u);
        let f0 = 3.26 / rad;
        if f0 > SR() * 0.45 {
            return;
        }
        let damp = 0.043 * f0 + 0.0014 * f0.powf(1.5);
        let pan = (pan + r.next() * 0.6).clamp(-1.0, 1.0);
        if let Some(b) = self.bubbles.iter_mut().find(|b| !b.active) {
            *b = Bubble { ph: 0.0, f: f0, rise: 0.1 * damp, damp, amp: level * rad * 120.0, pan, active: true };
        }
    }

    /// vyrobí stereo vzorky (prokládaně L,R)
    pub fn render(&mut self, out: &mut [f32]) {
        let dt = 1.0 / SR();
        let n = out.len() / 2;
        // nárazy větru: náhodná procházka 0,2–1
        self.gust_t -= n as f32 * dt;
        if self.gust_t < 0.0 {
            self.gust_t = 0.5 + self.rng.uni() * 2.0;
        }
        let wind = self.p.wind;
        let master = self.p.master;
        for i in 0..n {
            let mut l = 0.0f32;
            let mut r = 0.0f32;
            let p0 = self.pink[0].run(self.rng.next());
            let p1 = self.pink[1].run(self.rng.next());
            let mut fizz_target = 0.0f32;
            let mut fizz_pan = 0.0f32;
            // lámající se vlny
            for vi in 0..self.voices.len() {
                if !self.voices[vi].active {
                    continue;
                }
                // každá vlna vlastní kombinace dvou nezávislých růžových šumů (dekorelace)
                let k = vi as f32 * 0.37;
                let n0 = p0 * k.cos() + p1 * k.sin();
                let n1 = p1 * k.cos() - p0 * k.sin();
                let v = &mut self.voices[vi];
                if v.delay > 0.0 {
                    v.delay -= dt;
                    continue;
                }
                v.t += dt;
                let s = v.ev.size.clamp(0.1, 1.5);
                let t = v.t;
                // dunění: rychlý náběh, doznění ~0,8 s
                let e_r = (t / 0.06).min(1.0) * (-(t / (0.5 + 0.6 * s))).exp();
                // tříštění hřebene: náběh 0,15 s, doznění ~1,6 s, střed pásma klesá s uklidněním pěny
                let e_c = (t / 0.15).min(1.0) * (-(t / (1.0 + 1.2 * s))).exp();
                let fc = 600.0 + 2200.0 * (-(t / 0.9)).exp();
                let mut ch = [0.0f32; 2];
                for c in 0..2 {
                    let x = if c == 0 { n0 } else { n0 * 0.6 + n1 * 0.4 };
                    let rum = v.rumble[c].run(x, 160.0) * 6.0 * e_r;
                    let cr = v.crash[c].bp(x, fc, 0.7) * 1.6 * e_c;
                    ch[c] = v.air[c].run(rum + cr, v.ev.cutoff) * v.ev.gain * s;
                }
                let pl = (0.5 - 0.5 * v.ev.pan).sqrt();
                let pr = (0.5 + 0.5 * v.ev.pan).sqrt();
                l += ch[0] * pl * 1.414;
                r += ch[1] * pr * 1.414;
                // pěna po rozpadu hřebene: bubliny
                let foam = e_c * v.ev.gain * s;
                if foam > fizz_target {
                    fizz_target = foam;
                    fizz_pan = v.ev.pan;
                }
                if t > 6.0 {
                    v.active = false;
                }
            }
            // nárazy (kácení)
            for k in self.knocks.iter_mut() {
                if !k.active {
                    continue;
                }
                if k.delay > 0.0 {
                    k.delay -= dt;
                    continue;
                }
                k.t += dt;
                let t = k.t;
                let mut y = 0.0;
                for m in 0..4 {
                    let (f, d, a) = k.modes[m];
                    if a > 0.0 {
                        k.ph[m] += 2.0 * std::f32::consts::PI * f * dt;
                        y += k.ph[m].sin() * a * (-d * t).exp();
                    }
                }
                let n = self.rng.next();
                y += match k.ev.kind {
                    // cvaknutí kamene o kůru
                    0 => k.nf.bp(n, 2500.0, 0.8) * 2.0 * (-t / 0.006).exp(),
                    // praskání vláken: náhodné impulzy hustnoucí ke zlomu (~1,3 s)
                    1 => {
                        let rate = 0.002 + 0.02 * (t / 1.3).min(1.0).powi(2);
                        let imp = if self.rng.uni() < rate { self.rng.next() * 3.0 } else { 0.0 };
                        k.nf.bp(imp + n * 0.05, 1400.0, 1.2) * if t < 1.6 { 1.0 } else { (-(t - 1.6) / 0.2).exp() }
                    }
                    // šustění a lámání větví koruny při dopadu
                    2 => k.nf.bp(n, 2600.0, 0.6) * 0.6 * (t / 0.02).min(1.0) * (-t / 0.7).exp(),
                    // suchý písek: drcení a tření zrn – hustá zrnitá řada drobných cvaknutí (2–5 kHz),
                    // jak se chodidlo boří a zrna se po sobě posouvají (~0,2 s)
                    3 => {
                        let env = (t / 0.015).min(1.0) * (-t / 0.09).exp();
                        let g = if self.rng.uni() < 0.35 { self.rng.next() * 2.0 } else { 0.0 };
                        k.nf.bp(g + n * 0.3, 3200.0, 0.9) * env * 0.9
                    }
                    // vlhký písek: soudržný, tupé „plácnutí“ a mlasknutí vody v pórech (nižší pásmo)
                    4 => {
                        let env = (t / 0.008).min(1.0) * (-t / 0.06).exp();
                        k.nf.bp(n, 900.0, 0.7) * env * 0.8
                    }
                    // voda: šplouchnutí (široké pásmo) a doznívající bubliny
                    5 => {
                        let env = (t / 0.01).min(1.0) * (-t / 0.18).exp();
                        k.nf.bp(n, 1600.0, 0.5) * env * 1.1
                    }
                    // tráva a opad: šustot listů
                    _ => {
                        let env = (t / 0.02).min(1.0) * (-t / 0.12).exp();
                        k.nf.bp(n, 4200.0, 0.6) * env * 0.5
                    }
                };
                let y = k.lp.run(y, 9000.0) * k.ev.gain;
                l += y * (0.5 - 0.5 * k.ev.pan).sqrt() * 1.414;
                r += y * (0.5 + 0.5 * k.ev.pan).sqrt() * 1.414;
                if t > if k.ev.kind >= 3 { 0.8 } else { 3.0 } {
                    k.active = false;
                }
            }
            // šumění dobíhající vody (spojité)
            self.wash_s += (self.p.wash - self.wash_s) * 0.0002;
            let wv = self.wash_s;
            if wv > 1e-5 {
                let pl = (0.5 - 0.5 * self.p.wash_pan).sqrt() * 1.414;
                let pr = (0.5 + 0.5 * self.p.wash_pan).sqrt() * 1.414;
                for c in 0..2 {
                    let x = if c == 0 { p0 } else { p1 };
                    let b = self.wash_f[c].bp(x, 900.0, 0.5);
                    let y = self.wash_lp[c].run(b, self.p.wash_cutoff.min(5000.0)) * wv * 1.5;
                    if c == 0 { l += y * pl } else { r += y * pr }
                }
            }
            // bubliny: četnost úměrná pěně
            self.fizz += (fizz_target.max(wv * 0.6) - self.fizz) * 0.001;
            if self.rng.uni() < self.fizz * 0.02 {
                let p = if fizz_target > wv { fizz_pan } else { self.p.wash_pan };
                self.spawn_bubble(p, (self.fizz * 3.0).min(1.0));
            }
            for b in self.bubbles.iter_mut() {
                if !b.active {
                    continue;
                }
                b.ph += 2.0 * std::f32::consts::PI * b.f * dt;
                b.f *= 1.0 + b.rise * dt;
                b.amp *= (-b.damp * dt).exp();
                let y = b.ph.sin() * b.amp;
                l += y * (0.5 - 0.5 * b.pan).sqrt();
                r += y * (0.5 + 0.5 * b.pan).sqrt();
                if b.amp < 1e-5 {
                    b.active = false;
                }
            }
            // vítr: hnědý šum s nárazy
            if wind > 0.1 {
                self.gust += ((0.35 + 0.65 * self.rng.uni()) - self.gust) * 0.00002;
                let wg = (wind / 10.0).powi(2) * self.gust;
                for c in 0..2 {
                    self.brown[c] = (self.brown[c] + self.rng.next() * 0.02) * 0.998;
                    let fcw = 200.0 + 500.0 * self.gust * (wind / 10.0);
                    let y = self.wind_lp[c].run(self.brown[c], fcw) * wg * 2.5;
                    if c == 0 { l += y } else { r += y }
                }
                // šelest listí: rychle modulovaný vysoký šum
                if self.p.leaves > 0.01 {
                    let m = self.leaf_mod.run(self.rng.uni(), 6.0) * 2.0;
                    let lv = self.p.leaves * (wind / 8.0).min(1.5) * m * m * self.gust;
                    for c in 0..2 {
                        let x = self.rng.next();
                        let y = self.leaf[c].bp(x, 3500.0, 0.7) * lv * 0.08;
                        if c == 0 { l += y } else { r += y }
                    }
                }
            }
            // měkké omezení
            out[2 * i] = (l * master).tanh() * 0.9;
            out[2 * i + 1] = (r * master).tanh() * 0.9;
        }
    }
}

// ---------------------------------------------------------------- vazba na svět (herní vlákno)

fn pcg(v: u32) -> u32 {
    let s = v.wrapping_mul(747796405).wrapping_add(2891336453);
    let w = ((s >> ((s >> 28) + 4)) ^ s).wrapping_mul(277803737);
    (w >> 22) ^ w
}
fn hash12(x: f32, y: f32) -> f32 {
    let bx = (x + 0.0).to_bits();
    let by = (y + 0.0).to_bits();
    (pcg(pcg(bx) ^ by) >> 8) as f32 / 16777216.0
}
/// stejný hodnotový šum jako noise2 v scene.wgsl
pub fn noise2(x: f32, y: f32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (x - ix, y - iy);
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);
    let a = hash12(ix, iy) + (hash12(ix + 1.0, iy) - hash12(ix, iy)) * ux;
    let b = hash12(ix, iy + 1.0) + (hash12(ix + 1.0, iy + 1.0) - hash12(ix, iy + 1.0)) * ux;
    a + (b - a) * uy
}

/// fáze příboje v bodě s danou hloubkou (shodně s waterH v scene.wgsl)
pub fn surf_phase(x: f32, z: f32, depth: f32, t: f32) -> f32 {
    depth * 1.05 + t * 0.85 + noise2(x * 0.045, z * 0.045) * 7.0
}

/// Sleduje pobřeží kolem posluchače a vyrábí události lámání vln.
pub struct Listener {
    shore: Vec<(f32, f32, f32)>, // x, z, předchozí fáze
    center: (f32, f32),
    t_scan: f32,
}

impl Listener {
    pub fn new() -> Listener {
        Listener { shore: Vec::new(), center: (1e9, 1e9), t_scan: 0.0 }
    }

    /// najde body lámání (hloubka ~0,6 m) na paprscích kolem posluchače
    fn scan(&mut self, terrain: &crate::gen::Terrain, px: f32, pz: f32) {
        self.shore.clear();
        let rays = 72;
        for k in 0..rays {
            let a = k as f32 / rays as f32 * std::f32::consts::TAU;
            let (dx, dz) = (a.cos(), a.sin());
            let mut prev = terrain.height_at(px, pz);
            let mut r = 2.0;
            while r < 400.0 {
                let (x, z) = (px + dx * r, pz + dz * r);
                let h = terrain.height_at(x, z);
                if prev > -0.6 && h <= -0.6 {
                    self.shore.push((x, z, f32::NAN));
                    break;
                }
                prev = h;
                r += 1.0 + r * 0.03;
            }
        }
        self.center = (px, pz);
    }

    /// `right` = vektor doprava od posluchače (x,z), `t` = čas vizuálu (s), `amp` = amplituda vln
    pub fn step(
        &mut self,
        terrain: &crate::gen::Terrain,
        pos: glam::Vec3,
        right: (f32, f32),
        t: f32,
        dt: f32,
        amp: f32,
        wind: f32,
        leaves: f32,
        out: &mut Params,
    ) {
        self.t_scan -= dt;
        let moved = (pos.x - self.center.0).hypot(pos.z - self.center.1);
        if moved > 8.0 || self.t_scan < 0.0 {
            self.scan(terrain, pos.x, pos.z);
            self.t_scan = 5.0;
        }
        let size = (0.3 + amp * 1.6).min(1.5);
        let mut wash = 0.0f32;
        let mut wpan = 0.0f32;
        let mut wnear = 1e9f32;
        // výška posluchače nad hladinou: zvuk z pláže stíní terén (zjednodušeně: dál = tlumenější)
        for s in self.shore.iter_mut() {
            let (dx, dz) = (s.0 - pos.x, s.1 - pos.z);
            let dist = (dx * dx + dz * dz + pos.y.max(0.0).powi(2)).sqrt().max(2.0);
            let pan = ((dx * right.0 + dz * right.1) / dist).clamp(-1.0, 1.0);
            let ph = surf_phase(s.0, s.1, 0.6, t);
            // vrchol vlny: sin(ph) = 1, tj. ph mod 2π prochází π/2
            if !s.2.is_nan() {
                let a = (s.2 - std::f32::consts::FRAC_PI_2).rem_euclid(std::f32::consts::TAU);
                let b = (ph - std::f32::consts::FRAC_PI_2).rem_euclid(std::f32::consts::TAU);
                if b < a && dist < 350.0 {
                    out.events.push(Breaker {
                        gain: (6.0 / dist).min(1.2) * 0.5,
                        pan,
                        cutoff: (16000.0 / (1.0 + dist / 25.0)).max(500.0),
                        delay: dist / 343.0,
                        size,
                    });
                }
            }
            s.2 = ph;
            let env = 0.5 + 0.5 * ph.sin();
            let g = (4.0 / dist).min(1.0) * env * env;
            wash += g;
            wpan += pan * g;
            wnear = wnear.min(dist);
        }
        if self.shore.len() > 0 {
            out.wash = (wash / (self.shore.len() as f32).sqrt()).min(1.0) * (0.25 + amp);
            out.wash_pan = if wash > 0.0 { (wpan / wash).clamp(-1.0, 1.0) } else { 0.0 };
            out.wash_cutoff = (14000.0 / (1.0 + wnear / 20.0)).max(400.0);
        } else {
            out.wash = 0.0;
        }
        out.wind = wind;
        out.leaves = leaves;
    }
}

/// spustí výstup na výchozí zvukové zařízení; vrátí stream (musí žít) a sdílené parametry
pub fn start() -> Option<(cpal::Stream, Shared)> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let host = cpal::default_host();
    let dev = host.default_output_device()?;
    let cfg = dev.default_output_config().ok()?;
    let shared: Shared = Arc::new(Mutex::new(Params { master: 0.2, ..Default::default() }));
    let sh = shared.clone();
    let channels = cfg.channels() as usize;
    let config: cpal::StreamConfig = cfg.clone().into();
    SR_BITS.store(config.sample_rate.0, std::sync::atomic::Ordering::Relaxed);
    let mut synth = Synth::new();
    let mut buf: Vec<f32> = Vec::new();
    let err = |e| log::warn!("zvuk: {e}");
    let mut fill = move |n: usize| -> Vec<f32> {
        if let Ok(mut p) = sh.try_lock() {
            synth.update(&mut p);
        }
        buf.resize(n * 2, 0.0);
        synth.render(&mut buf);
        buf.clone()
    };
    let stream = match cfg.sample_format() {
        cpal::SampleFormat::F32 => dev
            .build_output_stream(
                &config,
                move |data: &mut [f32], _| {
                    let n = data.len() / channels;
                    let s = fill(n);
                    for i in 0..n {
                        for c in 0..channels {
                            data[i * channels + c] = s[2 * i + (c & 1)];
                        }
                    }
                },
                err,
                None,
            )
            .ok()?,
        cpal::SampleFormat::I16 => dev
            .build_output_stream(
                &config,
                move |data: &mut [i16], _| {
                    let n = data.len() / channels;
                    let s = fill(n);
                    for i in 0..n {
                        for c in 0..channels {
                            data[i * channels + c] = (s[2 * i + (c & 1)] * 32767.0) as i16;
                        }
                    }
                },
                err,
                None,
            )
            .ok()?,
        _ => return None,
    };
    stream.play().ok()?;
    log::info!("zvuk: {} Hz, {} kanaly", config.sample_rate.0, channels);
    Some((stream, shared))
}

/// offline vykreslení do WAV (kontrola bez zvukové karty)
pub fn render_wav(path: &str, secs: f32, terrain: &crate::gen::Terrain, pos: glam::Vec3, amp: f32, wind: f32, leaves: f32) {
    let mut synth = Synth::new();
    let mut lis = Listener::new();
    let mut p = Params { master: 1.0, ..Default::default() };
    let block = 800; // 60 Hz
    let mut all: Vec<i16> = Vec::new();
    let mut buf = vec![0.0f32; block * 2];
    let mut t = 100.0;
    let mut evn = 0;
    while (all.len() / 2) < (secs * SR()) as usize {
        lis.step(terrain, pos, (1.0, 0.0), t, block as f32 / SR(), amp, wind, leaves, &mut p);
        evn += p.events.len();
        synth.update(&mut p);
        synth.render(&mut buf);
        all.extend(buf.iter().map(|x| (x * 32767.0) as i16));
        t += block as f32 / SR();
    }
    let mut f = Vec::new();
    let data_len = (all.len() * 2) as u32;
    f.extend(b"RIFF");
    f.extend((36 + data_len).to_le_bytes());
    f.extend(b"WAVEfmt ");
    f.extend(16u32.to_le_bytes());
    f.extend(1u16.to_le_bytes());
    f.extend(2u16.to_le_bytes());
    f.extend(48000u32.to_le_bytes());
    f.extend((48000u32 * 4).to_le_bytes());
    f.extend(4u16.to_le_bytes());
    f.extend(16u16.to_le_bytes());
    f.extend(b"data");
    f.extend(data_len.to_le_bytes());
    for s in all {
        f.extend(s.to_le_bytes());
    }
    std::fs::write(path, f).unwrap();
    println!("zvuk ulozen {path}: {secs} s, {evn} vln, {} bodu pobrezi", lis.shore.len());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kroky_a_naraz_zni_a_jsou_konecne() {
        for kind in 0..7u8 {
            let mut s = Synth::new();
            let mut p = Params { master: 1.0, ..Default::default() };
            p.impacts.push(Impact { kind, gain: 0.6, pan: 0.0, delay: 0.0 });
            s.update(&mut p);
            let mut buf = vec![0.0f32; 48000];
            s.render(&mut buf);
            let e: f32 = buf.iter().map(|x| x * x).sum();
            assert!(buf.iter().all(|x| x.is_finite()), "druh {kind}");
            assert!(e > 1e-4, "druh {kind} je ticho ({e})");
            assert!(buf.iter().all(|x| x.abs() <= 1.0));
        }
    }
}
