//! Survol d'un volume (Mandelbulb, Mandelbox) : même calcul de distance que le GPU,
//! pour que la caméra longe le relief sans jamais entrer dedans.
use super::{Spring, smooth_to};
use std::f32::consts::{PI, TAU};

pub type V3 = [f32; 3];
pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn mul(a: V3, s: f32) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
pub fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn norm(a: V3) -> V3 {
    mul(a, 1.0 / dot(a, a).sqrt().max(1e-9))
}
pub fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Bulb,
    Box,
    /// Julia en quatre dimensions, dont on voit une tranche.
    Julia,
}
/// Taille ramenant la Mandelbox à celle du Mandelbulb.
pub const BOX_SIZE: f32 = 2.6;

impl Shape {
    /// `a` : puissance du bulbe ou échelle de la boîte. `b` : torsion ou rayon de pliage.
    pub fn distance(self, p: V3, a: f32, b: f32, iters: u32) -> f32 {
        match self {
            Shape::Bulb => distance(p, a, b, iters),
            Shape::Box => box_distance(mul(p, BOX_SIZE), a, b, iters) / BOX_SIZE,
            Shape::Julia => julia_distance(p, julia_constant(a, b), iters + 2),
        }
    }
}

const JULIAS: [[f32; 4]; 5] = [
    [-0.291, -0.399, 0.339, 0.437],
    [-0.200, 0.600, 0.200, 0.200],
    [-0.213, -0.041, -0.563, -0.560],
    [-0.125, -0.256, 0.847, 0.090],
    [-0.450, -0.447, 0.181, 0.306],
];
/// Constante de la Julia numéro `which`, qui ondule avec `phase`.
pub fn julia_constant(phase: f32, which: f32) -> [f32; 4] {
    let mut c = JULIAS[which as usize % JULIAS.len()];
    for (i, v) in c.iter_mut().enumerate() {
        *v += 0.035 * (phase * (1.0 + 0.37 * i as f32) + i as f32 * 1.9).sin();
    }
    c
}
/// Distance estimée à la Julia 3D (identique à `julia.wgsl`).
fn julia_distance(p: V3, c: [f32; 4], iters: u32) -> f32 {
    let mut q = [p[0], p[1], p[2], 0.0];
    let len2 = |q: [f32; 4]| q.iter().map(|v| v * v).sum::<f32>();
    let (mut d2, mut r2) = (1.0f32, len2(q));
    for _ in 0..iters {
        d2 *= 4.0 * r2;
        let w = 2.0 * q[0];
        q = [
            q[0] * q[0] - q[1] * q[1] - q[2] * q[2] - q[3] * q[3] + c[0],
            w * q[1] + c[1],
            w * q[2] + c[2],
            w * q[3] + c[3],
        ];
        r2 = len2(q);
        if r2 > 64.0 {
            break;
        }
    }
    0.25 * r2.max(1e-9).ln() * (r2 / d2.max(1e-12)).sqrt()
}
/// Distance estimée à la Mandelbox (identique à `box.wgsl`).
fn box_distance(q: V3, scale: f32, inner: f32, iters: u32) -> f32 {
    let (mut z, mut dr) = (q, 1.0f32);
    for _ in 0..iters {
        z = z.map(|v| v.clamp(-1.0, 1.0) * 2.0 - v);
        let k = 1.0 / dot(z, z).clamp(inner, 1.0);
        z = add(mul(z, k * scale), q);
        dr = dr * k * scale.abs() + 1.0;
    }
    0.8 * (dot(z, z).sqrt() - (scale.abs() - 1.0)) / dr
}

/// Distance estimée au Mandelbulb (identique à `bulb.wgsl`).
pub fn distance(p: V3, power: f32, twist: f32, iters: u32) -> f32 {
    let (mut z, mut dr, mut r) = (p, 1.0f32, 0.0f32);
    for _ in 0..iters {
        r = dot(z, z).sqrt();
        if r > 2.0 {
            break;
        }
        let theta = (z[2] / r.max(1e-9)).clamp(-1.0, 1.0).acos() * power + twist;
        let phi = z[1].atan2(z[0]) * power + twist;
        dr = r.powf(power - 1.0) * power * dr + 1.0;
        let zr = r.powf(power);
        z = add(mul([theta.sin() * phi.cos(), theta.sin() * phi.sin(), theta.cos()], zr), p);
    }
    0.5 * r.max(1e-9).ln() * r / dr
}

fn dir(az: f32, el: f32) -> V3 {
    [el.cos() * az.cos(), el.cos() * az.sin(), el.sin()]
}
fn elevation(az: f32) -> f32 {
    0.62 * (az * 0.53).sin() + 0.25 * (az * 0.31 + 1.7).sin()
}

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub pos: V3,
    pub right: V3,
    pub up: V3,
    pub fwd: V3,
}

impl Camera {
    /// Tourne le regard vers la droite et vers le haut (radians).
    pub fn glance(&mut self, look: [f32; 2]) {
        let ((s, c), (v, h)) = (look[0].sin_cos(), look[1].sin_cos());
        let fwd = add(mul(self.fwd, c), mul(self.right, s));
        self.right = add(mul(self.right, c), mul(self.fwd, -s));
        self.fwd = norm(add(mul(fwd, h), mul(self.up, v)));
        self.up = cross(self.right, self.fwd);
    }
}

/// Ce que demande le pilote : direction du regard (droite, haut, de -1 à 1) et vitesse.
#[derive(Clone, Copy, Debug)]
pub struct Pilot {
    pub steer: [f32; 2],
    pub speed: f32,
}
impl Default for Pilot {
    fn default() -> Self {
        Self { steer: [0.0; 2], speed: 1.0 }
    }
}
/// Angle du regard quand on pilote à fond.
pub const GLANCE: f32 = 0.28;

pub struct Orbiter {
    pub shape: Shape,
    az: f32,
    path: f32,
    radius: Spring,
    look: [Spring; 3],
    pub power: f32,
    pub twist: f32,
    pub cam: Camera,
    pub clearance: f32,
    hurry: f32,
    /// Écarts demandés par le pilote : de côté et en hauteur.
    drift: [f32; 2],
    glance: [f32; 2],
}

pub const CLEARANCE: f32 = 0.035;

impl Orbiter {
    pub fn new(shape: Shape, seed: f32) -> Self {
        let az = seed * TAU;
        let mut b = Self {
            shape,
            az,
            path: seed * 100.0,
            radius: Spring::at(2.2),
            look: [Spring::at(0.0), Spring::at(0.0), Spring::at(0.0)],
            power: match shape {
                Shape::Bulb => 8.0,
                Shape::Box => -1.6,
                Shape::Julia => 0.0,
            },
            twist: match shape {
                Shape::Bulb => 0.0,
                Shape::Box => 0.25,
                Shape::Julia => (seed * 997.0).floor() % JULIAS.len() as f32,
            },
            cam: Camera { pos: [2.2, 0.0, 0.0], right: [0.0; 3], up: [0.0; 3], fwd: [0.0; 3] },
            clearance: 1.0,
            hurry: 0.0,
            drift: [0.0; 2],
            glance: [0.0; 2],
        };
        let (l, _) = b.target();
        for i in 0..3 {
            b.look[i] = Spring::at(l[i]);
        }
        b.place();
        b
    }

    /// Rayon de la surface dans une direction (relief simplifié : vol plus doux).
    fn surface(&self, d: V3) -> f32 {
        let mut r = 1.8;
        for _ in 0..40 {
            let e = self.shape.distance(mul(d, r), self.power, self.twist, 5);
            if e < 0.004 {
                break;
            }
            r -= e;
            if r < 0.3 {
                break;
            }
        }
        r
    }

    fn elevation(&self, az: f32) -> f32 {
        (elevation(az) + self.drift[0]).clamp(-1.25, 1.25)
    }

    /// Point regardé et rayon de vol souhaité.
    fn target(&self) -> (V3, f32) {
        // Relief le plus haut sur et devant la trajectoire.
        let mut top = 0.0f32;
        for k in 0..10 {
            let a = self.az - 0.10 + k as f32 * 0.06;
            for side in [-0.09, 0.0, 0.09] {
                top = top.max(self.surface(dir(a, self.elevation(a) + side)));
            }
        }
        // Alternance lente de vols rasants et de vues d'ensemble.
        let s = 0.5 + 0.5 * (self.path * 0.11).sin();
        let alt = (0.17 + 0.55 * s * s * s + self.drift[1]).max(0.12);
        let ahead = self.az + 0.62;
        let look = mul(
            dir(ahead, self.elevation(ahead) * 0.8),
            if self.shape == Shape::Julia { 0.15 } else { 0.80 - 0.6 * (alt - 0.17).min(1.0) },
        );
        (look, top + alt)
    }

    fn place(&mut self) {
        let d = dir(self.az, self.elevation(self.az));
        let mut r = self.radius.x;
        // Garde-fou : quoi qu'il arrive, on reste hors de la matière.
        for _ in 0..24 {
            self.clearance = self.shape.distance(mul(d, r), self.power, self.twist, 9);
            if self.clearance >= CLEARANCE {
                break;
            }
            r += (CLEARANCE - self.clearance).max(0.004);
        }
        self.radius.x = r;
        let pos = mul(d, r);
        let look = [self.look[0].x, self.look[1].x, self.look[2].x];
        let fwd = norm(add(look, mul(pos, -1.0)));
        let right = norm(cross(fwd, d));
        self.cam = Camera { pos, right, up: cross(right, fwd), fwd };
        self.cam.glance(self.glance);
    }

    /// `drive` accélère le vol, `deform` (-1..1) plie la forme.
    pub fn update(&mut self, dt: f32, drive: f32, deform: f32, pilot: &Pilot) {
        let speed = (0.045 + 0.13 * drive) * pilot.speed;
        // En vol, la droite est vers le bas de la sphère. Lâché, on revient doucement.
        let [x, y] = pilot.steer;
        self.drift[0] = (self.drift[0] - 0.30 * x * dt).clamp(-0.9, 0.9);
        self.drift[1] = (self.drift[1] + 0.35 * y * dt).clamp(-0.3, 0.9);
        for (d, s) in self.drift.iter_mut().zip([x, y]) {
            smooth_to(d, 0.0, dt * (1.0 - s.abs()).max(0.0), 14.0);
        }
        self.glance = [x * GLANCE, y * GLANCE];
        // Plus près du relief, on tourne moins vite : vitesse apparente régulière.
        let near = ((self.radius.x - 0.9) / 1.0).clamp(0.45, 1.3);
        self.az = (self.az + dt * speed * near) % (TAU * 100.0);
        self.path += dt * (0.6 + 0.9 * drive);
        let slow = (self.path * 0.045).sin();
        let (want, twist) = match self.shape {
            Shape::Bulb => (8.0 + 1.1 * slow + 0.9 * deform, 0.35 * (self.path * 0.03).sin() * PI / 2.0),
            Shape::Julia => (self.path * 0.12 + 0.5 * deform, self.twist),
            Shape::Box => (-1.62 - 0.14 * slow - 0.06 * deform, 0.25 + 0.06 * (self.path * 0.03).sin()),
        };
        smooth_to(&mut self.power, want, dt, 0.9);
        self.twist = twist;
        let (look, r) = self.target();
        // Répulsion progressive : on s'écarte bien avant le garde-fou de `place`.
        let hand = x.abs().max(y.abs()).max(pilot.speed - 1.0).clamp(0.0, 1.0);
        let push = (0.16 + 0.08 * hand - self.clearance).max(0.0);
        let r = r + 4.0 * push;
        smooth_to(&mut self.hurry, (push * 12.0).min(1.0), dt, 0.15);
        self.radius.step(r, dt, 1.7 - 1.1 * self.hurry);
        for i in 0..3 {
            self.look[i].step(look[i], dt, 1.2);
        }
        self.place();
    }
}
