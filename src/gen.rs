//! terra-gen: procedurální generování ostrova.
//! Tektonická základna (šum + ostrovní maska) -> hydraulická eroze kapkami -> zjemnění a balvany.
//! Výstup: výšková mapa (m) a maska skály (0..1) ve sdíleném stavu světa.

use crate::math::{fbm2, hash2, smoothstep};

pub struct Terrain {
    /// Strana světa v metrech (svět je čtverec se středem v počátku).
    pub size: f32,
    /// Rozlišení mřížky (n x n vzorků).
    pub n: usize,
    /// Výška v metrech, hladina moře = 0.
    pub height: Vec<f32>,
    /// Maska skály/balvanů 0..1 (materiál pro renderer, později i pro audio a fyziku).
    pub rock: Vec<f32>,
}

impl Terrain {
    pub fn texel(&self) -> f32 {
        self.size / self.n as f32
    }

    fn idx(&self, x: usize, z: usize) -> usize {
        z * self.n + x
    }

    /// Bilineárně interpolovaná výška ve světových souřadnicích (sdíleno s fyzikou hráče).
    pub fn height_at(&self, x: f32, z: f32) -> f32 {
        let n = self.n as f32;
        let gx = (x / self.size + 0.5) * n - 0.5;
        let gz = (z / self.size + 0.5) * n - 0.5;
        if gx < 0.0 || gz < 0.0 || gx >= n - 1.0 || gz >= n - 1.0 {
            return -30.0;
        }
        let (ix, iz) = (gx.floor() as usize, gz.floor() as usize);
        let (fx, fz) = (gx - ix as f32, gz - iz as f32);
        let h00 = self.height[self.idx(ix, iz)];
        let h10 = self.height[self.idx(ix + 1, iz)];
        let h01 = self.height[self.idx(ix, iz + 1)];
        let h11 = self.height[self.idx(ix + 1, iz + 1)];
        let a = h00 + (h10 - h00) * fx;
        let b = h01 + (h11 - h01) * fx;
        a + (b - a) * fz
    }

    /// Maska skály v bodě (nejbližší buňka).
    pub fn rock_at(&self, x: f32, z: f32) -> f32 {
        let n = self.n as f32;
        let gx = ((x / self.size + 0.5) * n) as isize;
        let gz = ((z / self.size + 0.5) * n) as isize;
        if gx < 0 || gz < 0 || gx >= self.n as isize || gz >= self.n as isize {
            return 0.0;
        }
        self.rock[self.idx(gx as usize, gz as usize)]
    }

    /// Vygeneruje ostrov. `seed` mění tvar, rozlišení `n` je finální mřížka.
    pub fn generate(seed: u32, size: f32, n: usize) -> Terrain {
        let t0 = std::time::Instant::now();
        // 1) Základní tvar v hrubším rozlišení (eroze je drahá, běží na 1/2 rozlišení).
        let nc = n / 2;
        let cell = size / nc as f32;
        let s = seed as f32 * 17.13;
        let mut h = vec![0.0f32; nc * nc];
        for z in 0..nc {
            for x in 0..nc {
                let wx = (x as f32 + 0.5) * cell - size * 0.5;
                let wz = (z as f32 + 0.5) * cell - size * 0.5;
                h[z * nc + x] = base_height(wx, wz, s);
            }
        }
        // 2) Hydraulická eroze kapkami (Mei/Beyer styl): sediment, vymílání, ukládání.
        erode(&mut h, nc, cell, seed, 220_000);

        // 3) Převzorkování na plné rozlišení + jemný detail + balvany v příbojové zóně.
        let mut terrain = Terrain {
            size,
            n,
            height: vec![0.0; n * n],
            rock: vec![0.0; n * n],
        };
        let texel = size / n as f32;
        for z in 0..n {
            for x in 0..n {
                let gx = (x as f32 + 0.5) / 2.0 - 0.5;
                let gz = (z as f32 + 0.5) / 2.0 - 0.5;
                let v = bilinear(&h, nc, gx, gz);
                let wx = (x as f32 + 0.5) * texel - size * 0.5;
                let wz = (z as f32 + 0.5) * texel - size * 0.5;
                // jemné vlnky a nerovnosti, slabší na pláži
                let detail = (fbm2(wx * 0.09 + s, wz * 0.09 - s, 3) - 0.5) * 0.35;
                let w = smoothstep(0.5, 4.0, v);
                terrain.height[z * n + x] = v + detail * (0.25 + 0.75 * w);
            }
        }
        place_boulders(&mut terrain, seed);
        log::info!(
            "teren {}x{} vygenerovan za {:.2} s",
            n,
            n,
            t0.elapsed().as_secs_f32()
        );
        terrain
    }
}

/// Tvar ostrova: zdeformovaná vzdálenost od středu -> profil pláž/kopec/šelf.
fn base_height(x: f32, z: f32, s: f32) -> f32 {
    let warp_x = (fbm2(x * 0.004 + s, z * 0.004, 4) - 0.5) * 140.0;
    let warp_z = (fbm2(x * 0.004 - 31.7, z * 0.004 + s, 4) - 0.5) * 140.0;
    let d = ((x + warp_x).powi(2) + (z + warp_z).powi(2)).sqrt();
    let r = 190.0; // poloměr ostrova v m
    let t = 1.0 - d / r; // >0 uvnitř ostrova
    let hills = fbm2(x * 0.012 + s, z * 0.012 - s, 5);
    if t < 0.0 {
        // podmořský šelf: pozvolna do -6 m, pak sráz do -30 m
        let shelf = -0.4 + t * 18.0;
        let deep = -6.0 + (t + 0.33) * 60.0;
        shelf.max(-6.0).min(0.0).min(if t < -0.33 { deep } else { 0.0 }).max(-30.0)
    } else {
        // pláž (0..~2.5 m), vnitrozemí s kopci do ~24 m
        let beach = t * 14.0;
        let inland = smoothstep(0.12, 0.6, t);
        beach.min(2.6) + inland * (6.0 + hills * 20.0) - 0.4
    }
}

fn bilinear(h: &[f32], n: usize, gx: f32, gz: f32) -> f32 {
    let gx = gx.clamp(0.0, (n - 1) as f32 - 0.001);
    let gz = gz.clamp(0.0, (n - 1) as f32 - 0.001);
    let (ix, iz) = (gx as usize, gz as usize);
    let (fx, fz) = (gx - ix as f32, gz - iz as f32);
    let a = h[iz * n + ix] + (h[iz * n + ix + 1] - h[iz * n + ix]) * fx;
    let b = h[(iz + 1) * n + ix] + (h[(iz + 1) * n + ix + 1] - h[(iz + 1) * n + ix]) * fx;
    a + (b - a) * fz
}

fn erode(h: &mut [f32], n: usize, cell: f32, seed: u32, drops: u32) {
    let inertia = 0.05;
    let capacity = 4.0;
    let deposition = 0.3;
    let erosion = 0.3;
    let evaporation = 0.015;
    let gravity = 4.0;
    let min_slope = 0.01;
    let max_steps = 64;
    let mut rng = seed.wrapping_mul(747796405).wrapping_add(2891336453);
    let mut rand = || {
        rng ^= rng << 13;
        rng ^= rng >> 17;
        rng ^= rng << 5;
        (rng as f32) / (u32::MAX as f32)
    };
    let grad = |h: &[f32], x: f32, z: f32| -> (f32, f32, f32) {
        let (ix, iz) = (x as usize, z as usize);
        let (fx, fz) = (x - ix as f32, z - iz as f32);
        let i = iz * n + ix;
        let (a, b, c, d) = (h[i], h[i + 1], h[i + n], h[i + n + 1]);
        let gx = (b - a) * (1.0 - fz) + (d - c) * fz;
        let gz = (c - a) * (1.0 - fx) + (d - b) * fx;
        let ht = a * (1.0 - fx) * (1.0 - fz) + b * fx * (1.0 - fz) + c * (1.0 - fx) * fz + d * fx * fz;
        (gx / cell, gz / cell, ht)
    };
    for _ in 0..drops {
        let mut x = rand() * (n - 2) as f32;
        let mut z = rand() * (n - 2) as f32;
        let (mut dx, mut dz) = (0.0f32, 0.0f32);
        let (mut speed, mut water, mut sediment) = (1.0f32, 1.0f32, 0.0f32);
        for _ in 0..max_steps {
            let (ix, iz) = (x as usize, z as usize);
            let (fx, fz) = (x - ix as f32, z - iz as f32);
            let (gx, gz, ht) = grad(h, x, z);
            if ht < -0.5 {
                // kapka dorazila do moře: uloží zbytek (vznik pláží)
                let i = iz * n + ix;
                h[i] += sediment * 0.04;
                break;
            }
            dx = dx * inertia - gx * (1.0 - inertia);
            dz = dz * inertia - gz * (1.0 - inertia);
            let len = (dx * dx + dz * dz).sqrt();
            if len < 1e-6 {
                break;
            }
            dx /= len;
            dz /= len;
            let nx = x + dx;
            let nz = z + dz;
            if nx < 1.0 || nz < 1.0 || nx >= (n - 2) as f32 || nz >= (n - 2) as f32 {
                break;
            }
            let (_, _, nh) = grad(h, nx, nz);
            let dh = nh - ht;
            let cap = (-dh).max(min_slope * cell) * speed * water * capacity;
            let i = iz * n + ix;
            if sediment > cap || dh > 0.0 {
                let amount = if dh > 0.0 { dh.min(sediment) } else { (sediment - cap) * deposition };
                sediment -= amount;
                h[i] += amount * (1.0 - fx) * (1.0 - fz);
                h[i + 1] += amount * fx * (1.0 - fz);
                h[i + n] += amount * (1.0 - fx) * fz;
                h[i + n + 1] += amount * fx * fz;
            } else {
                let amount = ((cap - sediment) * erosion).min(-dh);
                sediment += amount;
                h[i] -= amount * (1.0 - fx) * (1.0 - fz);
                h[i + 1] -= amount * fx * (1.0 - fz);
                h[i + n] -= amount * (1.0 - fx) * fz;
                h[i + n + 1] -= amount * fx * fz;
            }
            speed = (speed * speed + dh.abs() * gravity).sqrt().min(8.0);
            water *= 1.0 - evaporation;
            x = nx;
            z = nz;
        }
    }
}

/// Balvany: zaoblené žulové bloky v příbojové zóně a na pláži (jako na referenčních záběrech).
fn place_boulders(t: &mut Terrain, seed: u32) {
    let n = t.n;
    let texel = t.texel();
    let mut placed = 0;
    let mut k = 0u32;
    while placed < 260 && k < 40_000 {
        k += 1;
        let rx = hash2(k as f32 * 1.37, seed as f32 + 0.5);
        let rz = hash2(k as f32 * 2.11 + 9.0, seed as f32 * 3.3);
        let wx = (rx - 0.5) * t.size * 0.8;
        let wz = (rz - 0.5) * t.size * 0.8;
        let h0 = t.height_at(wx, wz);
        // hlavně mezi -1.5 m a +1.2 m (příbojová zóna), méně na pláži a v mělčině
        let zone = smoothstep(-2.2, -1.0, h0) * (1.0 - smoothstep(1.0, 2.5, h0));
        if hash2(k as f32 * 5.7, 3.1) > zone * 0.9 {
            continue;
        }
        placed += 1;
        let size_r = hash2(k as f32 * 0.77, 11.0);
        let radius = 0.6 + size_r * size_r * 3.4; // 0.6 .. 4 m
        let elong = 0.7 + hash2(k as f32, 4.4) * 0.6;
        let ang = hash2(k as f32, 8.8) * 6.283;
        let (ca, sa) = (ang.cos(), ang.sin());
        let height_r = radius * (0.55 + hash2(k as f32, 2.2) * 0.35);
        let r_cells = (radius * 1.5 / texel) as i32 + 2;
        let cx = ((wx / t.size + 0.5) * n as f32) as i32;
        let cz = ((wz / t.size + 0.5) * n as f32) as i32;
        for dz in -r_cells..=r_cells {
            for dx in -r_cells..=r_cells {
                let x = cx + dx;
                let z = cz + dz;
                if x < 0 || z < 0 || x >= n as i32 || z >= n as i32 {
                    continue;
                }
                let px = dx as f32 * texel;
                let pz = dz as f32 * texel;
                let lx = (px * ca + pz * sa) / (radius * elong);
                let lz = (-px * sa + pz * ca) / radius;
                // zvlněný okraj (Voronoi-like nepravidelnost)
                let wob = 1.0 + (fbm2(lx * 2.0 + k as f32, lz * 2.0, 2) - 0.5) * 0.35;
                let d2 = (lx * lx + lz * lz) / (wob * wob);
                if d2 >= 1.0 {
                    continue;
                }
                let dome = (1.0 - d2).powf(0.6) * height_r;
                let i = z as usize * n + x as usize;
                let base = h0 - 0.35 * radius * 0.4; // částečně zapadlý do písku
                let top = base + dome;
                if top > t.height[i] {
                    t.height[i] = top;
                    t.rock[i] = t.rock[i].max(smoothstep(1.0, 0.75, d2));
                }
            }
        }
    }
}

/// Kokosová palma (instance pro renderer, později entita ekosystému s růstem).
#[derive(Clone, Copy)]
pub struct Palm {
    pub base: [f32; 3],
    pub height: f32,
    /// náklon koruny (vodorovný posun vrcholu / výška)
    pub lean: [f32; 2],
    pub seed: f32,
    pub frond: f32,
}

pub const PALM_GRID: usize = 32;
pub const PALM_CELL: f32 = 32.0;
pub const PALM_PER_CELL: usize = 7;

/// Rozmístí palmy na písku a v trávě (výška 1.3-12 m, mírný svah), náklon k moři a po větru.
pub fn place_palms(t: &Terrain, seed: u32) -> Vec<Palm> {
    let mut palms: Vec<Palm> = Vec::new();
    let mut k = 0u32;
    while palms.len() < 240 && k < 60_000 {
        k += 1;
        let x = (hash2(k as f32 * 3.17, seed as f32 + 7.0) - 0.5) * 520.0;
        let z = (hash2(k as f32 * 1.91 + 5.0, seed as f32 * 1.7) - 0.5) * 520.0;
        let h = t.height_at(x, z);
        if !(1.3..12.0).contains(&h) {
            continue;
        }
        let e = 1.0;
        let gx = t.height_at(x + e, z) - t.height_at(x - e, z);
        let gz = t.height_at(x, z + e) - t.height_at(x, z - e);
        let slope = (gx * gx + gz * gz).sqrt() / (2.0 * e);
        if slope > 0.35 {
            continue;
        }
        // shluky: hustota podle šumu, víc u pláže
        let dens = fbm2(x * 0.02 + 40.0, z * 0.02, 3) * (1.2 - smoothstep(3.0, 12.0, h) * 0.6);
        if hash2(k as f32, 9.9) > dens * 0.9 {
            continue;
        }
        if palms.iter().any(|p| (p.base[0] - x).powi(2) + (p.base[2] - z).powi(2) < 36.0) {
            continue;
        }
        // náklon: od svahu (k moři) + náhoda, staré palmy u pláže víc
        let gl = (gx * gx + gz * gz).sqrt().max(1e-4);
        let r = hash2(k as f32, 1.3);
        let amount = 0.08 + 0.25 * r * r + 0.15 * (1.0 - smoothstep(1.5, 5.0, h));
        let ang = (hash2(k as f32, 2.6) - 0.5) * 1.6;
        let (dx, dz) = (-gx / gl, -gz / gl);
        let (ca, sa) = (ang.cos(), ang.sin());
        let lean = [(dx * ca - dz * sa) * amount, (dx * sa + dz * ca) * amount];
        palms.push(Palm {
            base: [x, h - 0.15, z],
            height: 6.0 + hash2(k as f32, 4.2) * 7.0,
            lean,
            seed: hash2(k as f32, 6.1) * 6.283,
            frond: 3.4 + hash2(k as f32, 8.3) * 1.4,
        });
    }
    palms
}

/// Mřížka pro trasování: každá buňka = [počet, indexy...] (PALM_PER_CELL + 1 položek).
pub fn palm_grid(palms: &[Palm], world_size: f32) -> Vec<u32> {
    let mut cells = vec![0u32; PALM_GRID * PALM_GRID * (PALM_PER_CELL + 1)];
    let org = -world_size * 0.5;
    for (i, p) in palms.iter().enumerate() {
        let cx = p.base[0] + p.lean[0] * p.height * 0.5;
        let cz = p.base[2] + p.lean[1] * p.height * 0.5;
        let r = p.height * 0.55 + p.frond + 0.5;
        let x0 = ((cx - r - org) / PALM_CELL).floor().max(0.0) as usize;
        let x1 = ((cx + r - org) / PALM_CELL).floor().min(PALM_GRID as f32 - 1.0) as usize;
        let z0 = ((cz - r - org) / PALM_CELL).floor().max(0.0) as usize;
        let z1 = ((cz + r - org) / PALM_CELL).floor().min(PALM_GRID as f32 - 1.0) as usize;
        for z in z0..=z1 {
            for x in x0..=x1 {
                let b = (z * PALM_GRID + x) * (PALM_PER_CELL + 1);
                let n = cells[b] as usize;
                if n < PALM_PER_CELL {
                    cells[b + 1 + n] = i as u32;
                    cells[b] += 1;
                }
            }
        }
    }
    cells
}
