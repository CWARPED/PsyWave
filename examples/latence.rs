//! Retard de capture : on écrit un clic vers une sortie virtuelle et on chronomètre
//! son arrivée dans PsyWave. Usage : latence <nom de la sortie virtuelle>
use psywave::{
    analysis::Analyzer,
    audio::{Input, system::SystemAudio},
};
use std::{
    io::Write,
    os::fd::AsRawFd,
    sync::mpsc,
    time::{Duration, Instant},
};
fn main() {
    let target = std::env::args().nth(1).expect("nom de la sortie");
    let (tx, rx) = mpsc::channel();
    let (gtx, grx) = mpsc::channel();
    let mut an = Analyzer::new();
    let mut prev = 0;
    let mut last = Instant::now();
    let _src = SystemAudio::start(
        Input::Output(Some(target.clone())),
        Box::new(move |s| {
            let now = Instant::now();
            let _ = gtx.send((now - last, s.len()));
            last = now;
            if s.iter().any(|x| x.abs() > 0.2) {
                let _ = tx.send((now, false));
            }
            an.push(s, |_| {});
            if an.features().onsets != prev {
                prev = an.features().onsets;
                let _ = tx.send((Instant::now(), true));
            }
        }),
    )
    .unwrap();
    let mut play = std::process::Command::new("pw-cat")
        .args([
            "-p",
            "--raw",
            "--format",
            "f32",
            "--channels",
            "2",
            "--rate",
            "48000",
            "--latency",
            "128",
            "--target",
            &target,
            "-",
        ])
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut pipe = play.stdin.take().unwrap();
    unsafe { libc::fcntl(pipe.as_raw_fd(), libc::F_SETPIPE_SZ, 4096) };
    let silence = [0u8; 1024]; // 128 trames
    let click: Vec<u8> = (0..128)
        .flat_map(|i| {
            let v = 0.8f32 * (i as f32 * 0.4).sin();
            [v, v]
        })
        .flat_map(f32::to_le_bytes)
        .collect();
    let (mut raw, mut det) = (vec![], vec![]);
    for _ in 0..375 {
        pipe.write_all(&silence).unwrap();
    }
    while grx.try_recv().is_ok() {}
    for k in 0..40 {
        while rx.try_recv().is_ok() {}
        let t = Instant::now();
        pipe.write_all(&click).unwrap();
        for _ in 0..180 + (k * 7) % 40 {
            pipe.write_all(&silence).unwrap();
        }
        let ev: Vec<_> = rx.try_iter().collect();
        if let Some(e) = ev.iter().find(|e| !e.1) {
            raw.push(e.0 - t)
        }
        if let Some(e) = ev.iter().find(|e| e.1) {
            det.push(e.0 - t)
        }
    }
    let stat = |n: &str, mut v: Vec<Duration>| {
        v.sort();
        if v.is_empty() {
            println!("{n}: rien");
            return;
        }
        println!(
            "{n}: {} mesures, médiane {:.1} ms, max {:.1} ms",
            v.len(),
            v[v.len() / 2].as_secs_f64() * 1e3,
            v[v.len() - 1].as_secs_f64() * 1e3
        )
    };
    drop(pipe);
    let _ = play.wait();
    stat("clic écrit -> reçu (lecture + capture)", raw);
    stat("clic écrit -> attaque détectée", det);
    let g: Vec<_> = grx.try_iter().collect();
    stat("intervalle entre blocs", g.iter().map(|x| x.0).collect());
    println!("taille de bloc moyenne {}", g.iter().map(|x| x.1).sum::<usize>() / g.len().max(1));
    let _ = play.kill();
}
