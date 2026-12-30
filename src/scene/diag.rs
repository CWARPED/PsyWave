//! Taux de réussite de la recherche, par fractale (outil de réglage).
use super::flight::*;
#[test]
#[ignore]
fn diag() {
    let mut rng = super::Rng::new(1);
    for which in 0..FORMULAS {
        let t = std::time::Instant::now();
        let found: Vec<Plan> = (0..8).filter_map(|i| search(&mut rng, i, which)).collect();
        println!("== formule {which} : {}/8 en {:.1} s", found.len(), t.elapsed().as_secs_f32());
        for p in found {
            let mean = |f: fn(&Level) -> f32| p.levels.iter().map(f).sum::<f32>() / p.levels.len() as f32;
            println!(
                "{:?} {:?} départ {:.4} riche {:.0} calcul {:.0} noir {:.2} aplat {:.2}",
                p.formula, p.center, p.start_radius, mean(|l| l.hi - l.lo), mean(|l| l.mean),
                mean(|l| l.inside), mean(|l| l.flat)
            );
        }
    }
}

/// Cherche des voyages 3D sans fin : espace libre et image bien remplie.
#[test]
#[ignore]
fn trips() {
    use super::infinite::*;
    use super::orbit::{add, mul};
    let seed: u64 = std::env::var("S").map_or(1, |s| s.parse().unwrap());
    let work: Vec<_> = (0..14u64)
        .map(|w| {
            std::thread::spawn(move || {
                let mut rng = super::Rng::new(seed * 100 + w);
                let mut good = vec![];
                let t0 = std::time::Instant::now();
                while t0.elapsed().as_secs() < 60 {
                    let mut u = |a: f32, b: f32| a + (b - a) * rng.unit();
                    let fold = if w % 2 == 0 { Fold::Sponge } else { Fold::Crystal };
                    let trip = Trip {
                        fold,
                        scale: if w % 2 == 0 { u(2.1, 3.0) } else { u(1.6, 2.1) },
                        offset: [u(0.5, 1.0), u(0.3, 1.0)],
                        axis: [u(-1.0, 1.0), u(-1.0, 1.0), u(-1.0, 1.0)],
                        angle: u(0.0, 0.6),
                        near: [u(-1.0, 1.0), u(-1.0, 1.0), u(-1.0, 1.0)],
                        cycle: u(2.0, 4.99) as u32,
                    };
                    let zoom = trip.scale.powi(trip.cycle as i32);
                    if !(3.0..25.0).contains(&zoom) {
                        continue;
                    }
                    // Le point fixe doit tenir quand la forme ondule, et être loin des plis.
                    let mut ok = true;
                    let mut near = trip.near;
                    for k in 0..12 {
                        let s = trip.shape([0.1, 0.4, 0.7], k as f32 * 30.0);
                        match s.anchor(near, trip.cycle) {
                            Some((p, _)) => {
                                for a in 0..6 {
                                    let mut o = [0.0; 3];
                                    o[a / 2] = if a % 2 == 0 { 0.07 } else { -0.07 };
                                    ok &= s.same_branch(p, add(p, mul(o, 1.0)), trip.cycle);
                                }
                                near = p;
                            }
                            None => ok = false,
                        }
                        if !ok {
                            break;
                        }
                    }
                    if !ok {
                        continue;
                    }
                    let trip = Trip { near, ..trip };
                    let Some(mut d) = Dive::new(trip, &mut super::Rng::new(5)) else { continue };
                    if d.clearance < 0.12 {
                        continue;
                    }
                    let mut deep = 0.0;
                    let (mut low, mut cover, mut least, mut n) = (f32::MAX, 0.0, 1.0f32, 0);
                    for i in 0..60 * 40 {
                        d.update(1.0 / 60.0, 0.4, 0.05);
                        low = low.min(d.clearance);
                        if low < 0.08 {
                            break;
                        }
                        if i % 60 == 0 {
                            let (c, z) = d.coverage();
                            deep += z;
                            cover += c;
                            least = least.min(c);
                            n += 1;
                            if i == 600 && cover / (n as f32) < 0.6 {
                                break;
                            }
                        }
                    }
                    if low < 0.08 || n < 40 || d.laps < 3 {
                        continue;
                    }
                    let cover = cover / n as f32;
                    let deep = deep / n as f32;
                    good.push((1.6 * deep - 2.0 * (0.92 - cover).max(0.0) - (0.6 - least).max(0.0) + low.min(0.25), cover, least, low, trip));
                }
                good
            })
        })
        .collect();
    let mut all: Vec<_> = work.into_iter().flat_map(|h| h.join().unwrap()).collect();
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    for fold in [Fold::Sponge, Fold::Crystal] {
        let v: Vec<_> = all.iter().filter(|g| g.4.fold == fold).collect();
        println!("== {fold:?} : {} trouvés", v.len());
        for g in v.iter().take(12) {
            println!("n{:.2} c{:.2}/{:.2} l{:.2} {:?},", g.0, g.1, g.2, g.3, g.4);
        }
    }
}
