//! Écoute : une source, son analyse dans son propre fil, et la liste des micros.
use crate::options::Options;
use psywave::analysis::{Analyzer, Features};
use psywave::audio::system::{self, SystemAudio};
use psywave::audio::{Input, Mic};
use psywave::settings::Settings;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Dernières mesures musicales, écrites par le fil audio et lues à chaque image.
#[derive(Clone, Copy)]
pub struct Heard {
    pub features: Features,
    pub onset_at: Instant,
    pub block_at: Instant,
}
impl Heard {
    /// La source envoie bien quelque chose, même du silence.
    pub fn alive(&self) -> bool {
        self.block_at.elapsed() < Duration::from_millis(400)
    }
}

/// Liste des micros, relue en arrière-plan tant que l'onglet Son est ouvert.
#[derive(Default)]
pub struct Mics {
    pub list: Arc<Mutex<Option<Vec<Mic>>>>,
    asked: Option<Instant>,
}
impl Mics {
    pub fn refresh(&mut self) {
        if self.asked.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
            return;
        }
        self.asked = Some(Instant::now());
        let list = self.list.clone();
        std::thread::spawn(move || {
            let found = system::microphones();
            *list.lock().unwrap() = Some(found);
        });
    }
}

pub fn wanted_input(s: &Settings, opt: &Options) -> Input {
    if s.mic { Input::Mic((!s.mic_id.is_empty()).then(|| s.mic_id.clone())) } else { Input::Output(opt.sink.clone()) }
}

/// Démarre une écoute et son analyse, dans leur propre fil.
pub fn listen(input: Input, before: &Features) -> (Option<SystemAudio>, Arc<Mutex<Heard>>) {
    let now = Instant::now();
    let mut analyzer = Analyzer::resume(before, input.is_mic());
    let heard = Arc::new(Mutex::new(Heard { features: analyzer.features(), onset_at: now, block_at: now }));
    let shared = heard.clone();
    let source = SystemAudio::start(
        input,
        Box::new(move |samples| {
            let before = analyzer.features().onsets;
            analyzer.push(samples, |_| {});
            let features = analyzer.features();
            let now = Instant::now();
            let mut h = shared.lock().unwrap();
            if features.onsets != before {
                h.onset_at = now;
            }
            h.features = features;
            h.block_at = now;
        }),
    )
    .map_err(|e| log::error!("son : {e}"))
    .ok();
    (source, heard)
}
