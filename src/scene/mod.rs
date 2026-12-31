//! Mise en scène : transforme les mesures musicales en mouvements lissés.
//! Ne connaît ni la source audio ni la carte graphique.
pub mod big;
pub mod dd;
#[cfg(test)]
mod diag;
mod director;
pub mod flight;
pub mod folds;
pub mod free;
pub mod infinite;
mod kind;
mod layer;
pub mod math64;
pub mod orbit;
pub mod palette;
pub mod slots;
pub mod trips;

pub use director::{Director, STEER_TIME};
pub use kind::{Cycle, Kind};

use flight::Plan;
use palette::Palette;
use slots::Params;
use std::sync::Arc;

pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E3779B97F4A7C15) | 1)
    }
    fn draw(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub fn unit(&mut self) -> f32 {
        (self.draw() >> 40) as f32 / (1u64 << 24) as f32
    }
    pub fn below(&mut self, n: usize) -> usize {
        ((self.draw() >> 32) % n as u64) as usize
    }
}

pub fn smooth_to(v: &mut f32, target: f32, dt: f32, tau: f32) {
    *v += (target - *v) * (1.0 - (-dt / tau).exp());
}

/// Ressort sans rebond : la vitesse est continue, donc aucun à-coup visible.
#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub x: f32,
    v: f32,
}
impl Spring {
    pub fn at(x: f32) -> Self {
        Self { x, v: 0.0 }
    }
    /// `time` : durée approximative pour rejoindre la cible.
    pub fn step(&mut self, target: f32, dt: f32, time: f32) {
        let w = 4.0 / time;
        let e = (-w * dt).exp();
        let d = self.x - target;
        let t = (self.v + w * d) * dt;
        self.v = (self.v - w * t) * e;
        self.x = target + (d + t) * e;
    }
}

/// Ce que le rendu doit dessiner pour une image d'une couche.
pub struct LayerView {
    /// Change quand la couche montre une autre scène : l'historique est alors oublié.
    pub serial: u64,
    pub kind: Kind,
    pub color_offset: f32,
    pub params: Params,
    pub plan: Option<Arc<Plan>>,
}

pub struct View {
    /// Assombrissement des coins, 0 à 1 : fixé à l'écran, il glisserait sur la matière en vol libre.
    pub corners: f32,
    pub layers: [Option<LayerView>; 2],
    /// 0 = couche 0 seule, 1 = couche 1 seule.
    pub mix: f32,
    pub palette: Palette,
    /// Graves, respiration lente des graves, éclat du kick, accent du kick.
    pub music: [f32; 4],
    pub ring: [f32; 2],
    pub time: f32,
    pub soft: bool,
}
