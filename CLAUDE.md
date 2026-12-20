# Pokyny pro agenty

Tento repozitář je engine **Terra** (Rust, wgpu). Před jakoukoli prací si přečti:

1. `HANDOFF.md` – stav projektu, priority a pravidla práce. **Prvním úkolem je flóra:** `docs/PROMPT_VEGETACE.md`.
2. `README.md` – spuštění, ovládání, struktura kódu a známá omezení.
3. Návrh enginu (závazná specifikace): https://claude.ai/artifact/K6WFogVdBQupYunPifEYpi

Komunikuj s uživatelem česky. Cílový hardware je RTX 3060 12 GB, Intel Core i5, 24 GB RAM (Windows),
cíl 60 fps v 1080p. Žádné ručně modelované assety, textury ani nahrané zvuky. Každou hotovou verzi
commitni a pushni do `main` – uživatel ji dostává přes launcher (`Terra Launcher.bat`).

Kontrola práce: `cargo build --release`, `cargo test`, vizuální snímky
`cargo run --release -- --shot out.png --cam -260,25,-120,2.2,-0.12 --tod 15` (bez GPU přes
`WGPU_BACKEND=vulkan` a mesa lavapipe).
