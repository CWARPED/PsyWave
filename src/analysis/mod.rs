//! Analyse musicale : échantillons mono en entrée, mesures lissées en sortie.
//! Aucune dépendance à la source ni au rendu : testable avec des sons de synthèse.
mod tempo;
use crate::audio::SAMPLE_RATE;
use realfft::{RealFftPlanner, RealToComplex, num_complex::Complex32};
use std::sync::Arc;
use tempo::Tempo;

const FFT: usize = 2048;
/// Une analyse toutes les 5,3 ms.
pub const HOP: usize = 256;
pub const HOP_SECS: f32 = HOP as f32 / SAMPLE_RATE as f32;
const FLUX_BANDS: usize = 24;

/// Photographie des mesures, lue par le rendu à chaque image.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Features {
    /// Niveaux 0..1, volume compensé, montée rapide et descente lente.
    pub bass: f32,
    pub mid: f32,
    pub treble: f32,
    pub volume: f32,
    /// Accent 0..1 qui retombe après chaque attaque.
    pub accent: f32,
    /// Compteur et force de la dernière attaque.
    pub onsets: u32,
    pub onset_strength: f32,
    /// Coups de grosse caisse : enveloppe 0..1, compteur et force du dernier.
    /// Seules les fréquences sous 150 Hz comptent.
    pub kick: f32,
    pub kicks: u32,
    pub kick_strength: f32,
    /// Battements par minute, 0 si inconnu.
    pub bpm: f32,
    /// Confiance dans le tempo, 0..1.
    pub tempo_conf: f32,
    /// Position dans le battement, 0..1.
    pub beat_phase: f32,
    /// Énergie récente comparée au reste du morceau : 0 calme, 0.5 normal, 1 fort.
    pub energy: f32,
    /// Compteur de passages forts (montée nette et durable).
    pub surges: u32,
    /// 0 = silence, 1 = musique présente.
    pub presence: f32,
    /// Niveau brut reçu, sans correction de volume (1 = maximum).
    pub level: f32,
    /// Numéro du bloc analysé.
    pub frame: u64,
}
impl Features {
    /// Plus aucun son reçu : tout s'éteint. Les compteurs restent, sinon un faux kick partirait.
    pub fn silenced(self) -> Self {
        Self { onsets: self.onsets, kicks: self.kicks, surges: self.surges, ..Default::default() }
    }
}

fn follow(v: &mut f32, target: f32, up: f32, down: f32) {
    let tau = if target > *v { up } else { down };
    *v += (target - *v) * (1.0 - (-HOP_SECS / tau).exp());
}

/// Gain automatique d'une bande : ramène le niveau entre son plancher et son pic récents.
struct AutoLevel {
    peak: f32,
    floor: f32,
}
impl AutoLevel {
    fn new() -> Self {
        Self { peak: 0.0, floor: 0.0 }
    }
    fn norm(&mut self, x: f32) -> f32 {
        if self.peak == 0.0 {
            self.peak = x;
        }
        follow(&mut self.peak, x, 0.03, 9.0);
        follow(&mut self.floor, x, 6.0, 0.25);
        // Le plancher ne compte qu'en partie : une note tenue reste visible.
        let lo = self.floor * 0.6;
        ((x - lo) / (self.peak - lo).max(1e-9)).clamp(0.0, 1.0)
    }
}

/// Micro : un bruit de fond est toujours là. On apprend son niveau, et seul ce qui le
/// dépasse nettement compte ; sinon le gain automatique en ferait de la musique.
#[derive(Default)]
struct NoiseGate {
    envelope: f32,
    noise: f32,
    age: f32,
    open: f32,
}
impl NoiseGate {
    fn hears(&mut self, rms: f32) -> bool {
        if rms < 1e-6 {
            self.open -= HOP_SECS;
            return self.open > 0.0; // micro coupé ou pas encore démarré
        }
        // Le tampon d'analyse se remplit encore : ce niveau-là serait trop bas.
        if self.age < 0.15 {
            (self.envelope, self.noise) = (rms, rms);
        }
        self.age += HOP_SECS;
        follow(&mut self.envelope, rms, 0.04, 0.15);
        // Descend vite au creux du son, remonte lentement : c'est le fond de la pièce.
        let rise = 40.0 * (self.age / 8.0).clamp(0.03, 1.0);
        follow(&mut self.noise, self.envelope, rise, 0.25);
        // Au-delà de -40 dB, c'est forcément du son voulu.
        let threshold = (self.noise * 2.5).clamp(1e-4, 0.01);
        self.open = if self.envelope > threshold { 1.5 } else { self.open - HOP_SECS };
        self.open > 0.0
    }
}

pub struct Analyzer {
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    ring: Vec<f32>,
    pos: usize,
    pending: usize,
    scratch: Vec<f32>,
    fft_scratch: Vec<Complex32>,
    spectrum: Vec<Complex32>,
    edges: [usize; FLUX_BANDS + 1],
    prev: [f32; FLUX_BANDS],
    levels: [AutoLevel; 4],
    loud: f32,
    flux_mean: f32,
    flux_dev: f32,
    flux_prev: [f32; 2],
    since_onset: f32,
    low_prev: f32,
    low_flux: [f32; 2],
    low_mean: f32,
    low_dev: f32,
    since_kick: f32,
    short: f32,
    long: f32,
    since_surge: f32,
    heard: f32,
    surge_hold: f32,
    surge_armed: bool,
    silent_for: f32,
    gate: Option<NoiseGate>,
    tempo: Tempo,
    out: Features,
}

impl Default for Analyzer {
    fn default() -> Self {
        Self::new()
    }
}

impl Analyzer {
    pub fn new() -> Self {
        let fft = RealFftPlanner::new().plan_fft_forward(FFT);
        // Fenêtre asymétrique : elle privilégie le son le plus récent, donc moins
        // de retard qu'une fenêtre de Hann centrée de même longueur.
        let rise = FFT * 3 / 4;
        let window: Vec<f32> = (0..FFT)
            .map(|i| {
                let p = if i < rise {
                    0.5 * i as f32 / rise as f32
                } else {
                    0.5 + 0.5 * (i - rise) as f32 / (FFT - rise) as f32
                };
                (std::f32::consts::PI * p).sin().powi(2)
            })
            .collect();
        let mut edges = [0; FLUX_BANDS + 1];
        for (i, e) in edges.iter_mut().enumerate() {
            let f = 30.0 * (15000.0f32 / 30.0).powf(i as f32 / FLUX_BANDS as f32);
            *e = bin(f);
        }
        for i in 1..=FLUX_BANDS {
            edges[i] = edges[i].max(edges[i - 1] + 1);
        }
        Self {
            spectrum: fft.make_output_vec(),
            fft_scratch: fft.make_scratch_vec(),
            fft,
            window,
            ring: vec![0.0; FFT],
            pos: 0,
            pending: 0,
            scratch: vec![0.0; FFT],
            edges,
            prev: [0.0; FLUX_BANDS],
            levels: std::array::from_fn(|_| AutoLevel::new()),
            loud: 0.0,
            flux_mean: 0.0,
            flux_dev: 0.0,
            flux_prev: [0.0; 2],
            since_onset: 1.0,
            low_prev: 0.0,
            low_flux: [0.0; 2],
            low_mean: 0.0,
            low_dev: 0.0,
            since_kick: 1.0,
            short: 0.0,
            long: 0.0,
            since_surge: 0.0,
            heard: 0.0,
            surge_hold: 0.0,
            surge_armed: true,
            silent_for: 10.0,
            gate: None,
            tempo: Tempo::new(),
            out: Features { energy: 0.5, ..Default::default() },
        }
    }

    /// Nouvelle écoute après un changement de source. Les compteurs se poursuivent :
    /// repartir de zéro passerait pour un kick ou un passage fort.
    pub fn resume(before: &Features, mic: bool) -> Self {
        let mut a = Self::new();
        a.gate = mic.then(NoiseGate::default);
        (a.out.onsets, a.out.kicks, a.out.surges) = (before.onsets, before.kicks, before.surges);
        a
    }

    pub fn features(&self) -> Features {
        self.out
    }

    /// Ajoute des échantillons ; `each` est appelé après chaque bloc analysé.
    pub fn push(&mut self, samples: &[f32], mut each: impl FnMut(&Features)) {
        for &s in samples {
            self.ring[self.pos] = s;
            self.pos = (self.pos + 1) % FFT;
            self.pending += 1;
            if self.pending == HOP {
                self.pending = 0;
                self.step();
                each(&self.out);
            }
        }
    }

    fn step(&mut self) {
        let (a, b) = self.ring.split_at(self.pos);
        for (d, (s, w)) in self.scratch.iter_mut().zip(b.iter().chain(a).zip(&self.window)) {
            *d = s * w;
        }
        let recent = &self.scratch[FFT - 1024..];
        let rms = (recent.iter().map(|x| x * x).sum::<f32>() / 1024.0).sqrt();
        self.fft
            .process_with_scratch(&mut self.scratch, &mut self.spectrum, &mut self.fft_scratch)
            .expect("tailles FFT fixes");
        let norm = 4.0 / FFT as f32;
        let power = |lo: usize, hi: usize| -> f32 {
            self.spectrum[lo..hi].iter().map(|c| c.norm_sqr()).sum::<f32>() * norm * norm
        };
        let bands = [
            power(bin(25.0), bin(160.0)).sqrt(),
            power(bin(250.0), bin(3000.0)).sqrt(),
            power(bin(4500.0), bin(16000.0)).sqrt(),
        ];
        let mut mags = [0.0; FLUX_BANDS];
        for (i, m) in mags.iter_mut().enumerate() {
            *m = power(self.edges[i], self.edges[i + 1]).sqrt();
        }

        // Volume de référence : suit les pics, redescend lentement.
        if self.silent_for > 3.0 {
            self.heard = 0.0;
            self.loud = rms; // reprise après un silence : on repart du niveau présent
        }
        follow(&mut self.loud, rms, 0.05, 6.0);
        let active = match &mut self.gate {
            Some(g) => g.hears(rms),
            None => rms > 3e-5, // environ -90 dB : en dessous, silence
        };
        self.out.level = rms;
        self.silent_for = if active { 0.0 } else { self.silent_for + HOP_SECS };
        let o = &mut self.out;
        follow(&mut o.presence, active as u8 as f32, 0.15, 0.8);

        // Une bande très en dessous du volume global ne doit pas être amplifiée à fond.
        let gate = |x: f32, share: f32| {
            let r = x / (self.loud * share).max(1e-7);
            r * r / (1.0 + r * r)
        };
        let raw = [
            self.levels[0].norm(bands[0]) * gate(bands[0], 0.06),
            self.levels[1].norm(bands[1]) * gate(bands[1], 0.08),
            self.levels[2].norm(bands[2]) * gate(bands[2], 0.01),
            self.levels[3].norm(rms),
        ];
        let on = active as u8 as f32;
        follow(&mut o.bass, raw[0] * on, 0.012, 0.16);
        follow(&mut o.mid, raw[1] * on, 0.03, 0.25);
        follow(&mut o.treble, raw[2] * on, 0.012, 0.13);
        follow(&mut o.volume, raw[3] * on, 0.04, 0.35);

        // Attaques : hausse du spectre (en échelle logarithmique) par rapport au bloc d'avant.
        let reference = (self.loud * 0.02).max(1e-6);
        let mut flux = 0.0;
        for i in 0..FLUX_BANDS {
            let m = (1.0 + mags[i] / reference).ln();
            flux += (m - self.prev[i]).max(0.0);
            // La référence descend doucement : pas de fausse attaque sur un son qui vibre.
            self.prev[i] = m.max(self.prev[i] - 6.0 * HOP_SECS);
        }
        flux /= FLUX_BANDS as f32;
        if !active {
            flux = 0.0;
        }
        let smooth = (flux + self.flux_prev[0] + self.flux_prev[1]) / 3.0;
        self.flux_prev = [flux, self.flux_prev[0]];
        let threshold = self.flux_mean + 2.8 * self.flux_dev + 0.025;
        self.since_onset += HOP_SECS;
        let hit = smooth > threshold && self.since_onset > 0.09;
        follow(&mut self.flux_dev, (smooth - self.flux_mean).abs(), 0.9, 0.9);
        follow(&mut self.flux_mean, smooth, 0.9, 0.9);
        if hit {
            self.since_onset = 0.0;
            o.onsets = o.onsets.wrapping_add(1);
            o.onset_strength = ((smooth - threshold) / (threshold + 0.05) * 0.5 + 0.4).min(1.0);
        }
        // L'accent monte en deux ou trois blocs (jamais d'un coup) puis retombe.
        let target = if self.since_onset < 0.025 { o.onset_strength } else { 0.0 };
        follow(&mut o.accent, target, 0.008, 0.18);

        // Grosse caisse : même principe, sur les graves seuls. Une basse tenue ne
        // compte pas, une basse qui frappe compte.
        let m = (1.0 + bands[0] / (self.loud * 0.15).max(1e-6)).ln();
        let rise = if active { (m - self.low_prev).max(0.0) } else { 0.0 };
        self.low_prev = m.max(self.low_prev - 9.0 * HOP_SECS);
        let low = rise + self.low_flux[0] + self.low_flux[1];
        self.low_flux = [rise, self.low_flux[0]];
        let limit = self.low_mean + 1.8 * self.low_dev + 0.22;
        self.since_kick += HOP_SECS;
        // Un claquement sec déborde un peu dans les graves : ils doivent peser vraiment.
        let heavy = bands[0] > 0.5 * bands[1];
        let kick = low > limit && heavy && self.since_kick > 0.15;
        follow(&mut self.low_dev, (low - self.low_mean).abs(), 1.2, 1.2);
        follow(&mut self.low_mean, low, 1.2, 1.2);
        if kick {
            self.since_kick = 0.0;
            o.kicks = o.kicks.wrapping_add(1);
            o.kick_strength = (0.55 + 0.5 * (low - limit)).min(1.0);
        }
        let target = if self.since_kick < 0.025 { o.kick_strength } else { 0.0 };
        follow(&mut o.kick, target, 0.008, 0.20);

        // Passages forts : moyenne sur 1 s comparée aux 14 dernières secondes.
        let punch = rms + 2.0 * bands[0];
        if self.long == 0.0 {
            self.long = punch;
            self.short = punch;
        }
        follow(&mut self.short, punch, 0.8, 0.8);
        if active {
            // Au début du morceau, la moyenne longue s'établit vite.
            self.heard += HOP_SECS;
            let k = (self.heard / 14.0).clamp(0.05, 1.0);
            follow(&mut self.long, punch, 14.0 * k, 9.0 * k);
        }
        let ratio = if self.long > 1e-7 { self.short / self.long } else { 1.0 };
        follow(&mut o.energy, (0.5 + 0.9 * ratio.max(0.05).ln()).clamp(0.0, 1.0), 0.3, 0.6);
        self.since_surge += HOP_SECS;
        self.surge_hold = if ratio > 1.4 && active { self.surge_hold + HOP_SECS } else { 0.0 };
        // Il faut être redescendu avant qu'un nouveau passage fort compte.
        self.surge_armed |= ratio < 1.1;
        if self.surge_hold > 0.35 && self.since_surge > 18.0 && self.surge_armed {
            self.surge_armed = false;
            self.since_surge = 0.0;
            o.surges = o.surges.wrapping_add(1);
        }

        self.tempo.push(flux);
        o.bpm = self.tempo.bpm;
        o.tempo_conf = self.tempo.confidence;
        o.beat_phase = self.tempo.phase;
        o.frame += 1;
    }
}

fn bin(hz: f32) -> usize {
    (hz * FFT as f32 / SAMPLE_RATE as f32).round() as usize
}
