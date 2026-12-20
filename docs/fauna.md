# Fauna: procedurální živočichové a jejich simulace (návrh)

Stav (20. 12. 2026): **první druh implementován** – krab duch rohooký (`data/fauna/species/ocypode_ceratophthalma.ron`,
`src/fauna.rs`): data se zdroji, populace v buňkách kolem hráče, chování (nora, noc, příboj, útěk), procedurální
tělo a krokový cyklus. Zbytek dokumentu je návrh. Fauna se staví stejně jako flóra: data o druhu (RON se zdroji,
odhady označené `odhad: true`) → procedurální tělo → anatomie (vnitřní stavba pro zpracování úlovku)
→ metabolismus a výživa → pohyb → chování → populace v ekosystému. Žádné ručně modelované assety,
animace ani nahrané zvuky. Vize projektu: `docs/VIZE.md`.

## 1. Druhy tropického ostrova (výchozí seznam k rešerši)

| skupina | druhy (k ověření ve zdrojích) | proč jsou důležité |
| --- | --- | --- |
| krabi a raci poustevníci | krab palmový (*Birgus latro*), krab duch (*Ocypode* spp.), rak poustevník (*Coenobita* spp.) | typičtí obyvatelé pláže a kokosových hájů, potrava, krab palmový otevírá kokosy |
| mořští ptáci | nody hnědý (*Anous stolidus*), rybák bílý (*Gygis alba*), fregatka (*Fregata minor*), terej červenonohý (*Sula sula*) | hnízdí na *Pisonia* a *Heliotropium*, guano mění půdu (napojení na půdní model a živiny flóry) |
| plazi | gekon (*Lepidodactylus lugubris*), scink (*Emoia* spp.), kareta obrovská (*Chelonia mydas*) | želvy kladou vejce na pláž (sezónnost), ještěrky loví hmyz |
| savci | krysa polynéská (*Rattus exulans*), kaloň (*Pteropus* spp.) | šíří semena (kaloni opylují *Barringtonia*), krysy ovlivňují hnízdění ptáků |
| útesové ryby a bezobratlí | papoušci (*Scaridae*), bodloci (*Acanthuridae*), kanic, chobotnice, sumýši, ježovky, měkkýši (*Tridacna*) | hlavní zdroj bílkovin pro přežití, rybolov, nebezpečí (jedovaté ostny, ciguatera) |
| hmyz | komáři, mravenci, termiti, motýli | obtíže a nemoci hráče, rozklad dřeva (napojení na rozklad opadu) |

Cíl první vlny: 15–25 druhů, z toho 8 hlavních (krab palmový, krab duch, rak poustevník, nody, terej,
gekon, papoušík, chobotnice).

## 2. Datový formát (`data/fauna/species/<id>.ron`)

| skupina | obsah |
| --- | --- |
| identita | id, latinský, český a anglický název, třída/čeleď, zdroje, odhady |
| stavební plán těla | `body_plan`: `Tetrapod`, `Bird`, `Fish`, `Decapod` (krab), `Pagurid` (poustevník s ulitou), `Cephalopod`, `Gastropod`, `Insect`; počet a délka segmentů, končetin, článků; rozměry dospělce (rozsahy) a alometrie růstu |
| kostra a svaly | kosti/články se svou délkou a hmotností, klouby s rozsahy pohybu, hlavní svalové skupiny s průřezem (síla ~ 0,3 MPa × průřez) |
| povrch | kůže, šupiny, peří (typy per, kresba), krunýř (tloušťka, barvy v lineárním RGB, lesk, průsvitnost – PROSPECT analog pro tkáně), sezónní a pohlavní dimorfismus |
| anatomie (vnitřek) | vrstvy pro zpracování úlovku: kůže/krunýř, tuk, svalovina (barva, struktura vláken), orgány, kosti, krev; hmotnostní podíly; nebezpečné části (jedová žláza, ostny, ciguatoxin u velkých útesových dravců) |
| metabolismus | bazální metabolismus podle Kleibera (B ≈ a·M^0,75, a podle skupiny: savci, ptáci, plazi), teplota těla (endo/ektotermie), potřeba vody, zásoby tuku |
| výživa (pro hráče) | jedlé části na 100 g: energie, bílkoviny, tuky, voda, minerály (zdroj USDA a regionální tabulky), příprava, rizika (paraziti, toxiny) |
| pohyb | chůze (krokové cykly – CPG, frekvence ~ délka nohy^-0,5), let (rozpětí, plošné zatížení → rychlost, klouzání), plavání (Strouhal ~0,2–0,4), hrabání; maximální rychlosti a výdrž |
| smysly a chování | zrak, čich, sluch (dosah, citlivost), denní/noční aktivita, potrava (z flóry podle id rostlin a z fauny), útěková vzdálenost, agrese, hnízdění, rozmnožování (sezóna, snůška, inkubace), sociální chování (kolonie, hejna) |
| zvuk | parametry procedurálního hlasu (formanty, frekvence, rytmus), zvuky pohybu (klepání klepet o kámen) |
| ekosystém | stanoviště podle zón flóry, hustota, vztahy predátor–kořist, vliv na půdu (guano: N, P), šíření semen (id rostlin) |

## 3. Procedurální tělo a vzhled

1. **Kostra z plánu těla**: generátor vytvoří hierarchii kostí/článků podle `body_plan` a rozměrů,
   s variací podle věku, pohlaví a jedince (seed).
2. **Tvar**: implicitní povrch (SDF z kapslí a elipsoidů kolem kostí s hladkým sjednocením) →
   síť přes dual contouring; u krabů a hmyzu tvrdé články jako samostatné sítě (exoskelet).
3. **Povrch**: šupiny, peří a krunýř jako geometrie zblízka (jednotlivá pera z parametrů typu pera
   – osten, prapor, rozvětvení; šupiny jako instancované dlaždice podle hustoty), dál normálové
   a barevné detaily ze stejných parametrů. Materiály fyzikální: keratin, chitin (průsvitný, s vrstvami
   pigmentu), vlhká kůže, podpovrchový rozptyl.
4. **Anatomie uvnitř**: objemový materiál stejně jako u rostlin (`eco::anatomy`) – při zpracování
   úlovku se odkryjí vrstvy ve správném pořadí a tloušťce.

## 4. Pohyb a fyzika

- Tělo jako soustava tuhých těles s klouby (rapier3d), pohon svaly jako PD regulátory s omezenou
  silou podle průřezu svalu; krokové cykly z centrálních generátorů (CPG) s adaptací na terén;
  bez předpřipravených animací – pohyb vzniká fyzikou a řízením.
- Let: aerodynamika křídla (vztlak a odpor podle úhlu náběhu), vítr z počasí, termika nad pláží.
- Plavání: odporové a reaktivní síly (elongated body theory) pro ryby, tryskový pohon chobotnice.
- Interakce s hráčem a světem: útěk, kousnutí/štípnutí (síla klepet kraba palmového je velmi vysoká),
  stopy v písku (sypký materiál z `docs/VIZE.md`).

## 5. Chování a populace

- **Jedinci blízko hráče**: plná simulace (smysly, potřeby – hlad, žízeň, strach, rozmnožování –
  rozhodování „utility AI“, navigace po terénu a vegetaci).
- **Populace dál od hráče**: statistický model po buňkách (individuální stavy agregované do hustot,
  dynamika predátor–kořist typu Lotka-Volterra s nosnou kapacitou z flóry), při přiblížení hráče se
  z hustot vygenerují jedinci a při vzdálení se zase agregují (deterministicky ze seedu a času).
- Denní a roční cykly: krabi duchové v noci na pláži, kladení vajec želv v období dešťů, hnízdní
  kolonie ptáků; vliv počasí (bouřka → úkryty).
- Napojení na ekosystém: ptáci přinášejí guano (N, P) pod *Pisonia* → živiny v půdě → růst rostlin;
  kaloni a ptáci šíří semena (pole `reproduction.dispersal` druhů rostlin).

## 6. Výkon (RTX 3060)

- Plně simulovaní jedinci: do ~200 v okolí hráče, ostatní jako populační pole.
- Hejna ryb a ptáků: instancované tělo s vertexovou animací z fyzikálního modelu (GPU), stovky až
  tisíce jedinců.
- Detail povrchu (pera, šupiny) jen v blízkosti kamery, dál stejné barvy a silueta.

## 7. Pořadí implementace

1. Rešerše a data 8 hlavních druhů (krabi, ptáci, gekon, ryba, chobotnice) včetně výživy.
2. Generátor kostry a těla pro `Decapod` a `Pagurid` (krabi – nejjednodušší, bez peří), vykreslení,
   krokový cyklus po písku, útěk před hráčem.
3. Ptáci (`Bird`): let a přistání na stromech flóry, hnízdění na *Pisonia*.
4. Ryby na útesu (`Fish`) – vyžaduje vykreslení pod vodou a mořské trávy.
5. Populační model a napojení na půdu (guano) a šíření semen.
