//! Voyages dans Mandelbrot : choisir une destination qui reste belle de bout en bout.
//!
//! Une destination est cherchée en descendant de niveau en niveau vers les zones
//! riches, puis tout le trajet est contrôlé : part de noir, contraste, et finesse
//! (sinon « bouillie de pixels »). Un trajet qui échoue n'est jamais montré.
use super::Rng;
use super::dd::Dd;

/// Fin du voyage, bien avant la limite de précision (~1e-18 pour le calcul GPU).
pub const END_RADIUS: f64 = 1e-13;
const CAP: u32 = 5000;
const BAILOUT2: f64 = 65536.0;

/// Mesures de l'image à un niveau de zoom, pour caler couleurs et calcul.
#[derive(Clone, Copy, Debug, Default)]
pub struct Level {
    pub lo: f32,
    pub hi: f32,
    pub max_iter: f32,
    pub inside: f32,
    pub busy: f32,
    pub mean: f32,
}

pub struct Plan {
    pub id: u64,
    pub start_radius: f64,
    pub levels: Vec<Level>,
    /// Trajectoire de référence du centre, en haute précision puis arrondie.
    pub orbit: Vec<[f64; 2]>,
    pub center: [f64; 2],
}

struct Sample {
    mu: f64,
    /// Distance au bord de l'ensemble.
    dist: f64,
}

/// `None` : le point ne s'échappe pas (intérieur, en noir).
fn escape(cx: Dd, cy: Dd, fine: bool) -> Option<Sample> {
    let (mut dx, mut dy) = (0.0f64, 0.0f64);
    let end = |n: u32, x: f64, y: f64, dx: f64, dy: f64| {
        let r2 = x * x + y * y;
        let r = r2.sqrt();
        Some(Sample {
            mu: n as f64 + 1.0 - (r.log2()).log2(),
            dist: r * r.ln() / (dx * dx + dy * dy).sqrt().max(1e-300),
        })
    };
    if fine {
        let (mut x, mut y) = (Dd::default(), Dd::default());
        for n in 0..CAP {
            (dx, dy) = (2.0 * (x.0 * dx - y.0 * dy) + 1.0, 2.0 * (x.0 * dy + y.0 * dx));
            let xy = x * y;
            (x, y) = (x * x - y * y + cx, xy + xy + cy);
            if x.0 * x.0 + y.0 * y.0 > BAILOUT2 {
                return end(n, x.0, y.0, dx, dy);
            }
        }
    } else {
        let (cx, cy) = (cx.0, cy.0);
        let (mut x, mut y) = (0.0f64, 0.0f64);
        for n in 0..CAP {
            (dx, dy) = (2.0 * (x * dx - y * dy) + 1.0, 2.0 * (x * dy + y * dx));
            (x, y) = (x * x - y * y + cx, 2.0 * x * y + cy);
            if x * x + y * y > BAILOUT2 {
                return end(n, x, y, dx, dy);
            }
        }
    }
    None
}

fn grid(c: [Dd; 2], r: f64, nx: usize, ny: usize) -> Vec<Option<Sample>> {
    let fine = r < 1e-9;
    let mut v = Vec::with_capacity(nx * ny);
    for j in 0..ny {
        for i in 0..nx {
            let u = ((i as f64 + 0.5) / nx as f64 * 2.0 - 1.0) * r * 16.0 / 9.0;
            let w = ((j as f64 + 0.5) / ny as f64 * 2.0 - 1.0) * r;
            v.push(escape(c[0] + u.into(), c[1] + w.into(), fine));
        }
    }
    v
}

/// Régions de départ connues pour leur richesse (centre, rayon).
const SEEDS: [(f64, f64, f64); 14] = [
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

pub(super) fn descend(rng: &mut Rng) -> Option<[Dd; 2]> {
    let (sx, sy, sr) = SEEDS[rng.below(SEEDS.len())];
    let flip = if rng.unit() < 0.5 { -1.0 } else { 1.0 };
    let mut c = [Dd::from(sx), Dd::from(sy * flip)];
    let mut r = sr;
    const NX: usize = 26;
    const NY: usize = 16;
    while r > END_RADIUS * 0.3 {
        let g = grid(c, r, NX, NY);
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
                let score = var.min(2.0) + near - 0.5 * inside as f64
                    + 0.9 * (s.mu + 5.0).ln()
                    + rng.unit() as f64 * 0.6;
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
            measure(c, next).reject(next).is_none().then_some(c)
        })?;
        r = next;
    }
    Some(c)
}

/// Contrôle une vue. `px` : taille d'un pixel par rapport au rayon.
pub(super) fn measure(c: [Dd; 2], r: f64) -> Level {
    let g = grid(c, r, 28, 16);
    let px = r / 540.0; // référence : image de 1080 lignes
    let mut mu: Vec<f32> = g.iter().flatten().map(|s| s.mu as f32).collect();
    let n = g.len() as f32;
    let inside = 1.0 - mu.len() as f32 / n;
    let busy = g.iter().flatten().filter(|s| s.dist < 0.6 * px).count() as f32 / n;
    if mu.is_empty() {
        return Level { inside, ..Default::default() };
    }
    mu.sort_by(f32::total_cmp);
    let q = |p: f32| mu[((mu.len() - 1) as f32 * p) as usize];
    let (lo, hi) = (q(0.02), q(0.88));
    let max_iter = (q(0.995) * 1.25 + 60.0).min(CAP as f32);
    let mean = (mu.iter().sum::<f32>() + inside * n * max_iter) / n - lo;
    Level { lo, hi, max_iter, inside, busy, mean }
}

impl Level {
    /// Pourquoi cette vue ne doit pas être montrée, s'il y a une raison.
    pub(super) fn reject(&self, r: f64) -> Option<&'static str> {
        // La vue d'ensemble contient forcément le corps noir de l'ensemble.
        let black = if r > 0.01 { 0.46 } else { 0.28 };
        if self.inside > black {
            Some("trop de noir")
        } else if self.busy > 0.40 || self.inside + self.busy > black + 0.2 {
            Some("fouillis")
        } else if self.hi - self.lo < 4.0 {
            Some("presque uni")
        } else if self.mean > 420.0 {
            Some("trop lent à calculer")
        } else {
            None
        }
    }
}

pub fn search(rng: &mut Rng, id: u64) -> Plan {
    loop {
        let Some(c) = descend(rng) else { continue };
        // Du plus profond au plus large : le voyage commence à la vue la plus large
        // à partir de laquelle tout est beau.
        let widest = 0.35 + 0.35 * rng.unit() as f64;
        let count = (widest / (END_RADIUS * 0.4)).log2().ceil() as i32;
        let mut levels = vec![];
        let mut start_radius = 0.0;
        for k in (0..count).rev() {
            let r = widest * 0.5f64.powi(k);
            let l = measure(c, r);
            if l.reject(r).is_some() {
                break;
            }
            levels.push(l);
            start_radius = r;
        }
        levels.reverse();
        if start_radius < 0.003 {
            continue;
        }
        // Un trajet trop dépouillé (simples branches) ne vaut pas le voyage.
        let deep = &levels[levels.len() / 5..];
        let rich = deep.iter().map(|l| l.hi - l.lo).sum::<f32>() / deep.len() as f32;
        if rich < 24.0 {
            continue;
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
        let mut orbit = vec![[0.0, 0.0]];
        let (mut x, mut y) = (Dd::default(), Dd::default());
        for _ in 0..CAP + 1 {
            let xy = x * y;
            (x, y) = (x * x - y * y + c[0], xy + xy + c[1]);
            orbit.push([x.0, y.0]);
            if x.0 * x.0 + y.0 * y.0 > 64.0 {
                break;
            }
        }
        return Plan { id, start_radius, levels, orbit, center: [c[0].0, c[1].0] };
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
            mean: m(a.mean, b.mean),
        }
    }

    /// `reach` : distance maximale d'un pixel au centre, en rayons.
    pub fn skip(&self, radius: f64, reach: f64) -> Skip {
        let mul = |p: [f64; 2], q: [f64; 2]| [p[0] * q[0] - p[1] * q[1], p[0] * q[1] + p[1] * q[0]];
        let len = |p: [f64; 2]| (p[0] * p[0] + p[1] * p[1]).sqrt();
        let mut s = Skip::default();
        for n in 0..self.orbit.len().saturating_sub(2) {
            let z2 = [2.0 * self.orbit[n][0], 2.0 * self.orbit[n][1]];
            let (za, zb, zc) = (mul(z2, s.a), mul(z2, s.b), mul(z2, s.c));
            let (aa, ab) = (mul(s.a, s.a), mul(s.a, s.b));
            let a = [za[0] + radius, za[1]];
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
