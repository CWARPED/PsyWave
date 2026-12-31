//! Chef d'orchestre : quelle fractale montrer, quand en changer, et comment la musique et
//! l'utilisateur la font bouger.
use super::flight::{self, END_RADIUS, FORMULAS, Plan, Ripple};
use super::free::{Fly, Hand};
use super::infinite::Dive;
use super::layer::{Flight, Layer, Look, Route, Scene};
use super::orbit::{Orbiter, Pilot, Shape};
use super::palette::{PALETTES, Palette};
use super::trips::TRIPS;
use super::{Cycle, Kind, Rng, Spring, View};
use crate::analysis::Features;
use crate::pad::{Pad, button};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TrySendError, sync_channel};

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
    /// Le dégradé avance de lui-même, plus vite avec le kick et la basse.
    pub drift: bool,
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
            drift: true,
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
    pub fn next_kind(&mut self) -> Kind {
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

    /// Couche qui reste à l'image : pendant un fondu, celle qui arrive.
    fn front(&self) -> usize {
        if self.transition.is_some() { 1 - self.current } else { self.current }
    }
    /// Force de la réaction à la musique.
    fn strength(&self) -> f32 {
        self.intensity * if self.soft { 0.45 } else { 1.0 }
    }

    pub fn update(&mut self, dt: f32, f: &Features) -> View {
        let dt = dt.clamp(0.0, 0.1);
        self.time = (self.time + dt) % 7200.0;
        self.feel(dt, f);
        let pilot = self.steering(dt);
        self.schedule(f);
        self.travel(dt, &pilot);
        self.arrive(dt, f);
        let mix = self.fade(dt);
        self.recolor(dt);
        self.compose(mix, &pilot, f)
    }

    /// Seuls les graves et la grosse caisse agissent. Médiums et aigus sont ignorés.
    /// Les mouvements passent par des ressorts ; la lumière peut être plus vive.
    fn feel(&mut self, dt: f32, f: &Features) {
        let k = self.strength();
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
    }

    /// Mouvement du pilote adouci ; pas de changement automatique pendant qu'il pilote.
    fn steering(&mut self, dt: f32) -> Pilot {
        let mut steer = [0.0; 2];
        if self.manual {
            let i = self.front();
            if let Some(l) = &mut self.layers[i] {
                l.release(self.time);
            }
            self.pilot.steer = [0.0; 2];
            self.stay = 0.0;
        } else {
            steer = [0, 1].map(|i| self.pilot.steer[i] + self.pad.left[i] + self.pad.right[i]);
        }
        for (s, want) in self.steer.iter_mut().zip(steer) {
            s.step(want.clamp(-1.0, 1.0), dt, STEER_TIME);
        }
        self.pace.step(self.pilot.speed * self.pad.pace(), dt, 0.8);
        if steer == [0.0; 2] {
            self.stay += dt;
        }
        Pilot { steer: self.steer.map(|s| s.x), speed: self.pace.x.max(0.0) }
    }

    /// Décide s'il est temps de changer de fractale ou de destination.
    fn schedule(&mut self, f: &Features) {
        let surge = f.surges != self.seen.1 && self.cycle.surges;
        self.seen.1 = f.surges;
        if self.transition.is_some() || self.pending.is_some() {
            return;
        }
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

    /// Fait avancer les scènes. Seule celle qui reste obéit au contrôle manuel ; celle qui
    /// s'efface finit sur son élan.
    fn travel(&mut self, dt: f32, pilot: &Pilot) {
        let mut hands = [Hand::default(); 2];
        if self.manual {
            let solid = self.layer().is_some_and(|l| l.kind.solid());
            hands[self.front()] = self.held(solid);
        }
        // Gestes consommés ; les touches tenues restent.
        self.hand = Hand { drag: [0.0; 2], zoom: 0.0, face: false, ..self.hand };
        let (drive, swell) = (self.drive.x, self.swell.x);
        for (l, hand) in self.layers.iter_mut().zip(&hands) {
            let Some(l) = l else { continue };
            if self.drift {
                l.color = (l.color + dt * (0.012 + 0.03 * drive)).fract();
            }
            l.update(dt, (drive, swell), pilot, hand, &mut self.maps);
        }
    }

    /// Fait entrer la fractale demandée, sur un kick si possible.
    fn arrive(&mut self, dt: f32, f: &Features) {
        let Some((kind, wait)) = &mut self.pending else { return };
        if self.transition.is_some() {
            return;
        }
        *wait -= dt;
        let (kind, wait) = (*kind, *wait);
        if wait > 0.0 && (self.seen.0 == 0 || f.kick <= 0.3) {
            return;
        }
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

    /// Avance le fondu en cours. Renvoie la part de la couche 1.
    fn fade(&mut self, dt: f32) -> f32 {
        let Some(t) = &mut self.transition else { return self.current as f32 };
        *t += dt / FADE;
        let e = t.clamp(0.0, 1.0);
        let e = e * e * (3.0 - 2.0 * e);
        if *t >= 1.0 {
            self.layers[self.current] = None;
            self.current = 1 - self.current;
            self.transition = None;
            return self.current as f32;
        }
        if self.current == 0 { e } else { 1.0 - e }
    }

    /// Palette fixe, ou en route vers la suivante si l'option est active ; coins de l'image.
    fn recolor(&mut self, dt: f32) {
        let flying = matches!(self.layer().map(|l| &l.scene), Some(Scene::Fly(_)));
        self.corners += ((!flying) as u8 as f32 - self.corners) * (1.0 - (-dt / 0.6).exp());
        let count = PALETTES.len();
        if self.evolve {
            self.palette = (self.palette + dt * (0.75 + 0.5 * self.drive.x) / self.palette_secs) % count as f32;
        }
        let at = self.palette as usize % count;
        let mut wanted = PALETTES[at];
        wanted.approach(&PALETTES[(at + 1) % count], self.palette.fract());
        self.shown.approach(&wanted, 1.0 - (-dt / 0.8).exp());
    }

    fn compose(&mut self, mix: f32, pilot: &Pilot, f: &Features) -> View {
        let (swell, bass, k) = (self.swell.x, self.bass.x, self.strength());
        let look = Look {
            ripple: Ripple { size: 0.018 + 0.03 * swell.max(0.0), phase: self.time * 0.35 },
            // Pulsation : la vue avance sur les graves puis revient.
            pulse: 0.085 * bass,
            shift: pilot.steer.map(|s| 0.55 * s),
        };
        // Au-delà de 100 %, la réaction amplifie le mouvement mais plus la lumière (flashs).
        let lamp = 1.0 / self.intensity.max(1.0);
        View {
            layers: self.layers.each_mut().map(|l| l.as_mut().map(|l| l.view(&look))),
            mix,
            palette: self.shown,
            music: [bass * lamp, swell.max(0.0) * lamp, 0.45 * self.kick.x * lamp, f.kick * k * lamp],
            ring: [self.ring[0], self.ring[1] * lamp],
            time: self.time,
            corners: self.corners,
            soft: self.soft,
        }
    }
}
