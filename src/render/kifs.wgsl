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
    return length(p - vec3f(0.0, h, 0.0)) - L.p[SKY_UP].x * (1.0 + h * (1.0 / scale - 1.0));
}
fn blend(a: f32, b: f32, k: f32) -> f32 {
    let h = max(k - abs(a - b), 0.0) / k;
    return min(a, b) - h * h * k * 0.25;
}

// Vol libre : parois vues de la caméra, en unités de vue. Au-delà, un miroir, ou un saut
// rangé dans la longueur de la normale.
fn enter(x: vec3f) -> vec3f {
    var q = x;
    cut = 1e9;
    for (var i = WALLS; i < WALLS + i32(L.p[COUNTS].z); i++) {
        let w = L.p[i];
        let l = select(1.0, length(w.xyz), dot(w.xyz, w.xyz) > 4.0);
        let d = dot(q, w.xyz) / l + w.w;
        if (l > 4.0) { cut = min(cut, abs(d)); }
        if (d < 0.0) { q -= w.xyz / l * select(2.0 * d, 10.0 - l, l > 4.0); }
    }
    return q;
}

fn de(x: vec3f) -> f32 {
    let scale = L.p[FORM].x;
    let shift = vec3f(L.p[TURN].w, L.p[TURN + 1].w, L.p[TURN + 2].w);
    var p = L.p[ORIGIN].xyz + x;
    var s = 1.0;
    trap = vec4f(0.0);
    weight = 1e-4;
    var start = 0;
    var near = false;
    var e = x;
    var steps = 0;
    if (free_flight()) {
        // Vol libre : les tours plus grands que la vue se résument à quelques parois, puis à
        // une rotation. L'arbre suit ensuite l'écart à la caméra, tour par tour.
        let q = enter(x / view_unit());
        e = vec3f(dot(L.p[MATRIX].xyz, q), dot(L.p[MATRIX + 1].xyz, q), dot(L.p[MATRIX + 2].xyz, q));
        p = vec3f(L.p[MATRIX].w, L.p[MATRIX + 1].w, L.p[MATRIX + 2].w) + e;
        s = L.p[COUNTS].x;
        start = i32(L.p[COUNTS].y);
        steps = WALLS + i32(L.p[COUNTS].z);
        near = FOLD == 5;
    }
    var d = 0.0;
    if (FOLD == 5) { d = trunk(p, scale); }
    // Rayon qui contient toutes les branches restantes.
    let crown = 1.0 / (1.0 - 1.0 / scale) + 0.4;
    for (var i = start; i < start + 40 + steps; i++) {
        if (FOLD == 5 && near) {
            // Miroirs en x et z, exacts même tout contre eux.
            let o = L.p[steps + i].xz;
            let side = select(vec2f(-1.0), vec2f(1.0), o >= vec2f(0.0));
            let over = side * e.xz < -abs(o);
            let m = select(side * e.xz, -side * e.xz - 2.0 * abs(o), over);
            e = scale * vec3f(dot(L.p[TURN].xyz, vec3f(m.x, e.y, m.y)), dot(L.p[TURN + 1].xyz, vec3f(m.x, e.y, m.y)), dot(L.p[TURN + 2].xyz, vec3f(m.x, e.y, m.y)));
            near = i + 1 < i32(L.p[COUNTS].w);
            if (near) { p = L.p[steps + i + 1].xyz + e; } else { p = folded(p, i); p = scale * vec3f(dot(L.p[TURN].xyz, p), dot(L.p[TURN + 1].xyz, p), dot(L.p[TURN + 2].xyz, p)) - shift; }
            s *= scale;
            tint(p, s);
            d = blend(d, trunk(p, scale) / s, 0.10 / s);
            if (!painting && (length(p) - crown) / s > d) { break; }
            if (dot(p, p) > 400.0 || s > fine) { break; }
            continue;
        }
        p = folded(p, i);
        let q = scale * vec3f(dot(L.p[TURN].xyz, p), dot(L.p[TURN + 1].xyz, p), dot(L.p[TURN + 2].xyz, p));
        p = q - shift;
        if (FOLD == 6 && (i & 1) == 0 && free_flight()) {
            // Une petite coupure cache peu de chose : on la relâche peu à peu, sinon elle freine tout.
            let size = s * scale * view_unit();
            cut = min(cut, abs(q.z - 0.5 * shift.z) / size + 0.5 * smoothstep(0.15, 1.0, size));
        }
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
