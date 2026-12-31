//! Rendu : dessine une `View` dans une texture. Ignore tout du son.
//!
//! scène (résolution variable) -> lissage dans le temps (pleine résolution)
//! -> fondu entre scènes -> halo -> limiteur de flashs -> image finale.
pub mod adapt;
use crate::scene::{Kind, LayerView, PARAMS, View};
use adapt::Adapt;
use bytemuck::{Pod, Zeroable};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, mpsc};

const HDR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const ORBIT_MAX: usize = 128 * ORBIT_ROW;
/// WebGL ne sait pas lire de tampon : la trajectoire passe par une texture de cette largeur.
const ORBIT_ROW: usize = 1024;
const ORBIT_BUFFER: &str = "@group(0) @binding(1) var<storage, read> orbit: array<vec2f>;
fn orbit_at(i: u32) -> vec2f { return orbit[i]; }\n";
const ORBIT_TEXTURE: &str = "@group(0) @binding(1) var orbit: texture_2d<f32>;
fn orbit_at(i: u32) -> vec2f { return textureLoad(orbit, vec2i(i32(i & 1023u), i32(i >> 10u)), 0).xy; }\n";
const MIPS: usize = 6;
const TIMERS: usize = 5;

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
    p: [[f32; 4]; PARAMS],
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

pub struct Gpu {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}
impl Gpu {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open(
        instance: wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
    ) -> Result<Self, String> {
        pollster::block_on(Self::request(instance, surface))
    }

    pub async fn request(
        instance: wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
    ) -> Result<Self, String> {
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: surface,
                ..Default::default()
            })
            .await
            .map_err(|e| format!("Aucune carte graphique utilisable : {e}"))?;
        let base = if adapter.get_info().backend == wgpu::Backend::Gl {
            wgpu::Limits::downlevel_webgl2_defaults()
        } else {
            wgpu::Limits::default()
        };
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                required_features: adapter.features() & wgpu::Features::TIMESTAMP_QUERY,
                required_limits: wgpu::Limits {
                    max_texture_dimension_2d: adapter.limits().max_texture_dimension_2d,
                    ..base
                },
                ..Default::default()
            })
            .await
            .map_err(|e| format!("Ouverture de la carte graphique : {e}"))?;
        Ok(Self { instance, adapter, device, queue })
    }
}

enum Orbit {
    Buffer(wgpu::Buffer),
    Texture(wgpu::Texture),
}
fn has_buffers(device: &wgpu::Device) -> bool {
    device.limits().max_storage_buffers_per_shader_stage > 0
}

struct Slot {
    uniform: wgpu::Buffer,
    orbit: Orbit,
    /// Pour le rendu final, puis pour chaque passage préparatoire.
    scene_bg: [wgpu::BindGroup; 4],
    raw: wgpu::TextureView,
    /// Résultats des passages préparatoires, et pixels couverts par un point.
    prep: [(wgpu::TextureView, f32); 3],
    hist: [wgpu::TextureView; 2],
    resolve_bg: [wgpu::BindGroup; 2],
    serial: u64,
    plan: u64,
    fresh: bool,
}

struct Targets {
    size: [u32; 2],
    slots: [Slot; 2],
    /// [image paire/impaire de l'historique]
    blend_bg: [wgpu::BindGroup; 2],
    blended: wgpu::TextureView,
    down: Vec<(wgpu::TextureView, [u32; 2], wgpu::BindGroup)>,
    up: Vec<(wgpu::TextureView, wgpu::BindGroup)>,
    meter: [wgpu::TextureView; 2],
    meter_bg: [wgpu::BindGroup; 2],
    final_bg: [wgpu::BindGroup; 2],
}

struct Timer {
    set: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    read: wgpu::Buffer,
    /// 0 libre, 1 en vol, 2 lisible
    state: Arc<AtomicU8>,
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
        1.0 / (self.contrast.max(1.0)
            * self.brightness.max(1.0).powi(2)
            * (1.0 + 0.3 * (self.glow - 1.0).max(0.0)))
    }
}

pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    scene_layout: wgpu::BindGroupLayout,
    resolve_layout: wgpu::BindGroupLayout,
    post_layout: wgpu::BindGroupLayout,
    scenes: [wgpu::RenderPipeline; 13],
    /// Passages préparatoires de chaque volume (éclaireur, distance, ombres), à partir de 1.
    before: Vec<[wgpu::RenderPipeline; 3]>,
    resolve: wgpu::RenderPipeline,
    blend: wgpu::RenderPipeline,
    down: wgpu::RenderPipeline,
    up: wgpu::RenderPipeline,
    meter: wgpu::RenderPipeline,
    last: wgpu::RenderPipeline,
    post: wgpu::Buffer,
    sampler: wgpu::Sampler,
    targets: Targets,
    timers: Vec<Timer>,
    period: f32,
    frame: u64,
    meter_valid: bool,
    pub adapt: Adapt,
    /// Deux scènes à l'image : le temps mesuré n'est pas celui d'une seule.
    fading: bool,
    pub quality: Quality,
    /// Temps de calcul de la carte graphique pour la dernière image mesurée.
    pub gpu_ms: f32,
}

/// Côté d'un bloc de l'éclaireur, en pixels (`march.wgsl`).
const TILE: f32 = 8.0;

fn program(k: Kind) -> usize {
    match k {
        Kind::Mandelbrot | Kind::Julia | Kind::Ship | Kind::Tricorn => 0,
        Kind::Bulb => 1,
        Kind::Box => 2,
        Kind::Julia3d => 3,
        Kind::Sponge => 4,
        Kind::Crystal => 5,
        Kind::Octa => 6,
        Kind::Icosa | Kind::Dodeca => 7,
        Kind::Flake => 8,
        Kind::Tree => 9,
        Kind::Hybrid => 10,
        Kind::Bubbles => 11,
        Kind::Vaults => 12,
    }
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
        let device = gpu.device.clone();
        let uniform = |n| wgpu::BindGroupLayoutEntry {
            binding: n,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let tex = |n| wgpu::BindGroupLayoutEntry {
            binding: n,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let samp = |n| wgpu::BindGroupLayoutEntry {
            binding: n,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };
        let layout = |label, entries: &[wgpu::BindGroupLayoutEntry]| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(label),
                entries,
            })
        };
        let buffers = has_buffers(&device);
        let trajectory = if buffers {
            wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            }
        } else {
            wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            }
        };
        let storage = wgpu::BindGroupLayoutEntry { ty: trajectory, ..uniform(1) };
        let scene_layout = layout("scene", &[uniform(0), storage, tex(2), tex(3), tex(4)]);
        let resolve_layout = layout("lissage", &[uniform(0), tex(1), tex(2), samp(3)]);
        let post_layout = layout("finition", &[uniform(0), tex(1), tex(2), tex(3), samp(4)]);

        let common = include_str!("common.wgsl");
        let module = |label, src: String| {
            let desc = wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(src.into()),
            };
            // SAFETY : ces programmes sont les nôtres ; toutes leurs boucles ont une fin et
            // leurs indices restent dans les tableaux. Sans ces contrôles, 1 à 5 % de gagné.
            unsafe { device.create_shader_module_trusted(desc, wgpu::ShaderRuntimeChecks::unchecked()) }
        };
        let pipeline = |label, l: &wgpu::BindGroupLayout, m: &wgpu::ShaderModule, entry, format| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[Some(l)],
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: m,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: m,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::TextureFormat::into(format))],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let scene = |label, src: &str| {
            pipeline(label, &scene_layout, &module(label, format!("{common}{src}")), "fs", HDR)
        };
        let before = std::cell::RefCell::new(vec![]);
        let solid = |label, de: &str| {
            let sheet = label == "grottes";
            let m = module(label, format!("{common}const SHEET: bool = {sheet};\nvar<private> trap: vec4f;\nvar<private> weight: f32;\nvar<private> painting: bool = false;\nvar<private> fine: f32 = 1e30;\nvar<private> share: f32 = 1.0;\nvar<private> cut: f32 = 1e9;\n{de}{}", include_str!("march.wgsl")));
            before.borrow_mut().push(["ahead", "trace", "dim"].map(|e| pipeline(label, &scene_layout, &m, e, HDR)));
            pipeline(label, &scene_layout, &m, "fs", HDR)
        };
        let fold = |n: i32| {
            solid("repliée", &format!("const FOLD: i32 = {n};\n{}", include_str!("kifs.wgsl")))
        };
        let inversion = |bubbles: bool| {
            let src = include_str!("inversion.wgsl");
            solid(if bubbles { "bulles" } else { "grottes" }, &format!("const BUBBLES: bool = {bubbles};\n{src}"))
        };
        let res = module("lissage", format!("{common}{}", include_str!("resolve.wgsl")));
        let post_m = module("finition", include_str!("post.wgsl").into());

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
        let timers = if device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
            (0..TIMERS)
                .map(|_| {
                    let buf = |usage| {
                        device.create_buffer(&wgpu::BufferDescriptor {
                            label: Some("chrono"),
                            size: 16,
                            usage,
                            mapped_at_creation: false,
                        })
                    };
                    use wgpu::BufferUsages as B;
                    Timer {
                        set: device.create_query_set(&wgpu::QuerySetDescriptor {
                            label: Some("chrono"),
                            ty: wgpu::QueryType::Timestamp,
                            count: 2,
                        }),
                        resolve: buf(B::QUERY_RESOLVE | B::COPY_SRC),
                        read: buf(B::MAP_READ | B::COPY_DST),
                        state: Arc::new(AtomicU8::new(0)),
                    }
                })
                .collect()
        } else {
            vec![]
        };
        let targets = Targets::new(
            &device, size, &scene_layout, &resolve_layout, &post_layout, &post, &sampler,
        );
        Self {
            // Même ordre que `program`.
            scenes: [
                scene("formules", &format!("{}{}", if buffers { ORBIT_BUFFER } else { ORBIT_TEXTURE }, include_str!("flight.wgsl"))),
                solid("bulbe", include_str!("bulb.wgsl")),
                solid("boîte", include_str!("box.wgsl")),
                solid("julia", include_str!("julia.wgsl")),
                fold(0),
                fold(1),
                fold(2),
                fold(3),
                fold(4),
                fold(5),
                fold(6),
                inversion(true),
                inversion(false),
            ],
            before: before.into_inner(),
            resolve: pipeline("lissage", &resolve_layout, &res, "fs", HDR),
            blend: pipeline("fondu", &post_layout, &post_m, "blend", HDR),
            down: pipeline("halo-", &post_layout, &post_m, "down", HDR),
            up: pipeline("halo+", &post_layout, &post_m, "up", HDR),
            meter: pipeline("limiteur", &post_layout, &post_m, "meter", HDR),
            last: pipeline("finale", &post_layout, &post_m, "final_pass", format),
            scene_layout,
            resolve_layout,
            post_layout,
            post,
            sampler,
            targets,
            timers,
            period: gpu.queue.get_timestamp_period(),
            frame: 0,
            meter_valid: false,
            adapt: Adapt::new(),
            fading: false,
            quality: Quality::default(),
            gpu_ms: 0.0,
            queue: gpu.queue.clone(),
            device,
        }
    }

    pub fn resize(&mut self, size: [u32; 2]) {
        let size = [size[0].max(1), size[1].max(1)];
        if size != self.targets.size {
            self.targets = Targets::new(
                &self.device, size, &self.scene_layout, &self.resolve_layout, &self.post_layout,
                &self.post, &self.sampler,
            );
            self.meter_valid = false;
        }
    }
    /// Le temps de calcul de la carte est-il mesurable ici ?
    pub fn timed(&self) -> bool {
        !self.timers.is_empty()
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
        let t = &mut self.targets;
        let [w, h] = t.size;
        let both = view.layers.iter().all(Option::is_some);
        self.fading = both;
        let sizes = self.adapt.split(view.mix, both).map(|s| [w, h].map(|v| (v as f32 * s).round().max(16.0)));
        let now = (self.frame % 2) as usize;
        let phase = self.frame % 16 + 1;
        let jitter = [halton(phase, 2) - 0.5, halton(phase, 3) - 0.5];

        for ((slot, layer), size) in t.slots.iter_mut().zip(&view.layers).zip(sizes) {
            let Some(l) = layer else { continue };
            slot.prepare(&self.queue, l, view, size, [w as f32, h as f32], jitter, self.quality);
        }
        self.queue.write_buffer(
            &self.post,
            0,
            bytemuck::bytes_of(&PostUniform {
                res: [w as f32, h as f32, 1.0 / w as f32, 1.0 / h as f32],
                mixing: [
                    view.mix,
                    view.layers[0].is_some() as u8 as f32,
                    view.layers[1].is_some() as u8 as f32,
                    view.soft as u8 as f32,
                ],
                fx: [
                    view.music[3] * self.quality.calm(),
                    view.ring[0],
                    view.ring[1] * self.quality.calm(),
                    view.time,
                ],
                misc: [dt, !self.meter_valid as u8 as f32, self.quality.glow, self.quality.brightness],
                look: [self.quality.contrast, self.quality.saturation, view.corners, 0.0],
            }),
        );
        self.meter_valid = true;

        let timer = self.timers.iter().find(|t| t.state.load(Ordering::Acquire) == 0);
        let mut enc = self.device.create_command_encoder(&Default::default());
        let mut started = false;
        for ((slot, layer), [rw, rh]) in t.slots.iter().zip(&view.layers).zip(sizes) {
            let Some(l) = layer else { continue };
            let stamp = timer.filter(|_| !started).map(|t| wgpu::RenderPassTimestampWrites {
                query_set: &t.set,
                beginning_of_pass_write_index: Some(0),
                end_of_pass_write_index: None,
            });
            started = true;
            {
                let which = program(l.kind);
                let mut stamp = stamp;
                for i in 0..if which > 0 { 3 } else { 0 } {
                    let (to, block) = &slot.prep[i];
                    let mut p = begin(&mut enc, to, stamp.take());
                    p.set_viewport(0.0, 0.0, (rw / block).ceil(), (rh / block).ceil(), 0.0, 1.0);
                    p.set_pipeline(&self.before[which - 1][i]);
                    p.set_bind_group(0, &slot.scene_bg[1 + i], &[]);
                    p.draw(0..3, 0..1);
                }
                let mut p = begin(&mut enc, &slot.raw, stamp);
                p.set_viewport(0.0, 0.0, rw, rh, 0.0, 1.0);
                p.set_pipeline(&self.scenes[which]);
                p.set_bind_group(0, &slot.scene_bg[0], &[]);
                p.draw(0..3, 0..1);
            }
            draw(&mut enc, &slot.hist[now], &self.resolve, &slot.resolve_bg[now], None);
        }
        draw(&mut enc, &t.blended, &self.blend, &t.blend_bg[now], None);
        for (v, _, bg) in &t.down {
            draw(&mut enc, v, &self.down, bg, None);
        }
        for (v, bg) in &t.up {
            draw(&mut enc, v, &self.up, bg, None);
        }
        draw(&mut enc, &t.meter[now], &self.meter, &t.meter_bg[now], None);
        let stamp = timer.filter(|_| started).map(|t| wgpu::RenderPassTimestampWrites {
            query_set: &t.set,
            beginning_of_pass_write_index: None,
            end_of_pass_write_index: Some(1),
        });
        draw(&mut enc, target, &self.last, &t.final_bg[now], stamp);
        overlay(&mut enc);
        if let Some(t) = timer.filter(|_| started) {
            enc.resolve_query_set(&t.set, 0..2, &t.resolve, 0);
            enc.copy_buffer_to_buffer(&t.resolve, 0, &t.read, 0, 16);
        }
        self.queue.submit([enc.finish()]);
        if let Some(t) = timer.filter(|_| started) {
            t.state.store(1, Ordering::Release);
            let s = t.state.clone();
            t.read.map_async(wgpu::MapMode::Read, .., move |r| {
                s.store(if r.is_ok() { 2 } else { 0 }, Ordering::Release)
            });
        }
        self.frame += 1;
    }

    fn read_timers(&mut self) {
        let _ = self.device.poll(wgpu::PollType::Poll);
        for t in &self.timers {
            if t.state.load(Ordering::Acquire) != 2 {
                continue;
            }
            if let Ok(m) = t.read.get_mapped_range(..) {
                let v: [u64; 2] = bytemuck::pod_read_unaligned(&m[..16]);
                let ms = v[1].wrapping_sub(v[0]) as f32 * self.period / 1e6;
                if ms > 0.0 && ms < 2000.0 {
                    self.gpu_ms = ms;
                    self.adapt.sample(ms);
                    if !self.fading {
                        self.adapt.solo(ms);
                    }
                }
            }
            t.read.unmap();
            t.state.store(0, Ordering::Release);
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
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: None,
                },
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

fn begin<'a>(
    enc: &'a mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
    timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'_>>,
) -> wgpu::RenderPass<'a> {
    enc.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: None,
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}
fn draw(
    enc: &mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
    pipe: &wgpu::RenderPipeline,
    bg: &wgpu::BindGroup,
    stamp: Option<wgpu::RenderPassTimestampWrites<'_>>,
) {
    let mut p = begin(enc, view, stamp);
    p.set_pipeline(pipe);
    p.set_bind_group(0, bg, &[]);
    p.draw(0..3, 0..1);
}

impl Slot {
    fn prepare(
        &mut self,
        queue: &wgpu::Queue,
        l: &LayerView,
        view: &View,
        res: [f32; 2],
        out: [f32; 2],
        jitter: [f32; 2],
        quality: Quality,
    ) {
        if self.serial != l.serial {
            self.serial = l.serial;
            self.fresh = true;
        }
        if let Some(p) = &l.plan
            && self.plan != p.id
        {
            self.plan = p.id;
            let mut o: Vec<[f32; 2]> =
                p.orbit.iter().take(ORBIT_MAX).map(|z| [z[0] as f32, z[1] as f32]).collect();
            match &self.orbit {
                Orbit::Buffer(b) => queue.write_buffer(b, 0, bytemuck::cast_slice(&o)),
                Orbit::Texture(t) => {
                    o.resize(o.len().next_multiple_of(ORBIT_ROW), [0.0; 2]);
                    queue.write_texture(
                        t.as_image_copy(),
                        bytemuck::cast_slice(&o),
                        wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(ORBIT_ROW as u32 * 8),
                            rows_per_image: None,
                        },
                        wgpu::Extent3d {
                            width: ORBIT_ROW as u32,
                            height: (o.len() / ORBIT_ROW) as u32,
                            depth_or_array_layers: 1,
                        },
                    );
                }
            }
        }
        let full = |s: [f32; 2]| [s[0], s[1], 1.0 / s[0], 1.0 / s[1]];
        let rgb = |c: [f32; 3]| [c[0], c[1], c[2], 0.0];
        queue.write_buffer(
            &self.uniform,
            0,
            bytemuck::bytes_of(&LayerUniform {
                res: full(res),
                jitter: [jitter[0], jitter[1], view.time, !self.fresh as u8 as f32],
                music: view.music.map(|v| v * quality.calm()),
                color: [l.color_offset, l.kind.solid() as u8 as f32, quality.detail, quality.shadows as u8 as f32],
                out_res: full(out),
                pal: view.palette.stops.map(rgb),
                glow: rgb(view.palette.glow),
                p: l.params,
            }),
        );
        self.fresh = false;
    }
}

impl Targets {
    fn new(
        device: &wgpu::Device,
        size: [u32; 2],
        scene: &wgpu::BindGroupLayout,
        resolve: &wgpu::BindGroupLayout,
        post: &wgpu::BindGroupLayout,
        post_buf: &wgpu::Buffer,
        sampler: &wgpu::Sampler,
    ) -> Self {
        let texture = |label, [width, height]: [u32; 2]| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: HDR,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let group = |layout: &wgpu::BindGroupLayout, res: &[wgpu::BindingResource]| {
            let entries: Vec<_> = res
                .iter()
                .enumerate()
                .map(|(i, r)| wgpu::BindGroupEntry { binding: i as u32, resource: r.clone() })
                .collect();
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout,
                entries: &entries,
            })
        };
        use wgpu::BindingResource::{Sampler, TextureView as Tex};
        let slots = [0, 1].map(|_| {
            let buffer = |label, size: usize, usage| {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some(label),
                    size: size as u64,
                    usage: usage | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })
            };
            let uniform = buffer("couche", size_of::<LayerUniform>(), wgpu::BufferUsages::UNIFORM);
            let orbit = if has_buffers(device) {
                Orbit::Buffer(buffer("trajectoire", ORBIT_MAX * 8, wgpu::BufferUsages::STORAGE))
            } else {
                Orbit::Texture(device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("trajectoire"),
                    size: wgpu::Extent3d {
                        width: ORBIT_ROW as u32,
                        height: ORBIT_MAX.div_ceil(ORBIT_ROW) as u32,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rg32Float,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                }))
            };
            let orbit_view = match &orbit {
                Orbit::Texture(t) => Some(t.create_view(&Default::default())),
                Orbit::Buffer(_) => None,
            };
            let raw = texture("scene", size);
            let prep = [TILE, 1.0, 2.0].map(|b| (texture("préparation", size.map(|v| v.div_ceil(b as u32))), b));
            let none = texture("vide", [1, 1]);
            let hist = [texture("historique", size), texture("historique", size)];
            let u = || uniform.as_entire_binding();
            let path = || match (&orbit, &orbit_view) {
                (_, Some(v)) => Tex(v),
                (Orbit::Buffer(b), _) => b.as_entire_binding(),
                _ => unreachable!(),
            };
            // Un passage ne peut pas relire ce qu'il écrit : il ne voit que les précédents.
            let bg = |seen: usize| {
                let t = |i: usize| Tex(if i < seen { &prep[i].0 } else { &none });
                group(scene, &[u(), path(), t(0), t(1), t(2)])
            };
            // L'image n écrit dans hist[n%2] et relit l'autre.
            let r = |old: usize| group(resolve, &[u(), Tex(&raw), Tex(&hist[old]), Sampler(sampler)]);
            Slot {
                scene_bg: [bg(3), bg(0), bg(1), bg(2)],
                resolve_bg: [r(1), r(0)],
                uniform,
                orbit,
                raw,
                prep,
                hist,
                serial: 0,
                plan: 0,
                fresh: true,
            }
        });
        let dummy = texture("vide", [1, 1]);
        let pg = |a: &wgpu::TextureView, b: &wgpu::TextureView, c: &wgpu::TextureView| {
            group(post, &[post_buf.as_entire_binding(), Tex(a), Tex(b), Tex(c), Sampler(sampler)])
        };
        let blended = texture("fondu", size);
        let mut down: Vec<(wgpu::TextureView, [u32; 2], wgpu::BindGroup)> = vec![];
        for i in 0..MIPS {
            let s = [(size[0] >> (i + 1)).max(1), (size[1] >> (i + 1)).max(1)];
            let bg = pg(down.last().map_or(&blended, |d| &d.0), &dummy, &dummy);
            down.push((texture("halo-", s), s, bg));
        }
        let mut up: Vec<(wgpu::TextureView, wgpu::BindGroup)> = vec![];
        for i in (0..MIPS - 1).rev() {
            let bg = pg(up.last().map_or(&down[MIPS - 1].0, |u| &u.0), &down[i].0, &dummy);
            up.push((texture("halo+", down[i].1), bg));
        }
        let meter = [texture("limiteur", [1, 1]), texture("limiteur", [1, 1])];
        let small = &down[MIPS - 1].0;
        let bloom = &up[MIPS - 2].0;
        Self {
            size,
            blend_bg: [0, 1].map(|i| pg(&slots[0].hist[i], &slots[1].hist[i], &dummy)),
            meter_bg: [pg(small, &meter[1], &dummy), pg(small, &meter[0], &dummy)],
            final_bg: [0, 1].map(|i| pg(&blended, bloom, &meter[i])),
            slots,
            blended,
            down,
            up,
            meter,
        }
    }
}
