//! Vol libre dans un volume : caméra, vitesse, échelle de la vue, couleurs et lumière.
use super::world::{FLOOR, Move, SIGHT, SIGHT_MIN, World, witnesses};
use super::{Hand, single};
use crate::scene::Spring;
use crate::scene::folds::Fold;
use crate::scene::math64::{D3, X, Y, Z, dot64, offset, to32, to64};
use crate::scene::orbit::{self, Camera, V3, add, cross, dot, mul, norm};
use crate::scene::slots::*;

#[derive(Clone)]
pub enum Body {
    Fold(World),
    /// Forme, puissance, torsion.
    Orbit(orbit::Shape, f32, f32),
}
impl Body {
    pub fn distance(&self, c: D3, unit: f64) -> f64 {
        match self {
            Body::Fold(w) => w.distance(c, unit),
            Body::Orbit(s, a, b) => single::distance(*s, c, *a, *b, unit),
        }
    }
    fn is(&self, fold: Fold) -> bool {
        matches!(self, Body::Fold(w) if w.shape.fold == fold)
    }
    /// Troncs, bulles et voûtes : surfaces lisses, ou parois minces.
    fn smooth(&self) -> bool {
        matches!(self, Body::Fold(w) if w.shape.fold == Fold::Tree || w.shape.fold.inversive())
    }
    /// Plus petite échelle utile en ce point.
    fn floor(&self, c: D3) -> f64 {
        match self {
            Body::Fold(w) if self.smooth() => w.grain(c),
            Body::Fold(_) => FLOOR,
            Body::Orbit(..) => 2e-12,
        }
    }
}

/// Forme quittée par un changement d'origine : on y revient en s'éloignant.
#[derive(Clone)]
pub(super) struct Past {
    world: World,
    pub(super) back: Move,
    edge: f64,
    /// Distance au point d'arrivée jusqu'où la copie suffit.
    reach: f64,
    /// Portée en dessous de laquelle on reprend cette forme.
    least: f64,
}

/// Caméra libre dans un volume.
#[derive(Clone)]
pub struct Fly {
    pub body: Body,
    pub at: D3,
    /// Repère de la caméra ; `pos` ne sert pas.
    pub cam: Camera,
    pub(super) old: (D3, Camera),
    /// Échelle de la vue : profondeur moyenne de ce qu'on regarde.
    pub unit: f64,
    pub clearance: f64,
    /// Allure : échelle de la vue, suivie avec retard (logarithme).
    cruise: f64,
    go: [Spring; 3],
    spin: [Spring; 3],
    look: [f32; 2],
    /// Profondeurs vues, relues une par image (logarithmes).
    depths: [f64; RAYS],
    ray: usize,
    tick: u8,
    /// Plus petite échelle utile ici, lissée (logarithme).
    grain: f64,
    /// Échelle des couleurs : suit celle de la vue, mais seulement quand on avance, pour
    /// que les couleurs restent collées à la matière quand on s'arrête ou qu'on regarde autour.
    pub tone: f64,
    /// Largeur de la fenêtre des couleurs : part de celle des voyages, sans saut.
    window: f32,
    /// Direction de la lumière, fixe dans la matière.
    pub sun: D3,
    /// Repère du ciel (haut, avant), fixe lui aussi : la brume prend ses couleurs.
    sky: [D3; 2],
    /// Part des couleurs habituelles, vues de loin (volumes à une seule échelle).
    classic: f32,
    /// Temps restant pour se remettre face à la forme.
    facing: f32,
    /// Secondes passées à ne voir que du vide.
    pub lost: f32,
    /// Agrandissement laissé derrière soi par les changements d'origine (logarithme).
    pub gone: f64,
    /// Échelle en dessous de laquelle retenter un changement d'origine.
    next: f64,
    pub(super) past: Vec<Past>,
    /// Portée du regard, en unités de vue.
    pub sight: f64,
    /// Glissement vers le détail quand on pousse contre une paroi lisse.
    slide: D3,
    toward: D3,
    /// Dernier déplacement réel, en unités de vue.
    glide: D3,
    /// Largeur de la poche où l'on est, si elle est plus étroite que l'approche permise ; sinon 0.
    pocket: f64,
    /// Bord du monde : distance maximale à l'origine.
    edge: f64,
}
const RAYS: usize = 15;
/// Part de la largeur d'une poche étroite qu'on garde en la traversant.
const PASS: f64 = 0.5;
fn far_look(unit: f64) -> f32 {
    let x = ((unit - 0.25) / 0.55).clamp(0.0, 1.0);
    (x * x * (3.0 - 2.0 * x)) as f32
}

impl Fly {
    pub fn new(body: Body, at: D3, cam: Camera, unit: f64) -> Self {
        let mut f = Self {
            body,
            at,
            cam,
            old: (at, cam),
            unit,
            clearance: 0.0,
            cruise: unit.ln(),
            go: [Spring::at(0.0); 3],
            spin: [Spring::at(0.0); 3],
            look: [0.0; 2],
            depths: [unit.ln(); RAYS],
            ray: 0,
            tick: 0,
            grain: 0.0,
            tone: unit,
            window: 0.55,
            sun: Z,
            sky: [to64(cam.up), to64(cam.fwd)],
            classic: far_look(unit),
            facing: 0.0,
            lost: 0.0,
            gone: 0.0,
            next: 1.0,
            past: vec![],
            sight: SIGHT_MIN,
            slide: [0.0; 3],
            toward: [0.0; 3],
            glide: [0.0; 3],
            pocket: 0.0,
            edge: 3.0f64.max(1.2 * dot64(at, at).sqrt()),
        };
        f.clearance = f.body.distance(at, unit).max(1e-14);
        f.grain = f.body.floor(at).ln();
        f
    }

    /// Profondeur vue par un des rayons répartis sur l'image.
    fn probe(&self, k: usize) -> f64 {
        let (u, v) = ((k % 5) as f32 * 0.4 - 0.8, (k / 5) as f32 * 0.4 - 0.4);
        let d = to64(norm(add(self.cam.fwd, add(mul(self.cam.right, u), mul(self.cam.up, v)))));
        let mut t = 0.0;
        for _ in 0..60 {
            let e = self.body.distance(offset(self.at, d, t), self.unit);
            t += e;
            if e < 0.01 * t || t > 8.0 * self.unit {
                break;
            }
        }
        t.clamp((0.02 * self.unit).min(self.clearance), 8.0 * self.unit)
    }

    pub fn update(&mut self, dt: f32, hand: &Hand) {
        self.old = (self.at, self.cam);
        self.look_around(dt, hand);
        let moved = self.advance(dt, hand);
        self.rescale(moved, dt);
        self.follow(moved, dt);
        self.window += (0.25 - self.window) * (1.0 - (-dt / 0.7).exp());
        self.classic += (far_look(self.tone) - self.classic) * (1.0 - (-dt / 0.9).exp());
        self.reroot();
        self.look_far(dt);
    }

    /// Regard : la souris est suivie presque aussitôt, les touches en douceur.
    fn look_around(&mut self, dt: f32, hand: &Hand) {
        for i in 0..2 {
            self.look[i] += hand.drag[i];
            self.spin[i].step(hand.turn[i], dt, 0.35);
        }
        self.spin[2].step(hand.roll, dt, 0.35);
        let part = 1.0 - (-dt / 0.012).exp();
        let glance = [0, 1].map(|i| part * self.look[i] + 1.1 * self.spin[i].x * dt);
        self.look = self.look.map(|v| v * (1.0 - part));
        self.cam.glance(glance);
        if hand.face {
            self.facing = 1.5;
        }
        if self.facing > 0.0 {
            self.facing -= dt;
            self.face(dt);
        }
        let (s, c) = (0.9 * self.spin[2].x * dt).sin_cos();
        let up = norm(add(mul(self.cam.up, c), mul(self.cam.right, s)));
        self.cam.fwd = norm(self.cam.fwd);
        self.cam.right = norm(cross(self.cam.fwd, up));
        self.cam.up = cross(self.cam.right, self.cam.fwd);
    }
    /// Tourne vers le cœur de la forme, sans à-coup.
    fn face(&mut self, dt: f32) {
        // De près, le cœur peut être derrière un miroir : on se tourne vers la matière voisine.
        let to = if self.unit < 0.1 || self.gone > 0.0 {
            self.away().map(|v| -v)
        } else {
            let heart = if self.body.is(Fold::Tree) { [0.0, 1.2, 0.0] } else { [0.0; 3] };
            offset(heart, self.at, -1.0)
        };
        let to = norm(to32(to.map(|v| v / dot64(to, to).sqrt().max(1e-300))));
        let x = dot(to, self.cam.right).atan2(dot(to, self.cam.fwd));
        let y = dot(to, self.cam.up).clamp(-1.0, 1.0).asin();
        let k = 1.0 - (-dt / 0.25).exp();
        self.cam.glance([x * k, y * k]);
    }

    /// Déplacement. Renvoie le chemin réellement parcouru, en unités de vue.
    fn advance(&mut self, dt: f32, hand: &Hand) -> f64 {
        // Vitesse proportionnelle à l'échelle : on ralentit en approchant, sans jamais buter.
        for i in 0..3 {
            self.go[i].step(hand.go[i], dt, 0.5);
        }
        let g = self.go.map(|s| s.x);
        let v = add(add(mul(self.cam.right, g[0]), mul(self.cam.up, g[1])), mul(self.cam.fwd, g[2]));
        let v = mul(v, 1.0 / dot(v, v).sqrt().max(1.0));
        let pace = f64::from(dt) * self.pace(hand.speed, dt);
        let mut step = to64(v).map(|x| x * pace);
        // Paroi lisse : rien de plus fin devant soi, on longe vers le détail le plus proche.
        let push = f64::from(dot(v, v).sqrt());
        self.tick = (self.tick + 1) % 5;
        if self.tick == 0 {
            self.toward = if push > 0.2 { self.finer(to64(v)) } else { [0.0; 3] };
        }
        let ease = 1.0 - (-f64::from(dt) / 0.4).exp();
        self.slide = offset(self.slide, offset(self.toward, self.slide, -1.0), ease);
        step = offset(step, self.slide, 1.5 * push * pace);
        // Le relief visible, donc la distance, change avec l'échelle.
        self.clearance = self.body.distance(self.at, self.unit).max(1e-15);
        if self.clearance < 1e-5 * self.unit {
            self.free();
        }
        // Inertie : bloquée puis libérée, la caméra repart en douceur au lieu de trembler.
        let ease = 1.0 - (-f64::from(dt) / 0.1).exp();
        let glide = offset(self.glide, offset(step.map(|v| v / self.unit), self.glide, -1.0), ease);
        let from = self.at;
        self.travel(glide.map(|v| v * self.unit));
        self.glide = offset(self.at, from, -1.0).map(|v| v / self.unit);
        dot64(self.glide, self.glide).sqrt()
    }

    /// Vitesse, en distance par seconde. Elle suit l'échelle de la vue : vite quand il faut
    /// ralentir, peu à peu quand l'espace s'ouvre, sinon s'éloigner d'un bord ferait bondir.
    fn pace(&mut self, speed: f32, dt: f32) -> f64 {
        let scale = self.unit.ln();
        let gap = scale - self.cruise;
        let lag = if gap > 0.0 { 2.5 } else { 0.3 };
        self.cruise += gap * (1.0 - (-f64::from(dt) / lag).exp());
        self.cruise = self.cruise.clamp(scale - 1.4, scale + 1.4);
        // Face à une paroi, l'approche reste toujours moins rapide que l'échelle, qui la suit.
        (0.45 * f64::from(speed) * self.cruise.exp()).min(f64::from(speed).min(5.5) * self.clearance)
    }

    /// Règle l'échelle de la vue sur ce qu'on voit, quelques rayons par image.
    fn rescale(&mut self, moved: f64, dt: f32) {
        for _ in 0..3 {
            self.depths[self.ray] = self.probe(self.ray).ln();
            self.ray = (self.ray + 4) % RAYS;
        }
        let empty = self.depths.iter().all(|d| *d > (7.9 * self.unit).ln());
        self.lost = if empty { self.lost + dt } else { 0.0 };
        let seen = (self.depths.iter().sum::<f64>() / RAYS as f64).exp();
        // Le plus petit détail change d'un coup quand un autre élément devient le plus proche.
        self.grain += (self.body.floor(self.at).ln() - self.grain) * (1.0 - (-f64::from(dt) / 0.3).exp());
        let floor = self.grain.exp();
        let want = seen.clamp(2.0 * self.clearance, 120.0 * self.clearance).clamp(floor, 2.5);
        // D'autant plus vite que l'écart est grand : un zoom rapide ne la sème pas.
        let gap = (want / self.unit).ln();
        // Seulement en se déplaçant : brume, creux et finesse en dépendent, et glisseraient
        // sur la matière dès qu'on tourne la tête. Dans le vide, rien ne peut glisser.
        let cruise = 0.25 * f64::from(dt) * self.unit.min(4.0 * self.clearance);
        let go = if self.lost > 0.3 { 1.0 } else { (moved * self.unit / cruise.max(1e-300)).min(1.0) };
        let rate = (2.0 + 3.0 * gap.abs()).min(8.0 / gap.abs().max(1e-9));
        self.unit *= (gap * (1.0 - (-f64::from(dt) * go * rate).exp())).exp();
    }

    /// Couleurs et lumière ne changent qu'avec le chemin parcouru (en unités de vue).
    fn follow(&mut self, moved: f64, dt: f32) {
        let gap = (self.unit / self.tone).ln();
        let pull = 1.0 - (-2.5 * moved).exp();
        // Trop loin de l'échelle vue, les couleurs deviendraient unies : on rattrape l'excès.
        let excess = gap - gap.clamp(-1.2, 1.2);
        self.tone *= (gap * pull + excess * (1.0 - (-f64::from(dt) / 0.5).exp())).exp();
        // La lumière ne tourne que si elle finirait derrière ce qu'on regarde.
        let want = self.lamp(0.8);
        let cos = dot64(self.sun, want).clamp(-1.0, 1.0);
        let wide = cos.acos() - 1.2;
        if wide > 0.0 {
            let side = offset(want, self.sun, -cos);
            let l = dot64(side, side).sqrt().max(1e-9);
            let (sin, cos) = (wide * (1.0 - (-1.2 * moved).exp())).sin_cos();
            self.sun = offset(self.sun.map(|v| v * cos), side, sin / l);
        }
    }
    /// Lumière portée par la caméra.
    fn lamp(&self, a: f64) -> D3 {
        let c = &self.cam;
        let v = [0.9 * a.cos(), 0.7, -0.35 + 0.5 * a.sin()];
        let d =
            [0, 1, 2].map(|i| f64::from(c.right[i]) * v[0] + f64::from(c.up[i]) * v[1] + f64::from(c.fwd[i]) * v[2]);
        let l = dot64(d, d).sqrt();
        d.map(|x| x / l)
    }
    /// À la prise des commandes, la lumière reste où elle était (voir `march.wgsl::sunlight`).
    pub fn light(&mut self, time: f32) {
        let a = f64::from(time * 0.07);
        self.sun = match self.body {
            Body::Fold(_) => self.lamp(a),
            Body::Orbit(..) => [a.cos() * 0.8, a.sin() * 0.8, 0.6],
        };
    }

    /// Très profond : l'origine passe sur une copie plus petite, sans que l'image change.
    fn reroot(&mut self) {
        self.restore();
        let Body::Fold(w) = &mut self.body else { return };
        let from = if w.shape.fold.inversive() { 1e-8 } else { 1e-4 };
        if self.unit > from {
            self.next = from;
        }
        if self.unit > self.next {
            return;
        }
        self.next = 0.8 * self.unit;
        let world = w.clone();
        let (reach, least) =
            if world.mirrored() { (3.0 * SIGHT, 1.1 * SIGHT) } else { (1.4 * self.sight, 1.1 * SIGHT_MIN) };
        let Some(m) = w.reroot(self.at, self.unit, reach, self.unit < 100.0 * FLOOR) else { return };
        // La copie ne vaut pas mieux que la forme d'où elle vient.
        let reach = reach.min(self.valid()) * self.unit * m.zoom;
        self.past.push(Past { world, back: m.back(), edge: self.edge, reach, least });
        self.shift(&m);
        self.edge = 3.0 + 2.0 * dot64(m.at, m.at).sqrt();
        self.next = from;
    }
    /// La copie ne garde que les environs : avant d'en voir le bout, on reprend la forme quittée.
    fn restore(&mut self) {
        while let Some(p) = self.past.last() {
            if self.valid() > p.least || self.unit * p.back.zoom < 3.0 * FLOOR {
                return;
            }
            let Some(p) = self.past.pop() else { return };
            self.body = Body::Fold(p.world);
            self.shift(&p.back);
            self.edge = p.edge;
            self.next = self.unit;
        }
    }
    /// Distance jusqu'où la forme est exacte, en unités de vue.
    fn valid(&self) -> f64 {
        self.past.last().map_or(f64::MAX, |p| {
            let trail = offset(self.at, p.back.from, -1.0);
            (p.reach - dot64(trail, trail).sqrt()) / self.unit
        })
    }
    /// Portée du regard : aussi loin que la forme est exacte. Très profond, certaines formes
    /// n'ont de copie fidèle que de près : la portée baisse peu à peu jusqu'à en trouver une.
    fn look_far(&mut self, dt: f32) {
        let mut want = SIGHT;
        if let Body::Fold(w) = &self.body
            && !w.mirrored()
        {
            let from = if w.shape.fold.inversive() { 1e-8 } else { 1e-4 };
            want *= (self.unit / from).min(1.0).powf(0.75);
        }
        let want = want.max(SIGHT_MIN).ln();
        let ease = 1.0 - (-f64::from(dt) / 0.5).exp();
        let sight = (self.sight.ln() + (want - self.sight.ln()) * ease).exp();
        self.sight = sight.min(self.valid() / 1.05).max(1.0);
    }
    /// Passe tout ce qui a une place, une direction ou une taille dans le nouveau repère.
    fn shift(&mut self, m: &Move) {
        let turn = |c: Camera| Camera {
            pos: c.pos,
            right: to32(m.turn(to64(c.right))),
            up: to32(m.turn(to64(c.up))),
            fwd: to32(m.turn(to64(c.fwd))),
        };
        self.old = (m.place(self.old.0), turn(self.old.1));
        (self.at, self.cam) = (m.place(self.at), turn(self.cam));
        (self.glide, self.slide, self.toward) = (m.turn(self.glide), m.turn(self.slide), m.turn(self.toward));
        self.sun = m.turn(self.sun);
        self.sky = self.sky.map(|v| m.turn(v));
        for v in [&mut self.unit, &mut self.tone, &mut self.clearance, &mut self.pocket] {
            *v *= m.zoom;
        }
        let grow = m.zoom.ln();
        self.depths = self.depths.map(|d| d + grow);
        for v in [&mut self.grain, &mut self.cruise, &mut self.gone] {
            *v += grow;
        }
    }

    /// profondeur, origine, échelle/dégagement, parois, tours
    pub fn inner(&self) -> String {
        let mut p = [[0.0; 4]; PARAMS];
        self.fill(&mut p, 1.0);
        let h = p[COUNTS];
        format!(
            "{:.4},{:.2},{:.2},{},{}",
            (self.unit.ln() - self.gone) / std::f64::consts::LN_10,
            self.gone / std::f64::consts::LN_10,
            self.unit / self.clearance,
            h[2],
            h[1].max(h[3])
        )
    }

    /// Coupe l'élan (essais).
    pub fn rest(&mut self) {
        (self.glide, self.slide) = ([0.0; 3], [0.0; 3]);
        (self.go, self.spin, self.look) = ([Spring::at(0.0); 3], [Spring::at(0.0); 3], [0.0; 2]);
    }

    /// Direction du détail plus fin le plus proche, si l'on bute sur du lisse.
    fn finer(&self, ahead: D3) -> D3 {
        if !self.body.smooth() {
            return [0.0; 3];
        }
        let here = self.body.floor(self.at);
        if self.unit > 1.6 * here {
            return [0.0; 3];
        }
        let mut best = (0.0, [0.0; 3]);
        for d in witnesses(1.0, 360).iter().step_by(5) {
            for r in [0.4, 1.0, 2.5, 6.0] {
                let q = offset(self.at, *d, r * self.unit);
                if self.body.distance(q, self.unit) <= 0.0 {
                    break;
                }
                // Plus fin, plus près, et plutôt devant.
                let gain = (here / self.body.floor(q)).ln() - 0.35 * (1.0 + r).ln() + 0.25 * dot64(*d, ahead);
                if gain > best.0 + 0.3 {
                    best = (gain, *d);
                }
            }
        }
        best.1
    }

    /// Avance sans jamais entrer dans la matière ; contre elle, on glisse le long.
    fn travel(&mut self, step: D3) {
        let mut floor = 0.15 * self.grain.exp().min(self.body.floor(self.at));
        // L'approche permise change d'un coup quand une paroi plus grande devient la plus proche.
        // On peut alors se trouver déjà trop près : sans tolérance, le milieu d'une poche
        // étroite serait un piège, puisque tout pas y rapproche d'une paroi.
        self.pocket = if self.clearance < floor { self.pocket.max(self.clearance) } else { 0.0 };
        if self.pocket > 0.0 {
            floor = floor.min(PASS * self.pocket);
        }
        let whole = dot64(step, step).sqrt();
        if whole <= 0.0 {
            return;
        }
        let mut out = None;
        // Au plus près permis, l'avance vers la paroi s'éteint peu à peu au lieu de buter.
        let mut step = step;
        if self.clearance < 3.0 * floor {
            let away = self.away();
            let into = (dot64(step, away) / dot64(away, away).max(1e-60)).min(0.0);
            let keep = ((self.clearance / floor - 1.0) / 2.0).clamp(0.0, 1.0);
            step = offset(step, away, -(1.0 - keep) * into);
            out = Some(away);
        }
        // Près d'une paroi mince, la distance change d'un coup : on retente plus court.
        for (i, part) in [1.0, 0.25, 0.06].into_iter().enumerate() {
            let mut step = step.map(|v| v * part * (0.4 * self.clearance / whole).min(1.0));
            for _ in 0..3 {
                let to = offset(self.at, step, 1.0);
                let far = dot64(to, to) >= self.edge * self.edge;
                if self.settle(to, floor, i > 0 && self.body.smooth()) {
                    return;
                }
                let away = if far { self.at.map(|v| -v) } else { *out.get_or_insert_with(|| self.away()) };
                let into = (dot64(step, away) / dot64(away, away).max(1e-60)).min(0.0);
                step = offset(step, away, -1.02 * into);
            }
        }
        // Coincé dans un creux : on s'en décolle, le glissement fera le reste.
        let away = out.unwrap_or_else(|| self.away());
        let l = dot64(away, away).sqrt().max(1e-300);
        self.settle(offset(self.at, away, (0.03 * self.clearance).min(whole) / l), 0.0, false);
    }
    /// S'y place si l'endroit est libre. `short` : pas si court que rien n'a pu être traversé.
    fn settle(&mut self, to: D3, floor: f64, short: bool) -> bool {
        let d = self.body.distance(to, self.unit);
        let ok = dot64(to, to) < self.edge * self.edge
            && d > 0.0
            && (d > floor && (short || d > 0.3 * self.clearance) || d > self.clearance);
        if ok {
            (self.at, self.clearance) = (to, d);
        }
        ok
    }
    /// Un détail devenu visible en approchant peut apparaître sur la caméra, qui ne pourrait
    /// plus bouger. On la replace au point libre le plus proche, trop près pour que cela se voie.
    fn free(&mut self) {
        for reach in [1e-3, 3e-3, 1e-2] {
            let spots = witnesses(reach * self.unit, 360).into_iter().step_by(5).map(|w| offset(self.at, w, 1.0));
            let best = spots.map(|q| (self.body.distance(q, self.unit), q)).max_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((d, q)) = best
                && d > 0.1 * reach * self.unit
            {
                (self.at, self.clearance) = (q, d);
                return;
            }
        }
    }
    /// Direction qui s'éloigne de la matière.
    fn away(&self) -> D3 {
        let h = 0.3 * self.clearance;
        [X, Y, Z].map(|a| {
            self.body.distance(offset(self.at, a, h), self.unit) - self.body.distance(offset(self.at, a, -h), self.unit)
        })
    }

    /// Remplit les paramètres du rendu ; `fov` : ouverture.
    pub fn fill(&self, p: &mut Params, fov: f32) {
        let e = |a: V3, w: f32| [a[0], a[1], a[2], w];
        let (o, c) = (&self.old.1, &self.cam);
        // Positions comptées depuis la caméra : le 32 bits garde tous ses chiffres.
        p[EYE] = [0.0, 0.0, 0.0, self.classic];
        p[RIGHT] = e(c.right, fov);
        // Plus petite profondeur visible : le détail doit suivre jusque-là.
        p[UP] = e(c.up, (0.3 * self.clearance / self.unit).clamp(1e-6, 0.02) as f32);
        p[AHEAD] = e(c.fwd, matches!(self.body, Body::Fold(_)) as u8 as f32);
        p[OLD_EYE] = e(to32(offset(self.old.0, self.at, -1.0)), self.sight as f32);
        (p[OLD_RIGHT], p[OLD_UP], p[OLD_AHEAD]) = (e(o.right, 0.0), e(o.up, 0.0), e(o.fwd, 0.0));
        p[ORIGIN] = e(to32(self.at), self.unit as f32);
        match &self.body {
            Body::Fold(w) => {
                w.shape.fill(p);
                let [first, flats] = w.track(self.at, self.unit, self.clearance, self.tone, self.sight, p);
                p[FORM] = [w.shape.scale, first, 1.0, flats];
            }
            Body::Orbit(s, a, b) => {
                single::track(*s, self.at, *a, *b, self.unit, self.sight, p);
                p[FORM] = [*a, *b, 1.0, 0.0];
                if *s == orbit::Shape::Julia {
                    p[JULIA] = orbit::julia_constant(*a, *b);
                }
            }
        }
        let [up, fwd] = self.sky.map(to32);
        p[SKY_UP] = [p[SKY_UP][0], up[0], up[1], up[2]];
        p[TONE] = [self.tone as f32, self.window, fwd[0], fwd[1]];
        p[SUN] = e(to32(self.sun), fwd[2]);
    }
}
