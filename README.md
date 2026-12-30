# PsyWave

Fractales 2D et 3D en mouvement, pilotées par la musique. Rust + wgpu.
État : étape 1, prototype (Mandelbrot, Mandelbulb, son du PC en direct).

    cargo build --release
    ./target/release/psywave            # plein écran
    ./target/release/psywave --fenetre  # fenêtre
    ./target/release/psywave --aide

Espace fractale · P palette · D mode doux · F plein écran · I mesures · H aide · Échap quitter

## Organisation

- `src/audio` : sources de son. Aujourd'hui la sortie du PC, via `pw-record` (PipeWire).
- `src/analysis` : graves, médiums, aigus, volume, attaques, tempo, passages forts.
- `src/scene` : traduit la musique en mouvements ; trajets de zoom et caméra 3D.
- `src/render` : carte graphique uniquement (WGSL).

## Essais

    cargo test --release
    cargo run --release --example analyse -- morceau.flac    # tempo, attaques, niveaux
    cargo run --release --example latence -- NOM_SORTIE      # retard de capture
    cargo run --release --example banc -- morceau.flac 2560 1440 60 30 60 captures/x
    ./outils-essai.sh 2560 1440 60 captures/x morceau.flac   # application réelle, écran et son virtuels
