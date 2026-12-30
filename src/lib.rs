//! PsyWave : trois blocs indépendants.
//! `audio` fournit des échantillons, `analysis` en tire des mesures musicales,
//! le rendu ne connaît que ces mesures.
pub mod analysis;
pub mod audio;
pub mod render;
pub mod scene;
pub mod settings;
pub mod update;
