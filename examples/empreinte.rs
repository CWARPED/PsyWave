//! Empreinte exacte de tout ce que la mise en scène envoie au rendu, sans carte graphique.
//! À comparer avant et après un remaniement du code : la moindre différence de calcul se voit.
//! empreinte [images par essai]
use psywave::analysis::Features;
use psywave::scene::{Director, Kind, View};

struct Print(u64);
impl Print {
    fn add(&mut self, v: f32) {
        self.0 = (self.0 ^ u64::from(v.to_bits())).wrapping_mul(0x0100_0000_01b3);
    }
    fn view(&mut self, v: &View) {
        for l in v.layers.iter().flatten() {
            l.params.iter().flatten().for_each(|x| self.add(*x));
            self.add(l.color_offset);
            self.add(l.serial as f32);
            if let Some(p) = &l.plan {
                self.add(p.orbit.len() as f32);
                self.add(p.orbit.last().map_or(0.0, |z| z[0] as f32));
            }
        }
        v.music.iter().chain(&v.ring).chain(&v.palette.glow).for_each(|x| self.add(*x));
        [v.mix, v.time, v.corners].into_iter().for_each(|x| self.add(x));
    }
}

/// Musique de synthèse : un kick toutes les 28 images, une basse qui ondule.
fn music(i: usize) -> Features {
    let since = (i % 28) as f32;
    Features {
        bass: 0.5 + 0.5 * (i as f32 * 0.05).sin(),
        kick: (-since / 5.0).exp(),
        kicks: (i / 28) as u32,
        kick_strength: 0.8,
        energy: 0.6,
        presence: 1.0,
        surges: (i / 700) as u32,
        ..Default::default()
    }
}

fn main() {
    let frames = std::env::args().nth(1).and_then(|v| v.parse().ok()).unwrap_or(900);
    for kind in Kind::ALL {
        for manual in [false, true] {
            let mut d = Director::starting(7, kind);
            d.cycle.auto = false;
            let mut print = Print(0xcbf2_9ce4_8422_2325);
            for i in 0..frames {
                if manual && i == 60 {
                    d.set_manual(true);
                }
                if d.manual() {
                    let turn = ((i / 90 % 3) as f32 - 1.0) * 0.5;
                    d.hand.go = [0.1, 0.0, 1.0];
                    d.hand.turn = [turn, -0.3 * turn];
                    d.hand.roll = if i % 200 < 30 { 0.5 } else { 0.0 };
                    d.hand.speed = 2.0;
                    d.hand.face = i % 400 == 399;
                } else {
                    d.pilot.steer = [if i % 300 < 60 { 0.7 } else { 0.0 }, 0.2];
                }
                print.view(&d.update(1.0 / 60.0, &music(i)));
            }
            println!("{kind:?} {} {:016x}", if manual { "vol" } else { "voyage" }, print.0);
        }
    }
    // Fondus, retours en arrière et changements automatiques, en 3D (aucune attente de calcul).
    let mut d = Director::starting(3, Kind::Sponge);
    (d.cycle.period, d.evolve) = (8.0, true);
    let mut print = Print(0xcbf2_9ce4_8422_2325);
    for i in 0..4 * frames {
        match i % 1500 {
            400 => d.dive_again(),
            900 => drop(d.dive_back()),
            1300 => d.set_manual(!d.manual()),
            _ => {}
        }
        print.view(&d.update(1.0 / 60.0, &music(i)));
    }
    println!("enchaînement {:016x}", print.0);
}
