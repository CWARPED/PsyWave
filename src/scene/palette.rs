//! Palettes : six couleurs en boucle (lumière linéaire) et une teinte d'éclat.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub name: &'static str,
    pub stops: [[f32; 3]; 6],
    pub glow: [f32; 3],
}
impl Palette {
    pub fn approach(&mut self, to: &Palette, k: f32) {
        self.name = to.name;
        for (a, b) in self.stops.iter_mut().flatten().zip(to.stops.iter().flatten()) {
            *a += (b - *a) * k;
        }
        for (a, b) in self.glow.iter_mut().zip(to.glow) {
            *a += (b - *a) * k;
        }
    }
}
pub const PALETTES: [Palette; 6] = [
    Palette {
        name: "Aurore",
        stops: [
            [0.010, 0.016, 0.070],
            [0.020, 0.130, 0.330],
            [0.060, 0.520, 0.560],
            [0.820, 0.600, 0.270],
            [0.620, 0.190, 0.340],
            [0.120, 0.030, 0.220],
        ],
        glow: [0.75, 0.95, 1.0],
    },
    Palette {
        name: "Braise",
        stops: [
            [0.022, 0.008, 0.030],
            [0.150, 0.020, 0.070],
            [0.620, 0.110, 0.050],
            [0.950, 0.480, 0.100],
            [0.960, 0.830, 0.520],
            [0.160, 0.120, 0.220],
        ],
        glow: [1.0, 0.78, 0.45],
    },
    Palette {
        name: "Néon",
        stops: [
            [0.012, 0.006, 0.060],
            [0.180, 0.020, 0.480],
            [0.780, 0.060, 0.560],
            [0.980, 0.480, 0.420],
            [0.100, 0.620, 0.820],
            [0.015, 0.080, 0.300],
        ],
        glow: [0.95, 0.75, 1.0],
    },
    Palette {
        name: "Océan",
        stops: [
            [0.004, 0.018, 0.045],
            [0.006, 0.090, 0.200],
            [0.015, 0.300, 0.420],
            [0.180, 0.640, 0.560],
            [0.760, 0.840, 0.700],
            [0.030, 0.120, 0.330],
        ],
        glow: [0.65, 0.95, 0.90],
    },
    Palette {
        name: "Forêt",
        stops: [
            [0.008, 0.026, 0.020],
            [0.020, 0.140, 0.080],
            [0.210, 0.380, 0.070],
            [0.820, 0.620, 0.160],
            [0.560, 0.170, 0.060],
            [0.040, 0.070, 0.110],
        ],
        glow: [1.0, 0.92, 0.60],
    },
    Palette {
        name: "Crépuscule",
        stops: [
            [0.014, 0.012, 0.055],
            [0.090, 0.050, 0.260],
            [0.420, 0.110, 0.340],
            [0.900, 0.330, 0.210],
            [0.950, 0.700, 0.350],
            [0.060, 0.130, 0.300],
        ],
        glow: [1.0, 0.82, 0.72],
    },
];
