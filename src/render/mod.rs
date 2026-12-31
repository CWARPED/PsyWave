//! Rendu : dessine une `View` dans une texture. Ignore tout du son.
//!
//! scène (résolution variable) -> lissage dans le temps (pleine résolution)
//! -> fondu entre scènes -> halo -> limiteur de flashs -> image finale.
pub mod adapt;
mod gpu;
mod pipelines;
mod shaders;
mod targets;
mod timer;

use crate::scene::View;
use crate::scene::slots::Params;
use adapt::Adapt;
use bytemuck::{Pod, Zeroable};
pub use gpu::Gpu;
use pipelines::{Layouts, Pipelines};
use shaders::Program;
use std::sync::mpsc;
use targets::{Frame, Targets};
use timer::{Timer, Timers};

const HDR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct LayerUniform {
    res: [f32; 4],
    jitter: [f32; 4],
    music: [f32; 4],
    color: [f32; 4],
    out_res: [f32; 4],
    pal: [[f32; 4]; 6],
    glow: [f32; 4],
    p: Params,
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PostUniform {
    res: [f32; 4],
    mixing: [f32; 4],
    fx: [f32; 4],
    misc: [f32; 4],
    look: [f32; 4],
}

/// Réglages de rendu choisis par l'utilisateur.
#[derive(Clone, Copy, Debug)]
pub struct Quality {
    /// Finesse du relief 3D : 1 = normale.
    pub detail: f32,
    pub shadows: bool,
    pub glow: f32,
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
}
impl Default for Quality {
    fn default() -> Self {
        Self { detail: 1.0, shadows: true, glow: 1.0, brightness: 1.0, contrast: 1.0, saturation: 1.0 }
    }
}

impl Quality {
    /// Une image plus lumineuse ou contrastée rend les variations plus fortes : on les réduit d'autant.
    fn calm(&self) -> f32 {
        1.0 / (self.contrast.max(1.0) * self.brightness.max(1.0).powi(2) * (1.0 + 0.3 * (self.glow - 1.0).max(0.0)))
    }
}

pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    layouts: Layouts,
    pipelines: Pipelines,
    post: wgpu::Buffer,
    sampler: wgpu::Sampler,
    targets: Targets,
    timers: Timers,
    frame: u64,
    meter_valid: bool,
    pub adapt: Adapt,
    /// Deux scènes à l'image : le temps mesuré n'est pas celui d'une seule.
    fading: bool,
    pub quality: Quality,
    /// Temps de calcul de la carte graphique pour la dernière image mesurée.
    pub gpu_ms: f32,
}

fn halton(mut i: u64, b: u64) -> f32 {
    let (mut f, mut r) = (1.0, 0.0);
    while i > 0 {
        f /= b as f32;
        r += f * (i % b) as f32;
        i /= b;
    }
    r
}

impl Renderer {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat, size: [u32; 2]) -> Self {
        let (device, queue) = (gpu.device.clone(), gpu.queue.clone());
        let layouts = Layouts::new(&device);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let post = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("finition"),
            size: size_of::<PostUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            pipelines: Pipelines::new(&device, &layouts, format),
            targets: Targets::new(&device, &layouts, &post, &sampler, size),
            timers: Timers::new(&device, &queue),
            layouts,
            post,
            sampler,
            frame: 0,
            meter_valid: false,
            adapt: Adapt::new(),
            fading: false,
            quality: Quality::default(),
            gpu_ms: 0.0,
            device,
            queue,
        }
    }

    pub fn resize(&mut self, size: [u32; 2]) {
        let size = size.map(|v| v.max(1));
        if size != self.targets.size {
            self.targets = Targets::new(&self.device, &self.layouts, &self.post, &self.sampler, size);
            self.meter_valid = false;
        }
    }
    /// Le temps de calcul de la carte est-il mesurable ici ?
    pub fn timed(&self) -> bool {
        self.timers.available()
    }
    pub fn size(&self) -> [u32; 2] {
        self.targets.size
    }

    /// `overlay` dessine l'interface par-dessus, dans la même commande.
    pub fn render(
        &mut self,
        view: &View,
        dt: f32,
        target: &wgpu::TextureView,
        overlay: impl FnOnce(&mut wgpu::CommandEncoder),
    ) {
        self.read_timers();
        let full = self.targets.size.map(|v| v as f32);
        self.fading = view.layers.iter().all(Option::is_some);
        let sizes = self.adapt.split(view.mix, self.fading).map(|s| full.map(|v| (v * s).round().max(16.0)));
        self.upload(view, dt, full, sizes);

        let timer = self.timers.free().filter(|_| view.layers.iter().any(Option::is_some));
        let mut enc = self.device.create_command_encoder(&Default::default());
        self.draw_scenes(&mut enc, view, sizes, timer);
        self.finish(&mut enc, target, timer);
        overlay(&mut enc);
        if let Some(t) = timer {
            t.resolve(&mut enc);
        }
        self.queue.submit([enc.finish()]);
        if let Some(t) = timer {
            t.listen();
        }
        self.frame += 1;
    }

    /// Envoie les paramètres de l'image à la carte.
    fn upload(&mut self, view: &View, dt: f32, out: [f32; 2], sizes: [[f32; 2]; 2]) {
        let phase = self.frame % 16 + 1;
        let jitter = [halton(phase, 2) - 0.5, halton(phase, 3) - 0.5];
        let q = self.quality;
        for ((slot, layer), res) in self.targets.slots.iter_mut().zip(&view.layers).zip(sizes) {
            if let Some(l) = layer {
                slot.prepare(&self.queue, l, view, &Frame { res, out, jitter, quality: q });
            }
        }
        let flag = |on: bool| on as u8 as f32;
        let [first, second] = view.layers.each_ref().map(|l| flag(l.is_some()));
        let post = PostUniform {
            res: [out[0], out[1], 1.0 / out[0], 1.0 / out[1]],
            mixing: [view.mix, first, second, flag(view.soft)],
            fx: [view.music[3] * q.calm(), view.ring[0], view.ring[1] * q.calm(), view.time],
            misc: [dt, flag(!self.meter_valid), q.glow, q.brightness],
            look: [q.contrast, q.saturation, view.corners, 0.0],
        };
        self.queue.write_buffer(&self.post, 0, bytemuck::bytes_of(&post));
        self.meter_valid = true;
    }

    /// Dessine chaque couche à sa résolution, puis la fusionne avec les images précédentes.
    fn draw_scenes(&self, enc: &mut wgpu::CommandEncoder, view: &View, sizes: [[f32; 2]; 2], timer: Option<&Timer>) {
        let now = (self.frame % 2) as usize;
        let mut stamp = timer.map(Timer::start);
        for ((slot, layer), [w, h]) in self.targets.slots.iter().zip(&view.layers).zip(sizes) {
            let Some(l) = layer else { continue };
            let scene = &self.pipelines.scenes[Program::of(l.kind).index()];
            for ((pipeline, (to, block)), entries) in scene.before.iter().zip(&slot.prep).zip(&slot.scene_bg[1..]) {
                let size = [(w / block).ceil(), (h / block).ceil()];
                draw(enc, to, pipeline, entries, stamp.take(), Some(size));
            }
            draw(enc, &slot.raw, &scene.last, &slot.scene_bg[0], stamp.take(), Some([w, h]));
            draw(enc, &slot.hist[now], &self.pipelines.resolve, &slot.resolve_bg[now], None, None);
        }
    }

    /// Fondu entre scènes, halo, limiteur de flashs, image finale.
    fn finish(&self, enc: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, timer: Option<&Timer>) {
        let (t, p, now) = (&self.targets, &self.pipelines, (self.frame % 2) as usize);
        draw(enc, &t.blended, &p.blend, &t.blend_bg[now], None, None);
        for (to, entries) in &t.down {
            draw(enc, to, &p.down, entries, None, None);
        }
        for (to, entries) in &t.up {
            draw(enc, to, &p.up, entries, None, None);
        }
        draw(enc, &t.meter[now], &p.meter, &t.meter_bg[now], None, None);
        draw(enc, target, &p.last, &t.final_bg[now], timer.map(Timer::stop), None);
    }

    fn read_timers(&mut self) {
        let _ = self.device.poll(wgpu::PollType::Poll);
        for ms in self.timers.collect() {
            self.gpu_ms = ms;
            self.adapt.sample(ms);
            if !self.fading {
                self.adapt.solo(ms);
            }
        }
    }

    /// Relit une image (essais et captures : attend la carte).
    pub fn read_texture(&self, tex: &wgpu::Texture) -> Vec<u8> {
        let (w, h) = (tex.width(), tex.height());
        let row = (w * 4).next_multiple_of(256);
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("capture"),
            size: (row * h) as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut enc = self.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            tex.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None },
            },
            tex.size(),
        );
        self.queue.submit([enc.finish()]);
        let (tx, rx) = mpsc::channel();
        buf.map_async(wgpu::MapMode::Read, .., move |r| drop(tx.send(r)));
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        rx.recv().unwrap().unwrap();
        let m = buf.get_mapped_range(..).unwrap();
        m.chunks(row as usize).flat_map(|l| l[..(w * 4) as usize].to_vec()).collect()
    }
}

/// Un passage plein cadre. `size` : partie de l'image à remplir, sinon toute.
fn draw(
    enc: &mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
    pipeline: &wgpu::RenderPipeline,
    entries: &wgpu::BindGroup,
    timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'_>>,
    size: Option<[f32; 2]>,
) {
    let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: None,
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
        })],
        depth_stencil_attachment: None,
        timestamp_writes,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    if let Some([w, h]) = size {
        pass.set_viewport(0.0, 0.0, w, h, 0.0, 1.0);
    }
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, entries, &[]);
    pass.draw(0..3, 0..1);
}
