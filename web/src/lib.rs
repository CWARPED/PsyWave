//! PsyWave dans le navigateur. Mêmes scènes, analyse et rendu que l'appli PC ; la page
//! (`page/`) fournit le son, les boutons et le rythme des images.
#![cfg(target_arch = "wasm32")]
use psywave::analysis::{Analyzer, Features};
use psywave::pad::Pad;
use psywave::render::{Gpu, Renderer};
use psywave::scene::flight::{self, FORMULAS, Plan};
use psywave::scene::palette::PALETTES;
use psywave::scene::{Director, Kind, Rng};
use psywave::settings::Settings;
use std::sync::mpsc::{SyncSender, TrySendError, sync_channel};
use wasm_bindgen::prelude::*;

#[wasm_bindgen(start)]
fn start() {
    console_error_panic_hook::set_once();
    let _ = console_log::init_with_level(log::Level::Warn);
}

/// Cherche les destinations 2D, dans un fil à part (Web Worker) : c'est long.
#[wasm_bindgen]
pub struct Scout {
    rng: Rng,
    id: u64,
}
#[wasm_bindgen]
impl Scout {
    #[wasm_bindgen(constructor)]
    pub fn new(seed: f64) -> Self {
        Self { rng: Rng::new(seed as u64 ^ 0xA5A5), id: 0 }
    }
    pub fn search(&mut self, which: usize) -> Option<Vec<f64>> {
        self.id += 1;
        flight::search(&mut self.rng, self.id, which).map(|p| p.pack())
    }
}

#[wasm_bindgen]
pub struct App {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    gpu: Gpu,
    renderer: Renderer,
    director: Director,
    analyzer: Analyzer,
    settings: Settings,
    ready: Vec<SyncSender<Plan>>,
    stock: [Option<Plan>; FORMULAS],
    now: f64,
    heard_at: f64,
    dt: f32,
    debt: f32,
    refresh: f32,
    since: f64,
    frames: u32,
    late: u32,
    worst: f32,
    line: String,
}

#[wasm_bindgen]
impl App {
    /// `webgl` : se passer de WebGPU même s'il est là.
    pub async fn open(
        canvas: web_sys::HtmlCanvasElement,
        seed: f64,
        first: usize,
        webgl: bool,
    ) -> Result<App, JsError> {
        let size = [canvas.width().max(1), canvas.height().max(1)];
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = wgpu::Backends::GL;
        if !webgl {
            desc.backends |= wgpu::Backends::BROWSER_WEBGPU;
        }
        let instance = wgpu::util::new_instance_with_webgpu_detection(desc).await;
        let surface = instance.create_surface(wgpu::SurfaceTarget::Canvas(canvas))?;
        let gpu = Gpu::request(instance, Some(&surface)).await.map_err(|e| JsError::new(&e))?;
        let caps = surface.get_capabilities(&gpu.adapter);
        use wgpu::TextureFormat::{Bgra8Unorm, Rgba8Unorm};
        let format = *caps
            .formats
            .iter()
            .find(|f| matches!(f, Bgra8Unorm | Rgba8Unorm))
            .ok_or(JsError::new("Aucun format d'affichage"))?;
        let mut config =
            surface.get_default_config(&gpu.adapter, size[0], size[1]).ok_or(JsError::new("Affichage incompatible"))?;
        config.format = format;
        surface.configure(&gpu.device, &config);
        let renderer = Renderer::new(&gpu, format, size);
        let (ready, plans) = (0..FORMULAS).map(|_| sync_channel(1)).unzip();
        let first = Kind::ALL[first % Kind::ALL.len()];
        let mut director = Director::with_plans(seed as u64, first, plans);
        director.show(first);
        Ok(App {
            surface,
            config,
            gpu,
            renderer,
            director,
            analyzer: Analyzer::new(),
            settings: Settings::default(),
            ready,
            stock: Default::default(),
            now: 0.0,
            heard_at: -1e9,
            dt: 1.0 / 60.0,
            debt: 0.0,
            refresh: 60.0,
            since: 0.0,
            frames: 0,
            late: 0,
            worst: 0.0,
            line: String::new(),
        })
    }

    pub fn backend(&self) -> String {
        let i = self.gpu.adapter.get_info();
        format!("{} {}", if i.backend == wgpu::Backend::Gl { "WebGL2" } else { "WebGPU" }, i.name)
    }

    pub fn resize(&mut self, w: u32, h: u32) {
        let max = self.gpu.device.limits().max_texture_dimension_2d;
        (self.config.width, self.config.height) = (w.clamp(1, max), h.clamp(1, max));
        self.surface.configure(&self.gpu.device, &self.config);
        self.renderer.resize([self.config.width, self.config.height]);
        self.pace(self.refresh);
    }
    /// Images par seconde de l'écran.
    pub fn pace(&mut self, hz: f32) {
        self.refresh = hz.clamp(30.0, 500.0);
        self.renderer.adapt.budget_ms = 1000.0 / self.refresh * 0.75;
        self.renderer.adapt.min = (720.0 / self.config.height as f32).clamp(0.3, 1.0);
    }

    /// Son mono à 48 kHz.
    pub fn hear(&mut self, samples: &[f32]) {
        self.analyzer.push(samples, |_| {});
        self.heard_at = self.now;
    }
    /// Nouvelle source. Les compteurs se poursuivent : pas de faux kick.
    pub fn listen(&mut self, mic: bool) {
        self.analyzer = Analyzer::resume(&self.analyzer.features(), mic);
    }

    /// Formule 2D dont il faut chercher une destination, ou -1.
    pub fn wants(&self) -> i32 {
        let lead = self.director.kind() as usize;
        (0..FORMULAS).map(|k| (k + lead) % FORMULAS).find(|k| self.stock[*k].is_none()).map_or(-1, |k| k as i32)
    }
    pub fn plan(&mut self, which: usize, data: &[f64]) {
        self.stock[which] = Plan::unpack(data);
    }

    pub fn frame(&mut self, now_ms: f64) {
        for (slot, tx) in self.stock.iter_mut().zip(&self.ready) {
            if let Some(p) = slot.take()
                && let Err(TrySendError::Full(p)) = tx.try_send(p)
            {
                *slot = Some(p);
            }
        }
        let real = ((now_ms - self.now) / 1e3).clamp(0.0, 1.0) as f32;
        self.now = now_ms;
        // Même lissage de la durée d'image que l'appli PC.
        self.debt += real.min(0.25);
        self.dt += (real.min(0.1) - self.dt) * 0.1;
        let dt = (self.dt + 0.1 * (self.debt - self.dt)).clamp(0.0, 0.1);
        self.debt -= dt;

        let mut f = self.analyzer.features();
        if now_ms - self.heard_at > 400.0 {
            f = Features { onsets: f.onsets, kicks: f.kicks, surges: f.surges, ..Default::default() };
        }
        let view = self.director.update(dt, &f);

        use wgpu::CurrentSurfaceTexture as T;
        let (T::Success(tex) | T::Suboptimal(tex)) = self.surface.get_current_texture() else {
            self.surface.configure(&self.gpu.device, &self.config);
            return;
        };
        let target = tex.texture.create_view(&Default::default());
        self.renderer.render(&view, dt, &target, |_| {});
        self.gpu.queue.present(tex);
        self.measure(real, &f);
    }

    fn measure(&mut self, real: f32, f: &Features) {
        self.frames += 1;
        self.worst = self.worst.max(real * 1e3);
        self.late += (real > 1.5 / self.refresh) as u32;
        let span = ((self.now - self.since) / 1e3) as f32;
        if span < 1.0 {
            return;
        }
        let fps = self.frames as f32 / span;
        let late = self.late as f32 / self.frames as f32;
        let r = &mut self.renderer;
        // Plus de deux secondes : onglet caché, la mesure ne veut rien dire.
        if span < 2.0 {
            if r.timed() { r.adapt.pacing(fps, late) } else { r.adapt.blind(late) }
        }
        self.line = format!(
            "{fps:.0} images/s · pire {:.0} ms · carte {:.1} ms · rendu {:.0} % de {}x{} · {} · {} · {:.0} BPM",
            self.worst,
            r.gpu_ms,
            r.adapt.scale * 100.0,
            self.config.width,
            self.config.height,
            self.director.kind().name(),
            if f.presence > 0.5 { "musique" } else { "silence" },
            f.bpm,
        );
        (self.since, self.frames, self.late, self.worst) = (self.now, 0, 0, 0.0);
    }
    pub fn stats(&self) -> String {
        self.line.clone()
    }
    pub fn hears(&self) -> bool {
        self.now - self.heard_at < 400.0 && self.analyzer.features().presence > 0.5
    }

    pub fn kind(&self) -> usize {
        self.director.kind() as usize
    }
    pub fn solid(&self) -> bool {
        self.director.solid()
    }
    pub fn show(&mut self, kind: usize) {
        self.director.show(Kind::ALL[kind % Kind::ALL.len()]);
    }
    pub fn next(&mut self) -> String {
        self.director.next().name().into()
    }
    pub fn set_solid(&mut self, solid: bool) {
        self.director.set_mode(solid);
    }
    pub fn dive_again(&mut self) {
        self.director.dive_again();
    }
    /// `false` : aucune plongée avant celle-ci.
    pub fn dive_back(&mut self) -> bool {
        self.director.dive_back()
    }
    /// Direction demandée, de -1 à 1 : droite et haut.
    pub fn steer(&mut self, x: f32, y: f32) {
        self.director.pilot.steer = [x, y];
    }
    /// Prend ou rend les commandes.
    pub fn set_manual(&mut self, on: bool) {
        self.director.set_manual(on);
    }
    pub fn manual(&self) -> bool {
        self.director.manual()
    }
    /// Touches de vol, de -1 à 1.
    pub fn fly(&mut self, side: f32, ahead: f32, x: f32, y: f32, roll: f32) {
        let h = &mut self.director.hand;
        (h.go, h.turn, h.roll) = ([side, 0.0, ahead], [x, y], roll);
    }
    /// Glissement sur l'image, en demi-hauteurs d'écran, vers la droite et le haut.
    pub fn drag(&mut self, x: f32, y: f32) {
        let d = &mut self.director.hand.drag;
        *d = [d[0] + x, d[1] + y];
    }
    /// Souris prise, comme dans un jeu : déplacement en points.
    pub fn look(&mut self, x: f32, y: f32) {
        let k = 0.0022 * self.settings.mouse;
        self.drag(x * k, if self.settings.invert { y * k } else { -y * k });
    }
    /// Manette en disposition standard ; renvoie les raccourcis demandés, séparés par des virgules.
    pub fn pad(&mut self, axes: &[f32], pulls: &[f32], buttons: u32) -> String {
        let [x, y, u, v] = std::array::from_fn(|i| axes.get(i).copied().unwrap_or(0.0));
        let pull = std::array::from_fn(|i| pulls.get(i).copied().unwrap_or(0.0));
        let pad = Pad { left: [x, -y], right: [u, -v], pull, buttons }.tidy();
        let orders = pad.orders(self.director.pad.buttons);
        self.director.pad = pad;
        orders.join(",")
    }
    /// Zoom d'une carte 2D sur un point de l'écran.
    pub fn zoom(&mut self, notches: f32, x: f32, y: f32) {
        self.director.hand.zoom += notches;
        self.director.hand.aim = [x, y];
    }
    /// Change la vitesse de vol ; renvoie la nouvelle.
    pub fn hurry(&mut self, notches: f32) -> f32 {
        let h = &mut self.director.hand;
        h.speed = (h.speed * 1.15f32.powf(notches)).clamp(0.1, 4.0);
        h.speed
    }
    pub fn face(&mut self) {
        self.director.hand.face = true;
    }
    /// Vrai si l'on ne voit plus que du vide.
    pub fn lost(&self) -> bool {
        self.director.eye().is_some_and(|e| e.1)
    }
    /// Résolution calculée en ce moment, de 0 à 1.
    pub fn scale(&self) -> f32 {
        self.renderer.adapt.scale
    }
    /// Secondes avant le prochain changement, ou -1.
    pub fn remaining(&self) -> f32 {
        self.director.remaining().unwrap_or(-1.0)
    }

    /// Mêmes réglages et même texte que le fichier de l'appli PC. Une valeur fausse est ignorée.
    pub fn configure(&mut self, text: &str) {
        let s = Settings::parse(text);
        let d = &mut self.director;
        if s.palette != self.settings.palette {
            d.set_palette(s.palette);
        }
        d.cycle = s.cycle;
        d.pilot.speed = s.speed;
        d.invert = s.invert;
        (d.evolve, d.palette_secs, d.intensity, d.soft) = (s.evolve, s.palette_secs, s.intensity, s.soft);
        d.drift = s.drift;
        let r = &mut self.renderer;
        r.quality = s.quality();
        r.adapt.enabled = s.auto_scale;
        if !s.auto_scale {
            r.adapt.scale = s.scale;
        }
        self.settings = s;
    }
    pub fn settings(&mut self) -> String {
        self.settings.palette = self.director.palette_index();
        self.settings.solid = self.director.solid();
        self.settings.to_text()
    }
}

/// Noms internes des fractales, pour `fractales_exclues`.
#[wasm_bindgen]
pub fn codes() -> Vec<String> {
    Kind::ALL.iter().map(|k| format!("{k:?}")).collect()
}
#[wasm_bindgen]
pub fn palettes() -> Vec<String> {
    PALETTES.iter().map(|p| p.name.to_string()).collect()
}
#[wasm_bindgen]
pub fn defaults() -> String {
    Settings::default().to_text()
}
/// Noms des fractales, les 2D d'abord.
#[wasm_bindgen]
pub fn names() -> Vec<String> {
    Kind::ALL.iter().map(|k| k.name().to_string()).collect()
}
#[wasm_bindgen]
pub fn first_solid() -> usize {
    Kind::ALL.iter().position(|k| k.solid()).unwrap_or(0)
}
