//! Mise en scène : transforme les mesures musicales en mouvements lissés.
//! Ne connaît ni la source audio ni la carte graphique.
pub mod big;
pub mod dd;
#[cfg(test)]
mod diag;
pub mod flight;
pub mod folds;
pub mod free;
pub mod infinite;
pub mod orbit;
pub mod palette;
pub mod trips;

use crate::analysis::Features;
use crate::pad::{Pad, button};
use flight::{END_RADIUS, FORMULAS, Plan};
use folds::Fold;
use free::{Body, Fly, Hand, Map, World};
use infinite::Dive;
use orbit::{Orbiter, Pilot, Shape};
use palette::{PALETTES, Palette};
use std::sync::Arc;
use trips::TRIPS;
use std::sync::mpsc::{Receiver, TrySendError, sync_channel};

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
    Flight(Flight),
    Orbit { orbiter: Box<Orbiter>, prev: orbit::Camera },
    Dive(Box<Dive>),
    /// Contrôle manuel, 3D et 2D.
    Fly(Box<Fly>),
    Map(Box<Map>),
}

/// De quoi refaire une plongée déjà vue.
#[derive(Clone)]
enum Route {
    Plan(Arc<Plan>),
    Seed(f32),
    Trip(usize),
}

struct Layer {
    kind: Kind,
    route: Route,
    scene: Scene,
    /// Décalage de la vue 2D à l'image précédente.
    shift: [f32; 2],
    serial: u64,
    color: f32,
}

/// Début, dans les paramètres, des repères de trajectoire.
pub const STOPS: usize = 16;
pub const PARAMS: usize = STOPS + free::TRACK;

/// Ce que le rendu doit dessiner pour une image d'une couche.
pub struct LayerView {
    /// Change quand la couche montre une autre scène : l'historique est alors oublié.
    pub serial: u64,
    pub kind: Kind,
    pub color_offset: f32,
    pub params: [[f32; 4]; PARAMS],
    pub plan: Option<Arc<Plan>>,
}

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

pub struct Director {
    layers: [Option<Layer>; 2],
    current: usize,
    transition: Option<f32>,
    /// Fractale demandée et délai restant pour attendre un kick.
    pending: Option<(Kind, f32)>,
    /// La demande vise la même fractale : on attend sa destination, sans se rabattre sur une autre.
    again: bool,
    /// Trajets déjà montrés : aucun ne revient avant que tous soient passés.
    seen_trips: Vec<(Kind, usize)>,
    /// Plongées précédentes, la dernière à la fin, et celle qu'on a demandé de revoir.
    past: Vec<(Kind, Route)>,
    replay: Option<Route>,
    steer: [Spring; 2],
    pace: Spring,
    /// Direction et vitesse demandées par l'utilisateur.
    pub pilot: Pilot,
    /// Commandes du contrôle manuel, et s'il est actif.
    pub hand: Hand,
    /// Manette, déjà nettoyée (`Pad::tidy`), et regard vertical inversé.
    pub pad: Pad,
    pub invert: bool,
    manual: bool,
    maps: u64,
    solid: bool,
    recent: Vec<Kind>,
    plans: Vec<Receiver<Plan>>,
    rng: Rng,
    serial: u64,
    time: f32,
    bass: Spring,
    drive: Spring,
    swell: Spring,
    kick: Spring,
    ring: [f32; 2],
    seen: (u32, u32),
    /// Position dans la suite des palettes : 1,5 = à mi-chemin entre la 2e et la 3e.
    palette: f32,
    shown: Palette,
    /// Temps passé sur la fractale actuelle, toutes destinations confondues.
    stay: f32,
    pub cycle: Cycle,
    pub evolve: bool,
    corners: f32,
    pub palette_secs: f32,
    pub intensity: f32,
    pub soft: bool,
}

const FADE: f32 = 3.2;
/// Temps pour atteindre la direction demandée par le pilote, en secondes.
pub const STEER_TIME: f32 = 1.3;
impl Director {
    pub fn new(seed: u64) -> Self {
        Self::starting(seed, Kind::Mandelbrot)
    }

    pub fn starting(seed: u64, first: Kind) -> Self {
        // Une destination toujours prête par fractale, calculée hors de l'image.
        let (txs, plans): (Vec<_>, Vec<_>) = (0..FORMULAS).map(|_| sync_channel(1)).unzip();
        let lead = first as usize;
        std::thread::Builder::new()
            .name("destinations".into())
            .spawn(move || {
                let mut rng = Rng::new(seed ^ 0xA5A5);
                let mut ready: [Option<Plan>; FORMULAS] = Default::default();
                let mut id = 0;
                loop {
                    let mut busy = false;
                    for k in 0..FORMULAS {
                        let which = (k + lead) % FORMULAS;
                        if ready[which].is_none() {
                            id += 1;
                            ready[which] = flight::search(&mut rng, id, which);
                            busy = true;
                        }
                        if let Some(p) = ready[which].take() {
                            match txs[which].try_send(p) {
                                Ok(()) => {}
                                Err(TrySendError::Full(p)) => ready[which] = Some(p),
                                Err(TrySendError::Disconnected(_)) => return,
                            }
                        }
                    }
                    if !busy {
                        std::thread::sleep(std::time::Duration::from_millis(250));
                    }
                }
            })
            .expect("fil de calcul");
        let mut d = Self::with_plans(seed, first, plans);
        d.layers[0] = d.make(first, true, None);
        d
    }

    /// Les destinations 2D arrivent de l'extérieur. L'image reste noire jusqu'à la première.
    pub fn with_plans(seed: u64, first: Kind, plans: Vec<Receiver<Plan>>) -> Self {
        Self {
            layers: [None, None],
            current: 0,
            transition: None,
            pending: None,
            again: false,
            seen_trips: vec![],
            past: vec![],
            replay: None,
            steer: [Spring::at(0.0); 2],
            pace: Spring::at(1.0),
            pilot: Pilot::default(),
            hand: Hand { speed: 1.0, ..Default::default() },
            pad: Pad::default(),
            invert: false,
            manual: false,
            maps: 0,
            solid: first.solid(),
            recent: vec![first],
            plans,
            rng: Rng::new(seed),
            serial: 0,
            time: 0.0,
            bass: Spring::at(0.0),
            drive: Spring::at(0.0),
            swell: Spring::at(0.0),
            kick: Spring::at(0.0),
            ring: [9.0, 0.0],
            seen: (0, 0),
            palette: 0.0,
            shown: PALETTES[0],
            stay: 0.0,
            cycle: Cycle::default(),
            evolve: false,
            corners: 1.0,
            palette_secs: 30.0,
            intensity: 1.0,
            soft: false,
        }
    }

    /// Trajet pas encore vu de cette fractale ; quand tous sont passés, on recommence.
    fn fresh_trip(&mut self, kind: Kind, count: usize) -> usize {
        if let Some(n) = std::env::var("PSYWAVE_TRIP").ok().and_then(|v| v.parse().ok()) {
            return n;
        }
        let used: Vec<usize> = self.seen_trips.iter().filter(|t| t.0 == kind).map(|t| t.1).collect();
        let mut left: Vec<usize> = (0..count).filter(|n| !used.contains(n)).collect();
        if left.is_empty() {
            self.seen_trips.retain(|t| t.0 != kind);
            left = (0..count).filter(|n| used.last() != Some(n) || count == 1).collect();
        }
        let pick = left[self.rng.below(left.len())];
        self.seen_trips.push((kind, pick));
        pick
    }

    fn make(&mut self, kind: Kind, wait: bool, again: Option<Route>) -> Option<Layer> {
        let (route, scene) = match kind {
            Kind::Mandelbrot | Kind::Julia | Kind::Ship | Kind::Tricorn => {
                let rx = &self.plans[kind as usize];
                let plan = match again {
                    Some(Route::Plan(p)) => p,
                    _ if wait => Arc::new(rx.recv().ok()?),
                    _ => Arc::new(rx.try_recv().ok()?),
                };
                let r = plan.start_radius.ln();
                // Le navire garde ses mâts vers le haut ; les autres tournent librement.
                let angle = match kind {
                    Kind::Ship => std::f32::consts::PI + 0.6 * (self.rng.unit() - 0.5),
                    _ => self.rng.unit() * std::f32::consts::TAU,
                };
                (Route::Plan(plan.clone()), Scene::Flight(Flight { plan, log_radius: r, angle, prev: (r, angle) }))
            }
            Kind::Bulb | Kind::Box | Kind::Julia3d => {
                let shape = match kind {
                    Kind::Bulb => Shape::Bulb,
                    Kind::Box => Shape::Box,
                    _ => Shape::Julia,
                };
                let seed = match again {
                    Some(Route::Seed(s)) => s,
                    _ => self.rng.unit(),
                };
                let orbiter = Box::new(Orbiter::new(shape, seed));
                let prev = orbiter.cam;
                (Route::Seed(seed), Scene::Orbit { orbiter, prev })
            }
            _ => {
                let fold = kind.fold()?;
                let trips: Vec<_> = TRIPS.iter().filter(|t| t.fold == fold).collect();
                let pick = match again {
                    Some(Route::Trip(n)) => n,
                    _ => self.fresh_trip(kind, trips.len()),
                };
                let trip = **trips.get(pick)?;
                (Route::Trip(pick), Scene::Dive(Box::new(Dive::new(trip, &mut self.rng)?)))
            }
        };
        self.serial += 1;
        Some(Layer { kind, route, scene, shift: [0.0; 2], serial: self.serial, color: self.rng.unit() })
    }

    fn layer(&self) -> Option<&Layer> {
        self.layers[self.current].as_ref()
    }
    pub fn kind(&self) -> Kind {
        self.layer().map_or(Kind::Mandelbrot, |l| l.kind)
    }
    pub fn palette_name(&self) -> &'static str {
        PALETTES[self.palette.round() as usize % PALETTES.len()].name
    }
    pub fn palette_index(&self) -> usize {
        self.palette.round() as usize % PALETTES.len()
    }
    pub fn set_palette(&mut self, i: usize) {
        self.palette = (i % PALETTES.len()) as f32;
    }
    pub fn next_palette(&mut self) {
        self.palette = (self.palette.round() + 1.0) % PALETTES.len() as f32;
    }
    /// Rayon actuel du zoom 2D, pour l'affichage des mesures.
    pub fn radius(&self) -> Option<f64> {
        match &self.layer()?.scene {
            Scene::Flight(f) => Some(f.log_radius.exp()),
            Scene::Map(m) => Some(m.log_radius.exp()),
            Scene::Fly(f) => Some((f.unit.ln() - f.gone).exp()),
            _ => None,
        }
    }
    pub fn clearance(&self) -> Option<f32> {
        match &self.layer()?.scene {
            Scene::Orbit { orbiter, .. } => Some(orbiter.clearance),
            Scene::Dive(d) => Some(d.clearance),
            Scene::Fly(f) => Some(f.clearance as f32),
            _ => None,
        }
    }

    /// Une autre fractale choisie du même mode, en évitant les dernières vues.
    /// S'il n'y en a pas d'autre, la même, pour une nouvelle destination.
    fn another(&mut self) -> Kind {
        let now = self.pending.map_or(self.kind(), |p| p.0);
        let family: Vec<Kind> = self.cycle.kinds(self.solid).filter(|k| *k != now).collect();
        if family.is_empty() {
            let any = Kind::ALL.into_iter().find(|k| k.solid() == self.solid);
            return if now.solid() == self.solid { now } else { any.unwrap_or(now) };
        }
        self.recent.retain(|k| family.contains(k));
        while self.recent.len() >= family.len() {
            self.recent.remove(0);
        }
        let fresh: Vec<Kind> = family.into_iter().filter(|k| !self.recent.contains(k)).collect();
        fresh[self.rng.below(fresh.len())]
    }
    /// Fractale suivante, sans changer de mode. Renvoie celle qui arrive.
    pub fn next(&mut self) -> Kind {
        let k = self.another();
        self.show(k);
        k
    }
    /// Montre cette fractale dès que possible ; le mode suit.
    pub fn show(&mut self, k: Kind) {
        self.solid = k.solid();
        self.again = false;
        self.replay = None;
        self.pending = Some((k, 0.0));
    }
    /// Nouvelle plongée dans la même fractale. Le temps avant le prochain changement repart.
    pub fn dive_again(&mut self) {
        let k = self.kind();
        self.show(k);
        self.again = true;
    }
    /// Revient à la plongée d'avant, dans le même mode. `false` s'il n'y en a pas.
    pub fn dive_back(&mut self) -> bool {
        // Un retour déjà demandé et pas encore visible : on ne saute pas une plongée.
        if self.replay.is_some() {
            return true;
        }
        let Some(i) = self.past.iter().rposition(|p| p.0.solid() == self.solid) else { return false };
        let (k, route) = self.past.remove(i);
        self.show(k);
        (self.again, self.replay) = (true, Some(route));
        true
    }
    /// Prend ou rend les commandes. On part de la vue en cours ; en les rendant, une nouvelle
    /// plongée arrive en fondu.
    pub fn set_manual(&mut self, on: bool) {
        if on == self.manual {
            return;
        }
        self.manual = on;
        self.hand = Hand { speed: 1.0, ..Default::default() };
        if !on && self.pending.is_none() {
            self.dive_again();
        }
    }
    /// Position libre, et vrai si l'on ne voit plus que du vide.
    pub fn eye(&self) -> Option<([f64; 3], bool)> {
        match &self.layer()?.scene {
            Scene::Fly(f) => Some((f.at, f.lost > 1.5)),
            Scene::Map(m) => Some(([0.0; 3], m.lost > 0.5)),
            _ => None,
        }
    }
    /// Caméra du vol libre (essais).
    pub fn fly(&mut self) -> Option<&mut Fly> {
        match self.layers[self.current].as_mut().map(|l| &mut l.scene) {
            Some(Scene::Fly(f)) => Some(f),
            _ => None,
        }
    }
    /// État interne du contrôle manuel, pour repérer la cause d'un saut d'image (essais).
    pub fn inner(&self) -> String {
        match self.layer().map(|l| &l.scene) {
            Some(Scene::Fly(f)) => f.inner(),
            Some(Scene::Map(m)) => m.inner(),
            _ => String::new(),
        }
    }
    /// Endroit le plus détaillé d'une carte 2D (essais).
    pub fn detail(&self) -> Option<[f32; 2]> {
        match &self.layer()?.scene {
            Scene::Map(m) => Some(m.detail()),
            _ => None,
        }
    }
    pub fn manual(&self) -> bool {
        self.manual
    }
    /// Clavier, souris et manette réunis.
    fn held(&self, solid: bool) -> Hand {
        let (p, mut h) = (&self.pad, self.hand);
        let up = if self.invert { -1.0 } else { 1.0 };
        h.roll += p.held(button::RB) as u8 as f32 - p.held(button::LB) as u8 as f32;
        h.go[0] += p.left[0];
        if solid {
            h.go[2] += p.left[1];
            // Au manche, un demi-tour prend un peu plus d'une seconde.
            h.turn = [h.turn[0] + 2.3 * p.right[0], h.turn[1] + 1.7 * up * p.right[1]];
            h.speed *= p.pace();
        } else {
            h.go[1] += p.left[1];
            h.go[2] += p.right[1] + 1.5 * (p.pull[1] - p.pull[0]);
        }
        h
    }
    /// Transforme la scène visible en scène libre, à l'endroit exact où elle en est.
    fn release(&mut self) {
        let i = if self.transition.is_some() { 1 - self.current } else { self.current };
        let Some(l) = &mut self.layers[i] else { return };
        let wide = |a: orbit::V3| a.map(f64::from);
        let next = match &l.scene {
            Scene::Flight(f) => Scene::Map(Box::new(Map::new(f.plan.clone(), f.log_radius, f.angle, l.shift))),
            Scene::Orbit { orbiter: o, .. } => {
                let body = Body::Orbit(o.shape, o.power, o.twist);
                Scene::Fly(Box::new(Fly::new(body, wide(o.cam.pos), o.cam, 1.0)))
            }
            Scene::Dive(d) => {
                let (c, x) = (wide(d.anchor.center), wide(d.cam.pos));
                let at = [c[0] + x[0], c[1] + x[1], c[2] + x[2]];
                Scene::Fly(Box::new(Fly::new(Body::Fold(World::new(d.shape)), at, d.cam, f64::from(d.r))))
            }
            _ => return,
        };
        l.scene = next;
        if let Scene::Fly(f) = &mut l.scene {
            f.light(self.time);
        }
    }
    /// Passe de la 2D à la 3D ou l'inverse ; on y reste jusqu'à la prochaine demande.
    pub fn set_mode(&mut self, solid: bool) {
        if solid != self.solid {
            self.solid = solid;
            let k = self.another();
            self.show(k);
        }
    }
    pub fn solid(&self) -> bool {
        self.solid
    }
    /// Secondes avant le prochain changement prévu.
    pub fn remaining(&self) -> Option<f32> {
        (self.cycle.auto && !self.manual && self.cycle.kinds(self.solid).any(|k| k != self.kind()))
            .then(|| (self.cycle.period - self.stay).max(0.0))
    }

    pub fn update(&mut self, dt: f32, f: &Features) -> View {
        let dt = dt.clamp(0.0, 0.1);
        self.time = (self.time + dt) % 7200.0;
        let k = self.intensity * if self.soft { 0.45 } else { 1.0 };

        // Seuls les graves et la grosse caisse agissent. Médiums et aigus sont ignorés.
        // Les mouvements passent par des ressorts ; la lumière peut être plus vive.
        let push = (0.6 * f.bass + 0.6 * f.kick).min(1.0) * k;
        self.bass.step(push, dt, 0.11);
        self.kick.step(f.kick * k, dt, 0.09);
        self.drive.step((0.9 * f.bass + 0.35 * f.energy * f.presence) * k, dt, 0.6);
        self.swell.step((f.bass - 0.4) * 1.6 * f.presence * k, dt, 1.4);

        if f.kicks != self.seen.0 {
            self.seen.0 = f.kicks;
            if f.kick_strength > 0.6 && self.ring[0] > 0.4 {
                self.ring = [0.0, f.kick_strength * k];
            }
        }
        self.ring[0] += dt * 1.5;

        if self.manual {
            self.release();
            self.pilot.steer = [0.0; 2];
            self.stay = 0.0;
        }
        // Mouvement du pilote adouci ; pas de changement automatique pendant qu'il pilote.
        let steer = [0, 1].map(|i| if self.manual { 0.0 } else { self.pilot.steer[i] + self.pad.left[i] + self.pad.right[i] });
        for (s, want) in self.steer.iter_mut().zip(steer) {
            s.step(want.clamp(-1.0, 1.0), dt, STEER_TIME);
        }
        self.pace.step(self.pilot.speed * self.pad.pace(), dt, 0.8);
        let pilot = Pilot { steer: self.steer.map(|s| s.x), speed: self.pace.x.max(0.0) };
        if steer == [0.0; 2] {
            self.stay += dt;
        }
        let surge = f.surges != self.seen.1 && self.cycle.surges;
        self.seen.1 = f.surges;
        if self.transition.is_none() && self.pending.is_none() {
            let due = self.stay > self.cycle.period || surge && self.stay > 0.5 * self.cycle.period;
            // Un zoom 2D a une fin : sans changement prévu, il repart ailleurs.
            let over = match self.layer().map(|l| &l.scene) {
                Some(Scene::Flight(s)) => s.log_radius < END_RADIUS.ln() + 2.5,
                Some(_) => false,
                None => true,
            };
            // Attend le prochain kick, une seconde au plus.
            if due && self.remaining().is_some() {
                self.pending = Some((self.another(), 1.0));
            } else if over {
                self.pending = Some((self.kind(), 1.0));
            }
        }

        let (drive, swell, bass) = (self.drive.x, self.swell.x, self.bass.x);
        // Seule la scène qui reste obéit ; celle qui s'efface finit sur son élan.
        let hand = Hand { drag: [0.0; 2], zoom: 0.0, face: false, ..self.hand };
        let mut hands = [Hand::default(); 2];
        if self.manual {
            let solid = self.layers[self.current].as_ref().is_some_and(|l| l.kind.solid());
            hands[if self.transition.is_some() { 1 - self.current } else { self.current }] = self.held(solid);
        }
        self.hand = hand;
        for (l, hand) in self.layers.iter_mut().zip(&hands) {
            let Some(l) = l else { continue };
            // En vol libre, une palette qui avance ferait glisser les couleurs sur la matière.
            if self.evolve || !matches!(l.scene, Scene::Fly(_)) {
                l.color = (l.color + dt * (0.012 + 0.03 * drive)).fract();
            }
            match &mut l.scene {
                Scene::Flight(s) => {
                    // Près de la fin, on freine : la suivante arrive en fondu.
                    let left = (s.log_radius - END_RADIUS.ln()).clamp(0.0, 1.0);
                    s.log_radius -= (dt * (0.13 + 0.36 * drive) * pilot.speed) as f64 * left;
                    s.angle += dt * (0.02 + 0.04 * swell) * pilot.speed.min(1.0);
                }
                Scene::Orbit { orbiter, .. } => orbiter.update(dt, drive, swell, &pilot),
                Scene::Dive(d) => d.update(dt, 0.13 + 0.40 * drive, 0.05 + 0.05 * swell, &pilot),
                Scene::Fly(f) => f.update(dt, hand),
                Scene::Map(m) => m.update(dt, hand, &mut self.maps),
            }
        }

        if let Some((kind, wait)) = &mut self.pending
            && self.transition.is_none()
        {
            *wait -= dt;
            let (kind, wait) = (*kind, *wait);
            if wait <= 0.0 || self.seen.0 != 0 && f.kick > 0.3 {
                // Destination pas encore prête : on patiente, puis on en prend une autre.
                let replay = self.replay.clone();
                if let Some(l) = self.make(kind, false, replay) {
                    // Un retour ne s'ajoute pas à l'historique.
                    if self.replay.take().is_none()
                        && let Some(old) = self.layer().map(|l| (l.kind, l.route.clone()))
                    {
                        self.past.push(old);
                        if self.past.len() > 40 {
                            self.past.remove(0);
                        }
                    }
                    self.layers[1 - self.current] = Some(l);
                    self.transition = Some(0.0);
                    self.pending = None;
                    self.recent.push(kind);
                    if kind != self.kind() || self.again {
                        self.stay = 0.0;
                    }
                    self.again = false;
                } else if wait < -6.0 && !self.again {
                    self.recent.push(kind);
                    self.pending = Some((self.another(), 0.0));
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

        let flying = matches!(self.layer().map(|l| &l.scene), Some(Scene::Fly(_)));
        self.corners += ((!flying) as u8 as f32 - self.corners) * (1.0 - (-dt / 0.6).exp());

        // Palette : fixe, ou en route vers la suivante si l'option est active.
        let count = PALETTES.len();
        if self.evolve {
            self.palette = (self.palette + dt * (0.75 + 0.5 * drive) / self.palette_secs) % count as f32;
        }
        let at = self.palette as usize % count;
        let mut wanted = PALETTES[at];
        wanted.approach(&PALETTES[(at + 1) % count], self.palette.fract());
        self.shown.approach(&wanted, 1.0 - (-dt / 0.8).exp());

        let look = Look {
            warp: 0.018 + 0.03 * swell.max(0.0),
            phase: self.time * 0.35,
            // Pulsation : la vue avance sur les graves puis revient.
            pulse: 0.085 * bass,
            shift: pilot.steer.map(|s| 0.55 * s),
        };
        let lamp = 1.0 / self.intensity.max(1.0);
        let layers = [0, 1].map(|i| self.layers[i].as_mut().map(|l| l.view(&look)));
        View {
            layers,
            mix,
            palette: self.shown,
            // Au-delà de 100 %, la réaction amplifie le mouvement mais plus la lumière (flashs).
            music: [bass * lamp, swell.max(0.0) * lamp, 0.45 * self.kick.x * lamp, f.kick * k * lamp],
            ring: [self.ring[0], self.ring[1] * lamp],
            time: self.time,
            corners: self.corners,
            soft: self.soft,
        }
    }
}

/// Réglages d'une forme repliée ou inversée, pour le rendu.
fn shape_rows(s: &folds::Shape, p: &mut [[f32; 4]]) {
    for i in 0..3 {
        p[10 + i] = if s.fold.inversive() {
            [0.0, 0.0, 0.0, s.offset[i]]
        } else {
            [s.rot[i][0], s.rot[i][1], s.rot[i][2], s.shift[i]]
        };
    }
    p[13][0] = s.offset[0];
}

struct Look {
    warp: f32,
    phase: f32,
    pulse: f32,
    /// Décalage de la vue 2D, en demi-hauteurs d'écran.
    shift: [f32; 2],
}

impl Layer {
    fn view(&mut self, look: &Look) -> LayerView {
        let mut p = [[0.0f32; 4]; PARAMS];
        let mut plan = None;
        let e = |a: [f32; 3], w: f32| [a[0], a[1], a[2], w];
        let camera = |p: &mut [[f32; 4]; PARAMS], c: &orbit::Camera, old: &orbit::Camera| {
            // Même pulsation qu'en 2D, par l'ouverture de l'objectif.
            let fov = 0.72 * (1.0 - 0.8 * look.pulse);
            p[..8].copy_from_slice(&[
                e(c.pos, 0.0),
                e(c.right, fov),
                e(c.up, 0.0),
                e(c.fwd, 0.0),
                e(old.pos, 0.0),
                e(old.right, 0.0),
                e(old.up, 0.0),
                e(old.fwd, 0.0),
            ]);
        };
        match &mut self.scene {
            Scene::Flight(s) => {
                let lr = s.log_radius - look.pulse as f64;
                let radius = lr.exp();
                let level = s.plan.level(radius);
                let (dr, da) = ((lr - s.prev.0).exp() as f32, s.angle - s.prev.1);
                s.prev = (lr, s.angle);
                let reach = 2.3 + look.shift[0].hypot(look.shift[1]);
                s.plan.lay(&mut p, radius, reach.into(), &level, s.angle, look.warp, look.phase);
                p[4] = [dr * da.cos(), dr * da.sin(), self.shift[0], self.shift[1]];
                (p[5][2], p[5][3]) = (look.shift[0], look.shift[1]);
                self.shift = look.shift;
                plan = Some(s.plan.clone());
            }
            Scene::Orbit { orbiter, prev } => {
                camera(&mut p, &orbiter.cam, prev);
                *prev = orbiter.cam;
                p[8] = [0.0, 0.0, 0.0, 1.0];
                p[9] = [orbiter.power, orbiter.twist, 0.0, 1.0];
                if orbiter.shape == Shape::Julia {
                    p[10] = orbit::julia_constant(orbiter.power, orbiter.twist);
                }
            }
            Scene::Dive(d) => {
                camera(&mut p, &d.cam, &d.prev);
                p[3][3] = 1.0;
                let a = &d.anchor;
                p[8] = e(a.center, d.r);
                p[9] = [d.shape.scale, a.cycle as f32, 0.0, 0.0];
                shape_rows(&d.shape, &mut p);
                for (row, stop) in p[STOPS..].iter_mut().zip(a.stops) {
                    *row = e(stop, 9e-4);
                }
            }
            Scene::Fly(f) => f.fill(&mut p, 0.72 * (1.0 - 0.8 * look.pulse)),
            Scene::Map(m) => {
                m.fill(&mut p, look.warp, look.phase, look.pulse);
                plan = Some(m.plan.clone());
            }
        }
        LayerView {
            serial: self.serial,
            kind: self.kind,
            color_offset: self.color,
            params: p,
            plan,
        }
    }
}
