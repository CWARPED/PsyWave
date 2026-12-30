//! Son du PC ou micro en direct, via PipeWire.
//!
//! On lit la sortie de `pw-record` (fourni par le système) : pas d'en-têtes de
//! développement à installer, et PipeWire raccorde lui-même la capture à la
//! sortie (ou au micro) par défaut, y compris quand elle change (casque, HDMI...).
use super::{Input, Mic, SAMPLE_RATE, Sink};
use std::io::Read;
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

pub struct SystemAudio {
    stop: Arc<AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
    thread: Option<JoinHandle<()>>,
}

fn spawn(input: &Input) -> std::io::Result<Child> {
    let mut cmd = Command::new("pw-record");
    cmd.args(["--raw", "--format", "f32", "--channels", "2"])
        .args(["--rate", &SAMPLE_RATE.to_string()])
        .args(["--latency", "256"])
        .arg("-P")
        .arg(format!(
            "{{ stream.capture.sink={} node.name=PsyWave media.name=PsyWave }}",
            !input.is_mic()
        ));
    if let Some(t) = input.device() {
        cmd.args(["--target", t]);
    }
    cmd.arg("-")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    // Si PsyWave meurt brutalement, la capture ne doit pas rester orpheline.
    unsafe {
        cmd.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            Ok(())
        });
    }
    cmd.spawn()
}

impl SystemAudio {
    pub fn start(input: Input, mut sink: Sink) -> std::io::Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let child = Arc::new(Mutex::new(None));
        let (stop2, child2) = (stop.clone(), child.clone());
        let thread = std::thread::Builder::new()
            .name("audio".into())
            .spawn(move || {
                while !stop2.load(Ordering::Relaxed) {
                    match spawn(&input) {
                        Ok(mut c) => {
                            let mut out = c.stdout.take().unwrap();
                            *child2.lock().unwrap() = Some(c);
                            // Tuyau court : un retard ne peut pas s'accumuler en douce.
                            unsafe { libc::fcntl(out.as_raw_fd(), libc::F_SETPIPE_SZ, 16384) };
                            read_loop(&mut out, &mut sink, &stop2);
                            if let Some(mut c) = child2.lock().unwrap().take() {
                                let _ = c.kill();
                                let _ = c.wait();
                            }
                        }
                        Err(e) => log::warn!("pw-record indisponible : {e}"),
                    }
                    // PipeWire redémarré ou absent : on retente sans bloquer l'image.
                    if !stop2.load(Ordering::Relaxed) {
                        std::thread::sleep(Duration::from_millis(500));
                    }
                }
            })?;
        Ok(Self { stop, child, thread: Some(thread) })
    }
}

fn read_loop(out: &mut impl Read, sink: &mut Sink, stop: &AtomicBool) {
    let mut buf = [0u8; 8192];
    let mut have = 0;
    let mut mono = Vec::with_capacity(1024);
    while !stop.load(Ordering::Relaxed) {
        match out.read(&mut buf[have..]) {
            Ok(0) | Err(_) => return,
            Ok(n) => have += n,
        }
        let whole = have - have % 8;
        mono.clear();
        mono.extend(buf[..whole].chunks_exact(8).map(|f| {
            let l = f32::from_le_bytes([f[0], f[1], f[2], f[3]]);
            let r = f32::from_le_bytes([f[4], f[5], f[6], f[7]]);
            let m = 0.5 * (l + r);
            if m.is_finite() { m } else { 0.0 }
        }));
        buf.copy_within(whole..have, 0);
        have -= whole;
        sink(&mono);
    }
}

/// Micros branchés. Lance `pw-dump` : à appeler hors du fil de l'image.
pub fn microphones() -> Vec<Mic> {
    let out = Command::new("pw-dump").stderr(Stdio::null()).output();
    out.map_or_else(|_| vec![], |o| parse_microphones(&o.stdout))
}
fn parse_microphones(json: &[u8]) -> Vec<Mic> {
    let all: Vec<serde_json::Value> = serde_json::from_slice(json).unwrap_or_default();
    let mut found: Vec<Mic> = all
        .iter()
        .filter_map(|o| {
            let p = &o["info"]["props"];
            let text = |k: &str| p[k].as_str().filter(|t| !t.is_empty());
            // « Audio/Source » et « Audio/Source/Virtual ».
            text("media.class")?.starts_with("Audio/Source").then_some(())?;
            let id = text("node.name")?;
            Some(Mic { id: id.into(), name: text("node.description").unwrap_or(id).into() })
        })
        .collect();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

#[test]
fn seuls_les_micros_sont_listes() {
    let json = br#"[
        {"id": 1, "type": "PipeWire:Interface:Core"},
        {"id": 2, "info": {"props": {"media.class": "Audio/Sink", "node.name": "sortie"}}},
        {"id": 3, "info": {"props": {"media.class": "Audio/Source", "node.name": "b", "node.description": "Yeti"}}},
        {"id": 4, "info": {"props": {"media.class": "Audio/Source/Virtual", "node.name": "a"}}},
        {"id": 5, "info": null}
    ]"#;
    let mic = |id: &str, name: &str| Mic { id: id.into(), name: name.into() };
    assert_eq!(parse_microphones(json), [mic("b", "Yeti"), mic("a", "a")]);
    assert!(parse_microphones(b"pas du json").is_empty());
}

impl Drop for SystemAudio {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(c) = self.child.lock().unwrap().as_mut() {
            let _ = c.kill(); // débloque la lecture en cours
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
