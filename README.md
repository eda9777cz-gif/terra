# Terra engine – fáze F0 (základ)

Fotorealistický simulátor světa v Rustu. Tato verze je **základ enginu (F0)** podle návrhu
„Návrh enginu Terra“ (Claude Doc). Hratelný prototyp: procedurální tropický ostrov obklopený mořem.

## Launcher (doporučeno)

Dvojklik na **`Terra Launcher.bat`** otevře okno launcheru:

- **Spustit**: přeloží a spustí engine (`cargo run --release`, průběh buildu je v konzoli).
- **Aktualizovat**: stáhne nejnovější verzi z GitHubu (`eda9777cz-gif/terra`, větev `main`)
  a přepíše soubory projektu. Složka `target` (cache buildu) zůstane, takže další build je rychlý.
- **Otevřít složku**: otevře složku projektu.

Launcher ukazuje nainstalovanou verzi a nejnovější verzi na GitHubu. Potřebuje jen Windows PowerShell
(součást Windows) a pro spuštění enginu Rust z https://rustup.rs.

## Spuštění bez launcheru (Windows, RTX 3060)

1. Nainstaluj Rust: https://rustup.rs (stačí výchozí volby, toolchain MSVC).
2. V této složce spusť:
   ```
   cargo run --release
   ```
   První build trvá několik minut, generování ostrova při startu ~1–2 s.

### Ovládání

| Klávesa | Akce |
| --- | --- |
| WASD, myš | pohyb, rozhlížení |
| Shift | běh (chůze ~1,5 m/s, běh ~5,5 m/s) |
| Mezerník | skok / plavání nahoru |
| C nebo Ctrl | přikrčení (na zemi), dolů (plavání, let) |
| E | zvednout kámen, na který míříš |
| levé tlačítko | držet = nabít sílu, pustit = hodit (plochý rychlý hod = žabky); s kamenem u kmene (do 1,5 m) = úder – kácení stromu (desítky úderů podle tloušťky) |
| F | volný let (ladění) |
| T | zrychlený čas (den za ~48 s) |
| 1 až 4 | počasí: jasno, polojasno, zataženo, bouřka |
| [ a ] | maximální interní rozlišení (výchozí 67 % + TAA) |
| R | zapnout/vypnout dynamické rozlišení (výchozí zapnuto) |
| Esc | uvolnit myš (klik ji zase zachytí) |
| M, - a = | ztlumit zvuk, hlasitost dolů / nahoru (výchozí 20 %) |
| G | zapnout/vypnout vegetaci (stromy, keře – pro srovnání výkonu) |
| V | ladicí náhled rozmístění stromů a keřů (hrubé SDF tvary, ne finální vzhled) |
| F11 | přepnout okno přes celou obrazovku / okno (výchozí: celá obrazovka bez rámečku) |

V titulku okna je FPS, čas snímku, **skutečný čas GPU** (timestamp queries), denní doba, počasí a interní rozlišení.
Každé 3 s se do konzole vypíšou časy jednotlivých průchodů GPU (oceán, obloha, scéna, TAA, výstup).
Dynamické rozlišení snižuje interní rozlišení, když GPU snímek přesáhne 15 ms, a zvyšuje ho pod 11,5 ms.

### Snímek bez okna (testy, CI)

```
cargo run --release -- --shot out.png --w 1280 --h 720 --tod 16.8 --weather 1 --frames 24
cargo run --release -- --shot top.png --cam -260,25,-120,2.2,-0.12 --tod 15
```
`--cam x,y,z,yaw,pitch` (yaw 0 = pohled na -Z), `--seed N` mění ostrov.
Na Linuxu bez GPU funguje přes softwarový Vulkan (mesa lavapipe): `WGPU_BACKEND=vulkan`.

## Co F0 obsahuje

- **Herní smyčka** s pevným krokem simulace 120 Hz a oddělenou smyčkou vykreslování.
- **Generování terénu** (`src/gen.rs`): ostrovní maska + fBm, **hydraulická eroze kapkami**
  (220 000 kapek), převzorkování na 2048² (0,5 m/texel), balvany v příbojové zóně s maskou materiálu.
- **Atmosféra** (`src/atmo.rs`, `scene.wgsl`): sky-view LUT 256×128 přepočítaná 1× za snímek (průchod `fs_sky`), Rayleigh + Mie + ozon, slunce a měsíc z astronomického
  modelu (zeměpisná šířka 14°, den v roce, fáze měsíce), hvězdy, airglow. Fyzikální jednotky:
  osvětlení v luxech, jas v cd/m².
- **Den a noc**: 1 herní den = 48 minut (T zrychlí).
- **Volumetrické mraky**: ray march vrstvy 1,4–3,2 km, dvojitá Henyey-Greenstein, powder efekt,
  stíny mraků na terénu.
- **FFT oceán** (`src/ocean.rs`, `ocean.wgsl`): spektrum JONSWAP s kosinovým rozptylem směru podle
  rychlosti a směru větru, inverzní FFT 256² na GPU (Stockham radix-2), dlaždice 220 m ve dvou oktávách, příboj a náběh na pláž, pěna, odraz (trasovaný
  terén + obloha + mraky) a lom s absorpcí a rozptylem vody (Beer-Lambert), kaustiky na dně,
  pohled pod hladinou.
- **Terén**: měkké stíny ze slunce (trasování výškového pole), AO z výškové mapy, mokrý tmavý a lesklý
  písek u vody (GGX), vlnky v písku, skála s lišejníkem, tráva ve vnitrozemí.
- **Měření GPU a dynamické rozlišení**: timestamp queries po průchodech, sky-view LUT se přepočítává každý 8. snímek, řízení interního rozlišení podle času GPU.
- **TAA** s Haltonovým jitterem a reprojekcí (antialiasing + odšumění mraků).
- **Oko**: nervová adaptace (rychlá na světlo, pomalá fáze čípků a tyčinek do tmy), zornice (Moon-Spencer)
  s časovou odezvou svěrače, vybělení fotopigmentu čípků podle Rushtona a Henryho – lokální mapa sítnice
  dává paobrazy s doplňkovými barvami po pohledu do slunce, závojové oslnění od slunce (Stiles-Holladay)
  s ohledem na zakrytí a koróna, přivření víček při oslnění, mezopické/skotopické vidění (Purkyňův posun).
- **Systém rostlin (`src/eco/`, data `data/flora/`)**: 49 druhů tropického ostrova ze zdrojů (RON, odhady
  označené `odhad: true`), 8 zón od moře do vnitrozemí, rozmístění podle terénu, vzdálenosti od pobřeží,
  expozice vůči pasátu, solné spršky, slanosti, vlhkosti, živin a stínu (~1 800 instancí + hustotní pole
  trav, plazivek a mořských trav), výživové hodnoty jedlých částí pro survival a vnitřní stavba (anatomie)
  kmenů a plodů jako objemový materiál (CPU + `shaders/anatomy.wgsl`). Popis: `docs/flora.md`.
- **Palmy (náběh F1)**: kokosové palmy z dat druhu *Cocos nucifera* (dříve `gen::place_palms`, ten zůstal jako záloha), SDF kmen se zakřivením
  a prstenci, 10 listů s prověšením a prosvícením, kokosy; trasování přes mřížku 32×32 buněk (2D DDA),
  stíny palem na terénu i na sobě navzájem, kolize hráče s kmeny.
- **Kameny a žabky (náběh F1)**: 32 volných kamenů na pláži (`src/stones.rs`): zvednutí, hod s nabitím
  (síla z energie paže a hmotnosti), odpor vzduchu, kutálení a tření o písek, vztlak a odpor ve vodě,
  žabky podle úhlu dráhy, rychlosti a rotace (Clanet et al. 2004); vykreslení jako SDF se stíny; testy.
- **Pěna a materiál vody (podle Swash)**: pěna je pole tloušťky T = střední(D) − rozptyl(D)·G, kde D je hustota
  pěny ze simulace a G pečená krajka (síť otvorů 5–38 cm z poskládaných „bublin“, gaussovské pořadí, mipmapy);
  vzor unáší proud ve dvou fázích, které se střídavě nulují (2,4 s), takže se krajka pohybuje s vodou a netrhá
  se do nití. Kopečky pěny mají reliéf, vlastní stín a měkký teplý přechod do stínu. Kaustiky se počítají
  promítnutím simulované hladiny (+ drobné vlnky) na dno se zachováním energie; čelo vlny vrhá stín na vodu
  před sebou a jeho odvrácená strana je ve vlastním modrém stínu.
- **Písek** (`src/sand.rs`): stopy bosých chodidel z krokového cyklu (hloubka podle vlhkosti a zatížení,
  val z vytlačeného písku, sesuv podle úhlu vnitřního tření 33° / vlhký písek strmější), smývání v příboji,
  zblízka jednotlivá zrna (křemen, korál, tmavé minerály, foraminifery), úlomky lastur a třpyt krystalů.
- **Fauna (první vlna, `src/fauna.rs`, data `data/fauna/`)**: krab duch rohooký (*Ocypode ceratophthalma*) –
  nory na horní pláži, noční aktivita, toulání, vlhčení žaber v příboji, útěk bokem do nory před hráčem
  (max. 2,1 m/s podle Burrows & Hoyle 1973), procedurální tělo s krokovým cyklem (trojnožka, při sprintu
  1.–2. pár nohou).
- **Mořští ptáci** (`data/fauna/birds/`): rybák bílý (průsvitná bílá křídla) a nody hnědý kroužící nad pobřežím,
  máchání a plachtění, náklon do zatáčky, v noci odpočívají.
- **Balvany**: 3D čedičová tělesa (lomové plochy, pukliny, póry jako geometrie), kolize hráče a kamenů.
- **Hráč**: chůze po terénu (realistické rychlosti), přikrčení, brodění, plavání se vztlakem, volný let.
  Procedurální tělo v pohledu z první osoby (`src/body.rs`, antropometrie Drillis-Contini, IK nohou na
  terén, ruce v protifázi, pravá ruka drží kámen), kamera v očích s pohupováním hlavy. Zatím hrubé
  tvary z válců – fotorealistická kůže a svaly jsou další krok. Náhled: `--shot x.png --body --cam x,0,z,yaw,pitch`.

## Struktura

```
src/
  main.rs      okno (winit 0.30), smyčka, vstup, headless režim --shot
  ocean.rs     FFT oceán: spektrum JONSWAP (CPU) + inverzní FFT 256² na GPU
  render.rs    wgpu 31: průchody scéna -> TAA -> adaptace oka (compute) -> výstup oka
  world.rs     sdílený stav světa: terén, vegetace, obloha, počasí (presety, plynulé přechody)
  eco/         systém rostlin: species.rs (datový model), mod.rs (načtení, validace),
               placement.rs (pole stanoviště, rozmístění), anatomy.rs (vnitřní stavba), tests.rs
  gen.rs       procedurální ostrov, eroze, balvany
  atmo.rs      slunce, měsíc, transmitance, ambient z oblohy (CPU)
  player.rs    controller hráče
  math.rs      šum, smoothstep
  shaders/
    common.wgsl  sdílená uniform struktura G + fullscreen trojúhelník
    scene.wgsl   trasování terénu, vody, atmosféry, mraků; stínování
    ocean.wgsl   vývoj spektra a Stockham FFT (compute)
    taa.wgsl     časová akumulace
    eye.wgsl     adaptace oka (compute)
    post.wgsl    glare, skotopické vidění, expozice, ACES
    anatomy.wgsl objemový materiál řezů kmenem a plodem (zatím nepřipojený, F1 kácení)
data/flora/    druhy (species/*.ron), zóny, formy, biom
tools/         gen_flora.py – autorský generátor dat flóry (zdroj pravdy jsou RON soubory)
```

## Známá omezení F0 (rozdíly proti návrhu)

- Oceán má jednu FFT kaskádu (dlaždice 220 m vzorkovaná ve dvou měřítkách), ne tři; bez horizontálního posunu (choppy waves).
- Atmosféra má jen sky-view LUT; transmitance, multiple-scattering a aerial-perspective LUT
  (Hillaire 2020) chybí. Mnohonásobný rozptyl je konstantní kompenzace (×2).
- Trasování je softwarové (výškové pole ve fragment shaderu). Hardwarový ray tracing (ray query),
  objekty, palmy, ReSTIR a radiance cache patří do F1.
- Pomalá (pigmentová) fáze adaptace do tmy je zkrácená na sekundy.
- Glare je jednoduchý kruhový kernel, ne FFT model Ritschel 2009.
- Fyzika hráče nebere v úvahu vlny (hladina = 0 m) ani balvany jako samostatná tělesa.
- Stromy, keře a mangrovy vyrůstají ze simulace soutěže pupenů o světlo (Palubicki 2009, `src/eco/growth.rs`),
  kmen a větve jsou jeden hladký povrch s límci větví (`src/eco/treemesh.rs`), kůra s trhlinami podle
  tloustnutí a listy podle druhu a skutečné listové plochy kreslí GPU (`docs/stromy_rust.md`).
  Náhledy kostry a povrchu bez GPU: `cargo test --release rust_stromu_nahled -- --ignored`,
  `DRUH=terminalia cargo test --release nahled_povrchu -- --ignored` (obrázky v `target/growth/`). Trávy se kreslí jako jednotlivá stébla v trsech kolem kamery (do ~100 m), plazivky zatím jen barvou půdy.
- Vlhkost a živiny pro rozmístění rostlin jsou dočasná pole odvozená z terénu (do půdního modelu).
- Palmy zatím nerostou a nejde je kácet (ve vodě se odrážejí, kameny zatím ne); bez zvuku a kácení – F1. Kameny se zatím nesrážejí mezi sebou ani s palmami.
- Výkon na RTX 3060 zatím nebyl změřen (vyvíjeno a ověřeno jen na softwarovém rendereru).


## Poděkování

Z projektu [Swash](https://github.com/Zicore/swash) (Zicore, licence MIT, text v `third_party/SWASH_LICENSE.txt`) vychází:
schéma simulace mělké vody (`src/shaders/water_sim.wgsl`), pečená krajka pěny a její unášení proudem
(`src/shaders/foam_bake.wgsl`, `src/foamgpu.rs`, `src/shaders/foam_drift.wgsl`, funkce `foam*` ve `scene.wgsl`),
kaustiky promítnutím hladiny na dno (`src/shaders/caustics.wgsl`), vlastní stín čela vlny, modulace vlnek,
absorpce a rozptyl ve vodě (`shadeWater`), materiál písku (mokré albedo podle Hapkeho, difuze zrnitého povrchu,
zakrytí oblohy reliéfem, barevné mezi-odrazy), doostření CAS a stíny drobného reliéfu písku.
