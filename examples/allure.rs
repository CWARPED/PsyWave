//! Régularité de la vitesse en vol libre, sans carte graphique.
//! allure [vitesse] [Forme] : approche d'un bord, passage le long, éloignement.
use psywave::analysis::Features;
use psywave::scene::{Director, Kind, free::Fly, free::Hand};

const DT: f32 = 1.0 / 60.0;

/// Mesures d'une famille de trajets.
#[derive(Default)]
struct Tally {
    /// Variation de la vitesse réelle en une seconde, et ampleur sur tout le trajet.
    change: Vec<f64>,
    span: Vec<f64>,
    /// Vitesse rapportée à l'échelle de ce qu'on voit.
    felt: Vec<f64>,
    /// Échelle de la vue sur distance à la matière : doit rester sous quelques centaines.
    ratio: Vec<f64>,
}

fn fly(mut f: Fly, go: [f32; 3], speed: f32, secs: usize, t: &mut Tally) {
    let mut speeds = vec![];
    for i in 0..secs * 60 {
        let (at, gone) = (f.at, f.gone);
        f.update(DT, &Hand { go, speed, ..Default::default() });
        t.ratio.push(f.unit / f.clearance);
        // La première seconde est le départ voulu par la touche.
        if f.gone != gone || i < 60 {
            continue;
        }
        let v = (0..3).map(|i| (f.at[i] - at[i]).powi(2)).sum::<f64>().sqrt() * 60.0;
        t.felt.push(v / f.unit);
        speeds.push(v.max(1e-300).ln() - gone);
    }
    t.change.extend(speeds.windows(61).map(|w| (w[60] - w[0]).abs().exp()));
    speeds.sort_by(f64::total_cmp);
    if let (Some(a), Some(b)) = (speeds.first(), speeds.last()) {
        t.span.push((b - a).exp());
    }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let speed = a.first().and_then(|v| v.parse().ok()).unwrap_or(1.0);
    let mut all: [Tally; 3] = Default::default();
    // Plongée de 20 s, puis temps pour en ressortir.
    let (mut depth, mut exit) = (vec![], vec![]);
    for kind in Kind::ALL.into_iter().filter(|k| k.solid()) {
        if a.get(1).is_some_and(|k| *k != format!("{kind:?}")) {
            continue;
        }
        for seed in 1..9 {
            let mut d = Director::starting(seed, kind);
            d.cycle.auto = false;
            d.update(DT, &Features::default());
            d.set_manual(true);
            d.update(DT, &Features::default());
            let mut f = d.fly().unwrap().clone();
            let mut g = f.clone();
            let size = |f: &Fly| f.unit.ln() - f.gone;
            let top = size(&g);
            let go = |g: &mut Fly, z: f32| g.update(DT, &Hand { go: [0.0, 0.0, z], speed, ..Default::default() });
            (0..1200).for_each(|_| go(&mut g, 1.0));
            depth.push((top - size(&g)) / std::f64::consts::LN_10);
            let mut n = 0;
            while size(&g) < top - 0.7 && n < 7200 {
                go(&mut g, -1.0);
                n += 1;
            }
            exit.push(f64::from(n) / 60.0);
            // Départs pris le long d'une approche lente : de loin jusqu'à tout près.
            for _ in 0..4 {
                for _ in 0..90 {
                    f.update(DT, &Hand { go: [0.0, 0.0, 1.0], speed: 1.0, ..Default::default() });
                }
                let mut from = f.clone();
                from.rest();
                fly(from.clone(), [0.0, 0.0, 1.0], speed, 4, &mut all[0]);
                fly(from.clone(), [1.0, 0.0, 0.0], speed, 4, &mut all[1]);
                fly(from.clone(), [0.0, 1.0, 0.0], speed, 4, &mut all[1]);
                fly(from, [0.0, 0.0, -1.0], speed, 4, &mut all[2]);
            }
        }
    }
    for (name, t) in ["approche", "le long", "éloignement"].into_iter().zip(&mut all) {
        let at = |v: &mut Vec<f64>, p: f64| {
            v.sort_by(f64::total_cmp);
            v[(p * (v.len() - 1) as f64) as usize]
        };
        println!(
            "  {name:12} en 1 s x{:.2} (9/10 sous x{:.2}), sur 3 s x{:.1} (x{:.1}), à l'écran {:.2} (9/10 au-dessus de {:.3}), rapport max {:.0}",
            at(&mut t.change, 0.5),
            at(&mut t.change, 0.9),
            at(&mut t.span, 0.5),
            at(&mut t.span, 0.9),
            at(&mut t.felt, 0.5),
            at(&mut t.felt, 0.1),
            at(&mut t.ratio, 1.0),
        );
    }
    for v in [&mut depth, &mut exit] {
        v.sort_by(f64::total_cmp);
    }
    let n = depth.len();
    println!(
        "  plongée de 20 s : {:.1} zéros ; remontée {:.0} s (9/10 sous {:.0} s)",
        depth[n / 2],
        exit[n / 2],
        exit[n * 9 / 10]
    );
}
