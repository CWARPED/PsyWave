//! Vols brutaux en grand nombre : combien finissent coincés ? coince [vols par forme]
use psywave::analysis::Features;
use psywave::scene::{Director, Kind, Rng, free::Fly, free::Hand};

const DT: f32 = 1.0 / 60.0;

/// Déplacement possible en 1,5 s dans la meilleure des six directions, en dégagements.
fn room(f: &Fly) -> f64 {
    let mut best = 0.0f64;
    for k in 0..6 {
        let mut g = f.clone();
        let mut go = [0.0; 3];
        go[k / 2] = if k % 2 == 0 { 1.0 } else { -1.0 };
        for _ in 0..90 {
            g.update(DT, &Hand { go, speed: 2.5, ..Default::default() });
            if g.gone != f.gone {
                return f64::MAX; // assez bougé pour changer d'origine
            }
        }
        let net = (0..3).map(|i| (g.at[i] - f.at[i]).powi(2)).sum::<f64>().sqrt();
        best = best.max(net / f.clearance);
    }
    best
}

fn main() {
    let count = std::env::args().nth(1).and_then(|v| v.parse().ok()).unwrap_or(40u64);
    let jobs: Vec<_> = (Kind::ALL.into_iter().filter(|k| k.solid()))
        .map(|kind| {
            std::thread::spawn(move || {
                let (mut stuck, mut tests, mut last) = (0, 0, 0);
                for seed in 1..=count {
                    let mut d = Director::starting(seed, kind);
                    d.cycle.auto = false;
                    d.update(DT, &Features::default());
                    d.set_manual(true);
                    let mut rng = Rng::new(seed);
                    for i in 0..60 * 120 {
                        if i % 45 == 0 {
                            let mut r = || rng.below(3) as f32 - 1.0;
                            d.hand.go = [r(), r(), if r() < 0.0 { -1.0 } else { 1.0 }];
                            (d.hand.turn, d.hand.roll) = ([r(), r()], r());
                        }
                        d.hand.speed = 2.5;
                        d.hand.drag = [0.02 * (rng.unit() - 0.5), 0.0];
                        d.update(DT, &Features::default());
                        if i % 240 == 239 {
                            let Some(f) = d.fly() else { continue };
                            let free = room(f);
                            let bad = free < 0.5;
                            if bad {
                                println!(
                                    "  {kind:?} {seed} image {i} : {free:.2}, échelle/dégagement {:.0}, échelle {:.1e}",
                                    f.unit / f.clearance,
                                    f.unit
                                );
                            }
                            (tests, stuck) = (tests + 1, stuck + bad as u32);
                            last += (bad && i > 60 * 119) as u32;
                        }
                    }
                }
                (kind, stuck, tests, last)
            })
        })
        .collect();
    let (mut all, mut ends) = (0, 0);
    for j in jobs {
        let (kind, stuck, tests, last) = j.join().unwrap();
        println!("{kind:?} : {stuck} arrêts coincés sur {tests}, dont {last} en fin de vol");
        (all, ends) = (all + stuck, ends + last);
    }
    println!("ensemble : {all}, dont {ends} en fin de vol");
}
