//! Trajets 2D et caméra 3D, contrôlés sans carte graphique.
use psywave::analysis::Features;
use psywave::scene::{Director, Kind, Rng, Spring, bulb, flight};

#[test]
fn destinations_belles_et_rapides_a_trouver() {
    let mut rng = Rng::new(7);
    let t = std::time::Instant::now();
    for id in 0..12 {
        let t1 = std::time::Instant::now();
        let p = flight::search(&mut rng, id);
        let worst = p.levels.iter().map(|l| l.inside).fold(0.0, f32::max);
        let busy = p.levels.iter().map(|l| l.busy).fold(0.0, f32::max);
        let cost: Vec<i32> = p.levels.iter().step_by(6).map(|l| l.mean as i32).collect();
        let skip: Vec<usize> = (0..8)
            .map(|k| p.skip(0.5 * 10f64.powf(-(k as f64) * 1.8), 2.3).n)
            .collect();
        let lo: Vec<i32> = p.levels.iter().step_by(6).map(|l| l.lo as i32).collect();
        println!(
            "{:?} {:.2}s orbite {} noir max {:.0}% fouillis max {:.0}%\n   itér. {cost:?}\n   lo {lo:?} saut {skip:?}",
            p.center, t1.elapsed().as_secs_f32(), p.orbit.len(), worst * 100.0, busy * 100.0
        );
        assert!(p.levels.len() > 32);
    }
    println!("moyenne {:.2}s", t.elapsed().as_secs_f32() / 12.0);
}

/// Musique inventée et brutale, 60 min de vol simulé.
#[test]
fn camera_jamais_dans_la_matiere_ni_saccadee() {
    let mut rng = Rng::new(3);
    let (mut low, mut max_turn, mut max_step) = (f32::MAX, 0.0f32, 0.0f32);
    for s in 0..6 {
        let mut b = bulb::Bulb::new(s as f32 / 6.0);
        let dt = 1.0 / 60.0;
        let (mut drive, mut deform) = (0.5, 0.0);
        // Même lissage que dans `Director`.
        let (mut sd, mut sf) = (Spring::at(0.5), Spring::at(0.0));
        let mut prev = b.cam;
        let mut v_prev: Option<[f32; 3]> = None;
        for i in 0..60 * 600 {
            if i % 30 == 0 {
                drive = rng.unit() * 1.2;
                deform = rng.unit() * 2.0 - 1.0;
            }
            sd.step(drive, dt, 0.7);
            sf.step(deform, dt, 0.9);
            b.update(dt, sd.x, sf.x);
            let d = bulb::distance(b.cam.pos, b.power, b.twist, 9);
            low = low.min(d);
            max_turn = max_turn.max(bulb::dot(prev.fwd, b.cam.fwd).clamp(-1.0, 1.0).acos() / dt);
            let v = bulb::mul(bulb::add(b.cam.pos, bulb::mul(prev.pos, -1.0)), 1.0 / dt);
            if let Some(p) = v_prev {
                let a = bulb::add(v, bulb::mul(p, -1.0));
                max_step = max_step.max(bulb::dot(a, a).sqrt());
            }
            v_prev = Some(v);
            prev = b.cam;
        }
    }
    println!("distance mini {low:.3} ; rotation max {:.0}°/s ; saut de vitesse max {max_step:.3}", max_turn.to_degrees());
    assert!(low > 0.034);
    assert!(max_turn.to_degrees() < 60.0);
    assert!(max_step < 0.25);
}

#[test]
fn les_scenes_s_enchainent_sans_musique() {
    let mut d = Director::new(5);
    let f = Features::default();
    let (mut kinds, mut last) = (vec![d.kind()], d.kind());
    let mut r = d.radius().unwrap();
    for _ in 0..30 * 420 {
        d.update(1.0 / 30.0, &f);
        if let (Kind::Mandelbrot, Some(x)) = (d.kind(), d.radius()) {
            if last == Kind::Mandelbrot {
                assert!(x <= r, "le zoom recule");
            }
            r = x;
        }
        if d.kind() != last {
            last = d.kind();
            kinds.push(last);
        }
        std::thread::sleep(std::time::Duration::from_micros(20));
    }
    println!("{kinds:?}");
    assert!(kinds.len() >= 3);
}
