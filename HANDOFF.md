# Předávací prompt pro další model

Zkopíruj celý text níže jako první zprávu novému modelu / agentovi a přilož složku projektu
(nebo ji otevři jako pracovní adresář). Odkaz na návrh: https://claude.ai/artifact/K6WFogVdBQupYunPifEYpi

---

Pokračuješ ve vývoji enginu **Terra**: fotorealistický simulátor reálného světa v Rustu
s path tracingem, fyzikou, procedurálním zvukem a simulací ekosystému. Komunikuj se mnou česky.

## Kontext

- Kompletní návrh enginu je v Claude Doc „Návrh enginu Terra: fotorealistický simulátor světa v Rustu“:
  https://claude.ai/artifact/K6WFogVdBQupYunPifEYpi . Je to závazná specifikace (architektura, rendering,
  kamera jako lidské oko, atmosféra, mraky a počasí, voda, fyzika, destrukce, ekosystém včetně půdy
  a rozkladu, procedurální zvuk, ray-traced audio, výkonové rozpočty, roadmapa F0–F3). Pokud k němu
  nemáš přístup, požádej mě o export.
- Inspirace: tech dema Oliviera St-laurenta (YouTube @olivierstlaurent): ostrov, žabky, kácení palem
  kamenem, oheň, vše bez assetů.
- **Cílový hardware: RTX 3060 12 GB, Intel Core i5, 24 GB DDR4, Windows.** Musí běžet plynule:
  stabilních 60 fps v 1080p (interně 720p + temporální upscaling). Build, který na této sestavě
  spadne pod 60 fps, je chyba.
- Pevné principy: žádné ručně modelované assety, textury ani nahrané zvuky (vše procedurální),
  fyzikální jednotky všude (lux, cd/m², m, kg, s), deterministická simulace s pevným krokem,
  každý systém má real-time a referenční režim.

## Stav projektu (F0 hotová v základu)

Projekt `terra` (jedna crate, moduly odpovídají budoucím crate z návrhu). Přečti si `README.md`.
Repozitář: https://github.com/eda9777cz-gif/terra (větev `main`). Uživatel spouští a aktualizuje engine
launcherem `Terra Launcher.bat` (`launcher/TerraLauncher.ps1`), který stahuje nejnovější commit z `main`.
**Každou hotovou verzi commitni a pushni do `main`**, jinak se k uživateli nedostane.

Hotovo: okno a smyčka (winit 0.30, wgpu 31), pevný krok 120 Hz, procedurální ostrov s hydraulickou
erozí a balvany, FFT oceán (JONSWAP, 256², Stockham na GPU) s příbojem, pěnou, odrazem a lomem, atmosféra Rayleigh/Mie/ozon,
slunce/měsíc/hvězdy z astronomie, den a noc, sky-view LUT, volumetrické mraky, TAA, měření času GPU
(timestamp queries, zobrazeno v titulku) a dynamické rozlišení podle něj, adaptace oka se zornicí,
skotopické vidění, chůze a plavání, 240 procedurálních palem (SDF + mřížka pro trasování, stíny, kolize),
volné kameny se zvednutím, hodem a žabkami (`src/stones.rs`, testy). Zadání pro systém vegetace:
`docs/PROMPT_VEGETACE.md`. Headless render: `cargo run --release -- --shot out.png ...`.
Ověřeno jen na softwarovém Vulkanu (lavapipe), **na RTX 3060 se ještě neměřilo**.

Známá omezení jsou na konci README (oceán není FFT, atmosféra bez LUT, softwarové trasování,
bez objektů, zvuku a interakcí).

## Tvůj úkol – pořadí priorit

### 1. Flóra tropického ostrova – HOTOVÝ ZÁKLAD (prosinec 2026)

Hotovo: rešerše 49 druhů (20 hlavních) se zdroji, formát RON v `data/flora/`, modul `src/eco/`
(načítání, validace, `place_vegetation`, `anatomy.rs` + `shaders/anatomy.wgsl`), náhrada
`gen::place_palms`, výživové hodnoty pro survival, testy, `docs/flora.md`. Zbývá: porovnání s
fotografiemi (dohledat v prohlížeči), vykreslení ostatních forem, růst v čase, půdní model.

**Stav 20. 12. 2026 (odpoledne, po zpětné vazbě uživatele ze 13:41):** hotovo – opravy artefaktů (hash PCG,
paobrazy jen po silném světle, modrá čára u břehu, tečkovaná pěna), listy se zaobleným tvarem a texturou
čepele, reliéf kůry (bump), kolize se stromy/mangrovy/pandány a zpomalení v keřích, plynulé přechody LOD
(dither + TAA), mnohem víc trávy (Stenotaphrum, Lepturus a Fimbristylis i ve vnitrozemí, 18 stébel v trsu),
balvany jako 3D čedičová tělesa s kolizemi (`gen::Boulder`, `traceBoulders` ve scene.wgsl), mikrogeometrie
písku v ray marchi (čeřiny, stopy jako prohlubně), voda (pěna na čele vlny, kaustiky), interakce (tráva se
rozhrnuje, keře kývají, kameny se nakopnou), tělo hráče (předklon hlavy při pohledu dolů), krab duch,
mořští ptáci, převislé palmy, hustší přesličníky, oblázky z čediče/vápence, realistické albedo kůry (18:00).
Uživatel zatím neposlal měření výkonu (konzole `vegetace X ms`) – při další zprávě se zeptat.
**Další kroky:** prostorové materiály dál (parallax occlusion na kamenech/kůře, displacement balvanů
zblízka), realističtější kůže a tvar těla, palmy (víc listů, suché listy), výroba nástrojů, další fauna,
sypké materiály jako částice (DEM) v okolí hráče, ořez podle zakrytí (Hi-Z).

**Stav 20. 12. 2026 večer (19:30–20:10, požadavky uživatele z 19:12, 19:22, 19:27):**
- Světlo: trasované GI terénu (`giIrradiance` ve scene.wgsl: 3–5 kosinových paprsků výškovou mapou, obloha
  z LUT, zakrytí korun ze stínové mapy, TAA zprůměruje), PCSS polostín stínů vegetace (`shadowPcss`), bloom
  pyramida (`shaders/bloom.wgsl`), odlesky optiky (šestiúhelníky clony v post.wgsl).
- Zvuk: `src/audio.rs` (cpal) – příboj synchronní s fází vln (`surf_phase` = waterH), bubliny (Minnaert),
  vítr, listí, nárazy při kácení. `--wav out.wav --cam x,y,z,0,0` vykreslí 20 s offline.
- Příboj: `src/surf.rs` – mělká voda 256² po 10 cm kolem hráče (virtuální trubky, vlákna), pěna, mokrost,
  sediment → eroze/usazení do `sand.rs`; GPU textura RGBA32F (group1 binding 6/7), `waterH` v pásmu
  příboje bere hladinu ze simulace, tenký film se kreslí v `shadeTerrain`. Ladění: `TERRA_NO_SURF=1`,
  `TERRA_SURF_DEBUG=1` (uloží /tmp/surf_debug.png). Inspirace: Olivier St-Laurent („The Most Realistic Game“,
  YouTube) – vše na GPU, písek unášený vlnami, stopy za kameny, krátery, zakalená voda.
- Kácení: `src/felling.rs` – úder kamenem u kmene (LMB), pád jako tuhá tyč, `VegRenderer::set_plant_rotation`.
  Náhled: `TERRA_FELL=1 ... --shot`.
- 21:00–21:50 (zpětná vazba: hlasitost, rozbité listy, „vypalování“, rozbité světlo): hlasitost 20 % (M, -/=),
  min. dynamické rozlišení 55 %, GI 2 paprsky do 160 m, tónová transformace AgX (post.wgsl), prosvícení
  listů (stín testován za listem), paobraz jen po slunci, nepřímé světlo vegetace (viditelnost oblohy
  z `canopyAt`, odraz od terénu), GI balvanů, drn s mezerami a suchými lístky.
- 22:00–23:35: písek jako sypký materiál na GPU (`sandgpu.rs` + `shaders/sand_sim.wgsl`: razítka chodidel/
  kráterů/nor, vlhkost, sesuv podle vlhkosti, vítr, eroze od vody), voda u hráče na GPU (`watergpu.rs` +
  `shaders/water_sim.wgsl`, Stelling & Duinmeijer, převzato z github.com/Zicore/swash – MIT, uveď v kreditech;
  `surf.rs` je teď jen okno + dno). Kůra: 3D trhliny na větvích, textura v lokálních souřadnicích; vítr hýbe
  korunou, ne kmenem. Ladění: `TERRA_SURF_DEBUG=1` (statistiky vody + /tmp/surf_debug.png), `TERRA_NO_SURF=1`.
- **NOVÝ VELKÝ POŽADAVEK (22:33):** stromy jako jeden plynulý celek (ne válce), simulace růstu podle skutečné
  botaniky, kůra procedurálně identická s realitou, realistické listy a jejich počet, vše na GPU. Návrh:
  růst = space colonization / Palubicki 2009 (soutěž pupenů o světlo) + pipe model; geometrie = implicitní
  povrch (součet konvolučních kapslí / SDF kostry) → meshování na GPU (marching cubes / dual contouring)
  s hladkými přechody větví (bez spojů válců); kůra = triplanární/osová parametrizace podél větví s
  růstovými trhlinami (simulace praskání kůry při tloustnutí, Lefebvre & Neyret 2002), listy podle
  fylotaxe a skutečných počtů (např. Terminalia ~10⁴–10⁵ listů). Uživatel také poslal video
  youtube.com/watch?v=xCqJioLuFd8 (voda) – nepodařilo se načíst (limit), pravděpodobně demo Swash.
- 23:48 uživatel: „chci aby projekt vypadal stejně jako ten z GitHubu (Swash), převezmi z něj vše potřebné pro
  modely, materiály a vodu“. Převzato: schéma vody (water_sim.wgsl), CAS doostření (post.wgsl), stíny reliéfu
  písku (shadeTerrain). Swash je three.js/WebGPU s jinou architekturou; jeho kameny jsou skeny Poly Haven
  (CC0) upravené v Blenderu – projekt Terra má pravidlo bez ručně modelovaných assetů, proto NEpřevzaty.
  Stromy ve Swash generuje TreeGen Studio (github.com/samg-coder/ProcThreeTree, MIT) – procedurální růst
  stromů s mapami kůry a listů: prostudovat pro systém růstu stromů. Dál k převzetí: pěna (render/foam
  foamBake.wgsl – pečená krajka s otvory unášená proudem), materiál vody (render/materials/water.wgsl:
  stín čela vlny water_shade, modulace vlnek), materiál písku (materials/sand.wgsl: zakrytí oblohy
  reliéfem bed_enclosure), spray (render/spray), podvodní pohled (render/underwater), sky LUT.
- **21. 12. 00:00–01:30 – HOTOVO (první verze):** simulace růstu (`src/eco/growth.rs`: stínová mřížka,
  Borchert–Honda, tropismy, rytmická patra, sympodie, opad větví, pipe model e = 2,5 + omezení stářím),
  hladký povrch os s límci (`src/eco/treemesh.rs`: Catmull-Rom + paralelní přenos, projekce na smooth-min
  izoplochu s mateřskou osou, okraj límce půlením < 0,1 mm, kořenový náběh a opěrné kořeny), kůra podél os
  (`barkGrowth`: generace trhlin podle obvodu, lenticely, desky/šupiny), listy na GPU (`LeafRec` 32 B,
  `shaders/leaf.wgsl`, tvary Elliptic/Obovate/Ovate/Cordate/Orbicular/Lanceolate/Spatulate/Lobed, fylotaxe,
  počet z LAI; nová pole `leaf.shape/arrangement/lai` v RON). Rešerše: `docs/stromy_rust.md`.
  Další kroky: změřit výkon na RTX 3060 (listy LOD0 až 16 k × 60 vrcholů), kůra – reliéf zblízka
  (parallax/displacement), jemnější letorosty (větvičky pod úrovní metameru), vítr podle tuhosti os,
  přesličník (řidší větévky vypadají zblízka jako pásky), vzhled LOD1 (řídké koruny v 30–90 m).
- 21. 12. 00:20–01:30 (plánovaná úloha, převzato ze Swash, MIT): **pěna** – `foamgpu.rs` + `shaders/foam_bake.wgsl`
  (jen vrstva „lace“: seed/relax disků, raster_lace, histogram→cdf, rank_lace, finish_lace, mipmapy; 1024²,
  dlaždice 6,4 m, upečení ~1,8 s na lavapipe), unášení dvou fází `shaders/foam_drift.wgsl` (perioda 2,4 s,
  relaxace protažení, suché buňky přebírají vzor přitékající vody; výstup drift + proud (u, v, stoupání, hladina)
  toroidně, group1 binding 8/9), ve `scene.wgsl` funkce `foamLook`/`foamShade` (T = mean − spread·G, reliéf,
  vlastní stín, okluze; tabulka odezvy „response“ nahrazena 3bodovou Gauss-Hermite). Mimo okno simulace se
  krajka kreslí s analytickou hustotou příboje a klidným vzorem. **Kaustiky** – `shaders/caustics.wgsl`
  (Caustics.ts: mřížka 384² nad oknem se láme podle slunce a aditivně rasterizuje do R16F 512², jednou za
  vykreslený snímek z `Renderer::render`), `causticGain` v `shadeTerrain` pod vodou + stín pěny nad bodem.
  **Voda** – `waterShade` (stín čela vlny), modulace vlnek podle stoupání hladiny, absorpce + jednonásobný
  rozptyl se zákalem a bublinami, odvrácené čelo ve vlastním stínu. **Písek** – mokré albedo podle Hapkeho
  (`sandMoistAlbedo`), Oren-Nayar s mnohonásobným rozptylem (`sandDiffuse`), `sandEnclosure` (bed_enclosure)
  + barevné mezi-odrazy, odtékající film na písku (`sandFilm`, sand_filmAt), hranice mokrého písku
  bez schodů (`sandMoist` bilineárně s ohnutím souřadnic). TAA: záporná vzdálenost v HDR = pohyblivá pěna → kratší historie (bez vektorů pohybu
  by se krajka rozmazala). **Nepřevzato zatím:** malé bubliny raft/dome a jejich odlesky (foam_micro, glitter),
  roller (převalující se čelo), spray, podvodní pohled (underwater/*), zrna
  písku z pečených map (sand_grains). Naskenované modely (Poly Haven) se nepřebírají – pravidlo bez assetů.
- **21. 12. 05:20–07:30 (plánovaná úloha):** kontrola nočních verzí – build, 25 testů a snímky OK (na cloudu je
  potřeba `apt-get install libasound2-dev mesa-vulkan-drivers`; snímek 640×360 / 6 snímků trvá na 2 jádrech
  ~6–10 min). Hotovo: **jemné letorosty** (`treemesh.rs`: `Twig`, `twig_mesh` – z uzlů mladých článků kostry
  vyrůstají 7–50 cm větvičky podle úhlu větvení a fylotaxe, listy sedí na nich; rozvržení závisí jen na plném
  počtu listů, takže je stejné ve všech LOD; trubice jen v LOD0, +~100 k troj. u velkého stromu);
  **větévky přesličníku drží zdálky šířku ≥ ~0,9 px** (`vs_leaf`, náhrada pokrytí – dřív Casuarina zdálky
  vypadala jako holý suchý strom); **kůra** – síť trhlin jako protažený Voronoi periodický po obvodu
  (`bkVoronoi`: vzdálenost od hranice v metrech přes inverzní transpozici měřítka, plynulé zvlnění noise3 na
  válci, druhá úroveň mělkých trhlin) místo klikatých čárek. Ladicí kamera:
  `TERRA_CAM_TREE=druh[:vzdálenost×výška[:pořadí[:výška cíle]]]` (vybere výhled bez zakrytí jinými korunami).
  Pozn.: test `geometrie_rostlin_rozpocet` má limit 20 s a při souběžném renderu na 2 jádrech občas nestihne.
  Další kroky stromů: kůra Diamond/Plated/Scaly zkontrolovat zblízka (Calophyllum, Casuarina), tmavší a
  sytější listy v protisvětle porovnat s fotkou, vítr podle tuhosti os, LOD1 koruny (30–90 m) řídké.
**Zbývá z požadavků:** lepší textury trávy/písku/kamene, simulaci příboje případně přesunout na GPU
(CPU ~5 ms na 2 jádrech), ležící kmen bez kolize, otisk zářezu na kmeni, rozbíjení kamenů, kreslení
po kamenech (Olivier), realističtější stromy (uživatel stále nespokojen), změřit výkon na RTX 3060.

**Závazná vize uživatele je v `docs/VIZE.md`** – přečti ji. Stav vegetace: stromy a keře se kreslí jako skutečná geometrie z růstu (`src/eco/shape.rs`, `src/veg.rs`,
`docs/flora.md` → Vykreslení vegetace). SDF tvary (`tracePlants`, klávesa V) jsou jen starý ladicí náhled –
uživatel je odmítl jako „plastelínu“. Výkon geometrie na RTX 3060 je třeba změřit (konzole vypisuje
`vegetace X ms (N rostlin, M troj.)`).

Další požadavky uživatele (zapsat do návrhu a postupně realizovat): každé stéblo a list jako geometrie
s LOD a průsvitem listů (PROSPECT), fotorealistické procedurální materiály, realističtější stíny včetně
stínů mraků, procedurální tělo hráče s viditelnými končetinami a kamerou v očích, reakce oka na pohled
do slunce (oslnění, paobrazy, dvoufázová adaptace), systém výživy a kalorií pro hráče, procedurální
fauna a její simulace (návrh `docs/fauna.md`).

#### Původní zadání flóry

Začni tímto úkolem, ještě před čímkoliv jiným. Kompletní zadání je v **`docs/PROMPT_VEGETACE.md`**.
Přečti si ho celé a postupuj podle něj:

1. Rešerše vegetace tropických ostrovů po zónách (30–60 druhů, citované zdroje, odhady označené).
2. Datový formát v RON v `data/flora/` (druhy, zóny, biom, parametry procedurálních forem, **anatomie**).
3. Fotorealistický vzhled zvenku i zevnitř: vnitřní stavba jako objemový procedurální materiál
   (letokruhy a běl/jádro u stromů, cévní svazky u palem, kokos s vlákny, skořápkou a dužinou).
4. Modul `src/eco/` (načítání, validace, `place_vegetation`, `anatomy.rs`), náhrada `gen::place_palms`,
   testy, dokumentace `docs/flora.md`, porovnání renderů s fotografiemi.

Hotovo je, až: `cargo test` projde, ostrov se generuje z dat druhů, palmy se dál vykreslují, ostatní formy
jsou rozmístěné a zalogované s plánem vykreslení, a vše je pushnuté do `main`.

### 2. Brána F0: 60 fps na RTX 3060

1. Požádej uživatele o řádek z konzole s časy průchodů (`GPU … | ocean … | obloha … | scena … | TAA … |
   vystup …`) a optimalizuj nejdražší průchod (na softwarovém rendereru je to scéna, ~80 % času).
2. Zbytek F0 z návrhu: zbývající atmosférické LUT (transmitance, multiple scattering, aerial perspective),
   druhá a třetí kaskáda oceánu + horizontální posun vln, pipeline cache shaderů, rozdělení do workspace
   crate (`terra-core`, `terra-render`, `terra-atmo`, `terra-water`, `terra-gen`, `terra-eco`, `terra-demo`).

### 3. F1: demo Ostrov

Vykreslení všech forem vegetace (SDF podle formy, pak BLAS/TLAS), hybridní path tracer s ray query
(`Features::EXPERIMENTAL_RAY_QUERY`, softwarová BVH jako záloha), ReSTIR DI + radiance cache, růst rostlin
v čase napojený na půdní model a roční období, kolize kamenů mezi sebou a s palmami (`rapier3d`), kácení
palmy kamenem s odhalením anatomie v řezu, štípání dřeva, oheň jako fluidní simulace a zdroj světla,
procedurální zvuk (modální syntéza z FEM, bubliny ve vodě, vítr v listech) a ray-traced šíření zvuku.

## Pravidla práce

- Pracuj po malých krocích: jeden systém nebo jedna crate na úkol, s měřitelným kritériem hotovo
  (benchmark na RTX 3060, srovnávací snímek přes `--shot`, u zvuku spektrogram/ABX).
- Po každé vizuální změně vyrenderuj `--shot` snímky (pláž ve dne, západ slunce, noc, pohled shora)
  a podívej se na ně, než prohlásíš práci za hotovou.
- Drž rozpočty z návrhu (GPU 12,5 ms + rezerva, VRAM 10,5 GB, CPU dle tabulky).
- Když se odchýlíš od návrhu, napiš proč a navrhni úpravu dokumentu.
- Na konci každé session shrň: co je hotové, co se změřilo, co zbývá, a aktualizuj README.
