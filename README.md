**Français** · [English](README.en.md)

# PsyWave

Des fractales 2D et 3D en mouvement continu, pilotées par la musique qui joue sur votre PC.

![PsyWave](docs/arbre.jpg)

- **2D** : Mandelbrot, Julia, Navire en feu, Tricorne, avec zoom profond.
- **3D en survol** : Mandelbulb, Mandelbox, Julia 3D.
- **3D à zoom sans fin** : Éponge, Cristal, Octaèdre, Icosaèdre, Dodécaèdre, Flocon, Arbre, Hybride, Bulles, Grottes.
- Le kick et la basse donnent le mouvement. L'appli écoute le son du PC sans réglage, ou un micro au choix.

> **Épilepsie photosensible** : PsyWave affiche des images en mouvement et des variations de lumière.
> Les flashs sont limités et un mode doux existe (touche D), sans garantie médicale.

## Installer

Téléchargez la [dernière version](https://github.com/CWARPED/PsyWave/releases/latest).

**Windows 10/11** : extraire `PsyWave-…-windows-x64.zip`, puis ouvrir `PsyWave.exe`.
Le programme n'est pas signé : Windows peut afficher un avertissement (« Informations complémentaires », puis « Exécuter quand même »).

**Linux** : au choix
- `PsyWave-…-x86_64.AppImage` : le rendre exécutable, puis l'ouvrir ;
- `PsyWave-…-linux-x86_64.tar.gz` : extraire, puis `./installer.sh` pour l'ajouter au menu (`./installer.sh --retirer` pour l'enlever).

Il faut une carte graphique compatible Vulkan avec un pilote à jour. Sous Linux, il faut aussi PipeWire et sa commande `pw-record`.

## Utiliser

Lancez votre musique, puis PsyWave. Bougez la souris ou appuyez sur **M** pour les réglages : fractales du cycle, temps entre les changements, couleurs, qualité d'image, source du son (PC ou micro).

Tab 2D/3D · Espace autre fractale · N / B plongée suivante / précédente dans la même fractale · flèches ou souris glissée orienter la plongée · molette ou + / − vitesse · V contrôle manuel (Z Q S D voler, souris regarder, A / E pencher, R face à la fractale) · manette : manches diriger, gâchettes vitesse, Y manuel, A / B plongée suivante / précédente, X autre fractale, Start réglages · P palette · C couleurs évolutives · D mode doux · F plein écran · I mesures · H aide · Échap quitter

Les réglages sont gardés dans `~/.config/psywave/reglages.txt` (Linux) ou `%APPDATA%\PsyWave\reglages.txt` (Windows).

## Mettre à jour

À partir de la 0.3.0, PsyWave cherche au démarrage s'il existe une version plus récente et affiche « Mise à jour disponible » à la place du bouton Réglages. Rien n'est installé sans un clic : **Mettre à jour**, puis **Redémarrer**. Les réglages sont conservés.

Chaque version est signée par une clé qui n'est pas sur GitHub : après la 0.5.0, l'appli refuse toute mise à jour dont la signature est fausse ou absente. Pour vérifier soi-même : `minisign -Vm SHA256SUMS.txt -p packaging/psywave.pub`, puis `sha256sum -c --ignore-missing SHA256SUMS.txt`.

Cette recherche interroge seulement GitHub. Elle se désactive dans Réglages, onglet Image.

## Compiler

    cargo build --release
    ./target/release/psywave --aide
    packaging/construire.sh             # paquets Linux et Windows, dans dist/

## Dans le navigateur (essai)

**[Ouvrir PsyWave dans le navigateur](https://cwarped.github.io/PsyWave/)**, sans rien installer. Pour le lancer en local :

    web/construire.sh --servir          # puis http://localhost:8790

Mêmes fractales, avec WebGPU ou WebGL2. Le son vient d'un onglet (Chrome ou Edge), d'un micro ou d'un fichier : une page web ne peut pas écouter directement tout le son du PC.
Il faut `rustup target add wasm32-unknown-unknown` et `cargo install wasm-bindgen-cli --version 0.2.131`, et `cargo-about`.

## Organisation

- `src/audio` : le son du PC ou un micro, via PipeWire (Linux) ou WASAPI (Windows).
- `src/analysis` : graves, médiums, aigus, volume, attaques, tempo, passages forts.
- `web/telephone.sh` : ouvre la version navigateur aux appareils du même réseau.
- `src/scene` : traduit la musique en mouvements ; trajets de zoom et caméra 3D.
- `src/scene/slots.rs` : plan des paramètres envoyés à la carte, partagé avec les shaders.
- `src/render` : carte graphique uniquement (WGSL).
- `web` : version navigateur, qui réutilise l'analyse, les scènes et le rendu.
- `src/update.rs` : mise à jour depuis les versions publiées sur GitHub.

## Essais

    cargo test --release
    cargo fmt --all --check && cargo clippy --all-targets -- -D warnings   # vérifiés à chaque envoi
    cargo run --release --example empreinte                  # avant / après un remaniement : doit être identique
    cargo run --release --example analyse -- morceau.flac    # tempo, attaques, niveaux
    cargo run --release --example latence -- NOM_SORTIE      # retard de capture
    cargo run --release --example banc -- morceau.flac 2560 1440 60 30 60 captures/x
    ./outils-essai.sh 2560 1440 60 captures/x morceau.flac   # application réelle, écran et son virtuels

## Licence

[AGPL-3.0](LICENSE)
