//! Zooms sans fin. La forme est bâtie en repliant l'espace puis en l'agrandissant,
//! encore et encore : autour d'un certain point fixe, elle est exactement sa propre
//! copie agrandie. Quand la caméra s'est rapprochée d'un cran, on la remplace par
//! sa jumelle un cran plus loin : rien ne change à l'image, et le zoom ne finit jamais.
use super::folds::{Anchor, Shape, Trip, apply};
use super::orbit::{Camera, GLANCE, Pilot, V3, add, cross, mul, norm};
use super::{Rng, smooth_to};

/// Espace libre minimal devant la caméra, rapporté à sa distance au centre.
const SAFE: f32 = 0.06;

pub struct Dive {
    pub trip: Trip,
    seed: V3,
    time: f32,
    pub shape: Shape,
    pub anchor: Anchor,
    /// Distance au centre juste après un échange.
    pub far: f32,
    /// Distance au centre, direction depuis le centre, haut de l'image.
    pub r: f32,
    dir: V3,
    up: V3,
    vel: V3,
    glance: [f32; 2],
    /// Monte de 0 à 1 quand la caméra est bloquée : elle recule et cherche plus loin.
    stuck: f32,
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
        let anchor = shape.anchor(trip.near, trip.cycle)?;
        let far = if trip.fold.inversive() { 4e-4 } else { 0.04 };
        let zero = Camera { pos: [0.0; 3], right: [0.0; 3], up: [0.0; 3], fwd: [0.0; 3] };
        let mut d = Self {
            trip,
            seed,
            time,
            anchor,
            far,
            shape,
            r: far,
            dir: [0.0, 0.0, 1.0],
            up: [0.0, 1.0, 0.0],
            vel: [0.0; 3],
            glance: [0.0; 2],
            stuck: 0.0,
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
        self.shape.distance(&self.anchor, mul(dir, l), self.r) / l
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
        self.cam.glance(self.glance);
    }

    /// `speed` : vitesse de zoom (en log par seconde) ; `roll` : rotation de l'image.
    pub fn update(&mut self, dt: f32, speed: f32, roll: f32, pilot: &Pilot) {
        self.prev = self.cam;
        self.time += dt * (0.5 + 2.0 * speed);
        let shape = self.trip.shape(self.seed, self.time);
        // Si l'ondulation menace le point fixe, la forme attend simplement.
        if let Some(a) = shape.anchor(self.anchor.center, self.trip.cycle) {
            (self.shape, self.anchor) = (shape, a);
        }

        // On glisse vers les directions dégagées, sans jamais tourner d'un coup.
        let side = norm(cross(self.dir, self.up));
        let up = cross(side, self.dir);
        let (mut pull, mut total) = ([0.0; 3], 0.0f32);
        let here = self.openness(self.dir);
        let rings = [0.10f32, 0.28, 0.55, 0.9, 1.3];
        for &ring in &rings[..if self.stuck > 0.3 { 5 } else { 3 }] {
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
        let mut want = mul(pull, 1.3 * need);
        // Pilotage : on tourne autour du but, sauf vers la matière.
        let [x, y] = pilot.steer;
        let push = x.hypot(y).min(1.0);
        if push > 0.01 {
            let o = norm(add(mul(side, -x), mul(up, y)));
            let room = [0.08f32, 0.2].map(|a| self.openness(norm(add(self.dir, mul(o, a)))));
            let free = ((room[0].min(room[1]) - 0.12) / 0.10).clamp(0.0, 1.0) * (1.0 - self.stuck);
            want = add(want, mul(o, 0.45 * push * free));
        }
        self.glance = [x * GLANCE, y * GLANCE];
        for i in 0..3 {
            smooth_to(&mut self.vel[i], want[i], dt, 0.35);
        }
        let turned = norm(add(self.dir, mul(self.vel, dt)));
        // Garde-fou : près de la matière, seul un mouvement qui en éloigne est permis.
        let (now, then) = (self.free(self.dir, 1.0), self.free(turned, 1.0));
        if then >= SAFE || then >= now {
            self.dir = turned;
        } else {
            self.vel = mul(self.vel, 0.5);
        }
        self.up = norm(add(self.up, mul(side, roll * pilot.speed.min(1.0) * dt)));
        // Passage étroit : on ralentit l'approche.
        let ease = ((here - 0.04) / 0.10).clamp(0.12, 1.0);
        // La vitesse ajoutée par le pilote demande plus de place.
        let extra = (pilot.speed - 1.0).max(0.0) * ((here - 0.12) / 0.12).clamp(0.0, 1.0);
        let step = (-speed * (pilot.speed.min(1.0) + extra) * ease * dt).exp();
        if self.free(self.dir, step) * step >= SAFE.min(self.free(self.dir, 1.0)) {
            self.r *= step;
            smooth_to(&mut self.stuck, 0.0, dt, 2.5);
        } else {
            smooth_to(&mut self.stuck, 1.0, dt, 0.5);
        }
        // Reculer suit un chemin déjà libre.
        let back = (0.35 * self.stuck * dt).exp();
        if self.stuck > 0.3 && self.r < 1.1 * self.far && self.free(self.dir, back) >= self.free(self.dir, 1.0) {
            self.r *= back * back;
        }
        self.place();

        if self.r < self.far / self.zoom() {
            self.lap();
        }
    }

    /// Agrandissement d'un échange.
    pub fn zoom(&self) -> f32 {
        self.anchor.zoom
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
                    let p = add(c.pos, mul(d, t * self.r));
                    let e = self.shape.distance(&self.anchor, p, self.r) / self.r;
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

    /// Part de rayons voisins qui tombent sur des profondeurs nettement différentes
    /// (choix des voyages).
    pub fn ruggedness(&self) -> f32 {
        let (mut jumps, mut last) = (0, 0.0f32);
        for i in 0..240 {
            let (row, col) = (i / 40, i % 40);
            let (u, v) = (col as f32 * 0.06 - 1.2, row as f32 * 0.25 - 0.62);
            let c = &self.cam;
            let d = norm(add(c.fwd, add(mul(c.right, u), mul(c.up, v))));
            let mut t = 0.0f32;
            for _ in 0..90 {
                let p = add(c.pos, mul(d, t * self.r));
                let e = self.shape.distance(&self.anchor, p, self.r) / self.r;
                t += e;
                if e < 0.002 * (t + 0.1) || t > 4.0 {
                    break;
                }
            }
            jumps += (col > 0 && ((t / last).ln().abs() > 0.05)) as u32;
            last = t.max(1e-3);
        }
        jumps as f32 / 234.0
    }

    /// Échange la caméra avec sa jumelle, un cran plus loin.
    fn lap(&mut self) {
        let (m, s) = (self.anchor.turn, self.zoom());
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

