//! Son du PC en direct, via PipeWire.
//!
//! On lit la sortie de `pw-record` (fourni par le système) : pas d'en-têtes de
//! développement à installer, et PipeWire raccorde lui-même la capture à la
//! sortie par défaut, y compris quand elle change (casque, HDMI...).
use super::{SAMPLE_RATE, Sink, Source};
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

fn spawn(target: Option<&str>) -> std::io::Result<Child> {
    let mut cmd = Command::new("pw-record");
    cmd.args(["--raw", "--format", "f32", "--channels", "2"])
        .args(["--rate", &SAMPLE_RATE.to_string()])
        .args(["--latency", "256"])
        .args([
            "-P",
            "{ stream.capture.sink=true node.name=PsyWave media.name=PsyWave }",
        ]);
    if let Some(t) = target {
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
    /// `target` : nom d'une sortie précise, ou `None` pour la sortie par défaut.
    pub fn start(target: Option<String>, mut sink: Sink) -> std::io::Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let child = Arc::new(Mutex::new(None));
        let (stop2, child2) = (stop.clone(), child.clone());
        let thread = std::thread::Builder::new()
            .name("audio".into())
            .spawn(move || {
                while !stop2.load(Ordering::Relaxed) {
                    match spawn(target.as_deref()) {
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

impl Source for SystemAudio {
    fn label(&self) -> &str {
        "Son du PC"
    }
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
