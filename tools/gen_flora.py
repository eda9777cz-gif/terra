#!/usr/bin/env python3
"""Generátor RON souborů flóry pro Terra (jednorázový autorský nástroj).
Hodnoty ze zdrojů se zapisují do `meas` (cesta pole -> hodnota, klíč zdroje);
vše ostatní pochází z výchozích hodnot formy nebo z odhadu a dostane záznam odhad: true.
"""
import copy, os, sys

OUT = sys.argv[1] if len(sys.argv) > 1 else "data/flora"

def utp_url(latin):
    return "https://tropical.theferns.info/viewtropical.php?id=" + latin.replace(" ", "+")

SRC = {
    "fao_coco": ("FAO: kapitola o struktuře a vlastnostech kokosového dřeva (hustota 100–900 kg/m³ podle výšky a vzdálenosti od středu, vlhkost 50–400 %).", "https://www.fao.org/4/W7731E/w7731e07.htm"),
    "meylan1978": ("Meylan B. A. (1978): Density variation within Cocos nucifera stems. New Zealand Journal of Forestry Science 8: 369–383.", "https://www.scionresearch.com/__data/assets/pdf_file/0006/58992/NZJFS831978MEYLAN369_383.pdf"),
    "rich1987": ("Rich P. M. (1987): Mechanical structure of the stem of arborescent palms. Botanical Gazette 148: 42–50 (radiální gradient hustoty ~ (r/R)²; shrnuto v MIT OCW 3.054, přednáška 18).", "https://ocw.mit.edu/courses/3-054-cellular-solids-structure-properties-and-applications-spring-2015/"),
    "fps2016": ("Studie mechanické efektivity kmene kokosovníku (cocowood): ~20 000 cévních svazků v příčném řezu, hustší pletivo k obvodu a bázi. Frontiers in Plant Science 7: 1141 (2016).", "https://www.frontiersin.org/journals/plant-science/articles/10.3389/fpls.2016.01141/epub"),
    "schmier2020": ("Schmier S., Hosoda N., Speck T. (2020): Hierarchical structure of the Cocos nucifera (coconut) endocarp. Molecules 25: 223 (mezokarp 3–4 cm, endokarp 2,5–4,7 mm, endokarp 116,5 × 92,8 mm).", "https://pmc.ncbi.nlm.nih.gov/articles/PMC6983247"),
    "coco_fruit_rev": ("Přehled morfologie a anatomie plodu kokosovníku (exokarp ~0,1 mm, mezokarp 1–5 cm, endokarp 3–6 mm), PMC9738799 (2022).", "https://pmc.ncbi.nlm.nih.gov/articles/PMC9738799"),
    "thal_andaman": ("Morfometrie, hustota výhonů a biomasa Thalassia hemprichii, jižní Andamany (délka listu 60 mm, šířka 4,4 mm, 591 výhonů/m²).", "https://core.ac.uk/works/83107952"),
    "gazi2017": ("Tabulka hustoty výhonů a výšky porostu mořských trav v zálivu Gazi, Keňa (PLOS ONE 2017, PMC5425023).", "https://pmc.ncbi.nlm.nih.gov/articles/PMC5425023/table/pone.0177001.t001"),
    "hainan2023": ("Morfologie Thalassia hemprichii v zálivu Xincun, Hainan: délka listu 7–15 cm, šířka 8,7–11,9 mm (Progress in Fishery Sciences 2023).", "https://doaj.org/article/1f0e623d1bd84a95a429f5e128425c46"),
    "lizard": ("Leon J. X., Phinn S. R.: mapování mořských trav (Thalassia hemprichii, Halodule uninervis) v mělké vodě 0–5 m, Lizard Island, Velký bariérový útes.", "https://core.ac.uk/download/43364867.pdf"),
    "nzpcn": ("NZ Plant Conservation Network: Lepturus repens – poléhavá tráva tvořící rohože přes 2 m s dlouhými výběžky.", "https://nzpcn.org.nz/flora/species/lepturus-repens"),
    "ausgrass": ("AusGrass2: Lepturus repens – písek a korálový písek nad čárou přílivu, s Thuarea involuta, Spinifex, Sporobolus virginicus.", "https://ausgrass2.myspecies.info/node/1281"),
    "lonard1997": ("Lonard R. I., Judd F. W. (1997): The Biological Flora of Coastal Dunes and Wetlands: Sesuvium portulacastrum. Journal of Coastal Research 13: 96–104.", "https://journals.flvc.org/jcr/article/download/80108/77368"),
    "usgs_strand": ("USGS NVCS: havajské pobřežní mokřady a pobřežní pás (Sesuvium, Fimbristylis cymosa, Ipomoea pes-caprae, Vigna marina; porost pod 0,25 m).", "https://www1.usgs.gov/csas/nvcs/unitDetails/860836"),
    "thaman2015": ("Thaman R. R., Tye A. (2015): Flora of Kiritimati (Christmas) Atoll. Atoll Research Bulletin 608 (typy vegetace: Pisonia, Tournefortia, Scaevola, Suriana).", "https://repository.usp.ac.fj/id/eprint/8755/"),
    "vandervelde2003": ("Vander Velde N. (2003): The vascular plants of Majuro Atoll, Marshall Islands. Atoll Research Bulletin 503.", "https://repository.si.edu/bitstream/handle/10088/5922/00503.pdf"),
    "pacsci_atoll": ("Článek o vegetaci a zonaci atolů Marshallových ostrovů (Pacific Science, University of Hawaii): zonace od moře, rozdíl malých a velkých ostrůvků.", "https://core.ac.uk/download/5098363.pdf"),
    "powo": ("Plants of the World Online, Royal Botanic Gardens Kew – taxonomie a areál.", "https://powo.science.kew.org/"),
    "feret2017": ("Féret J.-B., Gitelson A. A., Noble S. D., Jacquemoud S. (2017): PROSPECT-D. Remote Sensing of Environment 193: 204–215 (typické rozsahy N, Cab, Car, Cw, Cm).", ""),
    "olson1963": ("Olson J. S. (1963): Energy storage and the balance of producers and decomposers. Ecology 44: 322–331 (exponenciální model rozkladu, konstanta k).", ""),
    "halle1978": ("Hallé F., Oldeman R. A. A., Tomlinson P. B. (1978): Tropical Trees and Forests: An Architectural Analysis. Springer.", ""),
    "usda_coco": ("USDA FoodData Central, SR Legacy 12104: Nuts, coconut meat, raw (na 100 g: 354 kcal, voda 46,99 g, bílkoviny 3,33 g, tuk 33,49 g, sacharidy 15,23 g, vláknina 9 g).", "https://fdc.nal.usda.gov/"),
    "usda_cocowater": ("USDA FoodData Central, SR Legacy 12119 (FDC 170174): Nuts, coconut water (na 100 g: 19 kcal, sacharidy 3,71 g, K 250 mg, Na 105 mg).", "https://fdc.nal.usda.gov/"),
    "usda_breadfruit": ("USDA FoodData Central, SR Legacy: Breadfruit, raw (na 100 g: 103 kcal, voda 70,65 g, sacharidy 27,12 g, vláknina 4,9 g, K 490 mg, vitamin C 29 mg).", "https://fdc.nal.usda.gov/"),
    "ng2015": ("Ng S. et al. (2015): Physicochemical properties of Malaysian-grown tropical almond nuts (Terminalia catappa). J. Food Sci. Technol. (bílkoviny 18–41 %, olej 43–64 %, energie ~593 kcal/100 g).", "https://pmc.ncbi.nlm.nih.gov/articles/PMC4573105"),
    "pandanus_rev": ("Přehled Pandanus (PMC4408760): 100 g jedlého oplodí – voda 80 g, sacharidy 17 g, bílkoviny 1,3, tuk 0,7, vláknina 3,5 g; beta-karoten 19–19 000 µg.", "https://pmc.ncbi.nlm.nih.gov/articles/PMC4408760/"),
    "englberger2003": ("Englberger L. et al. (2003): Provitamin A carotenoid content of different cultivars of edible pandanus fruits. J. Food Composition and Analysis 16: 237–247.", "https://repository.usp.ac.fj/5062"),
    "cocoskeeling": ("Wikipedie: Flora of the Cocos (Keeling) Islands – Melanthera biflora (plážová slunečnice) původní.", "https://en.wikipedia.org/wiki/Flora_of_the_Cocos_(Keeling)_Islands"),
    "onotoa1957": ("Předběžná zpráva o flóře atolu Onotoa (Gilbertovy o., 1957): v kokosových hájích přízemní porost Lepturus, Fimbristylis, Triumfetta, Euphorbia, mezi trsy sinice a mechy.", "https://repository.si.edu/bitstreams/2fb3d849-fa4f-46fa-9fcb-0dad92a2f60d/download"),
    "caroline1965": ("Clapp R. B., Sibley F. C.: Notes on the vascular flora of Caroline Atoll. Atoll Research Bulletin 145 (Boerhavia repens všudypřítomná na pláži; Tribulus).", "https://repository.si.edu/server/api/core/bitstreams/9b26d966-42db-4c91-8870-f373097f94e0/content"),
    "long_caroline": ("Long C. B.: Notes on the flora of Caroline Atoll (Boerhavia repens – světle fialové květy, stonky do 0,6 m).", "https://archive.org/download/carolineislands00long/carolineislands00long.pdf"),
    "fosberg_fsm": ("Fosberg: flóra ostrovů Mikronésie (Triumfetta procumbens, Vigna marina, Thuarea, Polypodium scolopendria u pláže; kapradiny hojné, Nephrolepis biserrata).", "https://fsm-data.sprep.org/system/files/47_5.pdf"),
    "gwdd": ("Zanne A. E. et al. (2009): Global Wood Density Database. Dryad. (Číselné hodnoty u druhů jsou odhady k ověření v databázi.)", "https://doi.org/10.5061/dryad.234"),
}

def src(key, latin=None):
    if key == "utp":
        return dict(key="utp", cite=f"Fern K.: Useful Tropical Plants Database, heslo {latin}.", url=utp_url(latin))
    c, u = SRC[key]
    return dict(key=key, cite=c, url=u)

# ------------------------------------------------------------------ výchozí hodnoty podle formy
def rgb(r, g, b): return ("rgb", r, g, b)

LEAF_GREEN = (rgb(0.045, 0.11, 0.025), rgb(0.08, 0.17, 0.04))
BARK_GREY = (rgb(0.16, 0.14, 0.12), rgb(0.26, 0.23, 0.19))

def base(form):
    """Výchozí druh podle formy – každá hodnota je odhad, dokud ji druh nepřepíše měřením."""
    d = {
        "habitat": {
            "elevation_m": (0.5, 20.0), "tide_dist_m": (5.0, 400.0), "salt_spray": 0.5,
            "soil_salinity_max_ppt": 8.0, "substrates": ["Sand", "Loam"], "soil_moisture": (0.2, 0.7),
            "min_rel_light": 0.3, "wind_tolerance": 0.6, "ph": (5.5, 8.0),
            "nutrients": {"n": "Medium", "p": "Medium", "k": "Medium"},
            "rainfall_mm": (1200.0, 3500.0), "temp_c": (15.0, 38.0), "max_slope": 0.6,
        },
        "distribution": {"zones": [], "density_per_100m2": 1.0, "min_spacing_m": 3.0,
                          "cluster_radius_m": 10.0, "cluster_prob": 0.4, "grows_under": [], "relations": ""},
        "form": {"kind": form, "architecture": "Troll", "max_height_m": 10.0, "height_m": (5.0, 10.0),
                 "trunk_diameter_m": (0.2, 0.5), "crown_radius_m": (2.0, 5.0),
                 "branching": {"angle_deg": 50.0, "internode_m": 0.08, "phyllotaxis_deg": 137.5},
                 "leaf": {"kind": "Simple", "length_m": (0.08, 0.2), "width_m": (0.04, 0.1), "count": 0},
                 "lean_max": 0.15, "wind_response": 0.4},
        "life": {"growth_m_per_yr": 0.6, "maturity_yr": 5.0, "lifespan_yr": 80.0,
                 "flowering": "AllYear", "fruiting": "AllYear", "leaf_drop": "Evergreen"},
        "reproduction": {"dispersal": ["Water"], "distance_m": 1000.0, "germination": 0.6, "float_days": None},
        "appearance": {"leaf_rgb": LEAF_GREEN, "leaf_back_rgb": rgb(0.09, 0.16, 0.06), "bark_rgb": BARK_GREY,
                       "flower_rgb": None, "fruit_rgb": None, "leaf_transmittance": 0.25, "leaf_gloss": 0.3,
                       "prospect": {"n": 1.6, "cab": 45.0, "car": 10.0, "cw": 0.018, "cm": 0.008},
                       "seasonal": "stálezelený, bez výrazných sezónních změn"},
        "mechanics": {"wood_density_kg_m3": 600.0, "youngs_gpa": 0.0, "mor_mpa": 0.0, "leaf_flexibility": 0.4},
        "decomposition": {"cn_ratio": 45.0, "lignin_pct": 20.0, "k_per_yr": 1.5},
        "fire": {"moisture_pct": 150.0, "flammability": 0.3, "heat_mj_kg": 19.0},
        "gameplay": {"edible": [], "uses": [], "hazard": "žádné", "nutrition": []},
        "anatomy": None,
    }
    f = d["form"]; h = d["habitat"]
    if form == "Palm":
        f.update(architecture="Corner", leaf={"kind": "Pinnate", "length_m": (4.0, 6.0), "width_m": (1.0, 1.6), "count": 28},
                 branching={"angle_deg": 0.0, "internode_m": 0.08, "phyllotaxis_deg": 137.5}, wind_response=0.7, lean_max=0.45)
    elif form in ("Shrub",):
        f.update(architecture="Leeuwenberg", max_height_m=4.0, height_m=(1.0, 3.0), trunk_diameter_m=(0.03, 0.12), crown_radius_m=(1.0, 3.0))
        d["distribution"].update(density_per_100m2=4.0, min_spacing_m=1.5)
    elif form == "Mangrove":
        f.update(architecture="Attims", max_height_m=12.0, height_m=(4.0, 10.0))
        h.update(elevation_m=(-1.0, 0.4), tide_dist_m=(-40.0, 5.0), soil_salinity_max_ppt=40.0, salt_spray=0.6,
                 substrates=["Mud", "Seabed", "Sand"], soil_moisture=(0.9, 1.0), max_slope=0.15)
        d["decomposition"].update(cn_ratio=60.0, lignin_pct=25.0, k_per_yr=1.2)
        d["fire"].update(moisture_pct=200.0, flammability=0.05)
    elif form in ("Creeper", "Liana"):
        f.update(architecture="neaplikovatelné (plazivá/popínavá bylina)", max_height_m=0.4, height_m=(0.1, 0.3),
                 trunk_diameter_m=(0.005, 0.015), crown_radius_m=(0.5, 3.0))
        d["mechanics"].update(wood_density_kg_m3=0.0)
        d["distribution"].update(density_per_100m2=30.0, min_spacing_m=0.3)
        d["decomposition"].update(cn_ratio=25.0, lignin_pct=10.0, k_per_yr=3.0)
    elif form in ("Grass", "Sedge", "Herb", "Fern"):
        f.update(architecture="neaplikovatelné (trs/bylina)", max_height_m=0.5, height_m=(0.1, 0.4),
                 trunk_diameter_m=(0.0, 0.0), crown_radius_m=(0.1, 0.5),
                 leaf={"kind": "Linear", "length_m": (0.05, 0.3), "width_m": (0.002, 0.006), "count": 0})
        d["mechanics"].update(wood_density_kg_m3=0.0)
        d["distribution"].update(density_per_100m2=200.0, min_spacing_m=0.1)
        d["decomposition"].update(cn_ratio=40.0, lignin_pct=8.0, k_per_yr=2.5)
        d["fire"].update(moisture_pct=100.0, flammability=0.6, heat_mj_kg=17.0)
    elif form in ("Seagrass", "Alga"):
        f.update(architecture="neaplikovatelné (klonální oddenek)", max_height_m=0.3, height_m=(0.05, 0.25),
                 trunk_diameter_m=(0.0, 0.0), crown_radius_m=(0.05, 0.2),
                 leaf={"kind": "Linear", "length_m": (0.05, 0.2), "width_m": (0.002, 0.01), "count": 3})
        h.update(elevation_m=(-5.0, -0.3), tide_dist_m=(-300.0, -2.0), salt_spray=1.0, soil_salinity_max_ppt=42.0,
                 substrates=["Seabed", "Sand", "Mud"], soil_moisture=(1.0, 1.0), min_rel_light=0.1, max_slope=0.3,
                 rainfall_mm=(0.0, 10000.0), temp_c=(18.0, 34.0), ph=(7.8, 8.4))
        d["mechanics"].update(wood_density_kg_m3=0.0, leaf_flexibility=0.95)
        d["distribution"].update(density_per_100m2=50000.0, min_spacing_m=0.03, cluster_radius_m=15.0, cluster_prob=0.6)
        d["decomposition"].update(cn_ratio=20.0, lignin_pct=5.0, k_per_yr=3.5)
        d["fire"].update(moisture_pct=800.0, flammability=0.0, heat_mj_kg=12.0)
        d["reproduction"].update(dispersal=["Water", "Vegetative"], distance_m=200.0)
        d["appearance"].update(leaf_transmittance=0.4, leaf_gloss=0.1,
                               seasonal="listy obrůstají epifyty, starší listy hnědnou; bez sezónního opadu")
    elif form == "Pandan":
        f.update(architecture="Leeuwenberg", leaf={"kind": "Sword", "length_m": (0.9, 1.5), "width_m": (0.05, 0.1), "count": 60})
    return d

def set_path(d, path, val):
    ks = path.split(".")
    for k in ks[:-1]:
        d = d[k]
    d[ks[-1]] = val

def leaf_paths(d, prefix=""):
    out = []
    for k, v in d.items():
        p = f"{prefix}.{k}" if prefix else k
        if isinstance(v, dict) and k not in ("nutrients", "prospect", "branching") and not (isinstance(v, dict) and v.get("__enum")):
            out += leaf_paths(v, p)
        else:
            out.append(p)
    return out

ESTIMATE_REASON = {
    "habitat": "nároky odvozené z popisu stanoviště ve zdrojích a z podobných pobřežních druhů",
    "distribution": "hustota a rozestupy odhadnuty z typické skladby porostu na atolech (zdroje zonace), ne z měřených ploch",
    "form": "rozměr odhadnut z popisů a fotografií druhu; zdroj číselnou hodnotu neuvádí",
    "life": "fenologie a růst odhadnuty podle formy a popisu (rychlý/pomalý růst) ve zdroji",
    "reproduction": "šíření odhadnuto z popisu ve zdroji (plave/ptáci), vzdálenost a klíčivost bez měření",
    "appearance": "barvy v lineárním RGB odhadnuty z referenčních fotografií; PROSPECT podle typických rozsahů (Féret et al. 2017)",
    "mechanics": "hustota odhadnuta ze slovního popisu dřeva ve zdroji (lehké/těžké); E a MOR dopočítány z hustoty empirickým vztahem E ≈ 0,0214·ρ GPa, MOR ≈ 0,17·ρ MPa",
    "decomposition": "C:N, lignin a k odhadnuty podle typu listu (kožovitý/měkký) z rozsahů tropického opadu",
    "fire": "vlhkost a zápalnost odhadnuty podle formy; výhřevnost typická pro dřevo 18–20 MJ/kg",
    "gameplay": "využití podle zdroje, kde je uvedeno",
    "anatomy": "anatomické rozměry odhadnuty podle typu dřeva/pletiva a obecných údajů o tropických dřevinách",
}

def fmt(v, ind=0):
    pad = "    " * ind
    if isinstance(v, bool):
        return "true" if v else "false"
    if isinstance(v, float):
        s = repr(round(v, 5))
        return s if ("." in s or "e" in s) else s + ".0"
    if isinstance(v, int):
        return str(v)
    if v is None:
        return "None"
    if isinstance(v, str):
        if v.startswith("@"):  # výčet bez uvozovek
            return v[1:]
        return '"' + v.replace("\\", "\\\\").replace('"', '\\"') + '"'
    if isinstance(v, tuple):
        if v and v[0] == "rgb":
            return "(" + ", ".join(fmt(float(x)) for x in v[1:]) + ")"
        if v and v[0] == "some":
            return "Some(" + fmt(v[1], ind) + ")"
        return "(" + ", ".join(fmt(x, ind) for x in v) + ")"
    if isinstance(v, list):
        if not v:
            return "[]"
        if all(not isinstance(x, (dict, list)) for x in v):
            return "[" + ", ".join(fmt(x, ind) for x in v) + "]"
        return "[\n" + "".join(pad + "    " + (fmt_inline(x) if is_flat(x) else fmt(x, ind + 1)) + ",\n" for x in v) + pad + "]"
    if isinstance(v, dict):
        name = v.get("__enum", "")
        items = [(k, x) for k, x in v.items() if k != "__enum"]
        return name + "(\n" + "".join(f"{pad}    {k}: {fmt(x, ind + 1)},\n" for k, x in items) + pad + ")"
    raise TypeError(v)

def is_flat(x):
    return isinstance(x, dict) and "__enum" not in x and all(isinstance(v, (str, bool, int, float)) for v in x.values())

def fmt_inline(x):
    return "(" + ", ".join(f"{k}: {fmt(v)}" for k, v in x.items()) + ")"

ENUM_FIELDS = {"substrates", "kind", "n", "p", "k", "flowering", "fruiting", "leaf_drop", "dispersal"}

def enumify(d, parent=""):
    """Řetězce ve výčtových polích převede na symboly RON."""
    if isinstance(d, dict):
        for k, v in list(d.items()):
            if k in ENUM_FIELDS and parent in ("form", "leaf", "nutrients", "life", "reproduction", "habitat") and not (k == "kind" and parent in ("root",)):
                if isinstance(v, str):
                    d[k] = "@" + v
                elif isinstance(v, list):
                    d[k] = ["@" + x for x in v]
            else:
                enumify(v, k)
    elif isinstance(d, list):
        for x in d:
            enumify(x, parent)

def derive_mech(m, measured):
    rho = m["wood_density_kg_m3"]
    if "mechanics.youngs_gpa" not in measured:
        m["youngs_gpa"] = round(0.0214 * rho, 2) if rho > 0 else 0.0
    if "mechanics.mor_mpa" not in measured:
        m["mor_mpa"] = round(0.17 * rho, 1) if rho > 0 else 0.0

# ------------------------------------------------------------------ anatomie (šablony)
def dicot(bark_mm, inner_mm, bark, inner, sap_frac, sap, heart, ring_mm, contrast, irr, vessel_um, vessels, knots=1.0, rays=8.0, sapm=90.0, heartm=50.0):
    return {"__enum": "Dicot", "bark_outer_mm": bark_mm, "bark_inner_mm": inner_mm, "bark_rgb": bark, "inner_bark_rgb": inner,
            "sapwood_frac": sap_frac, "sapwood_rgb": sap, "heartwood_rgb": heart,
            "sapwood_moisture_pct": sapm, "heartwood_moisture_pct": heartm,
            "ring_width_mm": ring_mm, "ring_contrast": contrast, "ring_irregularity": irr,
            "rays_per_mm": rays, "vessel_diam_um": vessel_um, "vessels_per_mm2": vessels, "knots_per_m": knots}

def herb(diam, col, hollow=False, succ=False):
    return {"__enum": "Herbaceous", "stem_diam_mm": diam, "rgb": col, "hollow": hollow, "succulent": succ}

def leafan(th, ven, pet, wax):
    return {"blade_thickness_mm": th, "venation": ven, "petiole": pet, "wax": wax}

def rootan(kind, depth, col, sec):
    return {"kind": kind, "depth_m": depth, "rgb": col, "section": sec}

def fruit(kind, L, D, mass, layers, cav, cavcol, notes):
    return ("some", {"kind": kind, "length_m": L, "diameter_m": D, "mass_kg": mass,
                      "layers": [{"name": n, "thickness_mm": t, "rgb": c, "fibrous": f, "density_kg_m3": de} for (n, t, c, f, de) in layers],
                      "cavity_frac": cav, "cavity_rgb": cavcol, "notes": notes})

def food(part, prep, unit, frac, kcal, prot, fat, carb, fib, water, source, odhad, sugars=None, k=None, na=None, ca=None, fe=None, mg=None, vc=None,
         toxin="žádný", tox=0.0, season="AllYear", note=""):
    return {"part": part, "prep": "@" + prep, "unit_mass_kg": unit, "edible_frac": frac, "energy_kcal": kcal, "protein_g": prot, "fat_g": fat,
            "carbs_g": carb, "fiber_g": fib, "sugars_g": ("some", sugars) if sugars is not None else None, "water_g": water,
            "potassium_mg": ("some", k) if k is not None else None, "sodium_mg": ("some", na) if na is not None else None,
            "calcium_mg": ("some", ca) if ca is not None else None, "iron_mg": ("some", fe) if fe is not None else None,
            "magnesium_mg": ("some", mg) if mg is not None else None, "vitamin_c_mg": ("some", vc) if vc is not None else None,
            "toxin": toxin, "toxicity": tox, "season": "@" + season, "source": source, "odhad": odhad, "note": note}

def anat(stem, leaf, root, fr=None, notes=""):
    return {"stem": stem, "fruit": fr if fr else None, "leaf": leaf, "root": root, "notes": notes}

# ------------------------------------------------------------------ druhy
SPECIES = []

def sp(id, latin, cs, en, fam, form, region, zones, key=False, srcs=("utp",), meas=None, est=None, anatomy=None, reason=None):
    """meas: {cesta: hodnota} z citovaných zdrojů; est: {cesta: hodnota} vlastní odhady."""
    d = base(form)
    d["distribution"]["zones"] = zones
    for p, v in (est or {}).items():
        set_path(d, p, v)
    for p, v in (meas or {}).items():
        set_path(d, p, v)
    d["anatomy"] = anatomy
    measured = set((meas or {}).keys())
    derive_mech(d["mechanics"], measured)
    # odhady: všechna pole mimo měřená
    ests = []
    for p in leaf_paths({k: d[k] for k in ("habitat", "distribution", "form", "life", "reproduction", "appearance", "mechanics", "decomposition", "fire")}):
        if p in measured or p in ("form.kind", "distribution.zones", "distribution.grows_under", "distribution.relations", "appearance.seasonal"):
            continue
        if any(m.startswith(p + ".") for m in measured):
            continue
        grp = p.split(".")[0]
        r = (reason or {}).get(p) or ESTIMATE_REASON[grp]
        ests.append({"field": p, "odhad": True, "reason": r})
    ests.append({"field": "anatomy", "odhad": True, "reason": (reason or {}).get("anatomy", ESTIMATE_REASON["anatomy"])})
    sources = [src(s, latin) for s in srcs] + [src("feret2017")]
    rec = {"id": id, "latin": latin, "name_cs": cs, "name_en": en, "family": fam, "key_species": key, "region": region,
           "sources": sources, "estimates": ests}
    rec.update(d)
    SPECIES.append(rec)

R = rgb
# ---------- 1) mořské trávy a řasy
SEAGRASS_ANAT = lambda w, col: anat(herb(w, col), leafan(0.25, "souběžná", "listová pochva obepíná oddenek", 0.0),
                                    rootan("oddenek s kořeny", 0.15, R(0.55, 0.45, 0.3), "plazivý oddenek s uzlinami, vzdušná pletiva (aerenchym) v kůře"))
sp("thalassia_hemprichii", "Thalassia hemprichii", "thalasie Hemprichova", "Pacific turtlegrass", "Hydrocharitaceae", "Seagrass", "indopacifik",
   ["laguna_trava"], key=True, srcs=("thal_andaman", "gazi2017", "hainan2023", "lizard", "powo"),
   meas={"form.leaf.length_m": (0.06, 0.15), "form.leaf.width_m": (0.0044, 0.012), "form.height_m": (0.06, 0.18),
         "distribution.density_per_100m2": 60000.0, "habitat.elevation_m": (-5.0, -0.3)},
   est={"form.leaf.kind": "Linear", "appearance.leaf_rgb": (R(0.04, 0.09, 0.03), R(0.07, 0.13, 0.04))},
   anatomy=SEAGRASS_ANAT(2.4, R(0.5, 0.45, 0.3)))
sp("halodule_uninervis", "Halodule uninervis", "halodule jednožilná", "Narrowleaf seagrass", "Cymodoceaceae", "Seagrass", "indopacifik",
   ["laguna_trava"], srcs=("lizard", "powo"), est={"form.leaf.length_m": (0.05, 0.2), "form.leaf.width_m": (0.0005, 0.0035), "habitat.elevation_m": (-3.0, -0.2)},
   anatomy=SEAGRASS_ANAT(1.0, R(0.45, 0.4, 0.28)))
sp("syringodium_isoetifolium", "Syringodium isoetifolium", "syringodium šídlolisté", "Noodle seagrass", "Cymodoceaceae", "Seagrass", "indopacifik",
   ["laguna_trava"], srcs=("gazi2017", "powo"), meas={"distribution.density_per_100m2": 435000.0, "form.height_m": (0.2, 0.26)},
   est={"form.leaf.length_m": (0.07, 0.3), "form.leaf.width_m": (0.001, 0.002), "habitat.elevation_m": (-6.0, -0.8)},
   anatomy=SEAGRASS_ANAT(1.5, R(0.45, 0.4, 0.28)))
sp("enhalus_acoroides", "Enhalus acoroides", "enhalus puškvorcovitý", "Tape seagrass", "Hydrocharitaceae", "Seagrass", "indopacifik",
   ["laguna_trava"], srcs=("gazi2017", "powo"), meas={"distribution.density_per_100m2": 24800.0, "form.height_m": (0.5, 0.6)},
   est={"form.max_height_m": 1.0, "form.leaf.length_m": (0.3, 1.0), "form.leaf.width_m": (0.0125, 0.0175), "habitat.elevation_m": (-4.0, -0.3)},
   anatomy=SEAGRASS_ANAT(10.0, R(0.4, 0.33, 0.2)))
sp("halimeda_opuntia", "Halimeda opuntia", "halimeda", "Watercress alga", "Halimedaceae", "Alga", "pantropicky",
   ["laguna_trava", "skaly"], srcs=("powo",), est={"form.leaf.kind": "None", "form.height_m": (0.05, 0.25), "distribution.density_per_100m2": 2000.0,
   "habitat.substrates": ["Seabed", "Rock", "CoralRubble"], "appearance.leaf_rgb": (R(0.05, 0.12, 0.04), R(0.1, 0.18, 0.07)), "appearance.prospect": None},
   reason={"anatomy": "zvápenatělé segmenty (aragonit) spojené nezvápenatělými klouby – obecný popis řasy, rozměry odhadnuty"},
   anatomy=anat(herb(3.0, R(0.55, 0.62, 0.45)), leafan(1.2, "bez žilnatiny (sifonální stélka)", "není", 0.0), rootan("rhizoidy", 0.03, R(0.6, 0.58, 0.5), "svazek rhizoidů uchycený v písku")))
sp("thalassia_testudinum", "Thalassia testudinum", "thalasie želví", "Turtle grass", "Hydrocharitaceae", "Seagrass", "karibik",
   ["laguna_trava"], srcs=("powo",), est={"form.leaf.length_m": (0.1, 0.35), "form.leaf.width_m": (0.004, 0.012), "habitat.elevation_m": (-10.0, -0.3)},
   anatomy=SEAGRASS_ANAT(3.0, R(0.5, 0.45, 0.3)))

# ---------- 2) mangrovy
sp("rhizophora_mucronata", "Rhizophora mucronata", "kořenovník špičatý", "Loop-root mangrove", "Rhizophoraceae", "Mangrove", "indopacifik",
   ["mangrove"], key=True, srcs=("utp", "powo"),
   meas={"form.max_height_m": 27.0, "form.trunk_diameter_m": (0.5, 0.7), "habitat.rainfall_mm": (1000.0, 3000.0), "habitat.temp_c": (15.0, 32.0),
         "habitat.substrates": ["Mud", "Seabed"]},
   est={"form.height_m": (4.0, 12.0), "form.crown_radius_m": (2.0, 5.0), "form.leaf.length_m": (0.09, 0.18), "form.leaf.width_m": (0.05, 0.1),
        "mechanics.wood_density_kg_m3": 1000.0, "reproduction.float_days": 120.0, "reproduction.dispersal": ["Water"],
        "appearance.bark_rgb": (R(0.12, 0.1, 0.09), R(0.2, 0.17, 0.14)), "appearance.leaf_gloss": 0.6},
   reason={"reproduction.float_days": "zdroj uvádí, že spadlé propagule zůstávají životaschopné několik měsíců (~120 dní)",
           "mechanics.wood_density_kg_m3": "zdroj: dřevo těžké, tvrdé, velmi křehké; číselně odhad"},
   anatomy=anat(dicot(8.0, 4.0, R(0.15, 0.12, 0.1), R(0.45, 0.2, 0.12), 0.25, R(0.75, 0.6, 0.25), R(0.45, 0.13, 0.06), 2.5, 0.4, 0.3, 90.0, 25.0),
                leafan(0.6, "zpeřená, střední žebro výrazné", "krátký tlustý řapík", 0.6),
                rootan("chůdovité", 1.5, R(0.25, 0.2, 0.15), "chůdovité kořeny s lenticelami a aerenchymem, řez červenohnědý"),
                fruit("propagule (živorodost)", 0.7, 0.02, 0.08, [("hypokotyl – pokožka", 0.5, R(0.15, 0.22, 0.06), False, 1000.0),
                      ("kůra hypokotylu", 6.0, R(0.55, 0.6, 0.3), False, 900.0)], 0.0, R(0, 0, 0),
                      "hypokotyl přes 100 cm dlouhý (nejdelší v rodu podle zdroje)"),
                notes="jádro tmavě oranžovočervené s tmavými přírůstky, běl jasně žlutá (zdroj); kůra bohatá na taniny 8–40 %"))
sp("rhizophora_mangle", "Rhizophora mangle", "kořenovník mangle", "Red mangrove", "Rhizophoraceae", "Mangrove", "karibik",
   ["mangrove"], srcs=("powo",), est={"mechanics.wood_density_kg_m3": 950.0, "form.height_m": (3.0, 10.0), "reproduction.float_days": 90.0},
   anatomy=anat(dicot(7.0, 4.0, R(0.15, 0.12, 0.1), R(0.45, 0.2, 0.12), 0.25, R(0.7, 0.55, 0.3), R(0.42, 0.14, 0.08), 2.5, 0.4, 0.3, 90.0, 25.0),
                leafan(0.6, "zpeřená", "krátký řapík", 0.6), rootan("chůdovité", 1.2, R(0.25, 0.2, 0.15), "chůdovité kořeny s aerenchymem")))
sp("bruguiera_gymnorrhiza", "Bruguiera gymnorrhiza", "bruguiera", "Large-leafed mangrove", "Rhizophoraceae", "Mangrove", "indopacifik",
   ["mangrove"], key=True, srcs=("utp", "powo"),
   meas={"form.max_height_m": 36.0, "form.trunk_diameter_m": (0.4, 0.9), "habitat.soil_salinity_max_ppt": 30.0,
         "habitat.rainfall_mm": (1000.0, 8000.0), "habitat.temp_c": (15.0, 30.0), "mechanics.wood_density_kg_m3": 980.0},
   est={"form.height_m": (6.0, 16.0), "habitat.elevation_m": (-0.4, 0.5), "habitat.tide_dist_m": (-15.0, 8.0),
        "form.leaf.length_m": (0.08, 0.22), "form.leaf.width_m": (0.04, 0.08), "appearance.flower_rgb": R(0.6, 0.08, 0.05)},
   reason={"habitat.elevation_m": "zdroj: pevninská strana mangrovů, sušší provzdušněná půda – posunuto výš než Rhizophora"},
   anatomy=anat(dicot(10.0, 4.0, R(0.2, 0.17, 0.14), R(0.5, 0.25, 0.15), 0.3, R(0.6, 0.45, 0.3), R(0.38, 0.14, 0.08), 3.0, 0.35, 0.3, 80.0, 20.0),
                leafan(0.55, "zpeřená", "řapík 2–4 cm", 0.6), rootan("kolenovité a opěrné", 1.0, R(0.3, 0.22, 0.15), "kolenovité pneumatofory s aerenchymem"),
                notes="jádro červenohnědé, ostře oddělené od světle hnědé běle (zdroj); salinita nad 3 % NaCl druh hubí (zdroj) – mez 30 ‰"))
sp("avicennia_marina", "Avicennia marina", "kolíkovník přímořský", "Grey mangrove", "Acanthaceae", "Mangrove", "indopacifik",
   ["mangrove"], key=True, srcs=("utp", "powo"),
   meas={"form.height_m": (1.0, 10.0), "form.max_height_m": 25.0, "form.trunk_diameter_m": (0.2, 0.4), "habitat.ph": (6.0, 8.5),
         "habitat.rainfall_mm": (1000.0, 4000.0), "habitat.temp_c": (8.0, 39.0), "habitat.substrates": ["Mud", "Sand", "Seabed"]},
   est={"habitat.soil_salinity_max_ppt": 60.0, "habitat.elevation_m": (-0.8, 0.5), "mechanics.wood_density_kg_m3": 850.0,
        "appearance.leaf_back_rgb": R(0.35, 0.36, 0.3), "appearance.bark_rgb": (R(0.35, 0.33, 0.28), R(0.5, 0.48, 0.42)), "form.architecture": "Rauh"},
   reason={"habitat.soil_salinity_max_ppt": "zdroj: přežívá ve velmi slaných sezónně vysychajících polohách, listy vylučují sůl; číselná mez odhad"},
   anatomy=anat(dicot(4.0, 3.0, R(0.4, 0.38, 0.32), R(0.5, 0.45, 0.3), 0.5, R(0.6, 0.55, 0.42), R(0.5, 0.45, 0.33), 2.0, 0.3, 0.6, 60.0, 50.0),
                leafan(0.5, "zpeřená", "krátký řapík", 0.3), rootan("pneumatofory", 0.6, R(0.4, 0.35, 0.28), "tužkovité pneumatofory s aerenchymem z vodorovných kořenů"),
                notes="šedé až nažloutlé dřevo s nepravidelnými soustřednými pruhy (anomální sekundární tloušťkování – vložené floémové pruhy)"))
sp("lumnitzera_racemosa", "Lumnitzera racemosa", "lumnicera", "Black mangrove (white-flowered)", "Combretaceae", "Mangrove", "indopacifik",
   ["mangrove"], srcs=("powo",), est={"form.height_m": (2.0, 6.0), "form.max_height_m": 8.0, "habitat.elevation_m": (-0.2, 0.7), "mechanics.wood_density_kg_m3": 900.0,
   "appearance.flower_rgb": R(0.8, 0.8, 0.75)},
   anatomy=anat(dicot(4.0, 2.0, R(0.25, 0.2, 0.15), R(0.5, 0.35, 0.2), 0.35, R(0.6, 0.5, 0.35), R(0.4, 0.28, 0.18), 2.0, 0.3, 0.3, 70.0, 30.0),
                leafan(0.8, "zpeřená, dužnaté listy", "bez řapíku", 0.4), rootan("kolenovité", 0.6, R(0.35, 0.28, 0.2), "dřevnaté kořeny s kolenovitými výrůstky")))
sp("conocarpus_erectus", "Conocarpus erectus", "knoflíkovník", "Buttonwood", "Combretaceae", "Mangrove", "karibik",
   ["mangrove", "kerovy_pas"], srcs=("utp", "powo"),
   meas={"form.max_height_m": 20.0, "form.trunk_diameter_m": (0.1, 0.2), "habitat.rainfall_mm": (1000.0, 3000.0), "habitat.temp_c": (10.0, 38.0), "habitat.ph": (5.0, 7.5)},
   est={"form.height_m": (3.0, 8.0), "habitat.elevation_m": (0.0, 1.5), "habitat.tide_dist_m": (-5.0, 30.0), "mechanics.wood_density_kg_m3": 990.0},
   reason={"mechanics.wood_density_kg_m3": "zdroj: dřevo velmi těžké, tvrdé; číselně odhad"},
   anatomy=anat(dicot(5.0, 3.0, R(0.28, 0.24, 0.2), R(0.5, 0.35, 0.22), 0.15, R(0.7, 0.62, 0.5), R(0.35, 0.22, 0.12), 2.0, 0.3, 0.3, 70.0, 30.0),
                leafan(0.4, "zpeřená", "krátký řapík", 0.3), rootan("kůlové", 1.0, R(0.4, 0.3, 0.2), "dřevnatý kořen bez pneumatoforů")))

# ---------- 3) pionýři na písku
sp("ipomoea_pes_caprae", "Ipomoea pes-caprae", "povíjnice kozí noha", "Beach morning glory", "Convolvulaceae", "Creeper", "pantropicky",
   ["pionyri"], key=True, srcs=("utp", "usgs_strand", "powo"),
   meas={"form.height_m": (0.1, 0.15), "habitat.min_rel_light": 0.7},
   est={"form.leaf.kind": "Simple", "form.leaf.length_m": (0.05, 0.1), "form.leaf.width_m": (0.05, 0.1), "habitat.elevation_m": (0.4, 3.0),
        "habitat.tide_dist_m": (0.0, 25.0), "habitat.salt_spray": 0.9, "habitat.soil_salinity_max_ppt": 15.0, "habitat.substrates": ["Sand"],
        "habitat.soil_moisture": (0.05, 0.5), "appearance.flower_rgb": R(0.6, 0.12, 0.45), "reproduction.float_days": 180.0,
        "distribution.density_per_100m2": 25.0},
   reason={"habitat.min_rel_light": "zdroj: potřebuje plné slunce"},
   anatomy=anat(herb(8.0, R(0.35, 0.18, 0.2)), leafan(0.5, "zpeřená, dvoulaločný list (kozí kopyto)", "dlouhý řapík", 0.5),
                rootan("kůlový", 3.0, R(0.75, 0.68, 0.55), "tlustý dužnatý kořen až 3 m dlouhý a 5 cm silný (zdroj)"),
                notes="výběžky až ~30 m, zakořeňují v uzlinách (zdroj)"))
sp("lepturus_repens", "Lepturus repens", "lepturus plazivý", "Stalky grass", "Poaceae", "Grass", "indopacifik",
   ["pionyri", "pobrezni_les", "vnitrozemi", "skaly"], key=True, srcs=("utp", "nzpcn", "ausgrass", "thaman2015", "powo"),
   meas={"form.height_m": (0.15, 0.4), "form.max_height_m": 0.4, "form.crown_radius_m": (0.5, 1.0),
         "habitat.substrates": ["Sand", "CoralRubble", "Rock", "Loam"]},
   est={"habitat.elevation_m": (0.5, 30.0), "habitat.tide_dist_m": (0.0, 600.0), "habitat.soil_moisture": (0.05, 0.9), "habitat.salt_spray": 0.8, "habitat.min_rel_light": 0.3, "distribution.density_per_100m2": 120.0,
        "appearance.leaf_rgb": (R(0.08, 0.11, 0.06), R(0.14, 0.17, 0.1))},
   anatomy=anat(herb(1.5, R(0.4, 0.42, 0.3)), leafan(0.3, "souběžná", "listová pochva", 0.3), rootan("svazčité s výběžky", 0.3, R(0.7, 0.65, 0.5), "svazčité kořeny z uzlin výběžků")))
sp("sesuvium_portulacastrum", "Sesuvium portulacastrum", "sesuvium šruchovité", "Sea purslane", "Aizoaceae", "Creeper", "pantropicky",
   ["pionyri", "mokrad"], srcs=("lonard1997", "usgs_strand", "powo"),
   meas={"form.height_m": (0.05, 0.25)},
   est={"form.leaf.kind": "Succulent", "form.leaf.length_m": (0.01, 0.05), "form.leaf.width_m": (0.003, 0.01), "habitat.elevation_m": (0.2, 2.0),
        "habitat.soil_salinity_max_ppt": 35.0, "habitat.salt_spray": 0.95, "habitat.soil_moisture": (0.3, 0.9), "appearance.flower_rgb": R(0.7, 0.3, 0.5),
        "habitat.tide_dist_m": (-2.0, 20.0)},
   anatomy=anat(herb(5.0, R(0.45, 0.15, 0.15), succ=True), leafan(3.0, "nezřetelná (sukulentní list)", "bez řapíku", 0.2),
                rootan("svazčité z uzlin", 0.2, R(0.7, 0.6, 0.5), "jemné kořeny z uzlin plazivých stonků")))
sp("vigna_marina", "Vigna marina", "vigna přímořská", "Beach pea", "Fabaceae", "Creeper", "pantropicky",
   ["pionyri"], srcs=("usgs_strand", "powo"),
   est={"form.leaf.kind": "Compound", "habitat.elevation_m": (0.4, 3.0), "habitat.tide_dist_m": (0.0, 20.0), "appearance.flower_rgb": R(0.9, 0.75, 0.1),
        "habitat.nutrients": {"n": "Low", "p": "Medium", "k": "Medium"}},
   reason={"habitat.nutrients": "bobovitá rostlina – symbióza s hlízkovými bakteriemi fixujícími dusík"},
   anatomy=anat(herb(4.0, R(0.25, 0.35, 0.15)), leafan(0.3, "zpeřená, trojčetný list", "dlouhý řapík", 0.2), rootan("kůlový s hlízkami", 0.6, R(0.75, 0.65, 0.5), "kořen s hlízkami Rhizobium")))
sp("canavalia_rosea", "Canavalia rosea", "kanavalie růžová", "Beach bean", "Fabaceae", "Creeper", "pantropicky",
   ["pionyri", "kerovy_pas"], srcs=("powo",),
   est={"form.leaf.kind": "Compound", "habitat.elevation_m": (0.5, 4.0), "habitat.tide_dist_m": (2.0, 40.0), "appearance.flower_rgb": R(0.7, 0.25, 0.5),
        "reproduction.float_days": 365.0, "gameplay.hazard": "syrová semena obsahují kanavanin – jedovatá",
        "habitat.nutrients": {"n": "Low", "p": "Medium", "k": "Medium"}},
   anatomy=anat(herb(6.0, R(0.25, 0.35, 0.15)), leafan(0.4, "zpeřená, trojčetný list", "dlouhý řapík", 0.3), rootan("kůlový s hlízkami", 1.0, R(0.75, 0.65, 0.5), "kořen s hlízkami")))
sp("cassytha_filiformis", "Cassytha filiformis", "kasyta vláknitá", "Love vine", "Lauraceae", "Liana", "pantropicky",
   ["pionyri", "kerovy_pas"], srcs=("powo", "vandervelde2003"),
   est={"form.leaf.kind": "None", "form.leaf.length_m": (0.0, 0.0), "form.leaf.width_m": (0.0, 0.0), "habitat.elevation_m": (0.5, 6.0),
        "appearance.leaf_rgb": (R(0.25, 0.3, 0.08), R(0.45, 0.4, 0.1)), "appearance.prospect": None, "distribution.density_per_100m2": 5.0,
        "distribution.grows_under": [], "distribution.relations": "bezlistý parazit (haustoria) na Scaevola, Heliotropium a Suriana"},
   anatomy=anat(herb(1.2, R(0.45, 0.45, 0.12)), leafan(0.0, "bez listů", "není", 0.0), rootan("haustoria", 0.0, R(0.5, 0.5, 0.2), "po uchycení na hostiteli kořeny odumírají")))
sp("fimbristylis_cymosa", "Fimbristylis cymosa", "fimbristylis vrcholičnatá", "Button sedge", "Cyperaceae", "Sedge", "pantropicky",
   ["pionyri", "skaly", "mokrad", "pobrezni_les", "vnitrozemi"], srcs=("usgs_strand", "thaman2015", "powo"),
   est={"habitat.elevation_m": (0.4, 30.0), "habitat.tide_dist_m": (0.0, 600.0), "habitat.soil_moisture": (0.05, 0.95), "habitat.substrates": ["Sand", "CoralRubble", "Rock", "Loam"], "habitat.salt_spray": 0.8, "form.height_m": (0.1, 0.35)},
   anatomy=anat(herb(1.5, R(0.4, 0.42, 0.25)), leafan(0.4, "souběžná", "listová pochva", 0.3), rootan("svazčité", 0.2, R(0.6, 0.5, 0.35), "hustý trs svazčitých kořenů")))
sp("stenotaphrum_micranthum", "Stenotaphrum micranthum", "stenotafrum drobnoklasé", "Pacific buffalo grass", "Poaceae", "Grass", "indopacifik",
   ["pobrezni_les", "vnitrozemi"], key=False, srcs=("thaman2015", "vandervelde2003", "powo"),
   est={"form.height_m": (0.08, 0.3), "form.max_height_m": 0.35, "form.leaf.length_m": (0.03, 0.1), "form.leaf.width_m": (0.003, 0.007),
        "habitat.elevation_m": (0.8, 40.0), "habitat.tide_dist_m": (8.0, 2000.0), "habitat.soil_moisture": (0.15, 0.95), "habitat.min_rel_light": 0.12,
        "habitat.salt_spray": 0.55, "habitat.substrates": ["Sand", "Loam", "CoralRubble"], "distribution.density_per_100m2": 300.0,
        "appearance.leaf_rgb": (R(0.06, 0.12, 0.035), R(0.1, 0.17, 0.05)),
        "distribution.relations": "plazivá stínomilná tráva kokosových hájů a lesních okrajů atolů; tvoří souvislé drny"},
   reason={"distribution.relations": "výskyt v kokosových hájích a pod korunami podle flór atolů (thaman2015, vandervelde2003); rozměry odhad"},
   anatomy=anat(herb(1.8, R(0.4, 0.45, 0.28)), leafan(0.25, "souběžná", "listová pochva", 0.3), rootan("výběžky", 0.25, R(0.7, 0.62, 0.48), "plazivé výběžky zakořeňující v uzlinách")))
FERN_ANAT = lambda: anat(herb(4.0, R(0.3, 0.25, 0.15)), leafan(0.25, "zpeřená, lístky s výtrusnými kupkami na rubu", "řapík se šupinami", 0.2), rootan("oddenek", 0.2, R(0.4, 0.3, 0.2), "plazivý oddenek se šupinami"))
sp("nephrolepis_biserrata", "Nephrolepis biserrata", "ledviník dvojitě pilovitý", "Giant sword fern", "Nephrolepidaceae", "Fern", "pantropicky",
   ["pobrezni_les", "vnitrozemi"], srcs=("fosberg_fsm", "powo"),
   est={"form.height_m": (0.5, 1.2), "form.max_height_m": 1.8, "form.leaf.kind": "Compound", "form.leaf.length_m": (0.6, 1.5), "form.leaf.width_m": (0.15, 0.3),
        "habitat.elevation_m": (1.0, 50.0), "habitat.tide_dist_m": (20.0, 2000.0), "habitat.soil_moisture": (0.25, 1.0), "habitat.min_rel_light": 0.05,
        "habitat.salt_spray": 0.35, "habitat.substrates": ["Loam", "Sand", "Rock"], "distribution.density_per_100m2": 40.0,
        "appearance.leaf_rgb": (R(0.05, 0.11, 0.03), R(0.09, 0.16, 0.05))},
   anatomy=FERN_ANAT())
sp("microsorum_scolopendria", "Microsorum scolopendria", "mikrosorum", "Monarch fern (lauaʻe)", "Polypodiaceae", "Fern", "indopacifik",
   ["pobrezni_les", "vnitrozemi", "skaly"], srcs=("fosberg_fsm", "powo"),
   est={"form.height_m": (0.3, 0.8), "form.max_height_m": 1.0, "form.leaf.kind": "Compound", "form.leaf.length_m": (0.3, 0.8), "form.leaf.width_m": (0.15, 0.35),
        "habitat.elevation_m": (0.8, 50.0), "habitat.tide_dist_m": (10.0, 2000.0), "habitat.soil_moisture": (0.15, 0.95), "habitat.min_rel_light": 0.08,
        "habitat.salt_spray": 0.5, "habitat.substrates": ["Loam", "Sand", "Rock", "CoralRubble"], "distribution.density_per_100m2": 30.0,
        "appearance.leaf_rgb": (R(0.07, 0.13, 0.04), R(0.11, 0.18, 0.06))},
   anatomy=FERN_ANAT())
CREEP_ANAT = lambda col: anat(herb(3.0, col), leafan(0.3, "zpeřená", "řapík", 0.2), rootan("kůlový", 0.6, R(0.7, 0.6, 0.45), "kůlový kořen, stonky zakořeňují"))
sp("boerhavia_repens", "Boerhavia repens", "boerhávie plazivá", "Alena", "Nyctaginaceae", "Creeper", "pantropicky",
   ["pionyri", "kerovy_pas", "pobrezni_les"], srcs=("caroline1965", "long_caroline", "powo"),
   meas={"appearance.flower_rgb": R(0.6, 0.3, 0.6)},
   est={"form.height_m": (0.05, 0.2), "form.leaf.kind": "Simple", "form.leaf.length_m": (0.015, 0.04), "form.leaf.width_m": (0.01, 0.03),
        "habitat.elevation_m": (0.4, 15.0), "habitat.tide_dist_m": (0.0, 300.0), "habitat.soil_moisture": (0.05, 0.8), "habitat.salt_spray": 0.85,
        "habitat.substrates": ["Sand", "CoralRubble", "Loam"], "distribution.density_per_100m2": 40.0},
   reason={"appearance.flower_rgb": "zdroj: světle fialové květy (barva v RGB odhad)"},
   anatomy=CREEP_ANAT(R(0.4, 0.25, 0.25)))
sp("melanthera_biflora", "Melanthera biflora", "melantera dvoukvětá", "Beach sunflower", "Asteraceae", "Creeper", "indopacifik",
   ["kerovy_pas", "pobrezni_les", "pionyri"], srcs=("cocoskeeling", "fosberg_fsm", "powo"),
   est={"form.height_m": (0.2, 0.6), "form.max_height_m": 0.8, "form.leaf.kind": "Simple", "form.leaf.length_m": (0.05, 0.12), "form.leaf.width_m": (0.03, 0.07),
        "habitat.elevation_m": (0.6, 15.0), "habitat.tide_dist_m": (3.0, 300.0), "habitat.soil_moisture": (0.1, 0.9), "habitat.salt_spray": 0.8,
        "habitat.min_rel_light": 0.25, "habitat.substrates": ["Sand", "CoralRubble", "Loam"], "distribution.density_per_100m2": 25.0,
        "appearance.flower_rgb": R(0.85, 0.65, 0.05)},
   anatomy=CREEP_ANAT(R(0.3, 0.35, 0.2)))
sp("triumfetta_procumbens", "Triumfetta procumbens", "triumfeta poléhavá", "Beach burr", "Malvaceae", "Creeper", "indopacifik",
   ["pionyri", "pobrezni_les"], srcs=("onotoa1957", "fosberg_fsm", "powo"),
   est={"form.height_m": (0.05, 0.25), "form.leaf.kind": "Simple", "form.leaf.length_m": (0.02, 0.05), "form.leaf.width_m": (0.02, 0.04),
        "habitat.elevation_m": (0.5, 12.0), "habitat.tide_dist_m": (0.0, 300.0), "habitat.soil_moisture": (0.05, 0.8), "habitat.salt_spray": 0.85,
        "habitat.substrates": ["Sand", "CoralRubble"], "distribution.density_per_100m2": 30.0, "appearance.flower_rgb": R(0.85, 0.7, 0.1)},
   anatomy=CREEP_ANAT(R(0.35, 0.3, 0.2)))
sp("tribulus_cistoides", "Tribulus cistoides", "kotvičník", "Puncture vine (nohu)", "Zygophyllaceae", "Creeper", "pantropicky",
   ["pionyri", "vnitrozemi"], srcs=("caroline1965", "powo"),
   est={"form.height_m": (0.05, 0.2), "form.leaf.kind": "Compound", "form.leaf.length_m": (0.03, 0.07), "form.leaf.width_m": (0.01, 0.02),
        "habitat.elevation_m": (0.6, 20.0), "habitat.tide_dist_m": (2.0, 600.0), "habitat.soil_moisture": (0.0, 0.5), "habitat.salt_spray": 0.7,
        "habitat.min_rel_light": 0.6, "habitat.substrates": ["Sand", "CoralRubble"], "distribution.density_per_100m2": 15.0,
        "appearance.flower_rgb": R(0.9, 0.75, 0.05), "gameplay.hazard": "ostnaté plody (bodliny) poraní bosé nohy"},
   anatomy=CREEP_ANAT(R(0.35, 0.25, 0.2)))
sp("euphorbia_hirta", "Euphorbia hirta", "pryšec srstnatý", "Asthma plant", "Euphorbiaceae", "Herb", "pantropicky",
   ["pobrezni_les", "vnitrozemi"], srcs=("onotoa1957", "powo"),
   est={"form.height_m": (0.1, 0.4), "form.leaf.kind": "Simple", "form.leaf.length_m": (0.01, 0.04), "form.leaf.width_m": (0.006, 0.016),
        "habitat.elevation_m": (0.8, 40.0), "habitat.tide_dist_m": (10.0, 2000.0), "habitat.soil_moisture": (0.1, 0.9), "habitat.min_rel_light": 0.2,
        "habitat.salt_spray": 0.5, "habitat.substrates": ["Sand", "Loam", "CoralRubble"], "distribution.density_per_100m2": 40.0,
        "gameplay.hazard": "bílý latex dráždí kůži a oči"},
   anatomy=anat(herb(2.0, R(0.4, 0.2, 0.15)), leafan(0.2, "zpeřená", "krátký řapík", 0.1), rootan("kůlový", 0.3, R(0.7, 0.6, 0.45), "kůlový kořen s latexem")))
sp("sporobolus_virginicus", "Sporobolus virginicus", "sporobolus virginský", "Seashore dropseed", "Poaceae", "Grass", "pantropicky",
   ["pionyri", "mokrad"], srcs=("ausgrass", "powo"),
   est={"habitat.elevation_m": (0.2, 3.0), "habitat.soil_salinity_max_ppt": 30.0, "habitat.salt_spray": 0.9, "form.height_m": (0.1, 0.4)},
   anatomy=anat(herb(1.5, R(0.45, 0.45, 0.3)), leafan(0.3, "souběžná", "listová pochva", 0.4), rootan("oddenek", 0.5, R(0.7, 0.6, 0.45), "plazivý oddenek se šupinami")))
sp("thuarea_involuta", "Thuarea involuta", "thuarea", "Bird's beak grass", "Poaceae", "Grass", "indopacifik",
   ["pionyri"], srcs=("ausgrass", "powo"),
   est={"habitat.elevation_m": (0.3, 2.5), "habitat.tide_dist_m": (0.0, 15.0), "form.height_m": (0.03, 0.12)},
   anatomy=anat(herb(1.2, R(0.4, 0.45, 0.3)), leafan(0.3, "souběžná", "listová pochva", 0.2), rootan("výběžky", 0.15, R(0.7, 0.62, 0.48), "kořeny z uzlin výběžků")))
sp("spinifex_littoreus", "Spinifex littoreus", "spinifex pobřežní", "Beach spinifex", "Poaceae", "Grass", "indopacifik",
   ["pionyri"], srcs=("ausgrass", "powo"),
   est={"habitat.elevation_m": (0.6, 4.0), "habitat.tide_dist_m": (1.0, 25.0), "form.height_m": (0.2, 0.6), "form.max_height_m": 0.8,
        "appearance.leaf_rgb": (R(0.12, 0.14, 0.08), R(0.2, 0.22, 0.14))},
   anatomy=anat(herb(3.0, R(0.5, 0.48, 0.35)), leafan(0.6, "souběžná", "listová pochva", 0.5), rootan("výběžky", 0.8, R(0.7, 0.62, 0.48), "dlouhé výběžky vážou písek dun")))

# ---------- 4) pobřežní keřový pás
sp("scaevola_taccada", "Scaevola taccada", "scévola", "Beach naupaka", "Goodeniaceae", "Shrub", "indopacifik",
   ["kerovy_pas", "pionyri"], key=True, srcs=("utp", "thaman2015", "powo"),
   meas={"form.max_height_m": 7.0, "form.height_m": (1.5, 4.0), "reproduction.float_days": 250.0, "reproduction.dispersal": ["Birds", "Water"],
         "appearance.fruit_rgb": R(0.85, 0.85, 0.82), "habitat.min_rel_light": 0.4},
   est={"habitat.salt_spray": 0.95, "habitat.soil_salinity_max_ppt": 15.0, "habitat.wind_tolerance": 0.9, "habitat.substrates": ["Sand", "CoralRubble", "Rock"],
        "habitat.elevation_m": (0.6, 8.0), "habitat.tide_dist_m": (2.0, 60.0), "form.leaf.kind": "Succulent", "form.leaf.length_m": (0.1, 0.22),
        "form.leaf.width_m": (0.05, 0.09), "form.crown_radius_m": (1.5, 4.0), "appearance.leaf_rgb": (R(0.13, 0.28, 0.03), R(0.2, 0.38, 0.05)),
        "appearance.leaf_gloss": 0.55, "appearance.flower_rgb": R(0.85, 0.82, 0.78), "distribution.density_per_100m2": 5.0,
        "distribution.min_spacing_m": 2.0, "mechanics.wood_density_kg_m3": 400.0, "distribution.cluster_prob": 0.7},
   reason={"mechanics.wood_density_kg_m3": "zdroj: stonky dužnaté, měkké, s dření – nízká hustota odhadem"},
   anatomy=anat(dicot(2.0, 1.5, R(0.45, 0.42, 0.35), R(0.5, 0.55, 0.3), 0.8, R(0.75, 0.72, 0.6), R(0.7, 0.66, 0.55), 2.0, 0.1, 0.4, 70.0, 20.0, 3.0, 6.0, 150.0, 120.0),
                leafan(0.9, "zpeřená, dužnaté listy", "bez řapíku, v růžicích na koncích větví", 0.6), rootan("svazčité a kůlové", 1.2, R(0.75, 0.68, 0.55), "měkké dřevo kořene"),
                fruit("peckovice", 0.012, 0.011, 0.001, [("bílý dužnatý oplodí", 2.5, R(0.85, 0.85, 0.82), False, 900.0), ("korkovitá pecka", 2.5, R(0.7, 0.62, 0.45), True, 300.0)], 0.0, R(0, 0, 0),
                      "bílá peckovice 10–15 mm s korkovitou vrstvou, plave alespoň 250 dní (zdroj)"),
                notes="měkké dužnaté stonky s výraznou dření (zdroj)"))
sp("heliotropium_foertherianum", "Heliotropium foertherianum", "otočník stromovitý", "Tree heliotrope", "Boraginaceae", "Tree", "indopacifik",
   ["kerovy_pas", "pionyri"], key=True, srcs=("utp", "thaman2015", "powo"),
   meas={"form.height_m": (1.0, 12.0), "form.max_height_m": 12.0, "habitat.rainfall_mm": (300.0, 5000.0), "habitat.temp_c": (18.0, 35.0),
         "habitat.ph": (6.1, 7.4), "habitat.min_rel_light": 0.6, "life.growth_m_per_yr": 0.75, "reproduction.dispersal": ["Water"]},
   est={"form.height_m": (2.0, 6.0), "habitat.salt_spray": 0.95, "habitat.soil_salinity_max_ppt": 20.0, "habitat.wind_tolerance": 0.95,
        "habitat.elevation_m": (0.6, 6.0), "habitat.tide_dist_m": (1.0, 50.0), "habitat.substrates": ["Sand", "CoralRubble"],
        "form.architecture": "Leeuwenberg", "form.leaf.length_m": (0.1, 0.25), "form.leaf.width_m": (0.04, 0.08), "form.crown_radius_m": (2.0, 5.0),
        "appearance.leaf_rgb": (R(0.18, 0.22, 0.16), R(0.28, 0.32, 0.25)), "appearance.leaf_back_rgb": R(0.35, 0.37, 0.32), "appearance.leaf_gloss": 0.15,
        "appearance.flower_rgb": R(0.85, 0.85, 0.8), "mechanics.wood_density_kg_m3": 600.0, "distribution.density_per_100m2": 1.5,
        "distribution.min_spacing_m": 3.0, "appearance.bark_rgb": (R(0.25, 0.22, 0.18), R(0.38, 0.33, 0.27))},
   reason={"form.height_m": "zdroj uvádí 1–12 m; typický rozsah dospělců 2–6 m je odhad",
           "life.growth_m_per_yr": "zdroj: pomalý růst, obvykle pod 75 cm/rok – použita horní mez"},
   anatomy=anat(dicot(12.0, 3.0, R(0.3, 0.27, 0.22), R(0.55, 0.45, 0.3), 0.6, R(0.72, 0.65, 0.5), R(0.55, 0.45, 0.32), 2.5, 0.2, 0.5, 80.0, 15.0, 2.0),
                leafan(0.6, "zpeřená, stříbřitě chlupaté listy", "krátký řapík", 0.1), rootan("kůlové a postranní", 2.0, R(0.6, 0.5, 0.35), "silné svislé i boční kořeny (zdroj)"),
                notes="hluboce rozbrázděná korkovitá borka"))
sp("suriana_maritima", "Suriana maritima", "suriana přímořská", "Bay cedar", "Surianaceae", "Shrub", "pantropicky",
   ["kerovy_pas", "pionyri"], srcs=("utp", "thaman2015", "powo"),
   meas={"form.height_m": (1.0, 3.0), "form.max_height_m": 7.0, "reproduction.float_days": 150.0, "habitat.substrates": ["Sand", "CoralRubble"]},
   est={"habitat.salt_spray": 0.95, "habitat.elevation_m": (0.5, 4.0), "habitat.tide_dist_m": (1.0, 30.0), "mechanics.wood_density_kg_m3": 950.0,
        "appearance.leaf_rgb": (R(0.1, 0.14, 0.07), R(0.18, 0.22, 0.12)), "form.leaf.kind": "Succulent", "form.leaf.length_m": (0.015, 0.035)},
   reason={"mechanics.wood_density_kg_m3": "zdroj: dřevo velmi tvrdé a těžké; číselně odhad"},
   anatomy=anat(dicot(3.0, 1.5, R(0.3, 0.25, 0.2), R(0.5, 0.3, 0.2), 0.3, R(0.65, 0.45, 0.35), R(0.42, 0.14, 0.1), 1.5, 0.3, 0.4, 50.0, 40.0),
                leafan(1.0, "nezřetelná, dužnaté chlupaté listy", "bez řapíku", 0.2), rootan("kůlové", 1.0, R(0.55, 0.35, 0.25), "tvrdý načervenalý kořen"),
                notes="jádro tmavě červené až červenohnědé, světlejší běl (zdroj)"))
sp("pemphis_acidula", "Pemphis acidula", "pemfis kyselá", "Iron wood (mikimiki)", "Lythraceae", "Shrub", "indopacifik",
   ["skaly", "kerovy_pas"], srcs=("utp", "powo"),
   meas={"form.height_m": (0.6, 8.0), "form.max_height_m": 11.0, "habitat.substrates": ["Rock", "CoralRubble", "Sand"]},
   est={"form.height_m": (1.0, 4.0), "habitat.salt_spray": 1.0, "habitat.soil_salinity_max_ppt": 35.0, "habitat.elevation_m": (0.0, 6.0),
        "habitat.tide_dist_m": (-2.0, 25.0), "mechanics.wood_density_kg_m3": 1200.0, "form.leaf.kind": "Succulent", "form.leaf.length_m": (0.01, 0.025),
        "appearance.leaf_rgb": (R(0.12, 0.15, 0.1), R(0.2, 0.24, 0.17)), "form.wind_response": 0.8},
   reason={"mechanics.wood_density_kg_m3": "zdroj: dřevo velmi těžké, velmi tvrdé a pevné; jedno z nejhustších tropických dřev – číselně odhad"},
   anatomy=anat(dicot(2.0, 1.0, R(0.35, 0.3, 0.25), R(0.5, 0.35, 0.25), 0.3, R(0.6, 0.45, 0.32), R(0.35, 0.2, 0.12), 0.8, 0.3, 0.6, 40.0, 60.0, 4.0),
                leafan(1.0, "nezřetelná, dužnaté listy", "bez řapíku", 0.3), rootan("kůlové v puklinách skály", 1.0, R(0.45, 0.3, 0.2), "velmi tvrdý kořen"),
                notes="zkroucené kmínky vytvarované větrem; velmi husté dřevo"))
sp("sophora_tomentosa", "Sophora tomentosa", "jerlín plstnatý", "Necklacepod", "Fabaceae", "Shrub", "pantropicky",
   ["kerovy_pas"], srcs=("powo",),
   est={"habitat.elevation_m": (0.8, 5.0), "habitat.tide_dist_m": (5.0, 50.0), "appearance.flower_rgb": R(0.9, 0.75, 0.15),
        "appearance.leaf_rgb": (R(0.2, 0.24, 0.18), R(0.3, 0.33, 0.27)), "form.leaf.kind": "Compound",
        "gameplay.hazard": "semena jedovatá (alkaloidy)", "habitat.nutrients": {"n": "Low", "p": "Medium", "k": "Medium"}},
   anatomy=anat(dicot(2.0, 1.0, R(0.4, 0.38, 0.32), R(0.5, 0.45, 0.3), 0.5, R(0.75, 0.7, 0.55), R(0.55, 0.45, 0.3), 2.0, 0.2, 0.4, 70.0, 20.0),
                leafan(0.3, "zpeřená, lichozpeřený list", "řapík", 0.2), rootan("kůlové s hlízkami", 1.0, R(0.7, 0.6, 0.45), "kořen s hlízkami")))
sp("coccoloba_uvifera", "Coccoloba uvifera", "hroznovec přímořský", "Seagrape", "Polygonaceae", "Shrub", "karibik",
   ["kerovy_pas", "pobrezni_les"], srcs=("utp", "powo"),
   meas={"form.max_height_m": 15.0, "form.trunk_diameter_m": (0.1, 0.4), "appearance.fruit_rgb": R(0.35, 0.05, 0.18),
         "habitat.rainfall_mm": (400.0, 2500.0), "habitat.temp_c": (10.0, 32.0), "habitat.ph": (5.8, 8.0), "habitat.min_rel_light": 0.5},
   est={"form.height_m": (1.0, 8.0), "form.leaf.length_m": (0.1, 0.25), "form.leaf.width_m": (0.12, 0.27), "habitat.salt_spray": 0.9,
        "mechanics.wood_density_kg_m3": 950.0, "appearance.leaf_gloss": 0.5},
   reason={"mechanics.wood_density_kg_m3": "zdroj: dřevo velmi těžké, velmi tvrdé; číselně odhad"},
   anatomy=anat(dicot(4.0, 2.0, R(0.4, 0.33, 0.28), R(0.55, 0.35, 0.28), 0.3, R(0.7, 0.5, 0.45), R(0.4, 0.17, 0.1), 2.0, 0.3, 0.4, 70.0, 30.0),
                leafan(0.6, "zpeřená s červenými žilkami", "krátký řapík", 0.5), rootan("kůlové", 1.5, R(0.5, 0.35, 0.25), "dřevnatý kořen"),
                notes="jádro červenohnědé s téměř černými čárkami, běl světle červená (zdroj)"))
sp("pandanus_tectorius", "Pandanus tectorius", "pandán střešní", "Screwpine", "Pandanaceae", "Pandan", "indopacifik",
   ["kerovy_pas", "pobrezni_les"], key=True, srcs=("utp", "powo"),
   meas={"form.height_m": (3.0, 7.0), "form.max_height_m": 14.0, "habitat.rainfall_mm": (1500.0, 4000.0), "habitat.temp_c": (12.0, 36.0),
         "habitat.ph": (6.0, 10.0), "habitat.elevation_m": (0.5, 20.0), "life.maturity_yr": 20.0, "reproduction.dispersal": ["Water", "Bats"],
         "habitat.wind_tolerance": 1.0, "appearance.fruit_rgb": R(0.8, 0.35, 0.05)},
   est={"form.trunk_diameter_m": (0.15, 0.3), "form.crown_radius_m": (2.0, 4.5), "form.leaf.length_m": (0.9, 1.5), "form.leaf.width_m": (0.05, 0.1),
        "habitat.salt_spray": 0.9, "habitat.soil_salinity_max_ppt": 15.0, "habitat.min_rel_light": 0.35, "habitat.tide_dist_m": (3.0, 150.0),
        "habitat.substrates": ["Sand", "CoralRubble", "Rock", "Loam"], "mechanics.wood_density_kg_m3": 450.0, "reproduction.float_days": 90.0,
        "distribution.density_per_100m2": 1.2, "distribution.min_spacing_m": 3.0, "life.lifespan_yr": 80.0,
        "appearance.leaf_rgb": (R(0.06, 0.13, 0.04), R(0.11, 0.19, 0.07)), "appearance.leaf_gloss": 0.5, "form.lean_max": 0.35},
   reason={"form.leaf.length_m": "zdroj: mečovité listy kolem 1 m; rozsah odhad", "life.maturity_yr": "zdroj: ~20 let ze semene (4–6 let z řízků)"},
   anatomy=anat({"__enum": "Monocot", "bundles_core_per_cm2": 25.0, "bundles_periphery_per_cm2": 110.0, "bundle_diam_mm": 0.8,
                 "fiber_rgb": R(0.55, 0.45, 0.25), "parenchyma_rgb": R(0.85, 0.78, 0.55), "cortex_mm": 8.0, "dermal_frac": 0.2,
                 "density_core_kg_m3": 200.0, "density_periphery_kg_m3": 700.0, "moisture_core_pct": 300.0, "moisture_periphery_pct": 80.0,
                 "leaf_scar_spacing_m": 0.03},
                leafan(1.2, "souběžná, okraje a střední žebro s ostny", "bez řapíku, pochva objímá kmen", 0.5),
                rootan("opěrné vzdušné kořeny", 1.2, R(0.55, 0.42, 0.25), "vzdušné opěrné kořeny s kořenovými čepičkami, vláknitý řez"),
                fruit("souplodí (synkarp)", 0.2, 0.18, 4.0, [("oranžová dřevnatá peckovice – vrchol", 8.0, R(0.8, 0.35, 0.05), False, 900.0),
                      ("vláknitá báze peckovic", 40.0, R(0.85, 0.75, 0.45), True, 400.0)], 0.0, R(0, 0, 0),
                      "vejčité souplodí ~18 cm složené ze 40–80 klínovitých peckovic 5–10 cm (zdroj)"),
                notes="samčí kmeny tvrdé a plné se žlutým vnitřkem, samičí kmeny tvrdé vně a měkké, dřeňovité uvnitř (zdroj)"))

# ---------- 5) pobřežní les a kokosové háje
sp("cocos_nucifera", "Cocos nucifera", "kokosovník ořechoplodý", "Coconut palm", "Arecaceae", "Palm", "pantropicky",
   ["pobrezni_les", "kerovy_pas"], key=True, srcs=("utp", "fao_coco", "meylan1978", "rich1987", "fps2016", "schmier2020", "coco_fruit_rev", "powo"),
   meas={"form.max_height_m": 30.0, "form.height_m": (8.0, 25.0), "form.trunk_diameter_m": (0.3, 0.6), "form.leaf.length_m": (4.5, 6.0),
         "life.maturity_yr": 8.0, "life.lifespan_yr": 90.0, "habitat.rainfall_mm": (1500.0, 4000.0), "habitat.temp_c": (10.0, 38.0),
         "habitat.ph": (5.5, 7.0), "habitat.min_rel_light": 0.6, "reproduction.dispersal": ["Water"], "mechanics.wood_density_kg_m3": 500.0},
   est={"form.crown_radius_m": (3.5, 6.0), "form.leaf.width_m": (1.0, 1.6), "form.leaf.count": 28, "habitat.salt_spray": 0.85,
        "habitat.soil_salinity_max_ppt": 12.0, "habitat.wind_tolerance": 0.95, "habitat.elevation_m": (0.8, 30.0), "habitat.tide_dist_m": (3.0, 400.0),
        "habitat.substrates": ["Sand", "CoralRubble", "Loam"], "habitat.soil_moisture": (0.2, 0.8), "life.growth_m_per_yr": 0.5,
        "reproduction.float_days": 110.0, "reproduction.distance_m": 4800.0, "reproduction.germination": 0.8,
        "distribution.density_per_100m2": 1.8, "distribution.min_spacing_m": 5.5, "distribution.cluster_radius_m": 25.0, "distribution.cluster_prob": 0.6,
        "appearance.leaf_rgb": (R(0.05, 0.12, 0.025), R(0.1, 0.18, 0.04)), "appearance.leaf_back_rgb": R(0.12, 0.17, 0.07),
        "appearance.bark_rgb": (R(0.2, 0.18, 0.15), R(0.33, 0.3, 0.25)), "appearance.fruit_rgb": R(0.3, 0.35, 0.08),
        "appearance.flower_rgb": R(0.85, 0.75, 0.35), "appearance.leaf_gloss": 0.45, "appearance.leaf_transmittance": 0.3, "form.lean_max": 0.6,
        "habitat.nutrients": {"n": "Medium", "p": "Medium", "k": "High"},
        "decomposition.cn_ratio": 80.0, "decomposition.lignin_pct": 30.0, "decomposition.k_per_yr": 0.8,
        "fire.moisture_pct": 120.0, "fire.flammability": 0.5, "fire.heat_mj_kg": 18.0,
        "gameplay.edible": ["kokosová voda", "dužina (endosperm)", "palmové srdce"], "gameplay.uses": ["kmen (cocowood)", "listy na střechy a košíky", "kokosové vlákno (coir)", "skořápka na uhlí"],
        "gameplay.hazard": "padající ořechy (1–2 kg z 10–25 m)"},
   reason={"mechanics.wood_density_kg_m3": "průměr kmene; zdroj uvádí 100 kg/m³ (horní jádro) až 900 kg/m³ (obvod báze starých palem) – rozložení viz anatomy",
           "reproduction.float_days": "plovací doba ~110 dní je běžně uváděný údaj (Edmondson 1941); neověřeno v citovaných zdrojích",
           "form.height_m": "zdroj: 2–30 m, tabulka 25 m; rozsah typických dospělců 8–25 m"},
   anatomy=anat({"__enum": "Monocot", "bundles_core_per_cm2": 20.0, "bundles_periphery_per_cm2": 160.0, "bundle_diam_mm": 0.9,
                 "fiber_rgb": R(0.2, 0.11, 0.06), "parenchyma_rgb": R(0.74, 0.52, 0.3), "cortex_mm": 15.0, "dermal_frac": 0.25,
                 "density_core_kg_m3": 100.0, "density_periphery_kg_m3": 900.0, "moisture_core_pct": 400.0, "moisture_periphery_pct": 50.0,
                 "leaf_scar_spacing_m": 0.06},
                leafan(0.35, "zpeřená (listy) / souběžná (lístky)", "řapík a vřeteno s vláknitými cévními svazky, báze s vláknitou pochvou", 0.45),
                rootan("svazčité adventivní", 1.5, R(0.45, 0.25, 0.15), "tisíce adventivních kořenů 8–10 mm, červenohnědý řez s centrálním válcem"),
                fruit("peckovice (kokos)", 0.27, 0.2, 1.5,
                      [("exokarp", 0.1, R(0.3, 0.35, 0.08), False, 1000.0),
                       ("mezokarp – kokosové vlákno", 35.0, R(0.72, 0.42, 0.18), True, 250.0),
                       ("endokarp – skořápka", 4.0, R(0.22, 0.12, 0.06), False, 1350.0),
                       ("osemení (testa)", 0.5, R(0.35, 0.2, 0.1), False, 1100.0),
                       ("dužina (tuhý endosperm)", 12.0, R(0.95, 0.94, 0.9), False, 1030.0)],
                      0.55, R(0.55, 0.6, 0.56),
                      "endokarp 116,5 × 92,8 mm, tloušťka 2,5–4,7 mm (Schmier 2020); mezokarp 1–5 cm, endokarp 3–6 mm (přehled PMC9738799); tři klíční póry (očka) na bázi, jeden průchodný"),
                notes="bez letokruhů: ~20 000 roztroušených cévních svazků v řezu, hustota roste k obvodu a k bázi (FAO, Meylan 1978, Front. Plant Sci. 2016); gradient ~(r/R)² podle Rich 1987"))
sp("terminalia_catappa", "Terminalia catappa", "mandlovník mořský", "Tropical almond", "Combretaceae", "Tree", "pantropicky",
   ["pobrezni_les", "vnitrozemi"], key=True, srcs=("utp", "halle1978", "powo"),
   meas={"form.height_m": (10.0, 20.0), "form.max_height_m": 40.0, "form.trunk_diameter_m": (0.5, 1.5), "form.architecture": "Aubréville",
         "life.leaf_drop": "SemiDeciduous", "life.growth_m_per_yr": 1.0, "habitat.rainfall_mm": (700.0, 4200.0), "habitat.temp_c": (10.0, 36.0),
         "habitat.ph": (4.3, 8.0), "reproduction.dispersal": ["Water", "Bats"]},
   est={"form.crown_radius_m": (5.0, 10.0), "form.branching": {"angle_deg": 85.0, "internode_m": 1.2, "phyllotaxis_deg": 137.5},
        "form.leaf.length_m": (0.15, 0.3), "form.leaf.width_m": (0.08, 0.15), "habitat.salt_spray": 0.7, "habitat.soil_salinity_max_ppt": 10.0,
        "habitat.min_rel_light": 0.4, "habitat.elevation_m": (1.0, 40.0), "habitat.tide_dist_m": (8.0, 1000.0), "mechanics.wood_density_kg_m3": 590.0,
        "reproduction.float_days": 90.0, "life.maturity_yr": 4.0, "life.lifespan_yr": 100.0, "distribution.density_per_100m2": 0.25,
        "distribution.min_spacing_m": 9.0, "appearance.leaf_gloss": 0.5,
        "appearance.leaf_rgb": (R(0.05, 0.12, 0.03), R(0.09, 0.17, 0.04)), "appearance.bark_rgb": (R(0.18, 0.16, 0.14), R(0.3, 0.27, 0.23)),
        "gameplay.edible": ["semeno (mandle)"], "gameplay.uses": ["dřevo", "stín"], "decomposition.cn_ratio": 40.0},
   reason={"form.architecture": "zdroj: pagodovitá patrová koruna v mládí – model Aubréville podle Hallé et al. 1978",
           "life.growth_m_per_yr": "zdroj: rychlý růst, v mládí často přes 1 m/rok"},
   anatomy=anat(dicot(10.0, 5.0, R(0.22, 0.2, 0.17), R(0.55, 0.35, 0.25), 0.35, R(0.75, 0.62, 0.48), R(0.5, 0.28, 0.18), 6.0, 0.35, 0.5, 180.0, 6.0, 1.5),
                leafan(0.3, "zpeřená", "krátký tlustý řapík", 0.5), rootan("kůlové a opěrné", 3.0, R(0.55, 0.4, 0.3), "dřevnatý kořen s mělkými opěrami"),
                fruit("peckovice", 0.06, 0.04, 0.03, [("exokarp", 0.5, R(0.6, 0.45, 0.1), False, 1000.0), ("vláknitý korkovitý mezokarp", 8.0, R(0.75, 0.68, 0.5), True, 350.0),
                      ("tvrdý endokarp", 5.0, R(0.55, 0.42, 0.28), False, 1100.0), ("semeno", 4.0, R(0.92, 0.88, 0.78), False, 1000.0)], 0.0, R(0, 0, 0),
                      "semeno 3–4 cm v silné skořápce (zdroj); vláknitý mezokarp umožňuje plavání"),
                notes="jádro světle až červenohnědé s nepravidelnými tmavšími a světlejšími pruhy, nezřetelně oddělené od světlejší běle (zdroj); listy před opadem žloutnou a červenají (zdroj)"))
sp("calophyllum_inophyllum", "Calophyllum inophyllum", "krásnolist", "Alexandrian laurel (kamani)", "Calophyllaceae", "Tree", "indopacifik",
   ["pobrezni_les"], key=True, srcs=("utp", "powo"),
   meas={"form.height_m": (8.0, 25.0), "form.max_height_m": 35.0, "form.trunk_diameter_m": (0.4, 1.5), "life.maturity_yr": 10.0,
         "habitat.rainfall_mm": (750.0, 5000.0), "habitat.temp_c": (10.0, 42.0), "habitat.ph": (5.0, 8.0), "habitat.min_rel_light": 0.55,
         "reproduction.dispersal": ["Water", "Bats"]},
   est={"form.height_m": (8.0, 18.0), "form.crown_radius_m": (4.0, 9.0), "form.leaf.length_m": (0.1, 0.2), "form.leaf.width_m": (0.06, 0.1),
        "form.architecture": "Roux", "form.lean_max": 0.35, "habitat.salt_spray": 0.85, "habitat.soil_salinity_max_ppt": 12.0, "habitat.elevation_m": (0.8, 15.0),
        "habitat.tide_dist_m": (3.0, 200.0), "mechanics.wood_density_kg_m3": 640.0, "life.growth_m_per_yr": 0.4, "life.lifespan_yr": 200.0,
        "appearance.leaf_gloss": 0.75, "appearance.leaf_rgb": (R(0.04, 0.1, 0.025), R(0.08, 0.15, 0.04)), "appearance.flower_rgb": R(0.9, 0.9, 0.85),
        "appearance.bark_rgb": (R(0.25, 0.23, 0.2), R(0.4, 0.37, 0.33)), "distribution.density_per_100m2": 0.3, "distribution.min_spacing_m": 8.0,
        "gameplay.uses": ["dřevo na kánoe", "olej ze semen (tamanu)"], "gameplay.hazard": "semena nejedlá (jedovatá)"},
   reason={"mechanics.wood_density_kg_m3": "zdroj: středně těžké až těžké dřevo; číselně odhad",
           "form.lean_max": "zdroj: kmen obvykle krátký, zkroucený nebo nakloněný"},
   anatomy=anat(dicot(15.0, 6.0, R(0.28, 0.26, 0.22), R(0.65, 0.35, 0.25), 0.12, R(0.8, 0.68, 0.55), R(0.55, 0.25, 0.17), 5.0, 0.3, 0.6, 200.0, 5.0, 1.0, 7.0, 80.0, 50.0),
                leafan(0.5, "zpeřená, velmi hustá souběžná postranní žilnatina", "řapík 1–2 cm", 0.75),
                rootan("kůlové a povrchové", 3.0, R(0.55, 0.35, 0.25), "dřevnatý kořen se žlutým latexem"),
                fruit("peckovice", 0.04, 0.035, 0.02, [("tenký oplodí", 2.0, R(0.4, 0.45, 0.15), False, 900.0), ("korkovitá vrstva", 3.0, R(0.7, 0.6, 0.45), True, 300.0),
                      ("tvrdá skořápka", 2.0, R(0.4, 0.3, 0.2), False, 1100.0), ("olejnaté semeno", 9.0, R(0.9, 0.85, 0.65), False, 950.0)], 0.0, R(0, 0, 0),
                      "kulovitá peckovice; plave po rozkladu vnější vrstvy (zdroj)"),
                notes="jádro narůžovělé až červenohnědé, pás světlé běle 5–10 cm (zdroj); latex žlutý ve všech částech"))
sp("barringtonia_asiatica", "Barringtonia asiatica", "barringtonie asijská", "Fish poison tree", "Lecythidaceae", "Tree", "indopacifik",
   ["pobrezni_les"], key=True, srcs=("utp", "powo"),
   meas={"form.height_m": (8.0, 25.0), "form.max_height_m": 25.0, "form.trunk_diameter_m": (1.0, 1.5), "habitat.rainfall_mm": (1150.0, 4300.0),
         "habitat.temp_c": (20.0, 35.0), "habitat.ph": (5.1, 8.5), "habitat.elevation_m": (0.5, 350.0), "reproduction.dispersal": ["Water"],
         "habitat.min_rel_light": 0.45, "gameplay.hazard": "plody a semena jedovaté (saponiny) – používají se k omamování ryb"},
   est={"form.height_m": (7.0, 15.0), "form.trunk_diameter_m": (0.4, 1.2), "form.crown_radius_m": (5.0, 9.0), "form.leaf.length_m": (0.2, 0.4),
        "form.leaf.width_m": (0.1, 0.18), "habitat.salt_spray": 0.9, "habitat.soil_salinity_max_ppt": 15.0, "habitat.tide_dist_m": (3.0, 80.0),
        "mechanics.wood_density_kg_m3": 450.0, "reproduction.float_days": 450.0, "appearance.flower_rgb": R(0.9, 0.85, 0.85),
        "appearance.leaf_gloss": 0.7, "distribution.density_per_100m2": 0.15, "distribution.min_spacing_m": 10.0, "form.architecture": "Roux"},
   reason={"reproduction.float_days": "zdroj: plod lehký a vzplývavý, zůstává životaschopný v mořské vodě mnoho měsíců (~15 měsíců odhadem)",
           "mechanics.wood_density_kg_m3": "zdroj: dřevo lehké, měkké; číselně odhad"},
   anatomy=anat(dicot(8.0, 4.0, R(0.3, 0.27, 0.22), R(0.6, 0.45, 0.3), 0.5, R(0.78, 0.65, 0.42), R(0.65, 0.38, 0.25), 7.0, 0.2, 0.5, 220.0, 4.0, 1.0),
                leafan(0.6, "zpeřená", "velmi krátký řapík", 0.7), rootan("kůlové", 3.0, R(0.6, 0.5, 0.35), "dřevnatý kořen"),
                fruit("čtyřhranná plovoucí peckovice", 0.11, 0.09, 0.3, [("lesklý exokarp", 0.5, R(0.25, 0.3, 0.1), False, 1000.0),
                      ("vzdušný vláknitý mezokarp", 18.0, R(0.75, 0.68, 0.5), True, 150.0), ("semeno", 25.0, R(0.92, 0.9, 0.82), False, 1000.0)], 0.0, R(0, 0, 0),
                      "čtyřhranný plod s houbovitým vláknitým mezokarpem (rozměry odhad)"),
                notes="dřevo nažloutlé až červené, lehké, měkké, snadno štípatelné (zdroj)"))
sp("hibiscus_tiliaceus", "Hibiscus tiliaceus", "ibišek lipovitý", "Sea hibiscus (hau)", "Malvaceae", "Tree", "pantropicky",
   ["pobrezni_les", "kerovy_pas", "mokrad"], key=True, srcs=("utp", "powo"),
   meas={"form.height_m": (3.0, 10.0), "form.max_height_m": 10.0, "form.trunk_diameter_m": (0.15, 0.6), "habitat.rainfall_mm": (900.0, 2500.0),
         "habitat.temp_c": (5.0, 41.0), "habitat.elevation_m": (0.3, 800.0), "habitat.min_rel_light": 0.5, "habitat.wind_tolerance": 0.5,
         "life.growth_m_per_yr": 1.0},
   est={"form.crown_radius_m": (3.0, 7.0), "form.leaf.length_m": (0.08, 0.2), "form.leaf.width_m": (0.08, 0.2), "form.architecture": "Troll",
        "form.lean_max": 0.5, "habitat.salt_spray": 0.85, "habitat.soil_salinity_max_ppt": 15.0, "habitat.tide_dist_m": (1.0, 300.0),
        "habitat.soil_moisture": (0.3, 0.95), "mechanics.wood_density_kg_m3": 500.0, "appearance.flower_rgb": R(0.9, 0.8, 0.1),
        "distribution.density_per_100m2": 1.0, "distribution.min_spacing_m": 3.0, "distribution.cluster_prob": 0.8, "reproduction.float_days": 120.0,
        "gameplay.uses": ["lýko na provazy a tapu", "lehké dřevo"], "decomposition.cn_ratio": 30.0, "decomposition.k_per_yr": 2.5},
   reason={"habitat.wind_tolerance": "zdroj: mělce kořenící, náchylný k vyvrácení větrem; ležící větve zakořeňují a tvoří houštiny",
           "life.growth_m_per_yr": "zdroj: rychlý růst"},
   anatomy=anat(dicot(6.0, 5.0, R(0.35, 0.3, 0.25), R(0.85, 0.82, 0.7), 0.4, R(0.85, 0.8, 0.68), R(0.3, 0.32, 0.22), 5.0, 0.2, 0.6, 150.0, 6.0, 2.0, 9.0),
                leafan(0.3, "dlanitá", "dlouhý řapík", 0.2), rootan("povrchové", 1.0, R(0.7, 0.6, 0.45), "mělké kořeny, větve zakořeňují"),
                notes="jádro tmavě zelenohnědé, běl bělavá, dřevo lehké (zdroj); vnitřní kůra (lýko) dlouze vláknitá – provazy (zdroj)"))
sp("casuarina_equisetifolia", "Casuarina equisetifolia", "přesličník přesličkolistý", "Beach she-oak (ironwood)", "Casuarinaceae", "Tree", "indopacifik",
   ["pobrezni_les", "kerovy_pas"], key=True, srcs=("utp", "powo"),
   meas={"form.height_m": (6.0, 35.0), "form.max_height_m": 60.0, "form.trunk_diameter_m": (0.2, 1.0), "life.growth_m_per_yr": 2.0,
         "life.lifespan_yr": 45.0, "habitat.rainfall_mm": (200.0, 3500.0), "habitat.temp_c": (10.0, 35.0), "habitat.ph": (4.0, 8.5),
         "habitat.min_rel_light": 0.65, "habitat.wind_tolerance": 0.95, "mechanics.wood_density_kg_m3": 950.0, "fire.heat_mj_kg": 20.9},
   est={"form.height_m": (10.0, 25.0), "form.crown_radius_m": (3.0, 6.0), "form.leaf.kind": "Needle", "form.leaf.length_m": (0.1, 0.25),
        "form.leaf.width_m": (0.0006, 0.001), "form.architecture": "Massart", "form.branching": {"angle_deg": 60.0, "internode_m": 0.01, "phyllotaxis_deg": 51.4},
        "habitat.salt_spray": 0.95, "habitat.soil_salinity_max_ppt": 20.0, "habitat.elevation_m": (0.8, 30.0), "habitat.tide_dist_m": (2.0, 400.0),
        "habitat.substrates": ["Sand", "CoralRubble", "Loam"], "habitat.nutrients": {"n": "Low", "p": "Low", "k": "Medium"},
        "reproduction.dispersal": ["Wind", "Water"], "distribution.density_per_100m2": 0.6, "distribution.min_spacing_m": 4.0,
        "appearance.leaf_rgb": (R(0.05, 0.09, 0.04), R(0.09, 0.13, 0.06)), "appearance.leaf_transmittance": 0.1, "appearance.leaf_gloss": 0.1,
        "appearance.bark_rgb": (R(0.18, 0.15, 0.12), R(0.3, 0.25, 0.2)), "decomposition.cn_ratio": 60.0, "decomposition.lignin_pct": 30.0,
        "decomposition.k_per_yr": 0.6, "fire.flammability": 0.7, "fire.moisture_pct": 90.0, "gameplay.uses": ["palivové dřevo a uhlí", "větrolam"],
        "distribution.relations": "opad jehlic tlumí podrost; aktinorhizní symbióza s Frankia fixuje dusík"},
   reason={"fire.heat_mj_kg": "zdroj: ~5000 kcal/kg = 20,9 MJ/kg", "life.lifespan_yr": "zdroj: 40–50 let",
           "habitat.nutrients": "Frankia fixuje dusík – roste na chudých píscích"},
   anatomy=anat(dicot(12.0, 5.0, R(0.2, 0.16, 0.13), R(0.6, 0.35, 0.28), 0.3, R(0.75, 0.6, 0.48), R(0.45, 0.18, 0.12), 6.0, 0.3, 0.4, 120.0, 12.0, 1.5, 6.0, 70.0, 40.0),
                leafan(0.8, "redukované šupinovité listy v přeslenech na zelených článkovaných větévkách", "není", 0.2),
                rootan("kůlové s hlízkami Frankia", 3.0, R(0.55, 0.35, 0.25), "kořen s aktinorhizními hlízkami"),
                notes="jádro světle červené až tmavě červenohnědé, běl nažloutlá s růžovým nádechem, středně až ostře oddělené (zdroj); široké dřeňové paprsky"))
sp("thespesia_populnea", "Thespesia populnea", "tespézie topolovitá", "Portia tree (milo)", "Malvaceae", "Tree", "pantropicky",
   ["pobrezni_les", "kerovy_pas"], key=True, srcs=("utp", "powo"),
   meas={"form.height_m": (6.0, 20.0), "form.max_height_m": 20.0, "form.trunk_diameter_m": (0.3, 0.6), "life.growth_m_per_yr": 1.0,
         "habitat.rainfall_mm": (800.0, 5000.0), "habitat.temp_c": (4.0, 35.0), "habitat.elevation_m": (0.5, 150.0), "habitat.ph": (6.0, 8.5),
         "habitat.min_rel_light": 0.6, "habitat.wind_tolerance": 0.95, "appearance.flower_rgb": R(0.9, 0.8, 0.15), "reproduction.dispersal": ["Water"]},
   est={"form.height_m": (6.0, 12.0), "form.crown_radius_m": (3.0, 6.0), "form.leaf.length_m": (0.07, 0.15), "form.leaf.width_m": (0.06, 0.12),
        "habitat.salt_spray": 0.85, "habitat.soil_salinity_max_ppt": 20.0, "habitat.tide_dist_m": (2.0, 120.0), "mechanics.wood_density_kg_m3": 750.0,
        "reproduction.float_days": 180.0, "distribution.density_per_100m2": 0.5, "distribution.min_spacing_m": 5.0, "gameplay.uses": ["řezbářské dřevo"]},
   reason={"life.growth_m_per_yr": "zdroj: 50–150 cm/rok v prvních letech, zpomalení po 7–10 letech; průměr tloušťky 1–3 cm/rok",
           "mechanics.wood_density_kg_m3": "zdroj: dřevo lehké až středně těžké; číselně odhad"},
   anatomy=anat(dicot(6.0, 4.0, R(0.3, 0.27, 0.22), R(0.6, 0.45, 0.3), 0.08, R(0.85, 0.78, 0.65), R(0.3, 0.12, 0.08), 5.0, 0.3, 0.5, 120.0, 8.0, 2.0),
                leafan(0.35, "dlanitá", "dlouhý řapík", 0.4), rootan("kůlové", 2.0, R(0.6, 0.45, 0.3), "dřevnatý kořen"),
                notes="jádro červenohnědé až tmavě hnědé nebo černé, často s fialovým žilkováním; běl 1–2 cm bílá až světle žlutá (zdroj)"))
sp("cordia_subcordata", "Cordia subcordata", "kordie", "Beach cordia (kou)", "Boraginaceae", "Tree", "indopacifik",
   ["pobrezni_les"], key=True, srcs=("utp", "powo"),
   meas={"form.height_m": (4.0, 15.0), "form.max_height_m": 15.0, "form.trunk_diameter_m": (0.2, 0.6), "life.growth_m_per_yr": 1.7,
         "life.maturity_yr": 3.0, "habitat.min_rel_light": 0.3, "reproduction.dispersal": ["Water"]},
   est={"form.crown_radius_m": (3.0, 6.0), "form.leaf.length_m": (0.08, 0.18), "form.leaf.width_m": (0.06, 0.12), "habitat.salt_spray": 0.6,
        "habitat.soil_salinity_max_ppt": 10.0, "habitat.tide_dist_m": (5.0, 200.0), "mechanics.wood_density_kg_m3": 550.0,
        "appearance.flower_rgb": R(0.9, 0.45, 0.05), "distribution.density_per_100m2": 0.4, "distribution.min_spacing_m": 5.0, "reproduction.float_days": 120.0},
   reason={"life.growth_m_per_yr": "zdroj: ~7 m za 4 roky ve východní Jávě", "habitat.min_rel_light": "zdroj: mladé rostliny potřebují přes 30 % relativního světla",
           "habitat.salt_spray": "zdroj: rozumně tolerantní, silná sprška ale poškozuje listy"},
   anatomy=anat(dicot(6.0, 3.0, R(0.3, 0.26, 0.2), R(0.6, 0.45, 0.3), 0.25, R(0.78, 0.68, 0.5), R(0.42, 0.28, 0.2), 5.0, 0.45, 0.5, 150.0, 8.0, 1.5),
                leafan(0.35, "zpeřená", "řapík 3–8 cm", 0.3), rootan("kůlové", 2.0, R(0.6, 0.45, 0.3), "dřevnatý kořen"),
                fruit("peckovice", 0.025, 0.02, 0.005, [("dužnatý oplodí", 3.0, R(0.75, 0.7, 0.45), False, 900.0), ("korkovitá vrstva", 2.0, R(0.7, 0.6, 0.45), True, 300.0),
                      ("tvrdá pecka", 3.0, R(0.5, 0.4, 0.28), False, 1100.0)], 0.0, R(0, 0, 0), "vejčitá peckovice ~25 mm s tvrdou peckou a korkovitým pletivem (zdroj)"),
                notes="jádro světle až tmavě hnědé s fialovým nádechem a tmavými pruhy, ostře oddělené od žlutohnědé běle; vlákno točité, lesklé (zdroj) – vysoký kontrast pruhů"))
sp("guettarda_speciosa", "Guettarda speciosa", "guetarda nádherná", "Beach gardenia", "Rubiaceae", "Tree", "indopacifik",
   ["pobrezni_les", "kerovy_pas"], key=True, srcs=("utp", "powo"),
   meas={"form.max_height_m": 10.0, "appearance.flower_rgb": R(0.95, 0.94, 0.9), "habitat.min_rel_light": 0.45},
   est={"form.height_m": (3.0, 8.0), "form.trunk_diameter_m": (0.15, 0.4), "form.crown_radius_m": (2.5, 5.0), "form.leaf.length_m": (0.15, 0.3),
        "form.leaf.width_m": (0.1, 0.2), "habitat.salt_spray": 0.85, "habitat.tide_dist_m": (3.0, 120.0), "mechanics.wood_density_kg_m3": 750.0,
        "reproduction.dispersal": ["Water", "Birds"], "reproduction.float_days": 150.0, "distribution.density_per_100m2": 0.5, "distribution.min_spacing_m": 4.0},
   reason={"mechanics.wood_density_kg_m3": "zdroj: dřevo tvrdé a trvanlivé; číselně odhad"},
   anatomy=anat(dicot(5.0, 3.0, R(0.33, 0.3, 0.25), R(0.6, 0.5, 0.35), 0.4, R(0.75, 0.68, 0.52), R(0.55, 0.42, 0.28), 3.5, 0.25, 0.5, 80.0, 20.0, 1.5),
                leafan(0.4, "zpeřená, výrazné žilky, plstnatá rubová strana", "řapík 2–5 cm", 0.2), rootan("kůlové", 1.5, R(0.6, 0.5, 0.35), "dřevnatý kořen")))
sp("hernandia_nymphaeifolia", "Hernandia nymphaeifolia", "hernandie leknínolistá", "Lantern tree", "Hernandiaceae", "Tree", "indopacifik",
   ["pobrezni_les"], srcs=("utp", "powo"),
   meas={"form.max_height_m": 10.0, "life.growth_m_per_yr": 1.0, "habitat.min_rel_light": 0.55, "fire.flammability": 0.7},
   est={"form.height_m": (5.0, 10.0), "form.crown_radius_m": (3.0, 7.0), "form.leaf.length_m": (0.15, 0.3),
        "form.leaf.width_m": (0.12, 0.25), "habitat.salt_spray": 0.85, "habitat.tide_dist_m": (3.0, 100.0), "mechanics.wood_density_kg_m3": 350.0,
        "reproduction.dispersal": ["Water"], "reproduction.float_days": 120.0, "distribution.density_per_100m2": 0.2, "distribution.min_spacing_m": 7.0},
   reason={"mechanics.wood_density_kg_m3": "zdroj: dřevo šedavé, měkké, lehké, snadno chytá (troud); číselně odhad", "fire.flammability": "zdroj: dřevo snadno chytá"},
   anatomy=anat(dicot(5.0, 3.0, R(0.4, 0.38, 0.33), R(0.65, 0.6, 0.45), 0.7, R(0.65, 0.63, 0.57), R(0.55, 0.53, 0.48), 6.0, 0.15, 0.5, 200.0, 4.0, 1.0),
                leafan(0.35, "dlanitá, štítnatý list", "dlouhý řapík vetknutý do čepele", 0.4), rootan("kůlové", 2.0, R(0.6, 0.55, 0.45), "dřevnatý kořen"),
                fruit("nažka v nafouklém lucernovitém obalu", 0.04, 0.03, 0.01, [("blanitý obal (lucerna)", 0.5, R(0.85, 0.85, 0.8), False, 200.0),
                      ("žebernatá skořápka", 2.0, R(0.12, 0.1, 0.08), False, 1100.0), ("olejnaté semeno", 12.0, R(0.85, 0.8, 0.65), False, 950.0)], 0.0, R(0, 0, 0),
                      "semeno olejnaté, používá se jako svíčka (zdroj); lucernovitý obal – rozměry odhad")))
sp("pisonia_grandis", "Pisonia grandis", "pisonie velká", "Grand devil's-claws (buka)", "Nyctaginaceae", "Tree", "indopacifik",
   ["pobrezni_les", "vnitrozemi"], key=True, srcs=("utp", "thaman2015", "powo"),
   meas={"form.height_m": (6.0, 14.0), "form.max_height_m": 30.0, "form.trunk_diameter_m": (0.3, 0.5), "life.growth_m_per_yr": 1.0,
         "habitat.min_rel_light": 0.45, "habitat.nutrients": {"n": "High", "p": "High", "k": "High"}, "reproduction.dispersal": ["Birds"],
         "habitat.substrates": ["Sand", "CoralRubble", "Rock"]},
   est={"form.crown_radius_m": (5.0, 10.0), "form.leaf.length_m": (0.1, 0.3), "form.leaf.width_m": (0.05, 0.15), "form.architecture": "Champagnat",
        "habitat.salt_spray": 0.6, "habitat.elevation_m": (1.0, 30.0), "habitat.tide_dist_m": (15.0, 600.0), "mechanics.wood_density_kg_m3": 250.0,
        "appearance.leaf_rgb": (R(0.07, 0.15, 0.04), R(0.12, 0.22, 0.07)), "appearance.leaf_transmittance": 0.35, "appearance.leaf_gloss": 0.15,
        "appearance.bark_rgb": (R(0.35, 0.33, 0.28), R(0.5, 0.48, 0.42)), "distribution.density_per_100m2": 0.4, "distribution.min_spacing_m": 6.0,
        "distribution.cluster_prob": 0.85, "distribution.cluster_radius_m": 25.0, "decomposition.cn_ratio": 18.0, "decomposition.lignin_pct": 8.0,
        "decomposition.k_per_yr": 4.0, "reproduction.distance_m": 5000.0, "mechanics.leaf_flexibility": 0.7,
        "distribution.relations": "tvoří čisté porosty; s hnízdícími mořskými ptáky – guano a fosfátová krusta (Jemo phase) pod porostem"},
   reason={"habitat.nutrients": "zdroj: potřebuje půdu bohatou na draslík; na atolech roste s koloniemi mořských ptáků",
           "mechanics.wood_density_kg_m3": "zdroj: dřevo měkké; číselně odhad", "reproduction.dispersal": "zdroj: lepkavé plody ulpívají na peří ptáků"},
   anatomy=anat(dicot(6.0, 6.0, R(0.4, 0.38, 0.33), R(0.75, 0.72, 0.6), 0.9, R(0.82, 0.78, 0.66), R(0.75, 0.7, 0.58), 8.0, 0.1, 0.6, 150.0, 6.0, 1.0, 5.0, 250.0, 200.0),
                leafan(0.35, "zpeřená, měkké tenké listy", "řapík 2–6 cm", 0.1), rootan("povrchové", 1.0, R(0.75, 0.7, 0.6), "měkký vodnatý kořen"),
                notes="velmi měkké vodnaté dřevo s anomálním sekundárním tloušťkováním (vložené floémové pruhy); kmen se snadno láme"))
sp("hippomane_mancinella", "Hippomane mancinella", "manchinela jedovatá", "Manchineel", "Euphorbiaceae", "Tree", "karibik",
   ["pobrezni_les", "kerovy_pas"], srcs=("utp", "powo"),
   meas={"form.max_height_m": 18.0, "form.trunk_diameter_m": (0.3, 0.9), "life.leaf_drop": "SemiDeciduous",
         "gameplay.hazard": "smrtelně jedovatá: plody, mléčná šťáva (popáleniny kůže), kouř ze dřeva poškozuje oči, nestát pod stromem v dešti"},
   est={"form.height_m": (5.0, 12.0), "form.crown_radius_m": (3.0, 7.0), "form.leaf.length_m": (0.05, 0.1), "form.leaf.width_m": (0.03, 0.06),
        "habitat.salt_spray": 0.8, "habitat.tide_dist_m": (2.0, 60.0), "mechanics.wood_density_kg_m3": 600.0, "appearance.fruit_rgb": R(0.55, 0.6, 0.15),
        "reproduction.dispersal": ["Water", "Animals"], "distribution.density_per_100m2": 0.2},
   reason={"mechanics.wood_density_kg_m3": "zdroj: dřevo poměrně tvrdé, pevné, středně těžké; číselně odhad"},
   anatomy=anat(dicot(6.0, 4.0, R(0.35, 0.3, 0.25), R(0.85, 0.85, 0.8), 0.3, R(0.72, 0.62, 0.45), R(0.3, 0.2, 0.12), 4.0, 0.35, 0.5, 120.0, 8.0, 1.0),
                leafan(0.35, "zpeřená", "dlouhý řapík", 0.6), rootan("kůlové", 2.0, R(0.6, 0.5, 0.35), "kořen s mléčnicemi (latex)"),
                notes="jádro tmavě hnědé s hnědými a černými kresbami, běl světle hnědá (zdroj); všechny části obsahují bílý jedovatý latex"))

# ---------- 6) vnitrozemí
sp("morinda_citrifolia", "Morinda citrifolia", "morinda citrusolistá (noni)", "Noni", "Rubiaceae", "Tree", "indopacifik",
   ["vnitrozemi", "pobrezni_les"], key=True, srcs=("utp", "powo"),
   meas={"form.height_m": (2.0, 6.0), "form.max_height_m": 10.0, "form.trunk_diameter_m": (0.08, 0.12), "life.maturity_yr": 3.0,
         "habitat.rainfall_mm": (700.0, 4200.0), "habitat.temp_c": (12.0, 36.0), "habitat.ph": (4.3, 7.0), "habitat.min_rel_light": 0.25,
         "reproduction.dispersal": ["Water", "Birds"], "appearance.fruit_rgb": R(0.85, 0.85, 0.7)},
   est={"form.crown_radius_m": (1.5, 3.0), "form.leaf.length_m": (0.2, 0.4), "form.leaf.width_m": (0.1, 0.2), "habitat.salt_spray": 0.6,
        "habitat.elevation_m": (1.5, 40.0), "habitat.tide_dist_m": (15.0, 1000.0), "mechanics.wood_density_kg_m3": 500.0, "appearance.leaf_gloss": 0.65,
        "distribution.density_per_100m2": 0.8, "distribution.min_spacing_m": 2.5, "distribution.grows_under": ["cocos_nucifera", "pisonia_grandis", "terminalia_catappa"],
        "gameplay.edible": ["plody (noni)", "mladé listy"]},
   reason={"mechanics.wood_density_kg_m3": "zdroj: dřevo žlutohnědé, měkké, při sušení praská; číselně odhad"},
   anatomy=anat(dicot(4.0, 2.0, R(0.4, 0.35, 0.28), R(0.75, 0.6, 0.3), 0.7, R(0.75, 0.62, 0.38), R(0.65, 0.5, 0.28), 4.0, 0.15, 0.5, 90.0, 20.0, 3.0),
                leafan(0.4, "zpeřená", "řapík 1–2 cm", 0.6), rootan("kůlové", 2.0, R(0.75, 0.55, 0.2), "žlutý až oranžový kořen (barvivo morindon)"),
                fruit("souplodí", 0.07, 0.025, 0.15, [("voskový exokarp s polygonálními políčky", 0.5, R(0.85, 0.85, 0.7), False, 1000.0),
                      ("dužina", 8.0, R(0.9, 0.88, 0.75), False, 1000.0)], 0.0, R(0, 0, 0), "vejčité souplodí 3–10 cm × 2–3 cm (zdroj)")))
sp("artocarpus_altilis", "Artocarpus altilis", "chlebovník obecný", "Breadfruit", "Moraceae", "Tree", "indopacifik",
   ["vnitrozemi"], srcs=("utp", "powo"),
   meas={"form.max_height_m": 30.0, "form.height_m": (10.0, 18.0), "form.trunk_diameter_m": (0.5, 1.8), "life.maturity_yr": 4.0,
         "habitat.rainfall_mm": (1500.0, 3000.0), "habitat.temp_c": (12.0, 40.0), "habitat.elevation_m": (1.5, 650.0), "habitat.min_rel_light": 0.25},
   est={"form.crown_radius_m": (5.0, 9.0), "form.leaf.length_m": (0.3, 0.6), "form.leaf.width_m": (0.2, 0.45), "form.architecture": "Rauh",
        "habitat.salt_spray": 0.3, "habitat.soil_salinity_max_ppt": 3.0, "habitat.tide_dist_m": (40.0, 2000.0), "habitat.substrates": ["Loam", "Sand"],
        "mechanics.wood_density_kg_m3": 400.0, "reproduction.dispersal": ["Vegetative", "Bats"], "distribution.density_per_100m2": 0.15,
        "distribution.min_spacing_m": 10.0, "gameplay.edible": ["plody (pečené, vařené)"], "gameplay.uses": ["latex na utěsnění kánoí", "lehké dřevo"]},
   reason={"mechanics.wood_density_kg_m3": "zdroj: dřevo velmi lehké, měkké, nízké měrné hmotnosti; číselně odhad"},
   anatomy=anat(dicot(8.0, 5.0, R(0.4, 0.37, 0.3), R(0.85, 0.85, 0.78), 0.5, R(0.75, 0.62, 0.35), R(0.78, 0.55, 0.2), 6.0, 0.25, 0.5, 200.0, 4.0, 1.0),
                leafan(0.4, "zpeřená, hluboce zpeřeně laločnatý list", "silný řapík", 0.4), rootan("povrchové a opěrné", 2.0, R(0.7, 0.55, 0.35), "kořeny s latexem"),
                fruit("souplodí (syncarp)", 0.2, 0.15, 2.0, [("zelená bradavičnatá slupka", 2.0, R(0.25, 0.4, 0.08), False, 1000.0),
                      ("škrobová dužina", 60.0, R(0.92, 0.88, 0.7), False, 1000.0)], 0.05, R(0.8, 0.75, 0.6),
                      "zralé souplodí ~20 cm (zdroj); dužina bílá až nažloutlá, středem prochází dřeňová osa"),
                notes="jádro zlatavé s oranžovými tečkami, běl žlutá až hnědožlutá (zdroj); bílý lepkavý latex"))
sp("ochrosia_oppositifolia", "Ochrosia oppositifolia", "ochrosie", "Ochrosia", "Apocynaceae", "Tree", "indopacifik",
   ["vnitrozemi", "pobrezni_les"], srcs=("powo", "vandervelde2003"),
   est={"form.height_m": (5.0, 15.0), "form.max_height_m": 15.0, "form.crown_radius_m": (3.0, 5.0), "form.leaf.length_m": (0.1, 0.25), "habitat.tide_dist_m": (20.0, 800.0),
        "mechanics.wood_density_kg_m3": 600.0, "reproduction.float_days": 180.0, "distribution.density_per_100m2": 0.2, "gameplay.hazard": "latex dráždivý"},
   anatomy=anat(dicot(5.0, 3.0, R(0.35, 0.32, 0.27), R(0.8, 0.8, 0.72), 0.5, R(0.8, 0.75, 0.6), R(0.7, 0.62, 0.45), 4.0, 0.2, 0.5, 80.0, 20.0),
                leafan(0.4, "zpeřená", "řapík", 0.6), rootan("kůlové", 2.0, R(0.7, 0.6, 0.45), "kořen s latexem")))
sp("premna_serratifolia", "Premna serratifolia", "premna", "Headache tree", "Lamiaceae", "Shrub", "indopacifik",
   ["vnitrozemi", "pobrezni_les"], srcs=("powo", "vandervelde2003"),
   est={"form.height_m": (2.0, 7.0), "form.max_height_m": 10.0, "habitat.tide_dist_m": (15.0, 800.0), "mechanics.wood_density_kg_m3": 600.0,
        "reproduction.dispersal": ["Birds"], "distribution.density_per_100m2": 0.6, "habitat.min_rel_light": 0.25},
   anatomy=anat(dicot(4.0, 2.0, R(0.38, 0.33, 0.27), R(0.65, 0.55, 0.38), 0.5, R(0.75, 0.68, 0.52), R(0.55, 0.45, 0.3), 3.0, 0.2, 0.5, 70.0, 20.0),
                leafan(0.3, "zpeřená, aromatické listy", "řapík", 0.2), rootan("kůlové", 1.5, R(0.6, 0.5, 0.35), "dřevnatý kořen")))
sp("ficus_tinctoria", "Ficus tinctoria", "fíkovník barvířský", "Dye fig", "Moraceae", "Tree", "indopacifik",
   ["vnitrozemi", "skaly"], srcs=("powo", "vandervelde2003"),
   est={"form.height_m": (3.0, 10.0), "form.crown_radius_m": (3.0, 6.0), "habitat.tide_dist_m": (20.0, 1000.0), "habitat.substrates": ["Rock", "Loam", "CoralRubble"],
        "mechanics.wood_density_kg_m3": 450.0, "reproduction.dispersal": ["Birds", "Bats"], "distribution.density_per_100m2": 0.2},
   anatomy=anat(dicot(5.0, 3.0, R(0.45, 0.42, 0.36), R(0.85, 0.85, 0.78), 0.8, R(0.82, 0.78, 0.65), R(0.75, 0.7, 0.55), 6.0, 0.15, 0.6, 180.0, 5.0, 2.0),
                leafan(0.4, "zpeřená", "řapík", 0.3), rootan("vzdušné a kůlové", 2.0, R(0.6, 0.55, 0.45), "kořeny s latexem, často vrůstají do puklin skály")))

# ---------- 7) mokřady, sladkovodní čočky, skály
sp("cyrtosperma_merkusii", "Cyrtosperma merkusii", "kyrtosperma (bažinné taro)", "Giant swamp taro (pulaka)", "Araceae", "Herb", "indopacifik",
   ["mokrad"], srcs=("powo", "vandervelde2003"),
   est={"form.height_m": (1.5, 4.0), "form.max_height_m": 6.0, "form.leaf.kind": "Simple", "form.leaf.length_m": (0.6, 1.5), "form.leaf.width_m": (0.4, 1.0),
        "habitat.elevation_m": (0.5, 6.0), "habitat.tide_dist_m": (40.0, 1000.0), "habitat.soil_moisture": (0.8, 1.0), "habitat.soil_salinity_max_ppt": 3.0,
        "habitat.salt_spray": 0.2, "habitat.substrates": ["Mud", "Loam"], "distribution.density_per_100m2": 25.0, "distribution.min_spacing_m": 1.0,
        "gameplay.edible": ["hlíza (po dlouhém vaření)"], "gameplay.hazard": "syrová hlíza obsahuje šťavelan vápenatý (rafidy) – pálí"},
   reason={"habitat.elevation_m": "pěstuje se v jamách vykopaných ke sladkovodní čočce (Ghyben-Herzberg) uprostřed atolu"},
   anatomy=anat(herb(80.0, R(0.4, 0.38, 0.25)), leafan(0.5, "zpeřená, šípovitý list", "dlouhý ostnitý řapík s aerenchymem", 0.3),
                rootan("hlíza", 0.8, R(0.85, 0.78, 0.65), "škrobová hlíza s rafidy šťavelanu vápenatého")))
sp("acrostichum_aureum", "Acrostichum aureum", "kapradina mangrovová", "Golden leather fern", "Pteridaceae", "Fern", "pantropicky",
   ["mokrad", "mangrove"], srcs=("powo",),
   est={"form.height_m": (1.0, 3.0), "form.max_height_m": 4.0, "form.leaf.kind": "Compound", "form.leaf.length_m": (1.0, 3.0), "form.leaf.width_m": (0.2, 0.5),
        "habitat.elevation_m": (-0.1, 4.0), "habitat.tide_dist_m": (-5.0, 400.0), "habitat.soil_moisture": (0.7, 1.0), "habitat.soil_salinity_max_ppt": 20.0,
        "habitat.substrates": ["Mud", "Loam"], "distribution.density_per_100m2": 10.0, "distribution.min_spacing_m": 1.2},
   anatomy=anat(herb(30.0, R(0.3, 0.25, 0.15)), leafan(0.6, "síťnatá", "silný řapík s cévními svazky (diktyostélé)", 0.4),
                rootan("oddenek", 0.5, R(0.35, 0.25, 0.15), "silný oddenek se šupinami a cévními svazky")))
sp("portulaca_lutea", "Portulaca lutea", "šrucha žlutá", "Native purslane", "Portulacaceae", "Herb", "indopacifik",
   ["skaly", "pionyri"], srcs=("powo", "thaman2015"),
   est={"form.height_m": (0.05, 0.2), "form.leaf.kind": "Succulent", "habitat.substrates": ["Rock", "CoralRubble", "Sand"], "habitat.salt_spray": 0.95,
        "habitat.elevation_m": (0.5, 8.0), "habitat.tide_dist_m": (0.0, 60.0), "appearance.flower_rgb": R(0.95, 0.8, 0.1), "distribution.density_per_100m2": 60.0},
   anatomy=anat(herb(4.0, R(0.4, 0.2, 0.15), succ=True), leafan(2.5, "nezřetelná (sukulentní)", "bez řapíku", 0.3),
                rootan("kůlový dužnatý", 0.3, R(0.75, 0.65, 0.5), "dužnatý kořen")))


# ------------------------------------------------------------------ výživa jedlých částí (na 100 g jedlé části)
NUTRITION = {
    "cocos_nucifera": (["usda_coco", "usda_cocowater"], [
        food("kokosová voda (mladý zelený ořech)", "Raw", 1.5, 0.3, 19.0, 0.72, 0.2, 3.71, 1.1, 95.0, "usda_cocowater", False, sugars=2.61, k=250.0, na=105.0, ca=24.0, mg=25.0,
             note="mladý ořech 6–8 měsíců obsahuje 0,3–0,6 l vody (podíl jedlé části odhad); hlavní zdroj tekutin a draslíku pro hráče"),
        food("dužina (tuhý endosperm zralého ořechu)", "Raw", 1.5, 0.26, 354.0, 3.33, 33.49, 15.23, 9.0, 46.99, "usda_coco", False, sugars=6.23, k=356.0, na=20.0, ca=14.0, fe=2.43, mg=32.0, vc=3.3,
             note="USDA: dužina jednoho středního ořechu 397 g (~1405 kcal); 80 % energie z tuku – při nadměrném příjmu průjem"),
        food("palmové srdce (vrcholový meristém)", "Raw", 3.0, 1.0, 40.0, 2.5, 0.5, 6.0, 2.0, 89.0, "utp", True,
             note="sklizeň zabije palmu (jediný vrcholový meristém); hodnoty odhad"),
    ]),
    "artocarpus_altilis": (["usda_breadfruit"], [
        food("plod (zralý, škrobový)", "Cooked", 1.5, 0.8, 103.0, 1.07, 0.23, 27.12, 4.9, 70.65, "usda_breadfruit", False, sugars=11.0, k=490.0, na=2.0, ca=17.0, fe=0.54, vc=29.0,
             season="Wet", note="obvykle se peče nebo vaří; syrový zralý je jedlý, ale méně stravitelný (hodnoty jsou pro syrový)"),
    ]),
    "terminalia_catappa": (["ng2015"], [
        food("semeno (mořská mandle)", "Raw", 0.03, 0.08, 593.0, 25.0, 52.0, 12.0, 6.0, 4.0, "ng2015", True,
             note="energie 593 kcal/100 g podle Ng et al. 2015; bílkoviny a tuk zvoleny uvnitř rozsahů studie (18–41 % / 43–64 %), sacharidy, vláknina a voda dopočítány – odhad; malý výtěžek, nutno rozbít tvrdý endokarp"),
    ]),
    "pandanus_tectorius": (["pandanus_rev", "englberger2003"], [
        food("dužnatá báze peckovic (oplodí)", "Raw", 0.05, 0.3, 80.0, 1.3, 0.7, 17.0, 3.5, 80.0, "pandanus_rev", False,
             note="energie dopočítána Atwaterovými faktory z makroživin přehledu; vláknitá báze se žvýká, vlákna se vyplivnou; oranžové kultivary bohaté na beta-karoten (Englberger 2003)"),
    ]),
    "morinda_citrifolia": ([], [
        food("plod (zralý, měkký)", "Raw", 0.15, 0.85, 35.0, 0.6, 0.3, 8.0, 3.0, 89.0, "utp", True, vc=50.0, toxin="hořké látky, vzácné hlášky hepatotoxicity šťávy", tox=0.1,
             note="nouzová potrava, silně páchne (kyselina kaprylová); hodnoty odhad"),
    ]),
    "portulaca_lutea": ([], [
        food("listy a stonky", "Raw", 0.05, 0.9, 20.0, 2.0, 0.4, 3.4, 1.0, 92.9, "powo", True, k=490.0, vc=21.0, toxin="šťavelany", tox=0.05,
             note="hodnoty převzaty z příbuzné šruchy zelné (Portulaca oleracea) – odhad, neověřeno pro P. lutea"),
    ]),
    "cyrtosperma_merkusii": ([], [
        food("hlíza", "LongCooked", 5.0, 0.7, 120.0, 0.8, 0.2, 28.0, 1.5, 70.0, "powo", True, toxin="rafidy šťavelanu vápenatého (pálení v ústech a hrdle)", tox=0.35,
             note="syrová hlíza nejedlá, vaří se hodiny; hodnoty odhad podle tara"),
    ]),
    "coccoloba_uvifera": ([], [
        food("plody (hrozen)", "Raw", 0.005, 0.5, 70.0, 0.5, 0.3, 17.0, 2.0, 80.0, "utp", True, note="šťavnatý nakyslý plod 15–20 mm s velkou peckou (zdroj); živiny odhad"),
    ]),
    "cordia_subcordata": ([], [
        food("plod", "Raw", 0.006, 0.5, 60.0, 0.8, 0.5, 14.0, 3.0, 82.0, "utp", True, toxin="u některých lidí žaludeční potíže", tox=0.1,
             note="zdroj: dužina sladká, obecně jedlá, někdy způsobuje žaludeční potíže; živiny odhad"),
    ]),
    "canavalia_rosea": ([], [
        food("semena (zralá)", "LongCooked", 0.0015, 0.9, 340.0, 25.0, 2.5, 55.0, 8.0, 10.0, "powo", True, toxin="kanavanin (syrová semena)", tox=0.4,
             note="nouzová potrava jen po dlouhém vaření se slitím vody; hodnoty odhad podle příbuzných druhů Canavalia"),
    ]),
    "vigna_marina": ([], [
        food("mladé lusky a semena", "Cooked", 0.002, 0.9, 110.0, 7.0, 0.5, 20.0, 5.0, 70.0, "powo", True, note="hodnoty odhad podle příbuzných druhů Vigna"),
    ]),
    "sesuvium_portulacastrum": ([], [
        food("listy (dužnaté)", "Cooked", 0.03, 0.9, 20.0, 1.5, 0.3, 3.5, 1.2, 92.0, "lonard1997", True, na=1500.0, toxin="vysoký obsah soli a šťavelanů", tox=0.05,
             note="velmi slané – zvyšuje žízeň; před jídlem se louhuje; hodnoty odhad"),
    ]),
    "enhalus_acoroides": ([], [
        food("semena", "Raw", 0.002, 0.6, 140.0, 5.0, 1.0, 28.0, 2.0, 60.0, "powo", True, season="Dry", note="semena jedí pobřežní komunity v jihovýchodní Asii; hodnoty odhad"),
    ]),
    "barringtonia_asiatica": ([], [
        food("semeno", "Inedible", 0.3, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, "utp", False, toxin="saponiny (omamují ryby)", tox=0.8, note="jedovaté (zdroj)"),
    ]),
    "hippomane_mancinella": ([], [
        food("plod (manchinela)", "Inedible", 0.02, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, "utp", False, toxin="forbolové estery v plodu a latexu", tox=1.0,
             note="smrtelně jedovaté; i kontakt s latexem a dým ze dřeva škodí (zdroj)"),
    ]),
}
for s_ in SPECIES:
    if s_["id"] in NUTRITION:
        extra, parts = NUTRITION[s_["id"]]
        have = {x["key"] for x in s_["sources"]}
        for k in extra:
            if k not in have:
                s_["sources"].append(src(k, s_["latin"]))
        for part in parts:
            if part["source"] not in {x["key"] for x in s_["sources"]}:
                s_["sources"].append(src(part["source"], s_["latin"]))
        s_["gameplay"]["nutrition"] = parts

# vzhled kůry podle referencí (docs/reference_vegetace.md) a popisů ve zdrojích
BARK = {
    "calophyllum_inophyllum": ("Diamond", 0.07, 0.6, 0.45),
    "terminalia_catappa": ("Fissured", 0.05, 0.45, 0.25),
    "hibiscus_tiliaceus": ("Smooth", 0.04, 0.2, 0.3),
    "pisonia_grandis": ("Smooth", 0.06, 0.15, 0.35),
    "casuarina_equisetifolia": ("Scaly", 0.06, 0.7, 0.15),
    "cocos_nucifera": ("Ringed", 0.06, 0.35, 0.1),
    "pandanus_tectorius": ("Ringed", 0.03, 0.4, 0.05),
    "barringtonia_asiatica": ("Smooth", 0.05, 0.25, 0.3),
    "cordia_subcordata": ("Fissured", 0.04, 0.55, 0.25),
    "thespesia_populnea": ("Fissured", 0.04, 0.6, 0.3),
    "heliotropium_foertherianum": ("Fissured", 0.05, 0.8, 0.2),
    "guettarda_speciosa": ("Smooth", 0.04, 0.25, 0.3),
    "morinda_citrifolia": ("Smooth", 0.03, 0.2, 0.2),
    "artocarpus_altilis": ("Smooth", 0.05, 0.2, 0.25),
    "ficus_tinctoria": ("Smooth", 0.05, 0.15, 0.3),
    "rhizophora_mucronata": ("Plated", 0.05, 0.5, 0.15),
    "rhizophora_mangle": ("Plated", 0.05, 0.5, 0.15),
    "bruguiera_gymnorrhiza": ("Fissured", 0.04, 0.5, 0.15),
    "avicennia_marina": ("Plated", 0.04, 0.3, 0.2),
    "pemphis_acidula": ("Fissured", 0.02, 0.7, 0.2),
    "hippomane_mancinella": ("Fissured", 0.04, 0.5, 0.25),
    "coccoloba_uvifera": ("Plated", 0.04, 0.4, 0.2),
}
for s_ in SPECIES:
    b = BARK.get(s_["id"])
    if b:
        s_["appearance"]["bark"] = {"pattern": "@" + b[0], "scale_m": b[1], "depth": b[2], "lichen": b[3]}
        s_["estimates"].append({"field": "appearance.bark", "odhad": True, "reason": "vzor kůry podle referenčních fotografií (docs/reference_vegetace.md) a slovního popisu kůry ve zdrojích; rozměry odhad"})
    else:
        s_["appearance"]["bark"] = {"pattern": "@Fissured", "scale_m": 0.05, "depth": 0.4, "lichen": 0.2}
        s_["estimates"].append({"field": "appearance.bark", "odhad": True, "reason": "výchozí vzor kůry (podélné brázdy), druh nemá ověřený popis kůry"})
# přesličník: jehlicovité větévky jsou šedozelené, ne černé (reference)
for s_ in SPECIES:
    if s_["id"] == "casuarina_equisetifolia":
        s_["appearance"]["leaf_rgb"] = (R(0.07, 0.11, 0.05), R(0.12, 0.16, 0.08))

# anatomické barvy byly vybrány z fotografií v sRGB -> převod do lineárního RGB
def srgb_lin(c):
    return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4
def lin_tree(o):
    if isinstance(o, tuple) and o and o[0] == "rgb":
        return ("rgb",) + tuple(round(srgb_lin(x), 4) for x in o[1:])
    if isinstance(o, tuple):
        return tuple(lin_tree(x) for x in o)
    if isinstance(o, list):
        return [lin_tree(x) for x in o]
    if isinstance(o, dict):
        return {k: lin_tree(v) for k, v in o.items()}
    return o
for s_ in SPECIES:
    s_["anatomy"] = lin_tree(s_["anatomy"])

# volitelná pole RON -> Some(...)
for s_ in SPECIES:
    ap = s_["appearance"]
    for k in ("flower_rgb", "fruit_rgb", "prospect"):
        if ap[k] is not None:
            ap[k] = ("some", ap[k])
    r = s_["reproduction"]
    if r["float_days"] is not None:
        r["float_days"] = ("some", r["float_days"])

# ------------------------------------------------------------------ zóny, biom, formy
ZONES = [
    dict(id="laguna_trava", name_cs="mořská tráva a řasy v laguně a na šelfu", order=1,
         description="Mělké písčité dno laguny a šelfu do ~6 m, louky mořských trav (Thalassia, Halodule, Syringodium, Enhalus) a vápnité řasy Halimeda.",
         elevation_m=(-6.0, -0.3), tide_dist_m=(-400.0, -2.0), exposure=(0.0, 1.0), rock=(0.0, 0.6), moisture=(0.0, 1.0), max_slope=0.4, softness=0.15),
    dict(id="mangrove", name_cs="mangrovy v chráněné laguně", order=2,
         description="Přílivová zóna v závětří (chráněné pobřeží, laguna): bahno a písek mezi -1 a +0,5 m, kořenovníky na mořské straně, Bruguiera a Lumnitzera k pevnině.",
         elevation_m=(-1.2, 0.5), tide_dist_m=(-60.0, 8.0), exposure=(0.0, 0.42), rock=(0.0, 0.3), moisture=(0.0, 1.0), max_slope=0.15, softness=0.2),
    dict(id="pionyri", name_cs="pobřežní pionýři na písku", order=3,
         description="Plazivé rostliny a trávy na pláži nad čárou přílivu (Ipomoea, Lepturus, Sesuvium, Vigna), silná solná sprška, pohyblivý písek.",
         elevation_m=(0.3, 3.2), tide_dist_m=(0.0, 30.0), exposure=(0.0, 1.0), rock=(0.0, 0.5), moisture=(0.0, 1.0), max_slope=0.5, softness=0.25),
    dict(id="kerovy_pas", name_cs="pobřežní keřový pás", order=4,
         description="Hustý pás keřů odolných vůči solné spršce (Scaevola, Heliotropium, Suriana, Pandanus) na hřbetu pláže a korálové drti.",
         elevation_m=(0.8, 6.0), tide_dist_m=(4.0, 55.0), exposure=(0.0, 1.0), rock=(0.0, 0.6), moisture=(0.0, 1.0), max_slope=0.6, softness=0.25),
    dict(id="pobrezni_les", name_cs="pobřežní les a kokosové háje", order=5,
         description="Pobřežní les (Calophyllum, Terminalia, Barringtonia, Cordia, Guettarda) a kokosové háje za keřovým pásem na stabilizovaném písku.",
         elevation_m=(1.2, 14.0), tide_dist_m=(15.0, 160.0), exposure=(0.0, 1.0), rock=(0.0, 0.5), moisture=(0.0, 1.0), max_slope=0.6, softness=0.25),
    dict(id="vnitrozemi", name_cs="vnitrozemský les a křoviny", order=6,
         description="Vyšší a stabilnější půdy s humusem: Pisonia, Morinda, chlebovník, fíkovníky, podrost Premna a Ochrosia.",
         elevation_m=(4.0, 60.0), tide_dist_m=(60.0, 2000.0), exposure=(0.0, 1.0), rock=(0.0, 0.5), moisture=(0.0, 1.0), max_slope=0.8, softness=0.25),
    dict(id="skaly", name_cs="skály a útesy", order=7,
         description="Vápencové plotny, balvany a útesy: Pemphis, Portulaca, Lepturus, Fimbristylis v puklinách.",
         elevation_m=(-0.5, 60.0), tide_dist_m=(-10.0, 2000.0), exposure=(0.0, 1.0), rock=(0.35, 1.0), moisture=(0.0, 1.0), max_slope=2.0, softness=0.15),
    dict(id="mokrad", name_cs="mokřady a sladkovodní čočky", order=8,
         description="Sníženiny ve vnitrozemí, kde se k povrchu blíží sladkovodní čočka nebo se stéká voda: Cyrtosperma, Acrostichum, Hibiscus, Sesuvium.",
         elevation_m=(0.3, 12.0), tide_dist_m=(25.0, 2000.0), exposure=(0.0, 1.0), rock=(0.0, 0.3), moisture=(0.72, 1.0), max_slope=0.25, softness=0.15),
]

BIOME = dict(
    id="tropicky_ostrov", name_cs="tropický ostrov Indo-Pacifiku",
    description="Vulkanicko-korálový ostrov ve 14° s. š. s pasátem; skladba podle flór atolů Marshallových ostrovů, Kiritimati a Velkého bariérového útesu. Karibské druhy jsou v datech pro srovnání, v tomto biomu se nevysazují.",
    trade_wind_dir_rad=0.7, rainfall_mm=2200.0, mean_temp_c=27.5, instance_cap=2000, field_res_m=4.0,
    entries=[], sources=[src("thaman2015"), src("vandervelde2003"), src("pacsci_atoll"), src("lizard")])

ABUND = {
    "cocos_nucifera": 1.0, "pandanus_tectorius": 0.8, "scaevola_taccada": 1.0, "heliotropium_foertherianum": 0.7, "suriana_maritima": 0.35,
    "pemphis_acidula": 0.6, "sophora_tomentosa": 0.2, "terminalia_catappa": 0.7, "calophyllum_inophyllum": 0.6, "barringtonia_asiatica": 0.4,
    "hibiscus_tiliaceus": 0.6, "casuarina_equisetifolia": 0.5, "thespesia_populnea": 0.4, "cordia_subcordata": 0.4, "guettarda_speciosa": 0.5,
    "hernandia_nymphaeifolia": 0.25, "pisonia_grandis": 0.8, "morinda_citrifolia": 0.6, "artocarpus_altilis": 0.3, "ochrosia_oppositifolia": 0.3,
    "premna_serratifolia": 0.4, "ficus_tinctoria": 0.3, "rhizophora_mucronata": 1.0, "bruguiera_gymnorrhiza": 0.6, "avicennia_marina": 0.7,
    "lumnitzera_racemosa": 0.3, "ipomoea_pes_caprae": 1.0, "lepturus_repens": 1.0, "sesuvium_portulacastrum": 0.6, "vigna_marina": 0.5,
    "canavalia_rosea": 0.4, "cassytha_filiformis": 0.4, "fimbristylis_cymosa": 0.7, "sporobolus_virginicus": 0.4, "stenotaphrum_micranthum": 0.9, "nephrolepis_biserrata": 0.8, "microsorum_scolopendria": 0.7, "boerhavia_repens": 0.9, "melanthera_biflora": 0.8, "triumfetta_procumbens": 0.7, "tribulus_cistoides": 0.4, "euphorbia_hirta": 0.6, "thuarea_involuta": 0.5,
    "spinifex_littoreus": 0.5, "thalassia_hemprichii": 1.0, "halodule_uninervis": 0.7, "syringodium_isoetifolium": 0.5, "enhalus_acoroides": 0.4,
    "halimeda_opuntia": 0.5, "cyrtosperma_merkusii": 0.6, "acrostichum_aureum": 0.6, "portulaca_lutea": 0.5,
}
for s in SPECIES:
    if s["region"] != "karibik" and s["id"] in ABUND:
        BIOME["entries"].append({"species": s["id"], "abundance": ABUND[s["id"]], "zones": []})

FORMS = {
    "palm": dict(trunk_curve=(0.02, 0.25), ring_spacing_m=(0.04, 0.09), taper=(0.3, 0.45), frond_count=(22, 32), frond_length_m=(4.0, 6.0),
                 leaflets_per_side=(90, 120), frond_droop=(0.1, 0.35), frond_dead_frac=(0.05, 0.2)),
    "pandan": dict(branch_levels=(1, 4), prop_roots=(4, 20), prop_root_height_m=(0.5, 2.0), leaves_per_tuft=(30, 70), leaf_spirals=3),
    "tree": dict(method="space_colonization", attraction_points=(400, 3000), kill_radius_m=(0.3, 0.8), influence_radius_m=(1.5, 4.0),
                 segment_m=(0.15, 0.4), pipe_exponent=(2.0, 2.5), tropism_gravity=(-0.1, 0.2), tropism_light=(0.1, 0.5), leaf_cluster_m=(0.3, 0.8)),
    "shrub": dict(stems=(3, 12), dome_flatness=(0.4, 0.8), branch_angle_deg=(30.0, 65.0), leaf_density=(0.5, 0.95)),
    "mangrove": dict(stilt_roots=(8, 40), stilt_height_m=(0.5, 2.5), pneumatophores_per_m2=(20.0, 120.0), pneumatophore_height_m=(0.1, 0.3)),
    "liana": dict(stem_length_m=(1.0, 20.0), host_coverage=(0.1, 0.8)),
    "creeper": dict(runner_length_m=(2.0, 30.0), branch_prob=(0.05, 0.2), node_spacing_m=(0.05, 0.25), seaward_bias=(0.3, 0.8)),
    "grass": dict(blades=(20, 120), blade_length_m=(0.05, 0.4), blade_width_m=(0.002, 0.006), bend=(0.2, 0.6), clump_radius_m=(0.05, 0.4)),
    "sedge": dict(blades=(15, 60), blade_length_m=(0.1, 0.35), blade_width_m=(0.001, 0.004), bend=(0.1, 0.4), clump_radius_m=(0.03, 0.15)),
    "herb": dict(blades=(3, 12), blade_length_m=(0.05, 1.5), blade_width_m=(0.01, 1.0), bend=(0.1, 0.5), clump_radius_m=(0.05, 1.0)),
    "fern": dict(blades=(6, 20), blade_length_m=(0.5, 3.0), blade_width_m=(0.15, 0.5), bend=(0.2, 0.5), clump_radius_m=(0.2, 1.0)),
    "seagrass": dict(blades=(2, 6), blade_length_m=(0.05, 1.0), blade_width_m=(0.0005, 0.018), bend=(0.3, 0.9), clump_radius_m=(0.01, 0.03)),
    "alga": dict(blades=(5, 30), blade_length_m=(0.01, 0.03), blade_width_m=(0.008, 0.02), bend=(0.0, 0.2), clump_radius_m=(0.05, 0.2)),
}

HEADER = "// Terra – flóra tropického ostrova. Formát a zdroje: docs/flora.md. Jednotky: m, kg, °C, roky, ‰, GPa, MPa, MJ/kg; barvy lineární RGB.\n"

def write(path, obj):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    o = copy.deepcopy(obj)
    enumify(o)
    with open(path, "w", encoding="utf-8") as f:
        f.write(HEADER + fmt(o) + "\n")

for s in SPECIES:
    s2 = copy.deepcopy(s)
    # výčty uvnitř vnořených struktur
    s2["form"]["kind"] = s2["form"]["kind"]
    write(f"{OUT}/species/{s['id']}.ron", s2)
write(f"{OUT}/zones.ron", {"zones": ZONES})
write(f"{OUT}/biomes/tropicky_ostrov.ron", BIOME)
write(f"{OUT}/forms.ron", FORMS)
print(len(SPECIES), "druhů,", sum(1 for s in SPECIES if s["key_species"]), "hlavních,",
      sum(len(s["estimates"]) for s in SPECIES), "odhadnutých polí")

# ------------------------------------------------------------------ tabulka pro docs/flora.md
ZN = {z["id"]: z["order"] for z in ZONES}
rows = []
for s_ in sorted(SPECIES, key=lambda s: (min(ZN[z] for z in s["distribution"]["zones"]), not s["key_species"], s["latin"])):
    srcs = ", ".join(f"[{x['key']}]({x['url']})" if x["url"] else x["key"] for x in s_["sources"] if x["key"] != "feret2017")
    rows.append(f"| {'**' if s_['key_species'] else ''}*{s_['latin']}*{'**' if s_['key_species'] else ''} | {s_['name_cs']} | {s_['form']['kind']} | {', '.join(s_['distribution']['zones'])} | {s_['region']} | {len(s_['estimates'])} | {srcs} |")
nut = []
for s_ in SPECIES:
    for n in s_["gameplay"]["nutrition"]:
        prep = n["prep"][1:]
        nut.append(f"| *{s_['latin']}* | {n['part']} | {prep} | {n['energy_kcal']:.0f} | {n['protein_g']} | {n['fat_g']} | {n['carbs_g']} | {n['water_g']} | {n['toxicity']} | {'odhad' if n['odhad'] else n['source']} |")
with open("/tmp/flora_tables.md", "w") as f:
    f.write("\n".join(rows) + "\n\n@@\n\n" + "\n".join(nut) + "\n")
