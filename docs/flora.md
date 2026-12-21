# Flóra tropického ostrova (systém rostlin, `src/eco/`)

Tento dokument popisuje datový základ systému rostlin enginu Terra: rešerši druhů, formát v RON,
výživové hodnoty pro survival, vnitřní stavbu (anatomii) jako objemový materiál, rozmístění na ostrov
a plán vykreslení. Zadání: `docs/PROMPT_VEGETACE.md`.

## Shrnutí

- **49 druhů** (z toho **20 hlavních**, které tvoří vzhled ostrova), 8 zón od moře do vnitrozemí,
  6 karibských druhů pro srovnání (v biomu ostrova se nevysazují).
- Data: `data/flora/species/<id>.ron` (jeden soubor na druh), `zones.ron`, `forms.ron`,
  `biomes/tropicky_ostrov.ron`.
- Každá hodnota je buď ze zdroje uvedeného v seznamu `sources` druhu, nebo je v seznamu `estimates`
  označená `odhad: true` se zdůvodněním. Odhadů je hodně (2648 polí napříč druhy), protože většina
  zdrojů popisuje druhy slovně (např. „dřevo těžké“) a čísla jsme odvodili. Seznam je strojově čitelný,
  takže je jde postupně nahrazovat měřením.
- Rozmístění: `eco::place_vegetation(terrain, flora, seed)` → ~1 800 instancí (palmy, stromy, keře,
  pandány, mangrovy; strop 2 000 kvůli rozpočtu RTX 3060) a 18 hustotních polí (trávy, plazivky,
  byliny, mořské trávy). Kokosové palmy se vykreslují stávajícím SDF rendererem, ostatní formy se
  zatím jen rozmisťují a logují.
- Anatomie: `eco::anatomy` (CPU) a `src/shaders/anatomy.wgsl` (GPU) vyhodnotí materiál v libovolném
  bodě řezu kmenem nebo plodem. Test vyrenderuje řezy do `target/anatomy/*.png`.
- Generátor dat `tools/gen_flora.py` je autorský nástroj, kterým byla data hromadně vytvořena;
  automaticky označí každé pole bez citované hodnoty jako odhad. **Zdrojem pravdy jsou soubory RON.**
  Kdo je upraví ručně, už generátor nespouštějte (přepsal by je), nebo změnu udělejte v generátoru.

## Zóny (od moře)

| # | id | zóna | typické druhy |
| --- | --- | --- | --- |
| 1 | `laguna_trava` | mořská tráva a řasy v laguně a na šelfu | *Thalassia hemprichii*, *Halodule*, *Syringodium*, *Enhalus*, *Halimeda* |
| 2 | `mangrove` | mangrovy v chráněné laguně (závětří) | *Rhizophora mucronata*, *Avicennia marina*, *Bruguiera*, *Lumnitzera* |
| 3 | `pionyri` | pobřežní pionýři na písku nad čárou přílivu | *Ipomoea pes-caprae*, *Lepturus repens*, *Sesuvium*, *Vigna marina* |
| 4 | `kerovy_pas` | keřový pás odolný solné spršce | *Scaevola taccada*, *Heliotropium foertherianum*, *Suriana*, *Pandanus* |
| 5 | `pobrezni_les` | pobřežní les a kokosové háje | *Cocos nucifera*, *Calophyllum*, *Terminalia*, *Barringtonia*, *Cordia* |
| 6 | `vnitrozemi` | vnitrozemský les a křoviny | *Pisonia grandis*, *Morinda*, chlebovník, *Ficus*, *Premna* |
| 7 | `skaly` | skály a útesy | *Pemphis acidula*, *Portulaca lutea*, *Fimbristylis* |
| 8 | `mokrad` | mokřady a sladkovodní čočky | *Cyrtosperma merkusii*, *Acrostichum aureum* |

Zonace vychází z flór atolů (Marshallovy ostrovy, Kiritimati, ostrůvky Velkého bariérového útesu):
od moře louky mořských trav, v závětří mangrovy, na pláži plazivé rostliny a trávy, pak hustý pás
keřů *Scaevola*/*Heliotropium*, za ním pobřežní les s kokosovými háji a ve vnitrozemí na starších
půdách *Pisonia* (na atolech s koloniemi mořských ptáků a fosfátovou krustou).

## Formát RON

### Druh (`species/<id>.ron`)

Skupiny polí (všechny jednotky fyzikální):

| Skupina | Pole | Poznámka |
| --- | --- | --- |
| identita | `id`, `latin`, `name_cs`, `name_en`, `family`, `key_species`, `region`, `sources[]` | zdroj: `key`, `cite`, `url` |
| odhady | `estimates[]`: `field`, `odhad: true`, `reason` | cesta k poli, např. `mechanics.youngs_gpa` |
| `habitat` | výška n. m. (m), vzdálenost od čáry přílivu (m, + do vnitrozemí), tolerance solné spršky 0..1, max. slanost (‰), substráty, vlhkost půdy 0..1, min. relativní světlo, odolnost vůči větru, pH, nároky N/P/K, srážky (mm), teploty (°C), max. sklon | |
| `distribution` | zóny, hustota (jedinců na 100 m²), min. rozestup (m), shlukování (poloměr, pravděpodobnost), `grows_under`, `relations` | |
| `form` | forma, architektonický model Hallé-Oldemana, max. a typická výška, průměr kmene, poloměr koruny, větvení (úhel, internodium, fylotaxe), list (typ, délka, šířka, počet), náklon, reakce na vítr | |
| `life` | růst (m/rok), dospělost a délka života (roky), kvetení, plody, opad | sezóny vůči období sucha a dešťů |
| `reproduction` | způsob šíření, vzdálenost, klíčivost, plovací doba (dny) | |
| `appearance` | barvy listu, rubu, kůry, květu, plodu (lineární RGB), propustnost listu, lesk vosku, PROSPECT-D (N, Cab, Car, Cw, Cm), sezónní změny | |
| `mechanics` | hustota dřeva (kg/m³), Youngův modul (GPa), pevnost v ohybu (MPa), pružnost listů | pro kácení, lámání větrem a zvuk |
| `decomposition` | C:N, lignin (%), rozkladová konstanta k (1/rok, Olson 1963) | pro půdní model |
| `fire` | vlhkost listů (%), zápalnost, výhřevnost (MJ/kg) | |
| `gameplay` | jedlé části, využití, nebezpečí, **`nutrition[]`** | viz Výživa |
| `anatomy` | `stem` (`Dicot` / `Monocot` / `Herbaceous`), `fruit`, `leaf`, `root`, `notes` | viz Anatomie |

### Příklad: kokosovník (`species/cocos_nucifera.ron`, výřez od `habitat`)

```ron
        wind_tolerance: 0.95,
        ph: (5.5, 7.0),
        nutrients: (
            n: Medium,
            p: Medium,
            k: High,
        ),
        rainfall_mm: (1500.0, 4000.0),
        temp_c: (10.0, 38.0),
        max_slope: 0.6,
    ),
    distribution: (
        zones: ["pobrezni_les", "kerovy_pas"],
        density_per_100m2: 1.8,
        min_spacing_m: 5.5,
        cluster_radius_m: 25.0,
        cluster_prob: 0.6,
        grows_under: [],
        relations: "",
    ),
    form: (
        kind: Palm,
        architecture: "Corner",
        max_height_m: 30.0,
        height_m: (8.0, 25.0),
        trunk_diameter_m: (0.3, 0.6),
        crown_radius_m: (3.5, 6.0),
        branching: (
            angle_deg: 0.0,
            internode_m: 0.08,
            phyllotaxis_deg: 137.5,
        ),
        leaf: (
            kind: Pinnate,
            length_m: (4.5, 6.0),
            width_m: (1.0, 1.6),
            count: 28,
        ),
        lean_max: 0.45,
        wind_response: 0.7,
    ),
    life: (
        growth_m_per_yr: 0.5,
        maturity_yr: 8.0,
        lifespan_yr: 90.0,
        flowering: AllYear,
        fruiting: AllYear,
        leaf_drop: Evergreen,
    ),
    reproduction: (
        dispersal: [Water],
        distance_m: 4800.0,
        germination: 0.8,
        float_days: Some(110.0),
    ),
    appearance: (
        leaf_rgb: ((0.05, 0.12, 0.025), (0.1, 0.18, 0.04)),
        leaf_back_rgb: (0.12, 0.17, 0.07),
        bark_rgb: ((0.2, 0.18, 0.15), (0.33, 0.3, 0.25)),
        flower_rgb: Some((0.85, 0.75, 0.35)),
        fruit_rgb: Some((0.3, 0.35, 0.08)),
        leaf_transmittance: 0.3,
        leaf_gloss: 0.45,
        prospect: Some((
            n: 1.6,
            cab: 45.0,
            car: 10.0,
            cw: 0.018,
            cm: 0.008,
        )),
        seasonal: "stálezelený, bez výrazných sezónních změn",
    ),
    mechanics: (
        wood_density_kg_m3: 500.0,
        youngs_gpa: 10.7,
        mor_mpa: 85.0,
        leaf_flexibility: 0.4,
    ),
    decomposition: (
        cn_ratio: 80.0,
        lignin_pct: 30.0,
        k_per_yr: 0.8,
    ),
    fire: (
        moisture_pct: 120.0,
        flammability: 0.5,
        heat_mj_kg: 18.0,
    ),
    gameplay: (
        edible: ["kokosová voda", "dužina (endosperm)", "palmové srdce"],
        uses: ["kmen (cocowood)", "listy na střechy a košíky", "kokosové vlákno (coir)", "skořápka na uhlí"],
        hazard: "padající ořechy (1–2 kg z 10–25 m)",
        nutrition: [
            (
                part: "kokosová voda (mladý zelený ořech)",
                prep: Raw,
                unit_mass_kg: 1.5,
                edible_frac: 0.3,
                energy_kcal: 19.0,
                protein_g: 0.72,
                fat_g: 0.2,
                carbs_g: 3.71,
                fiber_g: 1.1,
                sugars_g: Some(2.61),
                water_g: 95.0,
                potassium_mg: Some(250.0),
                sodium_mg: Some(105.0),
                calcium_mg: Some(24.0),
                iron_mg: None,
                magnesium_mg: Some(25.0),
                vitamin_c_mg: None,
                toxin: "žádný",
    ...
)
```

### Zóny, formy a biom

- `zones.ron`: `id`, `name_cs`, `order`, `description` a měkké rozsahy polí stanoviště
  (`elevation_m`, `tide_dist_m`, `exposure`, `rock`, `moisture`, `max_slope`, `softness`).
- `forms.ron`: parametry procedurálních generátorů tvaru pro každou formu: palma (zakřivení kmene,
  prstence, počet a délka listů, lístky, prověšení, podíl suchých listů), pandán (patra větvení, opěrné
  kořeny, 3 spirální řady listů), strom (kolonizace prostoru podle Runions et al. 2007, pravidlo
  da Vinciho pro tloušťku větví, tropismy), keř, mangrove (chůdovité kořeny, pneumatofory), liána,
  plazivka (výběžky po písku s tendencí k moři) a trsy (tráva, šáchor, bylina, kapradina, mořská tráva,
  řasa). Tvar se vždy generuje z parametrů a seedu, nikdy se neukládá jako mesh.
- `biomes/tropicky_ostrov.ron`: směr pasátu, srážky, teplota, strop instancí (2 000), rozlišení
  hustotních polí (4 m) a seznam druhů s relativní početností.

## Tabulka druhů

Tučně hlavní druhy. Sloupec „odhady“ = počet polí označených `odhad: true`. Odkazy vedou na zdroje
(text ve sloupci je jen klíč, citace jsou v souborech druhů).

| druh | český název | forma | zóny | oblast | odhady | zdroje |
| --- | --- | --- | --- | --- | --- | --- |
| ***Thalassia hemprichii*** | thalasie Hemprichova | Seagrass | laguna_trava | indopacifik | 53 | [thal_andaman](https://core.ac.uk/works/83107952), [gazi2017](https://pmc.ncbi.nlm.nih.gov/articles/PMC5425023/table/pone.0177001.t001), [hainan2023](https://doaj.org/article/1f0e623d1bd84a95a429f5e128425c46), [lizard](https://core.ac.uk/download/43364867.pdf), [powo](https://powo.science.kew.org/) |
| *Enhalus acoroides* | enhalus puškvorcovitý | Seagrass | laguna_trava | indopacifik | 56 | [gazi2017](https://pmc.ncbi.nlm.nih.gov/articles/PMC5425023/table/pone.0177001.t001), [powo](https://powo.science.kew.org/) |
| *Halimeda opuntia* | halimeda | Alga | laguna_trava, skaly | pantropicky | 58 | [powo](https://powo.science.kew.org/) |
| *Halodule uninervis* | halodule jednožilná | Seagrass | laguna_trava | indopacifik | 58 | [lizard](https://core.ac.uk/download/43364867.pdf), [powo](https://powo.science.kew.org/) |
| *Syringodium isoetifolium* | syringodium šídlolisté | Seagrass | laguna_trava | indopacifik | 56 | [gazi2017](https://pmc.ncbi.nlm.nih.gov/articles/PMC5425023/table/pone.0177001.t001), [powo](https://powo.science.kew.org/) |
| *Thalassia testudinum* | thalasie želví | Seagrass | laguna_trava | karibik | 58 | [powo](https://powo.science.kew.org/) |
| ***Avicennia marina*** | kolíkovník přímořský | Mangrove | mangrove | indopacifik | 51 | [utp](https://tropical.theferns.info/viewtropical.php?id=Avicennia+marina), [powo](https://powo.science.kew.org/) |
| ***Bruguiera gymnorrhiza*** | bruguiera | Mangrove | mangrove | indopacifik | 52 | [utp](https://tropical.theferns.info/viewtropical.php?id=Bruguiera+gymnorrhiza), [powo](https://powo.science.kew.org/) |
| ***Rhizophora mucronata*** | kořenovník špičatý | Mangrove | mangrove | indopacifik | 53 | [utp](https://tropical.theferns.info/viewtropical.php?id=Rhizophora+mucronata), [powo](https://powo.science.kew.org/) |
| *Acrostichum aureum* | kapradina mangrovová | Fern | mokrad, mangrove | pantropicky | 58 | [powo](https://powo.science.kew.org/) |
| *Conocarpus erectus* | knoflíkovník | Mangrove | mangrove, kerovy_pas | karibik | 53 | [utp](https://tropical.theferns.info/viewtropical.php?id=Conocarpus+erectus), [powo](https://powo.science.kew.org/) |
| *Lumnitzera racemosa* | lumnicera | Mangrove | mangrove | indopacifik | 58 | [powo](https://powo.science.kew.org/) |
| *Rhizophora mangle* | kořenovník mangle | Mangrove | mangrove | karibik | 58 | [powo](https://powo.science.kew.org/) |
| ***Heliotropium foertherianum*** | otočník stromovitý | Tree | kerovy_pas, pionyri | indopacifik | 50 | [utp](https://tropical.theferns.info/viewtropical.php?id=Heliotropium+foertherianum), [thaman2015](https://repository.usp.ac.fj/id/eprint/8755/), [powo](https://powo.science.kew.org/) |
| ***Ipomoea pes-caprae*** | povíjnice kozí noha | Creeper | pionyri | pantropicky | 56 | [utp](https://tropical.theferns.info/viewtropical.php?id=Ipomoea+pes-caprae), [usgs_strand](https://www1.usgs.gov/csas/nvcs/unitDetails/860836), [powo](https://powo.science.kew.org/) |
| ***Lepturus repens*** | lepturus plazivý | Grass | pionyri, pobrezni_les, skaly | indopacifik | 53 | [utp](https://tropical.theferns.info/viewtropical.php?id=Lepturus+repens), [nzpcn](https://nzpcn.org.nz/flora/species/lepturus-repens), [ausgrass](https://ausgrass2.myspecies.info/node/1281), [powo](https://powo.science.kew.org/) |
| ***Scaevola taccada*** | scévola | Shrub | kerovy_pas, pionyri | indopacifik | 52 | [utp](https://tropical.theferns.info/viewtropical.php?id=Scaevola+taccada), [thaman2015](https://repository.usp.ac.fj/id/eprint/8755/), [powo](https://powo.science.kew.org/) |
| *Canavalia rosea* | kanavalie růžová | Creeper | pionyri, kerovy_pas | pantropicky | 58 | [powo](https://powo.science.kew.org/) |
| *Cassytha filiformis* | kasyta vláknitá | Liana | pionyri, kerovy_pas | pantropicky | 58 | [powo](https://powo.science.kew.org/), [vandervelde2003](https://repository.si.edu/bitstream/handle/10088/5922/00503.pdf) |
| *Fimbristylis cymosa* | fimbristylis vrcholičnatá | Sedge | pionyri, skaly, mokrad | pantropicky | 58 | [usgs_strand](https://www1.usgs.gov/csas/nvcs/unitDetails/860836), [powo](https://powo.science.kew.org/) |
| *Portulaca lutea* | šrucha žlutá | Herb | skaly, pionyri | indopacifik | 58 | [powo](https://powo.science.kew.org/), [thaman2015](https://repository.usp.ac.fj/id/eprint/8755/) |
| *Sesuvium portulacastrum* | sesuvium šruchovité | Creeper | pionyri, mokrad | pantropicky | 57 | [lonard1997](https://journals.flvc.org/jcr/article/download/80108/77368), [usgs_strand](https://www1.usgs.gov/csas/nvcs/unitDetails/860836), [powo](https://powo.science.kew.org/) |
| *Spinifex littoreus* | spinifex pobřežní | Grass | pionyri | indopacifik | 58 | [ausgrass](https://ausgrass2.myspecies.info/node/1281), [powo](https://powo.science.kew.org/) |
| *Sporobolus virginicus* | sporobolus virginský | Grass | pionyri, mokrad | pantropicky | 58 | [ausgrass](https://ausgrass2.myspecies.info/node/1281), [powo](https://powo.science.kew.org/) |
| *Suriana maritima* | suriana přímořská | Shrub | kerovy_pas, pionyri | pantropicky | 54 | [utp](https://tropical.theferns.info/viewtropical.php?id=Suriana+maritima), [thaman2015](https://repository.usp.ac.fj/id/eprint/8755/), [powo](https://powo.science.kew.org/) |
| *Thuarea involuta* | thuarea | Grass | pionyri | indopacifik | 58 | [ausgrass](https://ausgrass2.myspecies.info/node/1281), [powo](https://powo.science.kew.org/) |
| *Vigna marina* | vigna přímořská | Creeper | pionyri | pantropicky | 58 | [usgs_strand](https://www1.usgs.gov/csas/nvcs/unitDetails/860836), [powo](https://powo.science.kew.org/) |
| ***Casuarina equisetifolia*** | přesličník přesličkolistý | Tree | pobrezni_les, kerovy_pas | indopacifik | 46 | [utp](https://tropical.theferns.info/viewtropical.php?id=Casuarina+equisetifolia), [powo](https://powo.science.kew.org/) |
| ***Cocos nucifera*** | kokosovník ořechoplodý | Palm | pobrezni_les, kerovy_pas | pantropicky | 46 | [utp](https://tropical.theferns.info/viewtropical.php?id=Cocos+nucifera), [fao_coco](https://www.fao.org/4/W7731E/w7731e07.htm), [meylan1978](https://www.scionresearch.com/__data/assets/pdf_file/0006/58992/NZJFS831978MEYLAN369_383.pdf), [rich1987](https://ocw.mit.edu/courses/3-054-cellular-solids-structure-properties-and-applications-spring-2015/), [fps2016](https://www.frontiersin.org/journals/plant-science/articles/10.3389/fpls.2016.01141/epub), [schmier2020](https://pmc.ncbi.nlm.nih.gov/articles/PMC6983247), [coco_fruit_rev](https://pmc.ncbi.nlm.nih.gov/articles/PMC9738799), [powo](https://powo.science.kew.org/), [usda_coco](https://fdc.nal.usda.gov/), [usda_cocowater](https://fdc.nal.usda.gov/) |
| ***Guettarda speciosa*** | guetarda nádherná | Tree | pobrezni_les, kerovy_pas | indopacifik | 55 | [utp](https://tropical.theferns.info/viewtropical.php?id=Guettarda+speciosa), [powo](https://powo.science.kew.org/) |
| ***Hibiscus tiliaceus*** | ibišek lipovitý | Tree | pobrezni_les, kerovy_pas, mokrad | pantropicky | 49 | [utp](https://tropical.theferns.info/viewtropical.php?id=Hibiscus+tiliaceus), [powo](https://powo.science.kew.org/) |
| ***Pandanus tectorius*** | pandán střešní | Pandan | kerovy_pas, pobrezni_les | indopacifik | 48 | [utp](https://tropical.theferns.info/viewtropical.php?id=Pandanus+tectorius), [powo](https://powo.science.kew.org/), [pandanus_rev](https://pmc.ncbi.nlm.nih.gov/articles/PMC4408760/), [englberger2003](https://repository.usp.ac.fj/5062) |
| ***Thespesia populnea*** | tespézie topolovitá | Tree | pobrezni_les, kerovy_pas | pantropicky | 46 | [utp](https://tropical.theferns.info/viewtropical.php?id=Thespesia+populnea), [powo](https://powo.science.kew.org/) |
| *Coccoloba uvifera* | hroznovec přímořský | Shrub | kerovy_pas, pobrezni_les | karibik | 51 | [utp](https://tropical.theferns.info/viewtropical.php?id=Coccoloba+uvifera), [powo](https://powo.science.kew.org/) |
| *Hippomane mancinella* | manchinela jedovatá | Tree | pobrezni_les, kerovy_pas | karibik | 55 | [utp](https://tropical.theferns.info/viewtropical.php?id=Hippomane+mancinella), [powo](https://powo.science.kew.org/) |
| *Pemphis acidula* | pemfis kyselá | Shrub | skaly, kerovy_pas | indopacifik | 55 | [utp](https://tropical.theferns.info/viewtropical.php?id=Pemphis+acidula), [powo](https://powo.science.kew.org/) |
| *Sophora tomentosa* | jerlín plstnatý | Shrub | kerovy_pas | pantropicky | 58 | [powo](https://powo.science.kew.org/) |
| ***Barringtonia asiatica*** | barringtonie asijská | Tree | pobrezni_les | indopacifik | 49 | [utp](https://tropical.theferns.info/viewtropical.php?id=Barringtonia+asiatica), [powo](https://powo.science.kew.org/) |
| ***Calophyllum inophyllum*** | krásnolist | Tree | pobrezni_les | indopacifik | 49 | [utp](https://tropical.theferns.info/viewtropical.php?id=Calophyllum+inophyllum), [powo](https://powo.science.kew.org/) |
| ***Cordia subcordata*** | kordie | Tree | pobrezni_les | indopacifik | 51 | [utp](https://tropical.theferns.info/viewtropical.php?id=Cordia+subcordata), [powo](https://powo.science.kew.org/) |
| ***Morinda citrifolia*** | morinda citrusolistá (noni) | Tree | vnitrozemi, pobrezni_les | indopacifik | 48 | [utp](https://tropical.theferns.info/viewtropical.php?id=Morinda+citrifolia), [powo](https://powo.science.kew.org/) |
| ***Pisonia grandis*** | pisonie velká | Tree | pobrezni_les, vnitrozemi | indopacifik | 50 | [utp](https://tropical.theferns.info/viewtropical.php?id=Pisonia+grandis), [thaman2015](https://repository.usp.ac.fj/id/eprint/8755/), [powo](https://powo.science.kew.org/) |
| ***Terminalia catappa*** | mandlovník mořský | Tree | pobrezni_les, vnitrozemi | pantropicky | 48 | [utp](https://tropical.theferns.info/viewtropical.php?id=Terminalia+catappa), halle1978, [powo](https://powo.science.kew.org/), [ng2015](https://pmc.ncbi.nlm.nih.gov/articles/PMC4573105) |
| *Hernandia nymphaeifolia* | hernandie leknínolistá | Tree | pobrezni_les | indopacifik | 54 | [utp](https://tropical.theferns.info/viewtropical.php?id=Hernandia+nymphaeifolia), [powo](https://powo.science.kew.org/) |
| *Ochrosia oppositifolia* | ochrosie | Tree | vnitrozemi, pobrezni_les | indopacifik | 58 | [powo](https://powo.science.kew.org/), [vandervelde2003](https://repository.si.edu/bitstream/handle/10088/5922/00503.pdf) |
| *Premna serratifolia* | premna | Shrub | vnitrozemi, pobrezni_les | indopacifik | 58 | [powo](https://powo.science.kew.org/), [vandervelde2003](https://repository.si.edu/bitstream/handle/10088/5922/00503.pdf) |
| *Artocarpus altilis* | chlebovník obecný | Tree | vnitrozemi | indopacifik | 50 | [utp](https://tropical.theferns.info/viewtropical.php?id=Artocarpus+altilis), [powo](https://powo.science.kew.org/), [usda_breadfruit](https://fdc.nal.usda.gov/) |
| *Ficus tinctoria* | fíkovník barvířský | Tree | vnitrozemi, skaly | indopacifik | 58 | [powo](https://powo.science.kew.org/), [vandervelde2003](https://repository.si.edu/bitstream/handle/10088/5922/00503.pdf) |
| *Cyrtosperma merkusii* | kyrtosperma (bažinné taro) | Herb | mokrad | indopacifik | 58 | [powo](https://powo.science.kew.org/), [vandervelde2003](https://repository.si.edu/bitstream/handle/10088/5922/00503.pdf) |

Zdroj `utp` je Useful Tropical Plants Database (K. Fern), heslo daného druhu. U všech druhů se pro
parametry PROSPECT používají typické rozsahy z Féret et al. (2017); jsou vždy označené jako odhad.

### Co je změřené a co odhadnuté

- **Ze zdrojů**: rozměry (výška, průměr kmene) u většiny hlavních druhů, srážky, teploty a pH ze
  Useful Tropical Plants, hustota dřeva u *Casuarina* (900–1 000 kg/m³) a *Bruguiera* (980 kg/m³),
  výhřevnost *Casuarina* (20,9 MJ/kg), plovací doba *Scaevola* (≥ 250 dní) a *Suriana* (≥ 5 měsíců),
  morfometrie a hustota výhonů mořských trav, gradient hustoty kmene kokosovníku (100–900 kg/m³),
  vrstvy plodu kokosu, výživové hodnoty kokosu, chlebovníku, mořské mandle a pandánu.
- **Odhady**: hustota a rozestupy v porostu, barvy (lineární RGB odhadnuté z fotografií),
  PROSPECT, Youngův modul a MOR (dopočteno z hustoty: E ≈ 0,0214·ρ GPa, MOR ≈ 0,17·ρ MPa),
  rozklad opadu, oheň a většina anatomických rozměrů. Přesný seznam má každý druh v `estimates`.
- Plovací doba kokosu (~110 dní) je běžně uváděný údaj (Edmondson 1941), v citovaných zdrojích jsme
  ho neověřili, proto je označen jako odhad.

## Výživa (survival)

Každý druh může mít v `gameplay.nutrition` seznam jedlých částí. Hodnoty jsou **na 100 g jedlé
části** (konvence USDA/FAO), takže hráčův systém hladu a žízně je může přímo sčítat:

| pole | význam pro hráče |
| --- | --- |
| `energy_kcal`, `protein_g`, `fat_g`, `carbs_g`, `fiber_g`, `sugars_g` | energie a makroživiny (hlad, výdrž) |
| `water_g` | hydratace (žízeň) |
| `potassium_mg`, `sodium_mg`, `calcium_mg`, `iron_mg`, `magnesium_mg`, `vitamin_c_mg` | elektrolyty a mikroživiny; `None` = ve zdroji chybí |
| `prep` | `Raw`, `Cooked`, `LongCooked` (rafidy, kanavanin), `Inedible` |
| `toxin`, `toxicity` | látka a závažnost 0..1 v syrovém stavu (otrava, zvracení, smrt) |
| `unit_mass_kg`, `edible_frac` | kolik jídla dá jeden sklizený kus |
| `season` | kdy je část k dispozici |
| `source`, `odhad` | odkud hodnota je |

Validace kontroluje, že součet složek nepřesahuje 100 g a že energie odpovídá makroživinám podle
Atwaterových faktorů (4/9/4 kcal/g, vláknina 2 kcal/g) s tolerancí 30 %.

| druh | část | příprava | kcal | bílkoviny g | tuk g | sacharidy g | voda g | toxicita | zdroj |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| *Enhalus acoroides* | semena | Raw | 140 | 5.0 | 1.0 | 28.0 | 60.0 | 0.0 | odhad |
| *Sesuvium portulacastrum* | listy (dužnaté) | Cooked | 20 | 1.5 | 0.3 | 3.5 | 92.0 | 0.05 | odhad |
| *Vigna marina* | mladé lusky a semena | Cooked | 110 | 7.0 | 0.5 | 20.0 | 70.0 | 0.0 | odhad |
| *Canavalia rosea* | semena (zralá) | LongCooked | 340 | 25.0 | 2.5 | 55.0 | 10.0 | 0.4 | odhad |
| *Coccoloba uvifera* | plody (hrozen) | Raw | 70 | 0.5 | 0.3 | 17.0 | 80.0 | 0.0 | odhad |
| *Pandanus tectorius* | dužnatá báze peckovic (oplodí) | Raw | 80 | 1.3 | 0.7 | 17.0 | 80.0 | 0.0 | pandanus_rev |
| *Cocos nucifera* | kokosová voda (mladý zelený ořech) | Raw | 19 | 0.72 | 0.2 | 3.71 | 95.0 | 0.0 | usda_cocowater |
| *Cocos nucifera* | dužina (tuhý endosperm zralého ořechu) | Raw | 354 | 3.33 | 33.49 | 15.23 | 46.99 | 0.0 | usda_coco |
| *Cocos nucifera* | palmové srdce (vrcholový meristém) | Raw | 40 | 2.5 | 0.5 | 6.0 | 89.0 | 0.0 | odhad |
| *Terminalia catappa* | semeno (mořská mandle) | Raw | 593 | 25.0 | 52.0 | 12.0 | 4.0 | 0.0 | odhad |
| *Barringtonia asiatica* | semeno | Inedible | 0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.8 | utp |
| *Cordia subcordata* | plod | Raw | 60 | 0.8 | 0.5 | 14.0 | 82.0 | 0.1 | odhad |
| *Hippomane mancinella* | plod (manchinela) | Inedible | 0 | 0.0 | 0.0 | 0.0 | 0.0 | 1.0 | utp |
| *Morinda citrifolia* | plod (zralý, měkký) | Raw | 35 | 0.6 | 0.3 | 8.0 | 89.0 | 0.1 | odhad |
| *Artocarpus altilis* | plod (zralý, škrobový) | Cooked | 103 | 1.07 | 0.23 | 27.12 | 70.65 | 0.0 | usda_breadfruit |
| *Cyrtosperma merkusii* | hlíza | LongCooked | 120 | 0.8 | 0.2 | 28.0 | 70.0 | 0.35 | odhad |
| *Portulaca lutea* | listy a stonky | Raw | 20 | 2.0 | 0.4 | 3.4 | 92.9 | 0.05 | odhad |

Doporučený model hráče (k implementaci se systémem hráče): bazální metabolismus podle Mifflina-St Jeora
plus výdej podle činnosti (MET: chůze 3,5, plavání 6–8, kácení 6), voda 2,5–3,5 l/den v tropech
(pocení roste s teplotou a námahou), sodík a draslík jako samostatné zásoby (kokosová voda doplní
draslík, mořská voda a *Sesuvium* sodík, ale zvýší žízeň), trávení s rychlostí podle vlákniny a tuku.
Toxiny mají vlastní stav (dávka/hmotnost těla). Podrobný návrh bude součástí systému hráče.

## Anatomie: vnitřní stavba jako objemový materiál

Materiál se počítá funkcí `f(bod, věk, seed) → (barva, hustota, vlhkost, pletivo)`, takže řez může vést
kudykoli (zásek sekerou, štípnutí polena, rozbití kokosu) a vždy odpovídá stavbě druhu.

- **Dvouděložné stromy (`Dicot`)**: vnější borka s prasklinami (tloušťka kolísá po obvodu), lýko,
  kambium, běl a jádro s nepravidelnou hranicí, přírůstkové zóny (v tropech slabý kontrast a velká
  nepravidelnost), tmavší pozdní dřevo, dřeňové paprsky, cévy (póry podle průměru a hustoty), suky
  vycházející ze dřeně, dřeň. Barvy jádra a běle jsou podle popisů ve zdrojích (např. *Calophyllum*:
  narůžovělé až červenohnědé jádro a 5–10 cm pás světlé běle; *Cordia*: hnědé jádro s fialovým
  nádechem ostře oddělené od žlutohnědé běle; *Thespesia*: tmavé jádro s fialovým žilkováním).
- **Palmy a pandán (`Monocot`)**: žádné letokruhy. Roztroušené cévní svazky jako Poissonovo pole,
  jejichž hustota roste k obvodu podle (r/R)² (Rich 1987) a k bázi (FAO, Meylan 1978). Každý svazek má
  tmavou vláknitou pochvu na straně k obvodu a světlejší xylém a floém. Kokosovník má ~20 000 svazků
  v řezu (Front. Plant Sci. 2016), hustotu 100 kg/m³ v jádře nahoře až 900 kg/m³ u obvodu báze
  a vlhkost 400 % → 50 % (FAO). Na povrchu jizvy po listech (prstence).
- **Plody**: vrstvy od povrchu dovnitř s tloušťkou, barvou, hustotou a příznakem vláknitosti (vlákna
  podél dlouhé osy). Kokos: exokarp 0,1 mm, vláknitý mezokarp ~35 mm (silnější u stopky), endokarp
  ~4 mm se třemi klíčními póry na distálním konci, osemení, bílá dužina (tloušťka roste se zralostí),
  dutina s vodou (Schmier et al. 2020, přehled PMC9738799).
- **Listy a kořeny**: tloušťka čepele, žilnatina, řapík, vosk; typ kořenů (svazčité, chůdovité,
  pneumatofory, opěrné, hlíza) s popisem řezu.

Kontrola: test `rez_kmenem_palmy_a_stromu_do_png` ověřuje gradient hustoty a svazků u kokosovníku a
pořadí pletiv u stromu a uloží řezy do `target/anatomy/` (vlevo příčný, vpravo podélný řez).
Test `rez_kokosem_do_png` ověří pořadí vrstev kokosu (zralý a mladý ořech). WGSL verze se validuje
přes naga (`wgsl_anatomie_je_validni`).

## Rozmístění (`placement.rs`)

1. **Pole stanoviště** (mřížka 2 m) z `gen::Terrain`: výška, sklon, znaménková vzdálenost od čáry
   přílivu (chamferová transformace), **expozice** jako délka otevřené vody proti pasátu (3 paprsky
   ±25°), **solná sprška** (návětrná strana hluboko do vnitrozemí, závětrná jen u čáry; nad vodou podle
   expozice), slanost půdy (‰), skála, substrát (dno, bahno v závětrných mělčinách, písek a korálová drť
   na pláži, hlína ve vnitrozemí).
   **Dočasné** (do půdního modelu z návrhu): vlhkost ze sladkovodní čočky (hladina stoupá od pobřeží,
   Ghyben-Herzberg) a akumulace odtoku D8; živiny podle stáří půdy (vzdálenost od pobřeží).
2. **Vhodnost** = příslušnost k zóně (měkké rozsahy) × nároky druhu × početnost v biomu.
3. **Instance** od nejvyšších druhů: jitterovaná mřížka kandidátů, akceptace podle hustoty, shlukování
   šumem, **stín** od již umístěných korun (relativní světlo vs. `min_rel_light`), rozestupy, náklon po
   větru a k moři podle expozice, velikost podle věku a kvality stanoviště. Když se překročí strop,
   hustota všech druhů se rovnoměrně sníží a rozmístění se zopakuje. Palmy navíc respektují kapacitu
   mřížky trasování rendereru (7 palem na buňku 32 m).
4. **Hustotní pole** (4 m) pro trávy, plazivky, byliny a mořské trávy: pokryvnost 0..1 podle vhodnosti,
   shluků a světla pod korunami.

Deterministické pro stejný terén, data a seed. Na ostrově se seedem 7: ~1 800 instancí za ~0,9 s.

## Vykreslení vegetace

**Aktualizace 21. 12. 2026:** kostru stromů, keřů a mangrovů nově vytváří simulace růstu (soutěž pupenů
o světlo, Borchert–Honda, opad větví – `src/eco/growth.rs`), povrch je jeden hladký celek s límci větví
(`src/eco/treemesh.rs`), kůra se počítá podél os (`barkGrowth` ve `veg.wgsl`) a listy kreslí GPU z popisu
(`src/shaders/leaf.wgsl`). Podrobnosti a zdroje: `docs/stromy_rust.md`. Text níže popisuje předchozí stav.

**Stav (prosinec 2026):** stromy, keře, pandány a mangrovy se kreslí jako skutečná geometrie
vygenerovaná z růstu (`src/eco/shape.rs`, renderer `src/veg.rs`, shader `src/shaders/veg.wgsl`):

- kostra: kolonizace prostoru v obalu koruny podle architektury (Aubréville = patra větví u *Terminalia*,
  Massart = kuželovitá koruna u *Casuarina*), keře z více stonků, pandán s vidličnatým větvením,
  opěrnými kořeny a suknicí suchých listů, kořenovník s chůdovitými kořeny; tloušťka větví podle
  pipe modelu (n = 2,3);
- listy: jednotlivé polygony s obrysem podle typu listu, prohnutím podél žilky a prověšením, v růžicích
  na koncích a podél tenkých větviček ve vnějším plášti koruny; počet listů v růžici z listové plochy;
- 2 tvarové varianty na druh × 3 úrovně detailu (do 26 m každý list, do 95 m méně a větších listů,
  dál siluetní úroveň se stejnou listovou plochou); instance s otočením, měřítkem a náklonem;
- rasterizace do vlastního cíle (barva + vzdálenost), složení s ray-marchovanou scénou podle vzdálenosti,
  stínová mapa ze slunce (2048², ostrov) pro stíny vegetace na terénu, palmách i na sobě;
- materiál: list s difuzní propustností (prosvícení zezadu), voskovým leskem a barevnou variací,
  kůra s brázdami (Voronoi protažený podél osy) a lišejníkem.

Ladicí klávesy: **G** vypne/zapne vegetaci (srovnání výkonu), **V** starý SDF náhled rozmístění.

Zbývá (další kroky): vítr (pohyb listů a větví), kůra podle druhu (kosočtverečné brázdy *Calophyllum*,
prstence pandánu), palmy jako geometrie (25–35 listů s ~200 lístky), stébla trav a plazivky z hustotních
polí, kaskádové stíny pro ostré stíny zblízka, sezónní změny barvy listů, ořez podle zakrytí (Hi-Z),
porovnání s fotografiemi u každého druhu.

## Porovnání s fotografiemi

Reference: výsledky vyhledávání obrázků (Bing Images, prosinec 2026) pro „coconut palm trunk cross section“,
„atoll coconut palm grove scaevola beach vegetation“ a „coconut husk shell meat cut in half“. Fotografie
sloužily jen k porovnání, do projektu se nekopírují.

| druh / prvek | co ukazují fotografie | render a provedená úprava | zbývající rozdíl |
| --- | --- | --- | --- |
| kokosovník – řez kmenem | celý řez rezavě až oranžovohnědý (oxidace), husté jemné tmavé tečky svazků všude, tmavší úzký okraj, radiální trhliny z vysychání | parenchym změněn ze světle krémové na rezavě hnědou, svazky tmavší; gradient hustoty zůstal podle FAO a Rich 1987 | chybí radiální trhliny z vysychání (závisí na vlhkosti a čase od řezu – patří do fyziky dřeva) a změna barvy čerstvý → oxidovaný řez |
| kokos – řez | zralý: hrubé rezavě oranžové vlákno, tenká tmavohnědá skořápka, bílá dužina ~1 cm; mladý: zelená slupka a smetanově bílé vlákno | barva vlákna zralého ořechu rezavě oranžová, u mladého se míchá ke smetanové podle zralosti (CPU i WGSL) | vlákna v renderu jemnější než skutečná (chybí jednotlivá hrubá vlákna a volné třásně na řezu) |
| kokosový háj na pláži | kmeny u pláže silně prohnuté a nakloněné k moři, koruny s 25–35 listy, před palmami souvislá živá stěna keřů *Scaevola* 1–3 m, pod hájem písek s opadem a semenáčky | maximální náklon kokosovníku zvýšen na 0,6; *Scaevola* je v datech nejpočetnější keř keřového pásu (~400 instancí) | renderer kreslí 10 listů na korunu; keře zatím nevykresleny; terén pod hájem je zelený trávník místo písku s opadem (napojit barvu terénu na pokryvnost vegetace a opad) |
| *Calophyllum*, *Cordia*, *Casuarina* – řezy | (porovnáno s popisy ve zdrojích) | jádro/běl podle popisů, slabé přírůstky, borka s prasklinami | barvy jsou odhad; chybí lesk a textura vláken v podélném řezu |
| ostatní formy | – | zatím nevykresleny | – |

## Validace a testy

`cargo test` (`src/eco/tests.rs`): načtení všech souborů, validace (rozsahy, povinná pole, existující
zóny a druhy, konzistence výživy a anatomie), detekce chyb ve špatných datech, determinismus,
rozpočet instancí, kokosovníky jen v pobřežních zónách, mangrovy jen v mělké chráněné vodě, mořské
trávy jen pod vodou, řezy anatomií do PNG, validace WGSL. Diagnostika polí stanoviště:
`cargo test --release diagnostika -- --ignored --nocapture`.
