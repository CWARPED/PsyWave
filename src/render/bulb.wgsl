// Doit rester identique à `scene/orbit.rs::distance`.
const BOUND: f32 = 1.6;

fn de(p: vec3f) -> f32 {
    let power = L.p[9].x;
    let twist = L.p[9].y;
    var z = p;
    var dr = 1.0;
    var r = 0.0;
    trap = vec4f(1e9);
    for (var i = 0; i < 8; i++) {
        r = length(z);
        if (r > 2.0) { break; }
        let theta = acos(clamp(z.z / max(r, 1e-9), -1.0, 1.0)) * power + twist;
        let phi = atan2(z.y, z.x) * power + twist;
        let rp = pow(max(r, 1e-9), power - 1.0);
        dr = rp * power * dr + 1.0;
        z = rp * r * vec3f(sin(theta) * cos(phi), sin(theta) * sin(phi), cos(theta)) + p;
        trap = min(trap, vec4f(abs(z), dot(z, z)));
    }
    return 0.5 * log(max(r, 1e-9)) * r / dr;
}

