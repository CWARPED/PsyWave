//! Couleurs et ombres collées à la matière ? glisse <fractale> <trajet> <dossier>
//! Vole 5 s, s'arrête, attend 6 s, tourne la tête et revient, puis avance doucement.
use psywave::{
    analysis::Features,
    render::{Gpu, Renderer},
    scene::{Director, Kind},
};
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (w, h) = (960u32, 540u32);
    let kind = Kind::ALL.into_iter().find(|k| format!("{k:?}") == a[0]).unwrap();
    unsafe { std::env::set_var("PSYWAVE_TRIP", &a[1]) };
    std::fs::create_dir_all(&a[2]).unwrap();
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
    d.drift = false;
    d.set_palette(3);
    // Musique constante : seules les dérives lentes restent.
    let q = Features { bass: 0.8, energy: 0.8, presence: 1.0, ..Default::default() };
    let dt = 1.0 / 60.0;
    for _ in 0..60 {
        let v = d.update(dt, &q);
        r.render(&v, dt, &view, |_| {});
    }
    let mut shots: Vec<(&str, Vec<u8>)> = vec![];
    let mut run = |d: &mut Director, n: usize, name: &'static str| {
        for _ in 0..n {
            let v = d.update(dt, &q);
            r.render(&v, dt, &view, |_| {});
            let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        }
        let mut px = r.read_texture(&out);
        px.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
        let f = std::fs::File::create(format!("{}/{name}.png", a[2])).unwrap();
        let mut e = png::Encoder::new(std::io::BufWriter::new(f), w, h);
        e.set_color(png::ColorType::Rgba);
        e.write_header().unwrap().write_image_data(&px).unwrap();
        shots.push((name, px));
    };
    run(&mut d, 1, "0auto");
    d.set_manual(true);
    d.hand.speed = 2.3;
    run(&mut d, 2, "1prise");
    d.hand.go = [0.0, 0.0, 1.0];
    run(&mut d, 300, "2vol");
    d.hand.go = [0.0; 3];
    run(&mut d, 180, "3arret");
    run(&mut d, 360, "4attente");
    d.hand.drag = [0.45, 0.0];
    run(&mut d, 120, "5tourne");
    d.hand.drag = [-0.45, 0.0];
    run(&mut d, 120, "6retour");
    d.hand.go = [0.0, 0.0, 0.5];
    run(&mut d, 45, "7avance");
    let diff = |x: usize, y: usize| {
        shots[x].1.iter().zip(&shots[y].1).map(|(a, b)| a.abs_diff(*b) as f32).sum::<f32>() / (w * h * 3) as f32
    };
    println!(
        "{:9} prise {:5.1} | arrêté 6 s {:5.1} | tourné puis revenu {:5.1} | avance {:5.1}",
        a[0],
        diff(0, 1),
        diff(3, 4),
        diff(4, 6),
        diff(6, 7)
    );
}
