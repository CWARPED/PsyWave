//! Programmes de la carte graphique et forme de leurs entrées.
use super::HDR;
use super::shaders::{self, Program};
use super::targets::has_buffers;
use wgpu::{BindGroupLayout, BindGroupLayoutEntry, BindingType, RenderPipeline, ShaderModule};

/// Passages d'un programme de scène.
pub struct Scene {
    /// Éclaireur, distance, ombres. Aucun en 2D.
    pub before: Vec<RenderPipeline>,
    pub last: RenderPipeline,
}

/// Forme des entrées de chaque famille de passages.
pub struct Layouts {
    pub scene: BindGroupLayout,
    pub resolve: BindGroupLayout,
    pub post: BindGroupLayout,
}

pub struct Pipelines {
    /// Même ordre que `Program::ALL`.
    pub scenes: Vec<Scene>,
    pub resolve: RenderPipeline,
    pub blend: RenderPipeline,
    pub down: RenderPipeline,
    pub up: RenderPipeline,
    pub meter: RenderPipeline,
    pub last: RenderPipeline,
}

fn entry(binding: u32, ty: BindingType) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty, count: None }
}
fn uniform(n: u32) -> BindGroupLayoutEntry {
    let ty = wgpu::BufferBindingType::Uniform;
    entry(n, BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None })
}
fn texture(n: u32, filterable: bool) -> BindGroupLayoutEntry {
    let ty = BindingType::Texture {
        sample_type: wgpu::TextureSampleType::Float { filterable },
        view_dimension: wgpu::TextureViewDimension::D2,
        multisampled: false,
    };
    entry(n, ty)
}
fn sampler(n: u32) -> BindGroupLayoutEntry {
    entry(n, BindingType::Sampler(wgpu::SamplerBindingType::Filtering))
}
/// Trajectoire 2D : tampon, ou texture en WebGL.
fn trajectory(n: u32, buffers: bool) -> BindGroupLayoutEntry {
    if !buffers {
        return texture(n, false);
    }
    let ty = wgpu::BufferBindingType::Storage { read_only: true };
    entry(n, BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None })
}

impl Layouts {
    pub fn new(device: &wgpu::Device) -> Self {
        let layout = |label, entries: &[BindGroupLayoutEntry]| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some(label), entries })
        };
        let tex = |n| texture(n, true);
        let path = trajectory(1, has_buffers(device));
        Self {
            scene: layout("scene", &[uniform(0), path, tex(2), tex(3), tex(4)]),
            resolve: layout("lissage", &[uniform(0), tex(1), tex(2), sampler(3)]),
            post: layout("finition", &[uniform(0), tex(1), tex(2), tex(3), sampler(4)]),
        }
    }
}

fn module(device: &wgpu::Device, label: &str, source: String) -> ShaderModule {
    let desc = wgpu::ShaderModuleDescriptor { label: Some(label), source: wgpu::ShaderSource::Wgsl(source.into()) };
    // Les accès mémoire restent contrôlés : mesuré, cela ne coûte rien.
    let checks = wgpu::ShaderRuntimeChecks { bounds_checks: true, ..wgpu::ShaderRuntimeChecks::unchecked() };
    // SAFETY : seule la protection contre les boucles sans fin est retirée (3 % de gagné, 6 %
    // au plus). Ces programmes sont les nôtres, et le test `toutes_les_boucles_ont_une_fin`
    // vérifie que chaque boucle compte ses tours.
    unsafe { device.create_shader_module_trusted(desc, checks) }
}

fn pipeline(
    device: &wgpu::Device,
    label: &str,
    layout: &BindGroupLayout,
    module: &ShaderModule,
    entry: &str,
    format: wgpu::TextureFormat,
) -> RenderPipeline {
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(entry),
            compilation_options: Default::default(),
            targets: &[Some(format.into())],
        }),
        multiview_mask: None,
        cache: None,
    })
}

impl Pipelines {
    /// `format` : celui de l'image finale.
    pub fn new(device: &wgpu::Device, layouts: &Layouts, format: wgpu::TextureFormat) -> Self {
        let buffers = has_buffers(device);
        let scene = |p: Program| {
            let m = module(device, p.name(), p.source(buffers));
            let pass = |entry| pipeline(device, p.name(), &layouts.scene, &m, entry, HDR);
            let before: &[_] = if p.solid() { &["ahead", "trace", "dim"] } else { &[] };
            Scene { before: before.iter().map(|e| pass(e)).collect(), last: pass("fs") }
        };
        let resolve = module(device, "lissage", shaders::resolve());
        let post = module(device, "finition", shaders::post());
        let finish = |label, entry, format| pipeline(device, label, &layouts.post, &post, entry, format);
        Self {
            scenes: Program::ALL.map(scene).into(),
            resolve: pipeline(device, "lissage", &layouts.resolve, &resolve, "fs", HDR),
            blend: finish("fondu", "blend", HDR),
            down: finish("halo-", "down", HDR),
            up: finish("halo+", "up", HDR),
            meter: finish("limiteur", "meter", HDR),
            last: finish("finale", "final_pass", format),
        }
    }
}
