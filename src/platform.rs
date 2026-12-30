//! Petites différences entre Linux et Windows.
use winit::window::WindowAttributes;

#[cfg(target_os = "linux")]
mod imp {
    use super::*;
    pub fn prepare() {}
    /// Rattache la fenêtre à son icône et à son entrée de menu.
    pub fn identify(attr: WindowAttributes) -> WindowAttributes {
        winit::platform::wayland::WindowAttributesExtWayland::with_name(attr, "psywave", "psywave")
    }
    pub fn alert(text: &str) {
        eprintln!("{text}");
    }
    /// Mémoire utilisée, en Mo.
    pub fn ram_mb() -> f32 {
        std::fs::read_to_string("/proc/self/statm")
            .ok()
            .and_then(|s| s.split(' ').nth(1)?.parse::<f32>().ok())
            .map_or(0.0, |pages| pages * 4096.0 / 1e6)
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::ffi::c_void;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(owner: *mut c_void, text: *const u16, title: *const u16, kind: u32) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AttachConsole(process: u32) -> i32;
        fn GetCurrentProcess() -> *mut c_void;
        fn K32GetProcessMemoryInfo(process: *mut c_void, out: *mut Memory, size: u32) -> i32;
    }
    #[repr(C)]
    #[derive(Default)]
    struct Memory {
        size: u32,
        faults: u32,
        peak_working_set: usize,
        working_set: usize,
        others: [usize; 6],
    }

    pub fn prepare() {
        // Lancé depuis un terminal : les messages s'y affichent.
        unsafe { AttachConsole(u32::MAX) };
        let print = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            print(info);
            // Un incident dans un fil secondaire ne doit pas bloquer l'image.
            if std::thread::current().name() == Some("main") {
                alert(&format!("PsyWave s'est arrêté.\n{info}"));
            }
        }));
    }
    pub fn identify(attr: WindowAttributes) -> WindowAttributes {
        // Icône numéro 1 des ressources du programme.
        use winit::platform::windows::IconExtWindows;
        attr.with_window_icon(winit::window::Icon::from_resource(1, None).ok())
    }
    /// Pas de terminal sous Windows : une erreur muette serait incompréhensible.
    pub fn alert(text: &str) {
        eprintln!("{text}");
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (text, title) = (wide(text), wide("PsyWave"));
        unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), 0x10) };
    }
    pub fn ram_mb() -> f32 {
        let mut m = Memory::default();
        let size = size_of::<Memory>() as u32;
        m.size = size;
        unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut m, size) };
        m.working_set as f32 / 1e6
    }
}
pub use imp::*;
