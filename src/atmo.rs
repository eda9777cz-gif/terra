//! terra-atmo: poloha slunce a měsíce, barva přímého světla a ambient z oblohy.
//! Jednotky: osvětlení v luxech, jas v cd/m² (shader počítá ve stejných jednotkách).

use glam::Vec3;

pub const EARTH_R: f32 = 6_360_000.0;
pub const ATMO_R: f32 = 6_420_000.0;
pub const RAYLEIGH: Vec3 = Vec3::new(5.802e-6, 13.558e-6, 33.1e-6);
pub const RAYLEIGH_H: f32 = 8000.0;
pub const MIE_S: f32 = 3.996e-6;
pub const MIE_E: f32 = 4.44e-6;
pub const MIE_H: f32 = 1200.0;
pub const OZONE: Vec3 = Vec3::new(0.650e-6, 1.881e-6, 0.085e-6);
/// Sluneční osvětlení nad atmosférou (lux).
pub const SUN_E0: f32 = 128_000.0;
/// Osvětlení od Měsíce v úplňku nad atmosférou (lux).
pub const MOON_E0: f32 = 0.32;

/// Herní kalendář: den v roce + čas dne -> směr slunce a měsíce.
pub struct Sky {
    pub latitude_deg: f32,
    pub day_of_year: f32,
    /// hodiny 0..24
    pub time_of_day: f32,
    pub sun_dir: Vec3,
    pub moon_dir: Vec3,
    pub moon_phase: f32,
    pub sun_e: Vec3,
    pub moon_e: Vec3,
    pub sky_ambient: Vec3,
}

impl Sky {
    pub fn new(latitude_deg: f32, day_of_year: f32, time_of_day: f32) -> Self {
        let mut s = Sky {
            latitude_deg,
            day_of_year,
            time_of_day,
            sun_dir: Vec3::Y,
            moon_dir: -Vec3::Y,
            moon_phase: 1.0,
            sun_e: Vec3::ZERO,
            moon_e: Vec3::ZERO,
            sky_ambient: Vec3::ZERO,
        };
        s.update(0.0);
        s
    }

    /// Posun času (hodiny) a přepočet světel. `cloud` = pokrytí oblohy 0..1.
    pub fn advance(&mut self, hours: f32, cloud: f32) {
        self.time_of_day += hours;
        while self.time_of_day >= 24.0 {
            self.time_of_day -= 24.0;
            self.day_of_year = (self.day_of_year + 1.0) % 365.0;
        }
        self.update(cloud);
    }

    fn update(&mut self, cloud: f32) {
        let lat = self.latitude_deg.to_radians();
        // deklinace slunce (aproximace Cooper)
        let decl = (23.44f32).to_radians()
            * ((360.0 / 365.0) * (self.day_of_year + 284.0)).to_radians().sin();
        let hour_angle = ((self.time_of_day - 12.0) * 15.0).to_radians();
        self.sun_dir = celestial(lat, decl, hour_angle);
        // Měsíc: synodický měsíc 29.53 d, zjednodušená dráha v rovině ekliptiky
        let lunar_age = (self.day_of_year + self.time_of_day / 24.0) % 29.53;
        let phase_angle = lunar_age / 29.53 * std::f32::consts::TAU;
        self.moon_phase = 0.5 * (1.0 - phase_angle.cos()); // osvětlená část disku
        let moon_ha = hour_angle - phase_angle;
        let moon_decl = decl * phase_angle.cos() + 5.1f32.to_radians() * (phase_angle * 0.9).sin();
        self.moon_dir = celestial(lat, moon_decl, moon_ha);

        let sun_t = transmittance_to_space(self.sun_dir);
        let horizon = smooth_horizon(self.sun_dir.y);
        let cloud_dim = 1.0 - 0.75 * cloud;
        self.sun_e = sun_t * SUN_E0 * horizon * cloud_dim;
        let moon_t = transmittance_to_space(self.moon_dir);
        let moon_frac = self.moon_phase.powf(1.5); // opoziční efekt: úplněk výrazně jasnější
        self.moon_e = moon_t
            * MOON_E0
            * moon_frac
            * smooth_horizon(self.moon_dir.y)
            * Vec3::new(1.0, 0.96, 0.9)
            * cloud_dim;
        // ambient z oblohy: integrál jedno-rozptylové oblohy přes horní polokouli
        let amb = sky_irradiance(self.sun_dir) * SUN_E0 + sky_irradiance(self.moon_dir) * MOON_E0 * moon_frac;
        // noční základ (airglow + hvězdy) ~0.0008 lx
        let night = Vec3::new(0.0006, 0.0008, 0.0012);
        // mraky: ambient šedne a v zataženu slábne méně než přímé světlo
        let grey = Vec3::splat(amb.dot(Vec3::new(0.2126, 0.7152, 0.0722)));
        let amb_c = amb.lerp(grey * 1.1, cloud * 0.8) * (1.0 - 0.35 * cloud) + sun_t * SUN_E0 * horizon * 0.12 * cloud;
        self.sky_ambient = amb_c + night;
    }
}

fn smooth_horizon(y: f32) -> f32 {
    // sluneční disk zapadá za obzor plynule (disk 0.53°)
    crate::math::smoothstep(-0.01, 0.01, y)
}

/// Směr nebeského tělesa: x = východ, y = nahoru, z = jih.
fn celestial(lat: f32, decl: f32, ha: f32) -> Vec3 {
    let alt = (lat.sin() * decl.sin() + lat.cos() * decl.cos() * ha.cos()).asin();
    let az = (-ha.sin()).atan2(decl.tan() * lat.cos() - lat.sin() * ha.cos()); // od severu na východ
    Vec3::new(az.sin() * alt.cos(), alt.sin(), -az.cos() * alt.cos()).normalize()
}

fn ray_sphere_exit(o: Vec3, d: Vec3, r: f32) -> f32 {
    let b = o.dot(d);
    let c = o.dot(o) - r * r;
    let disc = b * b - c;
    if disc < 0.0 {
        return 0.0;
    }
    -b + disc.sqrt()
}

pub fn transmittance_to_space(dir: Vec3) -> Vec3 {
    let o = Vec3::new(0.0, EARTH_R + 2.0, 0.0);
    let d = if dir.y < -0.02 { Vec3::new(dir.x, -0.02, dir.z).normalize() } else { dir };
    let len = ray_sphere_exit(o, d, ATMO_R);
    let steps = 32;
    let dt = len / steps as f32;
    let mut od = Vec3::ZERO;
    for i in 0..steps {
        let p = o + d * ((i as f32 + 0.5) * dt);
        let h = (p.length() - EARTH_R).max(0.0);
        let rho_r = (-h / RAYLEIGH_H).exp();
        let rho_m = (-h / MIE_H).exp();
        let rho_o = (1.0 - (h - 25_000.0).abs() / 15_000.0).max(0.0);
        od += (RAYLEIGH * rho_r + Vec3::splat(MIE_E) * rho_m + OZONE * rho_o) * dt;
    }
    Vec3::new((-od.x).exp(), (-od.y).exp(), (-od.z).exp())
}

/// Ozáření vodorovné plochy oblohou na jednotku osvětlení nad atmosférou (jednoduchý rozptyl).
fn sky_irradiance(light: Vec3) -> Vec3 {
    let mut e = Vec3::ZERO;
    let n_az = 8;
    let n_el = 4;
    for ie in 0..n_el {
        let el = (ie as f32 + 0.5) / n_el as f32 * std::f32::consts::FRAC_PI_2;
        for ia in 0..n_az {
            let az = (ia as f32 + 0.5) / n_az as f32 * std::f32::consts::TAU;
            let d = Vec3::new(az.cos() * el.cos(), el.sin(), az.sin() * el.cos());
            let l = single_scatter(d, light);
            let d_omega = el.cos() * (std::f32::consts::FRAC_PI_2 / n_el as f32) * (std::f32::consts::TAU / n_az as f32);
            e += l * d.y * d_omega;
        }
    }
    // kompenzace mnohonásobného rozptylu (jednoduchý rozptyl podhodnocuje ambient ~1.6x)
    e * 1.6
}

fn single_scatter(dir: Vec3, light: Vec3) -> Vec3 {
    let o = Vec3::new(0.0, EARTH_R + 2.0, 0.0);
    let len = ray_sphere_exit(o, dir, ATMO_R).min(200_000.0);
    let steps = 12;
    let dt = len / steps as f32;
    let mu = dir.dot(light);
    let ph_r = 3.0 / (16.0 * std::f32::consts::PI) * (1.0 + mu * mu);
    let g = 0.8f32;
    let ph_m = 3.0 / (8.0 * std::f32::consts::PI) * ((1.0 - g * g) * (1.0 + mu * mu))
        / ((2.0 + g * g) * (1.0 + g * g - 2.0 * g * mu).powf(1.5));
    let mut od = Vec3::ZERO;
    let mut sum = Vec3::ZERO;
    for i in 0..steps {
        let p = o + dir * ((i as f32 + 0.5) * dt);
        let h = (p.length() - EARTH_R).max(0.0);
        let rho_r = (-h / RAYLEIGH_H).exp();
        let rho_m = (-h / MIE_H).exp();
        let rho_o = (1.0 - (h - 25_000.0).abs() / 15_000.0).max(0.0);
        od += (RAYLEIGH * rho_r + Vec3::splat(MIE_E) * rho_m + OZONE * rho_o) * dt;
        // průchod k světlu (zjednodušeně: transmitance z výšky h)
        let up = p.normalize();
        let cos_l = up.dot(light);
        if cos_l < -0.15 {
            continue;
        }
        let tl = transmittance_from(h, cos_l.max(-0.1));
        let t = Vec3::new((-od.x).exp(), (-od.y).exp(), (-od.z).exp());
        sum += t * tl * (RAYLEIGH * rho_r * ph_r + Vec3::splat(MIE_S * rho_m * ph_m)) * dt;
    }
    sum
}

fn transmittance_from(h: f32, cos_l: f32) -> Vec3 {
    // analytická aproximace optické hloubky (Chapman) pro rychlost
    let air_mass = |scale: f32| -> f32 {
        let x = (EARTH_R + h) / scale;
        let c = cos_l.max(-0.1);
        let am = 1.0 / (c + 0.15 * (93.885 - c.acos().to_degrees()).max(0.1).powf(-1.253));
        let _ = x;
        am * scale * (-h / scale).exp()
    };
    let od = RAYLEIGH * air_mass(RAYLEIGH_H) + Vec3::splat(MIE_E * air_mass(MIE_H));
    Vec3::new((-od.x).exp(), (-od.y).exp(), (-od.z).exp())
}
