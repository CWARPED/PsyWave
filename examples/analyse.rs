//! Résume l'analyse de fichiers : cargo run --release --example analyse -- morceau.flac ...
//! (décodage par ffmpeg, réservé aux essais)
use psywave::analysis::{Analyzer, HOP_SECS};
fn main() {
    for p in std::env::args().skip(1) {
        let out = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-i", &p, "-ac", "1", "-ar", "48000", "-f", "f32le", "-"])
            .output()
            .expect("ffmpeg");
        let x: Vec<f32> =
            out.stdout.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
        let mut a = Analyzer::new();
        let (mut n, mut sum, mut hi) = (0u32, [0.0f32; 5], [0u32; 5]);
        let (mut surges, mut last, mut bpms) = (vec![], 0, vec![]);
        let t0 = std::time::Instant::now();
        a.push(&x, |f| {
            n += 1;
            for (i, v) in [f.bass, f.mid, f.treble, f.volume, f.accent].into_iter().enumerate() {
                sum[i] += v;
                hi[i] += (v > 0.7) as u32;
            }
            if f.surges != last {
                last = f.surges;
                surges.push((n as f32 * HOP_SECS) as u32);
            }
            if n % 188 == 0 {
                bpms.push(f.bpm);
            }
        });
        let cpu = t0.elapsed().as_secs_f32();
        let secs = n as f32 * HOP_SECS;
        let mut s = bpms.clone();
        s.sort_by(f32::total_cmp);
        let med = s[s.len() / 2];
        let stable = bpms.iter().filter(|b| (**b / med - 1.0).abs() < 0.02).count();
        println!("{}", p.rsplit('/').next().unwrap());
        println!(
            "  {secs:.0}s | BPM {med:.1} (stable {}%) | {:.1} attaques/s | passages forts {surges:?} | CPU {:.2}%",
            100 * stable / bpms.len(),
            a.features().onsets as f32 / secs,
            100.0 * cpu / secs
        );
        println!("  kicks {:.2}/s pour {:.2} battements/s", a.features().kicks as f32 / secs, med / 60.0);
        println!(
            "  moyenne G/M/A/vol/accent {:?} | % temps > 0.7 {:?}",
            sum.map(|v| (v / n as f32 * 100.0).round() / 100.0),
            hi.map(|v| 100 * v / n)
        );
    }
}
