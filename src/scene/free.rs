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
                    frame.iter_mut().for_each(|c| c[i] = -c[i]);
                }
            }
        }
        let r2 = dd(*p, *p).max(1e-9);
        room = room.min(r2.sqrt());
        if s.fold == Fold::Vaults {
            room = room.min((r2.sqrt() - k.sqrt()).abs());
        }
        if s.fold == Fold::Bubbles || r2 < k {
            let axis = p.map(|v| v / r2.sqrt());
            *frame = frame.map(|c| plus(c, axis, -2.0 * dd(c, axis)));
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
/// taille. Renvoie celle du plus grand élément parmi les plus proches.
fn grain(w: &World, c: D3) -> f64 {
    let s = &w.shape;
    let (mut p, mut k, mut frame) = (c, 1.0f64, [X, Y, Z]);
    let tree = s.fold == Fold::Tree;
    let size = match s.fold {
        Fold::Tree => 4.0 * f64::from(s.offset[0]),
        Fold::Bubbles => 0.7 * f64::from(s.offset[0]),
        _ => 0.2,
    };
    // (distance, taille)
    let mut near = [(f64::MAX, 0.0); DEEP + 9];
    let mut n = 0;
    for f in &w.flats {
        near[n] = (f.distance(c), f.size.min(0.3));
        n += 1;
    }
    let mut low = near.iter().fold(f64::MAX, |m, v| m.min(v.0));
    for i in 0..DEEP {
        let d = if tree { trunk(s, p) } else { solid(s, p, i) } / k;
        near[n] = (d, size / k);
        n += 1;
        low = low.min(d);
        k *= turn(s, &mut p, &mut frame, i).0;
        // Les éléments suivants sont trop petits pour changer le résultat.
        if tree && dd(p, p) > 400.0 || k * low > 1e4 || k > 1e15 {
            break;
        }
    }
    // Le plus proche décide ; un voisin bien plus grand retient aussi, mais bien moins :
    // assez pour ne pas emplir l'écran d'une seule paroi, sans jamais arrêter la descente.
    let first = near[..n].iter().min_by(|a, b| a.0.total_cmp(&b.0)).map_or(0.0, |v| v.1);
    let close = near[..n].iter().filter(|v| v.0 <= 1.2 * low);
    close.fold(first.max(FLOOR), |m, v| m.max(0.1 * v.1))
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

/// Même volume, avec son signe : (distance, vrai si la paroi est sans épaisseur).
fn signed(s: &Shape, p: D3, n: usize) -> (f64, bool) {
    if s.fold == Fold::Bubbles {
        return (solid(s, p, n), false);
    }
    let size = wide(s.offset);
    let q = [0, 1, 2].map(|i| if p[i].abs() > size[i] { 2.0 * size[i] * p[i].signum() - p[i] } else { p[i] });
    let rxy = q[0].hypot(q[1]);
    let sheet = rxy * q[2] / dd(q, q).sqrt().max(1e-9);
    if rxy - 0.92784 > sheet.abs() { (rxy - 0.92784, false) } else { (sheet, true) }
}

/// Hybride : la forme est coupée net le long de plans. On tient compte de la matière qui
/// commence juste derrière, sinon la caméra la découvrirait en la traversant.
fn beyond_cuts(w: &World, c: D3, unit: f64, direct: f64) -> f64 {
    let s = &w.shape;
    let half = 0.5 * f64::from(s.shift[2]);
    let mut best = direct;
    let rest = |mut p: D3, mut k: f64, from: usize| {
        let mut frame = [X, Y, Z];
        for n in from..DEEP {
            if dd(p, p) > 400.0 || k * unit > 1200.0 {
                break;
            }
            k *= turn(s, &mut p, &mut frame, n).0;
        }
        (dd(p, p).sqrt() - 1.0) / k
    };
    let mut p = c;
    for (i, wall) in w.walls.iter().enumerate() {
        let d = dd(p, wall.n) + wall.c;
        if wall.jump != 0.0 && d.abs() < best {
            // Au pied du mur, vu de l'autre côté.
            let foot = plus(p, wall.n, -d);
            let foot = if d >= 0.0 { plus(foot, wall.n, -wall.jump) } else { foot };
            let q = w.walls[i + 1..].iter().fold(foot, |q, w| w.pass(q));
            best = best.min(d.abs() + rest(q, 1.0, 0).max(0.0));
        }
        p = wall.pass(p);
    }
    let (mut k, mut frame) = (1.0, [X, Y, Z]);
    for n in 0..DEEP {
        // Hauteur avant le saut : `turn` choisit ensuite son côté.
        let z = {
            let q = mirrors(s.fold, n).iter().fold(p, |q, m| plus(q, *m, -2.0 * dd(q, *m).min(0.0)));
            dd(wide(s.rot[2]), q) * f64::from(s.scale)
        };
        k *= turn(s, &mut p, &mut frame, n).0;
        if n % 2 == 0 {
            let gap = (z - half).abs() / k;
            if gap < best {
                let foot = [p[0], p[1], if z < half { -half } else { half }];
                best = best.min(gap + rest(foot, k, n + 1).max(0.0));
            }
        }
        if dd(p, p) > 400.0 || k * unit > 1200.0 {
            break;
        }
    }
    best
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
/// Plus petite échelle avant de changer d'origine : le 64 bits garde ainsi de la marge.
const FLOOR: f64 = 1e-13;

/// Lignes de paramètres décrivant la trajectoire de la caméra : une matrice (3), les
/// compteurs, les parois, puis les étapes.
pub const TRACK: usize = 112;
const HEAD: usize = 4;

/// Plan où l'espace se replie : au-delà, on voit un miroir (ou, si `jump` n'est pas nul,
/// un autre endroit, décalé d'autant).
#[derive(Clone, Copy, Debug)]
struct Wall {
    n: D3,
    c: f64,
    jump: f64,
}
impl Wall {
    fn pass(&self, q: D3) -> D3 {
        let d = dd(q, self.n) + self.c;
        if d >= 0.0 { q } else { plus(q, self.n, if self.jump == 0.0 { -2.0 * d } else { -self.jump }) }
    }
}

/// Une forme, vue depuis une de ses copies : `walls` garde les replis des copies plus
/// grandes dont on est parti, tant qu'ils sont visibles.
#[derive(Clone)]
pub struct World {
    pub shape: Shape,
    walls: Vec<Wall>,
    flats: Vec<Flat>,
}

/// Paroi d'une copie bien plus grande, si vaste qu'elle paraît plate : distance = n·q + c,
/// en valeur absolue si elle est sans épaisseur.
#[derive(Clone, Copy, Debug)]
struct Flat {
    n: D3,
    c: f64,
    thin: bool,
    /// Taille de l'élément d'origine.
    size: f64,
}
impl Flat {
    fn distance(&self, q: D3) -> f64 {
        let d = dd(q, self.n) + self.c;
        if self.thin { d.abs() } else { d }
    }
}

/// Points répartis autour de la caméra, en unités de vue : une paroi qui n'en déplace
/// aucun ne se voit pas.
fn witnesses(reach: f64) -> Vec<D3> {
    (0..360)
        .map(|i| {
            let z = 1.0 - 2.0 * (i as f64 + 0.5) / 360.0;
            let (a, q) = (i as f64 * 2.399_963, (1.0 - z * z).sqrt());
            let r = reach * [1.0, 0.45, 0.2, 0.08, 0.03][i % 5];
            [r * q * a.cos(), r * q * a.sin(), r * z]
        })
        .collect()
}

/// Descente de la caméra dans la forme.
struct Walk {
    p: D3,
    k: f64,
    frame: [D3; 3],
    /// Parois vues de la caméra, distances en unités de vue.
    walls: Vec<Wall>,
    seen: Vec<D3>,
    unit: f64,
}
impl Walk {
    fn new(w: &World, at: D3, unit: f64, reach: f64) -> Self {
        let mut s = Self { p: at, k: 1.0, frame: [X, Y, Z], walls: vec![], seen: witnesses(reach), unit };
        for w in &w.walls {
            let d = dd(s.p, w.n) + w.c;
            if w.jump == 0.0 {
                s.fold(w.n, d);
            } else {
                s.cross(w.n, d, w.jump);
            }
        }
        s
    }
    /// Miroir de normale `m` ; la caméra en est à `d`.
    fn fold(&mut self, m: D3, d: f64) {
        if d < 0.0 {
            self.p = plus(self.p, m, -2.0 * d);
            self.frame = self.frame.map(|c| plus(c, m, -2.0 * dd(c, m)));
        }
        self.note(m, d.abs(), 0.0);
    }
    fn cross(&mut self, m: D3, d: f64, jump: f64) {
        if d < 0.0 {
            self.p = plus(self.p, m, -jump);
        }
        self.note(m.map(|v| v * d.signum()), d.abs(), jump);
    }
    fn note(&mut self, m: D3, d: f64, jump: f64) {
        let k = self.k * self.unit;
        let w = Wall { n: self.frame.map(|c| dd(c, m)), c: d / k, jump: jump / k };
        if self.seen.iter().any(|q| dd(*q, w.n) + w.c < 0.0) {
            self.seen.iter_mut().for_each(|q| *q = w.pass(*q));
            self.walls.push(w);
        }
    }
    /// Un tour des formes à miroirs.
    fn turn(&mut self, s: &Shape, n: usize) {
        for &m in mirrors(s.fold, n) {
            self.fold(m, dd(self.p, m));
        }
        let (k, shift) = (f64::from(s.scale), wide(s.shift));
        let rows = s.rot.map(wide);
        self.p = rows.map(|r| dd(r, self.p) * k);
        self.frame = self.frame.map(|c| rows.map(|r| dd(r, c)));
        self.k *= k;
        let half = 0.5 * shift[2];
        match s.fold {
            // Le tour suivant commence par un miroir en z : ce saut en est un aussi.
            Fold::Sponge => {
                self.note([0.0, 0.0, (self.p[2] - half).signum()], (self.p[2] - half).abs(), 0.0);
                self.p[2] -= if self.p[2] < half { 0.0 } else { shift[2] };
            }
            Fold::Hybrid if n % 2 == 0 => {
                self.note([0.0, 0.0, (self.p[2] - half).signum()], (self.p[2] - half).abs(), -shift[2]);
                self.p[2] -= if self.p[2] < half { 0.0 } else { shift[2] };
            }
            _ => self.p[2] -= shift[2],
        }
        self.p[0] -= shift[0];
        self.p[1] -= shift[1];
    }
}

/// Changement d'origine : nouvelle position, agrandissement et rotation.
pub struct Move {
    at: D3,
    k: f64,
    frame: [D3; 3],
}
impl Move {
    fn turn(&self, v: D3) -> D3 {
        [0, 1, 2].map(|i| self.frame[0][i] * v[0] + self.frame[1][i] * v[1] + self.frame[2][i] * v[2])
    }
}

impl World {
    pub fn new(shape: Shape) -> Self {
        Self { shape, walls: vec![], flats: vec![] }
    }
    fn inside(&self, q: D3) -> D3 {
        self.walls.iter().fold(q, |q, w| w.pass(q))
    }

    /// Remplace l'origine par la copie plus petite où se trouve la caméra. `None` s'il
    /// faut attendre un meilleur endroit ; `must` : l'accepter même un peu visible.
    fn reroot(&mut self, at: D3, unit: f64, must: bool) -> Option<Move> {
        let s = self.shape;
        let curved = s.fold.inversive();
        // Les inversions courbent l'espace : la copie doit rester grande devant la vue.
        let goal = if curved { 1e-4 } else { 1e-2 };
        let mut w = Walk::new(self, at, unit, 60.0);
        let mut flats: Vec<_> = (self.flats.iter())
            .map(|f| (w.frame.map(|c| dd(c, f.n)), dd(w.p, f.n) + f.c, f.thin, f.size))
            .filter(|f| f.1.abs() < 20.0 * unit)
            .collect();
        let mut best = None;
        for n in 0..DEEP {
            if w.k * unit > goal {
                break;
            }
            // Ce que ce tour laisse derrière lui ne doit pas se voir.
            let mut hidden = true;
            if curved || s.fold == Fold::Tree {
                let d = if curved { solid(&s, w.p, n) } else { trunk(&s, w.p) };
                hidden = d / w.k > 14.0 * unit;
                if curved && !hidden && (0.2 / w.k > 3e3 * unit || must) {
                    // Assez vaste pour paraître plate : on la garde ainsi.
                    let ((v, thin), h) = (signed(&s, w.p, n), 1e-7);
                    let slope = [X, Y, Z]
                        .map(|e| (signed(&s, plus(w.p, e, h), n).0 - signed(&s, plus(w.p, e, -h), n).0) / (2.0 * h));
                    flats.push((w.frame.map(|c| dd(c, slope)), v / w.k, thin, 0.2 / w.k));
                    hidden = true;
                }
            }
            if curved {
                let (grow, room) = turn(&s, &mut w.p, &mut w.frame, n);
                hidden &= must || room / w.k > 14.0 * unit;
                w.k *= grow;
            } else {
                w.turn(&s, n);
                hidden &= must || w.walls.iter().all(|w| w.jump == 0.0 || w.c > 14.0);
            }
            if !hidden {
                break;
            }
            if w.k > 30.0 && (s.fold != Fold::Hybrid || n % 2 == 1) {
                best = Some((w.p, w.k, w.frame, w.walls.clone(), flats.clone()));
            }
        }
        let (mut p, k, mut frame, walls, flats) = best?;
        // Vue en miroir : la forme est symétrique, on passe de l'autre côté.
        let [a, b, c] = frame;
        if a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])
            < 0.0
        {
            let m = mirrors(s.fold, 0).first().copied().unwrap_or(X);
            p = plus(p, m, -2.0 * dd(p, m));
            frame = frame.map(|c| plus(c, m, -2.0 * dd(c, m)));
        }
        let mv = Move { at: p, k, frame };
        self.walls = walls
            .iter()
            .map(|w| {
                let n = mv.turn(w.n);
                let l = dd(n, n).sqrt();
                let n = n.map(|v| v / l);
                Wall { n, c: w.c * unit * k - dd(n, p), jump: w.jump * unit * k }
            })
            .collect();
        self.flats = flats
            .iter()
            .take(8)
            .map(|&(n, v, thin, size)| {
                let n = mv.turn(n);
                Flat { n, c: v * k - dd(n, p), thin, size: size * k }
            })
            .collect();
        Some(mv)
    }

    /// Ce que la carte graphique doit savoir du voisinage de la caméra.
    /// Renvoie où commencent les parois plates, et leur nombre.
    /// `close` : distance à la matière, qui fixe la précision utile.
    fn track(&self, eye: D3, unit: f64, close: f64, tone: f64, out: &mut [[f32; 4]]) -> [f32; 2] {
        let s = &self.shape;
        let mut w = Walk::new(self, eye, unit, 12.0);
        let mut n = 0;
        let steps = s.fold.inversive() || s.fold == Fold::Tree;
        if !steps {
            // Miroirs : tous les tours plus grands que la vue se résument aux parois visibles.
            let scale = unit.min(10.0 * close);
            // La seconde borne garde à la carte tous les tours qui comptent dans les couleurs.
            while w.k * scale < 0.06 && w.k * tone < 0.05 && n < DEEP && w.walls.len() < 60 {
                w.turn(s, n);
                n += 1;
            }
        }
        for i in 0..3 {
            let f = w.k * unit;
            out[i] = [w.frame[0][i] * f, w.frame[1][i] * f, w.frame[2][i] * f, w.p[i]].map(|v| v as f32);
        }
        let mut at = HEAD;
        for w in w.walls.iter().take(TRACK - HEAD) {
            // Un saut est rangé dans la longueur de la normale.
            let l = if w.jump == 0.0 { 1.0 } else { 10.0 + w.jump.abs() };
            out[at] = [w.n[0] * l, w.n[1] * l, w.n[2] * l, w.c].map(|v| v as f32);
            at += 1;
        }
        let walls = at - HEAD;
        let mut levels = 0;
        if steps {
            let (mut p, mut k) = (w.p, w.k);
            let row = if s.fold.inversive() { 2 } else { 1 };
            while at + row <= TRACK {
                if s.fold == Fold::Bubbles {
                    p = p.map(|v| v - 2.0 * (0.5 * v + 0.5).floor());
                }
                let [x, y, z] = thin(p);
                out[at] = [x, y, z, 0.0];
                if row == 2 {
                    // Distances exactes aux replis : par différence, le 32 bits les perdrait.
                    let size = if s.fold == Fold::Bubbles { [1.0; 3] } else { wide(s.offset) };
                    let gap = [0, 1, 2].map(|i| size[i] - p[i].abs());
                    let base = [0, 1, 2].map(|i| if gap[i] < 0.0 { size[i] + gap[i] } else { p[i] });
                    out[at + 1] = [gap[0], gap[1], gap[2], dd(base, base) - f64::from(s.scale)].map(|v| v as f32);
                }
                at += row;
                levels += 1;
                if k * unit.min(10.0 * close) > 0.05 {
                    break;
                }
                k *= turn(s, &mut p, &mut w.frame, levels - 1).0;
            }
        }
        out[3] = [w.k as f32, n as f32, walls as f32, levels as f32];
        // Grandes parois plates, vues de la caméra.
        let first = Walk::new(self, eye, unit, 12.0);
        let mut flats = 0;
        for f in &self.flats {
            if at < TRACK {
                let n = first.frame.map(|c| dd(c, f.n));
                let v = (dd(first.p, f.n) + f.c) / unit;
                out[at] = [n[0], n[1], n[2], v].map(|v| v as f32);
                // Une paroi pleine se reconnaît à sa normale allongée.
                if !f.thin {
                    out[at] = out[at].map(|v| v * 4.0);
                }
                (at, flats) = (at + 1, flats + 1);
            }
        }
        [(super::STOPS + at - flats) as f32, flats as f32]
    }
}

// Volumes à une seule échelle, en 64 bits.

fn julia_turn(q: [f64; 4], c: [f32; 4]) -> [f64; 4] {
    let w = 2.0 * q[0];
    [q[0] * q[0] - q[1] * q[1] - q[2] * q[2] - q[3] * q[3], w * q[1], w * q[2], w * q[3]]
        .iter()
        .zip(c)
        .map(|(a, b)| a + f64::from(b))
        .collect::<Vec<_>>()
        .try_into()
        .unwrap()
}
fn box_fold(z: D3) -> D3 {
    z.map(|v| v.clamp(-1.0, 1.0) * 2.0 - v)
}
/// Un tour du Mandelbulb autour de `p`.
fn bulb_turn(z: D3, p: D3, power: f64, twist: f64) -> D3 {
    let r = dd(z, z).sqrt();
    let theta = (z[2] / r.max(1e-300)).clamp(-1.0, 1.0).acos() * power + twist;
    let phi = z[1].atan2(z[0]) * power + twist;
    let zr = r.powf(power);
    [theta.sin() * phi.cos() * zr + p[0], theta.sin() * phi.sin() * zr + p[1], theta.cos() * zr + p[2]]
}
/// Tours nécessaires pour que le relief suive l'échelle de la vue : nombre entier, et part
/// du dernier. Celui-ci arrive peu à peu, sinon chaque tour de plus se verrait d'un coup.
fn rounds(s: orbit::Shape, unit: f64) -> (usize, f64) {
    let deep = -unit.min(1.0).ln();
    let n = match s {
        orbit::Shape::Bulb => 8.0 + 0.75 * deep,
        orbit::Shape::Box => 11.0 + 2.0 * deep,
        orbit::Shape::Julia => 11.0 + 2.2 * deep,
    };
    (n as usize + 1, n.fract())
}
fn orbit_distance(s: orbit::Shape, c: D3, a: f32, b: f32, unit: f64) -> f64 {
    let (n, part) = rounds(s, unit);
    let (a64, b64) = (f64::from(a), f64::from(b));
    let mut before = None;
    let last = match s {
        orbit::Shape::Bulb => {
            let (mut z, mut dr, mut r) = (c, 1.0f64, 0.0f64);
            let far = |r: f64, dr: f64| 0.5 * r.max(1e-9).ln() * r / dr;
            for i in 0..n {
                if i + 1 == n {
                    before = Some(far(r, dr));
                }
                r = dd(z, z).sqrt();
                if r > 2.0 {
                    break;
                }
                dr = r.powf(a64 - 1.0) * a64 * dr + 1.0;
                z = bulb_turn(z, c, a64, b64);
            }
            far(r, dr)
        }
        orbit::Shape::Box => {
            let size = f64::from(orbit::BOX_SIZE);
            let q = c.map(|v| v * size);
            let (mut z, mut dr) = (q, 1.0f64);
            let far = |z: D3, dr: f64| 0.8 * (dd(z, z).sqrt() - (a64.abs() - 1.0)) / dr / size;
            for i in 0..n {
                if i + 1 == n {
                    before = Some(far(z, dr));
                }
                z = box_fold(z);
                let k = 1.0 / dd(z, z).clamp(b64, 1.0);
                z = plus(q, z, k * a64);
                dr = dr * k * a64.abs() + 1.0;
                if dd(z, z) > 1e4 {
                    break;
                }
            }
            far(z, dr)
        }
        orbit::Shape::Julia => {
            let k = orbit::julia_constant(a, b);
            let mut q = [c[0], c[1], c[2], 0.0];
            let len2 = |q: [f64; 4]| q.iter().map(|v| v * v).sum::<f64>();
            let far = |r2: f64, d2: f64| 0.25 * r2.max(1e-9).ln() * (r2 / d2.max(1e-300)).sqrt();
            let (mut d2, mut r2) = (1.0f64, len2(q));
            for i in 0..n {
                if i + 1 == n {
                    before = Some(far(r2, d2));
                }
                d2 *= 4.0 * r2;
                q = julia_turn(q, k);
                r2 = len2(q);
                if r2 > 64.0 {
                    break;
                }
            }
            far(r2, d2)
        }
    };
    before.map_or(last, |b| b + (last - b) * part)
}
/// Étapes de la caméra dans un volume à une seule échelle (voir `bulb`, `box`, `julia.wgsl`).
/// Les premiers tours, où toute la vue suit la caméra, sont résumés en une matrice.
fn orbit_track(s: orbit::Shape, c: D3, a: f32, b: f32, unit: f64, out: &mut [[f32; 4]]) {
    let (n, part) = rounds(s, unit);
    let (a64, b64) = (f64::from(a), f64::from(b));
    let size = if s == orbit::Shape::Box { f64::from(orbit::BOX_SIZE) } else { 1.0 };
    let norm4 = |m: &[[f64; 3]; 4]| m.iter().map(|r| dd(*r, *r)).sum::<f64>().sqrt();
    let k = orbit::julia_constant(a, b);
    // État avant chaque tour : point, matrice de l'écart, dérivée de la distance.
    let mut z = [c[0] * size, c[1] * size, c[2] * size, 0.0];
    let mut m: [[f64; 3]; 4] = [[size, 0.0, 0.0], [0.0, size, 0.0], [0.0, 0.0, size], [0.0; 3]];
    let start = m;
    let mut dr = 1.0f64;
    // Couleur des tours résumés, pondérée comme dans `march.wgsl::tint`.
    let (mut skip, mut linear) = (0, true);
    let mut head = (m, dr);
    let mut rows = vec![];
    for i in 0..n {
        let r2 = z.iter().map(|v| v * v).sum::<f64>();
        let far = match s {
            orbit::Shape::Box => 1e4,
            orbit::Shape::Bulb => 4.0,
            orbit::Shape::Julia => 64.0,
        };
        if r2 > far {
            break;
        }
        // Étendue de la vue à ce tour ; au-delà d'une petite part, la matrice ne suffit plus.
        let reach = 10.0 * unit * norm4(&m);
        let p3 = [z[0], z[1], z[2]];
        let r = r2.sqrt();
        let (next, turn, edge, grow): ([f64; 4], [[f64; 4]; 4], f64, f64);
        match s {
            orbit::Shape::Julia => {
                next = julia_turn(z, k);
                let [x, y, u, v] = z.map(|v| 2.0 * v);
                turn = [[x, -y, -u, -v], [y, x, 0.0, 0.0], [u, 0.0, x, 0.0], [v, 0.0, 0.0, x]];
                (edge, grow) = (r, 2.0 * r);
            }
            orbit::Shape::Box => {
                let f = box_fold(p3);
                let f2 = dd(f, f);
                let k = 1.0 / f2.clamp(b64, 1.0);
                let q = c.map(|v| v * size);
                let w = plus(q, f, k * a64);
                next = [w[0], w[1], w[2], 0.0];
                let inside = f2 > b64 && f2 < 1.0;
                let mut t = [[0.0; 4]; 4];
                for i in 0..3 {
                    for j in 0..3 {
                        let flip = if p3[j].abs() > 1.0 { -1.0 } else { 1.0 };
                        let d = (i == j) as u8 as f64 - if inside { 2.0 * f[i] * f[j] / f2 } else { 0.0 };
                        t[i][j] = a64 * k * d * flip;
                    }
                }
                turn = t;
                let walls = p3.iter().fold(1.0f64, |m, v| m.min((1.0 - v.abs()).abs()));
                edge = walls.min((f2.sqrt() - 1.0).abs()).min((f2.sqrt() - b64.sqrt()).abs());
                grow = k * a64.abs();
            }
            orbit::Shape::Bulb => {
                let w = bulb_turn(p3, c, a64, b64);
                next = [w[0], w[1], w[2], 0.0];
                let h = 1e-6;
                let mut t = [[0.0; 4]; 4];
                for (j, e) in [X, Y, Z].into_iter().enumerate() {
                    let (u, v) = (bulb_turn(plus(p3, e, h), c, a64, b64), bulb_turn(plus(p3, e, -h), c, a64, b64));
                    for i in 0..3 {
                        t[i][j] = (u[i] - v[i]) / (2.0 * h);
                    }
                }
                turn = t;
                // Près de l'axe ou de la coupure des angles, la dérivée ne vaut plus rien.
                edge = z[0].hypot(z[1]).min(if z[0] < 0.0 { z[1].abs() } else { 1.0 });
                grow = r.powf(a64 - 1.0) * a64;
            }
        }
        linear &= reach < 2e-3 * edge.min(1.0);
        rows.push((z, turn, edge, r2));
        let add = if s == orbit::Shape::Julia { 0.0 } else { 1.0 };
        let mut m2 = [0, 1, 2, 3].map(|i| [0, 1, 2].map(|j| (0..4).map(|l| turn[i][l] * m[l][j]).sum::<f64>()));
        for i in 0..4 {
            for j in 0..3 {
                m2[i][j] += add * start[i][j];
            }
        }
        (z, m, dr) = (next, m2, dr * grow + add);
        // Les deux derniers tours restent à la carte, qui les mélange.
        if linear && i + 3 <= n {
            (skip, head) = (i + 1, (m, dr));
        }
    }
    // Il faut au moins un tour pour finir.
    if skip >= rows.len() {
        rows.push((z, [[0.0; 4]; 4], 0.0, 0.0));
    }
    for i in 0..4 {
        out[4 + i] = [head.0[i][0], head.0[i][1], head.0[i][2], 0.0].map(|v| v as f32);
    }
    out[8] = [head.1 as f32, skip as f32, 0.0, 0.0];
    let (mut at, mut levels) = (9, 0);
    let row3 = |v: &[f64], w: f64| [v[0], v[1], v[2], w].map(|v| v as f32);
    let each = match s {
        orbit::Shape::Julia => 1,
        orbit::Shape::Box => 2,
        orbit::Shape::Bulb => 4,
    };
    for (z, turn, edge, _) in &rows[skip.min(rows.len() - 1)..] {
        if at + each > TRACK {
            break;
        }
        match s {
            orbit::Shape::Julia => out[at] = z.map(|v| v as f32),
            orbit::Shape::Box => {
                let f = box_fold([z[0], z[1], z[2]]);
                let r2 = dd(f, f);
                out[at] = row3(z, r2 - 1.0);
                out[at + 1] = row3(&z.map(|v| 1.0 - v.abs()), r2 - b64);
            }
            orbit::Shape::Bulb => {
                out[at] = row3(z, (0.02 * edge).min(3e-4).powi(2));
                for i in 0..3 {
                    out[at + 1 + i] = row3(&turn[i], 0.0);
                }
            }
        }
        (at, levels) = (at + each, levels + 1);
    }
    out[3] = [(n - skip) as f32, part as f32, 0.0, levels as f32];
}

#[derive(Clone)]
pub enum Body {
    Fold(World),
    /// Forme, puissance, torsion.
    Orbit(orbit::Shape, f32, f32),
}
impl Body {
    pub fn distance(&self, c: D3, unit: f64) -> f64 {
        match self {
            Body::Fold(w) => {
                let q = w.inside(c);
                let d = w.flats.iter().fold(distance(&w.shape, q, unit), |d, f| d.min(0.7 * f.distance(q)));
                if w.shape.fold == Fold::Hybrid { beyond_cuts(w, c, unit, d) } else { d }
            }
            Body::Orbit(s, a, b) => orbit_distance(*s, c, *a, *b, unit),
        }
    }
    /// Plus petite échelle utile en ce point.
    fn floor(&self, c: D3) -> f64 {
        match self {
            Body::Fold(w) if w.shape.fold == Fold::Tree || w.shape.fold.inversive() => grain(w, w.inside(c)),
            Body::Fold(_) => FLOOR,
            Body::Orbit(..) => 2e-12,
        }
    }
}

/// Caméra libre dans un volume.
#[derive(Clone)]
pub struct Fly {
    pub body: Body,
    pub at: D3,
    /// Repère de la caméra ; `pos` ne sert pas.
    pub cam: Camera,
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
    /// Glissement vers le détail quand on pousse contre une paroi lisse.
    slide: D3,
    toward: D3,
    /// Dernier déplacement réel, en unités de vue.
    glide: D3,
    /// Bord du monde : distance maximale à l'origine.
    edge: f64,
}
const RAYS: usize = 15;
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
            sky: [wide(cam.up), wide(cam.fwd)],
            classic: far_look(unit),
            facing: 0.0,
            lost: 0.0,
            gone: 0.0,
            next: 1.0,
            slide: [0.0; 3],
            toward: [0.0; 3],
            glide: [0.0; 3],
            edge: 3.0f64.max(1.2 * dd(at, at).sqrt()),
        };
        f.clearance = f.body.distance(at, unit).max(1e-14);
        f.grain = f.body.floor(at).ln();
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
        t.clamp((0.02 * self.unit).min(self.clearance), 8.0 * self.unit)
    }

    pub fn update(&mut self, dt: f32, hand: &Hand) {
        self.old = (self.at, self.cam);
        // Regard : la souris est suivie presque aussitôt, les touches en douceur.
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
            // On tourne vers le cœur de la forme, sans à-coup.
            self.facing -= dt;
            let heart = if matches!(&self.body, Body::Fold(w) if w.shape.fold == Fold::Tree) {
                [0.0, 1.2, 0.0]
            } else {
                [0.0; 3]
            };
            // De près, le cœur peut être derrière un miroir : on se tourne vers la matière voisine.
            let near = self.away().map(|v| -v);
            let to = if self.unit < 0.1 || self.gone > 0.0 { near } else { plus(heart, self.at, -1.0) };
            let to = norm(thin(to.map(|v| v / dd(to, to).sqrt().max(1e-300))));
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
        // Face à une paroi, l'approche reste toujours moins rapide que l'échelle, qui la suit.
        let speed = 0.45 * f64::from(hand.speed);
        let pace = f64::from(dt) * (speed * self.unit).min((3.2 * speed).min(5.5) * self.clearance);
        let mut step = wide(v).map(|x| x * pace);
        // Paroi lisse : rien de plus fin devant soi, on longe vers le détail le plus proche.
        let push = f64::from(dot(v, v).sqrt());
        self.tick = (self.tick + 1) % 5;
        if self.tick == 0 {
            self.toward = if push > 0.2 { self.finer(wide(v)) } else { [0.0; 3] };
        }
        let ease = 1.0 - (-f64::from(dt) / 0.4).exp();
        self.slide = plus(self.slide, plus(self.toward, self.slide, -1.0), ease);
        step = plus(step, self.slide, 1.5 * push * pace);
        // Le relief visible, donc la distance, change avec l'échelle.
        self.clearance = self.body.distance(self.at, self.unit).max(1e-15);
        // Inertie : bloquée puis libérée, la caméra repart en douceur au lieu de trembler.
        let ease = 1.0 - (-f64::from(dt) / 0.1).exp();
        let glide = plus(self.glide, plus(step.map(|v| v / self.unit), self.glide, -1.0), ease);
        let from = self.at;
        self.travel(glide.map(|v| v * self.unit));
        self.glide = plus(self.at, from, -1.0).map(|v| v / self.unit);
        let moved = dd(self.glide, self.glide).sqrt();

        // Échelle de la vue, quelques rayons par image.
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
        self.follow(moved, dt);
        self.window += (0.25 - self.window) * (1.0 - (-dt / 0.7).exp());
        self.classic += (far_look(self.tone) - self.classic) * (1.0 - (-dt / 0.9).exp());
        self.reroot();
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
        let cos = dd(self.sun, want).clamp(-1.0, 1.0);
        let wide = cos.acos() - 1.2;
        if wide > 0.0 {
            let side = plus(want, self.sun, -cos);
            let l = dd(side, side).sqrt().max(1e-9);
            let (sin, cos) = (wide * (1.0 - (-1.2 * moved).exp())).sin_cos();
            self.sun = plus(self.sun.map(|v| v * cos), side, sin / l);
        }
    }
    /// Lumière portée par la caméra.
    fn lamp(&self, a: f64) -> D3 {
        let c = &self.cam;
        let v = [0.9 * a.cos(), 0.7, -0.35 + 0.5 * a.sin()];
        let d =
            [0, 1, 2].map(|i| f64::from(c.right[i]) * v[0] + f64::from(c.up[i]) * v[1] + f64::from(c.fwd[i]) * v[2]);
        let l = dd(d, d).sqrt();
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
        let Body::Fold(w) = &mut self.body else { return };
        let from = if w.shape.fold.inversive() { 1e-8 } else { 1e-4 };
        if self.unit > from {
            self.next = from;
        }
        if self.unit > self.next {
            return;
        }
        self.next = 0.8 * self.unit;
        let Some(m) = w.reroot(self.at, self.unit, self.unit < 100.0 * FLOOR) else { return };
        let turn = |c: Camera| Camera {
            pos: c.pos,
            right: thin(m.turn(wide(c.right))),
            up: thin(m.turn(wide(c.up))),
            fwd: thin(m.turn(wide(c.fwd))),
        };
        let back = m.turn(plus(self.old.0, self.at, -1.0));
        self.old = (plus(m.at, back, m.k), turn(self.old.1));
        (self.at, self.cam) = (m.at, turn(self.cam));
        (self.glide, self.slide, self.toward) = (m.turn(self.glide), m.turn(self.slide), m.turn(self.toward));
        self.edge = 3.0 + 2.0 * dd(m.at, m.at).sqrt();
        self.unit *= m.k;
        self.tone *= m.k;
        self.sun = m.turn(self.sun);
        self.sky = self.sky.map(|v| m.turn(v));
        self.clearance *= m.k;
        self.depths = self.depths.map(|d| d + m.k.ln());
        self.grain += m.k.ln();
        self.gone += m.k.ln();
        self.next = from;
    }

    /// profondeur, origine, échelle/dégagement, parois, tours
    pub fn inner(&self) -> String {
        let mut p = vec![[0.0; 4]; super::STOPS + TRACK];
        self.fill(&mut p, 1.0);
        let h = p[super::STOPS + 3];
        format!(
            "{:.4},{:.2},{:.2},{},{}",
            (self.unit.ln() - self.gone) / 2.302585,
            self.gone / 2.302585,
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
        let Body::Fold(w) = &self.body else { return [0.0; 3] };
        let smooth = w.shape.fold == Fold::Tree || w.shape.fold.inversive();
        let here = self.body.floor(self.at);
        if !smooth || self.unit > 1.6 * here {
            return [0.0; 3];
        }
        let mut best = (0.0, [0.0; 3]);
        for d in witnesses(1.0).iter().step_by(5) {
            for r in [0.4, 1.0, 2.5, 6.0] {
                let q = plus(self.at, *d, r * self.unit);
                if self.body.distance(q, self.unit) <= 0.0 {
                    break;
                }
                // Plus fin, plus près, et plutôt devant.
                let gain = (here / self.body.floor(q)).ln() - 0.35 * (1.0 + r).ln() + 0.25 * dd(*d, ahead);
                if gain > best.0 + 0.3 {
                    best = (gain, *d);
                }
            }
        }
        best.1
    }

    /// Avance sans jamais entrer dans la matière ; contre elle, on glisse le long.
    fn travel(&mut self, step: D3) {
        let floor = 0.15 * self.grain.exp().min(self.body.floor(self.at));
        let whole = dd(step, step).sqrt();
        if whole <= 0.0 {
            return;
        }
        let mut out = None;
        // Au plus près permis, l'avance vers la paroi s'éteint peu à peu au lieu de buter.
        let mut step = step;
        if self.clearance < 3.0 * floor {
            let away = self.away();
            let into = (dd(step, away) / dd(away, away).max(1e-60)).min(0.0);
            let keep = ((self.clearance / floor - 1.0) / 2.0).clamp(0.0, 1.0);
            step = plus(step, away, -(1.0 - keep) * into);
            out = Some(away);
        }
        let thin_walls = matches!(&self.body, Body::Fold(w) if w.shape.fold.inversive() || w.shape.fold == Fold::Tree);
        // Près d'une paroi mince, la distance change d'un coup : on retente plus court.
        for (i, part) in [1.0, 0.25, 0.06].into_iter().enumerate() {
            let mut step = step.map(|v| v * part * (0.4 * self.clearance / whole).min(1.0));
            for _ in 0..3 {
                let to = plus(self.at, step, 1.0);
                let far = dd(to, to) >= self.edge * self.edge;
                if self.settle(to, floor, i > 0 && thin_walls) {
                    return;
                }
                let away = if far { self.at.map(|v| -v) } else { *out.get_or_insert_with(|| self.away()) };
                let into = (dd(step, away) / dd(away, away).max(1e-60)).min(0.0);
                step = plus(step, away, -1.02 * into);
            }
        }
        // Coincé dans un creux : on s'en décolle, le glissement fera le reste.
        let away = out.unwrap_or_else(|| self.away());
        let l = dd(away, away).sqrt().max(1e-300);
        self.settle(plus(self.at, away, (0.03 * self.clearance).min(whole) / l), 0.0, false);
    }
    /// S'y place si l'endroit est libre. `short` : pas si court que rien n'a pu être traversé.
    fn settle(&mut self, to: D3, floor: f64, short: bool) -> bool {
        let d = self.body.distance(to, self.unit);
        let ok = dd(to, to) < self.edge * self.edge
            && d > 0.0
            && (d > floor && (short || d > 0.3 * self.clearance) || d > self.clearance);
        if ok {
            (self.at, self.clearance) = (to, d);
        }
        ok
    }
    /// Direction qui s'éloigne de la matière.
    fn away(&self) -> D3 {
        let h = 0.3 * self.clearance;
        [X, Y, Z].map(|a| {
            self.body.distance(plus(self.at, a, h), self.unit) - self.body.distance(plus(self.at, a, -h), self.unit)
        })
    }

    /// Remplit les paramètres du rendu ; `fov` : ouverture.
    pub fn fill(&self, p: &mut [[f32; 4]], fov: f32) {
        let e = |a: V3, w: f32| [a[0], a[1], a[2], w];
        let (o, c) = (&self.old.1, &self.cam);
        let fold = matches!(self.body, Body::Fold(_));
        // Positions comptées depuis la caméra : le 32 bits garde tous ses chiffres.
        p[0] = [0.0, 0.0, 0.0, self.classic];
        p[1] = e(c.right, fov);
        // Plus petite profondeur visible : le détail doit suivre jusque-là.
        p[2] = e(c.up, (0.3 * self.clearance / self.unit).clamp(1e-6, 0.02) as f32);
        p[3] = e(c.fwd, fold as u8 as f32);
        p[4] = e(thin(plus(self.old.0, self.at, -1.0)), 0.0);
        (p[5], p[6], p[7]) = (e(o.right, 0.0), e(o.up, 0.0), e(o.fwd, 0.0));
        p[8] = e(thin(self.at), self.unit as f32);
        let [up, fwd] = self.sky.map(thin);
        p[14] = [self.tone as f32, self.window, fwd[0], fwd[1]];
        p[15] = e(thin(self.sun), fwd[2]);
        let track = super::STOPS;
        match &self.body {
            Body::Fold(w) => {
                super::shape_rows(&w.shape, p);
                let [from, flats] = w.track(self.at, self.unit, self.clearance, self.tone, &mut p[track..]);
                p[9] = [w.shape.scale, from, 1.0, flats];
            }
            Body::Orbit(s, a, b) => {
                orbit_track(*s, self.at, *a, *b, self.unit, &mut p[track..]);
                p[9] = [*a, *b, 1.0, 0.0];
                if *s == orbit::Shape::Julia {
                    p[10] = orbit::julia_constant(*a, *b);
                }
            }
        }
        (p[13][1], p[13][2], p[13][3]) = (up[0], up[1], up[2]);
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
            let k = self.samples.len() * 137 % (NX * NY);
            let at = place(k);
            self.samples.push(self.plan.escape(&skip, r, [shift[0] + at[0], shift[1] + at[1]], cap));
            if self.samples.len() == NX * NY {
                let l = Level::of(&self.samples, 1.0);
                let near = |i: &usize| {
                    self.samples[*i].map_or(9.0, |s| s.dist)
                        + 0.1 * place(i * 137 % (NX * NY)).map(f64::abs).iter().sum::<f64>()
                };
                self.detail = (0..NX * NY)
                    .min_by(|a, b| near(a).total_cmp(&near(b)))
                    .map_or([0.0; 2], |i| place(i * 137 % (NX * NY)));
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
    /// profondeur, trajectoire, écart à la référence, tours permis, tours voulus
    pub fn inner(&self) -> String {
        let r = self.log_radius.exp();
        format!(
            "{:.4},{},{:.2},{:.0},{:.0}",
            self.log_radius / 2.302585,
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
        for i in 0..100 * 290 {
            let mut hand = Hand { speed: 1.0, ..Default::default() };
            if i % 100 == 99 {
                (hand.zoom, hand.aim) = (9.0, m.detail());
            }
            m.update(1.0 / 60.0, &hand, &mut id);
            if i % 100 == 98 && (i / 100 % 60 == 0 || m.lost > 0.0) {
                let l = &m.target;
                println!(
                    "{which} tour {} rayon 1e{:.0} : couleurs {:.0}..{:.0}, tours {:.0}, uni {:.2}, plein {:.2}, trajectoire {}, morceaux {}, écart {:.1e}, proches de zéro {}",
                    i / 100,
                    m.log_radius / 2.302585,
                    l.lo,
                    l.hi,
                    l.max_iter,
                    l.flat,
                    l.inside,
                    m.plan.orbit.len(),
                    m.origin[0].limbs(),
                    m.off[0].hypot(m.off[1]) / m.log_radius.exp(),
                    m.plan.tiny.len()
                );
            }
            assert!(m.lost < 3.0, "{which} : vue vide à 1e{:.0}", m.log_radius / 2.302585);
        }
    }
}

/// Vol 3D sans fond : le changement d'origine ne doit pas se voir, et l'on descend bien
/// plus bas que le 64 bits.
#[test]
fn vol_3d_sans_fond() {
    use super::{Rng, infinite::Dive, trips::TRIPS};
    let mut bad = 0;
    for fold in Fold::ALL {
        let mut line = String::new();
        let mut deepest = 0.0f64;
        for seed in 0..4 {
            let trip = *TRIPS.iter().filter(|t| t.fold == fold).nth(seed).unwrap();
            let d = Dive::new(trip, &mut Rng::new(seed as u64 + 1)).unwrap();
            let at = plus(wide(d.anchor.center), wide(d.cam.pos), 1.0);
            let mut f = Fly::new(Body::Fold(World::new(d.shape)), at, d.cam, f64::from(d.r));
            let mut rng = Rng::new(seed as u64 + 9);
            let (mut moves, mut worst, mut stuck) = (0, 0.0f64, 0);
            for i in 0..60 * 150 {
                let mut hand = Hand { go: [0.0, 0.0, 1.0], speed: 2.5, ..Default::default() };
                if i % 200 < 40 {
                    hand.turn = [(i / 200 % 3) as f32 - 1.0, 0.6 * rng.unit() - 0.3];
                }
                let (body, eye, cam, unit, gone) = (f.body.clone(), f.at, f.cam, f.unit, f.gone);
                f.update(1.0 / 60.0, &hand);
                stuck += (f.unit < 3.0 * FLOOR) as u32;
                assert!(f.clearance > 0.0 && f.unit.is_finite(), "{fold:?}");
                if f.gone == gone {
                    continue;
                }
                moves += 1;
                // Mêmes rayons avant et après : même profondeur, à l'avancée d'une image près.
                let grow = (f.gone - gone).exp();
                for k in 0..40 {
                    let (u, v) = ((k % 8) as f32 * 0.3 - 1.05, (k / 8) as f32 * 0.3 - 0.6);
                    let march = |b: &Body, at: D3, c: &Camera, unit: f64| {
                        let d = wide(norm(add(c.fwd, add(mul(c.right, u), mul(c.up, v)))));
                        let mut t = 0.0;
                        for _ in 0..200 {
                            let e = b.distance(plus(at, d, t), unit);
                            t += e;
                            if e < 1e-3 * t || t > 6.0 * unit {
                                break;
                            }
                        }
                        (t / unit).min(6.0)
                    };
                    let old = f.old;
                    let a = march(&body, eye, &cam, unit);
                    let b = march(&f.body, old.0, &old.1, unit * grow);
                    if a < 5.0 || b < 5.0 {
                        worst += f64::from((a / b).ln().abs() > 0.03) / 40.0;
                    }
                }
            }
            let depth = (f.unit.ln() - f.gone) / std::f64::consts::LN_10;
            line += &format!(
                " | 1e{depth:.0}, {moves} changements, rayons changés {:.1} %, bloqué {stuck}",
                100.0 * worst / f64::from(moves.max(1))
            );
            bad += (worst / f64::from(moves.max(1)) > 0.05 || stuck > 0) as u32;
            deepest = deepest.min(depth);
        }
        println!("{fold:?}{line}");
        assert!(deepest < -20.0, "{fold:?} : pas assez profond");
    }
    assert!(bad == 0, "{bad} vols à revoir");
}

/// Ce que dessine la carte (parois puis tours) doit être la forme exacte.
#[test]
#[ignore]
fn carte_fidele() {
    use super::{Rng, infinite::Dive, trips::TRIPS};
    for fold in [Fold::Sponge, Fold::Crystal, Fold::Octa, Fold::Icosa, Fold::Flake, Fold::Hybrid] {
        let (mut wrong, mut total, mut worst, mut hops, mut most) = (0, 0, 0, 0, 0);
        for seed in 0..4u64 {
            let Some(trip) = TRIPS.iter().filter(|t| t.fold == fold).nth(seed as usize) else { continue };
            let d = Dive::new(*trip, &mut Rng::new(seed + 1)).unwrap();
            let at = plus(wide(d.anchor.center), wide(d.cam.pos), 1.0);
            let mut f = Fly::new(Body::Fold(World::new(d.shape)), at, d.cam, f64::from(d.r));
            let mut rng = Rng::new(seed + 9);
            for i in 0..60 * 30 {
                let before = f.clearance / f.unit;
                f.update(1.0 / 60.0, &Hand { go: [0.0, 0.0, 1.0], speed: 5.0, ..Default::default() });
                hops += (f.clearance / f.unit < 0.05 * before) as u32;
                if f.clearance / f.unit < 0.05 * before {
                    println!("  saut {fold:?} {seed} image {i} dég/éch {before:.4} -> {:.5}", f.clearance / f.unit);
                }
                if i % 10 != 0 {
                    continue;
                }
                let Body::Fold(w) = &f.body else { unreachable!() };
                let s = w.shape;
                let mut out = [[0.0f32; 4]; TRACK];
                w.track(f.at, f.unit, f.clearance, f.tone, &mut out);
                most = most.max(out[3][2] as u32);
                let mut bad = 0;
                for _ in 0..200 {
                    let v = [0, 1, 2].map(|_| f64::from(rng.unit() * 2.0 - 1.0));
                    let q = v.map(|x| x * 8.0 * f64::from(rng.unit()));
                    let r = dd(q, q).sqrt();
                    if r > 8.0 {
                        continue;
                    }
                    let mut e = q;
                    for i in 0..out[3][2] as usize {
                        let w = wide([out[HEAD + i][0], out[HEAD + i][1], out[HEAD + i][2]]);
                        let l = dd(w, w).sqrt();
                        let (l, jump) = if l > 2.0 { (l, 10.0 - l) } else { (1.0, 0.0) };
                        let d = dd(e, w) / l + f64::from(out[HEAD + i][3]);
                        if d < 0.0 {
                            e = plus(e, w, if jump == 0.0 { -2.0 * d } else { -jump } / l);
                        }
                    }
                    let mut p =
                        [0, 1, 2].map(|i| f64::from(out[i][3]) + dd(wide([out[i][0], out[i][1], out[i][2]]), e));
                    let mut k = f64::from(out[3][0]);
                    let mut frame = [X, Y, Z];
                    for n in out[3][1] as usize..DEEP {
                        if dd(p, p) > 400.0 || k * f.unit * r > 300.0 {
                            break;
                        }
                        k *= turn(&s, &mut p, &mut frame, n).0;
                    }
                    let a = (dd(p, p).sqrt() - 1.0) / k / f.unit;
                    let b = distance(&s, w.inside(plus(f.at, q, f.unit)), f.unit * r) / f.unit;
                    bad += ((a - b).abs() > 0.03 * r) as u32;
                    total += 1;
                }
                if bad > 6 {
                    println!(
                        "  {fold:?} {seed} image {i} : faux {bad}, parois {}, tours {}, origine 1e{:.1}, échelle/dég {:.1}",
                        out[3][2],
                        out[3][1],
                        f.gone / 2.302585,
                        f.unit / f.clearance
                    );
                }
                wrong += bad;
                worst = worst.max(bad);
            }
        }
        println!(
            "{fold:?} : points faux {:.2} %, pire image {:.0} %, sauts de distance {hops}, parois max {most}",
            100.0 * wrong as f32 / total as f32,
            worst as f32 / 2.0
        );
    }
}
