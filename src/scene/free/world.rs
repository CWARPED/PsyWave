//! Le monde vu d'un vol libre : la forme, plus les parois des copies bien plus grandes d'où
//! l'on vient. Changer d'origine (`reroot`) garde au 64 bits tous ses chiffres.
use super::folded::{self, DEEP, mirrors, signed, solid, trunk, turn};
use crate::scene::folds::{Fold, Shape};
use crate::scene::math64::{D3, X, Y, Z, dot64, offset, reflect, to32, to64};
use crate::scene::slots::{COUNTS, MATRIX, PARAMS, Params, WALLS};

/// Plus petite échelle avant de changer d'origine : le 64 bits garde ainsi de la marge.
pub(super) const FLOOR: f64 = 1e-13;
/// Portée du regard, en unités de vue.
pub(super) const SIGHT: f64 = 300.0;
/// Les inversions courbent l'espace : marge sur les distances estimées tout droit.
const MARGIN: f64 = 3.0;
/// Portée la plus courte, quand la forme ne permet pas mieux.
pub(super) const SIGHT_MIN: f64 = 10.0;
/// Points témoins d'une image, et d'un changement d'origine. Trop peu : un petit coin de la
/// vue échappe à un repli, et la matière y paraît coupée.
const SEEN: usize = 2880;
const SEEN_ONCE: usize = 6000;

/// Plan où l'espace se replie : au-delà, on voit un miroir (ou, si `jump` n'est pas nul,
/// un autre endroit, décalé d'autant).
#[derive(Clone, Copy, Debug)]
struct Wall {
    normal: D3,
    offset: f64,
    jump: f64,
}
impl Wall {
    fn pass(&self, q: D3) -> D3 {
        let d = dot64(q, self.normal) + self.offset;
        if d >= 0.0 { q } else { offset(q, self.normal, if self.jump == 0.0 { -2.0 * d } else { -self.jump }) }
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

/// Paroi d'une copie bien plus grande, si vaste qu'elle paraît plate : distance = normale·q + décalage,
/// en valeur absolue si elle est sans épaisseur.
#[derive(Clone, Copy, Debug)]
struct Flat {
    normal: D3,
    offset: f64,
    thin: bool,
    /// Taille de l'élément d'origine.
    size: f64,
}
impl Flat {
    fn distance(&self, q: D3) -> f64 {
        let d = dot64(q, self.normal) + self.offset;
        if self.thin { d.abs() } else { d }
    }
}

/// Points répartis autour de la caméra, en unités de vue : une paroi qui n'en déplace
/// aucun ne se voit pas.
pub(super) fn witnesses(reach: f64, count: usize) -> Vec<D3> {
    (0..count)
        .map(|i| {
            let z = 1.0 - 2.0 * (i as f64 + 0.5) / count as f64;
            let (a, q) = (i as f64 * 2.399_963, (1.0 - z * z).sqrt());
            let r = reach * [1.0, 0.45, 0.2, 0.08, 0.03][i % 5];
            [r * q * a.cos(), r * q * a.sin(), r * z]
        })
        .collect()
}

/// Les mêmes, de tout près jusqu'à `reach` : chaque distance a sa part.
fn spread(reach: f64, count: usize) -> Vec<D3> {
    let shells = ((reach / 0.3).ln() / 0.8).ceil().max(1.0) as usize;
    let mut all = witnesses(1.0, count * 5);
    let mut i = 0;
    all.retain(|_| {
        i += 1;
        i % 5 == 1
    });
    for (i, q) in all.iter_mut().enumerate() {
        let r = reach * (-0.8 * (i % shells) as f64).exp();
        *q = q.map(|v| v * r);
    }
    all
}

/// Descente de la caméra dans la forme.
struct Walk {
    point: D3,
    zoom: f64,
    frame: [D3; 3],
    /// Parois vues de la caméra, distances en unités de vue.
    walls: Vec<Wall>,
    seen: Vec<D3>,
    unit: f64,
}
impl Walk {
    fn new(w: &World, at: D3, unit: f64, reach: f64, count: usize) -> Self {
        let mut s = Self { point: at, zoom: 1.0, frame: [X, Y, Z], walls: vec![], seen: spread(reach, count), unit };
        for w in &w.walls {
            let d = dot64(s.point, w.normal) + w.offset;
            if w.jump == 0.0 {
                s.fold(w.normal, d);
            } else {
                s.cross(w.normal, d, w.jump);
            }
        }
        s
    }
    /// Direction de la forme, vue de la caméra.
    fn see(&self, v: D3) -> D3 {
        self.frame.map(|c| dot64(c, v))
    }
    /// Miroir de normale `m` ; la caméra en est à `d`.
    fn fold(&mut self, m: D3, d: f64) {
        if d < 0.0 {
            self.point = offset(self.point, m, -2.0 * d);
            self.frame = self.frame.map(|c| reflect(c, m));
        }
        self.note(m, d.abs(), 0.0);
    }
    fn cross(&mut self, m: D3, d: f64, jump: f64) {
        if d < 0.0 {
            self.point = offset(self.point, m, -jump);
        }
        self.note(m.map(|v| v * d.signum()), d.abs(), jump);
    }
    fn note(&mut self, m: D3, d: f64, jump: f64) {
        let k = self.zoom * self.unit;
        let w = Wall { normal: self.see(m), offset: d / k, jump: jump / k };
        if self.seen.iter().any(|q| dot64(*q, w.normal) + w.offset < 0.0) {
            self.seen.iter_mut().for_each(|q| *q = w.pass(*q));
            self.walls.push(w);
        }
    }
    /// Au-dessus de `half`, l'espace descend de `shift`.
    fn step_over(&mut self, half: f64, shift: f64, jump: f64) {
        let above = self.point[2] - half;
        self.note([0.0, 0.0, above.signum()], above.abs(), jump);
        self.point[2] -= if self.point[2] < half { 0.0 } else { shift };
    }
    /// Un tour des formes à miroirs.
    fn turn(&mut self, s: &Shape, n: usize) {
        for &m in mirrors(s.fold, n) {
            self.fold(m, dot64(self.point, m));
        }
        let (k, shift) = (f64::from(s.scale), to64(s.shift));
        let rows = s.rot.map(to64);
        self.point = rows.map(|r| dot64(r, self.point) * k);
        self.frame = self.frame.map(|c| rows.map(|r| dot64(r, c)));
        self.zoom *= k;
        let half = 0.5 * shift[2];
        match s.fold {
            // Le tour suivant commence par un miroir en z : ce saut en est un aussi.
            Fold::Sponge => self.step_over(half, shift[2], 0.0),
            Fold::Hybrid if n.is_multiple_of(2) => self.step_over(half, shift[2], -shift[2]),
            _ => self.point[2] -= shift[2],
        }
        self.point[0] -= shift[0];
        self.point[1] -= shift[1];
    }
}

/// Changement d'origine : ancienne et nouvelle position, agrandissement et rotation.
#[derive(Clone)]
pub(super) struct Move {
    pub from: D3,
    pub at: D3,
    pub zoom: f64,
    frame: [D3; 3],
}
impl Move {
    /// Le même point, vu de la nouvelle origine.
    pub fn place(&self, q: D3) -> D3 {
        offset(self.at, self.turn(offset(q, self.from, -1.0)), self.zoom)
    }
    /// Le chemin inverse.
    pub fn back(&self) -> Self {
        let f = self.frame;
        let frame = [0, 1, 2].map(|i| [f[0][i], f[1][i], f[2][i]]);
        Self { from: self.at, at: self.from, zoom: 1.0 / self.zoom, frame }
    }
    pub fn turn(&self, v: D3) -> D3 {
        [0, 1, 2].map(|i| self.frame[0][i] * v[0] + self.frame[1][i] * v[1] + self.frame[2][i] * v[2])
    }
}

/// Copie retenue par `World::search`, avec ce qu'il faut garder des plus grandes.
struct Copy {
    point: D3,
    zoom: f64,
    frame: [D3; 3],
    walls: Vec<Wall>,
    /// Distances comptées depuis la caméra.
    flats: Vec<Flat>,
}

fn determinant([a, b, c]: [D3; 3]) -> f64 {
    a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])
}

impl World {
    pub fn new(shape: Shape) -> Self {
        Self { shape, walls: vec![], flats: vec![] }
    }
    /// Point équivalent dans la copie d'origine.
    pub(super) fn inside(&self, q: D3) -> D3 {
        self.walls.iter().fold(q, |q, w| w.pass(q))
    }

    /// Distance à la matière, copies plus grandes comprises.
    pub(super) fn distance(&self, at: D3, unit: f64) -> f64 {
        let q = self.inside(at);
        let d = folded::distance(&self.shape, q, unit);
        let d = self.flats.iter().fold(d, |d, f| d.min(0.7 * f.distance(q)));
        if self.shape.fold == Fold::Hybrid { self.beyond_cuts(at, unit, d) } else { d }
    }

    /// Miroirs seuls : une copie garde tous les replis visibles, aussi loin qu'on veut.
    pub(super) fn mirrored(&self) -> bool {
        !(self.shape.fold.inversive() || matches!(self.shape.fold, Fold::Tree | Fold::Hybrid))
    }

    /// Remplace l'origine par la copie plus petite où se trouve la caméra. `None` s'il
    /// faut attendre un meilleur endroit ; `must` : l'accepter même un peu visible.
    /// `reach` : étendue à garder exacte, en unités de vue.
    pub(super) fn reroot(&mut self, at: D3, unit: f64, reach: f64, must: bool) -> Option<Move> {
        let mut c = self.search(at, unit, reach, must)?;
        // Vue en miroir : la forme est symétrique, on passe de l'autre côté.
        if determinant(c.frame) < 0.0 {
            let m = mirrors(self.shape.fold, 0).first().copied().unwrap_or(X);
            c.point = reflect(c.point, m);
            c.frame = c.frame.map(|v| reflect(v, m));
        }
        let mv = Move { from: at, at: c.point, zoom: c.zoom, frame: c.frame };
        self.walls = (c.walls.iter())
            .map(|w| {
                let n = mv.turn(w.normal);
                let l = dot64(n, n).sqrt();
                let normal = n.map(|v| v / l);
                let offset = w.offset * unit * mv.zoom - dot64(normal, mv.at);
                Wall { normal, offset, jump: w.jump * unit * mv.zoom }
            })
            .collect();
        self.flats = (c.flats.iter().take(8))
            .map(|f| {
                let normal = mv.turn(f.normal);
                let offset = f.offset * mv.zoom - dot64(normal, mv.at);
                Flat { normal, offset, thin: f.thin, size: f.size * mv.zoom }
            })
            .collect();
        Some(mv)
    }

    /// Descend dans la forme et retient la dernière copie qui convient comme origine.
    fn search(&self, at: D3, unit: f64, reach: f64, must: bool) -> Option<Copy> {
        let s = self.shape;
        let curved = s.fold.inversive();
        // Les inversions courbent l'espace : la copie doit rester grande devant tout ce qu'on voit.
        let goal = if curved { 2e-3 / reach } else { 1e-2 };
        let mut w = Walk::new(self, at, unit, reach, SEEN_ONCE);
        let mut flats: Vec<Flat> = (self.flats.iter())
            .map(|f| Flat { normal: w.see(f.normal), offset: dot64(w.point, f.normal) + f.offset, ..*f })
            .filter(|f| f.offset.abs() < 1.4 * reach * unit)
            .collect();
        let mut best = None;
        for n in 0..DEEP {
            if w.zoom * unit > goal {
                break;
            }
            // Ce que ce tour laisse derrière lui ne doit pas se voir.
            let mut hidden = true;
            if curved || s.fold == Fold::Tree {
                let d = if curved { solid(&s, w.point, n) } else { trunk(&s, w.point) };
                // Arbre : l'arrondi entre deux branches s'étend un peu au-delà du tronc.
                let d = if curved { d / MARGIN } else { d - 0.1 };
                hidden = d / w.zoom > reach * unit;
                let size = 0.2 / w.zoom;
                if curved && !hidden && (size > 60.0 * reach * reach * unit || must) {
                    // Assez vaste pour paraître plate : on la garde ainsi.
                    let ((v, thin), h) = (signed(&s, w.point, n), 1e-7);
                    let near = |e: D3, h: f64| signed(&s, offset(w.point, e, h), n).0;
                    let slope = [X, Y, Z].map(|e| (near(e, h) - near(e, -h)) / (2.0 * h));
                    flats.push(Flat { normal: w.see(slope), offset: v / w.zoom, thin, size });
                    hidden = true;
                }
            }
            if curved {
                let center = dot64(w.point, w.point).sqrt();
                let (grow, room) = turn(&s, &mut w.point, &mut w.frame, n);
                hidden &= must || room / w.zoom > MARGIN * reach * unit;
                // La copie suppose l'espace droit : vrai seulement loin du centre de l'inversion.
                hidden &= must || grow == 1.0 || center / w.zoom > 50.0 * reach * unit;
                w.zoom *= grow;
            } else {
                w.turn(&s, n);
                hidden &= must || w.walls.iter().all(|w| w.jump == 0.0 || w.offset > reach);
            }
            if !hidden {
                break;
            }
            if w.zoom > 30.0 && (s.fold != Fold::Hybrid || n % 2 == 1) {
                let (walls, flats) = (w.walls.clone(), flats.clone());
                best = Some(Copy { point: w.point, zoom: w.zoom, frame: w.frame, walls, flats });
            }
        }
        best
    }

    /// Ce que la carte graphique doit savoir du voisinage de la caméra, à partir de `MATRIX`.
    /// Renvoie où commencent les parois plates, et leur nombre.
    /// `close` : distance à la matière, qui fixe la précision utile.
    pub(super) fn track(&self, eye: D3, unit: f64, close: f64, tone: f64, sight: f64, out: &mut Params) -> [f32; 2] {
        let s = &self.shape;
        let mut w = Walk::new(self, eye, unit, 1.1 * sight, SEEN);
        let first = (w.point, w.frame);
        let scale = unit.min(10.0 * close);
        let steps = s.fold.inversive() || s.fold == Fold::Tree;
        let mut done = 0;
        if !steps {
            // Miroirs : tous les tours plus grands que la vue se résument aux parois visibles.
            // La seconde borne garde à la carte tous les tours qui comptent dans les couleurs.
            while w.zoom * scale < 0.06 && w.zoom * tone < 0.05 && done < DEEP && w.walls.len() < 60 {
                w.turn(s, done);
                done += 1;
            }
        }
        for i in 0..3 {
            let f = w.zoom * unit;
            out[MATRIX + i] = [w.frame[0][i] * f, w.frame[1][i] * f, w.frame[2][i] * f, w.point[i]].map(|v| v as f32);
        }
        let walls = w.walls.len().min(PARAMS - WALLS);
        for (row, w) in out[WALLS..].iter_mut().zip(&w.walls) {
            // Un saut est rangé dans la longueur de la normale.
            let l = if w.jump == 0.0 { 1.0 } else { 10.0 + w.jump.abs() };
            *row = [w.normal[0] * l, w.normal[1] * l, w.normal[2] * l, w.offset].map(|v| v as f32);
        }
        let from = WALLS + walls;
        let (levels, end) = if steps { self.steps(&w, scale, from, out) } else { (0, from) };
        out[COUNTS] = [w.zoom as f32, done as f32, walls as f32, levels as f32];

        // Grandes parois plates, vues de la caméra.
        for (row, f) in out[end..].iter_mut().zip(&self.flats) {
            let n = first.1.map(|c| dot64(c, f.normal));
            let v = (dot64(first.0, f.normal) + f.offset) / unit;
            *row = [n[0], n[1], n[2], v].map(|v| v as f32);
            // Une paroi pleine se reconnaît à sa normale allongée.
            if !f.thin {
                *row = row.map(|v| v * 4.0);
            }
        }
        [end as f32, self.flats.len().min(PARAMS - end) as f32]
    }

    /// Étapes de la caméra, tour par tour, à partir de la ligne `at`. Renvoie leur nombre et
    /// la première ligne libre.
    fn steps(&self, w: &Walk, scale: f64, mut at: usize, out: &mut Params) -> (usize, usize) {
        let s = &self.shape;
        let (mut p, mut zoom, mut frame) = (w.point, w.zoom, w.frame);
        let rows = if s.fold.inversive() { 2 } else { 1 };
        let mut levels = 0;
        while at + rows <= PARAMS {
            if s.fold == Fold::Bubbles {
                p = p.map(|v| v - 2.0 * (0.5 * v + 0.5).floor());
            }
            let [x, y, z] = to32(p);
            out[at] = [x, y, z, 0.0];
            if rows == 2 {
                // Distances exactes aux replis : par différence, le 32 bits les perdrait.
                let size = if s.fold == Fold::Bubbles { [1.0; 3] } else { to64(s.offset) };
                let gap = [0, 1, 2].map(|i| size[i] - p[i].abs());
                let base = [0, 1, 2].map(|i| if gap[i] < 0.0 { size[i] + gap[i] } else { p[i] });
                out[at + 1] = [gap[0], gap[1], gap[2], dot64(base, base) - f64::from(s.scale)].map(|v| v as f32);
            }
            at += rows;
            levels += 1;
            if zoom * scale > 0.05 {
                break;
            }
            zoom *= turn(s, &mut p, &mut frame, levels - 1).0;
        }
        (levels, at)
    }

    /// Troncs, bulles et voûtes sont lisses : inutile d'approcher bien plus près que leur
    /// taille. Renvoie celle du plus grand élément parmi les plus proches.
    pub(super) fn grain(&self, at: D3) -> f64 {
        let c = self.inside(at);
        let s = &self.shape;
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
        for f in &self.flats {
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
            if tree && dot64(p, p) > 400.0 || k * low > 1e4 || k > 1e15 {
                break;
            }
        }
        // Le plus proche décide ; un voisin bien plus grand retient aussi, mais bien moins :
        // assez pour ne pas emplir l'écran d'une seule paroi, sans jamais arrêter la descente.
        let first = near[..n].iter().min_by(|a, b| a.0.total_cmp(&b.0)).map_or(0.0, |v| v.1);
        let close = near[..n].iter().filter(|v| v.0 <= 1.2 * low);
        close.fold(first.max(FLOOR), |m, v| m.max(0.1 * v.1))
    }

    /// Hybride : la forme est coupée net le long de plans. On tient compte de la matière qui
    /// commence juste derrière, sinon la caméra la découvrirait en la traversant.
    fn beyond_cuts(&self, c: D3, unit: f64, direct: f64) -> f64 {
        let s = &self.shape;
        let half = 0.5 * f64::from(s.shift[2]);
        let mut best = direct;
        let rest = |mut p: D3, mut k: f64, from: usize| {
            let mut frame = [X, Y, Z];
            for n in from..DEEP {
                if dot64(p, p) > 400.0 || k * unit > 1200.0 {
                    break;
                }
                k *= turn(s, &mut p, &mut frame, n).0;
            }
            (dot64(p, p).sqrt() - 1.0) / k
        };
        let mut p = c;
        for (i, wall) in self.walls.iter().enumerate() {
            let d = dot64(p, wall.normal) + wall.offset;
            if wall.jump != 0.0 && d.abs() < best {
                // Au pied du mur, vu de l'autre côté.
                let foot = offset(p, wall.normal, -d);
                let foot = if d >= 0.0 { offset(foot, wall.normal, -wall.jump) } else { foot };
                let q = self.walls[i + 1..].iter().fold(foot, |q, w| w.pass(q));
                best = best.min(d.abs() + rest(q, 1.0, 0).max(0.0));
            }
            p = wall.pass(p);
        }
        let (mut k, mut frame) = (1.0, [X, Y, Z]);
        for n in 0..DEEP {
            // Hauteur avant le saut : `turn` choisit ensuite son côté.
            let z = {
                let q = mirrors(s.fold, n).iter().fold(p, |q, m| offset(q, *m, -2.0 * dot64(q, *m).min(0.0)));
                dot64(to64(s.rot[2]), q) * f64::from(s.scale)
            };
            k *= turn(s, &mut p, &mut frame, n).0;
            if n % 2 == 0 {
                let gap = (z - half).abs() / k;
                if gap < best {
                    let foot = [p[0], p[1], if z < half { -half } else { half }];
                    best = best.min(gap + rest(foot, k, n + 1).max(0.0));
                }
            }
            if dot64(p, p) > 400.0 || k * unit > 1200.0 {
                break;
            }
        }
        best
    }
}
