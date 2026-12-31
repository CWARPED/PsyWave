//! PsyWave : trois blocs indépendants.
//! `audio` fournit des échantillons, `analysis` en tire des mesures musicales,
//! le rendu ne connaît que ces mesures.
pub mod analysis;
pub mod audio;
pub mod clock;
pub mod pad;
pub mod render;
pub mod scene;
pub mod settings;
#[cfg(not(target_arch = "wasm32"))]
pub mod update;
