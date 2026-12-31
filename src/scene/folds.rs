//! Formes à zoom sans fin. Chacune répète un même tour : replier l'espace, puis
//! l'agrandir. Autour d'un point fixe de ce tour, la forme est sa propre copie agrandie.
//! Mêmes calculs que `kifs.wgsl` et `inversion.wgsl`.
use super::math64::{D3, dot64};
use super::orbit::{V3, add, cross, dot, mul, norm};
use super::slots::{Params, SKY_UP, TURN};

pub type M3 = [V3; 3];
pub fn apply(m: &M3, p: V3) -> V3 {
    [dot(m[0], p), dot(m[1], p), dot(m[2], p)]
}
fn undo(m: &M3, p: V3) -> V3 {
    add(add(mul(m[0], p[0]), mul(m[1], p[1])), mul(m[2], p[2]))
}
fn rotation(axis: V3, angle: f32) -> M3 {
    let (a, s, c) = (norm(axis), angle.sin(), angle.cos());
    let k = 1.0 - c;
    [
        [c + a[0] * a[0] * k, a[0] * a[1] * k - a[2] * s, a[0] * a[2] * k + a[1] * s],
        [a[1] * a[0] * k + a[2] * s, c + a[1] * a[1] * k, a[1] * a[2] * k - a[0] * s],
        [a[2] * a[0] * k - a[1] * s, a[2] * a[1] * k + a[0] * s, c + a[2] * a[2] * k],
    ]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fold {
    /// Cube percé (éponge de Menger).
    Sponge,
    /// Tétraèdre (Sierpinski).
    Crystal,
    Octa,
    Icosa,
    Dodeca,
    /// Symétrie par six, comme la neige.
    Flake,
    Tree,
    /// Éponge et cristal en alternance.
    Hybrid,
    /// Bulles emboîtées (apollonienne).
    Bubbles,
    /// Voûtes et grottes (kleinienne).
    Vaults,
}
impl Fold {
    pub const ALL: [Fold; 10] = [
        Fold::Sponge,
        Fold::Crystal,
        Fold::Octa,
        Fold::Icosa,
        Fold::Dodeca,
        Fold::Flake,
        Fold::Tree,
        Fold::Hybrid,
        Fold::Bubbles,
        Fold::Vaults,
    ];
    /// Agrandissement par inversion (miroir sphérique) plutôt que par simple facteur.
    pub fn inversive(self) -> bool {
        matches!(self, Fold::Bubbles | Fold::Vaults)
    }
}

/// Miroir : ramène `p` du bon côté du plan passant par zéro.
fn mirror(p: V3, n: V3) -> V3 {
    let d = dot(p, n);
    if d < 0.0 { add(p, mul(n, -2.0 * d)) } else { p }
}
fn sort(p: V3) -> V3 {
    let [mut x, mut y, mut z] = p;
    if x < y {
        (x, y) = (y, x);
    }
    if x < z {
        (x, z) = (z, x);
    }
    if y < z {
        (y, z) = (z, y);
    }
    [x, y, z]
}
/// Troisième miroir de la symétrie de l'icosaèdre.
const ICOSA: V3 = [-0.5, -0.809_017, 0.309_017];

#[derive(Clone, Copy, Debug)]
pub struct Shape {
    pub fold: Fold,
    pub scale: f32,
    /// Décalage ; pour l'arbre : rayon du tronc ; pour les inversions : tailles.
    pub offset: V3,
    pub rot: M3,
    pub shift: V3,
}

/// Point fixe, avec ce que subit son voisinage pendant un cycle.
#[derive(Clone, Copy, Debug)]
pub struct Anchor {
    pub center: V3,
    pub turn: M3,
    pub zoom: f32,
    /// Étapes du point fixe pendant un cycle (inversions).
    pub stops: [V3; MAX_CYCLE],
    pub cycle: u32,
}
pub const MAX_CYCLE: usize = 6;
pub const INVERSION_STEPS: u32 = 40;

impl Shape {
    /// Paramètres du rendu qui décrivent la forme.
    pub(super) fn fill(&self, p: &mut Params) {
        for i in 0..3 {
            p[TURN + i] = if self.fold.inversive() {
                [0.0, 0.0, 0.0, self.offset[i]]
            } else {
                [self.rot[i][0], self.rot[i][1], self.rot[i][2], self.shift[i]]
            };
        }
        p[SKY_UP][0] = self.offset[0];
    }

    fn folded(&self, p: V3, n: u32) -> V3 {
        let abs = |p: V3| p.map(f32::abs);
        match self.fold {
            Fold::Sponge | Fold::Octa => sort(abs(p)),
            Fold::Hybrid if n.is_multiple_of(2) => sort(abs(p)),
            Fold::Crystal | Fold::Hybrid => {
                let [mut x, mut y, mut z] = p;
                if x + y < 0.0 {
                    (x, y) = (-y, -x);
                }
                if x + z < 0.0 {
                    (x, z) = (-z, -x);
                }
                if y + z < 0.0 {
                    (y, z) = (-z, -y);
                }
                [x, y, z]
            }
            Fold::Icosa | Fold::Dodeca => {
                let mut p = p;
                for _ in 0..5 {
                    p = mirror([p[0].abs(), p[1].abs(), p[2]], ICOSA);
                }
                p
            }
            Fold::Flake => {
                let p = mirror(abs(p), [0.866_025_4, -0.5, 0.0]);
                let [x, y, z] = mirror(p, [0.5, -0.866_025_4, 0.0]);
                if z > x { [z, y, x] } else { [x, y, z] }
            }
            Fold::Tree => [p[0].abs(), p[1], p[2].abs()],
            Fold::Bubbles | Fold::Vaults => p,
        }
    }
    /// Un tour : replier, tourner, agrandir, décaler.
    fn turn(&self, p: V3, n: u32) -> V3 {
        let c = self.shift;
        let q = mul(apply(&self.rot, self.folded(p, n)), self.scale);
        let mut o = add(q, mul(c, -1.0));
        let drilled = self.fold == Fold::Sponge || self.fold == Fold::Hybrid && n.is_multiple_of(2);
        if drilled && q[2] < 0.5 * c[2] {
            o[2] = q[2];
        }
        o
    }

    /// Tronc de l'arbre, de l'origine à la première fourche.
    fn trunk(&self, p: V3) -> f32 {
        let h = p[1].clamp(0.0, 1.0);
        let q = [p[0], p[1] - h, p[2]];
        dot(q, q).sqrt() - self.offset[0] * (1.0 + h * (1.0 / self.scale - 1.0))
    }

    /// Distance à la matière au point `anchor + x`. `unit` : échelle de la vue, qui fixe
    /// la finesse utile.
    pub fn distance(&self, a: &Anchor, x: V3, unit: f32) -> f32 {
        if self.fold.inversive() {
            return self.inversive_distance(a, x, unit);
        }
        let mut p = add(a.center, x);
        let mut s = 1.0f32;
        let tree = self.fold == Fold::Tree;
        // Rayon qui contient toutes les branches restantes.
        let crown = 1.0 / (1.0 - 1.0 / self.scale) + 0.4;
        let mut d = if tree { self.trunk(p) } else { 0.0 };
        for n in 0..40 {
            p = self.turn(p, n);
            s *= self.scale;
            if tree {
                d = blend(d, self.trunk(p) / s, 0.10 / s);
            }
            if tree && (dot(p, p).sqrt() - crown) / s > d {
                break;
            }
            if dot(p, p) > 400.0 || s * unit > 1200.0 {
                break;
            }
        }
        if tree { 0.8 * d } else { (dot(p, p).sqrt() - 1.0) / s }
    }

    fn turn_dir(&self, p: V3, v: V3, n: u32) -> V3 {
        // Les repliements sont des miroirs : l'écart suit exactement tant qu'il est petit.
        let h = 1e-3;
        let a = self.folded(add(p, mul(v, h)), n);
        let b = self.folded(add(p, mul(v, -h)), n);
        apply(&self.rot, mul(add(a, mul(b, -1.0)), 0.5 / h))
    }

    /// Vrai si tout le voisinage du point fixe subit les mêmes repliements.
    pub fn roomy(&self, a: &Anchor, margin: f32) -> bool {
        if self.fold.inversive() {
            return (0..a.cycle as usize).all(|i| self.inversive_room(a.stops[i]) > margin);
        }
        (0..6).all(|k| {
            let mut o = [0.0; 3];
            o[k / 2] = if k % 2 == 0 { margin } else { -margin };
            let (mut p, mut q) = (a.center, add(a.center, o));
            (0..a.cycle).all(|n| {
                let d = add(q, mul(p, -1.0));
                let (fp, fq) = (self.turn(p, n), self.turn(q, n));
                let got = add(fq, mul(fp, -1.0));
                let want = mul(self.turn_dir(p, d, n), self.scale);
                let e = add(got, mul(want, -1.0));
                // L'écart est ramené à sa taille : même proximité testée à chaque tour.
                (q, p) = (add(fp, mul(got, 1.0 / self.scale)), fp);
                dot(e, e) < 1e-4 * dot(want, want)
            })
        })
    }

    /// Point fixe après `cycle` tours, cherché près de `near`.
    /// `None` si aucun point fixe valable ne s'y trouve.
    pub fn anchor(&self, near: V3, cycle: u32) -> Option<Anchor> {
        if self.fold.inversive() {
            return self.inversive_anchor(near, cycle);
        }
        let mut p = near;
        let zoom = self.scale.powi(cycle as i32);
        for _ in 0..6 {
            let mut q = p;
            // Colonnes de la rotation composée.
            let mut col = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
            for n in 0..cycle {
                col = col.map(|c| self.turn_dir(q, c, n));
                q = self.turn(q, n);
            }
            let err = add(q, mul(p, -1.0));
            let m = [0, 1, 2].map(|r| [col[0][r], col[1][r], col[2][r]]);
            let mut d = [0.0; 3];
            for _ in 0..30 {
                d = mul(undo(&m, add(d, mul(err, -1.0))), 1.0 / zoom);
            }
            p = add(p, d);
            if dot(d, d) < 1e-13 {
                let turn = straighten(m)?;
                return Some(Anchor { center: p, turn, zoom, stops: [p; MAX_CYCLE], cycle });
            }
        }
        None
    }

    // ---- Inversions : l'agrandissement dépend du lieu. Près du point fixe on ne suit
    // que l'écart à sa trajectoire, sinon le calcul 32 bits manquerait de chiffres.

    /// Repliement : (signes, décalage) actifs au point `p`.
    fn tile(&self, p: V3) -> (V3, V3) {
        let mut sign = [1.0; 3];
        let mut move_ = [0.0; 3];
        for i in 0..3 {
            if self.fold == Fold::Bubbles {
                move_[i] = -2.0 * (0.5 * p[i]).round();
            } else if p[i].abs() > self.offset[i] {
                sign[i] = -1.0;
                move_[i] = 2.0 * self.offset[i] * p[i].signum();
            }
        }
        (sign, move_)
    }
    /// L'inversion agit-elle à la distance carrée `r2` ?
    fn inverts(&self, r2: f32) -> bool {
        self.fold == Fold::Bubbles || r2 < self.scale
    }
    /// Marge avant qu'un voisin subisse un autre repliement.
    fn inversive_room(&self, p: V3) -> f32 {
        let (sign, mv) = self.tile(p);
        let mut room = f32::MAX;
        for i in 0..3 {
            let edge = if self.fold == Fold::Bubbles {
                1.0 - (p[i] + mv[i]).abs()
            } else {
                (p[i].abs() - self.offset[i]).abs()
            };
            room = room.min(edge);
        }
        let q = [0, 1, 2].map(|i| sign[i] * p[i] + mv[i]);
        let r = dot(q, q).sqrt();
        room = room.min(r);
        if self.fold == Fold::Vaults {
            room = room.min((r - self.scale.sqrt()).abs());
        }
        room
    }
    /// Volume plein ajouté à chaque tour.
    fn solid(&self, p: V3) -> f32 {
        if self.fold == Fold::Bubbles {
            return dot(p, p).sqrt() - self.offset[0];
        }
        let rxy = p[0].hypot(p[1]);
        (rxy - 0.92784).max((rxy * p[2]).abs() / dot(p, p).sqrt().max(1e-6))
    }
    fn inversive_distance(&self, a: &Anchor, x: V3, unit: f32) -> f32 {
        let (mut x, mut s) = (x, 1.0f32);
        let mut near = true;
        let mut p = add(a.stops[0], x);
        let mut d = f32::MAX;
        for n in 0..INVERSION_STEPS {
            let stop = a.stops[(n % a.cycle) as usize];
            if near && dot(x, x) > 9e-4 {
                near = false;
                p = add(stop, x);
            }
            let from = if near { stop } else { p };
            let (sign, mv) = self.tile(from);
            let base = [0, 1, 2].map(|i| sign[i] * from[i] + mv[i]);
            if near {
                x = [0, 1, 2].map(|i| sign[i] * x[i]);
                p = add(base, x);
            } else {
                p = base;
            }
            d = d.min(self.solid(p) / s);
            let r2 = dot(p, p);
            if self.inverts(r2) {
                let k = self.scale / r2.max(1e-9);
                if near {
                    let b2 = dot(base, base);
                    let along = 2.0 * dot(base, x) + dot(x, x);
                    x = mul(add(mul(x, b2), mul(base, -along)), k / b2);
                }
                p = mul(p, k);
                s *= k;
            } else if !near && sign == [1.0; 3] {
                break; // ni pli ni inversion : plus rien ne changera
            }
            if s * unit > 1200.0 {
                break;
            }
        }
        0.7 * d
    }
    fn inversive_anchor(&self, near: V3, cycle: u32) -> Option<Anchor> {
        let mut p: D3 = near.map(f64::from);
        for round in 0..14 {
            let mut q = p;
            let mut stops = [[0.0f32; 3]; MAX_CYCLE];
            let mut zoom = 1.0f64;
            let mut col: [D3; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
            for stop in stops.iter_mut().take(cycle as usize) {
                *stop = q.map(|v| v as f32);
                let (sign, mv) = self.tile(*stop);
                q = [0, 1, 2].map(|i| f64::from(sign[i]) * q[i] + f64::from(mv[i]));
                col = col.map(|c| [0, 1, 2].map(|i| f64::from(sign[i]) * c[i]));
                let r2 = dot64(q, q);
                if self.inverts(r2 as f32) {
                    let k = f64::from(self.scale) / r2.max(1e-12);
                    col = col.map(|c| {
                        let along = 2.0 * dot64(q, c) / r2;
                        [0, 1, 2].map(|i| k * (c[i] - along * q[i]))
                    });
                    q = q.map(|v| v * k);
                    zoom *= k;
                }
            }
            let e: D3 = [0, 1, 2].map(|i| q[i] - p[i]);
            if dot64(e, e) < 1e-20 * zoom * zoom && round > 0 {
                let m = [0, 1, 2].map(|r| [0, 1, 2].map(|c| (col[c][r] / zoom) as f32));
                let center = p.map(|v| v as f32);
                return Some(Anchor { center, turn: straighten(m)?, zoom: zoom as f32, stops, cycle });
            }
            // Newton : (J - I) d = -e
            let a = [0, 1, 2].map(|r| [0, 1, 2].map(|c| col[c][r] - f64::from((r == c) as u8)));
            let cr = |a: D3, b: D3| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
            let (c0, c1, c2) = (cr(a[1], a[2]), cr(a[2], a[0]), cr(a[0], a[1]));
            let det = dot64(a[0], c0);
            if det.abs() < 1e-9 {
                return None;
            }
            for i in 0..3 {
                p[i] -= (c0[i] * e[0] + c1[i] * e[1] + c2[i] * e[2]) / det;
                if p[i].is_nan() || p[i].abs() >= 4.0 {
                    return None;
                }
            }
        }
        None
    }
}

/// Union arrondie : raccord doux entre deux branches.
fn blend(a: f32, b: f32, k: f32) -> f32 {
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}

/// Rotation exacte la plus proche ; refuse les miroirs, qui retourneraient l'image.
fn straighten(m: M3) -> Option<M3> {
    let x = norm(m[0]);
    let y = norm(add(m[1], mul(x, -dot(x, m[1]))));
    let z = cross(x, y);
    (dot(z, m[2]) > 0.9).then_some([x, y, z])
}

/// Un voyage : une forme, et le point où plonger.
#[derive(Clone, Copy, Debug)]
pub struct Trip {
    pub fold: Fold,
    pub scale: f32,
    pub offset: V3,
    pub axis: V3,
    pub angle: f32,
    pub near: V3,
    pub cycle: u32,
}
impl Trip {
    /// La forme ondule très lentement autour de ses réglages.
    pub fn shape(&self, seed: V3, t: f32) -> Shape {
        let w = |f: f32, p: f32| (t * f + p * 6.3).sin();
        let (a, b, c) = (w(0.05, seed[0]), w(0.037, seed[1]), w(0.043, seed[2]));
        let [x, y, z] = self.offset;
        let mut s = Shape {
            fold: self.fold,
            scale: self.scale,
            offset: [x, y + 0.010 * a, z + 0.010 * b],
            rot: rotation(self.axis, self.angle + 0.02 * c),
            shift: [0.0; 3],
        };
        match self.fold {
            Fold::Tree => {
                // Inclinaison des branches, puis torsion autour de la branche.
                let lean = rotation([0.0, 0.0, 1.0], self.angle + 0.03 * c);
                let twist = rotation([0.0, 1.0, 0.0], self.axis[0] + 0.05 * a);
                s.offset = self.offset;
                s.rot = [0, 1, 2].map(|r| undo(&lean, twist[r]));
                // La copie suivante part de la fourche, en haut du tronc.
                s.shift = mul(apply(&s.rot, [0.0, 1.0, 0.0]), s.scale);
            }
            Fold::Bubbles | Fold::Vaults => {
                s.scale = self.scale * (1.0 + 0.006 * a);
                s.offset = mul(self.offset, 1.0 + 0.004 * b);
            }
            _ => s.shift = mul(s.offset, s.scale - 1.0),
        }
        s
    }
}
