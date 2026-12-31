// Doit rester identique à `scene/orbit.rs::julia_distance`.
const BOUND: f32 = 3.0;

fn de(p: vec3f) -> f32 {
    let c = L.p[JULIA];
    let free = free_flight();
    var q = vec4f(p, 0.0);
    var e = q; // écart à la caméra, en vol libre
    var near = free;
    var d2 = 1.0;
    trap = vec4f(1e9);
    if (free) {
        e = vec4f(dot(L.p[HEAD].xyz, p), dot(L.p[HEAD + 1].xyz, p), dot(L.p[HEAD + 2].xyz, p), dot(L.p[HEAD + 3].xyz, p));
        near = dot(e, e) < 1e-2;
        q = L.p[STEPS] + e;
        d2 = L.p[START].x;
        trap = vec4f(0.0);
        weight = 0.0;
    }
    var r2 = dot(q, q);
    var classic = vec4f(1e9);
    let count = select(11, i32(L.p[COUNTS].x), free);
    var before = 0.0;
    var part = 1.0;
    share = 1.0;
    for (var i = 0; i < count; i++) {
        if (free && i == count - 1) {
            // Dernier tour : il arrive peu à peu avec la profondeur.
            before = 0.25 * log(max(r2, 1e-9)) * sqrt(r2) / d2;
            part = L.p[COUNTS].y;
            share = part;
        }
        // Dérivée au carré, ou simple en vol libre : au fond, son carré déborderait.
        d2 *= select(4.0 * r2, 2.0 * sqrt(r2), free);
        if (near) {
            let o = L.p[STEPS + i];
            e = vec4f((2.0 * o.x + e.x) * e.x - dot(2.0 * o.yzw + e.yzw, e.yzw), 2.0 * (o.x * e.yzw + e.x * o.yzw + e.x * e.yzw));
            near = dot(e, e) < 1e-2 && i + 1 < i32(L.p[COUNTS].w);
        }
        if (free && i + 1 < i32(L.p[COUNTS].w) && (near || dot(e, e) < 1e-2)) { q = L.p[STEPS + i + 1] + e; }
        else { q = vec4f(q.x * q.x - dot(q.yzw, q.yzw), 2.0 * q.x * q.yzw) + c; }
        r2 = dot(q, q);
        if (free) { tint(q.xyz, d2); classic = mix(classic, min(classic, vec4f(abs(q.xyz), r2)), part); } else { trap = min(trap, vec4f(abs(q.xyz), r2)); }
        if (r2 > 64.0) { break; }
    }
    if (free) {
        settle_tint(classic);
        return mix(before, 0.25 * log(max(r2, 1e-9)) * sqrt(r2) / d2, part);
    }
    return 0.25 * log(max(r2, 1e-9)) * sqrt(r2 / max(d2, 1e-12));
}
