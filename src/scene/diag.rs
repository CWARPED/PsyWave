use super::flight::*;
#[test]
#[ignore]
fn diag() {
    let mut rng = super::Rng::new(1);
    let mut why: std::collections::BTreeMap<String, u32> = Default::default();
    let t = std::time::Instant::now();
    for _ in 0..300 {
        let Some(c) = descend(&mut rng) else { *why.entry("none".into()).or_default() += 1; continue };
        let mut r = 0.5;
        let mut fail = None;
        let mut ls = vec![];
        while r > END_RADIUS * 0.4 {
            let l = measure(c, r);
            if let Some(w) = l.reject(r) { fail = Some((w, (0.5 / r).log2() as i32 / 5 * 5)); break; }
            ls.push(l);
            r *= 0.5;
        }
        let k = match fail { Some((w, d)) => format!("{w} niveau {d}"), None => {
            let deep = &ls[8..];
            println!("{:?} rich {:.0} mean {:.0} lo_fin {:.0}", c.map(|c| c.0), deep.iter().map(|l| l.hi - l.lo).sum::<f32>() / deep.len() as f32, deep.iter().map(|l| l.mean).sum::<f32>() / deep.len() as f32, ls.last().unwrap().lo); "ok".to_string()
        } };
        *why.entry(k).or_default() += 1;
    }
    println!("{:.1}s {why:#?}", t.elapsed().as_secs_f32());
}
