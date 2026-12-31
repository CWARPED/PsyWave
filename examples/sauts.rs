//! Repère les sauts d'image pendant un zoom rapide en contrôle manuel.
//! sauts <fractale> <trajet> <vitesse> <secondes> <dossier> [profondeur 2D visée, puissance de dix]
//! Sort une ligne par image : t, écart à l'image précédente, netteté, état interne.
use psywave::{
    analysis::Features,
    render::{Gpu, Renderer},
    scene::{Director, Kind},
};
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (w, h) = (640u32, 360u32);
    let kind = Kind::ALL.into_iter().find(|k| format!("{k:?}") == a[0]).unwrap();
    // Le trajet est lu dans l'environnement par la scène.
    unsafe { std::env::set_var("PSYWAVE_TRIP", &a[1]) };
    let (speed, secs, dir): (f32, f32, _) = (a[2].parse().unwrap(), a[3].parse().unwrap(), a[4].clone());
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let gpu = Gpu::open(wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle()), None).unwrap();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let out = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        view_formats: &[],
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
    });
    let view = out.create_view(&Default::default());
    let mut r = Renderer::new(&gpu, format, [w, h]);
    (r.adapt.scale, r.adapt.enabled) = (1.0, false);
    let mut d = Director::starting(a[1].parse::<u64>().unwrap() + 1, kind);
    d.cycle.auto = false;
    let (q, dt) = (Features::default(), 1.0 / 60.0);
    d.update(dt, &q);
    d.set_manual(true);
    d.hand.speed = speed;
    if let Some(deep) = a.get(5).and_then(|v| v.parse::<f64>().ok()) {
        // Carte : on cherche lentement un but profond, puis on remonte tout droit au-dessus.
        let mut i = 0;
        while d.radius().unwrap() as f64 > 10f64.powf(-deep) && i < 60_000 {
            if i % 60 == 59
                && let Some(at) = d.detail()
            {
                (d.hand.zoom, d.hand.aim) = (5.0, at)
            }
            d.update(dt, &q);
            i += 1;
        }
        // Remontée de 13 zéros autour d'un point hors du centre : on y replongera tout droit.
        let top = d.radius().unwrap() as f64 * 1e13;
        while (d.radius().unwrap() as f64) < top.min(0.5) {
            (d.hand.zoom, d.hand.aim) = (-0.4, [0.8, 0.35]);
            d.update(dt, &q);
        }
        d.hand.zoom = 0.0;
        for _ in 0..200 {
            d.update(dt, &q);
        }
    }
    // Carte : `vitesse` est en puissances de dix par seconde.
    let map = a.len() > 5;
    if !map {
        d.hand.go = [0.0, 0.0, 1.0];
    }
    let lum = |px: &[u8]| {
        px.as_chunks::<4>()
            .0
            .iter()
            .map(|p| 0.3 * p[0] as f32 + 0.59 * p[1] as f32 + 0.11 * p[2] as f32)
            .collect::<Vec<_>>()
    };
    let mut old = vec![0.0; (w * h) as usize];
    let mut log = String::from("i,ecart,nettete,etat\n");
    for i in 0..(secs * 60.0) as usize {
        if map && i > 30 && i < 30 + (12.5 / speed * 60.0) as usize {
            (d.hand.zoom, d.hand.aim) = (speed * std::f32::consts::LN_10 / 60.0 / 0.22, [0.8, 0.35]);
        }
        // ARRET=image : on lâche tout, pour comparer la netteté en mouvement et à l'arrêt.
        if std::env::var("ARRET").is_ok_and(|v| v.parse() == Ok(i)) {
            d.hand.go = [0.0; 3];
        }
        let t0 = std::time::Instant::now();
        let v = d.update(dt, &q);
        let cpu = t0.elapsed().as_secs_f32() * 1e3;
        r.render(&v, dt, &view, |_| {});
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        let px = r.read_texture(&out);
        let l = lum(&px);
        let n = l.len() as f32;
        let diff = l.iter().zip(&old).map(|(a, b)| (a - b).abs()).sum::<f32>() / n;
        let sharp = l.windows(2).map(|v| (v[1] - v[0]).abs()).sum::<f32>() / n;
        log += &format!("{i},{diff:.3},{sharp:.3},{},{cpu:.2}\n", d.inner());
        let f = std::fs::File::create(format!("{dir}/{i:05}.png")).unwrap();
        let mut e = png::Encoder::new(std::io::BufWriter::new(f), w, h);
        e.set_color(png::ColorType::Rgba);
        e.set_compression(png::Compression::Fast);
        let mut px = px;
        px.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
        e.write_header().unwrap().write_image_data(&px).unwrap();
        old = l;
    }
    std::fs::write(format!("{dir}/log.csv"), log).unwrap();
}
