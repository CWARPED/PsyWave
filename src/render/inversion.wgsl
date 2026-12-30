// Formes à inversions, zoom sans fin. Doit rester identique à `scene/folds.rs`.
// Près du point fixe, on suit seulement l'écart à sa trajectoire (p[16..]) : le 32 bits
// garde alors tous ses chiffres.
const BOUND: f32 = 0.0;

fn solid(p: vec3f) -> f32 {
    if (BUBBLES) { return length(p) - L.p[10].w; }
    let rxy = length(p.xy);
    return max(rxy - 0.92784, abs(rxy * p.z) / max(length(p), 1e-6));
}

fn de(x0: vec3f) -> f32 {
    let scale = L.p[9].x;
    let cycle = i32(L.p[9].y);
    let size = vec3f(L.p[10].w, L.p[11].w, L.p[12].w);
    var x = x0;
    var p = L.p[16].xyz + x;
    var s = 1.0;
    var near = true;
    var d = 1e9;
    trap = vec4f(0.0);
    weight = 1e-4;
    for (var i = 0; i < 40 + i32(L.p[9].z * L.p[9].y); i++) {
        let stop = L.p[16 + i % cycle].xyz;
        if (near && dot(x, x) > L.p[16 + i % cycle].w) {
            near = false;
            p = stop + x;
        }
        let origin = select(p, stop, near);
        var sgn = vec3f(1.0);
        var base: vec3f;
        if (BUBBLES) {
            base = origin - 2.0 * floor(0.5 * origin + 0.5);
        } else {
            let out = abs(origin) > size;
            sgn = select(sgn, vec3f(-1.0), out);
            base = select(origin, 2.0 * size * sign(origin) - origin, out);
        }
        x *= sgn;
        p = select(base, base + x, near);
        d = min(d, solid(p) / s);
        tint(p, s);
        let r2 = dot(p, p);
        if (BUBBLES || r2 < scale) {
            let k = scale / max(r2, 1e-9);
            if (near) {
                let b2 = dot(base, base);
                x = (x * b2 - base * (2.0 * dot(base, x) + dot(x, x))) * (k / b2);
            }
            p *= k;
            s *= k;
        } else if (!near && !painting && all(sgn > vec3f(0.0))) {
            break; // ni pli ni inversion : les tours suivants ne changeraient plus rien
        }
        if (s > fine) { break; }
    }
    trap /= weight;
    return 0.7 * d;
}
