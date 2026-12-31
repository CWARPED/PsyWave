//! Fenêtre et affichage : ouverture, image suivante, dessin de l'interface, captures.
use crate::{platform, ui};
use egui_wgpu::ScreenDescriptor;
use psywave::render::{Gpu, Renderer};
use psywave::scene::View;
use psywave::settings::Settings;
use std::sync::Arc;
use std::time::Duration;
use winit::event_loop::ActiveEventLoop;
use winit::window::{Fullscreen, Window};

/// Fenêtre, carte graphique et interface.
pub struct Screen {
    pub window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    pub config: wgpu::SurfaceConfiguration,
    gpu: Gpu,
    pub renderer: Renderer,
    pub egui: egui_winit::State,
    egui_draw: egui_wgpu::Renderer,
    pub refresh: f32,
    /// Limite d'images/s choisie, 0 = aucune.
    pub limit: u32,
}

/// Interface prête à dessiner.
pub struct Paint {
    jobs: Vec<egui::ClippedPrimitive>,
    desc: ScreenDescriptor,
    /// Textures à libérer une fois l'image dessinée.
    free: Vec<egui::TextureId>,
}

impl Screen {
    pub fn open(el: &ActiveEventLoop, settings: &Settings, captures: bool) -> Result<Self, String> {
        let mut attr = Window::default_attributes()
            .with_title("PsyWave")
            .with_inner_size(winit::dpi::LogicalSize::new(1280.0, 720.0));
        if settings.fullscreen {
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
        if captures {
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
            limit: settings.fps_limit,
        };
        s.follow_monitor();
        Ok(s)
    }

    /// Prochaine image à remplir ; `None` s'il n'y a rien à montrer pour l'instant.
    pub fn acquire(&mut self) -> Option<wgpu::SurfaceTexture> {
        use wgpu::CurrentSurfaceTexture as T;
        match self.surface.get_current_texture() {
            T::Success(t) | T::Suboptimal(t) => return Some(t),
            T::Outdated | T::Validation => self.surface.configure(&self.gpu.device, &self.config),
            T::Lost => match self.gpu.instance.create_surface(self.window.clone()) {
                Ok(n) => {
                    self.surface = n;
                    self.surface.configure(&self.gpu.device, &self.config);
                }
                Err(e) => log::error!("affichage perdu : {e}"),
            },
            // Fenêtre cachée : inutile de chauffer.
            T::Timeout | T::Occluded => std::thread::sleep(Duration::from_millis(30)),
        }
        None
    }

    /// Calcule l'interface. À appeler à chaque image, même vide : sinon les événements de
    /// souris s'accumuleraient.
    pub fn interface(&mut self, show: impl FnMut(&mut egui::Ui)) -> Paint {
        let input = self.egui.take_egui_input(&self.window);
        let ctx = self.egui.egui_ctx().clone();
        let mut out = ctx.run_ui(input, show);
        for (id, deltas) in &out.textures_delta.set {
            for d in deltas {
                self.egui_draw.update_texture(&self.gpu.device, &self.gpu.queue, *id, d);
            }
        }
        Paint {
            free: std::mem::take(&mut out.textures_delta.free).into_iter().collect(),
            jobs: ctx.tessellate(std::mem::take(&mut out.shapes), out.pixels_per_point),
            desc: ScreenDescriptor {
                size_in_pixels: [self.config.width, self.config.height],
                pixels_per_point: out.pixels_per_point,
            },
        }
    }

    /// Dessine la scène, puis l'interface par-dessus.
    pub fn draw(&mut self, view: &View, dt: f32, to: &wgpu::Texture, paint: &Paint) {
        let target = to.create_view(&Default::default());
        let Self { renderer, egui_draw, gpu, .. } = self;
        renderer.render(view, dt, &target, |enc| {
            if paint.jobs.is_empty() {
                return;
            }
            egui_draw.update_buffers(&gpu.device, &gpu.queue, enc, &paint.jobs, &paint.desc);
            let ops = wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store };
            let mut pass = enc
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("interface"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &target,
                        depth_slice: None,
                        resolve_target: None,
                        ops,
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                })
                .forget_lifetime();
            egui_draw.render(&mut pass, &paint.jobs, &paint.desc);
        });
        paint.free.iter().for_each(|id| egui_draw.free_texture(id));
    }

    /// Enregistre l'image en cours (essais).
    pub fn capture(&self, path: &str, image: &wgpu::Texture) {
        if !self.config.usage.contains(wgpu::TextureUsages::COPY_SRC) {
            return;
        }
        let bgr = matches!(self.config.format, wgpu::TextureFormat::Bgra8Unorm);
        save(path, self.renderer.read_texture(image), self.config.width, self.config.height, bgr);
    }

    pub fn present(&self, image: wgpu::SurfaceTexture) {
        self.window.pre_present_notify();
        self.gpu.queue.present(image);
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        (self.config.width, self.config.height) = (width, height);
        self.surface.configure(&self.gpu.device, &self.config);
        log::info!("taille {width}x{height}");
        self.renderer.resize([width, height]);
        self.follow_monitor();
    }

    /// Images par seconde visées.
    pub fn pace(&self) -> f32 {
        if self.limit > 0 { self.refresh.min(self.limit as f32) } else { self.refresh }
    }

    /// Cale l'objectif d'images/s sur l'écran où se trouve la fenêtre.
    pub fn follow_monitor(&mut self) {
        if let Some(hz) = self.window.current_monitor().and_then(|m| m.refresh_rate_millihertz()) {
            self.refresh = (hz as f32 / 1000.0).clamp(30.0, 500.0);
        }
        self.renderer.adapt.budget_ms = 1000.0 / self.pace() * 0.75;
        // Jamais moins de ~900 lignes calculées, sauf fenêtre plus petite.
        self.renderer.adapt.min = (720.0 / self.config.height as f32).clamp(0.4, 1.0);
    }
}

pub fn overlay(ctx: &egui::Context, texts: &[(egui::Align2, String, f32)]) {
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
    for p in px.as_chunks_mut::<4>().0 {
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
