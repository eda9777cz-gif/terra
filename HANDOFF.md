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

## Tvůj úkol: dokončit F0 a projít branou, pak F1

Brána F0: ostrov v 1080p na stabilních 60 fps na RTX 3060. Postup:

1. Spusť projekt a změř výkon na cílovém HW (požádej mě o „GPU … ms“ z titulku okna, pokud nemůžeš
   spustit sám). Časy jednotlivých průchodů se vypisují do konzole každé 3 s; podle nich optimalizuj
   nejdražší průchod (na softwarovém rendereru je to scéna, ~75 % času).
2. Dodělej zbytek F0 podle návrhu:
   - Oceán: druhá a třetí kaskáda, horizontální posun (choppy waves), pěna z Jacobiánu.
   - Zbývající atmosférické LUT (Hillaire 2020: transmitance, multiple scattering, aerial perspective;
     sky-view už je hotová).
   - Pipeline cache shaderů.
   - Rozdělení do workspace crate (`terra-core`, `terra-render`, `terra-atmo`, `terra-water`,
     `terra-gen`, `terra-demo` …) podle sekce Architektura.
3. Pak F1 (demo Ostrov): hybridní path tracer s ray query (`wgpu` `Features::EXPERIMENTAL_RAY_QUERY`,
   se softwarovou BVH jako zálohou), ReSTIR DI + radiance cache pro GI, růstový model palem
   (palmy už se vykreslují jako SDF v `scene.wgsl`, převést je na geometrii v BLAS/TLAS), keře, tuhá tělesa (`rapier3d` jako start), kácení palmy a štípání dřeva, oheň (fluidní simulace jako zdroj světla), modální
   syntéza zvuku z FEM analýzy objektů + HRTF, pak ray-traced šíření zvuku.

## Pravidla práce

- Pracuj po malých krocích: jeden systém nebo jedna crate na úkol, s měřitelným kritériem hotovo
  (benchmark na RTX 3060, srovnávací snímek přes `--shot`, u zvuku spektrogram/ABX).
- Po každé vizuální změně vyrenderuj `--shot` snímky (pláž ve dne, západ slunce, noc, pohled shora)
  a podívej se na ně, než prohlásíš práci za hotovou.
- Drž rozpočty z návrhu (GPU 12,5 ms + rezerva, VRAM 10,5 GB, CPU dle tabulky).
- Když se odchýlíš od návrhu, napiš proč a navrhni úpravu dokumentu.
- Na konci každé session shrň: co je hotové, co se změřilo, co zbývá, a aktualizuj README.
