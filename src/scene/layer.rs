//! Une couche de l'image : la scène en cours et ce qu'elle envoie au rendu.
use super::flight::{Plan, Ripple};
use super::free::{Body, Fly, Hand, Map, World};
use super::infinite::Dive;
use super::math64::{D3, offset, to64};
use super::orbit::{Camera, Orbiter, Pilot, Shape, julia_constant};
use super::slots::*;
use super::{Kind, LayerView};
use std::sync::Arc;

/// Voyage dans une fractale 2D.
pub(super) struct Flight {
    pub plan: Arc<Plan>,
    pub log_radius: f64,
    pub angle: f32,
    /// Rayon et angle de l'image précédente.
    pub prev: (f64, f32),
}

pub(super) enum Scene {
    Flight(Flight),
    Orbit {
        orbiter: Box<Orbiter>,
        prev: Camera,
    },
    Dive(Box<Dive>),
    /// Contrôle manuel, 3D et 2D.
    Fly(Box<Fly>),
    Map(Box<Map>),
}

/// De quoi refaire une plongée déjà vue.
#[derive(Clone)]
pub(super) enum Route {
    Plan(Arc<Plan>),
    Seed(f32),
    Trip(usize),
}

pub(super) struct Layer {
    pub kind: Kind,
    pub route: Route,
    pub scene: Scene,
    /// Décalage de la vue 2D à l'image précédente.
    pub shift: [f32; 2],
    pub serial: u64,
    pub color: f32,
}

/// Effets communs à toutes les scènes pour une image.
pub(super) struct Look {
    pub ripple: Ripple,
    pub pulse: f32,
    /// Décalage de la vue 2D, en demi-hauteurs d'écran.
    pub shift: [f32; 2],
}

fn row(a: [f32; 3], w: f32) -> [f32; 4] {
    [a[0], a[1], a[2], w]
}
fn camera(p: &mut Params, c: &Camera, old: &Camera, fov: f32) {
    p[EYE] = row(c.pos, 0.0);
    p[RIGHT] = row(c.right, fov);
    p[UP] = row(c.up, 0.0);
    p[AHEAD] = row(c.fwd, 0.0);
    p[OLD_EYE] = row(old.pos, 0.0);
    p[OLD_RIGHT] = row(old.right, 0.0);
    p[OLD_UP] = row(old.up, 0.0);
    p[OLD_AHEAD] = row(old.fwd, 0.0);
}

impl Layer {
    /// Avance d'une image. `drive`, `swell` : élan et respiration donnés par la musique ;
    /// `maps` : numéro de la dernière trajectoire calculée en vol libre.
    pub fn update(&mut self, dt: f32, (drive, swell): (f32, f32), pilot: &Pilot, hand: &Hand, maps: &mut u64) {
        match &mut self.scene {
            Scene::Flight(f) => {
                // Près de la fin, on freine : la suivante arrive en fondu.
                let left = (f.log_radius - super::flight::END_RADIUS.ln()).clamp(0.0, 1.0);
                f.log_radius -= (dt * (0.13 + 0.36 * drive) * pilot.speed) as f64 * left;
                f.angle += dt * (0.02 + 0.04 * swell) * pilot.speed.min(1.0);
            }
            Scene::Orbit { orbiter, .. } => orbiter.update(dt, drive, swell, pilot),
            Scene::Dive(d) => d.update(dt, 0.13 + 0.40 * drive, 0.05 + 0.05 * swell, pilot),
            Scene::Fly(f) => f.update(dt, hand),
            Scene::Map(m) => m.update(dt, hand, maps),
        }
    }

    /// Passe en contrôle manuel, à l'endroit exact où en est la scène.
    pub fn release(&mut self, time: f32) {
        let fly = |body: Body, at: D3, cam: Camera, unit: f64| {
            let mut f = Box::new(Fly::new(body, at, cam, unit));
            f.light(time);
            Scene::Fly(f)
        };
        self.scene = match &self.scene {
            Scene::Flight(f) => Scene::Map(Box::new(Map::new(f.plan.clone(), f.log_radius, f.angle, self.shift))),
            Scene::Orbit { orbiter: o, .. } => fly(Body::Orbit(o.shape, o.power, o.twist), to64(o.cam.pos), o.cam, 1.0),
            Scene::Dive(d) => {
                let at = offset(to64(d.anchor.center), to64(d.cam.pos), 1.0);
                fly(Body::Fold(World::new(d.shape)), at, d.cam, f64::from(d.r))
            }
            Scene::Fly(_) | Scene::Map(_) => return,
        };
    }

    pub fn view(&mut self, look: &Look) -> LayerView {
        let mut p = [[0.0f32; 4]; PARAMS];
        let mut plan = None;
        // Même pulsation qu'en 2D, par l'ouverture de l'objectif.
        let fov = 0.72 * (1.0 - 0.8 * look.pulse);
        match &mut self.scene {
            Scene::Flight(s) => {
                let lr = s.log_radius - look.pulse as f64;
                let radius = lr.exp();
                let level = s.plan.level(radius);
                let (dr, da) = ((lr - s.prev.0).exp() as f32, s.angle - s.prev.1);
                s.prev = (lr, s.angle);
                let reach = 2.3 + look.shift[0].hypot(look.shift[1]);
                s.plan.lay(&mut p, radius, reach.into(), &level, s.angle, look.ripple);
                p[MAP_MOVE] = [dr * da.cos(), dr * da.sin(), self.shift[0], self.shift[1]];
                (p[MAP_REF][2], p[MAP_REF][3]) = (look.shift[0], look.shift[1]);
                self.shift = look.shift;
                plan = Some(s.plan.clone());
            }
            Scene::Orbit { orbiter, prev } => {
                camera(&mut p, &orbiter.cam, prev, fov);
                *prev = orbiter.cam;
                p[ORIGIN] = [0.0, 0.0, 0.0, 1.0];
                p[FORM] = [orbiter.power, orbiter.twist, 0.0, 1.0];
                if orbiter.shape == Shape::Julia {
                    p[JULIA] = julia_constant(orbiter.power, orbiter.twist);
                }
            }
            Scene::Dive(d) => {
                camera(&mut p, &d.cam, &d.prev, fov);
                p[AHEAD][3] = 1.0;
                let a = &d.anchor;
                p[ORIGIN] = row(a.center, d.r);
                p[FORM] = [d.shape.scale, a.cycle as f32, 0.0, 0.0];
                d.shape.fill(&mut p);
                for (line, stop) in p[STOPS..].iter_mut().zip(a.stops) {
                    *line = row(stop, 9e-4);
                }
            }
            Scene::Fly(f) => f.fill(&mut p, fov),
            Scene::Map(m) => {
                m.fill(&mut p, look.ripple, look.pulse);
                plan = Some(m.plan.clone());
            }
        }
        LayerView { serial: self.serial, kind: self.kind, color_offset: self.color, params: p, plan }
    }
}
