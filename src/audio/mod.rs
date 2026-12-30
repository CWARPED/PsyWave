//! Sources audio. Toutes livrent la même chose : des blocs mono 48 kHz.
//! L'analyse ne sait pas d'où vient le son.
/// Son du PC en direct, propre à chaque système.
#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(windows, path = "windows.rs")]
pub mod system;

pub const SAMPLE_RATE: u32 = 48_000;

/// Ce qu'on écoute. Le texte désigne un appareil précis ; `None` = celui par défaut.
#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    /// Ce que joue le PC.
    Output(Option<String>),
    Mic(Option<String>),
}
impl Input {
    pub fn is_mic(&self) -> bool {
        matches!(self, Input::Mic(_))
    }
    #[cfg(not(target_arch = "wasm32"))]
    fn device(&self) -> Option<&str> {
        let (Input::Output(d) | Input::Mic(d)) = self;
        d.as_deref()
    }
}

/// Un micro branché : identifiant du système et nom lisible.
#[derive(Clone, Debug, PartialEq)]
pub struct Mic {
    pub id: String,
    pub name: String,
}

/// Reçoit les échantillons mono, dans le fil d'exécution de la source.
pub type Sink = Box<dyn FnMut(&[f32]) + Send>;
