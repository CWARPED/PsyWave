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
                p.formula,
                p.center,
                p.start_radius,
                mean(|l| l.hi - l.lo),
                mean(|l| l.mean),
                mean(|l| l.inside),
                mean(|l| l.flat)
            );
        }
    }
}

/// Cherche des voyages 3D sans fin : espace libre et image bien remplie.
#[test]
#[ignore]
fn trips() {
    use super::folds::*;
    use super::infinite::Dive;
    let seed: u64 = std::env::var("S").map_or(1, |s| s.parse().unwrap());
    let secs: u64 = std::env::var("SECS").map_or(20, |s| s.parse().unwrap());
    let keep: usize = std::env::var("KEEP").map_or(12, |s| s.parse().unwrap());
    let only = std::env::var("FOLD").ok();
    for fold in Fold::ALL {
        if only.as_ref().is_some_and(|o| *o != format!("{fold:?}")) {
            continue;
        }
        let work: Vec<_> = (0..24u64)
            .map(|w| {
                std::thread::spawn(move || {
                    let mut rng = super::Rng::new(seed * 100 + w);
                    let mut good = vec![];
                    let mut why = [0u32; 6];
                    let t0 = std::time::Instant::now();
                    while t0.elapsed().as_secs() < secs {
                        match attempt(fold, &mut rng) {
                            Ok(g) => good.push(g),
                            Err(k) => why[k] += 1,
                        }
                    }
                    (good, why)
                })
            })
            .collect();
        let mut all: Vec<([f32; 4], Trip)> = vec![];
        let mut why = [0u32; 6];
        for h in work {
            let (g, w) = h.join().unwrap();
            all.extend(g);
            why.iter_mut().zip(w).for_each(|(a, b)| *a += b);
        }
        all.sort_by(|a, b| b.0[0].total_cmp(&a.0[0]));
        println!("== {fold:?} : {} trouvés ; refus zoom/point/marge/départ/parcours/vide {why:?}", all.len());
        // Variété : pas deux voyages aux réglages voisins.
        // Les plongées déjà retenues comptent aussi.
        let mut kept: Vec<Trip> = super::trips::TRIPS.iter().filter(|t| t.fold == fold).copied().collect();
        let before = kept.len();
        for (g, t) in all {
            let far = |o: &Trip| {
                let d = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum::<f32>();
                d(o.offset, t.offset) + d(o.near, t.near) + (o.scale - t.scale).abs() > 0.35
            };
            if kept.iter().all(far) {
                kept.push(t);
                println!("n{:.2} c{:.2}/{:.2} l{:.2} {t:?},", g[0], g[1], g[2], g[3]);
                if kept.len() - before == keep {
                    break;
                }
            }
        }
    }

    fn attempt(fold: Fold, rng: &mut super::Rng) -> Result<([f32; 4], Trip), usize> {
        let mut u = |a: f32, b: f32| a + (b - a) * rng.unit();
        let mut trip = Trip {
            fold,
            scale: u(2.0, 2.8),
            offset: [1.0, u(0.4, 1.0), u(0.3, 1.0)],
            axis: [u(-1.0, 1.0), u(-1.0, 1.0), u(-1.0, 1.0)],
            angle: u(0.0, 0.6),
            near: [u(-1.0, 1.0), u(-1.0, 1.0), u(-1.0, 1.0)],
            cycle: u(2.0, 4.99) as u32,
        };
        // Matière minimale à l'image : un arbre laisse voir le ciel.
        let mut fill = 0.6;
        match fold {
            Fold::Crystal => trip.scale = u(1.6, 2.1),
            Fold::Octa => {
                trip.scale = u(1.7, 2.3);
                trip.offset = [1.0, u(0.0, 0.6), u(0.0, 0.35)];
            }
            Fold::Icosa => {
                trip.scale = u(1.9, 2.7);
                trip.offset = [0.526 + u(-0.12, 0.12), u(0.0, 0.2), 0.851 + u(-0.1, 0.1)];
                trip.angle = u(0.0, 0.35);
            }
            Fold::Dodeca => {
                trip.scale = u(1.9, 2.7);
                trip.offset = [u(0.0, 0.2), 0.357 + u(-0.12, 0.12), 0.934 + u(-0.1, 0.1)];
                trip.angle = u(0.0, 0.35);
            }
            Fold::Flake => {
                trip.scale = u(1.9, 2.8);
                trip.offset = [1.0, u(0.0, 0.5), u(0.0, 0.7)];
                trip.angle = u(0.0, 0.4);
            }
            Fold::Tree => {
                trip.scale = u(1.35, 1.8);
                trip.offset = [u(0.10, 0.22), 0.0, 0.0];
                trip.axis = [u(0.0, 1.57), 0.0, 0.0];
                trip.angle = u(0.4, 1.0);
                trip.near = [u(-1.5, 1.5), u(0.5, 2.6), u(-1.5, 1.5)];
                trip.cycle = u(3.0, 6.99) as u32;
                fill = 0.3;
            }
            Fold::Hybrid => {
                trip.scale = u(1.8, 2.5);
                trip.cycle = 2 + 2 * u(0.0, 1.99) as u32;
            }
            Fold::Bubbles => {
                trip.scale = u(1.0, 1.9);
                trip.offset = [u(0.55, 1.0), 0.0, 0.0];
                trip.cycle = u(2.0, 6.99) as u32;
            }
            Fold::Vaults => {
                trip.scale = u(0.95, 1.25);
                trip.offset = [u(0.75, 1.05), u(0.75, 1.05), u(0.75, 1.15)];
                trip.near = [u(-1.6, 1.6), u(-1.6, 1.6), u(-1.6, 1.6)];
                trip.cycle = u(2.0, 6.99) as u32;
            }
            _ => {}
        }
        // Le point fixe doit tenir quand la forme ondule, et être loin des plis.
        for k in 0..12 {
            let s = trip.shape([0.1, 0.4, 0.7], k as f32 * 30.0);
            let a = s.anchor(trip.near, trip.cycle).ok_or(1usize)?;
            if !(3.0..60.0).contains(&a.zoom) {
                return Err(0);
            }
            if !s.roomy(&a, if fold == Fold::Tree { 0.04 } else { 0.07 }) {
                return Err(2);
            }
            trip.near = a.center;
        }
        let mut d = Dive::new(trip, &mut super::Rng::new(5)).ok_or(3usize)?;
        if d.clearance < 0.12 {
            return Err(3);
        }
        let (mut low, mut cover, mut least, mut deep, mut n) = (f32::MAX, 0.0, 1.0f32, 0.0, 0);
        for i in 0..60 * 30 {
            d.update(1.0 / 60.0, 0.5, 0.05, &Default::default());
            low = low.min(d.clearance);
            if low < 0.08 {
                return Err(4);
            }
            if i % 60 == 0 {
                let (c, z) = d.coverage();
                deep += z;
                cover += c;
                least = least.min(c);
                n += 1;
                if i == 480 && cover / (n as f32) < fill {
                    return Err(5);
                }
            }
        }
        let (cover, deep) = (cover / n as f32, deep / n as f32);
        // Bulles : on veut beaucoup de petites billes, donc un relief très découpé.
        let bumps = if fold == Fold::Bubbles { d.ruggedness() } else { 0.0 };
        let score =
            3.0 * bumps + 1.6 * deep - 2.0 * (fill + 0.32 - cover).max(0.0) - (fill - least).max(0.0) + low.min(0.25);
        Ok(([score, cover, least, low], trip))
    }
}
