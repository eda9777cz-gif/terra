//! Simulace příboje u hráče: mělká voda (shallow water) na mřížce 256 × 256 po 10 cm (okno 25,6 m),
//! nad skutečným terénem, balvany a deformovaným pískem.
//!
//! - Proudění: metoda virtuálních trubek (O'Brien & Hodgins 1995, Mei et al. 2007) – hladina se
//!   vyrovnává tokem mezi sousedními buňkami, tření dna roste v tenké vrstvě, voda se vsakuje do suchého
//!   písku (~0,2 mm/s). Vlny přicházejí z hlubší vody, kde je hladina řízena stejnou fází příboje jako
//!   vizuál na volném moři (scene.wgsl, waterH), a dál se šíří, zvedají a dobíhají po pláži samy.
//! - Pěna: vzniká na čele vlny (rychlý vzestup hladiny) a v rychlém proudění, unáší se proudem a rozpadá.
//! - Mokrý písek: zmokne pod vodou a pomalu osychá.
//! - Písek (sediment): proud nad prahovou rychlostí (~0,25 m/s, Shields) unáší písek úměrně
//!   kvadrátu nadbytečné rychlosti, kde proud zpomalí (za balvanem, na konci náběhu), se usadí; navíc se
//!   dno pod proudící vodou vyrovnává (sklon). Změny se zapisují do mapy deformace písku – vznikají
//!   stopy proudění za kameny, rozmývají se otisky a krátery.

use crate::gen::Terrain;
use crate::sand::Sand;
use glam::Vec3;

pub const M: usize = 256;
pub const D: f32 = 0.1;
const G: f32 = 9.81;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SurfU {
    /// x, y = buňka středu okna, z = velikost buňky, w = M (0 = simulace neaktivní)
    pub window: [f32; 4],
}

pub struct Surf {
    center: (i64, i64),
    /// statická výška dna (terén + balvany); NaN = ještě nespočteno
    b0: Vec<f32>,
    b: Vec<f32>,
    /// výška samotného terénu (bez balvanů) – shader počítá hladinu od terénu
    tb: Vec<f32>,
    pub h: Vec<f32>,
    f: [Vec<f32>; 4], // toky ven: -x, +x, -z, +z (m³/s)
    ux: Vec<f32>,
    uz: Vec<f32>,
    eta_prev: Vec<f32>,
    pub foam: Vec<f32>,
    pub wet: Vec<f32>,
    pub sed: Vec<f32>,
    tmp: Vec<f32>,
    /// nahromaděné změny dna (zapisují se do písku po dávkách)
    bed: Vec<f32>,
    bed_t: f32,
    adv_f: Vec<f32>,
    adv_s: Vec<f32>,
    tgt: Vec<f32>,
    fw: Vec<f32>,
    /// buňky v pásmu příboje (simulované)
    band: Vec<u32>,
    /// šum fáze příboje a vzdálenost od okraje okna pro buňky pásma (statické do posunu okna)
    nz: Vec<f32>,
    edge_w: Vec<f32>,
    env: Vec<f32>,
    pub active: bool,
    /// RGBA32F data pro GPU: hloubka, pěna, mokrost, sediment
    pub gpu: Vec<[f32; 4]>,
}

/// sdílený ukazatel pro paralelní smyčky (každé vlákno zapisuje jen do svých buněk)
#[derive(Clone, Copy)]
struct P(*mut f32);
unsafe impl Send for P {}
unsafe impl Sync for P {}
impl P {
    #[inline(always)]
    unsafe fn r(&self, i: usize) -> f32 {
        unsafe { *self.0.add(i) }
    }
    #[inline(always)]
    unsafe fn w(&self, i: usize, v: f32) {
        unsafe { *self.0.add(i) = v }
    }
}

fn threads() -> usize {
    static T: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *T.get_or_init(|| std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(1, 6))
}

/// rozdělí buňky pásma mezi vlákna
fn par(band: &[u32], f: impl Fn(usize) + Sync) {
    let t = threads();
    if t <= 1 || band.len() < 4096 {
        for &i in band {
            f(i as usize);
        }
        return;
    }
    let chunk = band.len() / t + 1;
    std::thread::scope(|s| {
        for ch in band.chunks(chunk) {
            let f = &f;
            s.spawn(move || {
                for &i in ch {
                    f(i as usize);
                }
            });
        }
    });
}

fn wrap(c: i64) -> usize {
    c.rem_euclid(M as i64) as usize
}

/// stejná funkce jako příboj v waterH (bez jemných vln z FFT)
#[allow(dead_code)]
pub fn surf_eta(x: f32, z: f32, b0: f32, t: f32, amp: f32) -> f32 {
    let depth = -b0;
    let ph = crate::audio::surf_phase(x, z, depth, t);
    let s = 0.5 + 0.5 * ph.sin();
    let env = (-depth.max(0.0) * 0.45).exp() * (-(-depth).max(0.0) * 2.4).exp();
    (0.12 + amp * 0.7) * env * s * s
}

impl Surf {
    pub fn new() -> Surf {
        let z = || vec![0.0f32; M * M];
        Surf {
            center: (i64::MIN / 4, 0),
            b0: vec![f32::NAN; M * M],
            b: z(),
            tb: z(),
            h: z(),
            f: [z(), z(), z(), z()],
            ux: z(),
            uz: z(),
            eta_prev: z(),
            foam: z(),
            wet: z(),
            sed: z(),
            tmp: z(),
            bed: z(),
            bed_t: 0.0,
            adv_f: Vec::new(),
            adv_s: Vec::new(),
            tgt: z(),
            fw: z(),
            band: Vec::new(),
            nz: z(),
            edge_w: z(),
            env: z(),
            active: false,
            gpu: vec![[0.0; 4]; M * M],
        }
    }

    pub fn uniform(&self) -> SurfU {
        SurfU { window: [self.center.0 as f32, self.center.1 as f32, D, if self.active { M as f32 } else { 0.0 }] }
    }

    fn cell_of(&self, i: usize) -> (i64, i64) {
        // absolutní buňka pro index toroidu (nejbližší ke středu)
        let (x, z) = ((i % M) as i64, (i / M) as i64);
        let half = (M / 2) as i64;
        let fx = self.center.0 - half + (x - (self.center.0 - half)).rem_euclid(M as i64);
        let fz = self.center.1 - half + (z - (self.center.1 - half)).rem_euclid(M as i64);
        (fx, fz)
    }

    fn recenter(&mut self, terrain: &Terrain, pos: Vec3) {
        let c = ((pos.x / D).floor() as i64, (pos.z / D).floor() as i64);
        if c == self.center {
            return;
        }
        let half = (M / 2) as i64;
        let (ox, oz) = self.center;
        let far = (c.0 - ox).abs() >= M as i64 || (c.1 - oz).abs() >= M as i64;
        // buňky, které z okna vypadly (a do něj vstoupily), vynulovat
        for i in 0..M * M {
            let (x, z) = ((i % M) as i64, (i / M) as i64);
            let old_x = ox - half + (x - (ox - half)).rem_euclid(M as i64);
            let old_z = oz - half + (z - (oz - half)).rem_euclid(M as i64);
            let new_x = c.0 - half + (x - (c.0 - half)).rem_euclid(M as i64);
            let new_z = c.1 - half + (z - (c.1 - half)).rem_euclid(M as i64);
            if far || old_x != new_x || old_z != new_z {
                self.b0[i] = f32::NAN;
                self.h[i] = 0.0;
                for k in 0..4 {
                    self.f[k][i] = 0.0;
                }
                self.foam[i] = 0.0;
                self.gpu[i] = [0.0; 4];
                self.bed[i] = 0.0;
                self.wet[i] = 0.0;
                self.sed[i] = 0.0;
                self.ux[i] = 0.0;
                self.uz[i] = 0.0;
            }
        }
        self.center = c;
        // dopočítat dno a pásmo příboje
        let mut lo = f32::MAX;
        let mut hi = f32::MIN;
        self.band.clear();
        for i in 0..M * M {
            let (cx, cz) = self.cell_of(i);
            if self.b0[i].is_nan() {
                let (x, z) = ((cx as f32 + 0.5) * D, (cz as f32 + 0.5) * D);
                self.b0[i] = terrain.ground_at(x, z);
                self.tb[i] = terrain.height_at(x, z);
                // počáteční stav: klidná hladina
                self.h[i] = (-self.b0[i]).max(0.0);
                self.eta_prev[i] = self.b0[i] + self.h[i];
            }
            let b = self.b0[i];
            lo = lo.min(b);
            hi = hi.max(b);
            if b > -1.0 && b < 1.4 {
                self.band.push(i as u32);
                let (x, z) = ((cx as f32 + 0.5) * D, (cz as f32 + 0.5) * D);
                self.nz[i] = crate::audio::noise2(x * 0.045, z * 0.045) * 7.0;
                let e = (half - 1 - (cx - c.0).abs()).min(half - 1 - (cz - c.1).abs()) as f32;
                self.edge_w[i] = (1.0 - e / 6.0).clamp(0.0, 1.0);
                let depth = -b;
                self.env[i] = (-depth.max(0.0) * 0.45).exp() * (-(-depth).max(0.0) * 2.4).exp();
            }
        }
        self.active = lo < 0.0 && hi > 0.05 && !self.band.is_empty() && std::env::var("TERRA_NO_SURF").is_err();
    }

    /// krok simulace; `t` = čas vizuálu (s), `amp` = amplituda vln, `rain` = vlhkost od deště
    pub fn step(&mut self, terrain: &Terrain, sand: &mut Sand, pos: Vec3, t: f32, dt: f32, amp: f32, rain: f32) {
        self.recenter(terrain, pos);
        if !self.active {
            return;
        }
        // dno = statické + deformace písku (průměr 4×4 buněk písku ~ střed buňky)
        let sk = (D / crate::sand::CELL).round() as i64;
        for &ii in &self.band {
            let i = ii as usize;
            let (cx, cz) = self.cell_of(i);
            let s = sand.get(cx * sk + sk / 2, cz * sk + sk / 2);
            self.b[i] = self.b0[i] + s;
        }
        let n = ((dt / 0.009).ceil() as usize).clamp(1, 6);
        let h_dt = dt / n as f32;
        let d2 = D * D;
        // okrajové podmínky: hlubší voda a okraj okna řízené analytickým příbojem (cíl 1× za snímek)
        let a0 = 0.12 + amp * 0.7;
        {
            let (tg, fw) = (P(self.tgt.as_mut_ptr()), P(self.fw.as_mut_ptr()));
            let (b0p, bp, ew, nz, env) = (&self.b0, &self.b, &self.edge_w, &self.nz, &self.env);
            par(&self.band, |i| unsafe {
                let b0 = b0p[i];
                let w = ((-b0 - 0.6) / 0.35).clamp(0.0, 1.0).max(ew[i]);
                fw.w(i, w);
                if w > 0.0 {
                    // stejné jako surf_eta, se šumem z mezipaměti
                    let ph = -b0 * 1.05 + t * 0.85 + nz[i];
                    let sv = 0.5 + 0.5 * ph.sin();
                    tg.w(i, (a0 * env[i] * sv * sv - bp[i]).max(0.0));
                }
            });
        }
        let forced: Vec<u32> = self.band.iter().cloned().filter(|&i| self.fw[i as usize] > 0.0).collect();
        for _ in 0..n {
            for &ii in &forced {
                let i = ii as usize;
                self.h[i] += (self.tgt[i] - self.h[i]) * (h_dt * 12.0 * self.fw[i]).min(1.0);
            }
            let (h, b, b0, wet) = (P(self.h.as_mut_ptr()), P(self.b.as_mut_ptr()), P(self.b0.as_mut_ptr()), P(self.wet.as_mut_ptr()));
            let fp = [P(self.f[0].as_mut_ptr()), P(self.f[1].as_mut_ptr()), P(self.f[2].as_mut_ptr()), P(self.f[3].as_mut_ptr())];
            let (ux, uz) = (P(self.ux.as_mut_ptr()), P(self.uz.as_mut_ptr()));
            // toky (virtuální trubky); každé vlákno zapisuje jen toky svých buněk
            par(&self.band, |i| unsafe {
                let (x, z) = (i % M, i / M);
                let nb = [z * M + (x + M - 1) % M, z * M + (x + 1) % M, ((z + M - 1) % M) * M + x, ((z + 1) % M) * M + x];
                let hi = h.r(i);
                if hi <= 0.0 {
                    // suchá buňka nic nevytéká (přítok počítají mokří sousedé)
                    for k in 0..4 {
                        fp[k].w(i, 0.0);
                    }
                    return;
                }
                let eta = b.r(i) + hi;
                // tření dna: tenká vrstva se brzdí silně (Manning, zjednodušeně)
                let damp = 1.0 / (1.0 + h_dt * (0.4 + 0.004 / hi.max(0.002)));
                let mut sum = 0.0;
                let mut fk = [0.0f32; 4];
                for k in 0..4 {
                    let j = nb[k];
                    let bj0 = b0.r(j);
                    let bj = if bj0.is_nan() { 10.0 } else if bj0 > -1.0 && bj0 < 1.4 { b.r(j) } else { bj0 };
                    let etaj = bj + h.r(j);
                    fk[k] = (fp[k].r(i) * damp + h_dt * G * D * (eta - etaj)).max(0.0);
                    sum += fk[k];
                }
                let kmax = if sum > 0.0 { (hi * d2 / (sum * h_dt)).min(1.0) } else { 1.0 };
                for k in 0..4 {
                    fp[k].w(i, fk[k] * kmax);
                }
            });
            // objem (každé vlákno zapisuje jen hloubku a rychlost svých buněk)
            par(&self.band, |i| unsafe {
                let (x, z) = (i % M, i / M);
                let l = z * M + (x + M - 1) % M;
                let r = z * M + (x + 1) % M;
                let dn = ((z + M - 1) % M) * M + x;
                let up = ((z + 1) % M) * M + x;
                let inflow = fp[1].r(l) + fp[0].r(r) + fp[3].r(dn) + fp[2].r(up);
                let out = fp[0].r(i) + fp[1].r(i) + fp[2].r(i) + fp[3].r(i);
                let mut hn = h.r(i) + h_dt * (inflow - out) / d2;
                // vsakování do suchého písku nad hladinou
                if b0.r(i) > 0.0 {
                    hn -= h_dt * 2.0e-4 * (1.0 - 0.8 * wet.r(i));
                }
                let hn = hn.max(0.0);
                h.w(i, hn);
                let hm = hn.max(0.005);
                ux.w(i, 0.5 * (fp[1].r(l) - fp[0].r(i) + fp[1].r(i) - fp[0].r(r)) / (D * hm));
                uz.w(i, 0.5 * (fp[3].r(dn) - fp[2].r(i) + fp[3].r(i) - fp[2].r(up)) / (D * hm));
            });
        }
        // pěna, mokrost, sediment (jednou za snímek)
        let foam_src = &mut self.tmp;
        for &ii in &self.band {
            let i = ii as usize;
            let eta = self.b[i] + self.h[i];
            let rise = (eta - self.eta_prev[i]) / dt.max(1e-4);
            self.eta_prev[i] = eta;
            let hi = self.h[i];
            let sp = (self.ux[i] * self.ux[i] + self.uz[i] * self.uz[i]).sqrt();
            let mut f = 0.0;
            if hi > 0.005 {
                // čelo vlny (vrtání vzduchu do vody) a turbulentní proud
                f = (rise - 0.08).max(0.0) * 8.0 + (sp - 0.9).max(0.0) * 1.2;
                // čelo dobíhající vody: tenká rychlá vrstva strhává vzduch (pěnová čára)
                if hi < 0.04 && sp > 0.35 {
                    f += (sp - 0.35) * 2.5;
                }
            }
            foam_src[i] = f;
            self.wet[i] = if hi > 0.002 { 1.0 } else { (self.wet[i] - dt / 150.0).max(rain) };
        }
        // advekce (semi-lagrangeovsky) pěny a sedimentu
        self.advect(dt);
        for &ii in &self.band {
            let i = ii as usize;
            let hi = self.h[i];
            let decay = if hi > 0.005 { 1.0 / 7.0 } else { 1.0 / 1.5 };
            self.foam[i] = ((self.foam[i] + self.tmp[i] * dt) * (1.0 - dt * decay)).clamp(0.0, 1.0);
        }
        // eroze / usazování
        let sk2 = sk;
        {
            let (sed, bed) = (P(self.sed.as_mut_ptr()), P(self.bed.as_mut_ptr()));
            let (hh, ux, uz, b0, bb) = (&self.h, &self.ux, &self.uz, &self.b0, &self.b);
            par(&self.band, |i| unsafe {
                let hi = hh[i];
                let sp = (ux[i] * ux[i] + uz[i] * uz[i]).sqrt();
                let cap = if hi > 0.003 { 0.0015 * (sp - 0.25).max(0.0).powi(2) * (hi / 0.05).min(1.0) } else { 0.0 };
                let s = sed.r(i);
                let mut dz = 0.0;
                if cap > s {
                    let e = ((cap - s) * 0.6 * dt).min(0.002);
                    dz -= e;
                    sed.w(i, s + e);
                } else if s > 0.0 {
                    let dpos = (s - cap) * (if hi > 0.003 { 1.5 } else { 4.0 }) * dt;
                    dz += dpos;
                    sed.w(i, s - dpos);
                }
                // vyrovnávání dna pod proudící vodou (svahový transport)
                if hi > 0.003 && sp > 0.15 {
                    let (x, z) = (i % M, i / M);
                    let nb = [z * M + (x + M - 1) % M, z * M + (x + 1) % M, ((z + M - 1) % M) * M + x, ((z + 1) % M) * M + x];
                    let mut lap = 0.0;
                    for &j in &nb {
                        if !b0[j].is_nan() && b0[j] > -1.0 && b0[j] < 1.4 {
                            lap += (bb[j] - b0[j]) - (bb[i] - b0[i]);
                        }
                    }
                    dz += lap * (0.15 * sp * dt).min(0.2);
                }
                bed.w(i, bed.r(i) + dz);
            });
        }
        self.bed_t += dt;
        if self.bed_t > 0.25 {
            self.bed_t = 0.0;
            for &ii in &self.band {
                let i = ii as usize;
                let dz = self.bed[i];
                if dz.abs() > 4e-5 {
                    self.bed[i] = 0.0;
                    let (cx, cz) = self.cell_of(i);
                    // rozprostřít stanovým filtrem na 8×8 buněk písku (hladce, bez schodů po 10 cm;
                    // součet vah = 16 jako u 4×4, objem se zachová)
                    let w = [0.125f32, 0.375, 0.625, 0.875, 0.875, 0.625, 0.375, 0.125];
                    let (sx, sz) = (cx * sk2 - sk2 / 2 * 2 + sk2 / 2, cz * sk2 - sk2 / 2 * 2 + sk2 / 2);
                    for a in 0..8 {
                        for c in 0..8 {
                            sand.add(sx + a as i64, sz + c as i64, dz * w[a] * w[c]);
                        }
                    }
                }
            }
        }
        // data pro GPU
        for &ii in &self.band {
            let i = ii as usize;
            // hladina nad terénem (nad balvanem včetně jeho výšky)
            let hh = self.h[i];
            let boulder = self.b0[i] - self.tb[i] > 0.05;
            // v půdorysu balvanu: hladina aspoň na úrovni moře (jinak by v ní u balvanu vznikla „díra“)
            let r = if boulder {
                let level = if hh > 0.025 { hh + self.b0[i] } else { 0.0 };
                (level - self.tb[i]).max(0.0)
            } else {
                hh
            };
            self.gpu[i] = [r, self.foam[i], self.wet[i], (self.sed[i] * 400.0).min(1.0)];
        }
    }


    fn advect(&mut self, dt: f32) {
        let fo = std::mem::take(&mut self.foam);
        let se = std::mem::take(&mut self.sed);
        let mut nf = std::mem::take(&mut self.adv_f);
        let mut ns = std::mem::take(&mut self.adv_s);
        nf.resize(M * M, 0.0);
        ns.resize(M * M, 0.0);
        for &ii in &self.band {
            let i = ii as usize;
            let (u, v) = (self.ux[i], self.uz[i]);
            if (fo[i] < 1e-4 && se[i] < 1e-7) || u * u + v * v < 1e-6 {
                nf[i] = fo[i];
                ns[i] = se[i];
                continue;
            }
            let (x, z) = ((i % M) as f32, (i / M) as f32);
            let px = x - u * dt / D;
            let pz = z - v * dt / D;
            let (x0, z0) = (px.floor(), pz.floor());
            let (fx, fz) = (px - x0, pz - z0);
            let idx = |a: f32, b: f32| -> usize { wrap(b as i64) * M + wrap(a as i64) };
            let i00 = idx(x0, z0);
            let i10 = idx(x0 + 1.0, z0);
            let i01 = idx(x0, z0 + 1.0);
            let i11 = idx(x0 + 1.0, z0 + 1.0);
            let bl = |v: &Vec<f32>| (v[i00] * (1.0 - fx) + v[i10] * fx) * (1.0 - fz) + (v[i01] * (1.0 - fx) + v[i11] * fx) * fz;
            nf[i] = bl(&fo);
            ns[i] = bl(&se);
        }
        self.foam = nf;
        self.sed = ns;
        self.adv_f = fo;
        self.adv_s = se;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vlny_dobihaji_na_plaz_a_voda_se_zachova() {
        let t = Terrain::generate(7, 1024.0, 512);
        // najít místo na pobřeží
        let mut at = None;
        'o: for zi in 0..200 {
            for xi in 0..200 {
                let (x, z) = (-300.0 + xi as f32 * 3.0, -300.0 + zi as f32 * 3.0);
                if t.height_at(x, z).abs() < 0.05 && t.height_at(x + 8.0, z) < -0.8 {
                    at = Some(Vec3::new(x, 1.0, z));
                    break 'o;
                }
            }
        }
        let at = at.expect("pobrezi");
        let mut s = Surf::new();
        let mut sand = Sand::new();
        sand.recenter(at);
        let mut max_wet_up = 0.0f32;
        s.step(&t, &mut sand, at, 99.0, 1.0 / 60.0, 0.22, 0.0);
        let t0 = std::time::Instant::now();
        for k in 0..900 {
            s.step(&t, &mut sand, at, 100.0 + k as f32 / 60.0, 1.0 / 60.0, 0.22, 0.0);
            for &ii in &s.band {
                let i = ii as usize;
                if s.h[i] > 0.005 {
                    max_wet_up = max_wet_up.max(s.b0[i]);
                }
                assert!(s.h[i].is_finite() && s.h[i] < 3.0, "nestabilni simulace");
            }
        }
        eprintln!("prumer {:.2} ms/krok, pasmo {} bunek, nabeh {:.2} m, max pena {:.2}, mokro {:.0}",
            t0.elapsed().as_secs_f32() * 1000.0 / 900.0, s.band.len(), max_wet_up,
            s.foam.iter().cloned().fold(0.0, f32::max), s.wet.iter().filter(|&&w| w > 0.5).count());
        assert!(s.active);
        // náběh vln nad klidovou hladinu
        assert!(max_wet_up > 0.05, "vlny nedobihaji: {max_wet_up}");
    }
}
