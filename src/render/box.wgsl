// Doit rester identique à `scene/orbit.rs::box_distance`.
const BOUND: f32 = 3.2;
const SIZE: f32 = 2.6;

fn de(p: vec3f) -> f32 {
    let scale = L.p[FORM].x;
    let inner = L.p[FORM].y;
    let free = free_flight();
    let q = (p + select(vec3f(0.0), L.p[ORIGIN].xyz, free)) * SIZE;
    var z = q;
    var e = p * SIZE; // écart à la caméra, en vol libre
    var near = free;
    let move_ = e;
    var dr = 1.0;
    if (free) {
        e = vec3f(dot(L.p[HEAD].xyz, p), dot(L.p[HEAD + 1].xyz, p), dot(L.p[HEAD + 2].xyz, p));
        dr = L.p[START].x;
        near = dot(e, e) < 1e-2;
        z = L.p[STEPS].xyz + e;
        trap = vec4f(0.0);
        weight = 0.0;
    }
    if (!free) { trap = vec4f(1e9); }
    var classic = vec4f(1e9);
    let count = select(11, i32(L.p[COUNTS].x), free);
    var before = 0.0;
    var part = 1.0;
    share = 1.0;
    for (var i = 0; i < count; i++) {
        if (free && i == count - 1) {
            // Dernier tour : il arrive peu à peu avec la profondeur.
            before = 0.8 * (length(z) - (abs(scale) - 1.0)) / dr / SIZE;
            part = L.p[COUNTS].y;
            share = part;
        }
        if (near) {
            let o = L.p[STEPS + 2 * i];
            let g = L.p[STEPS + 2 * i + 1];
            let side = select(vec3f(-1.0), vec3f(1.0), o.xyz >= vec3f(0.0));
            let out = g.xyz < vec3f(0.0);
            let beyond = side * e > g.xyz;
            let turned = select(2.0 * side * g.xyz - e, e - 2.0 * side * g.xyz, out);
            let f = select(select(e, -e, out), turned, beyond != out);
            let base = select(o.xyz, 2.0 * side - o.xyz, out);
            let r2 = dot(base + f, base + f);
            let along = 2.0 * dot(base, f) + dot(f, f);
            // Variation du rayon, bornée comme lui, sans perte de chiffres.
            let a_low = g.w < 0.0;
            let a_high = o.w > 0.0;
            let b_low = g.w + along < 0.0;
            let b_high = o.w + along > 0.0;
            var w = along;
            if ((a_low && b_low) || (a_high && b_high)) { w = 0.0; }
            else if (a_low) { w = select(g.w + along, 1.0 - inner, b_high); }
            else if (a_high) { w = select(o.w + along, inner - 1.0, b_low); }
            else if (b_low) { w = -g.w; }
            else if (b_high) { w = -o.w; }
            let ka = 1.0 / clamp(dot(base, base), inner, 1.0);
            let k = 1.0 / clamp(r2, inner, 1.0);
            e = scale * (f * k - base * (w * k * ka)) + move_;
            dr = dr * k * abs(scale) + 1.0;
            let folded = base + f;
            tint(folded, dr * SIZE);
            if (i < 7) { classic = mix(classic, min(classic, vec4f(abs(folded * k * scale + q) * 0.5, r2 * 0.6)), part); }
            near = i + 1 < i32(L.p[COUNTS].w) && dot(e, e) < 1e-2;
            if (i + 1 < i32(L.p[COUNTS].w)) { z = L.p[STEPS + 2 * (i + 1)].xyz + e; } else { z = folded * k * scale + q; }
            continue;
        }
        if (free && dot(z, z) > 1e4) { break; }
        z = clamp(z, vec3f(-1.0), vec3f(1.0)) * 2.0 - z;
        let r2 = dot(z, z);
        let k = 1.0 / clamp(r2, inner, 1.0);
        let folded = z;
        z = z * k * scale + q;
        dr = dr * k * abs(scale) + 1.0;
        if (free) {
            tint(folded, dr * SIZE);
            if (i < 7) { classic = mix(classic, min(classic, vec4f(abs(z) * 0.5, r2 * 0.6)), part); }
        }
        else if (i < 7) { trap = min(trap, vec4f(abs(z) * 0.5, r2 * 0.6)); }
    }
    if (free) { settle_tint(classic); }
    return mix(before, 0.8 * (length(z) - (abs(scale) - 1.0)) / dr / SIZE, part);
}
