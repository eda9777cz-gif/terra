# Stromy z růstu: rešerše a návrh (prosinec 2026)

Požadavek uživatele (20. 12. 22:33): strom (kmen) jako **jeden plynulý celek** bez viditelných válců,
tvar ze **simulace růstu** podle skutečné botaniky, **procedurální kůra** jako v realitě, **realistické
listy a jejich počet**, vše na GPU. Tento dokument shrnuje zdroje, z nich odvozené modely a jejich
implementaci v enginu (`src/eco/growth.rs`, `src/eco/treemesh.rs`, `src/shaders/leaf.wgsl`,
`barkGrowth` ve `src/shaders/veg.wgsl`).

## 1. Jak stromy rostou (botanika → model)

| Jev ve skutečnosti | Zdroj | Model v enginu |
| --- | --- | --- |
| Strom je soustava **metamerů** (internodium + list + úžlabní pupen); roste jen vrcholovými a postranními pupeny, každý rok (u tropů po přírůstcích – flush). | Hallé, Oldeman & Tomlinson 1978; Barthélémy & Caraglio 2007 | `growth.rs`: segment = internodium, `Bud` = pupen, jeden průchod = jeden přírůstek |
| Pupeny **soutěží o světlo**; zastíněné pupeny spí nebo odumírají, osvětlené rostou. | Palubicki et al. 2009 | stínová mřížka (shadow propagation): každý olistěný uzel vrhá stín `a·b^-q` do jehlanu buněk pod sebou; expozice Q = max(C − s + a, 0) |
| Rostlina rozděluje **zdroje** (auxin, cukry) od báze k pupenům; hlavní osa dostává přednost (apikální kontrola). | Borchert & Honda 1984 | v = α·Q u báze, v každém uzlu dělení λ·Q_hlavní : (1−λ)·Q_postranní; λ kmene a větví podle architektury |
| Letorost se stáčí ke světlu (**fototropismus**), kmen roste vzhůru (**gravitropismus**), větve mnoha tropických stromů vodorovně (**plagiotropie**). | Hallé et al. 1978; Palubicki 2009 | směr = dosavadní + ξ·směr nejmenšího stínu + η·tropismus |
| Zastíněné spodní větve **usychají a opadávají** (samočištění) → holý kmen pod korunou. | Palubicki 2009 (shedding) | větev s Q / počet metamerů pod prahem odpadne i s podstromem |
| Postavení listů a pupenů – **fylotaxe** (střídavá 137,5°, vstřícná křižmostojná, přeslenitá, nahloučená na koncích). | Jean 1994; popisy druhů (POWO, PIER, NParks) | `LeafArrangement` v datech druhu; pupeny i listy podle ní |
| **Architektonické modely** tropických stromů (Aubréville – patra „pagoda“, Massart, Roux, Rauh, Attims, Troll, Leeuwenberg, Champagnat). | Hallé, Oldeman & Tomlinson 1978 | `Params::from_species`: rytmický růst (patra), sympodiální moduly, plagiotropie, λ, obal koruny |
| Tloušťka větví – **pipe model / da Vinciho pravidlo**: průřez rodiče ≈ součet průřezů dětí (exponent 2–3). | Shinozaki et al. 1964; Eloy 2011 | r^2,5 = Σ r_i^2,5, škálováno na průměr kmene druhu; mladé osy omezeny stářím (letorost ~4 mm, +~6 mm/rok) |
| Kostra z kolonizace prostoru (body přitažlivosti v obalu koruny). | Runions, Lane & Prusinkiewicz 2007 | dřívější model (nahrazen), obal koruny zůstal jako „prostor“ dostupný pupenům (sousední porost) |
| Inverzní procedurální modelování – parametry růstu z cílového tvaru. | Stava et al. 2014 | parametry odvozené z dat druhu (výška, koruna, architektura) – výsledek ověřen náhledy `target/growth/*.png` |

## 2. Geometrie bez švů

Problém dřívější verze: každý segment byl samostatný válec → viditelné články a „nasazené“ větve.

- **Osy jako spojité trubice.** Kostra se rozloží na osy (kmen, větve 1., 2., … řádu; pokračování nese
  terminální pupen). Každá osa je jedna trubice po Catmull-Rom spline s rámcem **paralelního přenosu**
  (bez kroucení), vzorkovaná podle poloměru (hustěji u kořenového náběhu a u límců).
- **Spoje větví (límce).** Vrcholy začátku postranní osy se promítají podél radiálního paprsku na
  izoplochu **hladkého sjednocení** (polynomiální smooth-min, Quilez) vlastního povrchu a povrchu mateřské
  osy. Vzniká límec (branch collar), který tečně přechází do mateřské kůry, jako u skutečných stromů
  (Shigo 1985 – límec vzniká překrytím pletiv kmene a větve; Bloomenthal 1985 – hladké spoje).
  Část trubice „pod kůrou“ se složí do okraje límce, přesný okraj se dohledá půlením (chyba < 0,1 mm),
  mateřská osa svůj povrch nemění → plochy se nepřekrývají (žádný z-fighting) a normály splývají.
- **Kmen:** kořenový náběh a opěrné kořeny (laloky, silnější u *Terminalia, Barringtonia, Pisonia,
  Calophyllum, Hernandia*), nepravidelný průřez (2., 3. a 5. harmonická pomalu se měnící podél osy).
- **LOD:** LOD0 všechny osy, LOD1 osy ≥ 2 cm, LOD2 ≥ 5 cm; počet stran podle poloměru (3–28).
- **Proč ne marching cubes:** meshování implicitního povrchu celé koruny při rozlišení potřebném pro
  větvičky (~1 cm) dává 10⁵–10⁶ trojúhelníků na strom a ztrácí parametrizaci kůry; projekce na
  implicitní plochu jen v místě spoje dává stejný hladký výsledek s parametrizací podél os.

## 3. Kůra

Lefebvre & Neyret 2002 („Synthesizing Bark“, Eurographics Rendering Workshop): vzor kůry vzniká
**praskáním mrtvé vnější kůry při tloustnutí** – obvod roste, kůra se natahuje a po překročení pevnosti
praská; desky se rozestupují a dělí, nové trhliny vznikají mezi staršími. Starší trhliny jsou širší a
hlubší. Mladé větvičky jsou hladké, s **lenticelami** (průduchy pro výměnu plynů), které se tloustnutím
protahují po obvodu.

Implementace (`barkGrowth` ve `veg.wgsl`): každý vrchol nese souřadnice kůry **podél vlastní osy**
(úhel 0..1, délka podél osy, poloměr). Generace trhlin k vzniká při obvodu C_k = N_k·w0
(N_k = 3·2^k, w0 = šířka desky druhu `appearance.bark.scale_m`); otevření trhliny = 1 − C_k/C.
Počet trhlin po obvodu je celé číslo → vzor je periodický (bez švu). Hranice desek bloudí podél osy
(spojování a větvení trhlin), u druhů s deskami a šupinami (*Rhizophora, Coccoloba, Casuarina*) přibývají
příčné trhliny. Hladké kůry (*Hibiscus tiliaceus, Pisonia, Barringtonia*) mají jen mramorování a lenticely.
Dno trhlin je tmavé s načervenalým lýkem, hřbety desek nesou lišejník; reliéf normálou z gradientu
výšky (Mikkelsen 2020). V límcích větví vzor trhlin slábne (přechod do mateřské kůry).

## 4. Listy: tvar a počet

Počet listů dospělého stromu = **LAI × průmět koruny / plocha listu** (plocha čepele ≈ 0,65·délka·šířka).
LAI (m² listů na m² průmětu koruny) volných tropických stromů ~3–5 (Asner, Scurlock & Hicke 2003,
globální syntéza měření LAI; tropický stálezelený les průměr ~4,8). Hodnoty v `data/flora/species/*.ron`
(`leaf.lai`, označeny jako odhad).

| Druh | List (zdroj: popisy druhu) | Tvar / postavení | Odhad počtu listů (log enginu) |
| --- | --- | --- | --- |
| *Terminalia catappa* | 15–30 × 8–15 cm, obvejčitý, nahloučený na koncích větví | Obovate / Clustered | ~40 000 |
| *Calophyllum inophyllum* | 10–20 × 6–10 cm, eliptický, lesklý, vstřícný | Elliptic / Opposite | ~74 000 |
| *Hibiscus tiliaceus* | 8–20 cm, srdčitý, střídavý, dlouhý řapík | Cordate / Alternate | ~13 000 |
| *Thespesia populnea* | 7–15 cm, srdčitý, zašpičatělý | Cordate / Alternate | – |
| *Barringtonia asiatica* | 20–40 cm, obvejčitý, nahloučený | Obovate / Clustered | ~19 000 |
| *Artocarpus altilis* | 30–60 cm, hluboce laločnatý | Lobed / Clustered | ~2 900 |
| *Casuarina equisetifolia* | šupinovité listy; fotosyntetizují zelené článkované větévky 10–25 cm × ~1 mm | větévky v přeslenech | ~1,2 milionu větévek |
| *Scaevola taccada* | 10–22 cm, lopatkovitý, dužnatý, v růžicích | Spatulate / Clustered | ~3 500 |

GPU kreslí každý list zvlášť (vertex pulling, `LeafRec` 32 B): obrys čepele podle tvaru (eliptický,
obvejčitý, vejčitý, srdčitý s laloky za úponem řapíku, okrouhlý, kopinatý, lopatkovitý, laločnatý),
řapík, prohnutí podél žebra a prověšení. Strop na prototyp 16 000 listů (Casuarina 20 000 větévek);
nad stropem se listy úměrně zvětší, aby zůstala **skutečná listová plocha** (a tedy hustota, barva a
stín koruny). Nižší LOD kreslí 14 % / 3,5 % listů se stejnou plochou.

## 5. Výkon (cíl RTX 3060, 60 fps v 1080p)

- Simulace růstu a geometrie: CPU při startu (~0,1–1,5 s na prototyp, 2 varianty na druh), výsledek
  v GPU bufferech; listy se generují ve vertex shaderu z popisu (32 B na list místo ~1 kB geometrie).
- Instancování: prototyp × varianta × LOD, jedna draw call na kombinaci; plynulé prolnutí LOD (dither).
- Kůra stromu LOD0 ~50–190 tis. trojúhelníků, LOD1 ~5–30 tis., LOD2 ~0,5–5 tis.; listy LOD0 až
  16 000 × 20 trojúhelníků. **Na RTX 3060 je třeba změřit** (konzole `vegetace X ms`); při překročení
  rozpočtu dynamicky klesá `lod_scale` (vzdálenosti LOD).

## Zdroje

- Palubicki W., Horel K., Longay S., Runions A., Lane B., Měch R., Prusinkiewicz P. (2009): Self-organizing
  tree models for image synthesis. ACM Trans. Graph. 28(3), SIGGRAPH 2009.
  https://www.algorithmicbotany.org/papers/selforg.sig2009.html
- Runions A., Lane B., Prusinkiewicz P. (2007): Modeling trees with a space colonization algorithm.
  Eurographics Workshop on Natural Phenomena.
- Borchert R., Honda H. (1984): Control of development in the bifurcating branch system of *Tabebuia rosea*:
  a computer simulation. Botanical Gazette 145(2).
- Shinozaki K., Yoda K., Hozumi K., Kira T. (1964): A quantitative analysis of plant form – the pipe model
  theory. Japanese Journal of Ecology 14.
- Eloy C. (2011): Leonardo's rule, self-similarity, and wind-induced stresses in trees. Phys. Rev. Lett. 107.
- Hallé F., Oldeman R. A. A., Tomlinson P. B. (1978): Tropical Trees and Forests: An Architectural Analysis.
  Springer.
- Barthélémy D., Caraglio Y. (2007): Plant architecture: a dynamic, multilevel and comprehensive approach.
  Annals of Botany 99.
- Lefebvre S., Neyret F. (2002): Synthesizing Bark. Eurographics Workshop on Rendering.
  https://diglib.eg.org/handle/10.2312/EGWR.EGWR02.105-116
- Stava O., Pirk S., Kratt J., Chen B., Měch R., Deussen O., Beneš B. (2014): Inverse procedural modelling of
  trees. Computer Graphics Forum 33(6).
- Shigo A. L. (1985): How tree branches are attached to trunks. Canadian Journal of Botany 63.
- Bloomenthal J. (1985): Modeling the mighty maple. SIGGRAPH '85.
- Asner G. P., Scurlock J. M. O., Hicke J. A. (2003): Global synthesis of leaf area index observations.
  Global Ecology and Biogeography 12.
- Popisy druhů: UF/IFAS *Terminalia catappa* (https://edis.ifas.ufl.edu/pdffiles/ST/ST62600.pdf),
  NParks Flora & Fauna Web (https://www.nparks.gov.sg/florafaunaweb), další v `docs/reference_vegetace.md`.
