//! Mise en scène : transforme les mesures musicales en mouvements lissés.
//! Ne connaît ni la source audio ni la carte graphique.
pub mod bulb;
pub mod dd;
#[cfg(test)]
mod diag;
pub mod flight;
pub mod palette;

use crate::analysis::Features;
use bulb::Bulb;
use flight::{END_RADIUS, Plan};
use palette::{PALETTES, Palette};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, sync_channel};

pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E3779B97F4A7C15) | 1)
    }
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
    pub fn below(&mut self, n: usize) -> usize {
        ((self.next() >> 32) % n as u64) as usize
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

struct Flight {
    plan: Arc<Plan>,
    log_radius: f64,
    angle: f32,
    prev: (f64, f32),
}

enum Scene {
    Mandelbrot(Flight),
    Mandelbulb { bulb: Box<Bulb>, prev: bulb::Camera, age: f32 },
}

struct Layer {
    scene: Scene,
    serial: u64,
    color: f32,
}

/// Ce que le rendu doit dessiner pour une image d'une couche.
pub struct LayerView {
    /// Change quand la couche montre une autre scène : l'historique est alors oublié.
    pub serial: u64,
    pub kind: Kind,
    pub color_offset: f32,
    pub params: [[f32; 4]; 10],
    pub plan: Option<Arc<Plan>>,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Mandelbrot = 0,
    Mandelbulb = 1,
}

pub struct View {
    pub layers: [Option<LayerView>; 2],
    /// 0 = couche 0 seule, 1 = couche 1 seule.
    pub mix: f32,
    pub palette: Palette,
    /// graves, médiums, aigus, accent (lissés, intensité comprise)
    pub music: [f32; 4],
    pub ring: [f32; 2],
    pub time: f32,
    pub soft: bool,
}

pub struct Director {
    layers: [Option<Layer>; 2],
    current: usize,
    transition: Option<f32>,
    pending: Option<f32>,
    pending_kind: Option<Kind>,
    plans: Receiver<Plan>,
    rng: Rng,
    serial: u64,
    time: f32,
    bass: Spring,
    mid: Spring,
    treble: Spring,
    drive: Spring,
    swell: Spring,
    ring: [f32; 2],
    seen: (u32, u32),
    palette: usize,
    shown: Palette,
    pub intensity: f32,
    pub soft: bool,
}

const FADE: f32 = 3.2;

impl Director {
    pub fn new(seed: u64) -> Self {
        let (tx, plans) = sync_channel(2);
        // Deux destinations toujours prêtes d'avance, calculées hors de l'image.
        std::thread::Builder::new()
            .name("destinations".into())
            .spawn(move || {
                let mut rng = Rng::new(seed ^ 0xA5A5);
                for id in 1.. {
                    if tx.send(flight::search(&mut rng, id)).is_err() {
                        return;
                    }
                }
            })
            .expect("fil de calcul");
        let mut d = Self {
            layers: [None, None],
            current: 0,
            transition: None,
            pending: None,
            pending_kind: None,
            plans,
            rng: Rng::new(seed),
            serial: 0,
            time: 0.0,
            bass: Spring::at(0.0),
            mid: Spring::at(0.0),
            treble: Spring::at(0.0),
            drive: Spring::at(0.0),
            swell: Spring::at(0.0),
            ring: [9.0, 0.0],
            seen: (0, 0),
            palette: 0,
            shown: PALETTES[0],
            intensity: 1.0,
            soft: false,
        };
        d.layers[0] = d.make(Kind::Mandelbrot, true);
        d
    }

    fn make(&mut self, kind: Kind, wait: bool) -> Option<Layer> {
        let scene = match kind {
            Kind::Mandelbrot => {
                let plan =
                    if wait { self.plans.recv().ok()? } else { self.plans.try_recv().ok()? };
                let r = plan.start_radius.ln();
                let angle = self.rng.unit() * std::f32::consts::TAU;
                Scene::Mandelbrot(Flight {
                    plan: Arc::new(plan),
                    log_radius: r,
                    angle,
                    prev: (r, angle),
                })
            }
            Kind::Mandelbulb => {
                let bulb = Box::new(Bulb::new(self.rng.unit()));
                let prev = bulb.cam;
                Scene::Mandelbulb { bulb, prev, age: 0.0 }
            }
        };
        self.serial += 1;
        Some(Layer { scene, serial: self.serial, color: self.rng.unit() })
    }

    pub fn kind(&self) -> Kind {
        match self.layers[self.current].as_ref().map(|l| &l.scene) {
            Some(Scene::Mandelbulb { .. }) => Kind::Mandelbulb,
            _ => Kind::Mandelbrot,
        }
    }
    pub fn palette_name(&self) -> &'static str {
        PALETTES[self.palette].name
    }
    pub fn next_palette(&mut self) {
        self.palette = (self.palette + 1) % PALETTES.len();
    }
    /// Rayon actuel du zoom 2D, pour l'affichage des mesures.
    pub fn radius(&self) -> Option<f64> {
        match &self.layers[self.current].as_ref()?.scene {
            Scene::Mandelbrot(f) => Some(f.log_radius.exp()),
            _ => None,
        }
    }
    pub fn clearance(&self) -> Option<f32> {
        match &self.layers[self.current].as_ref()?.scene {
            Scene::Mandelbulb { bulb, .. } => Some(bulb.clearance),
            _ => None,
        }
    }
    /// Demande l'autre fractale, au plus tôt (touche Espace).
    pub fn switch(&mut self) {
        let other = match self.kind() {
            Kind::Mandelbrot => Kind::Mandelbulb,
            Kind::Mandelbulb => Kind::Mandelbrot,
        };
        self.request(other, 0.0);
    }
    fn request(&mut self, kind: Kind, patience: f32) {
        if self.transition.is_none() && self.pending.is_none() {
            self.pending = Some(patience);
            self.pending_kind = Some(kind);
        }
    }

    pub fn update(&mut self, dt: f32, f: &Features) -> View {
        let dt = dt.clamp(0.0, 0.1);
        self.time = (self.time + dt) % 7200.0;
        let k = self.intensity * if self.soft { 0.45 } else { 1.0 };

        // Les mouvements passent par des ressorts ; la lumière peut être plus vive.
        self.bass.step(f.bass * k, dt, 0.11);
        self.mid.step(f.mid * k, dt, 0.5);
        self.treble.step(f.treble * k, dt, 0.09);
        self.drive.step((0.75 * f.bass + 0.5 * f.energy * f.presence) * k, dt, 0.7);
        let signed = (f.mid - 0.45) * 2.0 * f.presence * k;
        self.swell.step(signed, dt, 0.9);

        if f.onsets != self.seen.0 {
            self.seen.0 = f.onsets;
            if f.onset_strength > 0.6 && self.ring[0] > 0.55 {
                self.ring = [0.0, f.onset_strength * k];
            }
        }
        self.ring[0] += dt * 1.5;

        if f.surges != self.seen.1 {
            self.seen.1 = f.surges;
            let other = match self.kind() {
                Kind::Mandelbrot => Kind::Mandelbulb,
                Kind::Mandelbulb => Kind::Mandelbrot,
            };
            // Attend le prochain battement, une seconde au plus.
            self.request(other, 1.0);
        }

        let (drive, swell, bass) = (self.drive.x, self.swell.x, self.bass.x);
        for l in self.layers.iter_mut().flatten() {
            l.color = (l.color + dt * (0.012 + 0.03 * drive)).fract();
            match &mut l.scene {
                Scene::Mandelbrot(s) => {
                    // Près de la fin, on freine : la suivante arrive en fondu.
                    let left = (s.log_radius - END_RADIUS.ln()).clamp(0.0, 1.0);
                    s.log_radius -= (dt * (0.13 + 0.34 * drive)) as f64 * left;
                    s.angle += dt * (0.02 + 0.05 * swell);
                }
                Scene::Mandelbulb { bulb, age, .. } => {
                    *age += dt;
                    bulb.update(dt, drive, swell);
                }
            }
        }

        // Fin naturelle d'une scène.
        let ending = match self.layers[self.current].as_ref().map(|l| &l.scene) {
            Some(Scene::Mandelbrot(s)) => (s.log_radius < END_RADIUS.ln() + 2.5).then_some(Kind::Mandelbulb),
            Some(Scene::Mandelbulb { age, .. }) => (*age > 70.0).then_some(Kind::Mandelbrot),
            None => Some(Kind::Mandelbulb),
        };
        if let Some(k) = ending {
            self.request(k, 0.5);
        }
        if let Some(p) = &mut self.pending {
            *p -= dt;
            let on_beat = f.tempo_conf > 0.4 && f.beat_phase < 0.08;
            if *p <= 0.0 || on_beat {
                let kind = self.pending_kind.unwrap_or(Kind::Mandelbulb);
                // Si aucune destination n'est prête, on réessaie à l'image suivante.
                if let Some(l) = self.make(kind, false) {
                    self.layers[1 - self.current] = Some(l);
                    self.transition = Some(0.0);
                    self.pending = None;
                }
            }
        }
        let mut mix = self.current as f32;
        if let Some(t) = &mut self.transition {
            *t += dt / FADE;
            let e = t.clamp(0.0, 1.0);
            let e = e * e * (3.0 - 2.0 * e);
            mix = if self.current == 0 { e } else { 1.0 - e };
            if *t >= 1.0 {
                self.layers[self.current] = None;
                self.current = 1 - self.current;
                self.transition = None;
                mix = self.current as f32;
            }
        }
        self.shown.approach(&PALETTES[self.palette], 1.0 - (-dt / 0.8).exp());

        let warp = 0.05 * self.mid.x;
        let phase = self.time * 0.35;
        // Pulsation : la vue avance sur les graves puis revient.
        let pulse = (-0.075 * bass) as f64;
        let layers = [0, 1].map(|i| {
            self.layers[i].as_mut().map(|l| match &mut l.scene {
                Scene::Mandelbrot(s) => {
                    let lr = s.log_radius + pulse;
                    let radius = lr.exp();
                    let level = s.plan.level(radius);
                    let skip = s.plan.skip(radius, 2.3);
                    let (dr, da) = ((lr - s.prev.0).exp() as f32, s.angle - s.prev.1);
                    s.prev = (lr, s.angle);
                    let v = |a: [f64; 2], b: [f64; 2]| [a[0] as f32, a[1] as f32, b[0] as f32, b[1] as f32];
                    let mut p = [[0.0; 4]; 10];
                    p[0] = [radius as f32, s.angle.cos(), s.angle.sin(), warp];
                    p[1] = [level.max_iter, s.plan.orbit.len() as f32, skip.n as f32, phase];
                    p[2] = v(skip.a, skip.b);
                    p[3] = v(skip.c, [level.lo as f64, level.hi as f64]);
                    p[4] = [dr * da.cos(), dr * da.sin(), 0.0, 0.0];
                    LayerView {
                        serial: l.serial,
                        kind: Kind::Mandelbrot,
                        color_offset: l.color,
                        params: p,
                        plan: Some(s.plan.clone()),
                    }
                }
                Scene::Mandelbulb { bulb, prev, .. } => {
                    let c = bulb.cam;
                    let e = |a: [f32; 3], w: f32| [a[0], a[1], a[2], w];
                    // Même pulsation qu'en 2D, par l'ouverture de l'objectif.
                    let fov = 0.72 * (1.0 - 0.06 * bass);
                    let p = [
                        e(c.pos, bulb.power),
                        e(c.right, fov),
                        e(c.up, bulb.twist),
                        e(c.fwd, 0.0),
                        e(prev.pos, 0.0),
                        e(prev.right, 0.0),
                        e(prev.up, 0.0),
                        e(prev.fwd, 0.0),
                        [0.0; 4],
                        [0.0; 4],
                    ];
                    *prev = c;
                    LayerView {
                        serial: l.serial,
                        kind: Kind::Mandelbulb,
                        color_offset: l.color,
                        params: p,
                        plan: None,
                    }
                }
            })
        });
        View {
            layers,
            mix,
            palette: self.shown,
            music: [bass, self.mid.x, self.treble.x, f.accent * k],
            ring: self.ring,
            time: self.time,
            soft: self.soft,
        }
    }
}
