# Prompt pro agenta: flóra tropického ostrova a systém rostlin

Zkopíruj text níže jako zadání agentovi, který má přístup k webu a k repozitáři
https://github.com/eda9777cz-gif/terra (větev `main`).

---

Pracuješ na enginu **Terra** (Rust, wgpu): fotorealistický simulátor reálného světa bez ručně modelovaných
assetů. Všechno vzniká procedurálně, takže i rostliny. Komunikuj se mnou česky. Nejdřív si přečti
`README.md`, `HANDOFF.md` a sekci „Ekosystém: růst rostlin a roční období“ (včetně „Půda, živiny
a rozklad“) v návrhu enginu: https://claude.ai/artifact/K6WFogVdBQupYunPifEYpi .

## Cíl

Vytvoř datový základ **systému rostlin**: nastuduj, co skutečně roste na tropických ostrovech, a převeď to
do strojově čitelného formátu. Engine z něj pak procedurálně vygeneruje tvar každé rostliny a rozmístí ji
na ostrov podle terénu, půdy, slanosti, světla a vody. Výsledek zapoj do projektu jako modul systému rostlin,
ne jako jednorázový seznam.

## 1. Rešerše (s citovanými zdroji)

Nastuduj vegetaci tropických ostrovů v Indo-Pacifiku (atoly a nízké korálové ostrovy, vulkanické ostrovy)
a pro srovnání v Karibiku. Pracuj se zónami od moře do vnitrozemí:

1. mořská tráva a řasy v laguně a na šelfu,
2. mangrovy v chráněné laguně,
3. pobřežní pionýři na písku (plazivé rostliny a trávy nad čárou přílivu),
4. pobřežní keřový pás (odolný vůči solné spršce),
5. pobřežní les a kokosové háje,
6. vnitrozemský les nebo křoviny na vyšších a stabilnějších půdách,
7. skály a útesy, mokřady a sladkovodní čočky.

Pro každou zónu najdi typické druhy (cíl 30–60 druhů, z toho aspoň 15 hlavních, které tvoří vzhled
ostrova). Startovní body k ověření, ne hotový seznam: *Cocos nucifera*, *Pandanus tectorius*,
*Scaevola taccada*, *Heliotropium foertherianum*, *Ipomoea pes-caprae*, *Terminalia catappa*,
*Calophyllum inophyllum*, *Barringtonia asiatica*, *Hibiscus tiliaceus*, *Pisonia grandis*,
*Casuarina equisetifolia*, *Rhizophora* spp., *Lepturus repens*, *Thalassia hemprichii*.

Ke každé hodnotě uveď zdroj (vědecký článek, flóra regionu, databáze typu GBIF, POWO nebo FAO,
botanické zahrady). Žádné vymyšlené hodnoty: když údaj nenajdeš, uveď rozumný odhad
a označ ho `"odhad": true` s krátkým zdůvodněním.

## 2. Datový formát

Navrhni a zdokumentuj formát v **RON** (`serde`, nativní pro Rust), uložený v `data/flora/`:

- `data/flora/species/<id>.ron`: jeden soubor na druh,
- `data/flora/zones.ron`: definice zón a jejich pořadí od moře,
- `data/flora/biomes/tropicky_ostrov.ron`: skladba biomu (které druhy, v jakých zónách a s jakou
  relativní početností).

Každý druh musí obsahovat aspoň tyto skupiny polí, všechno ve fyzikálních jednotkách (m, kg, °C, roky, ‰):

| Skupina | Obsah |
| --- | --- |
| Identita | `id`, latinský název, české a anglické jméno, čeleď, seznam zdrojů |
| Nároky na stanoviště | rozsah výšky nad mořem, vzdálenost od čáry přílivu, tolerance solné spršky a slanosti půdy, substrát (písek, korálová drť, hlína, skála, bahno), vlhkost půdy, světlo a snášení stínu, odolnost vůči větru, pH, nároky na N, P, K |
| Rozmístění | zóny, hustota (jedinců na 100 m²), minimální rozestup, shlukování (poloměr a pravděpodobnost), konkurence a vztahy (co pod čím roste) |
| Růstová forma a tvar | forma (palma, strom, keř, liána, plazivá rostlina, tráva, šáchor, mangrove, mořská tráva), architektonický model podle Hallé-Oldemana, max. výška, průměr kmene, poloměr koruny, větvení (úhly, délky internodií, fylotaxe), typ a velikost listu (zpeřený, jednoduchý, jehlicovitý), náklon a reakce na vítr |
| Růst a život | rychlost růstu (m/rok), věk dospělosti, délka života, fenologie (kvetení a plody vzhledem k období sucha a dešťů), opad listů |
| Rozmnožování | typ šíření semen (voda, vítr, ptáci), vzdálenost, klíčivost, plovací doba (např. kokos) |
| Vzhled | barvy listu, kůry a květů jako rozsahy v lineárním RGB a parametry pro listový model PROSPECT (chlorofyl, karotenoidy, voda) tam, kde jdou dohledat; sezónní změny |
| Mechanika a materiál | hustota dřeva, Youngův modul, pevnost v ohybu (pro kácení, lámání ve větru a zvuk), pružnost listů |
| Půda a rozklad | poměr C : N, obsah ligninu, rychlost rozkladu opadu (pro půdní model z návrhu) |
| Oheň | vlhkost, zápalnost, výhřevnost |
| Hratelnost | jedlé části, využití (dřevo, vlákno, listy), nebezpečnost |

Pro každou růstovou formu definuj **parametry procedurálního generátoru** (`data/flora/forms.ron`):
palma (zakřivení kmene, prstence, počet a délka listů, počet lístků, prověšení), strom (větvení podle
modelu, kolonizace prostoru), keř, liána a plazivka (výběžky po písku), trs trávy. Tvar se vždy generuje
z těchto parametrů a seedu, nikdy se neukládá jako mesh.

## 3. Zapojení do projektu

1. Vytvoř modul `src/eco/` (`mod.rs`, `species.rs`, `placement.rs`) se strukturami odpovídajícími formátu
   (`serde` + `ron` jako nové závislosti), načítáním celé složky `data/flora/` a validací (rozsahy hodnot,
   povinná pole, existující zóny a formy).
2. Napiš `place_vegetation(terrain, biome, species, seed) -> Vec<PlantInstance>`, která rozmístí rostliny
   podle zón a nároků. Použij výšku a sklon z `gen::Terrain`, vzdálenost od pobřeží, odhad slanosti podle
   vzdálenosti od moře a směru větru, a stín od vyšších rostlin. Do doby, než bude hotový půdní model, ber
   vlhkost a živiny z jednoduchých polí odvozených z terénu a označ to v kódu jako dočasné.
3. Nahraď současnou `gen::place_palms` voláním nového systému tak, aby kokosové palmy dál vykreslovala
   stávající SDF v `src/shaders/scene.wgsl`. Mapuj parametry druhu (výška, náklon, délka listu) na
   stávající `Palm`. Ostatní formy zatím jen rozmísti, spočítej a zaloguj. Jejich vykreslení je další
   úkol, napiš k němu TODO s návrhem, jak je přidat (SDF podle formy, mřížka buněk jako u palem, později
   BLAS/TLAS).
4. Drž výkonový rozpočet pro RTX 3060: stromy, palmy a velké keře jako instance (strop zhruba 2000),
   trávy a plazivky jako hustotní pole, ne jednotlivé instance.
5. Přidej testy (`cargo test`): načtení všech souborů, validace, deterministické rozmístění se stejným
   seedem, kokosové palmy v pobřežní zóně a mangrovy jen v mělké chráněné vodě.
6. Dokumentace `docs/flora.md`: popis formátu s příkladem jednoho druhu, tabulka všech druhů se zónami
   a odkazy na zdroje (vlastními slovy, žádné kopírování textu ze zdrojů), seznam odhadnutých hodnot.

## Pravidla

- Žádné ručně modelované assety ani textury. Data obsahují jen parametry a měřené hodnoty.
- Po každé větší změně spusť `cargo build --release` a `cargo test`. Pro vizuální kontrolu použij
  `cargo run --release -- --shot out.png --cam -260,25,-120,2.2,-0.12 --tod 15` a snímek si prohlédni.
- Commituj po logických krocích a pushni do `main`, aby se změny dostaly do launcheru uživatele.
- Na konci shrň: kolik druhů a z jakých zdrojů, co je napojené, co zbývá (vykreslení dalších forem, růst
  v čase, napojení na půdní model a roční období).
