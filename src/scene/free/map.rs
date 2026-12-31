//! Carte libre : déplacement et zoom sans fond dans une fractale 2D.
use super::Hand;
use crate::scene::big::Big;
use crate::scene::flight::{DEEP_CAP, Level, Plan, Ripple, Sample, Tracing};
use crate::scene::slots::{MAP_MOVE, MAP_REF, Params};
use crate::scene::{Spring, smooth_to};
use std::sync::Arc;

const COLUMNS: usize = 26;
const ROWS: usize = 14;
const WIDEST: f64 = 1.8;
/// Le plus petit rayon : au-delà, l'exposant du 64 bits manquerait à son tour.
const DEEPEST: f64 = 1e-280;
/// Morceaux de 32 bits qu'il faut à la position pour un rayon donné.
fn limbs(log_radius: f64, spare: f64) -> usize {
    ((-log_radius / std::f64::consts::LN_2 + spare) / 32.0).ceil().max(3.0) as usize + 1
}

/// Vue libre d'une fractale 2D, comme une carte.
pub struct Map {
    pub plan: Arc<Plan>,
    /// Point de référence, et écart du centre de la vue à ce point.
    pub(super) origin: [Big; 2],
    tracing: Option<(Tracing, [f64; 2])>,
    pub(super) off: [f64; 2],
    pub log_radius: f64,
    wanted: f64,
    aim: [f64; 2],
    pub angle: f32,
    go: [Spring; 2],
    spin: Spring,
    zoom: Spring,
    drag: [f32; 2],
    /// Couleurs et calcul adaptés à la vue, mesurés point par point.
    level: Level,
    pub(super) target: Level,
    samples: Vec<Option<Sample>>,
    /// Vue précédente : écart, rayon, angle.
    old: ([f64; 2], f64, f32),
    /// Endroit le plus détaillé de la vue, en rayons depuis son centre.
    detail: [f64; 2],
    /// Dézoome jusqu'à retrouver du détail.
    back: bool,
    /// Vitesse de ce retour.
    haste: f32,
    /// Secondes passées sur une image vide.
    pub lost: f32,
}

impl Map {
    pub fn new(plan: Arc<Plan>, log_radius: f64, angle: f32, shift: [f32; 2]) -> Self {
        let level = plan.level(log_radius.exp());
        let n = limbs(log_radius, 160.0);
        let origin = [0, 1].map(|i| Big::new(plan.center[i], n).add(&Big::new(plan.center_low[i], n)));
        let r = log_radius.exp();
        let off = spin(shift.map(f64::from), angle).map(|v| v * r);
        Self {
            plan,
            origin,
            tracing: None,
            off,
            log_radius,
            wanted: log_radius,
            aim: [0.0; 2],
            angle,
            go: [Spring::at(0.0); 2],
            spin: Spring::at(0.0),
            zoom: Spring::at(0.0),
            drag: [0.0; 2],
            level,
            target: level,
            samples: vec![],
            old: (off, log_radius, angle),
            detail: [0.0; 2],
            back: false,
            haste: 0.0,
            lost: 0.0,
        }
    }

    pub fn update(&mut self, dt: f32, hand: &Hand, id: &mut u64) {
        let r = self.log_radius.exp();
        // Déplacement : la carte suit la souris ; les touches poussent la vue.
        for i in 0..2 {
            self.go[i].step((hand.turn[i] + hand.go[i]).clamp(-1.0, 1.0), dt, 0.4);
            self.drag[i] += hand.drag[i];
        }
        let part = 1.0 - (-dt / 0.04).exp();
        let move_ = [0, 1].map(|i| f64::from(0.9 * hand.speed * self.go[i].x * dt - part * self.drag[i]));
        self.drag = self.drag.map(|v| v * (1.0 - part));
        let m = spin(move_, self.angle);
        self.off = [self.off[0] + m[0] * r, self.off[1] + m[1] * r];
        self.spin.step(hand.roll, dt, 0.4);
        self.angle += 0.8 * self.spin.x * dt;

        // Zoom : le point visé par la souris reste sous la souris.
        self.zoom.step(hand.go[2], dt, 0.4);
        if hand.zoom != 0.0 {
            self.aim = hand.aim.map(f64::from);
        }
        if hand.go[2] != 0.0 {
            self.aim = [0.0; 2];
        }
        self.wanted -= f64::from(0.22 * hand.zoom + 0.9 * hand.speed * self.zoom.x * dt);
        let empty = self.target.flat > 0.93 || self.target.inside > 0.97;
        self.lost = if empty { self.lost + dt } else { 0.0 };
        self.back = (self.back || hand.face) && empty && hand.zoom <= 0.0 && hand.go[2] <= 0.0;
        if self.back {
            self.aim = [0.0; 2];
            self.haste += 5.0 * dt;
            self.wanted += f64::from((3.0 + self.haste) * dt);
        } else {
            self.haste = 0.0;
        }
        self.wanted = self.wanted.clamp(DEEPEST.ln(), WIDEST.ln());
        self.log_radius += (self.wanted - self.log_radius) * (1.0 - (-f64::from(dt) / 0.12).exp());
        let r2 = self.log_radius.exp();
        let a = spin(self.aim, self.angle);
        self.off = [self.off[0] + a[0] * (r - r2), self.off[1] + a[1] * (r - r2)];
        // Bord de la carte.
        for i in 0..2 {
            let c = self.origin[i].get();
            // Seulement au bord : ce calcul arrondit la position.
            if (c + self.off[i]).abs() < 2.2 {
                continue;
            }
            self.off[i] = (c + self.off[i]).clamp(-2.2, 2.2) - c;
            self.go[i] = Spring::at(0.0);
        }

        // Trop loin du point de référence, plus assez de chiffres, ou trajectoire trop courte :
        // on en calcule une autre, sous la vue. L'ancienne sert en attendant.
        let len = if self.plan.tail() { self.plan.rebase } else { self.plan.orbit.len() };
        let end = self.plan.orbit[len - 1];
        let short = end[0].hypot(end[1]) < 8.0 && (len as f32) < self.target.max_iter && len < DEEP_CAP as usize;
        let coarse = self.origin[0].limbs() < limbs(self.log_radius, 80.0);
        if self.tracing.is_none() && (self.off[0].hypot(self.off[1]) > 0.7 * r2 || coarse || short) {
            let n = limbs(self.log_radius, 160.0);
            let at = [0, 1].map(|i| self.origin[i].resized(n).add(&Big::new(self.off[i], n)));
            let want = (1.5 * self.target.max_iter + 2000.0).min(DEEP_CAP as f32) as usize;
            self.tracing = Some((Tracing::new(&self.plan, at, want), self.off));
        }
        if self.tracing.as_mut().is_some_and(|t| t.0.advance())
            && let Some((t, o)) = self.tracing.take()
        {
            self.origin = t.at.clone();
            self.off = [self.off[0] - o[0], self.off[1] - o[1]];
            self.old.0 = [self.old.0[0] - o[0], self.old.0[1] - o[1]];
            *id += 1;
            // Numéros à part de ceux des voyages cherchés à l'avance.
            self.plan = Arc::new(t.finish(1 << 40 | *id));
        }
        self.measure(dt, r2);
    }

    /// Relit quelques points de la vue à chaque image ; les réglages suivent en douceur.
    fn measure(&mut self, dt: f32, r: f64) {
        let shift = self.off.map(|v| v / r);
        let skip = self.plan.skip(r, 2.3 + shift[0].hypot(shift[1]));
        let cap = (2.0 * self.target.max_iter + 1000.0).min(DEEP_CAP as f32) as u32;
        for _ in 0..12 {
            // Ordre dispersé : la mesure couvre vite toute la vue.
            let k = self.samples.len() * 137 % (COLUMNS * ROWS);
            let at = place(k);
            self.samples.push(self.plan.escape(&skip, r, [shift[0] + at[0], shift[1] + at[1]], cap));
            if self.samples.len() == COLUMNS * ROWS {
                let l = Level::of(&self.samples, 1.0);
                let near = |i: &usize| {
                    self.samples[*i].map_or(9.0, |s| s.dist)
                        + 0.1 * place(i * 137 % (COLUMNS * ROWS)).map(f64::abs).iter().sum::<f64>()
                };
                self.detail = (0..COLUMNS * ROWS)
                    .min_by(|a, b| near(a).total_cmp(&near(b)))
                    .map_or([0.0; 2], |i| place(i * 137 % (COLUMNS * ROWS)));
                (self.target.flat, self.target.inside) = (l.flat, l.inside);
                if l.max_iter > 0.0 {
                    // Marge pour le zoom en cours.
                    self.target = Level { max_iter: l.max_iter * 1.3, ..l };
                    self.target.hi = l.hi.max(l.lo + 4.0);
                }
                // Zones pleines : chaque tour y compte pour tous les pixels, on borne plus tôt.
                let room = 4000.0 + 16_000.0 * (1.0 - 4.0 * l.inside).max(0.0);
                self.target.max_iter = self.target.max_iter.min(skip.n as f32 + room).min(DEEP_CAP as f32);
                self.samples.clear();
            }
        }
        smooth_to(&mut self.level.lo, self.target.lo, dt, 0.45);
        smooth_to(&mut self.level.hi, self.target.hi, dt, 0.45);
        smooth_to(&mut self.level.max_iter, self.target.max_iter, dt, 0.15);
    }

    pub fn fill(&mut self, p: &mut Params, ripple: Ripple, pulse: f32) {
        let lr = self.log_radius - f64::from(pulse);
        let r = lr.exp();
        let shift = spin(self.off, -self.angle).map(|v| v / r);
        let (o, lo, a) = self.old;
        let old = spin(o, -a).map(|v| v / lo.exp());
        let (dr, da) = ((lr - lo).exp(), f64::from(self.angle - a));
        self.plan.lay(p, r, 2.3 + shift[0].hypot(shift[1]), &self.level, self.angle, ripple);
        p[MAP_MOVE] = [dr * da.cos(), dr * da.sin(), old[0], old[1]].map(|v| v as f32);
        (p[MAP_REF][2], p[MAP_REF][3]) = (shift[0] as f32, shift[1] as f32);
        self.old = (self.off, lr, self.angle);
    }
}

/// Place d'un point de mesure dans la vue, en rayons.
fn place(k: usize) -> [f64; 2] {
    let at = |i: usize, n: usize| (i as f64 + 0.5) / n as f64 * 2.0 - 1.0;
    [at(k % COLUMNS, COLUMNS) * 16.0 / 9.0, at(k / COLUMNS, ROWS)]
}
impl Map {
    /// profondeur, trajectoire, écart à la référence, tours permis, tours voulus
    pub fn inner(&self) -> String {
        let r = self.log_radius.exp();
        format!(
            "{:.4},{},{:.2},{:.0},{:.0}",
            self.log_radius / std::f64::consts::LN_10,
            self.plan.id & 0xffff,
            self.off[0].hypot(self.off[1]) / r,
            self.level.max_iter,
            self.target.max_iter
        )
    }
    /// Endroit le plus détaillé, en demi-hauteurs d'écran depuis le centre (essais).
    pub fn detail(&self) -> [f32; 2] {
        spin(self.detail, -self.angle).map(|v| v as f32)
    }
}
fn spin(v: [f64; 2], a: f32) -> [f64; 2] {
    let (s, c) = f64::from(a).sin_cos();
    [v[0] * c - v[1] * s, v[0] * s + v[1] * c]
}
