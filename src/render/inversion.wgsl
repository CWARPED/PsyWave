// Formes à inversions, zoom sans fin. Doit rester identique à `scene/folds.rs`.
// Près du point fixe, on suit seulement l'écart à sa trajectoire (`STOPS`) : le 32 bits
// garde alors tous ses chiffres.
const BOUND: f32 = 0.0;

fn solid(p: vec3f) -> f32 {
    if (BUBBLES) { return length(p) - L.p[TURN].w; }
    let rxy = length(p.xy);
    return max(rxy - 0.92784, abs(rxy * p.z) / max(length(p), 1e-6));
}

// Vol libre : parois vues de la caméra, en unités de vue. Au-delà, un miroir, ou un saut
// rangé dans la longueur de la normale.
fn enter(x: vec3f) -> vec3f {
    var q = x;
    for (var i = WALLS; i < WALLS + i32(L.p[COUNTS].z); i++) {
        let w = L.p[i];
        let l = select(1.0, length(w.xyz), dot(w.xyz, w.xyz) > 4.0);
        let d = dot(q, w.xyz) / l + w.w;
        if (d < 0.0) { q -= w.xyz / l * select(2.0 * d, 10.0 - l, l > 4.0); }
    }
    return q;
}

fn de(x0: vec3f) -> f32 {
    let scale = L.p[FORM].x;
    let cycle = i32(L.p[FORM].y);
    let size = vec3f(L.p[TURN].w, L.p[TURN + 1].w, L.p[TURN + 2].w);
    var x = x0;
    let free = free_flight();
    var at = STOPS;
    var q: vec3f;
    if (free) {
        q = enter(x / view_unit());
        x = vec3f(dot(L.p[MATRIX].xyz, q), dot(L.p[MATRIX + 1].xyz, q), dot(L.p[MATRIX + 2].xyz, q));
        at = WALLS + i32(L.p[COUNTS].z);
    }
    var p = L.p[at].xyz + x;
    var s = 1.0;
    var near = true;
    var after = 0;
    var d = 1e9;
    trap = vec4f(0.0);
    weight = 1e-4;
    for (var i = 0; i < 40 + i32(L.p[FORM].z) * 40; i++) {
        if (free && near) {
            let o = L.p[at + 2 * i].xyz;
            if (dot(x, x) > 9e-4 || i + 1 >= i32(L.p[COUNTS].w)) {
                near = false;
                p = o + x;
            } else {
                // Écart à la caméra suivi exactement, même quand un repli les sépare.
                let g = L.p[at + 2 * i + 1];
                let side = select(vec3f(-1.0), vec3f(1.0), o >= vec3f(0.0));
                let beyond = side * x > g.xyz;
                let out = g.xyz < vec3f(0.0);
                let same = select(x, -x, out);
                let other = select(2.0 * side * g.xyz - x, x - 2.0 * side * g.xyz, out);
                x = select(same, other, beyond != out);
                let base = select(o, 2.0 * size * side - o, out);
                p = base + x;
                d = min(d, solid(p) / s);
                tint(p, s);
                let b2 = dot(base, base);
                let along = 2.0 * dot(base, x) + dot(x, x);
                let r2 = max(b2 + along, 1e-9);
                let mine = BUBBLES || g.w + along < 0.0;
                let camera = BUBBLES || g.w < 0.0;
                if (mine && camera) { x = (x * b2 - base * along) * (scale / (r2 * b2)); }
                else if (camera) { x += base * (g.w / b2); }
                else if (mine) { x -= p * ((g.w + along) / r2); }
                if (mine) { s *= scale / r2; }
                if (s > fine) { break; }
                continue;
            }
        }
        let stop = L.p[STOPS + i % max(cycle, 1)].xyz;
        if (near && dot(x, x) > L.p[STOPS + i % max(cycle, 1)].w) {
            near = false;
            p = stop + x;
        }
        // Bulles : hors de la trajectoire suivie, la distance ne change plus après quelques tours.
        if (BUBBLES && !near && !painting) {
            after += 1;
            if (after > 20) { break; }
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
    if (free) {
        // Parois de copies bien plus grandes : elles paraissent plates.
        for (var i = 0; i < i32(L.p[FORM].w); i++) {
            let f = L.p[i32(L.p[FORM].y) + i];
            let v = dot(f.xyz, q) + f.w;
            d = min(d, select(abs(v), 0.25 * v, dot(f.xyz, f.xyz) > 4.0) * view_unit());
        }
    }
    return 0.7 * d;
}
