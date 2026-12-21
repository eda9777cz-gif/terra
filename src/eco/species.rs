//! Datový model druhů rostlin (formát RON v `data/flora/`).
//!
//! Všechny hodnoty jsou ve fyzikálních jednotkách: m, kg, kg/m³, °C, roky, mm, ‰ (slanost),
//! GPa, MPa, MJ/kg. Rozsahy jsou dvojice `(min, max)`. Barvy jsou v lineárním RGB 0..1.
//! Každý druh nese seznam zdrojů a seznam odhadnutých polí (`estimates`) se zdůvodněním.
//! Popis formátu s příkladem: `docs/flora.md`.

// Datový model obsahuje i pole, která spotřebují až budoucí systémy (růst, půda, oheň, zvuk).
#![allow(dead_code)]

use serde::Deserialize;

pub type Range = (f32, f32);
pub type Rgb = (f32, f32, f32);

#[derive(Debug, Clone, Deserialize)]
pub struct Source {
    /// krátký klíč, na který se odkazují poznámky (např. "utp")
    pub key: String,
    /// bibliografická citace vlastními slovy
    pub cite: String,
    #[serde(default)]
    pub url: String,
}

/// Odhadnutá hodnota: `field` je cesta k poli (např. "mechanics.youngs_gpa"), `odhad: true`.
#[derive(Debug, Clone, Deserialize)]
pub struct Estimate {
    pub field: String,
    pub odhad: bool,
    pub reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Hash)]
pub enum Substrate {
    /// korálový nebo křemitý písek
    Sand,
    /// korálová drť a štěrk
    CoralRubble,
    /// hlína, humózní půda
    Loam,
    /// skála, vápencová plotna
    Rock,
    /// bahno, jemný sediment
    Mud,
    /// mořské dno v laguně (písek s organikou)
    Seabed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Need {
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Nutrients {
    pub n: Need,
    pub p: Need,
    pub k: Need,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Habitat {
    /// výška nad střední hladinou moře (m); záporná = pod vodou
    pub elevation_m: Range,
    /// vodorovná vzdálenost od čáry přílivu (m); kladná do vnitrozemí, záporná do moře
    pub tide_dist_m: Range,
    /// tolerance solné spršky 0 (žádná) .. 1 (přímá sprška z příboje)
    pub salt_spray: f32,
    /// maximální slanost půdní nebo okolní vody (‰); mořská voda ~35 ‰
    pub soil_salinity_max_ppt: f32,
    pub substrates: Vec<Substrate>,
    /// vlhkost půdy 0 (suchá duna) .. 1 (trvale zaplavená)
    pub soil_moisture: Range,
    /// minimální relativní světlo (podíl plného slunce), pod kterým jedinec neroste
    pub min_rel_light: f32,
    /// odolnost vůči větru 0..1
    pub wind_tolerance: f32,
    pub ph: Range,
    pub nutrients: Nutrients,
    /// roční srážky (mm)
    pub rainfall_mm: Range,
    /// tolerované teploty (°C)
    pub temp_c: Range,
    /// maximální sklon (tan úhlu)
    pub max_slope: f32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Distribution {
    pub zones: Vec<String>,
    /// jedinců (u porostů trsů/výhonů) na 100 m² v optimálních podmínkách
    pub density_per_100m2: f32,
    pub min_spacing_m: f32,
    pub cluster_radius_m: f32,
    /// pravděpodobnost, že jedinec vznikne ve shluku 0..1
    pub cluster_prob: f32,
    /// druhy, pod jejichž korunou roste (id)
    #[serde(default)]
    pub grows_under: Vec<String>,
    /// poznámka ke konkurenci a vztahům
    #[serde(default)]
    pub relations: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Hash)]
pub enum FormKind {
    Palm,
    Pandan,
    Tree,
    Shrub,
    Mangrove,
    Liana,
    Creeper,
    Grass,
    Sedge,
    Herb,
    Fern,
    Seagrass,
    Alga,
}

impl FormKind {
    /// Formy vykreslované jako jednotlivé instance (palmy, stromy, velké keře, mangrovy).
    /// Ostatní jsou hustotní pole (pravidlo rozpočtu RTX 3060 z návrhu).
    pub fn is_instance(self) -> bool {
        matches!(self, FormKind::Palm | FormKind::Pandan | FormKind::Tree | FormKind::Shrub | FormKind::Mangrove)
    }
    pub fn key(self) -> &'static str {
        match self {
            FormKind::Palm => "palm",
            FormKind::Pandan => "pandan",
            FormKind::Tree => "tree",
            FormKind::Shrub => "shrub",
            FormKind::Mangrove => "mangrove",
            FormKind::Liana => "liana",
            FormKind::Creeper => "creeper",
            FormKind::Grass => "grass",
            FormKind::Sedge => "sedge",
            FormKind::Herb => "herb",
            FormKind::Fern => "fern",
            FormKind::Seagrass => "seagrass",
            FormKind::Alga => "alga",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum LeafKind {
    /// zpeřený (palmy)
    Pinnate,
    /// jednoduchý široký
    Simple,
    /// jehlicovitý / článkované větévky (Casuarina)
    Needle,
    /// mečovitý (pandán)
    Sword,
    /// úzký travní / páskovitý
    Linear,
    /// dužnatý (sukulentní)
    Succulent,
    /// složený (lichozpeřený, trojčetný)
    Compound,
    /// bez listů (parazitická Cassytha, řasy)
    None,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Branching {
    /// úhel odbočení větví od osy (°)
    pub angle_deg: f32,
    /// délka internodia (m)
    pub internode_m: f32,
    /// fylotaxe – divergenční úhel (°), 137.5 = spirála
    pub phyllotaxis_deg: f32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Leaf {
    pub kind: LeafKind,
    pub length_m: Range,
    pub width_m: Range,
    /// počet listů v koruně (palmy, pandány); 0 = neurčeno (stromy)
    #[serde(default)]
    pub count: u32,
    /// tvar čepele (obrys) – pro jednoduché listy stromů a keřů
    #[serde(default)]
    pub shape: LeafShape,
    /// postavení listů na stonku (fylotaxe)
    #[serde(default)]
    pub arrangement: LeafArrangement,
    /// index listové plochy koruny (m² listů na m² průmětu koruny); 0 = výchozí podle formy
    #[serde(default)]
    pub lai: f32,
}

/// Obrys čepele jednoduchého listu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Default)]
pub enum LeafShape {
    /// eliptický (nejširší uprostřed)
    #[default]
    Elliptic,
    /// obvejčitý (nejširší za polovinou, klínovitá báze) – Terminalia, Barringtonia
    Obovate,
    /// vejčitý (nejširší pod polovinou)
    Ovate,
    /// srdčitý (báze se dvěma laloky, zašpičatělá špička) – Thespesia, Hibiscus tiliaceus
    Cordate,
    /// okrouhlý – Coccoloba, Hernandia
    Orbicular,
    /// kopinatý (úzký, špičatý)
    Lanceolate,
    /// lopatkovitý (dlouhá zúžená báze, zaoblená špička) – Scaevola, Suriana
    Spatulate,
    /// hluboce zpeřeně laločnatý – Artocarpus altilis
    Lobed,
}

/// Postavení listů na stonku.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Default)]
pub enum LeafArrangement {
    /// střídavé ve šroubovici (divergence z `branching.phyllotaxis_deg`)
    #[default]
    Alternate,
    /// vstřícné, křižmostojné (páry pootočené o 90°)
    Opposite,
    /// přeslenité (3–4 v uzlu)
    Whorled,
    /// nahloučené do růžic na koncích letorostů (zkrácená internodia) – Terminalia, Scaevola
    Clustered,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Form {
    pub kind: FormKind,
    /// architektonický model Hallé-Oldemana (např. "Corner", "Aubréville", "Leeuwenberg")
    pub architecture: String,
    pub max_height_m: f32,
    /// typická výška dospělce (rozsah)
    pub height_m: Range,
    pub trunk_diameter_m: Range,
    pub crown_radius_m: Range,
    pub branching: Branching,
    pub leaf: Leaf,
    /// maximální náklon (vodorovný posun vrcholu / výška)
    pub lean_max: f32,
    /// reakce na vítr 0 (tuhý) .. 1 (silně ohýbaný, anemomorfóza)
    pub wind_response: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Season {
    /// celoročně
    AllYear,
    Dry,
    Wet,
    /// přechod sucho -> deště
    DryToWet,
    WetToDry,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum LeafDrop {
    Evergreen,
    /// opadá v suchém období (částečně)
    SemiDeciduous,
    Deciduous,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Life {
    pub growth_m_per_yr: f32,
    pub maturity_yr: f32,
    pub lifespan_yr: f32,
    pub flowering: Season,
    pub fruiting: Season,
    pub leaf_drop: LeafDrop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Dispersal {
    Water,
    Wind,
    Birds,
    Bats,
    Gravity,
    Vegetative,
    Animals,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Reproduction {
    pub dispersal: Vec<Dispersal>,
    /// typická vzdálenost šíření (m)
    pub distance_m: f32,
    /// klíčivost 0..1
    pub germination: f32,
    /// doba, po kterou plod/semeno plave a zůstává životaschopné (dny)
    pub float_days: Option<f32>,
}

/// Parametry listového modelu PROSPECT-D (Féret et al. 2017).
#[derive(Debug, Clone, Deserialize)]
pub struct Prospect {
    /// strukturní parametr mezofylu N (-)
    pub n: f32,
    /// chlorofyl a+b (µg/cm²)
    pub cab: f32,
    /// karotenoidy (µg/cm²)
    pub car: f32,
    /// ekvivalentní tloušťka vody (cm)
    pub cw: f32,
    /// sušina na plochu (g/cm²)
    pub cm: f32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Appearance {
    pub leaf_rgb: (Rgb, Rgb),
    pub leaf_back_rgb: Rgb,
    pub bark_rgb: (Rgb, Rgb),
    pub flower_rgb: Option<Rgb>,
    pub fruit_rgb: Option<Rgb>,
    /// propustnost listu pro difuzní světlo 0..1
    pub leaf_transmittance: f32,
    /// lesk voskové vrstvy 0..1
    pub leaf_gloss: f32,
    pub prospect: Option<Prospect>,
    pub seasonal: String,
    /// vzhled povrchu kůry pro renderer
    #[serde(default)]
    pub bark: BarkLook,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Default)]
pub enum BarkPattern {
    /// podélné brázdy a hřbety (Voronoi protažený podél kmene)
    #[default]
    Fissured,
    /// kosočtverečné (loďkovité) brázdy – Calophyllum
    Diamond,
    /// hladká kůra se světlými lenticelami a skvrnami
    Smooth,
    /// odlupující se plátky
    Plated,
    /// prstence listových jizev (palmy, pandán)
    Ringed,
    /// hrubé podélné šupiny – Casuarina
    Scaly,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BarkLook {
    pub pattern: BarkPattern,
    /// typická velikost prvku vzoru (m)
    pub scale_m: f32,
    /// hloubka brázd 0..1
    pub depth: f32,
    /// pokryv lišejníkem 0..1
    pub lichen: f32,
}

impl Default for BarkLook {
    fn default() -> Self {
        BarkLook { pattern: BarkPattern::Fissured, scale_m: 0.08, depth: 0.5, lichen: 0.2 }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Mechanics {
    /// hustota dřeva (sušina při 12 % vlhkosti), kg/m³
    pub wood_density_kg_m3: f32,
    pub youngs_gpa: f32,
    /// pevnost v ohybu (modul pevnosti, MOR), MPa
    pub mor_mpa: f32,
    /// pružnost listů/větévek 0 (tuhé) .. 1 (poddajné)
    pub leaf_flexibility: f32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Decomposition {
    /// poměr C:N opadu
    pub cn_ratio: f32,
    /// obsah ligninu v opadu (%)
    pub lignin_pct: f32,
    /// rozkladová konstanta opadu k (1/rok, exponenciální model Olson 1963)
    pub k_per_yr: f32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Fire {
    /// vlhkost živých listů (% sušiny)
    pub moisture_pct: f32,
    /// zápalnost 0..1
    pub flammability: f32,
    /// výhřevnost dřeva (MJ/kg sušiny)
    pub heat_mj_kg: f32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Gameplay {
    pub edible: Vec<String>,
    pub uses: Vec<String>,
    pub hazard: String,
    /// výživové hodnoty jedlých částí (pro survival: hlad, žízeň, elektrolyty, otravy)
    #[serde(default)]
    pub nutrition: Vec<EdiblePart>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Prep {
    /// lze jíst syrové
    Raw,
    /// nutno tepelně upravit (jinak toxické nebo nestravitelné)
    Cooked,
    /// dlouhé vaření / vylouhování (rafidy, kyanogenní látky)
    LongCooked,
    /// nejedlé – jen pro úplnost (jedovaté)
    Inedible,
}

/// Jedlá část rostliny. Živiny na 100 g jedlé části (FAO/USDA konvence),
/// mikroživiny `None` = údaj ve zdroji chybí.
#[derive(Debug, Clone, Deserialize)]
pub struct EdiblePart {
    pub part: String,
    pub prep: Prep,
    /// hmotnost jedné sklizené jednotky (plod, ořech, hrst listů), kg
    pub unit_mass_kg: f32,
    /// podíl jedlé části z hmotnosti jednotky 0..1
    pub edible_frac: f32,
    pub energy_kcal: f32,
    pub protein_g: f32,
    pub fat_g: f32,
    /// sacharidy celkem (rozdílem), g
    pub carbs_g: f32,
    pub fiber_g: f32,
    pub sugars_g: Option<f32>,
    pub water_g: f32,
    pub potassium_mg: Option<f32>,
    pub sodium_mg: Option<f32>,
    pub calcium_mg: Option<f32>,
    pub iron_mg: Option<f32>,
    pub magnesium_mg: Option<f32>,
    pub vitamin_c_mg: Option<f32>,
    /// toxická látka a závažnost 0 (neškodné) .. 1 (smrtelné) v syrovém stavu
    pub toxin: String,
    pub toxicity: f32,
    pub season: Season,
    /// klíč zdroje ze seznamu `sources` druhu
    pub source: String,
    pub odhad: bool,
    #[serde(default)]
    pub note: String,
}

impl EdiblePart {
    /// Energie z makroživin (Atwaterovy faktory 4/9/4, vláknina 2 kcal/g) pro kontrolu konzistence.
    pub fn atwater_kcal(&self) -> f32 {
        4.0 * self.protein_g + 9.0 * self.fat_g + 4.0 * (self.carbs_g - self.fiber_g).max(0.0) + 2.0 * self.fiber_g
    }
}

// ------------------------------------------------------------------ anatomie

/// Vnitřní stavba kmene. Objemový materiál se z ní počítá v `anatomy.rs`.
#[derive(Debug, Clone, Deserialize)]
pub enum StemAnatomy {
    /// dvouděložné stromy a keře: kůra, kambium, běl, jádro, přírůstky, paprsky, cévy
    Dicot {
        bark_outer_mm: f32,
        bark_inner_mm: f32,
        bark_rgb: Rgb,
        inner_bark_rgb: Rgb,
        /// podíl běle na poloměru dřeva 0..1
        sapwood_frac: f32,
        sapwood_rgb: Rgb,
        heartwood_rgb: Rgb,
        sapwood_moisture_pct: f32,
        heartwood_moisture_pct: f32,
        /// šířka přírůstkové zóny (mm)
        ring_width_mm: f32,
        /// kontrast přírůstků 0..1 (tropy bez sezóny ~0.1–0.3)
        ring_contrast: f32,
        /// nepravidelnost přírůstků 0..1
        ring_irregularity: f32,
        /// dřeňové paprsky na mm obvodu
        rays_per_mm: f32,
        vessel_diam_um: f32,
        vessels_per_mm2: f32,
        /// suky na metr délky kmene
        knots_per_m: f32,
    },
    /// jednoděložné (palmy, pandán): roztroušené cévní svazky, bez letokruhů
    Monocot {
        /// hustota svazků v jádře a u obvodu (počet/cm²)
        bundles_core_per_cm2: f32,
        bundles_periphery_per_cm2: f32,
        bundle_diam_mm: f32,
        fiber_rgb: Rgb,
        parenchyma_rgb: Rgb,
        /// tloušťka kůry (kortexu) a tvrdé podkorové zóny (mm)
        cortex_mm: f32,
        /// podíl poloměru tvořený hustou obvodovou zónou 0..1
        dermal_frac: f32,
        /// hustota sušiny v jádře nahoře a u obvodu na bázi (kg/m³)
        density_core_kg_m3: f32,
        density_periphery_kg_m3: f32,
        /// vlhkost (% sušiny) jádro nahoře / obvod u báze
        moisture_core_pct: f32,
        moisture_periphery_pct: f32,
        /// vzdálenost listových jizev na povrchu (m)
        leaf_scar_spacing_m: f32,
    },
    /// byliny, trávy, liány bez dřevnatého kmene
    Herbaceous { stem_diam_mm: f32, rgb: Rgb, hollow: bool, succulent: bool },
}

#[derive(Debug, Clone, Deserialize)]
pub struct FruitLayer {
    pub name: String,
    pub thickness_mm: f32,
    pub rgb: Rgb,
    /// vláknitá vrstva (směr vláken podél dlouhé osy plodu)
    pub fibrous: bool,
    pub density_kg_m3: f32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FruitAnatomy {
    pub kind: String,
    /// rozměry plodu: délka a průměr (m)
    pub length_m: f32,
    pub diameter_m: f32,
    pub mass_kg: f32,
    /// vrstvy od povrchu dovnitř
    pub layers: Vec<FruitLayer>,
    /// vnitřní dutina (kokosová voda) – podíl objemu uvnitř posledních vrstev
    pub cavity_frac: f32,
    pub cavity_rgb: Rgb,
    pub notes: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LeafAnatomy {
    pub blade_thickness_mm: f32,
    /// žilnatina: "zpeřená", "souběžná", "dlanitá", ...
    pub venation: String,
    pub petiole: String,
    pub wax: f32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RootAnatomy {
    /// "svazčité", "kůlové", "opěrné", "chůdovité", "pneumatofory", "výběžky", "oddenek"
    pub kind: String,
    pub depth_m: f32,
    pub rgb: Rgb,
    pub section: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Anatomy {
    pub stem: StemAnatomy,
    pub fruit: Option<FruitAnatomy>,
    pub leaf: LeafAnatomy,
    pub root: RootAnatomy,
    #[serde(default)]
    pub notes: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Species {
    pub id: String,
    pub latin: String,
    pub name_cs: String,
    pub name_en: String,
    pub family: String,
    /// patří k hlavním druhům tvořícím vzhled ostrova
    #[serde(default)]
    pub key_species: bool,
    /// oblast: "indopacifik", "karibik", "pantropicky"
    pub region: String,
    pub sources: Vec<Source>,
    pub estimates: Vec<Estimate>,
    pub habitat: Habitat,
    pub distribution: Distribution,
    pub form: Form,
    pub life: Life,
    pub reproduction: Reproduction,
    pub appearance: Appearance,
    pub mechanics: Mechanics,
    pub decomposition: Decomposition,
    pub fire: Fire,
    pub gameplay: Gameplay,
    pub anatomy: Anatomy,
}

// ------------------------------------------------------------------ zóny, biom, formy

/// Zóna od moře do vnitrozemí. Příslušnost bodu se počítá z polí terénu (měkké rozsahy).
#[derive(Debug, Clone, Deserialize)]
pub struct Zone {
    pub id: String,
    pub name_cs: String,
    /// pořadí od moře (1 = nejdál v moři)
    pub order: u32,
    pub description: String,
    pub elevation_m: Range,
    pub tide_dist_m: Range,
    /// expozice vůči převládajícímu větru a vlnám 0 (závětří) .. 1 (návětrné pobřeží)
    pub exposure: Range,
    /// maska skály 0..1
    pub rock: Range,
    pub moisture: Range,
    pub max_slope: f32,
    /// šířka měkkého přechodu na okraji rozsahu (podíl šířky rozsahu)
    pub softness: f32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ZonesFile {
    pub zones: Vec<Zone>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BiomeEntry {
    pub species: String,
    /// relativní početnost 0..1 (násobí hustotu druhu)
    pub abundance: f32,
    /// zóny omezující výskyt v tomto biomu (prázdné = zóny druhu)
    #[serde(default)]
    pub zones: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Biome {
    pub id: String,
    pub name_cs: String,
    pub description: String,
    /// směr převládajícího (pasátového) větru – kam vítr vane (rad, 0 = +X, π/2 = +Z)
    pub trade_wind_dir_rad: f32,
    pub rainfall_mm: f32,
    pub mean_temp_c: f32,
    /// strop počtu instancí (palmy, stromy, velké keře) – rozpočet RTX 3060
    pub instance_cap: usize,
    /// rozlišení hustotních polí trav a plazivek (m na buňku)
    pub field_res_m: f32,
    pub entries: Vec<BiomeEntry>,
    pub sources: Vec<Source>,
}

/// Parametry procedurálních generátorů tvaru pro jednotlivé formy (`data/flora/forms.ron`).
/// Tvar se vždy generuje z těchto parametrů a seedu, nikdy se neukládá jako mesh.
#[derive(Debug, Clone, Deserialize)]
pub struct PalmGen {
    /// zakřivení kmene (průhyb osy / výška) – kmen se zvedá ke světlu (gravitropismus)
    pub trunk_curve: Range,
    /// vzdálenost prstenců (listových jizev), m
    pub ring_spacing_m: Range,
    pub taper: Range,
    pub frond_count: (u32, u32),
    pub frond_length_m: Range,
    pub leaflets_per_side: (u32, u32),
    /// prověšení listu (vertikální pokles na konci / délka)
    pub frond_droop: Range,
    pub frond_dead_frac: Range,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TreeGen {
    /// algoritmus větvení: "space_colonization" (Runions et al. 2007) nebo "l_system"
    pub method: String,
    pub attraction_points: (u32, u32),
    pub kill_radius_m: Range,
    pub influence_radius_m: Range,
    pub segment_m: Range,
    /// exponent Leonardova / da Vinciho pravidla pro tloušťku větví (r^n = Σ r_i^n)
    pub pipe_exponent: Range,
    pub tropism_gravity: Range,
    pub tropism_light: Range,
    pub leaf_cluster_m: Range,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ShrubGen {
    pub stems: (u32, u32),
    pub dome_flatness: Range,
    pub branch_angle_deg: Range,
    pub leaf_density: Range,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PandanGen {
    pub branch_levels: (u32, u32),
    pub prop_roots: (u32, u32),
    pub prop_root_height_m: Range,
    pub leaves_per_tuft: (u32, u32),
    /// spirálové uspořádání listů (počet řad, pandán má 3 spirální řady)
    pub leaf_spirals: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MangroveGen {
    pub stilt_roots: (u32, u32),
    pub stilt_height_m: Range,
    pub pneumatophores_per_m2: Range,
    pub pneumatophore_height_m: Range,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreeperGen {
    /// délka výběžků (m) a jejich větvení
    pub runner_length_m: Range,
    pub branch_prob: Range,
    pub node_spacing_m: Range,
    /// preferovaný směr růstu po spádu k moři (0..1)
    pub seaward_bias: Range,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LianaGen {
    pub stem_length_m: Range,
    pub host_coverage: Range,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TuftGen {
    /// trs trávy / šáchoru / mořské trávy / byliny: počet listů a jejich ohyb
    pub blades: (u32, u32),
    pub blade_length_m: Range,
    pub blade_width_m: Range,
    pub bend: Range,
    pub clump_radius_m: Range,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FormsFile {
    pub palm: PalmGen,
    pub pandan: PandanGen,
    pub tree: TreeGen,
    pub shrub: ShrubGen,
    pub mangrove: MangroveGen,
    pub liana: LianaGen,
    pub creeper: CreeperGen,
    pub grass: TuftGen,
    pub sedge: TuftGen,
    pub herb: TuftGen,
    pub fern: TuftGen,
    pub seagrass: TuftGen,
    pub alga: TuftGen,
}
