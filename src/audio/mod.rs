//! Sources audio. Toutes livrent la même chose : des blocs mono 48 kHz.
//! L'analyse ne sait pas d'où vient le son.
#[cfg(target_os = "linux")]
pub mod system;

pub const SAMPLE_RATE: u32 = 48_000;

/// Reçoit les échantillons mono, dans le fil d'exécution de la source.
pub type Sink = Box<dyn FnMut(&[f32]) + Send>;

/// Une source active ; elle s'arrête quand on la libère.
pub trait Source: Send {
    fn label(&self) -> &str;
}
