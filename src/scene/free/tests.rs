//! Essais du contrôle manuel sur de longs trajets.
use super::folded::{DEEP, distance, turn};
use super::world::FLOOR;
use super::*;
use crate::scene::math64::{D3, X, Y, Z, dot64, offset, to64};
use crate::scene::orbit::{Camera, add, mul, norm};
use crate::scene::slots::{COUNTS, MATRIX, PARAMS, WALLS};
use crate::scene::{Rng, flight, folds::Fold, infinite::Dive, trips::TRIPS};
use std::sync::Arc;

/// Zoom guidé vers le détail, bien plus bas que le 64 bits : la vue ne doit jamais se vider.
#[test]
fn zoom_2d_sans_fond() {
    for which in 0..flight::FORMULAS {
        let plan = flight::search(&mut Rng::new(5), 1, which).unwrap();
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
                    m.log_radius / std::f64::consts::LN_10,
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
            assert!(m.lost < 3.0, "{which} : vue vide à 1e{:.0}", m.log_radius / std::f64::consts::LN_10);
        }
    }
}

/// S'éloigner d'un bord ne doit pas faire bondir la vitesse.
#[test]
fn la_vitesse_monte_peu_a_peu() {
    let mut spans = vec![];
    for fold in Fold::ALL {
        let trip = *TRIPS.iter().find(|t| t.fold == fold).unwrap();
        let d = Dive::new(trip, &mut Rng::new(1)).unwrap();
        let at = offset(to64(d.anchor.center), to64(d.cam.pos), 1.0);
        let mut f = Fly::new(Body::Fold(World::new(d.shape)), at, d.cam, f64::from(d.r));
        let mut go = |z: f32, secs: usize| {
            let mut v = vec![];
            for _ in 0..secs * 60 {
                let (at, gone) = (f.at, f.gone);
                f.update(1.0 / 60.0, &Hand { go: [0.0, 0.0, z], speed: 1.0, ..Default::default() });
                let step = offset(f.at, at, -1.0);
                if f.gone == gone {
                    v.push(dot64(step, step).sqrt() * (-gone).exp());
                }
            }
            v
        };
        go(1.0, 3);
        let v = go(-1.0, 4);
        // La première seconde est le départ voulu par la touche.
        let (lo, hi) = v[60..].iter().fold((f64::MAX, 0.0f64), |(a, b), v| (a.min(*v), b.max(*v)));
        println!("{fold:?} : x{:.1}", hi / lo);
        spans.push(hi / lo);
    }
    spans.sort_by(f64::total_cmp);
    assert!(spans[spans.len() / 2] < 3.0, "{spans:.1?}");
}

/// Vol 3D sans fond : le changement d'origine ne doit pas se voir, et l'on descend bien
/// plus bas que le 64 bits.
#[test]
fn vol_3d_sans_fond() {
    let mut bad = 0;
    for fold in Fold::ALL {
        let mut line = String::new();
        let mut deepest = 0.0f64;
        for seed in 0..4 {
            let trip = *TRIPS.iter().filter(|t| t.fold == fold).nth(seed).unwrap();
            let d = Dive::new(trip, &mut Rng::new(seed as u64 + 1)).unwrap();
            let at = offset(to64(d.anchor.center), to64(d.cam.pos), 1.0);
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
                        let d = to64(norm(add(c.fwd, add(mul(c.right, u), mul(c.up, v)))));
                        let mut t = 0.0;
                        for _ in 0..200 {
                            let e = b.distance(offset(at, d, t), unit);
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
    for fold in [Fold::Sponge, Fold::Crystal, Fold::Octa, Fold::Icosa, Fold::Flake, Fold::Hybrid] {
        let (mut wrong, mut total, mut worst, mut hops, mut most) = (0, 0, 0, 0, 0);
        for seed in 0..4u64 {
            let Some(trip) = TRIPS.iter().filter(|t| t.fold == fold).nth(seed as usize) else { continue };
            let d = Dive::new(*trip, &mut Rng::new(seed + 1)).unwrap();
            let at = offset(to64(d.anchor.center), to64(d.cam.pos), 1.0);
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
                let mut out = [[0.0f32; 4]; PARAMS];
                w.track(f.at, f.unit, f.clearance, f.tone, f.sight, &mut out);
                most = most.max(out[COUNTS][2] as u32);
                let mut bad = 0;
                for _ in 0..200 {
                    let v = [0, 1, 2].map(|_| f64::from(rng.unit() * 2.0 - 1.0));
                    let q = v.map(|x| x * 8.0 * f64::from(rng.unit()));
                    let r = dot64(q, q).sqrt();
                    if r > 8.0 {
                        continue;
                    }
                    let mut e = q;
                    for i in 0..out[COUNTS][2] as usize {
                        let w = to64([out[WALLS + i][0], out[WALLS + i][1], out[WALLS + i][2]]);
                        let l = dot64(w, w).sqrt();
                        let (l, jump) = if l > 2.0 { (l, 10.0 - l) } else { (1.0, 0.0) };
                        let d = dot64(e, w) / l + f64::from(out[WALLS + i][3]);
                        if d < 0.0 {
                            e = offset(e, w, if jump == 0.0 { -2.0 * d } else { -jump } / l);
                        }
                    }
                    let mut p = [0, 1, 2].map(|i| {
                        let m = out[MATRIX + i];
                        f64::from(m[3]) + dot64(to64([m[0], m[1], m[2]]), e)
                    });
                    let mut k = f64::from(out[COUNTS][0]);
                    let mut frame = [X, Y, Z];
                    for n in out[COUNTS][1] as usize..DEEP {
                        if dot64(p, p) > 400.0 || k * f.unit * r > 300.0 {
                            break;
                        }
                        k *= turn(&s, &mut p, &mut frame, n).0;
                    }
                    let a = (dot64(p, p).sqrt() - 1.0) / k / f.unit;
                    let b = distance(&s, w.inside(offset(f.at, q, f.unit)), f.unit * r) / f.unit;
                    bad += ((a - b).abs() > 0.03 * r) as u32;
                    total += 1;
                }
                if bad > 6 {
                    println!(
                        "  {fold:?} {seed} image {i} : faux {bad}, parois {}, tours {}, origine 1e{:.1}, échelle/dég {:.1}",
                        out[COUNTS][2],
                        out[COUNTS][1],
                        f.gone / std::f64::consts::LN_10,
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

/// Ni la carte ni les changements d'origine ne doivent oublier un repli, sinon la matière
/// paraît coupée : comparé à la forme de départ, sur des vols qui tournent et reculent.
#[test]
fn aucun_repli_oublie() {
    let jobs = Fold::ALL.map(|fold| (fold, std::thread::spawn(move || missed(fold))));
    let mut bad = false;
    for (fold, j) in jobs {
        let (views, moves, [card, origin]) = j.join().unwrap();
        println!("{fold:?} : {views} vues, {moves} changements, points faux : carte {card}, origine {origin}");
        bad |= moves == 0 || card > 50 || origin > 50;
    }
    assert!(!bad, "des replis manquent");
}
/// Vues contrôlées, changements d'origine, points faux (carte, origine).
fn missed(fold: Fold) -> (usize, u32, [usize; 2]) {
    let (mut frames, mut points) = (0, [0; 2]);
    let mut moves = 0;
    // Le 12 a montré des grottes déformées au loin.
    for seed in [0, 1, 2, 3, 4, 5, 12u64] {
        let Some(trip) = TRIPS.iter().filter(|t| t.fold == fold).nth(seed as usize) else { continue };
        let d = Dive::new(*trip, &mut Rng::new(seed + 1)).unwrap();
        let at = offset(to64(d.anchor.center), to64(d.cam.pos), 1.0);
        let mut f = Fly::new(Body::Fold(World::new(d.shape)), at, d.cam, f64::from(d.r));
        let mut rng = Rng::new(seed + 9);
        let mut hand = Hand { speed: 2.3, ..Default::default() };
        for i in 0..60 * 60 {
            if i % 50 == 0 {
                let mut r = || rng.below(3) as f32 - 1.0;
                hand.turn = [r(), r()];
                hand.go = [0.5 * r(), 0.5 * r(), if i / 600 % 3 == 2 { -1.0 } else { 1.0 }];
            }
            let gone = f.gone;
            f.update(1.0 / 60.0, &hand);
            moves += (f.gone != gone) as u32;
            // Le calcul d'origine garde ses chiffres jusque-là.
            let zoom = f.gone.exp();
            if i % 15 != 0 || f.unit / zoom < 1e-9 {
                continue;
            }
            frames += 1;
            let Body::Fold(w) = &f.body else { unreachable!() };
            let s = w.shape;
            let mut out = [[0.0f32; 4]; PARAMS];
            w.track(f.at, f.unit, f.clearance, f.tone, f.sight, &mut out);
            let mut wrong = [0; 2];
            for _ in 0..4000 {
                // Autant de points à chaque distance, jusqu'au bout du regard.
                let q = [0, 1, 2].map(|_| f64::from(rng.unit() * 2.0 - 1.0));
                let l = dot64(q, q).sqrt();
                if !(0.05..1.0).contains(&l) {
                    continue;
                }
                let r = 0.3 * (f.sight / 0.3).powf(f64::from(rng.unit()));
                let q = q.map(|v| v * r / l);
                let here = offset(f.at, q, f.unit);
                let curved = s.fold.inversive() || s.fold == Fold::Tree;
                let b = if curved { w.distance(here, f.unit * r) } else { distance(&s, w.inside(here), f.unit * r) }
                    / f.unit;
                let there = f.past.iter().rev().fold(here, |q, p| p.back.place(q));
                let c = distance(&s, there, f.unit * r / zoom) / f.unit * zoom;
                wrong[1] += (b.min(c) < 0.3 * r && (b - c).abs() > 0.03 * r) as usize;
                // Ces formes suivent un autre calcul sur la carte.
                if curved {
                    continue;
                }
                let mut e = q;
                for i in 0..out[COUNTS][2] as usize {
                    let w = to64([out[WALLS + i][0], out[WALLS + i][1], out[WALLS + i][2]]);
                    let l = dot64(w, w).sqrt();
                    let (l, jump) = if l > 2.0 { (l, 10.0 - l) } else { (1.0, 0.0) };
                    let d = dot64(e, w) / l + f64::from(out[WALLS + i][3]);
                    if d < 0.0 {
                        e = offset(e, w, if jump == 0.0 { -2.0 * d } else { -jump } / l);
                    }
                }
                let mut p = [0, 1, 2].map(|i| {
                    let m = out[MATRIX + i];
                    f64::from(m[3]) + dot64(to64([m[0], m[1], m[2]]), e)
                });
                let mut k = f64::from(out[COUNTS][0]);
                let mut frame = [X, Y, Z];
                for n in out[COUNTS][1] as usize..DEEP {
                    if dot64(p, p) > 400.0 || k * f.unit * r > 300.0 {
                        break;
                    }
                    k *= turn(&s, &mut p, &mut frame, n).0;
                }
                let a = (dot64(p, p).sqrt() - 1.0) / k / f.unit;
                wrong[0] += (a.min(b) < 0.3 * r && (a - b).abs() > 0.03 * r) as usize;
            }
            if wrong[0].max(wrong[1]) > 10 {
                println!(
                    "  {fold:?} vol {seed} image {i} : {wrong:?} portée {:.0} échelle {:.1e}",
                    f.sight,
                    f.unit / zoom
                );
            }
            points = [points[0] + wrong[0], points[1] + wrong[1]];
        }
    }
    (frames, moves, points)
}
