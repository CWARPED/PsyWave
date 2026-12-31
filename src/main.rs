//! PsyWave : fenêtre et assemblage des trois blocs (son, scène, rendu).
// Pas de fenêtre de terminal derrière l'appli sous Windows.
#![cfg_attr(windows, windows_subsystem = "windows")]
mod controls;
mod gamepad;
mod options;
mod platform;
mod screen;
mod sound;
mod stats;
mod ui;
use options::Options;
use psywave::analysis::Features;
use psywave::audio::{Input, system::SystemAudio};
use psywave::clock::Clock;
use psywave::scene::{Director, Kind};
use psywave::settings::Settings;
use psywave::update::{self, Updater};
use screen::{Paint, Screen};
use sound::{Heard, Mics, listen, wanted_input};
use stats::Stats;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::Fullscreen;

struct App {
    opt: Options,
    heard: Arc<Mutex<Heard>>,
    source: Option<SystemAudio>,
    /// Ce que la source actuelle écoute.
    input: Input,
    mics: Mics,
    updater: Updater,
    director: Director,
    screen: Option<Screen>,
    started: Instant,
    last: Instant,
    clock: Clock,
    help_until: Instant,
    note: (String, Instant),
    /// `applied` : dernière version transmise au reste de l'appli.
    settings: Settings,
    applied: Settings,
    unsaved: Option<Instant>,
    panel: bool,
    tab: ui::Tab,
    next_frame: Instant,
    cursor: bool,
    /// Touches de vol tenues (contrôle manuel) : avant, arrière, gauche, droite, roulis.
    flight: [bool; 6],
    /// Flèches tenues : gauche, droite, bas, haut.
    arrows: [bool; 4],
    mouse: [f32; 2],
    /// Départ du glissement en cours.
    grab: Option<[f32; 2]>,
    /// Souris prise pour regarder autour de soi, comme dans un jeu.
    locked: bool,
    focused: bool,
    pads: gamepad::Pads,
    /// Boutons de la manette à l'image précédente.
    buttons: u32,
    stats: Stats,
    shots: u32,
    error: Option<String>,
}

impl App {
    fn new(opt: Options) -> Self {
        let now = Instant::now();
        let seed = opt.seed.unwrap_or_else(|| {
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64)
        });
        let stats = Stats::new(opt.metrics.as_deref());
        let mut settings = Settings::load();
        settings.solid |= opt.solid;
        settings.mic |= opt.mic;
        let updater = Updater::new();
        if settings.check_updates {
            updater.check(true);
        }
        let input = wanted_input(&settings, &opt);
        let (source, heard) = listen(input.clone(), &Features::default());
        settings.fullscreen &= !opt.windowed;
        // On démarre par une fractale choisie dans le cycle.
        let choices: Vec<Kind> = settings.cycle.kinds(settings.solid).collect();
        let first = choices[seed as usize % choices.len()];
        let mut director = Director::starting(seed, first);
        director.set_palette(settings.palette);
        Self {
            director,
            applied: settings.clone(),
            settings,
            unsaved: None,
            panel: false,
            tab: ui::Tab::default(),
            next_frame: now,
            opt,
            heard,
            source,
            input,
            mics: Mics::default(),
            updater,
            screen: None,
            started: now,
            last: now,
            clock: Clock::default(),
            help_until: now + Duration::from_secs(6),
            note: (String::new(), now),
            cursor: true,
            flight: [false; 6],
            arrows: [false; 4],
            mouse: [0.0; 2],
            grab: None,
            locked: false,
            focused: true,
            pads: gamepad::Pads::new(),
            buttons: 0,
            stats,
            shots: 0,
            error: None,
        }
    }

    fn say(&mut self, text: impl Into<String>) {
        self.note = (text.into(), Instant::now() + Duration::from_secs(2));
    }

    /// Transmet les réglages qui ont changé, et les enregistre une seconde plus tard.
    fn apply(&mut self) {
        // La palette bouge aussi toute seule quand les couleurs évoluent.
        if self.settings.palette != self.applied.palette {
            self.director.set_palette(self.settings.palette);
        }
        self.settings.palette = self.director.palette_index();
        self.director.set_mode(self.settings.solid);
        let input = wanted_input(&self.settings, &self.opt);
        if input != self.input {
            let before = self.heard.lock().unwrap().features;
            let (source, heard) = listen(input.clone(), &before);
            let old = std::mem::replace(&mut self.source, source);
            // L'arrêt peut prendre une demi-seconde : jamais dans le fil de l'image.
            std::thread::spawn(move || drop(old));
            (self.input, self.heard) = (input, heard);
        }
        if self.panel && self.tab == ui::Tab::Sound {
            self.mics.refresh();
        }
        let s = &self.settings;
        let d = &mut self.director;
        d.cycle = s.cycle;
        d.pilot.speed = s.speed;
        (d.evolve, d.palette_secs, d.intensity, d.soft) = (s.evolve, s.palette_secs, s.intensity, s.soft);
        d.drift = s.drift;
        if let Some(screen) = &mut self.screen {
            let r = &mut screen.renderer;
            r.quality = s.quality();
            r.adapt.enabled = s.auto_scale;
            if !s.auto_scale {
                r.adapt.scale = s.scale;
            }
            if screen.limit != s.fps_limit {
                screen.limit = s.fps_limit;
                screen.follow_monitor();
            }
            if s.fullscreen != self.applied.fullscreen {
                screen.window.set_fullscreen(s.fullscreen.then_some(Fullscreen::Borderless(None)));
            }
        }
        if *s != self.applied {
            self.applied = s.clone();
            self.unsaved = Some(Instant::now());
        }
        if self.unsaved.is_some_and(|t| t.elapsed() > Duration::from_secs(1)) {
            self.save();
        }
    }

    fn save(&mut self) {
        if self.unsaved.take().is_some()
            && let Err(e) = self.settings.save()
        {
            log::warn!("réglages non enregistrés : {e}");
        }
    }

    /// Respecte la limite d'images par seconde choisie.
    fn wait_turn(&mut self) {
        let limit = self.settings.fps_limit;
        if limit == 0 {
            return;
        }
        let now = Instant::now();
        if self.next_frame > now {
            std::thread::sleep(self.next_frame - now);
        }
        self.next_frame = self.next_frame.max(now) + Duration::from_secs_f64(1.0 / limit as f64);
    }

    fn frame(&mut self, el: &ActiveEventLoop) {
        self.wait_turn();
        self.simulate_keys(el);
        self.gamepad(el);
        self.apply();
        self.hold_mouse();
        let now = Instant::now();
        let real = (now - self.last).as_secs_f32();
        self.last = now;
        let dt = self.clock.tick(real);

        let heard = *self.heard.lock().unwrap();
        // Capture interrompue : on laisse la musique s'éteindre au lieu de figer.
        let features = if heard.alive() { heard.features } else { heard.features.silenced() };
        self.command();
        let view = self.director.update(dt, &features);

        let Some(image) = self.screen.as_mut().and_then(Screen::acquire) else { return };
        let (paint, asked) = self.interface(&features, heard.alive(), now);
        let Some(s) = &mut self.screen else { return };
        s.draw(&view, dt, &image.texture, &paint);
        let age = self.started.elapsed().as_secs_f32();
        if let Some((dir, every)) = &self.opt.captures
            && age >= self.shots as f32 * every
        {
            self.shots += 1;
            s.capture(&format!("{dir}/{age:06.0}s.png"), &image.texture);
        }
        s.present(image);
        let pace = s.pace();
        self.stats.frame(real, pace, &features, heard.onset_at, &mut s.renderer, self.director.kind().name());

        self.obey(asked, el);
        self.show_cursor(now);
        if self.opt.secs.is_some_and(|d| age > d) {
            el.exit();
        }
    }

    /// Prépare textes et panneau. Renvoie aussi ce que l'utilisateur y a demandé.
    fn interface(&mut self, f: &Features, alive: bool, now: Instant) -> (Paint, ui::Asked) {
        let texts = self.texts(f, now);
        let opener = (self.help_until.saturating_duration_since(now).as_secs_f32() / 0.6).min(1.0);
        let s = self.screen.as_mut().expect("fenêtre ouverte");
        let state = ui::Now {
            kind: self.director.kind(),
            remaining: self.director.remaining(),
            manual: self.director.manual(),
            palette: self.director.palette_index(),
            scale: s.renderer.adapt.scale,
            refresh: s.refresh,
            mics: self.mics.list.lock().unwrap().clone(),
            alive,
            level: f.level,
            hears: f.presence > 0.5,
            update: self.updater.state(),
            self_update: self.updater.automatic(),
            bpm: if f.tempo_conf > 0.4 { f.bpm } else { 0.0 },
        };
        let mut asked = ui::Asked::default();
        let paint = s.interface(|ui| {
            screen::overlay(ui.ctx(), &texts);
            if self.panel {
                let new = ui::panel(ui.ctx(), &mut self.settings, &mut self.tab, &state);
                // egui peut calculer l'interface deux fois par image : aucun clic ne se perd.
                asked = new.or(std::mem::take(&mut asked));
                // Un clic à côté du panneau le ferme aussi.
                let ctx = ui.ctx();
                asked.close |= ctx.input(|i| i.pointer.any_pressed()) && !ctx.is_pointer_over_egui();
            } else if opener > 0.0 && ui::opener(ui.ctx(), opener, &state.update) {
                self.panel = true;
            }
        });
        (paint, asked)
    }

    /// Exécute ce qui a été demandé dans le panneau.
    fn obey(&mut self, asked: ui::Asked, el: &ActiveEventLoop) {
        if let Some(k) = asked.show {
            self.director.show(k);
        }
        if asked.again {
            self.director.dive_again();
        }
        if asked.back {
            self.director.dive_back();
        }
        match asked.update {
            Some(ui::Step::Check) => self.updater.check(false),
            Some(ui::Step::Install) => self.updater.install(),
            Some(ui::Step::OpenPage) => update::open_page(),
            Some(ui::Step::Restart) => {
                // Réglages enregistrés d'abord : la nouvelle version les relit aussitôt.
                self.save();
                match self.updater.restart() {
                    Ok(()) => el.exit(),
                    Err(e) => log::error!("redémarrage : {e}"),
                }
            }
            None => {}
        }
        if asked.close || asked.manual {
            self.panel = false;
        }
        if asked.manual {
            self.manual();
        }
    }

    /// Souris visible seulement quand elle sert.
    fn show_cursor(&mut self, now: Instant) {
        let show = !self.locked && (self.panel || now < self.help_until);
        if let (true, Some(s)) = (show != self.cursor, &self.screen) {
            self.cursor = show;
            s.window.set_cursor_visible(show);
        }
    }

    /// Textes à afficher : (emplacement, contenu, opacité).
    fn texts(&self, f: &Features, now: Instant) -> Vec<(egui::Align2, String, f32)> {
        let mut v = vec![];
        let left = |t: Instant| (t.saturating_duration_since(now).as_secs_f32() / 0.6).min(1.0);
        let a = left(self.help_until);
        if a > 0.0 && !self.panel {
            let name = if self.input.is_mic() { "Micro" } else { "Son du PC" };
            let state = match &self.source {
                None => "indisponible",
                Some(_) if f.presence > 0.5 => "reçu",
                Some(_) => "silence",
            };
            let sound = format!("{name} : {state}");
            let text = if self.director.manual() {
                let keys = if self.director.solid() {
                    "Z S Q D  voler     Souris ou flèches  regarder     A E  pencher\nMolette  vitesse     R  face à la fractale"
                } else {
                    "Souris glissée ou flèches  se déplacer     Molette ou Z S  zoomer     A E  tourner\nR  retrouver du détail     N  nouveau départ"
                };
                format!("{keys}     V  quitter le contrôle manuel")
            } else {
                format!(
                    "M  réglages     Espace  autre fractale     N / B  plongée suivante / précédente     Tab  2D / 3D     Échap  quitter\nFlèches ou souris  orienter     Molette  vitesse     V  contrôle manuel     {sound}"
                )
            };
            v.push((egui::Align2::CENTER_BOTTOM, text, a));
        }
        let a = left(self.note.1);
        if a > 0.0 {
            v.push((egui::Align2::CENTER_TOP, self.note.0.clone(), a));
        }
        if self.settings.stats && !self.stats.line.is_empty() {
            v.push((egui::Align2::LEFT_TOP, self.stats.line.clone(), 1.0));
        }
        v
    }
}

fn main() {
    // Avant tout le reste : une mise à jour vérifie ainsi que le nouveau programme démarre.
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!("PsyWave {}", update::VERSION);
        return;
    }
    platform::prepare();
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    let opt = match options::options() {
        Ok(o) => o,
        Err(e) => {
            if !e.is_empty() {
                eprintln!("{e}\n");
            }
            println!("{}", options::HELP);
            std::process::exit(!e.is_empty() as i32);
        }
    };
    let el = EventLoop::new().expect("session graphique");
    el.set_control_flow(ControlFlow::Poll);
    let mut app = App::new(opt);
    if let Err(e) = el.run_app(&mut app) {
        app.error = Some(e.to_string());
    }
    app.save();
    if let Some(e) = app.error {
        platform::alert(&format!("PsyWave ne peut pas démarrer.\n{e}"));
        std::process::exit(1);
    }
}
