// Doit rester identique à `scene/orbit.rs::julia_distance`.
const BOUND: f32 = 3.0;

fn de(p: vec3f) -> f32 {
    let c = L.p[10];
    var q = vec4f(p, 0.0);
    var r2 = dot(q, q);
    var d2 = 1.0;
    trap = vec4f(1e9);
    for (var i = 0; i < 11; i++) {
        d2 *= 4.0 * r2;
        q = vec4f(q.x * q.x - dot(q.yzw, q.yzw), 2.0 * q.x * q.yzw) + c;
        r2 = dot(q, q);
        trap = min(trap, vec4f(abs(q.xyz), r2));
        if (r2 > 64.0) { break; }
    }
    return 0.25 * log(max(r2, 1e-9)) * sqrt(r2 / max(d2, 1e-12));
}
