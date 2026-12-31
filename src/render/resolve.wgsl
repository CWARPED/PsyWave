// Lissage dans le temps : chaque image est décalée d'une fraction de pixel et
// fusionnée avec les précédentes, déplacées selon le mouvement connu de la vue.
@group(0) @binding(1) var cur: texture_2d<f32>;
@group(0) @binding(2) var hist: texture_2d<f32>;
@group(0) @binding(3) var smp: sampler;

fn ycc(c: vec3f) -> vec3f {
    return vec3f(dot(c, vec3f(0.25, 0.5, 0.25)), dot(c, vec3f(0.5, 0.0, -0.5)), dot(c, vec3f(-0.25, 0.5, -0.25)));
}
fn rgb(c: vec3f) -> vec3f {
    return vec3f(c.x + c.y - c.z, c.x + c.z, c.x - c.y - c.z);
}
// Compression : un point très lumineux ne domine pas la moyenne (pas de scintillement).
fn squash(c: vec3f) -> vec3f { return c / (1.0 + max(c.r, max(c.g, c.b))); }
fn unsquash(c: vec3f) -> vec3f { return c / max(1.0 - max(c.r, max(c.g, c.b)), 1e-3); }

fn previous(uv: vec2f, depth: f32) -> vec2f {
    let aspect = L.out_res.x * L.out_res.w;
    let s = (uv * 2.0 - 1.0) * vec2f(aspect, -1.0);
    var o: vec2f;
    if (L.color.y < 0.5) {
        let k = L.p[MAP_MOVE].xy;
        let v = s + L.p[MAP_REF].zw;
        o = vec2f(v.x * k.x - v.y * k.y, v.x * k.y + v.y * k.x) - L.p[MAP_MOVE].zw;
    } else {
        let fov = fov_width();
        let rd = normalize(L.p[AHEAD].xyz + fov * (s.x * L.p[RIGHT].xyz + s.y * L.p[UP].xyz));
        // En unités de vue : compté dans le monde, l'écart passerait sous la borne en
        // profondeur, et l'ancienne image glisserait par-dessus la nouvelle.
        let w = (L.p[EYE].xyz - L.p[OLD_EYE].xyz) / view_unit() + rd * depth;
        let z = max(dot(w, L.p[OLD_AHEAD].xyz), 1e-4) * fov;
        o = vec2f(dot(w, L.p[OLD_RIGHT].xyz), dot(w, L.p[OLD_UP].xyz)) / z;
    }
    return (o * vec2f(1.0 / aspect, -1.0)) * 0.5 + 0.5;
}

// Relecture bicubique : la bilinéaire ramollirait l'image un peu plus à chaque fois.
fn history(uv: vec2f) -> vec3f {
    let size = L.out_res.xy;
    let pos = uv * size;
    let c = floor(pos - 0.5) + 0.5;
    let f = pos - c;
    let w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    let w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    let w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    let w3 = f * f * (-0.5 + 0.5 * f);
    let w12 = w1 + w2;
    let t0 = (c - 1.0) / size;
    let t3 = (c + 2.0) / size;
    let t12 = (c + w2 / w12) / size;
    var s = vec4f(0.0);
    s += vec4f(textureSampleLevel(hist, smp, vec2f(t12.x, t0.y), 0.0).rgb, 1.0) * w12.x * w0.y;
    s += vec4f(textureSampleLevel(hist, smp, vec2f(t0.x, t12.y), 0.0).rgb, 1.0) * w0.x * w12.y;
    s += vec4f(textureSampleLevel(hist, smp, t12, 0.0).rgb, 1.0) * w12.x * w12.y;
    s += vec4f(textureSampleLevel(hist, smp, vec2f(t3.x, t12.y), 0.0).rgb, 1.0) * w3.x * w12.y;
    s += vec4f(textureSampleLevel(hist, smp, vec2f(t12.x, t3.y), 0.0).rgb, 1.0) * w12.x * w3.y;
    return max(s.rgb / s.w, vec3f(0.0));
}

@fragment fn fs(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let uv = frag.xy * L.out_res.zw;
    let pos = uv * L.res.xy;
    let base = vec2i(floor(pos));
    let top = vec2i(L.res.xy) - 1;
    var sum = vec4f(0.0);
    var m1 = vec3f(0.0);
    var m2 = vec3f(0.0);
    var near = 1e9;
    let sharp = 1.6 * min(L.out_res.x / L.res.x, 2.0);
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let at = clamp(base + vec2i(i, j), vec2i(0), top);
            let s = textureLoad(cur, at, 0);
            let c = ycc(squash(s.rgb));
            let d = vec2f(base + vec2i(i, j)) + 0.5 + L.jitter.xy - pos;
            sum += vec4f(c, 1.0) * exp(-dot(d, d) * sharp);
            m1 += c;
            m2 += c * c;
            near = min(near, s.a);
        }
    }
    let now = sum.rgb / sum.a;
    let old_uv = previous(uv, near);
    let inside = all(old_uv > vec2f(0.0)) && all(old_uv < vec2f(1.0));
    if (L.jitter.w < 0.5 || !inside) { return vec4f(unsquash(rgb(now)), 1.0); }
    m1 /= 9.0;
    let dev = sqrt(max(m2 / 9.0 - m1 * m1, vec3f(0.0))) * 1.25;
    let old = clamp(ycc(squash(history(old_uv))), m1 - dev, m1 + dev);
    // Un échantillon tombé près du centre du pixel compte davantage.
    // Zoom rapide : l'ancienne image, agrandie à chaque fois, se ramollit ; la nouvelle pèse plus.
    let step = 4.0 * L.out_res.zw;
    let gx = length((previous(uv + vec2f(step.x, 0.0), near) - old_uv) * L.out_res.xy) * 0.25;
    let gy = length((previous(uv + vec2f(0.0, step.y), near) - old_uv) * L.out_res.xy) * 0.25;
    let grown = clamp(1.0 - min(gx, gy), 0.0, 0.08);
    let k = mix(0.06, 0.16, clamp(sum.a - 0.6, 0.0, 1.0)) + 2.0 * grown;
    return vec4f(unsquash(clamp(rgb(mix(old, now, k)), vec3f(0.0), vec3f(0.998))), 1.0);
}
