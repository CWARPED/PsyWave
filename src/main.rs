//! PsyWave : fenêtre, clavier et assemblage des trois blocs (son, scène, rendu).
use psywave::analysis::{Analyzer, Features};
use psywave::audio::{Source, system::SystemAudio};
use psywave::render::{Gpu, Renderer};
use psywave::scene::{Director, Kind};
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Fullscreen, Window, WindowId};

const HELP: &str = "PsyWave — prototype
  --fenetre          ouvre dans une fenêtre au lieu du plein écran
  --3d               démarre en 3D
  --sortie NOM       écoute une sortie audio précise (voir : pactl list short sinks)
  --graine N         rejoue le même enchaînement
Essais :
  --duree S          quitte après S secondes
  --mesures F.csv    écrit une ligne de mesures par seconde
  --captures DIR:S   enregistre une image toutes les S secondes";

#[derive(Default)]
struct Options {
    windowed: bool,
    solid: bool,
    sink: Option<String>,
    seed: Option<u64>,
    secs: Option<f32>,
    metrics: Option<String>,
    captures: Option<(String, f32)>,
}

fn options() -> Result<Options, String> {
    let mut o = Options::default();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut val = || args.next().ok_or(format!("valeur manquante après {a}"));
        match a.as_str() {
            "--fenetre" => o.windowed = true,
            "--3d" => o.solid = true,
            "--sortie" => o.sink = Some(val()?),
            "--graine" => o.seed = Some(val()?.parse().map_err(|_| "graine invalide")?),
            "--duree" => o.secs = Some(val()?.parse().map_err(|_| "durée invalide")?),
            "--mesures" => o.metrics = Some(val()?),
            "--captures" => {
                let v = val()?;
                let (d, s) = v.rsplit_once(':').ok_or("format attendu : DIR:S")?;
                o.captures = Some((d.into(), s.parse().map_err(|_| "intervalle invalide")?));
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
}

struct App {
    opt: Options,
    heard: Arc<Mutex<Heard>>,
    source: Option<SystemAudio>,
    director: Director,
    screen: Option<Screen>,
    started: Instant,
    last: Instant,
    dt: f32,
    debt: f32,
    seen_onsets: u32,
    help_until: Instant,
    note: (String, Instant),
    show_stats: bool,
    cursor: bool,
    stats: Stats,
    shots: u32,
    error: Option<String>,
}

impl App {
    fn new(opt: Options) -> Self {
        let now = Instant::now();
        let heard =
            Arc::new(Mutex::new(Heard { features: Features::default(), onset_at: now, block_at: now }));
        let shared = heard.clone();
        let mut analyzer = Analyzer::new();
        let source = SystemAudio::start(
            opt.sink.clone(),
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
        .map_err(|e| log::error!("son du PC : {e}"))
        .ok();
        let seed = opt.seed.unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(1, |d| d.as_nanos() as u64)
        });
        let file = opt.metrics.as_ref().map(|p| {
            let mut f = std::fs::File::create(p).expect("fichier de mesures");
            writeln!(f, "s,ips,pire_ms,en_retard,gpu_ms,echelle,attaque_image_ms,ram_mo,scene,bpm,volume").ok();
            f
        });
        Self {
            director: Director::starting(seed, if opt.solid { Kind::Crystal } else { Kind::Mandelbrot }),
            opt,
            heard,
            source,
            screen: None,
            started: now,
            last: now,
            dt: 1.0 / 60.0,
            debt: 0.0,
            seen_onsets: 0,
            help_until: now + Duration::from_secs(6),
            note: (String::new(), now),
            show_stats: false,
            cursor: true,
            stats: Stats {
                since: now, frames: 0, worst: 0.0, late: 0, lags: vec![], line: String::new(), file,
            },
            shots: 0,
            error: None,
        }
    }

    fn open(&mut self, el: &ActiveEventLoop) -> Result<Screen, String> {
        let mut attr = Window::default_attributes()
            .with_title("PsyWave")
            .with_inner_size(winit::dpi::LogicalSize::new(1280.0, 720.0));
        if !self.opt.windowed {
            attr = attr.with_fullscreen(Some(Fullscreen::Borderless(None)));
        }
        let window = Arc::new(el.create_window(attr).map_err(|e| format!("Fenêtre : {e}"))?);
        let mut desc =
            wgpu::InstanceDescriptor::new_with_display_handle(Box::new(el.owned_display_handle()));
        desc.backends = wgpu::Backends::VULKAN;
        let instance = wgpu::Instance::new(desc);
        let surface =
            instance.create_surface(window.clone()).map_err(|e| format!("Affichage : {e}"))?;
        let gpu = Gpu::open(instance, Some(&surface))?;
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
        let egui = egui_winit::State::new(
            ctx, egui::ViewportId::ROOT, &window, Some(window.scale_factor() as f32), None, None,
        );
        let egui_draw = egui_wgpu::Renderer::new(&gpu.device, format, Default::default());
        println!(
            "PsyWave : {} | {}x{}",
            gpu.adapter.get_info().name, config.width, config.height
        );
        let mut s = Screen {
            window, surface, config, gpu, renderer, egui, egui_draw, refresh: 60.0,
        };
        s.follow_monitor();
        Ok(s)
    }

    fn say(&mut self, text: impl Into<String>) {
        self.note = (text.into(), Instant::now() + Duration::from_secs(2));
    }

    fn key(&mut self, key: &Key, el: &ActiveEventLoop) {
        match key.as_ref() {
            Key::Named(NamedKey::Escape) => el.exit(),
            Key::Named(NamedKey::Space) => {
                if let Some(k) = self.director.next() {
                    self.say(k.name());
                }
            }
            Key::Named(NamedKey::Tab) => {
                let solid = self.director.toggle_mode();
                self.say(if solid { "Mode 3D" } else { "Mode 2D" });
            }
            Key::Character(c) => match c.to_lowercase().as_str() {
                "p" => {
                    self.director.next_palette();
                    let n = self.director.palette_name();
                    self.say(format!("Palette : {n}"));
                }
                "c" => {
                    self.director.evolve = !self.director.evolve;
                    let on = self.director.evolve;
                    self.say(if on { "Couleurs évolutives" } else { "Couleurs fixes" });
                }
                "d" => {
                    self.director.soft = !self.director.soft;
                    let on = self.director.soft;
                    self.say(if on { "Mode doux activé" } else { "Mode doux désactivé" });
                }
                "f" => {
                    if let Some(s) = &self.screen {
                        let full = s.window.fullscreen().is_some();
                        s.window
                            .set_fullscreen((!full).then_some(Fullscreen::Borderless(None)));
                    }
                }
                "i" => self.show_stats = !self.show_stats,
                "h" => self.help_until = Instant::now() + Duration::from_secs(6),
                _ => {}
            },
            _ => {}
        }
    }

    fn frame(&mut self, el: &ActiveEventLoop) {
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
        if heard.block_at.elapsed() > Duration::from_millis(400) {
            features = Features { onsets: features.onsets, surges: features.surges, ..Default::default() };
        }
        let view = self.director.update(dt, &features);
        let texts = self.texts(&features, now);
        let Some(s) = &mut self.screen else { return };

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
        let Screen { renderer, egui, egui_draw, gpu, window, config, .. } = s;
        let ui = (!texts.is_empty()).then(|| {
            let input = egui.take_egui_input(window);
            let ctx = egui.egui_ctx().clone();
            let mut out = ctx.run_ui(input, |ui| overlay(ui.ctx(), &texts));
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
        });
        renderer.render(&view, dt, &target, |enc| {
            let Some((jobs, desc, _)) = &ui else { return };
            egui_draw.update_buffers(&gpu.device, &gpu.queue, enc, jobs, desc);
            let mut pass = enc
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("interface"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &target,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                })
                .forget_lifetime();
            egui_draw.render(&mut pass, jobs, desc);
        });
        if let Some((_, _, free)) = ui {
            free.iter().for_each(|id| egui_draw.free_texture(id));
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
        st.late += (real > 1.5 / s.refresh) as u32;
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
                st.worst, renderer.gpu_ms, renderer.adapt.scale * 100.0,
                if features.presence > 0.5 { "musique" } else { "silence" }, features.bpm,
            );
            if let Some(f) = &mut st.file {
                let _ = writeln!(
                    f, "{age:.0},{ips:.1},{:.1},{},{:.2},{:.3},{lag:.1},{:.1},{kind},{:.1},{:.2}",
                    st.worst, st.late, renderer.gpu_ms, renderer.adapt.scale, ram_mb(), features.bpm,
                    features.volume,
                );
            }
            (st.since, st.frames, st.worst, st.late) = (Instant::now(), 0, 0.0, 0);
            st.lags.clear();
        }
        let show = now < self.help_until;
        if show != self.cursor {
            self.cursor = show;
            window.set_cursor_visible(show);
        }
        if self.opt.secs.is_some_and(|d| age > d) {
            el.exit();
        }
    }

    /// Textes à afficher : (emplacement, contenu, opacité).
    fn texts(&self, f: &Features, now: Instant) -> Vec<(egui::Align2, String, f32)> {
        let mut v = vec![];
        let left = |t: Instant| (t.saturating_duration_since(now).as_secs_f32() / 0.6).min(1.0);
        let a = left(self.help_until);
        if a > 0.0 {
            let sound = match &self.source {
                None => "Son indisponible".into(),
                Some(s) if f.presence > 0.5 => format!("{} : reçu", s.label()),
                Some(s) => format!("{} : silence", s.label()),
            };
            v.push((
                egui::Align2::CENTER_BOTTOM,
                format!("Tab  2D / 3D     Espace  autre fractale     P  palette     C  couleurs évolutives\nD  mode doux     F  plein écran     I  mesures     Échap  quitter\n{sound}"),
                a,
            ));
        }
        let a = left(self.note.1);
        if a > 0.0 {
            v.push((egui::Align2::CENTER_TOP, self.note.0.clone(), a));
        }
        if self.show_stats && !self.stats.line.is_empty() {
            v.push((egui::Align2::LEFT_TOP, self.stats.line.clone(), 1.0));
        }
        v
    }
}

fn overlay(ctx: &egui::Context, texts: &[(egui::Align2, String, f32)]) {
    for (i, (align, text, alpha)) in texts.iter().enumerate() {
        let y = if align.y() == egui::Align::Max { -28.0 } else { 24.0 };
        let x = if align.x() == egui::Align::Min { 24.0 } else { 0.0 };
        egui::Area::new(egui::Id::unique(("texte", i)))
            .anchor(*align, [x, y])
            .interactable(false)
            .show(ctx, |ui| {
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
                        job.halign =
                            if x > 0.0 { egui::Align::Min } else { egui::Align::Center };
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

fn ram_mb() -> f32 {
    std::fs::read_to_string("/proc/self/statm")
        .ok()
        .and_then(|s| s.split(' ').nth(1)?.parse::<f32>().ok())
        .map_or(0.0, |pages| pages * 4096.0 / 1e6)
}

impl Screen {
    /// Cale l'objectif d'images/s sur l'écran où se trouve la fenêtre.
    fn follow_monitor(&mut self) {
        if let Some(hz) = self.window.current_monitor().and_then(|m| m.refresh_rate_millihertz()) {
            self.refresh = (hz as f32 / 1000.0).clamp(30.0, 500.0);
        }
        self.renderer.adapt.budget_ms = 1000.0 / self.refresh * 0.75;
        // Jamais moins de ~900 lignes calculées, sauf fenêtre plus petite.
        self.renderer.adapt.min = (900.0 / self.config.height as f32).clamp(0.4, 1.0);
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

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if let Some(s) = &mut self.screen {
            let _ = s.egui.on_window_event(&s.window, &event);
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
                    s.renderer.resize([size.width, size.height]);
                    s.follow_monitor();
                }
            }
            WindowEvent::Moved(_) => {
                if let Some(s) = &mut self.screen {
                    s.follow_monitor();
                }
            }
            // `is_synthetic` : frappe recréée par le système quand la fenêtre prend le focus.
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. }
                if event.state == ElementState::Pressed && !event.repeat =>
            {
                self.key(&event.logical_key, el)
            }
            WindowEvent::CursorMoved { .. } => {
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
    if let Some(e) = app.error {
        eprintln!("PsyWave ne peut pas démarrer. {e}");
        std::process::exit(1);
    }
}
