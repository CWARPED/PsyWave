//! Voyages dans les fractales 2D à formule (Mandelbrot, Julia...) : choisir une destination qui reste belle de bout en bout.
//!
//! Une destination est cherchée en descendant de niveau en niveau vers les zones
//! riches, puis tout le trajet est contrôlé : part de noir, contraste, et finesse
//! (sinon « bouillie de pixels »). Un trajet qui échoue n'est jamais montré.
use super::Rng;
use super::big::Big;
use super::dd::Dd;
use super::slots::{MAP_AB, MAP_C, MAP_COUNTS, MAP_REF, MAP_SCALE, MAP_TINY, MAP_VIEW, Params};

/// Fin du voyage, bien avant la limite de précision (~1e-18 pour le calcul GPU).
pub const END_RADIUS: f64 = 1e-13;
const CAP: u32 = 5000;
/// Limite du calcul en contrôle manuel, où l'on descend bien plus bas.
pub const DEEP_CAP: u32 = 60_000;
const BAILOUT2: f64 = 65536.0;

/// Mesures de l'image à un niveau de zoom, pour caler couleurs et calcul.
#[derive(Clone, Copy, Debug, Default)]
pub struct Level {
    pub lo: f32,
    pub hi: f32,
    pub max_iter: f32,
    pub inside: f32,
    pub busy: f32,
    /// Part de l'image loin de tout détail (aplat).
    pub flat: f32,
    pub mean: f32,
}

pub struct Plan {
    pub id: u64,
    pub formula: Formula,
    pub start_radius: f64,
    pub levels: Vec<Level>,
    /// Trajectoire de référence du centre, en haute précision puis arrondie.
    pub orbit: Vec<[f64; 2]>,
    /// Début, dans `orbit`, de la trajectoire de recalage.
    pub rebase: usize,
    pub center: [f64; 2],
    /// Suite des chiffres du centre.
    pub center_low: [f64; 2],
    /// Passages trop près de zéro pour le 32 bits : (tour, x, y, exposant).
    pub tiny: Vec<[f32; 4]>,
}

/// Formule répétée pour chaque point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Formula {
    Mandelbrot,
    /// Même formule, mais constante fixe : c'est le point de départ qui varie.
    Julia([f64; 2]),
    /// Valeurs absolues à chaque tour.
    Ship,
    /// Symétrie miroir à chaque tour.
    Tricorn,
}

impl Formula {
    /// Numéro, pour le shader et pour `Plan::pack`.
    pub fn code(self) -> f64 {
        match self {
            Formula::Mandelbrot => 0.0,
            Formula::Julia(_) => 1.0,
            Formula::Ship => 2.0,
            Formula::Tricorn => 3.0,
        }
    }
}

/// Ondulation lente de l'image : ampleur et phase.
#[derive(Clone, Copy, Default)]
pub struct Ripple {
    pub size: f32,
    pub phase: f32,
}

#[derive(Clone, Copy)]
pub(super) struct Sample {
    mu: f64,
    /// Distance au bord de l'ensemble.
    pub(super) dist: f64,
}

/// Réel simple ou double précision, pour n'écrire la formule qu'une fois.
trait Real:
    Copy + From<f64> + std::ops::Add<Output = Self> + std::ops::Sub<Output = Self> + std::ops::Mul<Output = Self>
{
    fn hi(self) -> f64;
}
impl Real for f64 {
    fn hi(self) -> f64 {
        self
    }
}
impl Real for Dd {
    fn hi(self) -> f64 {
        self.0
    }
}

/// Signe du terme croisé 2xy selon la formule.
pub(super) fn cross_sign(f: Formula, xy: f64) -> f64 {
    match f {
        Formula::Ship if xy < 0.0 => -1.0,
        Formula::Tricorn => -1.0,
        _ => 1.0,
    }
}

fn step<T: Real>(f: Formula, z: [T; 2], c: [T; 2]) -> [T; 2] {
    let xy = z[0] * z[1];
    let k = T::from(2.0 * cross_sign(f, xy.hi()));
    [z[0] * z[0] - z[1] * z[1] + c[0], k * xy + c[1]]
}

/// `None` : le point ne s'échappe pas (intérieur, en noir).
fn escape<T: Real>(f: Formula, p: [T; 2]) -> Option<Sample> {
    let (mut z, c, grow) = match f {
        Formula::Julia(c) => (p, [c[0].into(), c[1].into()], 0.0),
        _ => ([T::from(0.0); 2], p, 1.0),
    };
    // Matrice des dérivées : valable aussi pour les formules à miroir.
    let mut j = if grow == 0.0 { [1.0, 0.0, 0.0, 1.0] } else { [0.0; 4] };
    for n in 0..CAP {
        let (x, y) = (z[0].hi(), z[1].hi());
        let s = cross_sign(f, x * y);
        j = [
            2.0 * (x * j[0] - y * j[2]) + grow,
            2.0 * (x * j[1] - y * j[3]),
            2.0 * s * (y * j[0] + x * j[2]),
            2.0 * s * (y * j[1] + x * j[3]) + grow,
        ];
        z = step(f, z, c);
        let (x, y) = (z[0].hi(), z[1].hi());
        let r2 = x * x + y * y;
        if r2 > BAILOUT2 {
            let r = r2.sqrt();
            let g = [(x * j[0] + y * j[2]) / r, (x * j[1] + y * j[3]) / r];
            return Some(Sample {
                mu: n as f64 + 1.0 - r.log2().log2(),
                dist: r * r.ln() / (g[0] * g[0] + g[1] * g[1]).sqrt().max(1e-300),
            });
        }
    }
    None
}

/// Un point d'une grille posée sur la vue.
pub(super) fn sample(f: Formula, c: [Dd; 2], r: f64, i: usize, j: usize, nx: usize, ny: usize) -> Option<Sample> {
    let u = ((i as f64 + 0.5) / nx as f64 * 2.0 - 1.0) * r * 16.0 / 9.0;
    let w = ((j as f64 + 0.5) / ny as f64 * 2.0 - 1.0) * r;
    let p = [c[0] + u.into(), c[1] + w.into()];
    if r < 1e-9 { escape(f, p) } else { escape(f, [p[0].0, p[1].0]) }
}
fn grid(f: Formula, c: [Dd; 2], r: f64, nx: usize, ny: usize) -> Vec<Option<Sample>> {
    let mut v = Vec::with_capacity(nx * ny);
    for j in 0..ny {
        for i in 0..nx {
            v.push(sample(f, c, r, i, j, nx, ny));
        }
    }
    v
}

/// Régions de départ connues pour leur richesse (centre, rayon).
const MANDELBROT: [(f64, f64, f64); 14] = [
    (-0.7436, 0.1318, 0.0020),
    (-0.7445, 0.1217, 0.0015),
    (-0.7470, 0.1070, 0.0020),
    (-0.7269, 0.1889, 0.0030),
    (-0.7746, 0.1242, 0.0030),
    (0.2925, 0.0149, 0.0015),
    (0.3245, 0.0485, 0.0100),
    (0.3750, 0.2170, 0.0100),
    (-0.0880, 0.6540, 0.0060),
    (-0.1625, 1.0260, 0.0060),
    (-0.5620, 0.6430, 0.0200),
    (-0.6750, 0.3600, 0.0100),
    (-1.2560, 0.3800, 0.0200),
    (-0.1011, 0.9563, 0.0120),
];

const SHIP: [(f64, f64, f64); 9] = [
    (-1.7550, -0.0300, 0.050),
    (-1.7700, -0.0400, 0.020),
    (-1.6200, -0.0020, 0.020),
    (-1.8610, -0.0020, 0.010),
    (-1.9410, -0.0010, 0.005),
    (-0.5150, -0.5200, 0.100),
    (0.4500, -1.0300, 0.150),
    (-1.2000, -0.1800, 0.150),
    (-0.6500, -0.9000, 0.200),
];
const TRICORN: [(f64, f64, f64); 6] = [
    (-1.2500, 0.0800, 0.150),
    (0.3000, 0.6000, 0.200),
    (0.6000, 1.0500, 0.200),
    (-1.4000, 0.0200, 0.080),
    (-0.4500, 0.8000, 0.200),
    (0.4200, 0.7500, 0.100),
];
/// Constantes de Julia connues pour leurs spirales et leurs dentelles.
const JULIA: [[f64; 2]; 10] = [
    [-0.8, 0.156],
    [-0.7269, 0.1889],
    [0.285, 0.0125],
    [-0.4, 0.6],
    [-0.835, -0.2321],
    [-0.70176, -0.3842],
    [0.355, 0.355],
    [-0.54, 0.54],
    [-0.7436, 0.1318],
    [-0.162, 1.041],
];

pub const FORMULAS: usize = 4;
fn pick(rng: &mut Rng, which: usize) -> (Formula, (f64, f64, f64)) {
    match which {
        0 => (Formula::Mandelbrot, MANDELBROT[rng.below(MANDELBROT.len())]),
        1 => {
            let c = JULIA[rng.below(JULIA.len())];
            let j = |v: f64, r: f32| v + (r as f64 - 0.5) * 0.002;
            let c = [j(c[0], rng.unit()), j(c[1], rng.unit())];
            let (x, y) = (rng.unit() as f64 - 0.5, rng.unit() as f64 - 0.5);
            (Formula::Julia(c), (x * 1.4, y * 0.8, 0.5))
        }
        2 => (Formula::Ship, SHIP[rng.below(SHIP.len())]),
        _ => (Formula::Tricorn, TRICORN[rng.below(TRICORN.len())]),
    }
}

pub(super) fn descend(rng: &mut Rng, which: usize) -> Option<(Formula, [Dd; 2])> {
    let (f, (sx, sy, sr)) = pick(rng, which);
    let mirror = matches!(f, Formula::Mandelbrot | Formula::Tricorn);
    let flip = if mirror && rng.unit() < 0.5 { -1.0 } else { 1.0 };
    let mut c = [Dd::from(sx), Dd::from(sy * flip)];
    let mut r = sr;
    const NX: usize = 26;
    const NY: usize = 16;
    while r > END_RADIUS * 0.3 {
        let g = grid(f, c, r, NX, NY);
        let mut best: Vec<(f64, usize, usize)> = vec![];
        for j in 1..NY - 1 {
            for i in 1..NX - 1 {
                let Some(s) = &g[j * NX + i] else { continue };
                let (mut inside, mut var) = (0, 0.0);
                for (dj, di) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1)] {
                    match &g[(j as i32 + dj) as usize * NX + (i as i32 + di) as usize] {
                        None => inside += 1,
                        Some(n) => var += ((n.mu + 9.0).ln() - (s.mu + 9.0).ln()).abs(),
                    }
                }
                // Riche alentour, près du bord, mais pas au bord d'une grande zone noire.
                // Les zones lentes à s'échapper sont les plus ouvragées (spirales).
                let near = -(s.dist / r).max(1e-4).ln() * 0.12;
                let score =
                    var.min(2.0) + near - 0.5 * inside as f64 + 0.9 * (s.mu + 5.0).ln() + rng.unit() as f64 * 0.6;
                best.push((score, i, j));
            }
        }
        // On essaie les meilleurs candidats jusqu'à une vue suivante réussie.
        best.sort_by(|a, b| b.0.total_cmp(&a.0));
        let next = r / 4.5;
        c = best.into_iter().take(10).find_map(|(_, i, j)| {
            let u = ((i as f64 + 0.5) / NX as f64 * 2.0 - 1.0) * r * 16.0 / 9.0;
            let w = ((j as f64 + 0.5) / NY as f64 * 2.0 - 1.0) * r;
            let c = [c[0] + u.into(), c[1] + w.into()];
            measure(f, c, next).reject(next, 0.0).is_none().then_some(c)
        })?;
        r = next;
    }
    Some((f, c))
}

/// Contrôle une vue. `px` : taille d'un pixel par rapport au rayon.
pub(super) fn measure(f: Formula, c: [Dd; 2], r: f64) -> Level {
    Level::of(&grid(f, c, r, 28, 16), r)
}

impl Level {
    pub(super) fn of(g: &[Option<Sample>], r: f64) -> Level {
        let px = r / 540.0; // référence : image de 1080 lignes
        let mut mu: Vec<f32> = g.iter().flatten().map(|s| s.mu as f32).collect();
        let n = g.len() as f32;
        let inside = 1.0 - mu.len() as f32 / n;
        let busy = g.iter().flatten().filter(|s| s.dist < 0.6 * px).count() as f32 / n;
        let flat = g.iter().flatten().filter(|s| s.dist > 0.22 * r).count() as f32 / n;
        if mu.is_empty() {
            return Level { inside, ..Default::default() };
        }
        mu.sort_by(f32::total_cmp);
        let q = |p: f32| mu[((mu.len() - 1) as f32 * p) as usize];
        let (lo, hi) = (q(0.02), q(0.88));
        let max_iter = (q(0.995) * 1.25 + 60.0).min(DEEP_CAP as f32);
        let mean = (mu.iter().sum::<f32>() + inside * n * max_iter) / n - lo;
        Level { lo, hi, max_iter, inside, busy, flat, mean }
    }

    /// Pourquoi cette vue ne doit pas être montrée, s'il y a une raison.
    /// `slack` : tolérance pour les vues intermédiaires, entre deux étapes choisies.
    pub(super) fn reject(&self, r: f64, slack: f32) -> Option<&'static str> {
        // La vue d'ensemble contient forcément le corps noir de l'ensemble.
        let black = if r > 0.01 { 0.46 } else { 0.28 };
        if self.inside > black {
            Some("trop de noir")
        } else if self.busy > 0.40 + slack || self.inside + self.busy > black + 0.2 + slack {
            Some("fouillis")
        } else if self.hi - self.lo < 4.0 || self.flat > 0.42 + slack {
            Some("presque uni")
        } else if self.mean > 420.0 {
            Some("trop lent à calculer")
        } else {
            None
        }
    }
}

/// Trajectoire de référence d'un point, et début de celle de recalage.
pub(super) fn orbit(f: Formula, c: [Dd; 2]) -> (Vec<[f64; 2]>, usize) {
    let run = |mut z: [Dd; 2], c: [Dd; 2]| {
        let mut o = vec![[z[0].0, z[1].0]];
        for _ in 0..CAP {
            z = step(f, z, c);
            o.push([z[0].0, z[1].0]);
            if z[0].0 * z[0].0 + z[1].0 * z[1].0 > 64.0 {
                break;
            }
        }
        o
    };
    let zero = [Dd::default(); 2];
    match f {
        // Deux trajectoires à la suite : celle du centre, puis celle du point zéro,
        // sur laquelle se recaler quand un pixel passe près de zéro.
        Formula::Julia(k) => {
            let k = [k[0].into(), k[1].into()];
            let mut o = run(c, k);
            let n = o.len();
            o.extend(run(zero, k));
            (o, n)
        }
        _ => (run(zero, c), 0),
    }
}

/// Cherche une destination ; abandonne après quelques essais pour laisser leur tour
/// aux autres fractales.
pub fn search(rng: &mut Rng, id: u64, which: usize) -> Option<Plan> {
    (0..40).find_map(|_| {
        let (f, c) = descend(rng, which)?;
        // Du plus profond au plus large : le voyage commence à la vue la plus large
        // à partir de laquelle tout est beau.
        let widest = 0.35 + 0.35 * rng.unit() as f64;
        let count = (widest / (END_RADIUS * 0.4)).log2().ceil() as i32;
        let mut levels = vec![];
        let mut start_radius = 0.0;
        for k in (0..count).rev() {
            let r = widest * 0.5f64.powi(k);
            let l = measure(f, c, r);
            if l.reject(r, 0.1).is_some() {
                break;
            }
            levels.push(l);
            start_radius = r;
        }
        levels.reverse();
        if start_radius < if f == Formula::Mandelbrot { 0.003 } else { 0.0005 } {
            return None;
        }
        // Un trajet trop dépouillé (simples branches) ne vaut pas le voyage.
        let deep = &levels[levels.len() / 5..];
        let rich = deep.iter().map(|l| l.hi - l.lo).sum::<f32>() / deep.len() as f32;
        let wanted = match f {
            Formula::Mandelbrot => 24.0,
            Formula::Julia(_) => 18.0,
            _ => 14.0,
        };
        if rich < wanted {
            return None;
        }
        // Adoucit les réglages le long du trajet : pas d'à-coup de couleur.
        for _ in 0..2 {
            let src = levels.clone();
            for i in 0..src.len() {
                let (a, b) = (src[i.saturating_sub(1)], src[(i + 1).min(src.len() - 1)]);
                let m = |f: fn(&Level) -> f32| 0.25 * f(&a) + 0.5 * f(&src[i]) + 0.25 * f(&b);
                levels[i].lo = m(|l| l.lo);
                levels[i].hi = m(|l| l.hi);
                levels[i].max_iter = levels[i].max_iter.max(m(|l| l.max_iter));
            }
        }
        let (orbit, rebase) = orbit(f, c);
        Some(Plan {
            id,
            formula: f,
            start_radius,
            levels,
            orbit,
            rebase,
            center: [c[0].0, c[1].0],
            center_low: [c[0].1, c[1].1],
            tiny: vec![],
        })
    })
}

/// Une destination en une suite de nombres, pour voyager entre deux fils du navigateur.
impl Plan {
    pub fn pack(&self) -> Vec<f64> {
        let c = if let Formula::Julia(c) = self.formula { c } else { [0.0; 2] };
        let mut v = vec![
            self.id as f64,
            self.formula.code(),
            c[0],
            c[1],
            self.start_radius,
            self.rebase as f64,
            self.center[0],
            self.center[1],
            self.center_low[0],
            self.center_low[1],
            self.levels.len() as f64,
        ];
        for l in &self.levels {
            v.extend([l.lo, l.hi, l.max_iter, l.inside, l.busy, l.flat, l.mean].map(f64::from));
        }
        v.extend(self.orbit.iter().flatten());
        v
    }
    pub fn unpack(v: &[f64]) -> Option<Plan> {
        let (head, rest) = v.split_at_checked(11)?;
        let (levels, orbit) = rest.split_at_checked(head[10] as usize * 7)?;
        Some(Plan {
            id: head[0] as u64,
            formula: match head[1] as u32 {
                0 => Formula::Mandelbrot,
                1 => Formula::Julia([head[2], head[3]]),
                2 => Formula::Ship,
                _ => Formula::Tricorn,
            },
            start_radius: head[4],
            rebase: head[5] as usize,
            center: [head[6], head[7]],
            center_low: [head[8], head[9]],
            tiny: vec![],
            levels: levels
                .as_chunks::<7>()
                .0
                .iter()
                .map(|l| {
                    let l: [f32; 7] = std::array::from_fn(|i| l[i] as f32);
                    let [lo, hi, max_iter, inside, busy, flat, mean] = l;
                    Level { lo, hi, max_iter, inside, busy, flat, mean }
                })
                .collect(),
            orbit: orbit.as_chunks::<2>().0.iter().map(|z| [z[0], z[1]]).collect(),
        })
    }
}

/// Début du calcul fait une fois pour toute l'image : écart ≈ a·d + b·d² + c·d³,
/// où d est la position dans la vue (1 = rayon). Évite des centaines d'itérations par pixel.
#[derive(Clone, Copy, Debug, Default)]
pub struct Skip {
    pub n: usize,
    pub a: [f64; 2],
    pub b: [f64; 2],
    pub c: [f64; 2],
}

impl Plan {
    /// Vrai si une trajectoire de recalage suit celle du centre.
    pub(super) fn tail(&self) -> bool {
        self.rebase > 0
    }
    pub fn level(&self, radius: f64) -> Level {
        let p = (self.start_radius / radius).log2().clamp(0.0, self.levels.len() as f64 - 1.001);
        let (i, f) = (p as usize, p.fract() as f32);
        let (a, b) = (self.levels[i], self.levels[i + 1]);
        let m = |x: f32, y: f32| x + (y - x) * f;
        Level {
            lo: m(a.lo, b.lo),
            hi: m(a.hi, b.hi),
            max_iter: m(a.max_iter, b.max_iter),
            inside: m(a.inside, b.inside),
            busy: m(a.busy, b.busy),
            flat: m(a.flat, b.flat),
            mean: m(a.mean, b.mean),
        }
    }

    /// `reach` : distance maximale d'un pixel au centre, en rayons.
    pub fn skip(&self, radius: f64, reach: f64) -> Skip {
        let mul = |p: [f64; 2], q: [f64; 2]| [p[0] * q[0] - p[1] * q[1], p[0] * q[1] + p[1] * q[0]];
        let len = |p: [f64; 2]| (p[0] * p[0] + p[1] * p[1]).sqrt();
        let mut s = Skip::default();
        let (mut add, mut len_ref) = (radius, self.orbit.len());
        match self.formula {
            Formula::Julia(_) => {
                s.a = [radius, 0.0];
                (add, len_ref) = (0.0, self.rebase);
            }
            Formula::Mandelbrot => {}
            // Miroirs : tant qu'aucun n'est franchi, une matrice (lignes a et b) suffit.
            _ => {
                for (n, &[x, y]) in self.orbit.iter().enumerate().take(len_ref.saturating_sub(2)) {
                    let size = (len(s.a) + len(s.b)) * reach;
                    if size > 2e-4 * x.abs().min(y.abs()) || size > 1e-3 {
                        break;
                    }
                    let k = 2.0 * cross_sign(self.formula, x * y);
                    let a = [0, 1].map(|i| 2.0 * (x * s.a[i] - y * s.b[i]) + [radius, 0.0][i]);
                    let b = [0, 1].map(|i| k * (y * s.a[i] + x * s.b[i]) + [0.0, radius][i]);
                    s = Skip { n: n + 1, a, b, c: [0.0; 2] };
                }
                return s;
            }
        }
        for n in 0..len_ref.saturating_sub(2) {
            let z2 = [2.0 * self.orbit[n][0], 2.0 * self.orbit[n][1]];
            let (za, zb, zc) = (mul(z2, s.a), mul(z2, s.b), mul(z2, s.c));
            let (aa, ab) = (mul(s.a, s.a), mul(s.a, s.b));
            let a = [za[0] + add, za[1]];
            let b = [zb[0] + aa[0], zb[1] + aa[1]];
            let c = [zc[0] + 2.0 * ab[0], zc[1] + 2.0 * ab[1]];
            if len(c) * reach * reach > 2e-4 * len(a) || len(a) * reach > 1e-2 {
                break;
            }
            s = Skip { n: n + 1, a, b, c };
        }
        s
    }
}

impl Plan {
    /// Un point de la vue, suivi par son écart à la trajectoire de référence. `d` : place
    /// dans la vue (1 = rayon). La distance rendue est comptée en rayons.
    pub(super) fn escape(&self, s: &Skip, radius: f64, d: [f64; 2], cap: u32) -> Option<Sample> {
        let cmul = |p: [f64; 2], q: [f64; 2]| [p[0] * q[0] - p[1] * q[1], p[0] * q[1] + p[1] * q[0]];
        let julia = matches!(self.formula, Formula::Julia(_));
        let (mut m, mut last) = (s.n, if julia { self.rebase } else { self.orbit.len() } - 1);
        let (mut dz, mut j);
        if matches!(self.formula, Formula::Ship | Formula::Tricorn) {
            dz = [s.a[0] * d[0] + s.a[1] * d[1], s.b[0] * d[0] + s.b[1] * d[1]];
            j = [s.a[0], s.a[1], s.b[0], s.b[1]];
        } else {
            let d2 = cmul(d, d);
            let (p, q, r) = (cmul(s.a, d), cmul(s.b, d2), cmul(s.c, cmul(d2, d)));
            dz = [p[0] + q[0] + r[0], p[1] + q[1] + r[1]];
            let (q, r) = (cmul(s.b, d), cmul(s.c, d2));
            let g = [0, 1].map(|i| s.a[i] + 2.0 * q[i] + 3.0 * r[i]);
            j = [g[0], -g[1], g[1], g[0]];
        }
        let grow = if julia { 0.0 } else { radius };
        let mut z = [0, 1].map(|i| self.orbit[m][i] + dz[i]);
        for n in s.n as u32..cap {
            if z[0] * z[0] + z[1] * z[1] < dz[0] * dz[0] + dz[1] * dz[1] || m >= last {
                (dz, m, last) = (z, self.rebase, self.orbit.len() - 1);
            }
            let ([ox, oy], [x, y]) = (self.orbit[m], z);
            let k = cross_sign(self.formula, x * y);
            j = [
                2.0 * (x * j[0] - y * j[2]) + grow,
                2.0 * (x * j[1] - y * j[3]),
                2.0 * k * (y * j[0] + x * j[2]),
                2.0 * k * (y * j[1] + x * j[3]) + grow,
            ];
            let e = ox * dz[1] + oy * dz[0] + dz[0] * dz[1];
            let w = if k == cross_sign(self.formula, ox * oy) { k * e } else { k * (2.0 * ox * oy + e) };
            let shift = if julia { [0.0; 2] } else { d.map(|v| v * radius) };
            dz = [(2.0 * ox + dz[0]) * dz[0] - (2.0 * oy + dz[1]) * dz[1] + shift[0], 2.0 * w + shift[1]];
            m += 1;
            z = [0, 1].map(|i| self.orbit[m][i] + dz[i]);
            let r2 = z[0] * z[0] + z[1] * z[1];
            if r2 > BAILOUT2 {
                let r = r2.sqrt();
                let g = [(z[0] * j[0] + z[1] * j[2]) / r, (z[0] * j[1] + z[1] * j[3]) / r];
                return Some(Sample {
                    mu: n as f64 + 1.0 - r.log2().log2(),
                    dist: r * r.ln() / g[0].hypot(g[1]).max(1e-300),
                });
            }
        }
        None
    }

    /// Paramètres du rendu communs aux voyages et à la carte libre. Les écarts partent avec
    /// leur exposant : le 32 bits ne descend pas sous 1e-38.
    pub(super) fn lay(&self, p: &mut Params, radius: f64, reach: f64, level: &Level, turn: f32, ripple: Ripple) {
        let s = self.skip(radius, reach);
        let size = s.a.iter().chain(&s.b).fold(0.0f64, |m, v| m.max(v.abs()));
        let exp = if size > 0.0 { size.log2() } else { radius.log2() }.floor();
        let k = |v: f64| (v * (-exp).exp2()) as f32;
        p[MAP_VIEW] = [radius as f32, turn.cos(), turn.sin(), ripple.size];
        p[MAP_COUNTS] = [level.max_iter, self.orbit.len() as f32, s.n as f32, ripple.phase];
        p[MAP_AB] = [k(s.a[0]), k(s.a[1]), k(s.b[0]), k(s.b[1])];
        p[MAP_C] = [k(s.c[0]), k(s.c[1]), level.lo, level.hi];
        p[MAP_REF] = [self.rebase as f32, self.formula.code() as f32, 0.0, 0.0];
        p[MAP_SCALE] = [exp as f32, radius.log2() as f32, self.tiny.len() as f32, 0.0];
        p[MAP_TINY..MAP_TINY + self.tiny.len()].copy_from_slice(&self.tiny);
    }
}

/// Calcul d'une trajectoire de référence en grande précision, étalé sur plusieurs images.
pub(super) struct Tracing {
    formula: Formula,
    pub at: [Big; 2],
    z: [Big; 2],
    c: [Big; 2],
    orbit: Vec<[f64; 2]>,
    /// Trajectoire de recalage (Julia).
    tail: Vec<[f64; 2]>,
    want: usize,
}
impl Tracing {
    pub fn new(old: &Plan, at: [Big; 2], want: usize) -> Self {
        let n = at[0].limbs();
        let zero = [Big::new(0.0, n), Big::new(0.0, n)];
        let (z, c, tail) = match old.formula {
            Formula::Julia(k) => (at.clone(), k.map(|v| Big::new(v, n)), old.orbit[old.rebase..].to_vec()),
            _ => (zero, at.clone(), vec![]),
        };
        let orbit = vec![[z[0].get(), z[1].get()]];
        Self { formula: old.formula, at, z, c, orbit, tail, want }
    }
    /// Avance un peu ; `true` quand c'est fini.
    pub fn advance(&mut self) -> bool {
        let n = self.at[0].limbs();
        for _ in 0..(1_200_000 / (n * n + 40)).max(300) {
            let [x, y] = &self.z;
            let xy = x.mul(y).twice();
            let xy = if cross_sign(self.formula, xy.get()) < 0.0 { xy.minus() } else { xy };
            self.z = [x.mul(x).add(&y.mul(y).minus()).add(&self.c[0]), xy.add(&self.c[1])];
            let z = [self.z[0].get(), self.z[1].get()];
            self.orbit.push(z);
            if z[0] * z[0] + z[1] * z[1] > 64.0 || self.orbit.len() >= self.want {
                return true;
            }
        }
        false
    }
    pub fn finish(self, id: u64) -> Plan {
        let small = |z: &[f64; 2]| z[0].abs().max(z[1].abs()) < 1e-30;
        let tiny = self.orbit.iter().enumerate().skip(1).filter(|(_, z)| small(z)).take(40);
        let tiny = tiny
            .map(|(i, z)| {
                let e = z[0].abs().max(z[1].abs()).max(1e-300).log2().floor();
                [i as f32, (z[0] * (-e).exp2()) as f32, (z[1] * (-e).exp2()) as f32, e as f32]
            })
            .collect();
        let rebase = if self.tail.is_empty() { 0 } else { self.orbit.len() };
        let mut orbit = self.orbit;
        orbit.extend(self.tail);
        let center = [self.at[0].get(), self.at[1].get()];
        Plan {
            id,
            formula: self.formula,
            start_radius: 1.0,
            levels: vec![],
            orbit,
            rebase,
            center,
            center_low: [0.0; 2],
            tiny,
        }
    }
}
