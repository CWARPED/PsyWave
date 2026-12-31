//! Contrôle manuel : vol libre dans les volumes (`fly`), déplacement libre dans les
//! fractales 2D (`map`).
//!
//! La caméra est suivie en 64 bits. La carte graphique, en 32 bits, ne reçoit que l'écart à
//! la caméra et la trajectoire de celle-ci à travers les replis (`track`) : elle garde ainsi
//! tous ses chiffres, où que l'on soit.
mod fly;
mod folded;
mod map;
mod single;
#[cfg(test)]
mod tests;
mod world;

pub use fly::{Body, Fly};
pub use map::Map;
pub use world::World;

use super::orbit::V3;

/// Commandes de l'utilisateur, de -1 à 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hand {
    /// Droite, haut, avant.
    pub go: V3,
    /// Regard : droite, haut.
    pub turn: [f32; 2],
    pub roll: f32,
    pub speed: f32,
    /// Glissement de la souris depuis la dernière image, en demi-hauteurs d'écran.
    pub drag: [f32; 2],
    /// Crans de zoom, et point visé (demi-hauteurs d'écran, depuis le centre).
    pub zoom: f32,
    pub aim: [f32; 2],
    /// Se remettre face à la forme.
    pub face: bool,
}
