//! Zooms sans fin. La forme est bâtie en repliant l'espace puis en l'agrandissant,
//! encore et encore : autour d'un certain point fixe, elle est exactement sa propre
//! copie agrandie. Quand la caméra s'est rapprochée d'un cran, on la remplace par
//! sa jumelle un cran plus loin : rien ne change à l'image, et le zoom ne finit jamais.
use super::orbit::{Camera, V3, add, cross, dot, mul, norm};
use super::{Rng, smooth_to};

pub type M3 = [V3; 3];
pub fn apply(m: &M3, p: V3) -> V3 {
    [dot(m[0], p), dot(m[1], p), dot(m[2], p)]
}
fn undo(m: &M3, p: V3) -> V3 {
    add(add(mul(m[0], p[0]), mul(m[1], p[1])), mul(m[2], p[2]))
}
fn rotation(axis: V3, angle: f32) -> M3 {
    let (a, s, c) = (norm(axis), angle.sin(), angle.cos());
    let k = 1.0 - c;
    [
        [c + a[0] * a[0] * k, a[0] * a[1] * k - a[2] * s, a[0] * a[2] * k + a[1] * s],
        [a[1] * a[0] * k + a[2] * s, c + a[1] * a[1] * k, a[1] * a[2] * k - a[0] * s],
        [a[2] * a[0] * k - a[1] * s, a[2] * a[1] * k + a[0] * s, c + a[2] * a[2] * k],
    ]
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fold {
    /// Cube percé (éponge de Menger).
    Sponge,
    /// Tétraèdre (Sierpinski).
    Crystal,
}

/// Forme repliée ; mêmes calculs que `kifs.wgsl`.
#[derive(Clone, Copy, Debug)]
pub struct Shape {
    pub fold: Fold,
    pub scale: f32,
    pub offset: V3,
    pub rot: M3,
}

impl Shape {
    fn folded(&self, p: V3) -> V3 {
        let [mut x, mut y, mut z] = p;
        match self.fold {
            Fold::Sponge => {
                (x, y, z) = (x.abs(), y.abs(), z.abs());
                if x < y {
                    (x, y) = (y, x);
                }
                if x < z {
                    (x, z) = (z, x);
                }
                if y < z {
                    (y, z) = (z, y);
                }
            }
            Fold::Crystal => {
                if x + y < 0.0 {
                    (x, y) = (-y, -x);
                }
                if x + z < 0.0 {
                    (x, z) = (-z, -x);
                }
                if y + z < 0.0 {
                    (y, z) = (-z, -y);
                }
            }
        }
        [x, y, z]
    }
    fn shift(&self) -> V3 {
        mul(self.offset, self.scale - 1.0)
    }
    /// Un tour : replier, tourner, agrandir, décaler.
    fn turn(&self, p: V3) -> V3 {
        let c = self.shift();
        let q = mul(apply(&self.rot, self.folded(p)), self.scale);
        let mut o = add(q, mul(c, -1.0));
        if self.fold == Fold::Sponge && q[2] < 0.5 * c[2] {
            o[2] = q[2];
        }
        o
    }
    pub fn distance(&self, mut p: V3, steps: u32) -> f32 {
        let mut s = 1.0;
        for _ in 0..steps {
            p = self.turn(p);
            s *= self.scale;
            if dot(p, p) > 400.0 {
                break;
            }
        }
        (dot(p, p).sqrt() - 1.0) / s
    }
    /// Partie linéaire d'un tour, pour le repliement actif au point `p`.
    fn turn_dir(&self, p: V3, v: V3) -> V3 {
        // Les repliements sont des miroirs : l'écart suit exactement tant qu'il est petit.
        let h = 1e-3;
        let a = self.folded(add(p, mul(v, h)));
        let b = self.folded(add(p, mul(v, -h)));
        apply(&self.rot, mul(add(a, mul(b, -1.0)), 0.5 / h))
    }
    /// Vrai si `a` et `b` subissent les mêmes repliements pendant tout un cycle.
    pub fn same_branch(&self, mut a: V3, mut b: V3, cycle: u32) -> bool {
        for _ in 0..cycle {
            let d = add(b, mul(a, -1.0));
            let (fa, fb) = (self.turn(a), self.turn(b));
            let got = add(fb, mul(fa, -1.0));
            let want = mul(self.turn_dir(a, d), self.scale);
            let e = add(got, mul(want, -1.0));
            if dot(e, e) > 1e-4 * dot(want, want) {
                return false;
            }
            // L'écart est ramené à sa taille : on teste la même proximité à chaque tour.
            (b, a) = (add(fa, mul(got, 1.0 / self.scale)), fa);
        }
        true
    }
    /// Point fixe après `cycle` tours, cherché près de `near`, et rotation subie.
    /// `None` si aucun point fixe valable ne s'y trouve.
    pub fn anchor(&self, near: V3, cycle: u32) -> Option<(V3, M3)> {
        let mut p = near;
        let zoom = self.scale.powi(cycle as i32);
        for _ in 0..6 {
            let mut q = p;
            // Colonnes de la rotation composée.
            let mut col = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
            for _ in 0..cycle {
                col = col.map(|c| self.turn_dir(q, c));
                q = self.turn(q);
            }
            let err = add(q, mul(p, -1.0));
            let m = [0, 1, 2].map(|r| [col[0][r], col[1][r], col[2][r]]);
            let mut d = [0.0; 3];
            for _ in 0..30 {
                d = mul(undo(&m, add(d, mul(err, -1.0))), 1.0 / zoom);
            }
            p = add(p, d);
            if dot(d, d) < 1e-13 {
                // Orthonormalisation : pas de dérive au fil des tours.
                let x = norm(m[0]);
                let y = norm(add(m[1], mul(x, -dot(x, m[1]))));
                let z = cross(x, y);
                // Un miroir impair retournerait l'image : refusé.
                return (dot(z, m[2]) > 0.9).then_some((p, [x, y, z]));
            }
        }
        None
    }
}

/// Un voyage : une forme, et le point où plonger.
#[derive(Clone, Copy, Debug)]
pub struct Trip {
    pub fold: Fold,
    pub scale: f32,
    pub offset: [f32; 2],
    pub axis: V3,
    pub angle: f32,
    pub near: V3,
    pub cycle: u32,
}
impl Trip {
    /// La forme ondule très lentement autour de ses réglages.
    pub fn shape(&self, seed: V3, t: f32) -> Shape {
        let w = |f: f32, p: f32| (t * f + p * 6.3).sin();
        Shape {
            fold: self.fold,
            scale: self.scale,
            offset: [
                1.0,
                self.offset[0] + 0.010 * w(0.05, seed[0]),
                self.offset[1] + 0.010 * w(0.037, seed[1]),
            ],
            rot: rotation(self.axis, self.angle + 0.02 * w(0.043, seed[2])),
        }
    }
}

pub const TRIPS: [Trip; 18] = [
    Trip { fold: Fold::Sponge, scale: 2.1749876, offset: [0.7007468, 0.81249464], axis: [0.711355, 0.58211875, -0.19051254], angle: 0.374659, near: [0.88355446, -0.33824486, 0.24698527], cycle: 2 },
    Trip { fold: Fold::Sponge, scale: 2.7546306, offset: [0.80949485, 0.9290928], axis: [0.38427722, 0.5971935, -0.03825736], angle: 0.3437937, near: [0.8946371, -0.41453233, 0.30642113], cycle: 2 },
    Trip { fold: Fold::Sponge, scale: 2.1233256, offset: [0.70775473, 0.9588741], axis: [0.9270917, 0.96651995, -0.6205137], angle: 0.3360392, near: [0.8476504, -0.36265215, 0.2559597], cycle: 2 },
    Trip { fold: Fold::Sponge, scale: 2.6291554, offset: [0.79092675, 0.96629864], axis: [0.3649528, 0.47980917, -0.11886346], angle: 0.41138485, near: [0.8393624, -0.44019556, 0.31232038], cycle: 2 },
    Trip { fold: Fold::Sponge, scale: 2.4216988, offset: [0.5426928, 0.7863475], axis: [-0.8650452, -0.01700294, -0.26859677], angle: 0.32822153, near: [0.6468349, 0.7933734, 0.33281243], cycle: 2 },
    Trip { fold: Fold::Sponge, scale: 2.4162705, offset: [0.7965783, 0.65882456], axis: [0.10677898, -0.7873732, -0.18890071], angle: 0.39564866, near: [0.9428702, -0.50307155, 0.6788603], cycle: 2 },
    Trip { fold: Fold::Sponge, scale: 2.2865922, offset: [0.5034925, 0.32829696], axis: [0.26245892, -0.60618126, -0.4106151], angle: 0.30699313, near: [0.7331722, -0.3789828, 0.5218567], cycle: 2 },
    Trip { fold: Fold::Sponge, scale: 2.512857, offset: [0.53647757, 0.4284891], axis: [-0.0907017, -0.9897013, 0.081870794], angle: 0.47398823, near: [-0.28080937, 0.45791358, 0.70449024], cycle: 2 },
    Trip { fold: Fold::Sponge, scale: 2.9063356, offset: [0.7394373, 0.6920966], axis: [0.053317785, -0.7378973, 0.19134104], angle: 0.44639972, near: [-0.43547818, 0.64266914, 0.83786607], cycle: 2 },
    Trip { fold: Fold::Crystal, scale: 1.7142465, offset: [0.9668369, 0.5835005], axis: [-0.7717291, -0.4999113, -0.18731749], angle: 0.39777943, near: [-0.650685, 0.40161532, -0.26317132], cycle: 4 },
    Trip { fold: Fold::Crystal, scale: 1.6020643, offset: [0.963834, 0.63677526], axis: [0.7980454, 0.28768873, 0.35985267], angle: 0.54706365, near: [-0.40859988, -0.13606517, 0.26748565], cycle: 4 },
    Trip { fold: Fold::Crystal, scale: 1.6577061, offset: [0.54458416, 0.60843694], axis: [0.8904977, 0.5149245, -0.16832018], angle: 0.5237617, near: [-0.38413668, -0.03397841, 0.35345352], cycle: 4 },
    Trip { fold: Fold::Crystal, scale: 1.6225631, offset: [0.88244593, 0.52523786], axis: [-0.43578792, -0.94128907, -0.37988806], angle: 0.53942955, near: [-0.105829194, -0.4040496, 0.1481407], cycle: 4 },
    Trip { fold: Fold::Crystal, scale: 1.7865024, offset: [0.84308577, 0.5215599], axis: [-0.7656541, -0.62734103, -0.44552255], angle: 0.5784434, near: [-0.06731681, -0.4918525, 0.25865164], cycle: 2 },
    Trip { fold: Fold::Crystal, scale: 1.6577666, offset: [0.6099019, 0.3674823], axis: [-0.5896667, -0.41597497, -0.64282215], angle: 0.52111894, near: [0.29516327, -0.07823932, 0.19865744], cycle: 4 },
    Trip { fold: Fold::Crystal, scale: 1.791814, offset: [0.94991904, 0.7200694], axis: [-0.9374881, -0.55908895, -0.12997389], angle: 0.40274122, near: [-0.5356469, 0.39061102, -0.17796336], cycle: 2 },
    Trip { fold: Fold::Crystal, scale: 1.8571483, offset: [0.5684031, 0.6405012], axis: [-0.8390354, -0.1223017, -0.59895456], angle: 0.27335727, near: [0.53994465, -0.36598998, 0.10893757], cycle: 3 },
    Trip { fold: Fold::Crystal, scale: 1.7949262, offset: [0.6039033, 0.784755], axis: [-0.8941548, -0.691985, -0.008393884], angle: 0.25906876, near: [0.326889, -0.68693936, 0.19805036], cycle: 3 },
];

/// Distance caméra-centre la plus grande avant échange avec la jumelle.
pub const FAR: f32 = 0.04;

pub struct Dive {
    pub trip: Trip,
    turn: M3,
    /// Tours de calcul nécessaires pour un détail plus fin qu'un pixel.
    pub steps: u32,
    seed: V3,
    time: f32,
    pub shape: Shape,
    pub center: V3,
    /// Distance au centre, direction depuis le centre, haut de l'image.
    pub r: f32,
    dir: V3,
    up: V3,
    vel: V3,
    pub cam: Camera,
    pub prev: Camera,
    /// Espace libre autour de la caméra, rapporté à sa distance au centre.
    pub clearance: f32,
    /// Nombre d'échanges faits (essais).
    pub laps: u32,
}

impl Dive {
    pub fn new(trip: Trip, rng: &mut Rng) -> Option<Self> {
        let seed = [rng.unit(), rng.unit(), rng.unit()];
        let time = rng.unit() * 200.0;
        let shape = trip.shape(seed, time);
        let (center, turn) = shape.anchor(trip.near, trip.cycle)?;
        let smallest = FAR / trip.scale.powi(trip.cycle as i32);
        let zero = Camera { pos: [0.0; 3], right: [0.0; 3], up: [0.0; 3], fwd: [0.0; 3] };
        let mut d = Self {
            trip,
            turn,
            steps: ((1200.0 / smallest).ln() / trip.scale.ln()).ceil() as u32,
            seed,
            time,
            center,
            shape,
            r: FAR,
            dir: [0.0, 0.0, 1.0],
            up: [0.0, 1.0, 0.0],
            vel: [0.0; 3],
            cam: zero,
            prev: zero,
            clearance: 0.0,
            laps: 0,
        };
        // Départ : la direction la plus dégagée.
        let n = 600;
        let best = (0..n)
            .map(|i| {
                let z = 1.0 - 2.0 * (i as f32 + 0.5) / n as f32;
                let a = i as f32 * 2.399_963;
                let q = (1.0 - z * z).sqrt();
                [q * a.cos(), q * a.sin(), z]
            })
            .max_by(|a, b| d.openness(*a).total_cmp(&d.openness(*b)));
        d.dir = best.unwrap_or(d.dir);
        d.up = norm(cross(d.dir, [0.3, 0.8, 0.5]));
        d.place();
        d.prev = d.cam;
        Some(d)
    }

    fn free(&self, dir: V3, at: f32) -> f32 {
        let l = self.r * at;
        self.shape.distance(add(self.center, mul(dir, l)), self.steps) / l
    }

    /// Qualité d'une direction d'approche : dégagée ici et sur la suite du trajet.
    fn openness(&self, dir: V3) -> f32 {
        [1.15, 1.0, 0.85, 0.7, 0.58, 0.47, 0.38]
            .into_iter()
            .map(|at| self.free(dir, at).min(0.30))
            .fold(f32::MAX, f32::min)
    }

    fn place(&mut self) {
        let fwd = mul(self.dir, -1.0);
        let right = norm(cross(fwd, self.up));
        self.up = cross(right, fwd);
        self.clearance = self.free(self.dir, 1.0);
        self.cam = Camera { pos: mul(self.dir, self.r), right, up: self.up, fwd };
    }

    /// `speed` : vitesse de zoom (en log par seconde) ; `roll` : rotation de l'image.
    pub fn update(&mut self, dt: f32, speed: f32, roll: f32) {
        self.prev = self.cam;
        self.time += dt * (0.5 + 2.0 * speed);
        let shape = self.trip.shape(self.seed, self.time);
        // Si l'ondulation menace le point fixe, la forme attend simplement.
        if let Some((center, turn)) = shape.anchor(self.center, self.trip.cycle) {
            (self.shape, self.center, self.turn) = (shape, center, turn);
        }

        // On glisse vers les directions dégagées, sans jamais tourner d'un coup.
        let side = norm(cross(self.dir, self.up));
        let up = cross(side, self.dir);
        let (mut pull, mut total) = ([0.0; 3], 0.0f32);
        let here = self.openness(self.dir);
        for ring in [0.10f32, 0.28, 0.55] {
            for k in 0..8 {
                let a = k as f32 * std::f32::consts::FRAC_PI_4 + ring * 7.0;
                let o = add(mul(side, a.cos()), mul(up, a.sin()));
                let gain = self.openness(norm(add(self.dir, mul(o, ring)))) - here;
                if gain > 0.0 {
                    let w = gain / (0.3 + ring);
                    pull = add(pull, mul(o, w));
                    total += w;
                }
            }
        }
        if total > 0.0 {
            pull = mul(pull, 1.0 / total);
        }
        let need = ((0.26 - here) / 0.2).clamp(0.0, 1.0);
        let want = mul(pull, 1.3 * need);
        for i in 0..3 {
            smooth_to(&mut self.vel[i], want[i], dt, 0.35);
        }
        self.dir = norm(add(self.dir, mul(self.vel, dt)));
        self.up = norm(add(self.up, mul(side, roll * dt)));
        // Passage étroit : on ralentit l'approche.
        let ease = ((here - 0.04) / 0.10).clamp(0.12, 1.0);
        self.r *= (-speed * ease * dt).exp();
        self.place();

        if self.r < FAR / self.zoom() {
            self.lap();
        }
    }

    /// Agrandissement d'un échange.
    pub fn zoom(&self) -> f32 {
        self.shape.scale.powi(self.trip.cycle as i32)
    }

    /// Part de l'image occupée par la matière, et variété des profondeurs
    /// (essais et choix des voyages).
    pub fn coverage(&self) -> (f32, f32) {
        let (mut hit, mut n, mut sum, mut sq) = (0, 0, 0.0f32, 0.0f32);
        for j in -2..=2i32 {
            for i in -4..=4i32 {
                n += 1;
                let (u, v) = (i as f32 * 0.30, j as f32 * 0.32);
                let c = &self.cam;
                let d = norm(add(c.fwd, add(mul(c.right, u), mul(c.up, v))));
                let mut t = 0.0;
                for _ in 0..70 {
                    let p = add(add(self.center, c.pos), mul(d, t * self.r));
                    let e = self.shape.distance(p, self.steps) / self.r;
                    if e < 0.004 * (t + 0.1) {
                        hit += 1;
                        sum += t.ln();
                        sq += t.ln() * t.ln();
                        break;
                    }
                    t += e;
                    if t > 4.0 {
                        break;
                    }
                }
            }
        }
        let h = hit.max(1) as f32;
        (hit as f32 / n as f32, (sq / h - (sum / h).powi(2)).max(0.0).sqrt())
    }

    /// Échange la caméra avec sa jumelle, un cran plus loin.
    fn lap(&mut self) {
        let (m, s) = (self.turn, self.zoom());
        let turn = |c: &Camera| Camera {
            pos: mul(apply(&m, c.pos), s),
            right: apply(&m, c.right),
            up: apply(&m, c.up),
            fwd: apply(&m, c.fwd),
        };
        self.prev = turn(&self.prev);
        self.cam = turn(&self.cam);
        self.dir = apply(&m, self.dir);
        self.up = apply(&m, self.up);
        self.vel = apply(&m, self.vel);
        self.r *= s;
        self.laps += 1;
    }
}

