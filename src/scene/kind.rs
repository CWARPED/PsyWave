//! Les fractales proposées, et leur défilement.
use super::folds::Fold;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Mandelbrot,
    Julia,
    Ship,
    Tricorn,
    Bulb,
    Box,
    Julia3d,
    Sponge,
    Crystal,
    Octa,
    Icosa,
    Dodeca,
    Flake,
    Tree,
    Hybrid,
    Bubbles,
    Vaults,
}
impl Kind {
    pub const ALL: [Kind; 17] = [
        Kind::Mandelbrot,
        Kind::Julia,
        Kind::Ship,
        Kind::Tricorn,
        Kind::Bulb,
        Kind::Box,
        Kind::Julia3d,
        Kind::Sponge,
        Kind::Crystal,
        Kind::Octa,
        Kind::Icosa,
        Kind::Dodeca,
        Kind::Flake,
        Kind::Tree,
        Kind::Hybrid,
        Kind::Bubbles,
        Kind::Vaults,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Kind::Mandelbrot => "Mandelbrot",
            Kind::Julia => "Julia",
            Kind::Ship => "Navire en feu",
            Kind::Tricorn => "Tricorne",
            Kind::Bulb => "Mandelbulb",
            Kind::Box => "Mandelbox",
            Kind::Sponge => "Éponge infinie",
            Kind::Crystal => "Cristal infini",
            Kind::Julia3d => "Julia 3D",
            Kind::Octa => "Octaèdre infini",
            Kind::Icosa => "Icosaèdre infini",
            Kind::Dodeca => "Dodécaèdre infini",
            Kind::Flake => "Flocon infini",
            Kind::Tree => "Arbre infini",
            Kind::Hybrid => "Hybride infini",
            Kind::Bubbles => "Bulles infinies",
            Kind::Vaults => "Grottes infinies",
        }
    }
    /// Forme à zoom sans fin, s'il y a lieu.
    pub fn fold(self) -> Option<Fold> {
        Some(match self {
            Kind::Sponge => Fold::Sponge,
            Kind::Crystal => Fold::Crystal,
            Kind::Octa => Fold::Octa,
            Kind::Icosa => Fold::Icosa,
            Kind::Dodeca => Fold::Dodeca,
            Kind::Flake => Fold::Flake,
            Kind::Tree => Fold::Tree,
            Kind::Hybrid => Fold::Hybrid,
            Kind::Bubbles => Fold::Bubbles,
            Kind::Vaults => Fold::Vaults,
            _ => return None,
        })
    }
    pub fn solid(self) -> bool {
        !matches!(self, Kind::Mandelbrot | Kind::Julia | Kind::Ship | Kind::Tricorn)
    }
}

/// Ce que l'utilisateur veut voir défiler, et à quel rythme.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cycle {
    pub enabled: [bool; Kind::ALL.len()],
    pub auto: bool,
    /// Secondes entre deux changements.
    pub period: f32,
    /// Un passage fort peut avancer le changement, à partir de la moitié du temps.
    pub surges: bool,
}
impl Default for Cycle {
    fn default() -> Self {
        Self { enabled: [true; Kind::ALL.len()], auto: true, period: 90.0, surges: true }
    }
}
impl Cycle {
    pub fn kinds(&self, solid: bool) -> impl Iterator<Item = Kind> + '_ {
        Kind::ALL.into_iter().filter(move |k| k.solid() == solid && self.enabled[*k as usize])
    }
    pub fn count(&self, solid: bool) -> usize {
        self.kinds(solid).count()
    }
    pub fn set_all(&mut self, solid: bool, on: bool) {
        for k in Kind::ALL.into_iter().filter(|k| k.solid() == solid) {
            self.enabled[k as usize] = on;
        }
    }
}
