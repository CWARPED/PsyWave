[Français](README.md) · **English**

# PsyWave

2D and 3D fractals in constant motion, driven by whatever music is playing on your PC.

![PsyWave](docs/arbre.jpg)

- **2D**: Mandelbrot, Julia, Burning Ship, Tricorn, with deep zoom.
- **3D fly-over**: Mandelbulb, Mandelbox, 3D Julia.
- **3D endless zoom**: Sponge, Crystal, Octahedron, Icosahedron, Dodecahedron, Snowflake, Tree, Hybrid, Bubbles, Caves.
- The kick and bass drive the motion. The app listens to your PC's audio with no setup, or to a microphone of your choice.

The app's interface is in French only for now. This page gives the French labels you need.

> **Photosensitive epilepsy**: PsyWave displays moving images and changes in brightness.
> Flashes are limited and there is a soft mode (D key), but this is not a medical guarantee.

## Install

Download the [latest version](https://github.com/CWARPED/PsyWave/releases/latest).

**Windows 10/11**: extract `PsyWave-…-windows-x64.zip`, then open `PsyWave.exe`.
The program is not signed, so Windows may show a warning (click "More info", then "Run anyway").
The Windows version has been tested with Proton on Linux, not yet on a real Windows PC.

**Linux**: pick one
- `PsyWave-…-x86_64.AppImage`: make it executable, then open it;
- `PsyWave-…-linux-x86_64.tar.gz`: extract it, then run `./installer.sh` to add PsyWave to your app menu (`./installer.sh --retirer` removes it).

You need a Vulkan-capable graphics card with an up-to-date driver. On Linux, you also need PipeWire and its `pw-record` command.

## Use

Start your music, then PsyWave. Move the mouse and click **Réglages**, or press **M**, to open the settings:

- **Fractales**: which fractals are in the cycle, and the time between changes
- **Couleurs**: palettes, color drift, evolving colors, strength of the reaction to sound, soft mode
- **Image**: resolution, 3D detail, glow, brightness, contrast, saturation, full screen
- **Son**: PC audio (*Son du PC*) or microphone (*Micro*)

Tab 2D/3D · Space next fractal · N / B next / previous dive in the same fractal · arrows or mouse drag steer the dive · wheel or + / − speed · V manual control (WASD fly, mouse look, Q / E roll, R face the fractal) · gamepad: sticks steer, triggers speed, Y manual, A / B next / previous dive, X next fractal, Start settings · P palette · C evolving colors · D soft mode · F full screen · I stats · H help · Esc quit

Settings are stored in `~/.config/psywave/reglages.txt` (Linux) or `%APPDATA%\PsyWave\reglages.txt` (Windows).

## Update

Since 0.3.0, PsyWave checks for a newer version at startup and replaces the **Réglages** button with **Mise à jour disponible** ("update available"). Nothing is installed without a click: **Mettre à jour** (update), then **Redémarrer** (restart). Your settings are kept.

Every release is signed with a key that is not on GitHub: after 0.5.0, the app refuses any update whose signature is wrong or missing. To check by hand: `minisign -Vm SHA256SUMS.txt -p packaging/psywave.pub`, then `sha256sum -c --ignore-missing SHA256SUMS.txt`.

This check only contacts GitHub. You can turn it off in the settings, under the Image tab.

## Build

    cargo build --release
    ./target/release/psywave --aide     # command-line options
    packaging/construire.sh             # Linux and Windows packages, in dist/

## In the browser (experimental)

**[Open PsyWave in your browser](https://cwarped.github.io/PsyWave/)**, nothing to install (page in French). To run it locally:

    web/construire.sh --servir          # then http://localhost:8790

Same fractals, using WebGPU or WebGL2. Sound comes from a tab (Chrome or Edge), a microphone or a file: a web page cannot listen directly to all of the PC's audio.
You need `rustup target add wasm32-unknown-unknown` and `cargo install wasm-bindgen-cli --version 0.2.131`, and `cargo-about`.

## Code layout

- `src/audio`: PC audio or a microphone, through PipeWire (Linux) or WASAPI (Windows).
- `src/analysis`: bass, mids, treble, volume, onsets, tempo, loud passages.
- `src/scene`: turns the music into motion; zoom paths and 3D camera.
- `src/scene/slots.rs`: layout of the parameters sent to the card, shared with the shaders.
- `src/render`: graphics card only (WGSL).
- `web`: browser version, reusing the analysis, scenes and rendering.
- `src/update.rs`: updates from the versions published on GitHub.

## Tests

    cargo test --release
    cargo run --release --example analyse -- track.flac      # tempo, onsets, levels
    cargo run --release --example latence -- OUTPUT_NAME     # capture delay
    cargo run --release --example banc -- track.flac 2560 1440 60 30 60 captures/x
    ./outils-essai.sh 2560 1440 60 captures/x track.flac     # the real app, on a virtual screen and audio output

## License

[AGPL-3.0](LICENSE)
