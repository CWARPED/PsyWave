//! Rejoue un morceau image par image : captures, temps GPU, luminosité (flashs).
//! banc <audio|-> <largeur> <hauteur> <ips> <début s> <durée s> <dossier> [échelle fixe|auto] [1 capture toutes les N s] [graine] [doux|-] [budget ms] [fractale à garder, ex. Julia]
use psywave::{
    analysis::{Analyzer, Features},
    render::{Gpu, Renderer},
    scene::{Director, Kind},
};
fn main() {
    env_logger::init();
    let a: Vec<String> = std::env::args().skip(1).collect();
    let num = |i: usize, d: f32| a.get(i).and_then(|s| s.parse().ok()).unwrap_or(d);
    let (w, h, fps) = (num(1, 2560.0) as u32, num(2, 1440.0) as u32, num(3, 60.0));
    let (start, secs) = (num(4, 0.0), num(5, 10.0));
    let dir = a.get(6).cloned().unwrap_or("captures".into());
    let every = num(8, 5.0);
    std::fs::create_dir_all(&dir).unwrap();
    let audio: Vec<f32> = if a[0] == "-" {
        vec![0.0; ((start + secs + 1.0) * 48000.0) as usize]
    } else {
        let o = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-i", &a[0], "-ac", "1", "-ar", "48000", "-f", "f32le", "-"])
            .output()
            .unwrap()
            .stdout;
        o.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect()
    };
    let gpu = Gpu::open(wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle()), None).unwrap();
    println!("carte : {}", gpu.adapter.get_info().name);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let tex = |w, h| {
        gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            view_formats: &[],
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        })
    };
    let out = tex(w, h);
    let view = out.create_view(&Default::default());
    let mut r = Renderer::new(&gpu, format, [w, h]);
    match a.get(7).and_then(|s| s.parse::<f32>().ok()) {
        Some(s) => {
            r.adapt.scale = s;
            r.adapt.enabled = false;
        }
        None => r.adapt.budget_ms = num(11, 1000.0 / 60.0 * 0.8),
    }
    let only = a.get(12).and_then(|n| Kind::ALL.into_iter().find(|k| format!("{k:?}") == *n));
    let mut d = Director::starting(num(9, 1.0) as u64, only.unwrap_or(Kind::Mandelbrot));
    d.soft = a.get(10).is_some_and(|s| s == "doux");
    // Pilotage constant : PILOTE=droite,haut,vitesse.
    if let Ok(p) = std::env::var("PILOTE") {
        let v: Vec<f32> = p.split(',').map(|v| v.parse().unwrap()).collect();
        (d.pilot.steer, d.pilot.speed) = ([v[0], v[1]], v[2]);
    }
    d.cycle.auto = only.is_none();
    // Essai d'une plongée précise : PSYWAVE_TRIP=numéro.
    // Contrôle manuel constant : MANUEL=droite,haut,avant,regard x,regard y,roulis,vitesse.
    if let Ok(p) = std::env::var("MANUEL") {
        let v: Vec<f32> = p.split(',').map(|v| v.parse().unwrap()).collect();
        d.update(1e-3, &Features::default());
        d.set_manual(true);
        d.hand = psywave::scene::free::Hand {
            go: [v[0], v[1], v[2]],
            turn: [v[3], v[4]],
            roll: v[5],
            speed: v[6],
            ..Default::default()
        };
    }
    // Finesse 3D : DETAIL=1.6 ; palette de départ : PALETTE=2.
    let env = |k: &str| std::env::var(k).ok().and_then(|v| v.parse::<f32>().ok());
    r.quality.detail = env("DETAIL").unwrap_or(1.0);
    d.set_palette(env("PALETTE").unwrap_or(0.0) as usize);
    // Pire cas pour les flashs : tous les curseurs au maximum.
    if std::env::var_os("MAXI").is_some() {
        d.intensity = 1.5;
        (r.quality.glow, r.quality.brightness, r.quality.contrast) = (2.0, 1.4, 1.5);
    }
    let mut an = Analyzer::new();
    let mut pos = ((start - 15.0).max(0.0) * 48000.0) as usize;
    let from = (start * 48000.0) as usize;
    an.push(&audio[pos.min(audio.len())..from.min(audio.len())], |_| {});
    pos = from;
    let dt = 1.0 / fps;
    let small = h <= 200; // petit format : on relit chaque image pour la luminosité
    let (mut log, mut ms) = (
        String::from("t,ms,echelle,scene,G,M,A,accent,lum,cellules\n"),
        std::array::from_fn::<Vec<f32>, 17, _>(|_| vec![]),
    );
    let mut next = 0.0;
    for i in 0..(secs * fps) as usize {
        let t = i as f32 * dt;
        let to = (from + ((t + dt) * 48000.0) as usize).min(audio.len());
        if to > pos {
            an.push(&audio[pos..to], |_| {});
            pos = to;
        }
        let f: Features = an.features();
        // Zoom 2D guidé vers le détail, par à-coups le temps de mesurer : CHERCHE=crans.
        if let (Some(k), Some(at), true) = (env("CHERCHE"), d.detail(), i % 100 == 99) {
            (d.hand.zoom, d.hand.aim) = (k, at);
        }
        let v = d.update(dt, &f);
        r.render(&v, dt, &view, |_| {});
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        if i > 10 {
            ms[d.kind() as usize].push(r.gpu_ms);
        }
        let (mut lum, mut cells) = (0.0, String::new());
        if small {
            let px = r.read_texture(&out);
            let lin = |b: u8| (b as f32 / 255.0).powf(2.2);
            let mut c = [0.0f32; 16];
            for (k, p) in px.chunks_exact(4).enumerate() {
                let y = 0.2126 * lin(p[0]) + 0.7152 * lin(p[1]) + 0.0722 * lin(p[2]);
                let (x, l) = (k as u32 % w, k as u32 / w);
                c[(l * 4 / h * 4 + x * 4 / w) as usize] += y;
                lum += y;
            }
            lum /= (w * h) as f32;
            cells = c.map(|v| format!("{:.4}", v / (w * h / 16) as f32)).join(" ");
        }
        log += &format!(
            "{t:.3},{:.2},{:.3},{:?},{:.3},{:.3},{:.3},{:.3},{lum:.4},{cells}\n",
            r.gpu_ms,
            r.adapt.scale,
            d.kind(),
            v.music[0],
            v.music[1],
            v.music[2],
            v.music[3]
        );
        if every > 0.0 && t >= next {
            next += every;
            let p = format!("{dir}/t{:05.1}.png", start + t);
            let f = std::io::BufWriter::new(std::fs::File::create(&p).unwrap());
            let mut e = png::Encoder::new(f, w, h);
            e.set_color(png::ColorType::Rgba);
            e.set_depth(png::BitDepth::Eight);
            e.set_compression(png::Compression::Fast);
            let mut px = r.read_texture(&out);
            px.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
            e.write_header().unwrap().write_image_data(&px).unwrap();
            println!("{p} {:?} rayon {:?} dégagement {:?} {:.2} ms", d.kind(), d.radius(), d.clearance(), r.gpu_ms);
        }
    }
    std::fs::write(format!("{dir}/mesures.csv"), log).unwrap();
    for (n, mut v) in Kind::ALL.map(Kind::name).into_iter().zip(ms) {
        if v.is_empty() {
            continue;
        }
        v.sort_by(f32::total_cmp);
        let q = |p: f32| v[((v.len() - 1) as f32 * p) as usize];
        println!("{n}: {} images, GPU médiane {:.2} ms, 99% {:.2} ms, max {:.2} ms", v.len(), q(0.5), q(0.99), q(1.0));
    }
    println!("échelle finale {:.2}", r.adapt.scale);
}
