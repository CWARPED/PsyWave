// Formes repliées à zoom sans fin. Doit rester identique à `scene/folds.rs`.
// FOLD : 0 éponge, 1 cristal, 2 octaèdre, 3 icosaèdre et dodécaèdre, 4 flocon,
// 5 arbre, 6 hybride. Constante : la carte ne garde que le code utile.
const BOUND: f32 = 0.0;
const ICOSA: vec3f = vec3f(-0.5, -0.809017, 0.309017);

fn mirror(p: vec3f, n: vec3f) -> vec3f { return p - 2.0 * min(dot(p, n), 0.0) * n; }
fn sorted(v: vec3f) -> vec3f {
    var p = v;
    if (p.x < p.y) { p = p.yxz; }
    if (p.x < p.z) { p = p.zyx; }
    if (p.y < p.z) { p = p.xzy; }
    return p;
}
fn tetra(v: vec3f) -> vec3f {
    var p = v;
    if (p.x + p.y < 0.0) { p = vec3f(-p.y, -p.x, p.z); }
    if (p.x + p.z < 0.0) { p = vec3f(-p.z, p.y, -p.x); }
    if (p.y + p.z < 0.0) { p = vec3f(p.x, -p.z, -p.y); }
    return p;
}
fn folded(v: vec3f, n: i32) -> vec3f {
    var p = v;
    if (FOLD == 1) { return tetra(p); }
    if (FOLD == 3) {
        for (var i = 0; i < 5; i++) { p = mirror(vec3f(abs(p.xy), p.z), ICOSA); }
        return p;
    }
    if (FOLD == 4) {
        p = mirror(abs(p), vec3f(0.8660254, -0.5, 0.0));
        p = mirror(p, vec3f(0.5, -0.8660254, 0.0));
        if (p.z > p.x) { p = p.zyx; }
        return p;
    }
    if (FOLD == 5) { return vec3f(abs(p.x), p.y, abs(p.z)); }
    if (FOLD == 6 && (n & 1) == 1) { return tetra(p); }
    return sorted(abs(p));
}
fn trunk(p: vec3f, scale: f32) -> f32 {
    let h = clamp(p.y, 0.0, 1.0);
    return length(p - vec3f(0.0, h, 0.0)) - L.p[13].x * (1.0 + h * (1.0 / scale - 1.0));
}
fn blend(a: f32, b: f32, k: f32) -> f32 {
    let h = max(k - abs(a - b), 0.0) / k;
    return min(a, b) - h * h * k * 0.25;
}

fn de(x: vec3f) -> f32 {
    let scale = L.p[9].x;
    let shift = vec3f(L.p[10].w, L.p[11].w, L.p[12].w);
    var p = L.p[8].xyz + x;
    var s = 1.0;
    trap = vec4f(0.0);
    weight = 1e-4;
    var d = 0.0;
    if (FOLD == 5) { d = trunk(p, scale); }
    // Rayon qui contient toutes les branches restantes.
    let crown = 1.0 / (1.0 - 1.0 / scale) + 0.4;
    for (var i = 0; i < 40; i++) {
        p = folded(p, i);
        let q = scale * vec3f(dot(L.p[10].xyz, p), dot(L.p[11].xyz, p), dot(L.p[12].xyz, p));
        p = q - shift;
        if ((FOLD == 0 || (FOLD == 6 && (i & 1) == 0)) && q.z < 0.5 * shift.z) { p.z = q.z; }
        s *= scale;
        tint(p, s);
        if (FOLD == 5) { d = blend(d, trunk(p, scale) / s, 0.10 / s); }
        if (FOLD == 5 && !painting && (length(p) - crown) / s > d) { break; }
        // Détails plus fins qu'un pixel : inutiles.
        if (dot(p, p) > 400.0 || s > fine) { break; }
    }
    trap /= weight;
    if (FOLD == 5) { return 0.8 * d; }
    return (length(p) - 1.0) / s;
}
