//! Même point de vue rejoint par deux chemins : ce qui diffère glisse sur la matière quand
//! on se déplace. chemin <fractale> <trajet> <dossier>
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
    d.set_palette(5);
    let (q, dt) = (Features::default(), 1.0 / 60.0);
    let mut run = |d: &mut Director, n: usize, name: &str| -> Vec<u8> {
        for _ in 0..n {
            let v = d.update(dt, &q);
            r.render(&v, dt, &view, |_| {});
            let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        }
        if name.is_empty() {
            return vec![];
        }
        let mut px = r.read_texture(&out);
        px.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
        let mut e = png::Encoder::new(
            std::io::BufWriter::new(std::fs::File::create(format!("{}/{name}.png", a[2])).unwrap()),
            w,
            h,
        );
        e.set_color(png::ColorType::Rgba);
        e.write_header().unwrap().write_image_data(&px).unwrap();
        px
    };
    run(&mut d, 30, "");
    d.set_manual(true);
    d.hand.speed = 2.3;
    d.hand.go = [0.0, 0.0, 1.0];
    run(&mut d, 150, "");
    d.hand.go = [0.0; 3];
    let one = run(&mut d, 150, "1");
    let start = d.fly().unwrap().clone();
    // Un détour de côté puis en avant, sans revenir par le même chemin.
    d.hand.go = [1.0, 0.0, 0.3];
    run(&mut d, 150, "2detour");
    d.hand.go = [0.0; 3];
    run(&mut d, 60, "");
    let end = d.fly().unwrap().clone();
    if end.gone != start.gone {
        println!("{} : origine changée, autre trajet à prendre", a[0]);
        return;
    }
    let mut line = format!("{:9}", a[0]);
    for (k, name) in ["tout", "couleurs", "lumiere", "echelle"].into_iter().enumerate() {
        let mut f = start.clone();
        if k == 0 || k == 1 {
            f.tone = end.tone;
        }
        if k == 0 || k == 2 {
            f.sun = end.sun;
        }
        if k == 0 || k == 3 {
            f.unit = end.unit;
        }
        *d.fly().unwrap() = f;
        let px = run(&mut d, 60, name);
        let s = one.iter().zip(&px).map(|(a, b)| a.abs_diff(*b) as f32).sum::<f32>() / (w * h * 3) as f32;
        line += &format!(" | {name} {s:5.1}");
    }
    println!("{line} | échelle x{:.2}", end.unit / start.unit);
}
