//! Ce qui glisse quand on tourne la tête : tourne <fractale> <trajet> <dossier>
//! Vole, s'arrête, tourne, redresse la seconde image sur la première et mesure l'écart.
use psywave::{
    analysis::Features,
    render::{Gpu, Renderer},
    scene::{
        Director, Kind,
        slots::{AHEAD, RIGHT, UP},
    },
};
type M = [[f32; 3]; 3];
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
    let mut shot = |d: &mut Director, n: usize| -> (Vec<u8>, M, f32) {
        let mut cam = ([[0.0; 3]; 3], 1.0);
        for _ in 0..n {
            let v = d.update(dt, &q);
            let p = &v.layers.iter().flatten().next().unwrap().params;
            cam = ([RIGHT, UP, AHEAD].map(|i| [p[i][0], p[i][1], p[i][2]]), p[RIGHT][3]);
            r.render(&v, dt, &view, |_| {});
            let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        }
        (r.read_texture(&out), cam.0, cam.1)
    };
    shot(&mut d, 30);
    d.set_manual(true);
    d.hand.speed = 2.3;
    d.hand.go = [0.0, 0.0, 1.0];
    shot(&mut d, 150);
    d.hand.go = [0.0; 3];
    let first = shot(&mut d, 240);
    let save = |name: String, px: &[u8]| {
        let mut e = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(name).unwrap()), w, h);
        e.set_color(png::ColorType::Rgba);
        let mut px = px.to_vec();
        px.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
        e.write_header().unwrap().write_image_data(&px).unwrap();
    };
    save(format!("{}/0.png", a[2]), &first.0);
    let mut line = format!("{:9}", a[0]);
    for (k, turn) in [0.0f32, 0.15, 0.15, 0.15].into_iter().enumerate() {
        d.hand.drag = [turn, 0.0];
        let (px, cam, fov) = shot(&mut d, 90);
        let aspect = w as f32 / h as f32;
        let (mut img, mut sum, mut n) = (vec![0u8; px.len()], 0.0, 0.0);
        for y in 0..h {
            for x in 0..w {
                let (u, v) =
                    (((x as f32 + 0.5) / w as f32 * 2.0 - 1.0) * aspect, 1.0 - (y as f32 + 0.5) / h as f32 * 2.0);
                let c = &first.1;
                let dir = [0, 1, 2].map(|i| c[2][i] + fov * (u * c[0][i] + v * c[1][i]));
                let dot = |m: [f32; 3]| dir[0] * m[0] + dir[1] * m[1] + dir[2] * m[2];
                let z = dot(cam[2]) * fov;
                let sx = (dot(cam[0]) / z / aspect * 0.5 + 0.5) * w as f32 - 0.5;
                let sy = (0.5 - dot(cam[1]) / z * 0.5) * h as f32 - 0.5;
                if z <= 0.0 || sx < 0.0 || sy < 0.0 || sx >= w as f32 - 1.0 || sy >= h as f32 - 1.0 {
                    continue;
                }
                let (ix, iy) = (sx as usize, sy as usize);
                let (fx, fy) = (sx - ix as f32, sy - iy as f32);
                for c in 0..3 {
                    let at = |dx: usize, dy: usize| px[((iy + dy) * w as usize + ix + dx) * 4 + c] as f32;
                    let s = (at(0, 0) * (1.0 - fx) + at(1, 0) * fx) * (1.0 - fy)
                        + (at(0, 1) * (1.0 - fx) + at(1, 1) * fx) * fy;
                    let i = ((y * w + x) * 4) as usize + c;
                    img[i] = s as u8;
                }
                n += 1.0;
            }
        }
        // Écart après flou de 12 pixels : seules les ombres larges comptent, pas le grain.
        for by in 0..h / 12 {
            for bx in 0..w / 12 {
                let (mut s, mut ok) = ([0.0f32; 3], true);
                for y in 0..12 {
                    for x in 0..12 {
                        let i = (((by * 12 + y) * w + bx * 12 + x) * 4) as usize;
                        ok &= img[i] as u32 + img[i + 1] as u32 + img[i + 2] as u32 > 0;
                        for c in 0..3 {
                            s[c] += img[i + c] as f32 - first.0[i + c] as f32;
                        }
                    }
                }
                if ok {
                    sum += s.iter().map(|v| v.abs() / 144.0).sum::<f32>() / 3.0 * 144.0;
                }
            }
        }
        line += &format!(" | tour {:.2} : {:5.2}", 0.15 * k as f32, sum / f32::max(n, 1.0));
        save(format!("{}/{}.png", a[2], k + 1), &img);
    }
    println!("{line}");
}
