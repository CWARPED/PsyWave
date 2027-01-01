//! Volumes à une seule échelle (Mandelbulb, Mandelbox, Julia 3D) en 64 bits : distance à la
//! matière, et trajectoire de la caméra pour la carte graphique.
use crate::scene::math64::{D3, X, Y, Z, dot64, offset};
use crate::scene::orbit::{BOX_SIZE, Shape, julia_constant};
use crate::scene::slots::{COUNTS, HEAD, PARAMS, Params, START, STEPS};

type D4 = [f64; 4];

fn julia_turn(q: D4, c: [f32; 4]) -> D4 {
    let w = 2.0 * q[0];
    let c = c.map(f64::from);
    [q[0] * q[0] - q[1] * q[1] - q[2] * q[2] - q[3] * q[3] + c[0], w * q[1] + c[1], w * q[2] + c[2], w * q[3] + c[3]]
}
fn box_fold(z: D3) -> D3 {
    z.map(|v| v.clamp(-1.0, 1.0) * 2.0 - v)
}
/// Un tour du Mandelbulb autour de `p`.
fn bulb_turn(z: D3, p: D3, power: f64, twist: f64) -> D3 {
    let r = dot64(z, z).sqrt();
    let theta = (z[2] / r.max(1e-300)).clamp(-1.0, 1.0).acos() * power + twist;
    let phi = z[1].atan2(z[0]) * power + twist;
    let zr = r.powf(power);
    [theta.sin() * phi.cos() * zr + p[0], theta.sin() * phi.sin() * zr + p[1], theta.cos() * zr + p[2]]
}
fn norm2(q: &[f64]) -> f64 {
    q.iter().map(|v| v * v).sum()
}

/// Tours nécessaires pour que le relief suive l'échelle de la vue : nombre entier, et part
/// du dernier. Celui-ci arrive peu à peu, sinon chaque tour de plus se verrait d'un coup.
fn rounds(s: Shape, unit: f64) -> (usize, f64) {
    let deep = -unit.min(1.0).ln();
    let n = match s {
        Shape::Bulb => 8.0 + 0.75 * deep,
        Shape::Box => 11.0 + 2.0 * deep,
        Shape::Julia => 11.0 + 2.2 * deep,
    };
    (n as usize + 1, n.fract())
}

/// Répète `turn` jusqu'à ce qu'il renvoie `false`, `count` fois au plus, et mélange les deux
/// dernières distances estimées selon `part`.
fn repeat<S>(
    (count, part): (usize, f64),
    mut state: S,
    estimate: impl Fn(&S) -> f64,
    mut turn: impl FnMut(&mut S) -> bool,
) -> f64 {
    let mut before = None;
    for i in 0..count {
        if i + 1 == count {
            before = Some(estimate(&state));
        }
        if !turn(&mut state) {
            break;
        }
    }
    let last = estimate(&state);
    before.map_or(last, |b| b + (last - b) * part)
}

/// Distance à la matière. `a`, `b` : puissance et torsion (voir `Shape::distance`).
pub(super) fn distance(s: Shape, at: D3, a: f32, b: f32, unit: f64) -> f64 {
    let rounds = rounds(s, unit);
    let (a64, b64) = (f64::from(a), f64::from(b));
    match s {
        Shape::Bulb => repeat(
            rounds,
            // Point, dérivée, rayon.
            (at, 1.0f64, 0.0f64),
            |(_, slope, r)| 0.5 * r.max(1e-9).ln() * r / slope,
            |(z, slope, r)| {
                *r = dot64(*z, *z).sqrt();
                if *r > 2.0 {
                    return false;
                }
                *slope = r.powf(a64 - 1.0) * a64 * *slope + 1.0;
                *z = bulb_turn(*z, at, a64, b64);
                true
            },
        ),
        Shape::Box => {
            let size = f64::from(BOX_SIZE);
            let start = at.map(|v| v * size);
            repeat(
                rounds,
                (start, 1.0f64),
                |(z, slope)| 0.8 * (dot64(*z, *z).sqrt() - (a64.abs() - 1.0)) / slope / size,
                |(z, slope)| {
                    *z = box_fold(*z);
                    let k = 1.0 / dot64(*z, *z).clamp(b64, 1.0);
                    *z = offset(start, *z, k * a64);
                    *slope = *slope * k * a64.abs() + 1.0;
                    dot64(*z, *z) <= 1e4
                },
            )
        }
        Shape::Julia => {
            let constant = julia_constant(a, b);
            let start = [at[0], at[1], at[2], 0.0];
            repeat(
                rounds,
                // Point, dérivée au carré, rayon au carré.
                (start, 1.0f64, norm2(&start)),
                |(_, slope2, r2)| 0.25 * r2.max(1e-9).ln() * (r2 / slope2.max(1e-300)).sqrt(),
                |(q, slope2, r2)| {
                    *slope2 *= 4.0 * *r2;
                    *q = julia_turn(*q, constant);
                    *r2 = norm2(q);
                    *r2 <= 64.0
                },
            )
        }
    }
}

/// Un tour autour du point suivi, et comment il déforme son voisinage.
struct Turn {
    next: D4,
    /// Dérivée du tour : une ligne par coordonnée d'arrivée.
    slope: [D4; 4],
    /// Distance au premier pli : au-delà, `slope` ne vaut plus rien.
    edge: f64,
    /// Agrandissement compté dans l'estimation de distance.
    grow: f64,
}
impl Turn {
    fn julia(z: D4, constant: [f32; 4], r: f64) -> Self {
        let [x, y, u, v] = z.map(|v| 2.0 * v);
        Self {
            next: julia_turn(z, constant),
            slope: [[x, -y, -u, -v], [y, x, 0.0, 0.0], [u, 0.0, x, 0.0], [v, 0.0, 0.0, x]],
            edge: r,
            grow: 2.0 * r,
        }
    }

    fn mandelbox(p: D3, start: D3, scale: f64, inner: f64) -> Self {
        let folded = box_fold(p);
        let r2 = dot64(folded, folded);
        let k = 1.0 / r2.clamp(inner, 1.0);
        let [x, y, z] = offset(start, folded, k * scale);
        let inside = r2 > inner && r2 < 1.0;
        let mut slope = [[0.0; 4]; 4];
        for i in 0..3 {
            for j in 0..3 {
                let flip = if p[j].abs() > 1.0 { -1.0 } else { 1.0 };
                let d = (i == j) as u8 as f64 - if inside { 2.0 * folded[i] * folded[j] / r2 } else { 0.0 };
                slope[i][j] = scale * k * d * flip;
            }
        }
        let walls = p.iter().fold(1.0f64, |m, v| m.min((1.0 - v.abs()).abs()));
        Self {
            next: [x, y, z, 0.0],
            slope,
            edge: walls.min((r2.sqrt() - 1.0).abs()).min((r2.sqrt() - inner.sqrt()).abs()),
            grow: k * scale.abs(),
        }
    }

    fn mandelbulb(p: D3, start: D3, power: f64, twist: f64, r: f64) -> Self {
        let [x, y, z] = bulb_turn(p, start, power, twist);
        let h = 1e-6;
        let mut slope = [[0.0; 4]; 4];
        for (j, axis) in [X, Y, Z].into_iter().enumerate() {
            let after = bulb_turn(offset(p, axis, h), start, power, twist);
            let before = bulb_turn(offset(p, axis, -h), start, power, twist);
            for i in 0..3 {
                slope[i][j] = (after[i] - before[i]) / (2.0 * h);
            }
        }
        Self {
            next: [x, y, z, 0.0],
            slope,
            // Près de l'axe ou de la coupure des angles, la dérivée ne vaut plus rien.
            edge: p[0].hypot(p[1]).min(if p[0] < 0.0 { p[1].abs() } else { 1.0 }),
            grow: r.powf(power - 1.0) * power,
        }
    }
}

/// Étapes de la caméra (voir `bulb`, `box`, `julia.wgsl`). Les premiers tours, où toute la
/// vue suit la caméra, sont résumés en une matrice.
pub(super) fn track(s: Shape, at: D3, a: f32, b: f32, unit: f64, sight: f64, out: &mut Params) {
    let (count, part) = rounds(s, unit);
    let (a64, b64) = (f64::from(a), f64::from(b));
    let size = if s == Shape::Box { f64::from(BOX_SIZE) } else { 1.0 };
    let constant = julia_constant(a, b);
    let start = at.map(|v| v * size);
    // État avant chaque tour : point, matrice de l'écart, dérivée de la distance.
    let mut z = [start[0], start[1], start[2], 0.0];
    let first: [D3; 4] = [[size, 0.0, 0.0], [0.0, size, 0.0], [0.0, 0.0, size], [0.0; 3]];
    let (mut matrix, mut slope) = (first, 1.0f64);
    // Ajouté à chaque tour : le point de départ, sauf pour Julia qui part d'une constante.
    let add = if s == Shape::Julia { 0.0 } else { 1.0 };
    let far = match s {
        Shape::Box => 1e4,
        Shape::Bulb => 4.0,
        Shape::Julia => 64.0,
    };

    // Tours résumés, tant que la vue reste petite devant le premier pli.
    let (mut skip, mut linear, mut head) = (0, true, (matrix, slope));
    let mut steps: Vec<(D4, [D4; 4], f64)> = vec![];
    for i in 0..count {
        let r2 = norm2(&z);
        if r2 > far {
            break;
        }
        let (p, r) = ([z[0], z[1], z[2]], r2.sqrt());
        let turn = match s {
            Shape::Julia => Turn::julia(z, constant, r),
            Shape::Box => Turn::mandelbox(p, start, a64, b64),
            Shape::Bulb => Turn::mandelbulb(p, at, a64, b64, r),
        };
        // Étendue de la vue à ce tour ; au-delà d'une petite part, la matrice ne suffit plus.
        let reach = 1.1 * sight * unit * matrix.iter().map(|r| dot64(*r, *r)).sum::<f64>().sqrt();
        linear &= reach < 2e-3 * turn.edge.min(1.0);
        steps.push((z, turn.slope, turn.edge));

        let mut next =
            [0, 1, 2, 3].map(|i| [0, 1, 2].map(|j| (0..4).map(|l| turn.slope[i][l] * matrix[l][j]).sum::<f64>()));
        for i in 0..4 {
            for j in 0..3 {
                next[i][j] += add * first[i][j];
            }
        }
        (z, matrix, slope) = (turn.next, next, slope * turn.grow + add);
        // Les deux derniers tours restent à la carte, qui les mélange.
        if linear && i + 3 <= count {
            (skip, head) = (i + 1, (matrix, slope));
        }
    }
    // Il faut au moins un tour pour finir.
    if skip >= steps.len() {
        steps.push((z, [[0.0; 4]; 4], 0.0));
    }

    let row = |v: &[f64], w: f64| [v[0], v[1], v[2], w].map(|v| v as f32);
    for i in 0..4 {
        out[HEAD + i] = row(&head.0[i], 0.0);
    }
    out[START] = [head.1 as f32, skip as f32, 0.0, 0.0];
    let rows_each = match s {
        Shape::Julia => 1,
        Shape::Box => 2,
        Shape::Bulb => 4,
    };
    let mut levels = 0;
    for ((z, slope, edge), rows) in
        steps[skip.min(steps.len() - 1)..].iter().zip(out[STEPS..PARAMS].chunks_exact_mut(rows_each))
    {
        match s {
            Shape::Julia => rows[0] = z.map(|v| v as f32),
            Shape::Box => {
                let folded = box_fold([z[0], z[1], z[2]]);
                let r2 = dot64(folded, folded);
                rows[0] = row(z, r2 - 1.0);
                rows[1] = row(&z.map(|v| 1.0 - v.abs()), r2 - b64);
            }
            Shape::Bulb => {
                rows[0] = row(z, (0.02 * edge).min(3e-4).powi(2));
                for i in 0..3 {
                    rows[1 + i] = row(&slope[i], 0.0);
                }
            }
        }
        levels += 1;
    }
    out[COUNTS] = [(count - skip) as f32, part as f32, 0.0, levels as f32];
}
