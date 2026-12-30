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
}
/// Taille ramenant la Mandelbox à celle du Mandelbulb.
pub const BOX_SIZE: f32 = 2.6;

impl Shape {
    /// `a` : puissance du bulbe ou échelle de la boîte. `b` : torsion ou rayon de pliage.
    pub fn distance(self, p: V3, a: f32, b: f32, iters: u32) -> f32 {
        match self {
            Shape::Bulb => distance(p, a, b, iters),
            Shape::Box => box_distance(mul(p, BOX_SIZE), a, b, iters) / BOX_SIZE,
        }
    }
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
            power: if shape == Shape::Bulb { 8.0 } else { -1.6 },
            twist: if shape == Shape::Bulb { 0.0 } else { 0.25 },
            cam: Camera { pos: [2.2, 0.0, 0.0], right: [0.0; 3], up: [0.0; 3], fwd: [0.0; 3] },
            clearance: 1.0,
            hurry: 0.0,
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

    /// Point regardé et rayon de vol souhaité.
    fn target(&self) -> (V3, f32) {
        // Relief le plus haut sur et devant la trajectoire.
        let mut top = 0.0f32;
        for k in 0..10 {
            let a = self.az - 0.10 + k as f32 * 0.06;
            for side in [-0.09, 0.0, 0.09] {
                top = top.max(self.surface(dir(a, elevation(a) + side)));
            }
        }
        // Alternance lente de vols rasants et de vues d'ensemble.
        let s = 0.5 + 0.5 * (self.path * 0.11).sin();
        let alt = 0.17 + 0.55 * s * s * s;
        let ahead = self.az + 0.62;
        let look = mul(dir(ahead, elevation(ahead) * 0.8), 0.80 - 0.6 * (alt - 0.17).min(1.0));
        (look, top + alt)
    }

    fn place(&mut self) {
        let d = dir(self.az, elevation(self.az));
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
    }

    /// `drive` accélère le vol, `deform` (-1..1) plie la forme.
    pub fn update(&mut self, dt: f32, drive: f32, deform: f32) {
        let speed = 0.045 + 0.13 * drive;
        // Plus près du relief, on tourne moins vite : vitesse apparente régulière.
        let near = ((self.radius.x - 0.9) / 1.0).clamp(0.45, 1.3);
        self.az = (self.az + dt * speed * near) % (TAU * 100.0);
        self.path += dt * (0.6 + 0.9 * drive);
        let slow = (self.path * 0.045).sin();
        let (want, twist) = match self.shape {
            Shape::Bulb => (8.0 + 1.1 * slow + 0.9 * deform, 0.35 * (self.path * 0.03).sin() * PI / 2.0),
            Shape::Box => (-1.62 - 0.14 * slow - 0.06 * deform, 0.25 + 0.06 * (self.path * 0.03).sin()),
        };
        smooth_to(&mut self.power, want, dt, 0.9);
        self.twist = twist;
        let (look, r) = self.target();
        // Répulsion progressive : on s'écarte bien avant le garde-fou de `place`.
        let push = (0.16 - self.clearance).max(0.0);
        let r = r + 4.0 * push;
        smooth_to(&mut self.hurry, (push * 12.0).min(1.0), dt, 0.15);
        self.radius.step(r, dt, 1.7 - 1.1 * self.hurry);
        for i in 0..3 {
            self.look[i].step(look[i], dt, 1.2);
        }
        self.place();
    }
}
