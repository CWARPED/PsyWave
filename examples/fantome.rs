//! Image fantôme : en vol, compare l'image affichée (mélangée aux précédentes) à la même vue
//! recalculée à l'arrêt. fantome <fractale> <trajet> <dossier>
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
    d.set_palette(5);
    let (q, dt) = (Features::default(), 1.0 / 60.0);
    let mut draw = |d: &mut Director, n: usize, dt: f32| {
        for _ in 0..n {
            let v = d.update(dt, &q);
            r.render(&v, 1.0 / 60.0, &view, |_| {});
            let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        }
        r.read_texture(&out)
    };
    draw(&mut d, 30, dt);
    d.set_manual(true);
    d.hand.speed = 2.3;
    let mut line = format!("{:9}", a[0]);
    for k in 0..12 {
        // En avant, avec un peu de côté et de rotation, comme à la main.
        d.hand.go = [0.3, 0.0, 1.0];
        d.hand.turn = [if k % 2 == 0 { 0.25 } else { -0.25 }, 0.0];
        draw(&mut d, 50, dt);
        let go = d.hand;
        let fly = d.fly().unwrap().clone();
        let moving = draw(&mut d, 1, dt);
        let unit = d.fly().unwrap().unit;
        // Même instant, temps arrêté : le lissage converge vers la vraie image.
        d.hand = Default::default();
        d.fly().unwrap().rest();
        let still = draw(&mut d, 60, 0.0);
        let s = moving.iter().zip(&still).map(|(a, b)| a.abs_diff(*b) as f32).sum::<f32>() / (w * h * 3) as f32;
        line += &format!(" | 1e{:.1} {s:.1}", unit.log10());
        for (n, px) in [("vol", moving), ("vrai", still)] {
            let mut px = px;
            px.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
            let mut e = png::Encoder::new(
                std::io::BufWriter::new(std::fs::File::create(format!("{}/{k:02}{n}.png", a[2])).unwrap()),
                w,
                h,
            );
            e.set_color(png::ColorType::Rgba);
            e.write_header().unwrap().write_image_data(&px).unwrap();
        }
        *d.fly().unwrap() = fly;
        d.hand = go;
    }
    println!("{line}");
}
