# PsyWave

Fractales 2D et 3D en mouvement, pilotées par la musique. Rust + wgpu.
2D : Mandelbrot, Julia, Navire en feu, Tricorne.
3D en survol : Mandelbulb, Mandelbox, Julia 3D.
3D à zoom sans fin : Éponge, Cristal, Octaèdre, Icosaèdre, Dodécaèdre, Flocon, Arbre, Hybride, Bulles, Grottes.
Son du PC en direct ; seuls le kick et la basse agissent sur l'image.

    cargo build --release
    ./target/release/psywave            # plein écran
    ./target/release/psywave --fenetre  # fenêtre
    ./target/release/psywave --3d       # démarre en 3D
    ./target/release/psywave --aide

**M** (ou bouger la souris) : réglages — fractales du cycle, temps entre les changements, couleurs, image.
Ils sont gardés dans `~/.config/psywave/reglages.txt`.

Tab 2D/3D · Espace autre fractale · P palette · C couleurs évolutives · D mode doux · F plein écran · I mesures · H aide · Échap quitter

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
