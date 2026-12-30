// Doit rester identique à `scene/orbit.rs::julia_distance`.
const BOUND: f32 = 3.0;

fn de(p: vec3f) -> f32 {
    let c = L.p[10];
    let free = L.p[9].z > 0.5;
    var q = vec4f(p, 0.0);
    var e = q; // écart à la caméra, en vol libre
    var near = free;
    if (free) { q += L.p[20]; }
    var r2 = dot(q, q);
    var d2 = 1.0;
    trap = vec4f(1e9);
    for (var i = 0; i < select(11, i32(L.p[19].x), free); i++) {
        d2 *= 4.0 * r2;
        if (near) {
            let o = L.p[20 + i];
            e = vec4f((2.0 * o.x + e.x) * e.x - dot(2.0 * o.yzw + e.yzw, e.yzw), 2.0 * (o.x * e.yzw + e.x * o.yzw + e.x * e.yzw));
            near = dot(e, e) < 1e-2 && i + 1 < i32(L.p[19].w);
        }
        if (free && i + 1 < i32(L.p[19].w) && (near || dot(e, e) < 1e-2)) { q = L.p[21 + i] + e; }
        else { q = vec4f(q.x * q.x - dot(q.yzw, q.yzw), 2.0 * q.x * q.yzw) + c; }
        r2 = dot(q, q);
        trap = min(trap, vec4f(abs(q.xyz), r2));
        if (r2 > 64.0) { break; }
    }
    return 0.25 * log(max(r2, 1e-9)) * sqrt(r2 / max(d2, 1e-12));
}
