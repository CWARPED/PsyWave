//! Son du PC ou micro en direct, via WASAPI. Une sortie s'écoute en « loopback ».
use super::{Input, Mic, SAMPLE_RATE, Sink};
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use wasapi::{Device, DeviceEnumerator, DeviceState, Direction, SampleType, StreamMode, WasapiError, WaveFormat};

pub struct SystemAudio {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl SystemAudio {
    pub fn start(input: Input, mut sink: Sink) -> std::io::Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = stop.clone();
        let thread = std::thread::Builder::new().name("audio".into()).spawn(move || {
            // COM doit rester ouvert tant que ce fil utilise WASAPI.
            let _com = match windows_core::init_mta() {
                Ok(guard) => guard,
                Err(e) => return log::error!("son : {e}"),
            };
            while !stop2.load(Ordering::Relaxed) {
                if let Err(e) = listen(&input, &mut sink, &stop2) {
                    log::warn!("son interrompu : {e}");
                    // Appareil débranché ou occupé : on retente sans bloquer l'image.
                    std::thread::sleep(Duration::from_millis(500));
                }
            }
        })?;
        Ok(Self { stop, thread: Some(thread) })
    }
}

/// L'appareil demandé s'il est branché, sinon celui par défaut.
fn wanted(devices: &DeviceEnumerator, input: &Input) -> Result<Device, WasapiError> {
    let side = if input.is_mic() { Direction::Capture } else { Direction::Render };
    if let Some(id) = input.device()
        && let Ok(d) = devices.get_device(id)
        && d.get_direction() == side
        && matches!(d.get_state(), Ok(DeviceState::Active))
    {
        return Ok(d);
    }
    devices.get_default_device(side)
}

/// Micros branchés. À appeler hors du fil de l'image.
pub fn microphones() -> Vec<Mic> {
    let list = || -> Result<Vec<Mic>, WasapiError> {
        let _com = windows_core::init_mta()?;
        let all = DeviceEnumerator::new()?.get_device_collection(Direction::Capture)?;
        let mut found = vec![];
        for i in 0..all.get_nbr_devices()? {
            let d = all.get_device_at_index(i)?;
            found.push(Mic { id: d.get_id()?, name: d.get_friendlyname()? });
        }
        Ok(found)
    };
    list().unwrap_or_else(|e| {
        log::warn!("liste des micros : {e}");
        vec![]
    })
}

/// Écoute jusqu'à l'arrêt, ou rend la main quand il faut changer d'appareil.
fn listen(input: &Input, sink: &mut Sink, stop: &AtomicBool) -> Result<(), WasapiError> {
    let devices = DeviceEnumerator::new()?;
    let device = wanted(&devices, input)?;
    let id = device.get_id()?;
    let mut client = device.get_iaudioclient()?;
    let format = WaveFormat::new(32, 32, SampleType::Float, SAMPLE_RATE as usize, 2, None);
    // Tampon de 100 ms, vidé toutes les 4 ms : il ne sert que de marge.
    let mode = StreamMode::PollingShared { autoconvert: true, buffer_duration_hns: 1_000_000 };
    client.initialize_client(&format, Direction::Capture, mode, None)?;
    let capture = client.get_audiocaptureclient()?;
    client.start_stream()?;

    let mut bytes = VecDeque::new();
    let mut mono = Vec::with_capacity(4800);
    let mut fed = Instant::now();
    let mut checked = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        while capture.get_next_packet_size()?.unwrap_or(0) > 0 {
            capture.read_from_device_to_deque(&mut bytes)?;
        }
        mono.clear();
        for f in bytes.make_contiguous().chunks_exact(8) {
            let l = f32::from_le_bytes([f[0], f[1], f[2], f[3]]);
            let r = f32::from_le_bytes([f[4], f[5], f[6], f[7]]);
            let m = 0.5 * (l + r);
            mono.push(if m.is_finite() { m } else { 0.0 });
        }
        bytes.clear();
        if mono.is_empty() && fed.elapsed() > Duration::from_millis(60) {
            // Quand rien ne joue, Windows n'envoie rien : l'analyse doit voir le silence.
            mono.resize((fed.elapsed().as_secs_f32() * SAMPLE_RATE as f32) as usize, 0.0);
        }
        if !mono.is_empty() {
            fed = Instant::now();
            sink(&mono);
        }
        if checked.elapsed() > Duration::from_secs(1) {
            checked = Instant::now();
            if wanted(&devices, input)?.get_id()? != id {
                return Ok(());
            }
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    client.stop_stream()
}

impl Drop for SystemAudio {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
