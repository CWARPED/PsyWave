// Formes repliées à zoom sans fin. Doit rester identique à `scene/infinite.rs::Shape`.
const BOUND: f32 = 0.0;

fn de(p0: vec3f) -> f32 {
    let scale = L.p[9].x;
    let crystal = L.p[9].z > 0.5;
    let shift = vec3f(L.p[10].w, L.p[11].w, L.p[12].w) * (scale - 1.0);
    var p = p0;
    var s = 1.0;
    var sum = vec4f(0.0);
    var weight = 1e-4;
    for (var i = 0; i < i32(L.p[9].y); i++) {
        if (crystal) {
            if (p.x + p.y < 0.0) { p = vec3f(-p.y, -p.x, p.z); }
            if (p.x + p.z < 0.0) { p = vec3f(-p.z, p.y, -p.x); }
            if (p.y + p.z < 0.0) { p = vec3f(p.x, -p.z, -p.y); }
        } else {
            p = abs(p);
            if (p.x < p.y) { p = p.yxz; }
            if (p.x < p.z) { p = p.zyx; }
            if (p.y < p.z) { p = p.xzy; }
        }
        let q = scale * vec3f(dot(L.p[10].xyz, p), dot(L.p[11].xyz, p), dot(L.p[12].xyz, p));
        p = q - shift;
        if (!crystal && q.z < 0.5 * shift.z) { p.z = q.z; }
        s *= scale;
        // Couleur : seuls comptent les niveaux proches de l'échelle de la vue, avec un
        // poids continu, pour que l'échange de caméra soit invisible.
        let x = log(s * L.p[8].w);
        let w = exp(-0.55 * (x - 1.4) * (x - 1.4));
        let r2 = dot(p, p);
        sum += w * vec4f(abs(p), r2) / (1.0 + 0.3 * r2);
        weight += w;
        // Détails plus fins qu'un pixel : inutiles.
        if (r2 > 400.0 || s > fine) { break; }
    }
    trap = sum / weight;
    return (length(p) - 1.0) / s;
}
