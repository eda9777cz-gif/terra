//! terra-eco: systém rostlin (později i živočichů a půdy).
//!
//! Data druhů, zón, forem a biomu se načítají z `data/flora/` (RON). Z nich `placement`
//! rozmístí rostliny po ostrově podle terénu a `anatomy` vyhodnocuje vnitřní stavbu
//! (objemový materiál pro řezy kmenem a plody). Popis formátu: `docs/flora.md`.

// anatomie zatím používá jen test a náhledy; fyzika řezů (kácení) ji napojí v F1
#[allow(dead_code)]
pub mod anatomy;
pub mod growth;
pub mod placement;
pub mod shape;
pub mod species;
pub mod treemesh;

use species::*;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub use placement::{place_vegetation, Vegetation};

/// Celá načtená flóra.
pub struct Flora {
    pub species: Vec<Species>,
    pub zones: Vec<Zone>,
    pub forms: FormsFile,
    pub biome: Biome,
    index: HashMap<String, usize>,
}

fn read_ron<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    ron::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

impl Flora {
    /// Najde složku `data/flora` (pracovní adresář, pak adresář crate) a načte ji.
    pub fn load_default() -> Result<Flora, String> {
        let candidates = [
            PathBuf::from("data/flora"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("data/flora"),
        ];
        for c in &candidates {
            if c.join("zones.ron").exists() {
                return Flora::load_dir(c);
            }
        }
        Err("slozka data/flora nenalezena".into())
    }

    pub fn load_dir(dir: &Path) -> Result<Flora, String> {
        let zones: ZonesFile = read_ron(&dir.join("zones.ron"))?;
        let forms: FormsFile = read_ron(&dir.join("forms.ron"))?;
        let biome: Biome = read_ron(&dir.join("biomes/tropicky_ostrov.ron"))?;
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir.join("species"))
            .map_err(|e| format!("{}: {e}", dir.display()))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().map(|x| x == "ron").unwrap_or(false))
            .collect();
        files.sort();
        let mut species = Vec::with_capacity(files.len());
        for f in &files {
            let s: Species = read_ron(f)?;
            let stem = f.file_stem().unwrap().to_string_lossy();
            if stem != s.id {
                return Err(format!("{}: id '{}' neodpovida nazvu souboru", f.display(), s.id));
            }
            species.push(s);
        }
        let index = species.iter().enumerate().map(|(i, s)| (s.id.clone(), i)).collect();
        let mut zones = zones.zones;
        zones.sort_by_key(|z| z.order);
        Ok(Flora { species, zones, forms, biome, index })
    }

    pub fn get(&self, id: &str) -> Option<&Species> {
        self.index.get(id).map(|&i| &self.species[i])
    }
    pub fn index_of(&self, id: &str) -> Option<usize> {
        self.index.get(id).copied()
    }
    pub fn zone_index(&self, id: &str) -> Option<usize> {
        self.zones.iter().position(|z| z.id == id)
    }

    /// Kontrola rozsahů, povinných polí a odkazů. Vrací seznam chyb (prázdný = v pořádku).
    pub fn validate(&self) -> Vec<String> {
        let mut err = Vec::new();
        let zone_ids: HashSet<&str> = self.zones.iter().map(|z| z.id.as_str()).collect();
        let mut seen = HashSet::new();
        let range = |err: &mut Vec<String>, id: &str, name: &str, r: Range, lo: f32, hi: f32| {
            if !(r.0 <= r.1) || r.0 < lo || r.1 > hi || !r.0.is_finite() || !r.1.is_finite() {
                err.push(format!("{id}: {name} = ({}, {}) mimo <{lo}, {hi}> nebo min > max", r.0, r.1));
            }
        };
        let unit = |err: &mut Vec<String>, id: &str, name: &str, v: f32| {
            if !(0.0..=1.0).contains(&v) {
                err.push(format!("{id}: {name} = {v} mimo 0..1"));
            }
        };
        let rgb = |err: &mut Vec<String>, id: &str, name: &str, c: Rgb| {
            if [c.0, c.1, c.2].iter().any(|v| !(0.0..=1.0).contains(v)) {
                err.push(format!("{id}: barva {name} mimo 0..1"));
            }
        };
        for z in &self.zones {
            let id = format!("zona {}", z.id);
            range(&mut err, &id, "elevation_m", z.elevation_m, -100.0, 1000.0);
            range(&mut err, &id, "tide_dist_m", z.tide_dist_m, -5000.0, 5000.0);
            range(&mut err, &id, "exposure", z.exposure, 0.0, 1.0);
            range(&mut err, &id, "rock", z.rock, 0.0, 1.0);
            range(&mut err, &id, "moisture", z.moisture, 0.0, 1.0);
        }
        for s in &self.species {
            let id = s.id.as_str();
            if !seen.insert(id) {
                err.push(format!("{id}: duplicitni id"));
            }
            if s.latin.is_empty() || s.name_cs.is_empty() || s.name_en.is_empty() || s.family.is_empty() {
                err.push(format!("{id}: chybi identita (latinsky, cesky, anglicky nazev, celed)"));
            }
            if s.sources.is_empty() {
                err.push(format!("{id}: chybi zdroje"));
            }
            let keys: HashSet<&str> = s.sources.iter().map(|x| x.key.as_str()).collect();
            for e in &s.estimates {
                if !e.odhad || e.reason.trim().is_empty() || e.field.is_empty() {
                    err.push(format!("{id}: odhad '{}' bez oznaceni nebo zduvodneni", e.field));
                }
            }
            let h = &s.habitat;
            range(&mut err, id, "habitat.elevation_m", h.elevation_m, -60.0, 3000.0);
            range(&mut err, id, "habitat.tide_dist_m", h.tide_dist_m, -5000.0, 5000.0);
            range(&mut err, id, "habitat.soil_moisture", h.soil_moisture, 0.0, 1.0);
            range(&mut err, id, "habitat.ph", h.ph, 3.0, 11.0);
            range(&mut err, id, "habitat.rainfall_mm", h.rainfall_mm, 0.0, 12000.0);
            range(&mut err, id, "habitat.temp_c", h.temp_c, -10.0, 50.0);
            unit(&mut err, id, "habitat.salt_spray", h.salt_spray);
            unit(&mut err, id, "habitat.min_rel_light", h.min_rel_light);
            unit(&mut err, id, "habitat.wind_tolerance", h.wind_tolerance);
            if !(0.0..=80.0).contains(&h.soil_salinity_max_ppt) {
                err.push(format!("{id}: slanost {} ‰ mimo 0..80", h.soil_salinity_max_ppt));
            }
            if h.substrates.is_empty() {
                err.push(format!("{id}: zadny substrat"));
            }
            let d = &s.distribution;
            if d.zones.is_empty() {
                err.push(format!("{id}: druh nema zadnou zonu"));
            }
            for z in &d.zones {
                if !zone_ids.contains(z.as_str()) {
                    err.push(format!("{id}: neznama zona '{z}'"));
                }
            }
            for g in &d.grows_under {
                if self.get(g).is_none() {
                    err.push(format!("{id}: grows_under odkazuje na neznamy druh '{g}'"));
                }
            }
            if d.density_per_100m2 <= 0.0 || d.min_spacing_m <= 0.0 {
                err.push(format!("{id}: hustota a rozestup musi byt kladne"));
            }
            unit(&mut err, id, "distribution.cluster_prob", d.cluster_prob);
            let f = &s.form;
            if f.max_height_m <= 0.0 || f.height_m.1 > f.max_height_m * 1.001 {
                err.push(format!("{id}: vyska {:?} prekracuje max {}", f.height_m, f.max_height_m));
            }
            range(&mut err, id, "form.height_m", f.height_m, 0.0, 120.0);
            range(&mut err, id, "form.trunk_diameter_m", f.trunk_diameter_m, 0.0, 5.0);
            range(&mut err, id, "form.crown_radius_m", f.crown_radius_m, 0.0, 40.0);
            range(&mut err, id, "form.leaf.length_m", f.leaf.length_m, 0.0, 10.0);
            range(&mut err, id, "form.leaf.width_m", f.leaf.width_m, 0.0, 3.0);
            unit(&mut err, id, "form.lean_max", f.lean_max);
            unit(&mut err, id, "form.wind_response", f.wind_response);
            if f.architecture.is_empty() {
                err.push(format!("{id}: chybi architektonicky model"));
            }
            let l = &s.life;
            if l.lifespan_yr <= 0.0 || l.maturity_yr < 0.0 || l.maturity_yr > l.lifespan_yr || l.growth_m_per_yr < 0.0 {
                err.push(format!("{id}: nekonzistentni zivotni cyklus"));
            }
            let r = &s.reproduction;
            if r.dispersal.is_empty() {
                err.push(format!("{id}: chybi zpusob sireni"));
            }
            unit(&mut err, id, "reproduction.germination", r.germination);
            let a = &s.appearance;
            rgb(&mut err, id, "leaf_rgb.0", a.leaf_rgb.0);
            rgb(&mut err, id, "leaf_rgb.1", a.leaf_rgb.1);
            rgb(&mut err, id, "bark_rgb.0", a.bark_rgb.0);
            unit(&mut err, id, "appearance.leaf_transmittance", a.leaf_transmittance);
            unit(&mut err, id, "appearance.leaf_gloss", a.leaf_gloss);
            if let Some(p) = &a.prospect {
                if !(1.0..=3.0).contains(&p.n) || !(0.0..=120.0).contains(&p.cab) || !(0.0..=30.0).contains(&p.car)
                    || !(0.0..=0.08).contains(&p.cw) || !(0.0..=0.05).contains(&p.cm)
                {
                    err.push(format!("{id}: parametry PROSPECT mimo typicke rozsahy"));
                }
            }
            let m = &s.mechanics;
            if f.kind.is_instance() && f.kind != FormKind::Pandan && !(150.0..=1400.0).contains(&m.wood_density_kg_m3) {
                err.push(format!("{id}: hustota dreva {} kg/m³ mimo 150..1400", m.wood_density_kg_m3));
            }
            let dc = &s.decomposition;
            if !(5.0..=200.0).contains(&dc.cn_ratio) || !(0.0..=60.0).contains(&dc.lignin_pct) || !(0.01..=10.0).contains(&dc.k_per_yr) {
                err.push(format!("{id}: parametry rozkladu mimo rozsah"));
            }
            unit(&mut err, id, "fire.flammability", s.fire.flammability);
            if !(5.0..=25.0).contains(&s.fire.heat_mj_kg) {
                err.push(format!("{id}: vyhrevnost {} MJ/kg mimo 5..25", s.fire.heat_mj_kg));
            }
            for n in &s.gameplay.nutrition {
                if !keys.contains(n.source.as_str()) {
                    err.push(format!("{id}: vyziva '{}' odkazuje na neznamy zdroj '{}'", n.part, n.source));
                }
                let mass = n.protein_g + n.fat_g + n.carbs_g + n.water_g;
                if mass > 101.0 {
                    err.push(format!("{id}: vyziva '{}' – soucet slozek {mass} g na 100 g", n.part));
                }
                unit(&mut err, id, "nutrition.edible_frac", n.edible_frac);
                unit(&mut err, id, "nutrition.toxicity", n.toxicity);
                if n.prep != Prep::Inedible && n.energy_kcal > 0.0 {
                    let at = n.atwater_kcal();
                    if (at - n.energy_kcal).abs() > 0.3 * n.energy_kcal + 8.0 {
                        err.push(format!("{id}: vyziva '{}' – energie {} kcal neodpovida makrozivinam ({at:.0} kcal)", n.part, n.energy_kcal));
                    }
                }
            }
            // anatomie
            match &s.anatomy.stem {
                StemAnatomy::Dicot { sapwood_frac, ring_width_mm, ring_contrast, ring_irregularity, bark_outer_mm, .. } => {
                    unit(&mut err, id, "anatomy.sapwood_frac", *sapwood_frac);
                    unit(&mut err, id, "anatomy.ring_contrast", *ring_contrast);
                    unit(&mut err, id, "anatomy.ring_irregularity", *ring_irregularity);
                    if *ring_width_mm <= 0.0 || *bark_outer_mm < 0.0 {
                        err.push(format!("{id}: anatomie – sirka prirustku a kura musi byt kladne"));
                    }
                }
                StemAnatomy::Monocot { bundles_core_per_cm2, bundles_periphery_per_cm2, density_core_kg_m3, density_periphery_kg_m3, dermal_frac, .. } => {
                    if bundles_core_per_cm2 > bundles_periphery_per_cm2 || density_core_kg_m3 > density_periphery_kg_m3 {
                        err.push(format!("{id}: anatomie palmy – hustota svazku musi rust k obvodu"));
                    }
                    unit(&mut err, id, "anatomy.dermal_frac", *dermal_frac);
                }
                StemAnatomy::Herbaceous { stem_diam_mm, .. } => {
                    if *stem_diam_mm <= 0.0 {
                        err.push(format!("{id}: anatomie – prumer stonku musi byt kladny"));
                    }
                }
            }
            if let Some(fr) = &s.anatomy.fruit {
                if fr.layers.is_empty() || fr.length_m <= 0.0 || fr.diameter_m <= 0.0 {
                    err.push(format!("{id}: plod bez vrstev nebo rozmeru"));
                }
                let total: f32 = fr.layers.iter().map(|l| l.thickness_mm).sum::<f32>() / 1000.0;
                if total > fr.diameter_m * 0.5 + 1e-4 {
                    err.push(format!("{id}: vrstvy plodu ({total} m) jsou silnejsi nez polomer plodu"));
                }
                unit(&mut err, id, "fruit.cavity_frac", fr.cavity_frac);
            }
        }
        for e in &self.biome.entries {
            match self.get(&e.species) {
                None => err.push(format!("biom: neznamy druh '{}'", e.species)),
                Some(_) => {}
            }
            unit(&mut err, "biom", &format!("abundance {}", e.species), e.abundance);
            for z in &e.zones {
                if !zone_ids.contains(z.as_str()) {
                    err.push(format!("biom: neznama zona '{z}'"));
                }
            }
        }
        if self.biome.instance_cap == 0 || self.biome.instance_cap > 2000 {
            err.push(format!("biom: instance_cap {} mimo 1..2000 (rozpocet RTX 3060)", self.biome.instance_cap));
        }
        err
    }
}

#[cfg(test)]
mod tests;
