# Vize projektu Terra (požadavky uživatele, prosinec 2026)

Cíl: **maximálně realistická simulace přežití na tropickém ostrově**, k nerozeznání od reálných fotografií.
Hráč se má cítit, jako by žil ve skutečném světě. Tento dokument shrnuje požadavky uživatele;
technické řešení je v návrhu enginu (Claude Doc) a v `HANDOFF.md`. Každý nový systém se k nim vztahuje.

## Vizuál, světlo, stíny, počasí

- Celkový vzhled prostředí k nerozeznání od fotografie. Při každé vizuální změně porovnat render
  s referenčními fotografiemi (dohledat v prohlížeči) a zapsat rozdíly.
- Vegetace: **každé stéblo trávy, každý list na větvi**, viditelné větvičky, větve, kmen, textura kůry,
  podrost. Žádné „plastelínové“ tvary: rostliny jsou skutečná geometrie vygenerovaná z růstu
  (architektura druhu, kolonizace prostoru), s LOD, který zachová siluetu.
- Světlo prosvítá listy, stébly a všemi průsvitnými materiály (difuzní propustnost tenkých listů,
  PROSPECT, podpovrchový rozptyl).
- Realistické stíny včetně měkkého polostínu podle úhlového průměru Slunce a **stínů od mraků**.
- Všechny textury a materiály fotorealistické, ale procedurální (žádné nahrané textury).

## Hráč a oči

- Fotorealistický procedurální model těla, viditelné končetiny v pohledu z první osoby.
- Kamera v místě očí postavy (výška očí podle postavy, pohyb hlavy, přikrčení, IK rukou).
- Oči reagují na pohled do slunce (oslnění, paobrazy), na změny světla a adaptují se (dvoufázová
  adaptace do tmy, zornice).
- Ovládání: přikrčení (C / Ctrl) – hotovo v základní podobě.

## Materiály a fyzika

- **Sypké materiály** (písek, štěrk, korálová drť a další): zblízka viditelné každé zrno, fyzikálně
  reagují na kroky, dopady a nástroje (stopy, sesuvy, odhrnutí, vlhký vs. suchý písek).
  Návrh: víceúrovňová reprezentace – výšková pole s fyzikou sesuvu (úhel vnitřního tření) na velké
  škále, lokální částicová simulace (DEM / MPM) v okolí hráče a dopadů, zrna jako procedurální
  instance podle granulometrie (zrnitostní křivka, tvar, mineralogie) jen v blízkém okolí kamery.
- **Stejné nároky na všechny materiály** v enginu i budoucí: fyzikální vlastnosti (hustota, pružnost,
  pevnost, tření, vlhkost, tepelné vlastnosti), reakce na síly a prostředí, správný vzhled zblízka.
- Destrukce a vnitřní stavba (anatomie rostlin z `src/eco/anatomy.rs` je první příklad).

## Přežití a výroba nástrojů

- Realistické přežívání: hlad, žízeň, elektrolyty, energie, teplota těla, únava, otravy
  (výživová data rostlin jsou v `data/flora/`, viz `docs/flora.md`).
- **Výroba nástrojů stejně složitě jako ve skutečnosti**: žádné recepty „2× klacek + kámen“.
  Nástroj vzniká fyzikálními operacemi s materiálem: štípání kamene (lom podle pevnosti a
  křehkosti), broušení, opracování dřeva, kroucení vláken na provaz (kokosové vlákno, lýko ibišku),
  vázání, rozdělávání ohně třením. Kvalita výsledku závisí na materiálu a provedení.
- Fauna generovaná procedurálně stejně jako rostliny (data o druhu → tvar, anatomie, metabolismus,
  chování) a simulovaná v ekosystému.

## Výkon

Vše musí běžet na RTX 3060 12 GB v 1080p (interně 720p + temporální upscaling) při 60 fps.
Detail (jednotlivá zrna, listy, stébla) se proto generuje jen v blízkém okolí kamery a hráče,
dál ho nahrazuje statisticky stejná náhrada. Naměřeno uživatelem (prosinec 2026, F0): jasno
6,4–6,7 ms GPU, bouřka 10,7–14,2 ms (při interním rozlišení 47–67 %).
