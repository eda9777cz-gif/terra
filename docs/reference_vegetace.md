# Referenční pozorování vegetace (pro generátor geometrie)

Zdroj: výsledky vyhledávání obrázků v prohlížeči (Bing Images, 20. 12. 2026) pro hlavní druhy.
Fotografie se do projektu nekopírují; zde jsou jen pozorování vlastními slovy a z nich odvozená
pravidla pro generátor (`src/eco/shape.rs`).

## Mandlovník mořský (*Terminalia catappa*)

- Rovný průběžný kmen (monopodium), větve vyrůstají v **patrech (přeslenech) po ~1–1,5 m**,
  téměř vodorovně, mírně vzhůru prohnuté na koncích → architektura Aubréville. Mezi patry jsou
  mezery, kterými je vidět obloha; mladé stromy připomínají pagodu.
- Listy velké (15–30 cm), obvejčité, kožovité a lesklé, nahloučené v **růžicích na koncích větviček**;
  část listů před opadem žlutá až červená.
- Pravidlo: generátor vytváří patra větví s divergencí ~137,5°, každá větev se na konci větví
  (sympodiálně) a nese růžice 8–15 listů; koruna je plochá a vrstevnatá.

## Krásnolist (*Calophyllum inophyllum*)

- Kůra šedá až šedohnědá s **mělkými kosočtverečnými (loďkovitými) brázdami**, místy odlupující
  se plátky s nažloutlou spodní vrstvou, hojné bělavé a zelené **skvrny lišejníků**.
- Kmen krátký, často zkroucený nebo nakloněný, koruna široká a hustá s tmavými lesklými listy.
- Pravidlo pro materiál kůry: Voronoi/brázdy protažené podél kmene (poměr ~3:1), hloubka podle stáří,
  lišejník podle vlhkosti a orientace (návětrná/stinná strana).

## Pandán (*Pandanus tectorius*)

- U báze **hustý kužel 10–30+ opěrných kořenů**, světle šedých až béžových, bradavičnatých, s kořenovými
  čepičkami na konci; kořeny se rozbíhají od kmene šikmo k zemi a jsou mírně prohnuté.
- Kmen s prstenci listových jizev, **větvení vidličnaté (svícnovité)**, na koncích větví **spirální trsy
  dlouhých mečovitých listů** (~1 m), které se obloukem prohýbají dolů; pod trsy visí **suknice suchých
  hnědých listů**.
- Pravidlo: 1–4 úrovně vidličnatého větvení, trs 30–70 listů ve 3 spirálních řadách, list s V průřezem
  (kýl) a prověšením, suché listy jako druhá vrstva pod trsem.

## Scévola (*Scaevola taccada*)

- Keř z mnoha silných dužnatých stonků, na koncích **růžice 15–25 lopatkovitých listů** (10–20 cm),
  sytě **žlutozelených a lesklých** (výrazně světlejší než tmavá zeleň stromů), v paždí bílé „poloviční“ květy.
- Porost tvoří souvislou kupolovitou stěnu na hřbetu pláže.
- Úprava dat: barva listu *Scaevola* je světlejší a žlutější (lineární RGB ~0,17 / 0,34 / 0,04).

## Kokosovník (*Cocos nucifera*) – doplněk ke srovnání v `docs/flora.md`

- Zpeřené listy 4–6 m s ~200 lístky, které visí v dvou řadách z vřetena; koruna 25–35 listů,
  starší listy hnědnou a visí podél kmene, pod korunou trsy ořechů.
- Kmen šedý, prstencovaný, na bázi rozšířený, u pláže prohnutý k moři.

## Obecná pravidla realismu (všechny druhy)

1. Silueta vzniká z větvení, ne z obalového tvaru: viditelné mezery v koruně, jednotlivé větve.
2. Listy jsou jednotlivé polygony se správnou velikostí, tvarem a uspořádáním (fylotaxe, růžice, trsy).
3. Barva listí se mění uvnitř koruny (mladé světlé listy na povrchu, starší tmavší, žloutnoucí, suché).
4. Světlo prosvítá listy (zezadu zelenožluté), lesk vosku vytváří odlesky oblohy.
5. Kůra má mikrogeometrii a druhově specifický vzor (brázdy, šupiny, prstence), lišejníky a mechy.
