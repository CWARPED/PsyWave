//! Formes repliées ou inversées, en 64 bits. Mêmes calculs que `scene/folds.rs`.
use crate::scene::folds::{Fold, Shape};
use crate::scene::math64::{D3, X, Y, Z, dot64, offset, reflect, to64};

/// Tours suivis au plus.
pub(super) const DEEP: usize = 90;

const H: f64 = std::f64::consts::FRAC_1_SQRT_2;
const ICO: D3 = [-0.5, -0.809_017, 0.309_017];
/// Chaque repli est une suite de miroirs. Mêmes replis que `Shape::folded`.
const CUBE: &[D3] = &[X, Y, Z, [H, -H, 0.0], [H, 0.0, -H], [0.0, H, -H]];
const TETRA: &[D3] = &[[H, H, 0.0], [H, 0.0, H], [0.0, H, H]];
const ICOSA: &[D3] = &[X, Y, ICO, X, Y, ICO, X, Y, ICO, X, Y, ICO, X, Y, ICO];
const FLAKE: &[D3] = &[X, Y, Z, [0.866_025_4, -0.5, 0.0], [0.5, -0.866_025_4, 0.0], [H, 0.0, -H]];
const TREE: &[D3] = &[X, Z];

pub(super) fn mirrors(f: Fold, n: usize) -> &'static [D3] {
    match f {
        Fold::Sponge | Fold::Octa => CUBE,
        Fold::Hybrid if n.is_multiple_of(2) => CUBE,
        Fold::Crystal | Fold::Hybrid => TETRA,
        Fold::Icosa | Fold::Dodeca => ICOSA,
        Fold::Flake => FLAKE,
        Fold::Tree => TREE,
        Fold::Bubbles | Fold::Vaults => &[],
    }
}

/// Un tour de la forme : nouveau point, agrandissement, et marge avant qu'un voisin ne
/// subisse un autre repli. `frame` suit la rotation subie.
pub(super) fn turn(s: &Shape, p: &mut D3, frame: &mut [D3; 3], n: usize) -> (f64, f64) {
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
        let r2 = dot64(*p, *p).max(1e-9);
        room = room.min(r2.sqrt());
        if s.fold == Fold::Vaults {
            room = room.min((r2.sqrt() - k.sqrt()).abs());
        }
        if s.fold == Fold::Bubbles || r2 < k {
            let axis = p.map(|v| v / r2.sqrt());
            *frame = frame.map(|c| reflect(c, axis));
            *p = p.map(|v| v * k / r2);
            return (k / r2, room);
        }
        return (1.0, room);
    }
    for &m in mirrors(s.fold, n) {
        let d = dot64(*p, m);
        room = room.min(d.abs());
        if d < 0.0 {
            *p = offset(*p, m, -2.0 * d);
            *frame = frame.map(|c| reflect(c, m));
        }
    }
    let (k, shift) = (f64::from(s.scale), to64(s.shift));
    let rows = s.rot.map(to64);
    let q = rows.map(|r| dot64(r, *p) * k);
    *frame = frame.map(|c| rows.map(|r| dot64(r, c)));
    *p = offset(q, shift, -1.0);
    if s.fold == Fold::Sponge || s.fold == Fold::Hybrid && n.is_multiple_of(2) {
        room = room.min((q[2] - 0.5 * shift[2]).abs() / k);
        if q[2] < 0.5 * shift[2] {
            p[2] = q[2];
        }
    }
    (k, room)
}

pub(super) fn trunk(s: &Shape, p: D3) -> f64 {
    let h = p[1].clamp(0.0, 1.0);
    let q = [p[0], p[1] - h, p[2]];
    dot64(q, q).sqrt() - f64::from(s.offset[0]) * (1.0 + h * (1.0 / f64::from(s.scale) - 1.0))
}

/// Volume plein d'un tour des formes à inversion, au point replié.
pub(super) fn solid(s: &Shape, p: D3, n: usize) -> f64 {
    let mut q = p;
    if s.fold == Fold::Bubbles {
        q = q.map(|v| v - 2.0 * (0.5 * v + 0.5).floor());
        return dot64(q, q).sqrt() - f64::from(s.offset[0]);
    }
    let mut flat = *s;
    flat.scale = 0.0; // aucune inversion : seulement le repli
    turn(&flat, &mut q, &mut [X, Y, Z], n);
    let rxy = q[0].hypot(q[1]);
    (rxy - 0.92784).max((rxy * q[2]).abs() / dot64(q, q).sqrt().max(1e-9))
}

/// Même volume, avec son signe : (distance, vrai si la paroi est sans épaisseur).
pub(super) fn signed(s: &Shape, p: D3, n: usize) -> (f64, bool) {
    if s.fold == Fold::Bubbles {
        return (solid(s, p, n), false);
    }
    let size = to64(s.offset);
    let q = [0, 1, 2].map(|i| if p[i].abs() > size[i] { 2.0 * size[i] * p[i].signum() - p[i] } else { p[i] });
    let rxy = q[0].hypot(q[1]);
    let sheet = rxy * q[2] / dot64(q, q).sqrt().max(1e-9);
    if rxy - 0.92784 > sheet.abs() { (rxy - 0.92784, false) } else { (sheet, true) }
}

/// Distance à la matière en 64 bits. Même formule que `Shape::distance`.
pub(super) fn distance(s: &Shape, c: D3, unit: f64) -> f64 {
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
            if (dot64(p, p).sqrt() - crown) / k > d {
                break;
            }
        }
        if dot64(p, p) > 400.0 || k * unit > 1200.0 {
            break;
        }
    }
    if tree { 0.8 * d } else { (dot64(p, p).sqrt() - 1.0) / k }
}
