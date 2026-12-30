// Doit rester identique à `scene/orbit.rs::box_distance`.
const BOUND: f32 = 3.2;
const SIZE: f32 = 2.6;

fn de(p: vec3f) -> f32 {
    let scale = L.p[9].x;
    let inner = L.p[9].y;
    let q = p * SIZE;
    var z = q;
    var dr = 1.0;
    trap = vec4f(1e9);
    for (var i = 0; i < 11; i++) {
        z = clamp(z, vec3f(-1.0), vec3f(1.0)) * 2.0 - z;
        let r2 = dot(z, z);
        let k = 1.0 / clamp(r2, inner, 1.0);
        z = z * k * scale + q;
        dr = dr * k * abs(scale) + 1.0;
        if (i < 7) { trap = min(trap, vec4f(abs(z) * 0.5, r2 * 0.6)); }
    }
    return 0.8 * (length(z) - (abs(scale) - 1.0)) / dr / SIZE;
}
