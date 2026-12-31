//! PsyWave : fenêtre, clavier et assemblage des trois blocs (son, scène, rendu).
// Pas de fenêtre de terminal derrière l'appli sous Windows.
#![cfg_attr(windows, windows_subsystem = "windows")]
mod gamepad;
mod platform;
mod ui;
use psywave::analysis::{Analyzer, Features};
use psywave::audio::{
    Input, Mic,
    system::{self, SystemAudio},
};
use psywave::pad::Pad;
use psywave::render::{Gpu, Renderer};
use psywave::scene::{Director, Kind};
use psywave::settings::{MAX_SPEED, Settings};
use psywave::update::{self, Updater};
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};
use winit::window::{CursorGrabMode, Fullscreen, Window, WindowId};

const HELP: &str = "PsyWave
  --fenetre          ouvre dans une fenêtre au lieu du plein écran
  --3d               démarre en 3D
  --micro            écoute le micro au lieu du son du PC
  --sortie NOM       écoute une sortie audio précise (Linux : pactl list short sinks)
  --graine N         rejoue le même enchaînement
Essais :
  --duree S          quitte après S secondes
  --mesures F.csv    écrit une ligne de mesures par seconde
  --captures DIR:S   enregistre une image toutes les S secondes
  --touches 5:f,8:m  simule des touches (seconde:touche) ;
                     gauche, droite, haut, bas : appuie, puis relâche la fois suivante";

#[derive(Default)]
struct Options {
    windowed: bool,
    solid: bool,
    mic: bool,
    sink: Option<String>,
    seed: Option<u64>,
    secs: Option<f32>,
    metrics: Option<String>,
    captures: Option<(String, f32)>,
    keys: Vec<(f32, String)>,
}

fn options() -> Result<Options, String> {
    let mut o = Options::default();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut val = || args.next().ok_or(format!("valeur manquante après {a}"));
        match a.as_str() {
            "--fenetre" => o.windowed = true,
            "--3d" => o.solid = true,
            "--micro" => o.mic = true,
            "--sortie" => o.sink = Some(val()?),
            "--graine" => o.seed = Some(val()?.parse().map_err(|_| "graine invalide")?),
            "--duree" => o.secs = Some(val()?.parse().map_err(|_| "durée invalide")?),
            "--mesures" => o.metrics = Some(val()?),
            "--captures" => {
                let v = val()?;
                let (d, s) = v.rsplit_once(':').ok_or("format attendu : DIR:S")?;
                o.captures = Some((d.into(), s.parse().map_err(|_| "intervalle invalide")?));
            }
            "--touches" => {
                for k in val()?.split(',') {
                    let (t, k) = k.split_once(':').ok_or("format attendu : 5:f,8:m")?;
                    o.keys.push((t.parse().map_err(|_| "seconde invalide")?, k.into()));
                }
            }
            "--aide" | "--help" | "-h" => return Err(String::new()),
            _ => return Err(format!("option inconnue : {a}")),
        }
    }
    Ok(o)
}

/// Dernières mesures musicales, écrites par le fil audio et lues à chaque image.
#[derive(Clone, Copy)]
struct Heard {
    features: Features,
    onset_at: Instant,
    block_at: Instant,
}

/// Régularité et retards, remis à zéro chaque seconde.
struct Stats {
    since: Instant,
    frames: u32,
    worst: f32,
    late: u32,
    lags: Vec<f32>,
    line: String,
    file: Option<std::fs::File>,
}

struct Screen {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    gpu: Gpu,
    renderer: Renderer,
    egui: egui_winit::State,
    egui_draw: egui_wgpu::Renderer,
    refresh: f32,
    /// Limite d'images/s choisie, 0 = aucune.
    limit: u32,
}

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
    dt: f32,
    debt: f32,
    seen_onsets: u32,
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

/// Liste des micros, relue en arrière-plan tant que l'onglet Son est ouvert.
#[derive(Default)]
struct Mics {
    list: Arc<Mutex<Option<Vec<Mic>>>>,
    asked: Option<Instant>,
}
impl Mics {
    fn refresh(&mut self) {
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

fn wanted_input(s: &Settings, opt: &Options) -> Input {
    if s.mic { Input::Mic((!s.mic_id.is_empty()).then(|| s.mic_id.clone())) } else { Input::Output(opt.sink.clone()) }
}

/// Démarre une écoute et son analyse, dans leur propre fil.
fn listen(input: Input, before: &Features) -> (Option<SystemAudio>, Arc<Mutex<Heard>>) {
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

impl App {
    fn new(opt: Options) -> Self {
        let now = Instant::now();
        let seed = opt.seed.unwrap_or_else(|| {
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64)
        });
        let file = opt.metrics.as_ref().map(|p| {
            let mut f = std::fs::File::create(p).expect("fichier de mesures");
            writeln!(f, "s,ips,pire_ms,en_retard,gpu_ms,echelle,attaque_image_ms,ram_mo,scene,bpm,volume").ok();
            f
        });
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
            dt: 1.0 / 60.0,
            debt: 0.0,
            seen_onsets: 0,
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
            stats: Stats { since: now, frames: 0, worst: 0.0, late: 0, lags: vec![], line: String::new(), file },
            shots: 0,
            error: None,
        }
    }

    fn open(&mut self, el: &ActiveEventLoop) -> Result<Screen, String> {
        let mut attr = Window::default_attributes()
            .with_title("PsyWave")
            .with_inner_size(winit::dpi::LogicalSize::new(1280.0, 720.0));
        if self.settings.fullscreen {
            attr = attr.with_fullscreen(Some(Fullscreen::Borderless(None)));
        }
        let attr = platform::identify(attr);
        let window = Arc::new(el.create_window(attr).map_err(|e| format!("Fenêtre : {e}"))?);
        let mut desc = wgpu::InstanceDescriptor::new_with_display_handle(Box::new(el.owned_display_handle()));
        desc.backends = wgpu::Backends::VULKAN;
        let instance = wgpu::Instance::new(desc);
        let vulkan =
            |e: String| format!("Il faut une carte graphique compatible Vulkan. Mettez à jour son pilote.\n\n{e}");
        let surface = instance.create_surface(window.clone()).map_err(|e| vulkan(e.to_string()))?;
        let gpu = Gpu::open(instance, Some(&surface)).map_err(vulkan)?;
        let caps = surface.get_capabilities(&gpu.adapter);
        let format = *caps
            .formats
            .iter()
            .find(|f| {
                use wgpu::TextureFormat::{Bgra8Unorm, Rgba8Unorm};
                matches!(f, Bgra8Unorm | Rgba8Unorm)
            })
            .or(caps.formats.first())
            .ok_or("Aucun format d'affichage")?;
        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&gpu.adapter, size.width.max(1), size.height.max(1))
            .ok_or("Affichage incompatible")?;
        config.format = format;
        config.present_mode = wgpu::PresentMode::AutoVsync;
        // Une seule image d'avance : moins de décalage entre le son et l'image.
        config.desired_maximum_frame_latency = 1;
        if self.opt.captures.is_some() {
            config.usage |= caps.usages & wgpu::TextureUsages::COPY_SRC;
        }
        surface.configure(&gpu.device, &config);
        let renderer = Renderer::new(&gpu, format, [config.width, config.height]);
        let ctx = egui::Context::default();
        ui::style(&ctx);
        let egui = egui_winit::State::new(
            ctx,
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            None,
            None,
        );
        let egui_draw = egui_wgpu::Renderer::new(&gpu.device, format, Default::default());
        println!("PsyWave : {} | {}x{}", gpu.adapter.get_info().name, config.width, config.height);
        let mut s = Screen {
            window,
            surface,
            config,
            gpu,
            renderer,
            egui,
            egui_draw,
            refresh: 60.0,
            limit: self.settings.fps_limit,
        };
        s.follow_monitor();
        Ok(s)
    }

    fn say(&mut self, text: impl Into<String>) {
        self.note = (text.into(), Instant::now() + Duration::from_secs(2));
    }

    /// En vol 3D, la souris est cachée et prise ; ailleurs, elle est rendue.
    fn hold_mouse(&mut self) {
        let want = self.director.manual() && self.director.solid() && !self.panel && self.focused;
        let Some(s) = &self.screen else { return };
        if want == self.locked {
            return;
        }
        if want {
            let w = &s.window;
            let done =
                w.set_cursor_grab(CursorGrabMode::Locked).or_else(|_| w.set_cursor_grab(CursorGrabMode::Confined));
            // Refusé (fenêtre pas encore active) : on réessaie à l'image suivante.
            if done.is_err() {
                return;
            }
            w.set_cursor_visible(false);
        } else {
            let _ = s.window.set_cursor_grab(CursorGrabMode::None);
        }
        self.cursor = !want;
        self.locked = want;
        self.grab = None;
    }
    fn gamepad(&mut self, el: &ActiveEventLoop) {
        let r = self.pads.read();
        if r.arrived {
            self.note = (
                "Manette : manches  diriger     Y  contrôle manuel     A  plongée suivante     X  autre fractale"
                    .into(),
                Instant::now() + Duration::from_secs(5),
            );
        }
        let pad = if self.focused { r.pad.tidy() } else { Pad::default() };
        self.director.pad = pad;
        for k in pad.orders(self.buttons) {
            let key = match k {
                " " => Key::Named(NamedKey::Space),
                "Tab" => Key::Named(NamedKey::Tab),
                c => Key::Character(c.into()),
            };
            self.key(&key, el);
        }
        self.buttons = pad.buttons;
    }

    fn manual(&mut self) {
        let on = !self.director.manual();
        self.director.set_manual(on);
        self.flight = [false; 6];
        self.grab = None;
        if on {
            self.help_until = Instant::now() + Duration::from_secs(8);
            self.say("Contrôle manuel");
        } else {
            self.say("Plongée automatique");
        }
    }
    /// Molette et touches + / - : vitesse, ou zoom sur la souris dans une carte 2D.
    fn wheel(&mut self, up: f32) {
        if !self.director.manual() {
            return self.speed(0.1 * up);
        }
        if let (false, Some(s)) = (self.director.solid(), &self.screen) {
            let half = s.config.height as f32 / 2.0;
            let h = &mut self.director.hand;
            h.zoom += up;
            h.aim = [self.mouse[0] / half - s.config.width as f32 / s.config.height as f32, 1.0 - self.mouse[1] / half];
            return;
        }
        let h = &mut self.director.hand;
        h.speed = (h.speed * 1.15f32.powf(up)).clamp(0.1, 4.0);
        let v = h.speed * 100.0;
        self.say(format!("Vitesse : {v:.0} %"));
    }

    fn speed(&mut self, by: f32) {
        self.settings.speed = ((self.settings.speed + by).clamp(0.0, MAX_SPEED) * 20.0).round() / 20.0;
        let v = (self.settings.speed * 100.0).round();
        self.say(if v > 0.0 { format!("Vitesse : {v} %") } else { "Arrêt".into() });
    }
    fn back(&mut self) {
        let done = self.director.dive_back();
        self.say(if done { "Plongée précédente" } else { "Pas de plongée précédente" });
    }

    /// Direction demandée : flèches, sinon distance glissée à la souris.
    fn steer(&self) -> [f32; 2] {
        let [left, right, down, up] = self.arrows.map(|on| on as u8 as f32);
        if let (Some(from), Some(s)) = (self.grab, &self.screen) {
            let k = 4.0 / s.config.height as f32;
            let [x, y] = [(self.mouse[0] - from[0]) * k, (from[1] - self.mouse[1]) * k];
            return [x, y].map(|v| v.clamp(-1.0, 1.0));
        }
        [right - left, up - down]
    }

    fn key(&mut self, key: &Key, el: &ActiveEventLoop) {
        match key.as_ref() {
            Key::Named(NamedKey::Escape) if self.panel => self.panel = false,
            Key::Named(NamedKey::Escape) if self.director.manual() => self.manual(),
            Key::Named(NamedKey::Escape) => el.exit(),
            Key::Named(NamedKey::Space) => {
                let k = self.director.next();
                self.say(k.name());
            }
            Key::Named(NamedKey::Tab) => {
                self.settings.solid = !self.settings.solid;
                self.say(if self.settings.solid { "Mode 3D" } else { "Mode 2D" });
            }
            Key::Character(c) => match c.to_lowercase().as_str() {
                "m" => self.panel = !self.panel,
                "n" => {
                    self.director.dive_again();
                    self.say("Plongée suivante");
                }
                "b" => self.back(),
                "v" => self.manual(),
                "r" if self.director.manual() => self.director.hand.face = true,
                "+" | "=" => self.wheel(2.0),
                "-" => self.wheel(-2.0),
                "p" => {
                    self.director.next_palette();
                    let n = self.director.palette_name();
                    self.say(format!("Palette : {n}"));
                }
                "c" => {
                    self.settings.evolve = !self.settings.evolve;
                    let on = self.settings.evolve;
                    self.say(if on { "Couleurs évolutives" } else { "Couleurs fixes" });
                }
                "d" => {
                    self.settings.soft = !self.settings.soft;
                    let on = self.settings.soft;
                    self.say(if on { "Mode doux activé" } else { "Mode doux désactivé" });
                }
                "f" => self.settings.fullscreen = !self.settings.fullscreen,
                "i" => self.settings.stats = !self.settings.stats,
                "h" => self.help_until = Instant::now() + Duration::from_secs(6),
                _ => {}
            },
            _ => {}
        }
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
        let age = self.started.elapsed().as_secs_f32();
        while let Some(i) = self.opt.keys.iter().position(|k| age >= k.0) {
            let k = self.opt.keys.remove(i).1;
            if self.director.manual()
                && let Some(i) = ["z", "s", "q", "d", "a", "e"].iter().position(|n| *n == k)
            {
                self.flight[i] = !self.flight[i];
                continue;
            }
            match ["gauche", "droite", "bas", "haut"].iter().position(|n| *n == k) {
                Some(i) => self.arrows[i] = !self.arrows[i],
                None => self.key(&Key::Character(k.into()), el),
            }
        }
        self.gamepad(el);
        self.apply();
        self.hold_mouse();
        let now = Instant::now();
        let real = (now - self.last).as_secs_f32();
        self.last = now;
        // Durée d'image lissée : un micro-retard du système ne se voit pas dans le mouvement.
        self.debt += real.min(0.25);
        self.dt += (real.min(0.1) - self.dt) * 0.1;
        let dt = (self.dt + 0.1 * (self.debt - self.dt)).clamp(0.0, 0.1);
        self.debt -= dt;

        let heard = *self.heard.lock().unwrap();
        let mut features = heard.features;
        // Capture interrompue : on laisse la musique s'éteindre au lieu de figer.
        let alive = heard.block_at.elapsed() < Duration::from_millis(400);
        if !alive {
            features = Features {
                onsets: features.onsets,
                kicks: features.kicks,
                surges: features.surges,
                ..Default::default()
            };
        }
        if self.director.manual() {
            let on = |i: usize| self.flight[i] as u8 as f32;
            let [left, right, down, up] = self.arrows.map(|on| on as u8 as f32);
            let h = &mut self.director.hand;
            h.go = [on(3) - on(2), 0.0, on(0) - on(1)];
            h.turn = [right - left, up - down];
            self.director.invert = self.settings.invert;
            h.roll = on(5) - on(4);
            if self.director.eye().is_some_and(|e| e.1) && self.note.1 < now {
                self.say("R  retrouver la fractale");
            }
        } else {
            self.director.pilot.steer = self.steer();
        }
        let view = self.director.update(dt, &features);
        let texts = self.texts(&features, now);
        let opener = ((self.help_until.saturating_duration_since(now)).as_secs_f32() / 0.6).min(1.0);
        let Some(s) = &mut self.screen else { return };
        let state = ui::Now {
            kind: self.director.kind(),
            remaining: self.director.remaining(),
            manual: self.director.manual(),
            palette: self.director.palette_index(),
            scale: s.renderer.adapt.scale,
            refresh: s.refresh,
            mics: self.mics.list.lock().unwrap().clone(),
            alive,
            level: features.level,
            hears: features.presence > 0.5,
            update: self.updater.state(),
            self_update: self.updater.automatic(),
            bpm: if features.tempo_conf > 0.4 { features.bpm } else { 0.0 },
        };

        use wgpu::CurrentSurfaceTexture as T;
        let tex = match s.surface.get_current_texture() {
            T::Success(t) | T::Suboptimal(t) => t,
            T::Outdated | T::Validation => {
                s.surface.configure(&s.gpu.device, &s.config);
                return;
            }
            T::Lost => {
                match s.gpu.instance.create_surface(s.window.clone()) {
                    Ok(n) => {
                        s.surface = n;
                        s.surface.configure(&s.gpu.device, &s.config);
                    }
                    Err(e) => log::error!("affichage perdu : {e}"),
                }
                return;
            }
            T::Timeout | T::Occluded => {
                // Fenêtre cachée : inutile de chauffer.
                std::thread::sleep(Duration::from_millis(30));
                return;
            }
        };
        let target = tex.texture.create_view(&Default::default());
        let pace = s.pace();
        let Screen { renderer, egui, egui_draw, gpu, window, config, .. } = s;
        let mut restart = false;
        let mut manual = false;
        // Toujours appelée : sinon les événements de souris s'accumuleraient.
        let ui = {
            let input = egui.take_egui_input(window);
            let ctx = egui.egui_ctx().clone();
            let mut out = ctx.run_ui(input, |ui| {
                overlay(ui.ctx(), &texts);
                if self.panel {
                    let asked = ui::panel(ui.ctx(), &mut self.settings, &mut self.tab, &state);
                    if let Some(k) = asked.show {
                        self.director.show(k);
                    }
                    if asked.again {
                        self.director.dive_again();
                    }
                    if asked.back {
                        self.director.dive_back();
                    }
                    manual = asked.manual;
                    // Un clic à côté du panneau le ferme aussi.
                    let ctx = ui.ctx();
                    let outside = ctx.input(|i| i.pointer.any_pressed()) && !ctx.is_pointer_over_egui();
                    match asked.update {
                        Some(ui::Step::Check) => self.updater.check(false),
                        Some(ui::Step::Install) => self.updater.install(),
                        Some(ui::Step::OpenPage) => update::open_page(),
                        Some(ui::Step::Restart) => restart = true,
                        None => {}
                    }
                    if asked.close || outside {
                        self.panel = false;
                    }
                } else if opener > 0.0 && ui::opener(ui.ctx(), opener, &state.update) {
                    self.panel = true;
                }
            });
            let set = std::mem::take(&mut out.textures_delta.set);
            let free = std::mem::take(&mut out.textures_delta.free);
            let jobs = ctx.tessellate(std::mem::take(&mut out.shapes), out.pixels_per_point);
            let desc = egui_wgpu::ScreenDescriptor {
                size_in_pixels: [config.width, config.height],
                pixels_per_point: out.pixels_per_point,
            };
            for (id, d) in set.iter().flat_map(|(id, v)| v.iter().map(move |d| (id, d))) {
                egui_draw.update_texture(&gpu.device, &gpu.queue, *id, d);
            }
            (jobs, desc, free)
        };
        renderer.render(&view, dt, &target, |enc| {
            let (jobs, desc, _) = &ui;
            if jobs.is_empty() {
                return;
            }
            egui_draw.update_buffers(&gpu.device, &gpu.queue, enc, jobs, desc);
            let mut pass = enc
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("interface"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &target,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                })
                .forget_lifetime();
            egui_draw.render(&mut pass, jobs, desc);
        });
        ui.2.iter().for_each(|id| egui_draw.free_texture(id));
        if restart {
            // Réglages enregistrés d'abord : la nouvelle version les relit aussitôt.
            if self.unsaved.take().is_some() {
                let _ = self.settings.save();
            }
            match self.updater.restart() {
                Ok(()) => el.exit(),
                Err(e) => log::error!("redémarrage : {e}"),
            }
        }

        if manual {
            // Fermé pour voler tout de suite.
            self.panel = false;
        }
        let age = self.started.elapsed().as_secs_f32();
        if let Some((dir, every)) = &self.opt.captures
            && age >= self.shots as f32 * every
            && config.usage.contains(wgpu::TextureUsages::COPY_SRC)
        {
            self.shots += 1;
            let px = renderer.read_texture(&tex.texture);
            let bgr = matches!(config.format, wgpu::TextureFormat::Bgra8Unorm);
            save(&format!("{dir}/{age:06.0}s.png"), px, config.width, config.height, bgr);
        }
        window.pre_present_notify();
        gpu.queue.present(tex);

        // Mesures.
        let st = &mut self.stats;
        st.frames += 1;
        st.worst = st.worst.max(real * 1e3);
        st.late += (real > 1.5 / pace) as u32;
        if features.onsets != self.seen_onsets {
            self.seen_onsets = features.onsets;
            st.lags.push(heard.onset_at.elapsed().as_secs_f32() * 1e3);
        }
        let span = st.since.elapsed().as_secs_f32();
        if span >= 1.0 {
            let ips = st.frames as f32 / span;
            if self.started.elapsed().as_secs_f32() > 3.0 {
                renderer.adapt.pacing(ips, st.late as f32 / st.frames.max(1) as f32);
            }
            let lag = st.lags.iter().sum::<f32>() / st.lags.len().max(1) as f32;
            let kind = self.director.kind().name();
            st.line = format!(
                "{ips:.0} images/s · pire {:.0} ms · carte {:.1} ms · rendu {:.0} %\n{kind} · {} · {:.0} BPM",
                st.worst,
                renderer.gpu_ms,
                renderer.adapt.scale * 100.0,
                if features.presence > 0.5 { "musique" } else { "silence" },
                features.bpm,
            );
            if let Some(f) = &mut st.file {
                let _ = writeln!(
                    f,
                    "{age:.0},{ips:.1},{:.1},{},{:.2},{:.3},{lag:.1},{:.1},{kind},{:.1},{:.2}",
                    st.worst,
                    st.late,
                    renderer.gpu_ms,
                    renderer.adapt.scale,
                    platform::ram_mb(),
                    features.bpm,
                    features.volume,
                );
            }
            (st.since, st.frames, st.worst, st.late) = (Instant::now(), 0, 0.0, 0);
            st.lags.clear();
        }
        let show = !self.locked && (self.panel || now < self.help_until);
        if show != self.cursor {
            self.cursor = show;
            window.set_cursor_visible(show);
        }
        if self.opt.secs.is_some_and(|d| age > d) {
            el.exit();
        }
        if manual {
            self.manual();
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

/// Place d'une flèche du clavier dans `App::arrows`.
fn arrow(k: &Key) -> Option<usize> {
    let Key::Named(k) = k else { return None };
    use NamedKey::{ArrowDown, ArrowLeft, ArrowRight, ArrowUp};
    [ArrowLeft, ArrowRight, ArrowDown, ArrowUp].iter().position(|a| a == k)
}

/// Touches de vol, par leur place : Z S Q D A E sur un clavier français, W S A D Q E ailleurs.
fn flight(k: &PhysicalKey) -> Option<usize> {
    use KeyCode::{KeyA, KeyD, KeyE, KeyQ, KeyS, KeyW};
    let PhysicalKey::Code(k) = k else { return None };
    [KeyW, KeyS, KeyA, KeyD, KeyQ, KeyE].iter().position(|a| a == k)
}

fn overlay(ctx: &egui::Context, texts: &[(egui::Align2, String, f32)]) {
    for (i, (align, text, alpha)) in texts.iter().enumerate() {
        let y = if align.y() == egui::Align::Max { -28.0 } else { 24.0 };
        let x = if align.x() == egui::Align::Min { 24.0 } else { 0.0 };
        egui::Area::new(egui::Id::unique(("texte", i))).anchor(*align, [x, y]).interactable(false).show(ctx, |ui| {
            ui.set_opacity(*alpha);
            egui::Frame::new()
                .fill(egui::Color32::from_black_alpha(150))
                .corner_radius(10)
                .inner_margin(egui::Margin::symmetric(18, 10))
                .show(ui, |ui| {
                    let mut job = egui::text::LayoutJob::simple(
                        text.clone(),
                        egui::FontId::proportional(16.0),
                        egui::Color32::from_gray(235),
                        f32::INFINITY,
                    );
                    job.halign = if x > 0.0 { egui::Align::Min } else { egui::Align::Center };
                    ui.add(egui::Label::new(job).extend());
                });
        });
    }
}

fn save(path: &str, mut px: Vec<u8>, w: u32, h: u32, bgr: bool) {
    for p in px.chunks_exact_mut(4) {
        if bgr {
            p.swap(0, 2);
        }
        p[3] = 255;
    }
    let path = path.to_owned();
    std::thread::spawn(move || {
        let _ = std::fs::create_dir_all(std::path::Path::new(&path).parent().unwrap());
        let Ok(f) = std::fs::File::create(&path) else { return };
        let mut e = png::Encoder::new(std::io::BufWriter::new(f), w, h);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        e.set_compression(png::Compression::Fast);
        if let Ok(mut w) = e.write_header() {
            let _ = w.write_image_data(&px);
        }
    });
}

impl Screen {
    /// Images par seconde visées.
    fn pace(&self) -> f32 {
        if self.limit > 0 { self.refresh.min(self.limit as f32) } else { self.refresh }
    }

    /// Cale l'objectif d'images/s sur l'écran où se trouve la fenêtre.
    fn follow_monitor(&mut self) {
        if let Some(hz) = self.window.current_monitor().and_then(|m| m.refresh_rate_millihertz()) {
            self.refresh = (hz as f32 / 1000.0).clamp(30.0, 500.0);
        }
        self.renderer.adapt.budget_ms = 1000.0 / self.pace() * 0.75;
        // Jamais moins de ~900 lignes calculées, sauf fenêtre plus petite.
        self.renderer.adapt.min = (720.0 / self.config.height as f32).clamp(0.4, 1.0);
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.screen.is_none() {
            match self.open(el) {
                Ok(s) => {
                    s.window.request_redraw();
                    self.screen = Some(s);
                    self.last = Instant::now();
                    self.help_until = self.last + Duration::from_secs(6);
                }
                Err(e) => {
                    self.error = Some(e);
                    el.exit();
                }
            }
        }
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta: (x, y) } = event
            && self.locked
        {
            // Radians par point de souris, comme dans la plupart des jeux.
            let k = 0.0022 * self.settings.mouse;
            let up = if self.settings.invert { k } else { -k };
            let d = &mut self.director.hand.drag;
            *d = [d[0] + x as f32 * k, d[1] + y as f32 * up];
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if let Some(s) = &mut self.screen {
            // Le clavier reste aux raccourcis : le panneau se pilote à la souris.
            if !matches!(event, WindowEvent::KeyboardInput { .. }) {
                let _ = s.egui.on_window_event(&s.window, &event);
            }
        }
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(size) => {
                if let Some(s) = &mut self.screen
                    && size.width > 0
                    && size.height > 0
                {
                    s.config.width = size.width;
                    s.config.height = size.height;
                    s.surface.configure(&s.gpu.device, &s.config);
                    log::info!("taille {}x{}", size.width, size.height);
                    s.renderer.resize([size.width, size.height]);
                    s.follow_monitor();
                }
            }
            WindowEvent::Moved(_) => {
                if let Some(s) = &mut self.screen {
                    s.follow_monitor();
                }
            }
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. }
                if self.director.manual() && flight(&event.physical_key).is_some() =>
            {
                if let Some(i) = flight(&event.physical_key) {
                    self.flight[i] = event.state == ElementState::Pressed;
                }
            }
            WindowEvent::KeyboardInput { event, .. } if arrow(&event.logical_key).is_some() => {
                if let Some(i) = arrow(&event.logical_key) {
                    self.arrows[i] = event.state == ElementState::Pressed;
                }
            }
            // `is_synthetic` : frappe recréée par le système quand la fenêtre prend le focus.
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. }
                if event.state == ElementState::Pressed && !event.repeat =>
            {
                self.key(&event.logical_key, el)
            }
            WindowEvent::Focused(true) => self.focused = true,
            WindowEvent::Focused(false) => {
                self.focused = false;
                self.arrows = [false; 4];
                self.flight = [false; 6];
                self.grab = None;
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                let free = !self.panel
                    && !self.locked
                    && self.screen.as_ref().is_some_and(|s| !s.egui.egui_ctx().is_pointer_over_egui());
                self.grab = (state == ElementState::Pressed && free).then_some(self.mouse);
            }
            WindowEvent::MouseWheel { delta, .. } if !self.panel => {
                let up = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    // Pavé tactile : beaucoup de petits pas.
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 60.0,
                };
                self.wheel(up.clamp(-2.0, 2.0));
            }
            WindowEvent::CursorMoved { .. } if self.locked => {}
            WindowEvent::CursorMoved { position, .. } => {
                let at = [position.x as f32, position.y as f32];
                if let (true, Some(_), Some(s)) = (self.director.manual(), self.grab, &self.screen) {
                    let k = 2.0 / s.config.height as f32;
                    let d = &mut self.director.hand.drag;
                    *d = [d[0] + (at[0] - self.mouse[0]) * k, d[1] - (at[1] - self.mouse[1]) * k];
                    self.mouse = at;
                    return; // en vol, pas d'aide à chaque mouvement
                }
                self.mouse = at;
                let t = Instant::now() + Duration::from_millis(2500);
                self.help_until = self.help_until.max(t);
            }
            WindowEvent::RedrawRequested => {
                self.frame(el);
                if let Some(s) = &self.screen {
                    s.window.request_redraw();
                }
            }
            _ => {}
        }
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
    let opt = match options() {
        Ok(o) => o,
        Err(e) => {
            if !e.is_empty() {
                eprintln!("{e}\n");
            }
            println!("{HELP}");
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
