//! Temps du processeur par image (`Director::update`), en vol libre puis en plongée.
use psywave::{
    analysis::Features,
    scene::{Director, Kind},
};
use std::time::Instant;
fn main() {
    for k in Kind::ALL {
        let mut line = format!("{:11}", format!("{k:?}"));
        for manual in [false, true] {
            let mut d = Director::starting(3, k);
            d.cycle.auto = false;
            d.update(1e-3, &Features::default());
            d.set_manual(manual);
            if manual {
                d.hand.speed = 2.3;
                (d.hand.go, d.hand.turn) = ([0.2, 0.0, 1.0], [0.1, 0.0]);
            }
            let mut ms = vec![];
            for _ in 0..1200 {
                let t = Instant::now();
                std::hint::black_box(d.update(1.0 / 60.0, &Features::default()));
                ms.push(t.elapsed().as_secs_f64() * 1e3);
            }
            ms.sort_by(f64::total_cmp);
            line += &format!(
                " | {} médiane {:.3} 99% {:.3} max {:.2} ms",
                if manual { "vol" } else { "plongée" },
                ms[600],
                ms[1188],
                ms[1199]
            );
        }
        println!("{line}");
    }
}
