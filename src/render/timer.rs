//! Temps de calcul de la carte graphique, relu quelques images plus tard sans l'attendre.
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

const COUNT: usize = 5;
const FREE: u8 = 0;
const RUNNING: u8 = 1;
const READY: u8 = 2;

pub struct Timer {
    set: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    read: wgpu::Buffer,
    state: Arc<AtomicU8>,
}

pub struct Timers {
    all: Vec<Timer>,
    /// Durée d'une unité de mesure, en nanosecondes.
    period: f32,
}

impl Timers {
    /// Vide si la carte ne sait pas se chronométrer.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let buffer = |usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("chrono"),
                size: 16,
                usage,
                mapped_at_creation: false,
            })
        };
        use wgpu::BufferUsages as B;
        let timer = |_| Timer {
            set: device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("chrono"),
                ty: wgpu::QueryType::Timestamp,
                count: 2,
            }),
            resolve: buffer(B::QUERY_RESOLVE | B::COPY_SRC),
            read: buffer(B::MAP_READ | B::COPY_DST),
            state: Arc::new(AtomicU8::new(FREE)),
        };
        let count = if device.features().contains(wgpu::Features::TIMESTAMP_QUERY) { COUNT } else { 0 };
        Self { all: (0..count).map(timer).collect(), period: queue.get_timestamp_period() }
    }
    pub fn available(&self) -> bool {
        !self.all.is_empty()
    }
    pub fn free(&self) -> Option<&Timer> {
        self.all.iter().find(|t| t.state.load(Ordering::Acquire) == FREE)
    }

    /// Mesures arrivées depuis la dernière fois, en millisecondes.
    pub fn collect(&self) -> Vec<f32> {
        let ready = self.all.iter().filter(|t| t.state.load(Ordering::Acquire) == READY);
        ready.filter_map(|t| t.take(self.period)).filter(|ms| *ms > 0.0 && *ms < 2000.0).collect()
    }
}

impl Timer {
    fn take(&self, period: f32) -> Option<f32> {
        let ms = self.read.get_mapped_range(..).ok().map(|m| {
            let v: [u64; 2] = bytemuck::pod_read_unaligned(&m[..16]);
            v[1].wrapping_sub(v[0]) as f32 * period / 1e6
        });
        self.read.unmap();
        self.state.store(FREE, Ordering::Release);
        ms
    }

    /// À donner au premier passage de l'image.
    pub fn start(&self) -> wgpu::RenderPassTimestampWrites<'_> {
        wgpu::RenderPassTimestampWrites {
            query_set: &self.set,
            beginning_of_pass_write_index: Some(0),
            end_of_pass_write_index: None,
        }
    }
    /// À donner au dernier.
    pub fn stop(&self) -> wgpu::RenderPassTimestampWrites<'_> {
        wgpu::RenderPassTimestampWrites {
            query_set: &self.set,
            beginning_of_pass_write_index: None,
            end_of_pass_write_index: Some(1),
        }
    }
    /// Avant l'envoi des commandes.
    pub fn resolve(&self, enc: &mut wgpu::CommandEncoder) {
        enc.resolve_query_set(&self.set, 0..2, &self.resolve, 0);
        enc.copy_buffer_to_buffer(&self.resolve, 0, &self.read, 0, 16);
    }
    /// Juste après l'envoi.
    pub fn listen(&self) {
        self.state.store(RUNNING, Ordering::Release);
        let state = self.state.clone();
        self.read.map_async(wgpu::MapMode::Read, .., move |r| {
            state.store(if r.is_ok() { READY } else { FREE }, Ordering::Release)
        });
    }
}
