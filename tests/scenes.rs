//! Trajets 2D et caméras 3D, contrôlés sans carte graphique.
use psywave::analysis::Features;
use psywave::scene::folds::{Fold, Trip};
use psywave::scene::free::Hand;
use psywave::scene::infinite::Dive;
use psywave::scene::orbit::{self, Orbiter, Pilot, Shape};
use psywave::scene::slots::{MAP_MOVE, MAP_REF};
use psywave::scene::trips::TRIPS;
use psywave::scene::{Director, Kind, Rng, STEER_TIME, Spring, flight};
use psywave::settings::MAX_SPEED;

#[test]
fn chaque_formule_trouve_des_destinations() {
    let mut rng = Rng::new(7);
    for which in 0..flight::FORMULAS {
        let t = std::time::Instant::now();
        let found: Vec<_> = (0..6).filter_map(|i| flight::search(&mut rng, i, which)).collect();
        println!("formule {which} : {}/6, {:.2} s chacune", found.len(), t.elapsed().as_secs_f32() / 6.0);
        assert!(found.len() >= 3);
    }
}

/// Pilote brutal : change de direction au hasard, à la vitesse la plus haute.
/// `None` : personne ne pilote.
struct Shaky(Option<(Rng, [Spring; 2], [f32; 2])>);
impl Shaky {
    fn new(on: bool, seed: u64) -> Self {
        Shaky(on.then(|| (Rng::new(seed), [Spring::at(0.0); 2], [0.0; 2])))
    }
    fn step(&mut self, i: usize) -> Pilot {
        let Some((rng, s, want)) = &mut self.0 else { return Pilot::default() };
        // Parfois la même direction tenue dix secondes.
        if i % 600 < 300 && i.is_multiple_of(40) || i % 600 == 300 {
            *want = [0; 2].map(|_| rng.below(3) as f32 - 1.0);
        }
        s.iter_mut().zip(*want).for_each(|(s, w)| s.step(w, 1.0 / 60.0, STEER_TIME));
        Pilot { steer: s.map(|s| s.x), speed: MAX_SPEED }
    }
}

/// Musique inventée et brutale : graves et déformation changent deux fois par seconde.
fn rough(minutes: usize, mut each: impl FnMut(usize, f32, f32)) {
    let mut rng = Rng::new(3);
    let (mut sd, mut sf) = (Spring::at(0.5), Spring::at(0.0));
    let (mut drive, mut deform) = (0.5, 0.0);
    for i in 0..60 * 60 * minutes {
        if i % 30 == 0 {
            drive = rng.unit() * 1.25;
            deform = rng.unit() * 2.0 - 1.0;
        }
        sd.step(drive, 1.0 / 60.0, 0.6);
        sf.step(deform, 1.0 / 60.0, 1.4);
        each(i, sd.x, sf.x);
    }
}
fn angle(a: orbit::V3, b: orbit::V3) -> f32 {
    orbit::dot(a, b).clamp(-1.0, 1.0).acos().to_degrees() * 60.0
}

#[test]
fn survol_jamais_dans_la_matiere_ni_saccade() {
    for shape in [Shape::Bulb, Shape::Box, Shape::Julia] {
        for piloted in [false, true] {
            let (mut low, mut turn, mut jolt) = (f32::MAX, 0.0f32, 0.0f32);
            for s in 0..4 {
                let mut hand = Shaky::new(piloted, s + 1);
                let mut b = Orbiter::new(shape, s as f32 / 4.0);
                let mut prev = b.cam;
                let mut last: Option<orbit::V3> = None;
                rough(10, |i, drive, deform| {
                    b.update(1.0 / 60.0, drive, deform, &hand.step(i));
                    low = low.min(shape.distance(b.cam.pos, b.power, b.twist, 9));
                    turn = turn.max(angle(prev.fwd, b.cam.fwd));
                    let v = orbit::mul(orbit::add(b.cam.pos, orbit::mul(prev.pos, -1.0)), 60.0);
                    if let Some(p) = last {
                        let a = orbit::add(v, orbit::mul(p, -1.0));
                        jolt = jolt.max(orbit::dot(a, a).sqrt());
                    }
                    last = Some(v);
                    prev = b.cam;
                });
            }
            println!(
                "{shape:?} piloté {piloted} : distance mini {low:.3} ; rotation max {turn:.0}°/s ; à-coup max {jolt:.3}"
            );
            assert!(low > 0.034);
            assert!(if piloted { turn < 95.0 && jolt < 0.9 } else { turn < 60.0 && jolt < 0.25 });
        }
    }
}

/// Chaque plongée, seule puis pilotée brutalement (MINUTES pour un contrôle long) : jamais dans la matière, jamais
/// de rotation brusque, image remplie, et échange de caméra invisible.
#[test]
fn zooms_sans_fin() {
    let jobs: Vec<_> = TRIPS.iter().enumerate().map(|(n, &t)| std::thread::spawn(move || check(n, t))).collect();
    let bad: Vec<_> = jobs.into_iter().filter_map(|j| j.join().unwrap()).collect();
    bad.iter().for_each(|b| println!("{b}"));
    println!("{} plongées, {} refusées", TRIPS.len(), bad.len());
    assert!(bad.is_empty());
}
fn check(n: usize, trip: Trip) -> Option<String> {
    let (mut low, mut turn, mut laps) = (f32::MAX, [0.0f32; 2], u32::MAX);
    let (mut cover, mut views) = (0.0, 0);
    // [images ordinaires, images d'échange] : rayons vus, rayons qui sautent
    let mut count = [[0u32; 2]; 2];
    let minutes = std::env::var("MINUTES").map_or(2, |m| m.parse().unwrap());
    for s in 0..4 {
        let mut hand = Shaky::new(s >= 2, s);
        let mut d = Dive::new(trip, &mut Rng::new(s + 1))?;
        rough(minutes, |i, drive, deform| {
            let old = d.laps;
            let close = d.r < d.far / d.zoom() * 1.03;
            let before = (close || i % 120 == 0).then(|| probe(&d, &d.cam));
            d.update(1.0 / 60.0, 0.13 + 0.4 * drive, 0.05 + 0.05 * deform, &hand.step(i));
            if let Some(before) = before {
                let c = &mut count[(d.laps != old) as usize];
                for (a, b) in before.iter().zip(&probe(&d, &d.prev)) {
                    // Au-delà de 4 unités, la brume couvre presque tout.
                    if a.min(*b) < 4.0 {
                        c[0] += 1;
                        c[1] += ((a / b).ln().abs() > 0.1) as u32;
                    }
                }
            }
            low = low.min(d.clearance);
            let t = &mut turn[(s >= 2) as usize];
            *t = t.max(angle(d.prev.fwd, d.cam.fwd));
            if i % 600 == 0 {
                cover += d.coverage().0;
                views += 1;
            }
        });
        laps = laps.min(d.laps);
    }
    let cover = cover / views as f32;
    let jump = count.map(|c| 100.0 * c[1] as f32 / c[0].max(1) as f32);
    let fill = if trip.fold == Fold::Tree { 0.3 } else { 0.6 };
    let ok = low > 0.05
        && turn[0] < 70.0
        && turn[1] < 95.0
        && laps as usize >= 2 * minutes
        && cover > fill
        && jump[1] < jump[0] + 2.0;
    (!ok).then(|| {
        format!(
            "REFUS {n} {:?} : dégagement {low:.2}, rotation {turn:.0?}°/s, {laps} échanges, remplie {:.0} %, sauts {:.1} % contre {:.1} %",
            trip.fold, cover * 100.0, jump[1], jump[0]
        )
    })
}

/// Profondeurs vues par `c`. Après un échange, `prev` est la même vue qu'avant.
fn probe(d: &Dive, c: &orbit::Camera) -> Vec<f32> {
    use orbit::{add, mul, norm};
    let mut v = vec![];
    let unit = orbit::dot(c.pos, c.pos).sqrt();
    for j in -1..=1 {
        for i in -2..=2 {
            let ray = norm(add(c.fwd, add(mul(c.right, i as f32 * 0.4), mul(c.up, j as f32 * 0.4))));
            let mut t = 0.0;
            for _ in 0..120 {
                let p = add(c.pos, mul(ray, t * unit));
                let e = d.shape.distance(&d.anchor, p, unit) / unit;
                t += e;
                if e < 0.002 * t || t > 5.0 {
                    break;
                }
            }
            v.push(t);
        }
    }
    v
}

#[test]
fn on_reste_dans_le_mode_choisi() {
    let f = Features::default();
    for first in [Kind::Mandelbrot, Kind::Crystal] {
        let mut d = Director::starting(5, first);
        let mut kinds = vec![first];
        let mut run = |d: &mut Director, secs: usize| {
            for _ in 0..30 * secs {
                d.update(1.0 / 30.0, &f);
                if d.kind() != *kinds.last().unwrap() {
                    kinds.push(d.kind());
                }
                std::thread::sleep(std::time::Duration::from_micros(500));
            }
            std::mem::replace(&mut kinds, vec![d.kind()])
        };
        let seen = run(&mut d, 900);
        println!("{seen:?}");
        assert!(seen.len() >= 5 && seen.iter().all(|k| k.solid() == first.solid()));
        d.set_mode(!d.solid());
        let seen = run(&mut d, 300);
        println!("après Tab : {seen:?}");
        assert!(seen.len() >= 2 && seen[1..].iter().all(|k| k.solid() != first.solid()));
    }
}

/// Aigus, médiums et attaques sans graves : l'image doit rester celle du silence.
#[test]
fn seuls_kick_et_basse_agissent() {
    let run = |f: &dyn Fn(u32) -> Features| {
        let mut d = Director::starting(5, Kind::Bulb);
        let mut peak = 0.0f32;
        let mut last = None;
        for i in 0..600 {
            let v = d.update(1.0 / 60.0, &f(i));
            peak = v.music.iter().fold(peak, |a, b| a.max(b.abs()));
            last = v.layers[0].as_ref().map(|l| l.params);
        }
        (peak, last.unwrap())
    };
    let calm = run(&|_| Features::default());
    let hats = run(&|i| Features {
        treble: 1.0,
        mid: 1.0,
        volume: 1.0,
        accent: 1.0,
        onsets: i / 8,
        onset_strength: 1.0,
        ..Default::default()
    });
    let kick = run(&|i| Features {
        bass: 0.8,
        kick: (i % 30 < 6) as u8 as f32,
        kicks: i / 30,
        kick_strength: 1.0,
        presence: 1.0,
        ..Default::default()
    });
    println!("réaction maximale : aigus {:.2}, kick {:.2}", hats.0, kick.0);
    assert_eq!(hats, calm);
    assert!(kick.0 > 0.6);
}

#[test]
fn le_defilement_des_couleurs_obeit_a_son_reglage() {
    for (kind, manual) in [(Kind::Sponge, true), (Kind::Sponge, false), (Kind::Mandelbrot, false)] {
        let mut d = Director::starting(5, kind);
        d.cycle.auto = false;
        d.update(1e-3, &Features::default());
        d.set_manual(manual);
        let mut moved = |drift: bool| {
            d.drift = drift;
            let mut at =
                || d.update(1.0 / 60.0, &Features::default()).layers.iter().flatten().next().unwrap().color_offset;
            let from = at();
            (0..600).for_each(|_| {
                at();
            });
            (at() - from).rem_euclid(1.0)
        };
        assert_eq!(moved(false), 0.0);
        let on = moved(true);
        assert!((0.08..0.3).contains(&on), "{kind:?} {manual} {on}");
    }
}

#[test]
fn la_palette_avance_seulement_si_on_le_demande() {
    let mut d = Director::starting(5, Kind::Bulb);
    let mut names = |evolve: bool| {
        d.evolve = evolve;
        let (mut seen, mut jump, mut prev) = (vec![d.palette_name()], 0.0f32, None);
        for _ in 0..30 * 300 {
            let p = d.update(1.0 / 30.0, &Features::default()).palette.stops;
            if let Some(q) = prev.replace(p) {
                let q: [[f32; 3]; 6] = q;
                for (a, b) in p.iter().flatten().zip(q.iter().flatten()) {
                    jump = jump.max((a - b).abs());
                }
            }
            if d.palette_name() != *seen.last().unwrap() {
                seen.push(d.palette_name());
            }
        }
        (seen, jump)
    };
    assert_eq!(names(false).0.len(), 1);
    let (seen, jump) = names(true);
    println!("{seen:?}, plus grand pas de couleur {jump:.4}");
    assert!(seen.len() >= 6 && jump < 0.01);
}

/// Avance de `secs` secondes ; renvoie les fractales vues et la durée de chacune.
fn watch(d: &mut Director, secs: usize, surge_every: usize) -> Vec<(Kind, f32)> {
    let mut seen = vec![(d.kind(), 0.0)];
    let mut f = Features::default();
    for i in 0..30 * secs {
        if surge_every > 0 && i % (30 * surge_every) == 0 {
            f.surges += 1;
        }
        d.update(1.0 / 30.0, &f);
        if d.kind() != seen.last().unwrap().0 {
            seen.push((d.kind(), 0.0));
        }
        seen.last_mut().unwrap().1 += 1.0 / 30.0;
        std::thread::sleep(std::time::Duration::from_micros(60));
    }
    seen
}

#[test]
fn le_cycle_suit_les_choix() {
    let mut d = Director::starting(5, Kind::Tree);
    d.cycle.set_all(true, false);
    for k in [Kind::Tree, Kind::Bubbles, Kind::Flake] {
        d.cycle.enabled[k as usize] = true;
    }
    d.cycle.period = 20.0;
    d.cycle.surges = false;
    let seen = watch(&mut d, 200, 3);
    println!("toutes les 20 s : {seen:?}");
    assert!(seen.iter().all(|(k, _)| [Kind::Tree, Kind::Bubbles, Kind::Flake].contains(k)));
    assert!(seen[1..seen.len() - 1].iter().all(|(_, t)| (19.0..22.5).contains(t)));
    // Passages forts : plus tôt, mais jamais avant la moitié du temps.
    d.cycle.surges = true;
    let seen = watch(&mut d, 200, 3);
    println!("avec passages forts : {seen:?}");
    assert!(seen[2..seen.len() - 1].iter().all(|(_, t)| (9.5..16.0).contains(t)));
    // Désactivé : on ne bouge plus, sauf demande.
    d.cycle.auto = false;
    watch(&mut d, 8, 0);
    assert_eq!(watch(&mut d, 900, 3).len(), 1);
    d.show(Kind::Vaults);
    assert_eq!(watch(&mut d, 8, 0).last().unwrap().0, Kind::Vaults);
    assert_eq!(d.remaining(), None);
}

#[test]
fn une_seule_fractale_2d_repart_ailleurs_sans_changer() {
    let mut d = Director::starting(5, Kind::Julia);
    d.cycle.set_all(false, false);
    d.cycle.enabled[Kind::Julia as usize] = true;
    let mut restarts = 0;
    let mut last = d.radius().unwrap();
    // La recherche se fait en temps réel : machine chargée, on lui laisse plus de temps.
    for _ in 0..30 * 3600 {
        if restarts >= 2 {
            break;
        }
        d.update(1.0 / 30.0, &Features::default());
        assert_eq!(d.kind(), Kind::Julia);
        let r = d.radius().unwrap();
        restarts += (r > last * 100.0) as u32;
        last = r;
        std::thread::sleep(std::time::Duration::from_micros(500));
    }
    assert!(restarts >= 2, "{restarts}");
    d.next_kind();
}

#[test]
fn plongee_suivante_garde_la_fractale() {
    for kind in Kind::ALL {
        let mut d = Director::starting(5, kind);
        d.cycle.auto = false;
        let mut serial = 0;
        for tour in 0..6 {
            d.dive_again();
            let mut seen = 0;
            // Une destination 2D peut demander quelques secondes de calcul.
            for _ in 0..40_000 {
                let v = d.update(1.0 / 60.0, &Features::default());
                assert_eq!(d.kind(), kind);
                seen = v.layers.iter().flatten().map(|l| l.serial).max().unwrap();
                if seen > serial && v.layers.iter().flatten().count() == 1 {
                    break;
                }
                if !kind.solid() {
                    std::thread::sleep(std::time::Duration::from_micros(500));
                }
            }
            assert!(seen > serial, "{kind:?} : rien de nouveau au tour {tour}");
            serial = seen;
        }
    }
}

/// Tous les trajets passent avant qu'un seul revienne, et « précédente » les rejoue à rebours.
#[test]
fn les_plongees_ne_se_repetent_pas_et_se_rejouent() {
    let still = Features::default();
    // Assez pour finir le fondu.
    let settle = |d: &mut Director| {
        for _ in 0..300 {
            d.update(1.0 / 60.0, &still);
        }
        let v = d.update(1.0 / 60.0, &still);
        let l = v.layers.iter().flatten().next().unwrap();
        // Échelle et cycle : la signature d'un trajet.
        (l.params[9][0], l.params[9][1])
    };
    let mut d = Director::starting(5, Kind::Crystal);
    d.cycle.auto = false;
    d.pilot.speed = 0.0;
    let count = TRIPS.iter().filter(|t| t.fold == Fold::Crystal).count();
    assert!(!d.dive_back());
    let mut seen = vec![settle(&mut d)];
    for _ in 1..count {
        d.dive_again();
        let now = settle(&mut d);
        assert!(!seen.contains(&now), "trajet déjà vu");
        seen.push(now);
    }
    d.dive_again();
    let last = *seen.last().unwrap();
    assert_ne!(settle(&mut d), last);
    for old in seen.iter().rev().take(5) {
        assert!(d.dive_back());
        assert_eq!(settle(&mut d), *old);
    }
}

/// Vol libre brutal dans chaque volume : jamais dans la matière, jamais bloqué, ni valeur folle.
#[test]
fn vol_libre_hors_de_la_matiere() {
    let jobs: Vec<_> = Kind::ALL
        .into_iter()
        .filter(|k| k.solid())
        .map(|kind| {
            std::thread::spawn(move || {
                let mut line = String::new();
                for seed in 1..4 {
                    let mut d = Director::starting(seed, kind);
                    let f = Features::default();
                    d.update(1.0 / 60.0, &f);
                    d.set_manual(true);
                    d.hand.speed = 2.5;
                    let mut rng = Rng::new(seed);
                    let (mut low, mut deep) = (f32::MAX, f64::MAX);
                    for i in 0..60 * 120 {
                        if i % 45 == 0 {
                            let mut r = || rng.below(3) as f32 - 1.0;
                            d.hand.go = [r(), r(), if r() < 0.0 { -1.0 } else { 1.0 }];
                            (d.hand.turn, d.hand.roll) = ([r(), r()], r());
                        }
                        d.hand.drag = [0.02 * (rng.unit() - 0.5), 0.0];
                        let v = d.update(1.0 / 60.0, &f);
                        let p = &v.layers.iter().flatten().next().unwrap().params;
                        assert!(p.iter().flatten().all(|v| v.is_finite()), "{kind:?}");
                        let c = d.clearance().unwrap();
                        low = low.min(c / d.radius().unwrap() as f32);
                        deep = deep.min(d.radius().unwrap());
                        assert!(c > 0.0, "{kind:?} : dans la matière");
                    }
                    // Jamais coincé : une des six directions mène toujours ailleurs.
                    let room = f64::from(d.clearance().unwrap());
                    let mut best = 0.0f64;
                    for k in 0..6 {
                        let from = d.eye().unwrap().0;
                        d.hand = Hand { speed: 2.5, ..Default::default() };
                        d.hand.go[k / 2] = if k % 2 == 0 { 1.0 } else { -1.0 };
                        for _ in 0..90 {
                            d.update(1.0 / 60.0, &f);
                        }
                        let to = d.eye().unwrap().0;
                        best = best.max((0..3).map(|i| (to[i] - from[i]).powi(2)).sum::<f64>().sqrt() / room);
                    }
                    assert!(best > 0.5, "{kind:?} : coincé ({best:.2})");
                    // Et l'on retrouve toujours la forme.
                    d.hand = Hand { face: true, ..Default::default() };
                    for _ in 0..240 {
                        d.update(1.0 / 60.0, &f);
                    }
                    assert!(!d.eye().unwrap().1, "{kind:?} : forme hors de vue");
                    line += &format!(" | dégagement mini {low:.3}, échelle mini {deep:.1e}");
                    assert!(d.remaining().is_none());
                }
                println!("{kind:?}{line}");
            })
        })
        .collect();
    jobs.into_iter().for_each(|j| j.join().unwrap());
}

/// En 2D : zoom, déplacement et rotation sans saut de l'image, même en changeant de référence.
#[test]
fn carte_libre_sans_saut() {
    for kind in [Kind::Mandelbrot, Kind::Julia, Kind::Ship, Kind::Tricorn] {
        let mut d = Director::starting(3, kind);
        let f = Features::default();
        d.update(1.0 / 60.0, &f);
        d.set_manual(true);
        let (mut rng, mut jump, mut worst) = (Rng::new(2), 0.0f32, 0.0f32);
        let mut deep = f64::MAX;
        for i in 0..60 * 90 {
            if i % 60 == 0 {
                let mut r = || rng.below(3) as f32 - 1.0;
                (d.hand.go, d.hand.roll) = ([r(), 0.0, if i < 3000 { 1.0 } else { r() }], r());
            }
            let t = std::time::Instant::now();
            let v = d.update(1.0 / 60.0, &f);
            worst = worst.max(t.elapsed().as_secs_f32() * 1e3);
            let p = &v.layers.iter().flatten().next().unwrap().params;
            assert!(p.iter().flatten().all(|v| v.is_finite()));
            // Déplacement du centre de l'image depuis la précédente.
            let (k, s, o) = (p[MAP_MOVE], p[MAP_REF], [p[MAP_MOVE][2], p[MAP_MOVE][3]]);
            let c = [s[2] * k[0] - s[3] * k[1] - o[0], s[2] * k[1] + s[3] * k[0] - o[1]];
            jump = jump.max(c[0].hypot(c[1]));
            deep = deep.min(d.radius().unwrap());
        }
        // Zoom à l'aveugle dans le vide : R ramène au détail.
        d.hand = Hand { go: [0.4, 0.0, 1.0], speed: 1.0, ..Default::default() };
        for _ in 0..60 * 60 {
            d.update(1.0 / 60.0, &f);
        }
        d.hand = Hand { face: true, speed: 1.0, ..Default::default() };
        for _ in 0..60 * 15 {
            d.update(1.0 / 60.0, &f);
        }
        assert!(!d.eye().unwrap().1, "{kind:?} : toujours vide");
        println!("{kind:?} : pas maximal {jump:.3}, rayon mini {deep:.1e}, image la plus longue {worst:.1} ms");
        assert!(jump < 0.06 && deep < 1e-12);
    }
}
