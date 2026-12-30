//! L'analyse face à des sons dont on connaît la réponse.
use psywave::analysis::{Analyzer, Features, HOP_SECS};
const SR: f32 = 48_000.0;

fn tone(hz: f32, amp: f32, secs: f32) -> Vec<f32> {
    (0..(SR * secs) as usize)
        .map(|i| amp * (i as f32 / SR * hz * std::f32::consts::TAU).sin())
        .collect()
}
/// Coups de grosse caisse de synthèse (note grave qui s'éteint).
fn kicks(bpm: f32, amp: f32, secs: f32) -> Vec<f32> {
    let period = 60.0 / bpm;
    (0..(SR * secs) as usize)
        .map(|i| {
            let t = (i as f32 / SR) % period;
            amp * (-t * 18.0).exp() * (t * 60.0 * std::f32::consts::TAU).sin()
                + 0.3 * amp * (-t * 300.0).exp() * (t * 5000.0).sin()
        })
        .collect()
}
fn noise(amp: f32, secs: f32) -> Vec<f32> {
    let mut s = 12345u32;
    (0..(SR * secs) as usize)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            amp * (s as f32 / u32::MAX as f32 * 2.0 - 1.0)
        })
        .collect()
}
fn run(x: &[f32]) -> Vec<Features> {
    let mut a = Analyzer::new();
    let mut v = vec![];
    a.push(x, |f| v.push(*f));
    v
}

#[test]
fn chaque_bande_repond_a_sa_note() {
    let f = |hz| *run(&tone(hz, 0.3, 3.0)).last().unwrap();
    let (b, m, t) = (f(60.0), f(1000.0), f(8000.0));
    println!("grave {b:?}\nmedium {m:?}\naigu {t:?}");
    assert!(b.bass > 0.3 && b.mid < 0.1 && b.treble < 0.1);
    assert!(m.mid > 0.3 && m.bass < 0.1 && m.treble < 0.1);
    assert!(t.treble > 0.3 && t.bass < 0.1 && t.mid < 0.1);
}

#[test]
fn tempo_connu() {
    for bpm in [80.0, 90.0, 100.0, 120.0, 128.0, 140.0, 150.0, 174.0] {
        let f = *run(&kicks(bpm, 0.5, 15.0)).last().unwrap();
        println!("{bpm} -> {:.2} confiance {:.2}", f.bpm, f.tempo_conf);
        assert!((f.bpm / bpm - 1.0).abs() < 0.01, "{bpm} lu {}", f.bpm);
        assert!(f.tempo_conf > 0.5);
    }
}

#[test]
fn chaque_coup_donne_une_attaque_sans_retard() {
    let v = run(&kicks(120.0, 0.5, 12.0));
    let mut times = vec![];
    for w in v.windows(2) {
        if w[1].onsets != w[0].onsets {
            times.push(w[1].frame as f32 * HOP_SECS);
        }
    }
    let late: Vec<f32> = times.iter().map(|t| t - (t / 0.5).floor() * 0.5).collect();
    let max = late.iter().cloned().fold(0.0, f32::max);
    println!("{} attaques, retard max {:.1} ms", times.len(), max * 1e3);
    assert!((23..=25).contains(&times.len()));
    assert!(max < 0.025);
}

#[test]
fn phase_calee_sur_le_battement() {
    let v = run(&kicks(120.0, 0.5, 14.0));
    let mut worst = 0.0f32;
    for f in &v[v.len() - 400..] {
        let truth = (f.frame as f32 * HOP_SECS / 0.5).fract();
        let e = ((f.beat_phase - truth + 1.5).fract() - 0.5).abs();
        worst = worst.max(e);
    }
    println!("erreur de phase max {:.0} ms", worst * 500.0);
    assert!(worst < 0.08);
}

#[test]
fn volume_faible_ou_fort_meme_reaction() {
    let r = |amp| {
        let v = run(&kicks(120.0, amp, 12.0));
        let tail = &v[v.len() - 750..];
        (tail.iter().map(|f| f.bass).fold(0.0, f32::max), v.last().unwrap().onsets)
    };
    let (loud, quiet) = (r(0.9), r(0.003));
    println!("fort {loud:?} faible {quiet:?}");
    assert!((loud.0 - quiet.0).abs() < 0.1);
    assert_eq!(loud.1, quiet.1);
}

#[test]
fn baisse_brutale_du_volume_rattrapee() {
    let mut x = kicks(120.0, 0.8, 10.0);
    x.extend(kicks(120.0, 0.08, 20.0));
    let v = run(&x);
    let tail = &v[v.len() - 750..];
    let peak = tail.iter().map(|f| f.bass).fold(0.0, f32::max);
    println!("pic de graves après baisse de 20 dB : {peak:.2}");
    assert!(peak > 0.6);
}

#[test]
fn silence_et_bruit_ne_declenchent_rien() {
    let f = *run(&vec![0.0; 480_000]).last().unwrap();
    assert_eq!((f.onsets, f.surges, f.bpm), (0, 0, 0.0));
    assert!(f.bass + f.mid + f.treble + f.accent + f.presence < 1e-3);
    let v = run(&noise(0.2, 12.0));
    let extra = v.last().unwrap().onsets - v[400].onsets;
    println!("fausses attaques sur bruit constant : {extra} ; confiance {:.2}", v.last().unwrap().tempo_conf);
    assert!(extra <= 3 && v.last().unwrap().surges == 0);
    let v = run(&tone(440.0, 0.3, 12.0));
    let extra = v.last().unwrap().onsets - v[400].onsets;
    assert_eq!(extra, 0);
}

#[test]
fn passage_fort_detecte_une_fois() {
    let mut x = kicks(124.0, 0.1, 25.0);
    x.extend(kicks(124.0, 0.6, 15.0));
    let v = run(&x);
    let at: Vec<f32> = v
        .windows(2)
        .filter(|w| w[0].surges != w[1].surges)
        .map(|w| w[1].frame as f32 * HOP_SECS)
        .collect();
    println!("passages forts à {at:?}");
    assert_eq!(at.len(), 1);
    assert!((25.0..27.0).contains(&at[0]));
}

/// Charleston et caisse claire seules : aucun kick. Avec les kicks : tous retrouvés.
#[test]
fn seuls_les_graves_declenchent_un_kick() {
    let n = noise(0.6, 16.0);
    let hats: Vec<f32> = n
        .iter()
        .enumerate()
        .map(|(i, x)| {
            let t = i as f32 / SR;
            // Bruit aigu (différence d'échantillons) toutes les 125 ms, caisse claire à 1 kHz.
            let hat = (x - n[i.saturating_sub(1)]) * (-(t % 0.125) * 60.0).exp();
            let snare = (-(t % 1.0) * 20.0).exp() * (t * 1000.0 * std::f32::consts::TAU).sin();
            0.5 * hat + 0.4 * snare
        })
        .collect();
    let v = run(&hats);
    let ghosts = v.last().unwrap().kicks - v[200].kicks;
    let both: Vec<f32> = hats.iter().zip(kicks(120.0, 0.6, 16.0)).map(|(a, b)| a + b).collect();
    let v = run(&both);
    let mut late = 0.0f32;
    for w in v.windows(2).filter(|w| w[0].kicks != w[1].kicks) {
        late = late.max(w[1].frame as f32 * HOP_SECS % 0.5);
    }
    let found = v.last().unwrap().kicks;
    println!("kicks fantômes {ghosts} ; trouvés {found}/32 ; retard max {:.0} ms", late * 1e3);
    assert_eq!(ghosts, 0);
    assert!((30..=33).contains(&found) && late < 0.04);
}

/// Bruit de pièce : surtout grave et irrégulier, comme une ventilation.
fn room(amp: f32, secs: f32) -> Vec<f32> {
    let mut low = 0.0f32;
    noise(1.0, secs)
        .into_iter()
        .map(|x| {
            low += (x - low) * 0.012;
            amp * (low * 11.0 + 0.15 * x)
        })
        .collect()
}
fn run_mic(x: &[f32]) -> Vec<Features> {
    let mut a = Analyzer::resume(&Features::default(), true);
    let mut v = vec![];
    a.push(x, |f| v.push(*f));
    v
}

#[test]
fn micro_ignore_la_piece_mais_entend_la_musique() {
    for amp in [0.0005, 0.003] {
        let quiet = room(amp, 50.0);
        let v = run_mic(&quiet);
        let calm = &v[40..]; // dès les premiers instants
        let on = calm.iter().filter(|f| f.presence > 0.3).count() as f32 / calm.len() as f32;
        let ghosts = calm.last().unwrap().kicks - calm[0].kicks;
        // Musique jouée dans la pièce à partir de 20 s, puis arrêtée à 40 s.
        let k = kicks(120.0, amp * 25.0, 20.0);
        let mix: Vec<f32> = quiet
            .iter()
            .enumerate()
            .map(|(i, q)| q + i.checked_sub(960_000).and_then(|i| k.get(i)).unwrap_or(&0.0))
            .collect();
        let v = run_mic(&mix);
        let at = |s: f32| v[(s / HOP_SECS) as usize];
        let found = at(39.9).kicks - at(20.0).kicks;
        println!(
            "pièce {amp} : actif {:.0} %, kicks fantômes {ghosts} ; musique : {found}/40 kicks, {:.1} BPM, présence après arrêt {:.2}",
            on * 100.0, at(39.0).bpm, at(48.0).presence
        );
        assert!(on < 0.02 && ghosts <= 1);
        assert!((37..=42).contains(&found) && (at(39.0).bpm - 120.0).abs() < 1.5);
        assert!(at(38.0).presence > 0.9 && at(48.0).presence < 0.05);
    }
}

#[test]
fn changer_de_source_ne_simule_ni_kick_ni_passage_fort() {
    let before = Features { onsets: 41, kicks: 27, surges: 3, ..Default::default() };
    let f = Analyzer::resume(&before, true).features();
    assert_eq!((f.onsets, f.kicks, f.surges), (41, 27, 3));
}
