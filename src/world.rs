//! Sdílený stav světa (F0): terén, obloha, počasí. Simulace sem zapisují, renderer čte.

use crate::atmo::Sky;
use crate::gen::{place_palms, Palm, Terrain};
use crate::eco::{Flora, Vegetation};

#[derive(Clone, Copy)]
pub struct Weather {
    /// pokrytí oblohy mraky 0..1
    pub cloud: f32,
    /// rychlost větru m/s
    pub wind: f32,
    pub wind_dir: f32,
    /// amplituda vln (m), F0 odvozeno z větru
    pub wave_amp: f32,
    /// hustota oparu (1/m)
    pub haze: f32,
    /// vlhkost povrchů 0..1 (déšť)
    pub wetness: f32,
}

impl Weather {
    pub fn preset(i: u32) -> Weather {
        match i {
            0 => Weather { cloud: 0.18, wind: 4.0, wind_dir: 0.6, wave_amp: 0.22, haze: 0.00002, wetness: 0.0 },
            1 => Weather { cloud: 0.45, wind: 6.0, wind_dir: 0.7, wave_amp: 0.32, haze: 0.00003, wetness: 0.0 },
            2 => Weather { cloud: 0.8, wind: 9.0, wind_dir: 0.9, wave_amp: 0.5, haze: 0.00008, wetness: 0.3 },
            _ => Weather { cloud: 0.97, wind: 14.0, wind_dir: 1.1, wave_amp: 0.75, haze: 0.0003, wetness: 1.0 },
        }
    }
    pub fn name(i: u32) -> &'static str {
        ["jasno", "polojasno", "zatazeno", "bourka"][i.min(3) as usize]
    }
    /// plynulý přechod k cílovému počasí
    pub fn blend(&mut self, target: &Weather, k: f32) {
        let l = |a: &mut f32, b: f32| *a += (b - *a) * k;
        l(&mut self.cloud, target.cloud);
        l(&mut self.wind, target.wind);
        l(&mut self.wind_dir, target.wind_dir);
        l(&mut self.wave_amp, target.wave_amp);
        l(&mut self.haze, target.haze);
        l(&mut self.wetness, target.wetness);
    }
}

pub struct World {
    pub terrain: Terrain,
    pub palms: Vec<Palm>,
    /// rozmístěná vegetace ze systému rostlin (None = data flóry se nepodařilo načíst)
    pub vegetation: Option<Vegetation>,
    pub flora: Option<Flora>,
    pub stones: crate::stones::Stones,
    /// deformace písku kolem hráče (stopy)
    pub sand: crate::sand::Sand,
    /// živočichové (zatím krabi duchové na pláži)
    pub fauna: crate::fauna::Fauna,
    /// mořští ptáci kroužící nad pobřežím
    pub birds: crate::fauna::Birds,
    /// kmeny stromů a keře pro kolize hráče
    pub obstacles: crate::obstacles::Obstacles,
    pub surf: crate::surf::Surf,
    pub sky: Sky,
    pub weather: Weather,
    pub weather_target: u32,
    /// kolik herních hodin uběhne za reálnou sekundu (48 min den = 0.5 h/s)
    pub time_scale: f32,
}

impl World {
    pub fn new(seed: u32, tod: f32, weather: u32) -> World {
        let terrain = Terrain::generate(seed, 1024.0, 2048);
        // systém rostlin: druhy z data/flora -> rozmístění podle zón a nároků
        let (flora, vegetation, palms) = match Flora::load_default() {
            Ok(flora) => {
                let errs = flora.validate();
                for e in &errs {
                    log::warn!("flora: {e}");
                }
                let veg = crate::eco::place_vegetation(&terrain, &flora, seed);
                veg.log_summary(&flora);
                let palms = veg.palms(&flora);
                (Some(flora), Some(veg), palms)
            }
            Err(e) => {
                log::error!("flora: {e} – pouzivam nahradni rozmisteni palem");
                (None, None, place_palms(&terrain, seed))
            }
        };
        log::info!("palem: {}", palms.len());
        let obstacles = match (&vegetation, &flora) {
            (Some(v), Some(f)) => crate::obstacles::Obstacles::from_vegetation(v, f),
            _ => crate::obstacles::Obstacles::empty(),
        };
        let stones = crate::stones::Stones::spawn(&terrain, seed);
        let w = Weather::preset(weather);
        let mut sky = Sky::new(14.0, 80.0, tod);
        sky.advance(0.0, w.cloud);
        let birds = crate::fauna::Birds::new(&terrain);
        World { terrain, palms, vegetation, flora, stones, surf: crate::surf::Surf::new(), sand: crate::sand::Sand::new(), fauna: crate::fauna::Fauna::new(), birds, obstacles, sky, weather: w, weather_target: weather, time_scale: 24.0 / (48.0 * 60.0) }
    }

    /// Pevný krok simulace světa.
    pub fn step(&mut self, dt: f32) {
        let target = Weather::preset(self.weather_target);
        self.weather.blend(&target, 1.0 - (-dt / 6.0).exp());
        self.sky.advance(dt * self.time_scale, self.weather.cloud);
    }
}
