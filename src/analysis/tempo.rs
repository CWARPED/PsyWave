//! Tempo : le rythme des attaques est comparé à lui-même décalé dans le temps
//! (autocorrélation). Le décalage qui se superpose le mieux donne le battement.
use super::HOP_SECS;

const LEN: usize = 1500; // 8 secondes
const EVERY: usize = 47; // réévaluation 4 fois par seconde
const MIN_BPM: f32 = 70.0;
const MAX_BPM: f32 = 180.0;

pub struct Tempo {
    hist: Vec<f32>,
    pos: usize,
    filled: usize,
    count: usize,
    line: Vec<f32>,
    candidate: f32,
    votes: u32,
    pub bpm: f32,
    pub confidence: f32,
    pub phase: f32,
}

impl Tempo {
    pub fn new() -> Self {
        Self {
            hist: vec![0.0; LEN],
            pos: 0,
            filled: 0,
            count: 0,
            line: vec![0.0; LEN],
            candidate: 0.0,
            votes: 0,
            bpm: 0.0,
            confidence: 0.0,
            phase: 0.0,
        }
    }

    pub fn push(&mut self, flux: f32) {
        self.hist[self.pos] = flux;
        self.pos = (self.pos + 1) % LEN;
        self.filled = (self.filled + 1).min(LEN);
        self.count += 1;
        if self.bpm > 0.0 {
            self.phase = (self.phase + HOP_SECS * self.bpm / 60.0).fract();
        }
        if self.count.is_multiple_of(EVERY) && self.filled >= LEN / 2 {
            self.estimate();
        }
    }

    fn estimate(&mut self) {
        let n = self.filled;
        let start = (self.pos + LEN - n) % LEN;
        // Lissage court : les battements réels ne tombent pas pile sur un bloc.
        let at =
            |i: isize| -> f32 { if i < 0 || i >= n as isize { 0.0 } else { self.hist[(start + i as usize) % LEN] } };
        let mut line = std::mem::take(&mut self.line);
        line.clear();
        line.extend(
            (0..n as isize).map(|i| 0.4 * at(i) + 0.2 * (at(i - 1) + at(i + 1)) + 0.1 * (at(i - 2) + at(i + 2))),
        );
        let mean = line.iter().sum::<f32>() / n as f32;
        line.iter_mut().for_each(|x| *x -= mean);
        let energy = line.iter().map(|x| x * x).sum::<f32>() / n as f32;
        if energy < 1e-7 {
            self.confidence *= 0.7;
            if self.confidence < 0.05 {
                self.bpm = 0.0;
                self.votes = 0;
            }
            self.line = line;
            return;
        }
        let ac = |lag: f32| -> f32 {
            let (l, f) = (lag as usize, lag.fract());
            if l + 1 >= n {
                return 0.0;
            }
            let m = n - l - 1;
            let s: f32 = (0..m).map(|i| line[i] * (line[i + l] * (1.0 - f) + line[i + l + 1] * f)).sum();
            s / m as f32 / energy
        };
        let to_lag = |bpm: f32| 60.0 / bpm / HOP_SECS;
        let (mut best, mut best_score, mut best_raw) = (0.0, f32::MIN, 0.0);
        let mut bpm = MIN_BPM;
        while bpm <= MAX_BPM {
            let lag = to_lag(bpm);
            let one = ac(lag);
            // Les multiples confirment le battement et affinent la précision.
            let raw = (one + 0.8 * ac(2.0 * lag) + 0.6 * ac(4.0 * lag)) / 2.4;
            // Préférence douce pour les tempos courants, et pour rester stable.
            let mut w = (-0.5 * ((bpm / 125.0).log2() / 0.75).powi(2)).exp();
            if self.bpm > 0.0 && (bpm / self.bpm - 1.0).abs() < 0.03 {
                w *= 1.12;
            }
            let score = raw.max(0.0) * w;
            if score > best_score {
                (best, best_score, best_raw) = (bpm, score, raw);
            }
            bpm *= 1.002;
        }
        // Si la moitié du décalage se superpose aussi bien, le vrai battement est deux
        // fois plus rapide (drum and bass à 174 plutôt que 87).
        let double = best * 2.0;
        if double <= MAX_BPM && ac(to_lag(double)) > 0.85 * ac(to_lag(best)) {
            best = double;
        }
        self.confidence += 0.3 * (best_raw.clamp(0.0, 1.0) - self.confidence);
        if self.bpm == 0.0 || (best / self.bpm - 1.0).abs() < 0.03 {
            self.bpm = if self.bpm == 0.0 { best } else { self.bpm + 0.25 * (best - self.bpm) };
            self.votes = 0;
        } else {
            // Un changement de tempo doit se confirmer pendant une seconde et demie.
            let same = (best / self.candidate.max(1.0) - 1.0).abs() < 0.03;
            self.votes = if same { self.votes + 1 } else { 1 };
            self.candidate = best;
            if self.votes >= 6 {
                self.bpm = best;
                self.votes = 0;
            }
        }

        // Phase : on replie les dernières secondes sur un battement et on cherche le pic.
        let lag = to_lag(self.bpm);
        const BINS: usize = 32;
        let mut fold = [0.0f32; BINS];
        for i in 0..n {
            let age = (n - 1 - i) as f32;
            let p = (1.0 - (age / lag).fract()).fract();
            fold[(p * BINS as f32) as usize % BINS] += line[i].max(0.0) * (-age / 600.0).exp();
        }
        let smooth = |i: usize| fold[i] + 0.5 * (fold[(i + 1) % BINS] + fold[(i + BINS - 1) % BINS]);
        let peak = (0..BINS).max_by(|&a, &b| smooth(a).total_cmp(&smooth(b))).unwrap();
        // `peak` = où tombe le battement si l'instant présent vaut 0.
        let measured = (1.0 - (peak as f32 + 0.5) / BINS as f32).fract();
        let err = (measured - self.phase + 1.5).fract() - 0.5;
        self.phase = (self.phase + err * 0.35 + 1.0).fract();
        self.line = line;
    }
}
