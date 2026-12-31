//! Images de travail du rendu, et ce que chaque passage lit.
use super::pipelines::Layouts;
use super::shaders::{ORBIT_ROW, TILE};
use super::{HDR, LayerUniform, Quality};
use crate::scene::{LayerView, View};
use wgpu::BindingResource::{self, Sampler, TextureView as Tex};
use wgpu::{BindGroup, TextureView};

const ORBIT_MAX: usize = 128 * ORBIT_ROW;
/// Niveaux du halo.
const MIPS: usize = 6;

enum Orbit {
    Buffer(wgpu::Buffer),
    Texture(wgpu::Texture, TextureView),
}
impl Orbit {
    fn new(device: &wgpu::Device) -> Self {
        if has_buffers(device) {
            return Orbit::Buffer(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("trajectoire"),
                size: ORBIT_MAX as u64 * 8,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        let size = [ORBIT_ROW as u32, ORBIT_MAX.div_ceil(ORBIT_ROW) as u32];
        let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
        let texture = texture(device, "trajectoire", size, wgpu::TextureFormat::Rg32Float, usage);
        let view = texture.create_view(&Default::default());
        Orbit::Texture(texture, view)
    }
    fn binding(&self) -> BindingResource<'_> {
        match self {
            Orbit::Buffer(b) => b.as_entire_binding(),
            Orbit::Texture(_, view) => BindingResource::TextureView(view),
        }
    }
    fn write(&self, queue: &wgpu::Queue, orbit: &[[f64; 2]]) {
        let mut o: Vec<[f32; 2]> = orbit.iter().take(ORBIT_MAX).map(|z| z.map(|v| v as f32)).collect();
        match self {
            Orbit::Buffer(b) => queue.write_buffer(b, 0, bytemuck::cast_slice(&o)),
            Orbit::Texture(t, _) => {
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
}

pub fn has_buffers(device: &wgpu::Device) -> bool {
    device.limits().max_storage_buffers_per_shader_stage > 0
}

/// Ce que toutes les couches partagent pour une image.
pub struct Frame {
    /// Taille calculée, puis taille affichée.
    pub res: [f32; 2],
    pub out: [f32; 2],
    /// Décalage de l'image, en fraction de pixel.
    pub jitter: [f32; 2],
    pub quality: Quality,
}

/// Images et entrées d'une couche.
pub struct Slot {
    pub uniform: wgpu::Buffer,
    orbit: Orbit,
    /// Pour le rendu final, puis pour chaque passage préparatoire.
    pub scene_bg: [BindGroup; 4],
    pub raw: TextureView,
    /// Résultats des passages préparatoires, et pixels couverts par un point.
    pub prep: [(TextureView, f32); 3],
    pub hist: [TextureView; 2],
    pub resolve_bg: [BindGroup; 2],
    serial: u64,
    plan: u64,
    fresh: bool,
}

/// Toutes les images de travail, à refaire quand la taille change.
pub struct Targets {
    pub size: [u32; 2],
    pub slots: [Slot; 2],
    /// [image paire/impaire de l'historique]
    pub blend_bg: [BindGroup; 2],
    pub blended: TextureView,
    pub down: Vec<(TextureView, BindGroup)>,
    pub up: Vec<(TextureView, BindGroup)>,
    pub meter: [TextureView; 2],
    pub meter_bg: [BindGroup; 2],
    pub final_bg: [BindGroup; 2],
}

fn texture(
    device: &wgpu::Device,
    label: &str,
    [width, height]: [u32; 2],
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}
/// Image de travail : on y dessine, puis on la relit.
fn canvas(device: &wgpu::Device, label: &str, size: [u32; 2]) -> TextureView {
    let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
    texture(device, label, size, HDR, usage).create_view(&Default::default())
}
/// Entrées d'un passage, numérotées dans l'ordre.
fn group(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, entries: &[BindingResource]) -> BindGroup {
    let entries: Vec<_> =
        (0..).zip(entries).map(|(binding, r)| wgpu::BindGroupEntry { binding, resource: r.clone() }).collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout, entries: &entries })
}

impl Slot {
    fn new(device: &wgpu::Device, layouts: &Layouts, sampler: &wgpu::Sampler, size: [u32; 2]) -> Self {
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("couche"),
            size: size_of::<LayerUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let orbit = Orbit::new(device);
        let raw = canvas(device, "scene", size);
        let prep = [TILE, 1, 2].map(|b| (canvas(device, "préparation", size.map(|v| v.div_ceil(b))), b as f32));
        let none = canvas(device, "vide", [1, 1]);
        let hist = [canvas(device, "historique", size), canvas(device, "historique", size)];
        // Un passage ne peut pas relire ce qu'il écrit : il ne voit que les précédents.
        let scene = |seen: usize| {
            let t = |i: usize| Tex(if i < seen { &prep[i].0 } else { &none });
            group(device, &layouts.scene, &[uniform.as_entire_binding(), orbit.binding(), t(0), t(1), t(2)])
        };
        // L'image n écrit dans hist[n%2] et relit l'autre.
        let resolve = |old: usize| {
            let entries = [uniform.as_entire_binding(), Tex(&raw), Tex(&hist[old]), Sampler(sampler)];
            group(device, &layouts.resolve, &entries)
        };
        Slot {
            scene_bg: [scene(3), scene(0), scene(1), scene(2)],
            resolve_bg: [resolve(1), resolve(0)],
            uniform,
            orbit,
            raw,
            prep,
            hist,
            serial: 0,
            plan: 0,
            fresh: true,
        }
    }

    /// Envoie à la carte ce qui change à chaque image.
    pub fn prepare(&mut self, queue: &wgpu::Queue, l: &LayerView, view: &View, f: &Frame) {
        if self.serial != l.serial {
            self.serial = l.serial;
            self.fresh = true;
        }
        if let Some(p) = &l.plan
            && self.plan != p.id
        {
            self.plan = p.id;
            self.orbit.write(queue, &p.orbit);
        }
        let full = |s: [f32; 2]| [s[0], s[1], 1.0 / s[0], 1.0 / s[1]];
        let rgb = |c: [f32; 3]| [c[0], c[1], c[2], 0.0];
        queue.write_buffer(
            &self.uniform,
            0,
            bytemuck::bytes_of(&LayerUniform {
                res: full(f.res),
                jitter: [f.jitter[0], f.jitter[1], view.time, !self.fresh as u8 as f32],
                music: view.music.map(|v| v * f.quality.calm()),
                color: [l.color_offset, l.kind.solid() as u8 as f32, f.quality.detail, f.quality.shadows as u8 as f32],
                out_res: full(f.out),
                pal: view.palette.stops.map(rgb),
                glow: rgb(view.palette.glow),
                p: l.params,
            }),
        );
        self.fresh = false;
    }
}

impl Targets {
    pub fn new(
        device: &wgpu::Device,
        layouts: &Layouts,
        post: &wgpu::Buffer,
        sampler: &wgpu::Sampler,
        size: [u32; 2],
    ) -> Self {
        let slots = [0, 1].map(|_| Slot::new(device, layouts, sampler, size));
        let dummy = canvas(device, "vide", [1, 1]);
        let finish = |a: &TextureView, b: &TextureView, c: &TextureView| {
            let entries = [post.as_entire_binding(), Tex(a), Tex(b), Tex(c), Sampler(sampler)];
            group(device, &layouts.post, &entries)
        };
        let blended = canvas(device, "fondu", size);
        // Halo : on réduit de moitié plusieurs fois, puis on remonte en ajoutant chaque niveau.
        let mip = |i: usize| size.map(|v| (v >> (i + 1)).max(1));
        let mut down: Vec<(TextureView, BindGroup)> = vec![];
        for i in 0..MIPS {
            let bg = finish(down.last().map_or(&blended, |d| &d.0), &dummy, &dummy);
            down.push((canvas(device, "halo-", mip(i)), bg));
        }
        let mut up: Vec<(TextureView, BindGroup)> = vec![];
        for i in (0..MIPS - 1).rev() {
            let bg = finish(up.last().map_or(&down[MIPS - 1].0, |u| &u.0), &down[i].0, &dummy);
            up.push((canvas(device, "halo+", mip(i)), bg));
        }
        let meter = [canvas(device, "limiteur", [1, 1]), canvas(device, "limiteur", [1, 1])];
        let small = &down[MIPS - 1].0;
        let bloom = &up[MIPS - 2].0;
        Self {
            size,
            blend_bg: [0, 1].map(|i| finish(&slots[0].hist[i], &slots[1].hist[i], &dummy)),
            meter_bg: [finish(small, &meter[1], &dummy), finish(small, &meter[0], &dummy)],
            final_bg: [0, 1].map(|i| finish(&blended, bloom, &meter[i])),
            slots,
            blended,
            down,
            up,
            meter,
        }
    }
}
