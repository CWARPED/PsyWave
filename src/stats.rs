//! Régularité et retards, résumés chaque seconde à l'écran et dans un fichier.
use crate::platform;
use psywave::analysis::Features;
use psywave::render::Renderer;
use std::fs::File;
use std::io::Write;
use std::time::Instant;

pub struct Stats {
    started: Instant,
    since: Instant,
    frames: u32,
    worst: f32,
    late: u32,
    /// Retards entre une attaque entendue et l'image qui la montre.
    lags: Vec<f32>,
    onsets: u32,
    /// Résumé de la dernière seconde.
    pub line: String,
    file: Option<File>,
}

impl Stats {
    pub fn new(path: Option<&str>) -> Self {
        let file = path.map(|p| {
            let mut f = File::create(p).expect("fichier de mesures");
            writeln!(f, "s,ips,pire_ms,en_retard,gpu_ms,echelle,attaque_image_ms,ram_mo,scene,bpm,volume").ok();
            f
        });
        let now = Instant::now();
        Self {
            started: now,
            since: now,
            frames: 0,
            worst: 0.0,
            late: 0,
            lags: vec![],
            onsets: 0,
            line: String::new(),
            file,
        }
    }

    /// Une image de plus. `real` : sa durée en secondes ; `pace` : images par seconde visées ;
    /// `heard` : dernière attaque entendue ; `kind` : nom de la fractale.
    pub fn frame(&mut self, real: f32, pace: f32, f: &Features, heard: Instant, r: &mut Renderer, kind: &str) {
        self.frames += 1;
        self.worst = self.worst.max(real * 1e3);
        self.late += (real > 1.5 / pace) as u32;
        if f.onsets != self.onsets {
            self.onsets = f.onsets;
            self.lags.push(heard.elapsed().as_secs_f32() * 1e3);
        }
        let span = self.since.elapsed().as_secs_f32();
        if span >= 1.0 {
            self.sum_up(self.frames as f32 / span, f, r, kind);
            (self.since, self.frames, self.worst, self.late) = (Instant::now(), 0, 0.0, 0);
            self.lags.clear();
        }
    }

    fn sum_up(&mut self, ips: f32, f: &Features, r: &mut Renderer, kind: &str) {
        let age = self.started.elapsed().as_secs_f32();
        if age > 3.0 {
            r.adapt.pacing(ips, self.late as f32 / self.frames.max(1) as f32);
        }
        let (worst, late, gpu, scale) = (self.worst, self.late, r.gpu_ms, r.adapt.scale);
        let lag = self.lags.iter().sum::<f32>() / self.lags.len().max(1) as f32;
        let sound = if f.presence > 0.5 { "musique" } else { "silence" };
        self.line = format!(
            "{ips:.0} images/s · pire {worst:.0} ms · carte {gpu:.1} ms · rendu {:.0} %\n{kind} · {sound} · {:.0} BPM",
            scale * 100.0,
            f.bpm,
        );
        if let Some(file) = &mut self.file {
            let _ = writeln!(
                file,
                "{age:.0},{ips:.1},{worst:.1},{late},{gpu:.2},{scale:.3},{lag:.1},{:.1},{kind},{:.1},{:.2}",
                platform::ram_mb(),
                f.bpm,
                f.volume,
            );
        }
    }
}
