//! Contrôle manuel : vol libre dans les volumes, déplacement libre dans les fractales 2D.
//!
//! La caméra est suivie en 64 bits. La carte graphique, en 32 bits, ne reçoit que l'écart à
//! la caméra et la trajectoire de celle-ci à travers les replis (`Track`) : elle garde ainsi
//! tous ses chiffres, où que l'on soit.
use super::big::Big;
use super::flight::{DEEP_CAP, Formula, Level, Plan, Sample, Tracing};
use super::folds::{Fold, Shape};
use super::orbit::{self, Camera, V3, add, cross, dot, mul, norm};
use super::{Spring, smooth_to};
use std::sync::Arc;

pub type D3 = [f64; 3];
fn dd(a: D3, b: D3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn plus(a: D3, b: D3, k: f64) -> D3 {
    [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
}
fn wide(a: V3) -> D3 {
    a.map(f64::from)
}
fn thin(a: D3) -> V3 {
    a.map(|v| v as f32)
}

/// Commandes de l'utilisateur, de -1 à 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hand {
    /// Droite, haut, avant.
    pub go: V3,
    /// Regard : droite, haut.
    pub turn: [f32; 2],
    pub roll: f32,
    pub speed: f32,
    /// Glissement de la souris depuis la dernière image, en demi-hauteurs d'écran.
    pub drag: [f32; 2],
    /// Crans de zoom, et point visé (demi-hauteurs d'écran, depuis le centre).
    pub zoom: f32,
    pub aim: [f32; 2],
    /// Se remettre face à la forme.
    pub face: bool,
}

// ---------------------------------------------------------------- volumes

const H: f64 = std::f64::consts::FRAC_1_SQRT_2;
const X: D3 = [1.0, 0.0, 0.0];
const Y: D3 = [0.0, 1.0, 0.0];
const Z: D3 = [0.0, 0.0, 1.0];
const ICO: D3 = [-0.5, -0.809_017, 0.309_017];
/// Chaque repli est une suite de miroirs. Mêmes replis que `Shape::folded`.
const CUBE: &[D3] = &[X, Y, Z, [H, -H, 0.0], [H, 0.0, -H], [0.0, H, -H]];
const TETRA: &[D3] = &[[H, H, 0.0], [H, 0.0, H], [0.0, H, H]];
const ICOSA: &[D3] = &[X, Y, ICO, X, Y, ICO, X, Y, ICO, X, Y, ICO, X, Y, ICO];
const FLAKE: &[D3] = &[X, Y, Z, [0.866_025_4, -0.5, 0.0], [0.5, -0.866_025_4, 0.0], [H, 0.0, -H]];
const TREE: &[D3] = &[X, Z];

fn mirrors(f: Fold, n: usize) -> &'static [D3] {
    match f {
        Fold::Sponge | Fold::Octa => CUBE,
        Fold::Hybrid if n % 2 == 0 => CUBE,
        Fold::Crystal | Fold::Hybrid => TETRA,
        Fold::Icosa | Fold::Dodeca => ICOSA,
        Fold::Flake => FLAKE,
        Fold::Tree => TREE,
        Fold::Bubbles | Fold::Vaults => &[],
    }
}

/// Un tour de la forme : nouveau point, agrandissement, et marge avant qu'un voisin ne
/// subisse un autre repli. `frame` suit la rotation subie.
fn turn(s: &Shape, p: &mut D3, frame: &mut [D3; 3], n: usize) -> (f64, f64) {
    let mut room = f64::MAX;
    if s.fold.inversive() {
        let k = f64::from(s.scale);
        for i in 0..3 {
            let size = f64::from(s.offset[i]);
            if s.fold == Fold::Bubbles {
                p[i] -= 2.0 * (0.5 * p[i] + 0.5).floor();
                room = room.min(1.0 - p[i].abs());
            } else {
                room = room.min((p[i].abs() - size).abs());
                if p[i].abs() > size {
                    p[i] = 2.0 * size * p[i].signum() - p[i];
                }
            }
        }
        let r2 = dd(*p, *p).max(1e-9);
        room = room.min(r2.sqrt());
        if s.fold == Fold::Vaults {
            room = room.min((r2.sqrt() - k.sqrt()).abs());
        }
        if s.fold == Fold::Bubbles || r2 < k {
            *p = p.map(|v| v * k / r2);
            return (k / r2, room);
        }
        return (1.0, room);
    }
    for &m in mirrors(s.fold, n) {
        let d = dd(*p, m);
        room = room.min(d.abs());
        if d < 0.0 {
            *p = plus(*p, m, -2.0 * d);
            *frame = frame.map(|c| plus(c, m, -2.0 * dd(c, m)));
        }
    }
    let (k, shift) = (f64::from(s.scale), wide(s.shift));
    let rows = s.rot.map(wide);
    let q = rows.map(|r| dd(r, *p) * k);
    *frame = frame.map(|c| rows.map(|r| dd(r, c)));
    *p = plus(q, shift, -1.0);
    if s.fold == Fold::Sponge || s.fold == Fold::Hybrid && n % 2 == 0 {
        room = room.min((q[2] - 0.5 * shift[2]).abs() / k);
        if q[2] < 0.5 * shift[2] {
            p[2] = q[2];
        }
    }
    (k, room)
}

fn trunk(s: &Shape, p: D3) -> f64 {
    let h = p[1].clamp(0.0, 1.0);
    let q = [p[0], p[1] - h, p[2]];
    dd(q, q).sqrt() - f64::from(s.offset[0]) * (1.0 + h * (1.0 / f64::from(s.scale) - 1.0))
}

/// Troncs, bulles et voûtes sont lisses : inutile d'approcher bien plus près que leur
/// taille. Renvoie celle de l'élément le plus proche.
fn grain(s: &Shape, c: D3) -> f64 {
    let (mut p, mut k, mut frame) = (c, 1.0f64, [X, Y, Z]);
    let tree = s.fold == Fold::Tree;
    let mut best = if tree { (trunk(s, p), 1.0) } else { (f64::MAX, 1.0) };
    for n in 0..DEEP {
        let d = if tree {
            k *= turn(s, &mut p, &mut frame, n).0;
            trunk(s, p) / k
        } else {
            solid(s, p, n) / k
        };
        if d < best.0 {
            best = (d, k);
        }
        if !tree {
            k *= turn(s, &mut p, &mut frame, n).0;
        }
        if tree && dd(p, p) > 400.0 || k > 1e12 {
            break;
        }
    }
    let size = match s.fold {
        Fold::Tree => 4.0 * f64::from(s.offset[0]),
        Fold::Bubbles => 0.7 * f64::from(s.offset[0]),
        _ => 0.2,
    };
    (size / best.1).max(1e-11)
}
/// Volume plein d'un tour des formes à inversion, au point replié.
fn solid(s: &Shape, p: D3, n: usize) -> f64 {
    let mut q = p;
    if s.fold == Fold::Bubbles {
        q = q.map(|v| v - 2.0 * (0.5 * v + 0.5).floor());
        return dd(q, q).sqrt() - f64::from(s.offset[0]);
    }
    let mut flat = *s;
    flat.scale = 0.0; // aucune inversion : seulement le repli
    turn(&flat, &mut q, &mut [X, Y, Z], n);
    let rxy = q[0].hypot(q[1]);
    (rxy - 0.92784).max((rxy * q[2]).abs() / dd(q, q).sqrt().max(1e-9))
}

/// Distance à la matière en 64 bits. Même formule que `Shape::distance`.
pub fn distance(s: &Shape, c: D3, unit: f64) -> f64 {
    let (mut p, mut k, mut frame) = (c, 1.0f64, [X, Y, Z]);
    if s.fold.inversive() {
        let mut d = f64::MAX;
        for n in 0..DEEP {
            d = d.min(solid(s, p, n) / k);
            k *= turn(s, &mut p, &mut frame, n).0;
            if k * unit > 1200.0 {
                break;
            }
        }
        return 0.7 * d;
    }
    let tree = s.fold == Fold::Tree;
    let crown = 1.0 / (1.0 - 1.0 / f64::from(s.scale)) + 0.4;
    let mut d = if tree { trunk(s, p) } else { 0.0 };
    for n in 0..DEEP {
        k *= turn(s, &mut p, &mut frame, n).0;
        if tree {
            let (b, w) = (trunk(s, p) / k, 0.10 / k);
            let h = (w - (d - b).abs()).max(0.0) / w;
            d = d.min(b) - h * h * w * 0.25;
            if (dd(p, p).sqrt() - crown) / k > d {
                break;
            }
        }
        if dd(p, p) > 400.0 || k * unit > 1200.0 {
            break;
        }
    }
    if tree { 0.8 * d } else { (dd(p, p).sqrt() - 1.0) / k }
}
const DEEP: usize = 90;

/// Lignes de paramètres décrivant la trajectoire de la caméra.
pub const TRACK: usize = 48;
const LEVELS: usize = TRACK / 4;

/// Trajectoire de la caméra à travers les replis, telle que la lisent `kifs.wgsl` et
/// `inversion.wgsl`. Renvoie le nombre de paliers.
fn track(s: &Shape, c: D3, unit: f64, out: &mut [[f32; 4]]) -> usize {
    let (mut p, mut k, mut frame) = (c, 1.0f64, [X, Y, Z]);
    if s.fold.inversive() || s.fold == Fold::Tree {
        // Un repère par tour, avec le carré de sa marge.
        for n in 0..TRACK {
            let [x, y, z] = thin(p);
            let (grow, room) = turn(s, &mut p, &mut frame, n);
            let last = n == TRACK - 1 || k * unit > 0.05;
            let near = if last { -1.0 } else { (0.98 * room).min(0.03).powi(2) };
            out[n] = [x, y, z, near as f32];
            if last {
                return n + 1;
            }
            k *= grow;
        }
        return TRACK;
    }
    // Replis en miroirs : plusieurs tours se résument à une rotation et un agrandissement,
    // valables jusqu'au premier pli.
    let mut all = vec![(p, k, frame, f64::MAX)];
    let mut margin = f64::MAX;
    while k * unit < 0.05 && all.len() < DEEP {
        let (grow, room) = turn(s, &mut p, &mut frame, all.len() - 1);
        margin = margin.min(0.98 * room / k);
        k *= grow;
        all.push((p, k, frame, margin));
    }
    // Du plus profond au plus large : chacun prend le relais avant que le 32 bits manque.
    let mut at = all.len() - 1;
    for l in 0..LEVELS {
        let (p, k, m, margin) = all[at];
        for i in 0..3 {
            let row = [m[0][i] * k, m[1][i] * k, m[2][i] * k, p[i]];
            out[4 * l + i] = row.map(|v| v as f32);
        }
        let reach = if at == 0 { 1e30 } else { (margin * margin) as f32 };
        out[4 * l + 3] = [reach, k as f32, at as f32, 0.0];
        if at == 0 {
            return l + 1;
        }
        at = if l == LEVELS - 2 { 0 } else { (0..at).find(|&j| all[j].1 * margin > 2e-3).unwrap_or(at - 1) };
    }
    LEVELS
}

#[derive(Clone, Copy)]
pub enum Body {
    Fold(Shape),
    /// Forme, puissance, torsion.
    Orbit(orbit::Shape, f32, f32),
}
impl Body {
    pub fn distance(&self, c: D3, unit: f64) -> f64 {
        match self {
            Body::Fold(s) => distance(s, c, unit),
            Body::Orbit(s, a, b) => f64::from(s.distance(thin(c), *a, *b, 9)),
        }
    }
    /// Plus petite échelle utile en ce point.
    fn floor(&self, c: D3) -> f64 {
        match self {
            Body::Fold(s) if s.fold == Fold::Tree || s.fold.inversive() => grain(s, c),
            Body::Fold(_) => 1e-11,
            Body::Orbit(..) => 0.012,
        }
    }
}

/// Caméra libre dans un volume.
pub struct Fly {
    pub body: Body,
    pub at: D3,
    /// Repère de la caméra ; `pos` ne sert pas.
    cam: Camera,
    old: (D3, Camera),
    /// Échelle de la vue : profondeur moyenne de ce qu'on regarde.
    pub unit: f64,
    pub clearance: f64,
    go: [Spring; 3],
    spin: [Spring; 3],
    look: [f32; 2],
    /// Profondeurs vues, relues une par image (logarithmes).
    depths: [f64; RAYS],
    ray: usize,
    /// Temps restant pour se remettre face à la forme.
    facing: f32,
    /// Secondes passées à ne voir que du vide.
    pub lost: f32,
}
const RAYS: usize = 15;

impl Fly {
    pub fn new(body: Body, at: D3, cam: Camera, unit: f64) -> Self {
        let mut f = Self {
            body,
            at,
            cam,
            old: (at, cam),
            unit,
            clearance: 0.0,
            go: [Spring::at(0.0); 3],
            spin: [Spring::at(0.0); 3],
            look: [0.0; 2],
            depths: [unit.ln(); RAYS],
            ray: 0,
            facing: 0.0,
            lost: 0.0,
        };
        f.clearance = f.body.distance(at, unit).max(1e-12);
        f
    }

    /// Profondeur vue par un des rayons répartis sur l'image.
    fn probe(&self, k: usize) -> f64 {
        let (u, v) = ((k % 5) as f32 * 0.4 - 0.8, (k / 5) as f32 * 0.4 - 0.4);
        let d = wide(norm(add(self.cam.fwd, add(mul(self.cam.right, u), mul(self.cam.up, v)))));
        let mut t = 0.0;
        for _ in 0..60 {
            let e = self.body.distance(plus(self.at, d, t), self.unit);
            t += e;
            if e < 0.01 * t || t > 8.0 * self.unit {
                break;
            }
        }
        t.clamp(0.02 * self.unit, 8.0 * self.unit)
    }

    pub fn update(&mut self, dt: f32, hand: &Hand) {
        self.old = (self.at, self.cam);
        // Regard : la souris est suivie presque aussitôt, les touches en douceur.
        for i in 0..2 {
            self.look[i] += hand.drag[i];
            self.spin[i].step(hand.turn[i], dt, 0.35);
        }
        self.spin[2].step(hand.roll, dt, 0.35);
        let part = 1.0 - (-dt / 0.05).exp();
        let glance = [0, 1].map(|i| part * self.look[i] + 1.1 * self.spin[i].x * dt);
        self.look = self.look.map(|v| v * (1.0 - part));
        self.cam.glance(glance);
        if hand.face {
            self.facing = 1.5;
        }
        if self.facing > 0.0 {
            // On tourne vers le cœur de la forme, sans à-coup.
            self.facing -= dt;
            let heart = if matches!(self.body, Body::Fold(s) if s.fold == Fold::Tree) { [0.0, 1.2, 0.0] } else { [0.0; 3] };
            let to = norm(thin(plus(heart, self.at, -1.0)));
            let x = dot(to, self.cam.right).atan2(dot(to, self.cam.fwd));
            let y = dot(to, self.cam.up).clamp(-1.0, 1.0).asin();
            let k = 1.0 - (-dt / 0.25).exp();
            self.cam.glance([x * k, y * k]);
        }
        let (s, c) = (0.9 * self.spin[2].x * dt).sin_cos();
        let up = norm(add(mul(self.cam.up, c), mul(self.cam.right, s)));
        self.cam.fwd = norm(self.cam.fwd);
        self.cam.right = norm(cross(self.cam.fwd, up));
        self.cam.up = cross(self.cam.right, self.cam.fwd);

        // Vitesse proportionnelle à l'échelle : on ralentit en approchant, sans jamais buter.
        for i in 0..3 {
            self.go[i].step(hand.go[i], dt, 0.5);
        }
        let g = self.go.map(|s| s.x);
        let v = add(add(mul(self.cam.right, g[0]), mul(self.cam.up, g[1])), mul(self.cam.fwd, g[2]));
        let v = mul(v, 1.0 / dot(v, v).sqrt().max(1.0));
        let pace = 0.45 * f64::from(hand.speed * dt) * self.unit.min(4.0 * self.clearance);
        self.travel(wide(v).map(|x| x * pace));

        // Échelle de la vue, un rayon par image.
        self.depths[self.ray] = self.probe(self.ray).ln();
        self.ray = (self.ray + 1) % RAYS;
        let empty = self.depths.iter().all(|d| *d > (7.9 * self.unit).ln());
        self.lost = if empty { self.lost + dt } else { 0.0 };
        let seen = (self.depths.iter().sum::<f64>() / RAYS as f64).exp();
        let floor = self.body.floor(self.at);
        let want = seen.clamp(2.0 * self.clearance, 30.0 * self.clearance).clamp(floor, 2.5);
        let ease = 1.0 - (-f64::from(dt) / 0.5).exp();
        self.unit *= ((want / self.unit).ln() * ease).exp();
    }

    /// Avance sans jamais entrer dans la matière ; contre elle, on glisse le long.
    fn travel(&mut self, mut step: D3) {
        let floor = 0.15 * self.body.floor(self.at);
        for _ in 0..3 {
            let len = dd(step, step).sqrt();
            if len <= 0.0 {
                return;
            }
            let k = (0.4 * self.clearance / len).min(1.0);
            let to = plus(self.at, step, k);
            let d = self.body.distance(to, self.unit);
            if dd(to, to) < 9.0 && (d > floor && d > 0.3 * self.clearance || d > self.clearance) {
                (self.at, self.clearance) = (to, d);
                return;
            }
            // Direction qui s'éloigne de l'obstacle, ou du bord du monde.
            let out = if dd(to, to) >= 9.0 {
                self.at.map(|v| -v)
            } else {
                let h = 0.3 * self.clearance;
                [X, Y, Z].map(|a| {
                    self.body.distance(plus(self.at, a, h), self.unit)
                        - self.body.distance(plus(self.at, a, -h), self.unit)
                })
            };
            let l2 = dd(out, out).max(1e-60);
            let into = (dd(step, out) / l2).min(0.0);
            step = plus(step, out, -1.02 * into);
        }
    }

    /// Remplit les paramètres du rendu ; `fov` : ouverture.
    pub fn fill(&self, p: &mut [[f32; 4]], fov: f32) {
        let e = |a: V3, w: f32| [a[0], a[1], a[2], w];
        let (o, c) = (&self.old.1, &self.cam);
        let fold = matches!(self.body, Body::Fold(_));
        // Volumes à échelle unique : positions depuis leur centre. Sinon, depuis la caméra.
        let zero = if fold { self.at } else { [0.0; 3] };
        p[0] = e(thin(plus(self.at, zero, -1.0)), 0.0);
        p[1] = e(c.right, fov);
        p[2] = e(c.up, 0.0);
        p[3] = e(c.fwd, fold as u8 as f32);
        p[4] = e(thin(plus(self.old.0, zero, -1.0)), 0.0);
        (p[5], p[6], p[7]) = (e(o.right, 0.0), e(o.up, 0.0), e(o.fwd, 0.0));
        match &self.body {
            Body::Fold(s) => {
                p[8] = e(thin(self.at), self.unit as f32);
                super::shape_rows(s, p);
                let n = track(s, self.at, self.unit, &mut p[super::STOPS..]);
                p[9] = [s.scale, n as f32, 1.0, 0.0];
            }
            Body::Orbit(s, a, b) => {
                p[8] = [0.0, 0.0, 0.0, 1.0];
                p[9] = [*a, *b, 0.0, 1.0];
                if *s == orbit::Shape::Julia {
                    p[10] = orbit::julia_constant(*a, *b);
                }
            }
        }
    }
}

// ---------------------------------------------------------------- fractales 2D

const NX: usize = 26;
const NY: usize = 14;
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
    origin: [Big; 2],
    tracing: Option<(Tracing, [f64; 2])>,
    off: [f64; 2],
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
    target: Level,
    samples: Vec<Option<Sample>>,
    /// Vue précédente : écart, rayon, angle.
    old: ([f64; 2], f64, f32),
    /// Endroit le plus détaillé de la vue, en rayons depuis son centre.
    detail: [f64; 2],
    /// Dézoome jusqu'à retrouver du détail.
    back: bool,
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
            self.wanted += f64::from(3.0 * dt);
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
            let k = self.samples.len() * 137 % (NX * NY);
            let at = place(k);
            self.samples.push(self.plan.escape(&skip, r, [shift[0] + at[0], shift[1] + at[1]], cap));
            if self.samples.len() == NX * NY {
                let l = Level::of(&self.samples, 1.0);
                let near = |i: &usize| self.samples[*i].map_or(9.0, |s| s.dist) + 0.1 * place(i * 137 % (NX * NY)).map(f64::abs).iter().sum::<f64>();
                self.detail = (0..NX * NY).min_by(|a, b| near(a).total_cmp(&near(b))).map_or([0.0; 2], |i| place(i * 137 % (NX * NY)));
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

    pub fn fill(&mut self, p: &mut [[f32; 4]], warp: f32, phase: f32, pulse: f32) {
        let lr = self.log_radius - f64::from(pulse);
        let r = lr.exp();
        let shift = spin(self.off, -self.angle).map(|v| v / r);
        let (o, lo, a) = self.old;
        let old = spin(o, -a).map(|v| v / lo.exp());
        let (dr, da) = ((lr - lo).exp(), f64::from(self.angle - a));
        self.plan.lay(p, r, 2.3 + shift[0].hypot(shift[1]), &self.level, self.angle, warp, phase);
        p[4] = [dr * da.cos(), dr * da.sin(), old[0], old[1]].map(|v| v as f32);
        (p[5][2], p[5][3]) = (shift[0] as f32, shift[1] as f32);
        self.old = (self.off, lr, self.angle);
    }
}

/// Place d'un point de mesure dans la vue, en rayons.
fn place(k: usize) -> [f64; 2] {
    let at = |i: usize, n: usize| (i as f64 + 0.5) / n as f64 * 2.0 - 1.0;
    [at(k % NX, NX) * 16.0 / 9.0, at(k / NX, NY)]
}
impl Map {
    /// Endroit le plus détaillé, en demi-hauteurs d'écran depuis le centre (essais).
    pub fn detail(&self) -> [f32; 2] {
        spin(self.detail, -self.angle).map(|v| v as f32)
    }
}
impl Plan {
    /// Vrai si une trajectoire de recalage suit celle du centre.
    fn tail(&self) -> bool {
        self.rebase > 0
    }
}

fn spin(v: [f64; 2], a: f32) -> [f64; 2] {
    let (s, c) = f64::from(a).sin_cos();
    [v[0] * c - v[1] * s, v[0] * s + v[1] * c]
}

impl Formula {
    pub fn code(self) -> f64 {
        match self {
            Formula::Mandelbrot => 0.0,
            Formula::Julia(_) => 1.0,
            Formula::Ship => 2.0,
            Formula::Tricorn => 3.0,
        }
    }
}

/// Zoom guidé vers le détail, bien plus bas que le 64 bits : la vue ne doit jamais se vider.
#[test]
fn zoom_2d_sans_fond() {
    use super::Rng;
    for which in 0..super::flight::FORMULAS {
        let plan = super::flight::search(&mut Rng::new(5), 1, which).unwrap();
        let r = plan.start_radius.ln();
        let mut m = Map::new(Arc::new(plan), r, 0.4, [0.0; 2]);
        let mut id = 0;
        for i in 0..100 * 160 {
            let mut hand = Hand { speed: 1.0, ..Default::default() };
            if i % 100 == 99 {
                (hand.zoom, hand.aim) = (9.0, m.detail());
            }
            m.update(1.0 / 60.0, &hand, &mut id);
            if i % 100 == 98 && (i / 100 % 10 == 0 || m.lost > 0.0) {
                let l = &m.target;
                println!(
                    "{which} tour {} rayon 1e{:.0} : couleurs {:.0}..{:.0}, tours {:.0}, uni {:.2}, plein {:.2}, trajectoire {}, morceaux {}, écart {:.1e}, proches de zéro {}",
                    i / 100, m.log_radius / 2.302585, l.lo, l.hi, l.max_iter, l.flat, l.inside, m.plan.orbit.len(), m.origin[0].limbs(),
                    m.off[0].hypot(m.off[1]) / m.log_radius.exp(), m.plan.tiny.len()
                );
            }
            assert!(m.lost < 3.0, "{which} : vue vide à 1e{:.0}", m.log_radius / 2.302585);
        }
    }
}
