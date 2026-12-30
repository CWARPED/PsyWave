// Rendu des volumes par avancées successives : on progresse de la distance libre
// estimée par `de`. Les longueurs sont comptées en « unités de vue » (p[8].w) : dans un
// zoom sans fin, l'image est la même à toutes les échelles.
fn map(q: vec3f) -> f32 {
    return de(L.p[0].xyz + q * L.p[8].w) / L.p[8].w;
}

// Couleur des zooms sans fin : seuls comptent les niveaux proches de l'échelle de la vue,
// avec un poids continu, pour que l'échange de caméra soit invisible.
fn tint(p: vec3f, s: f32) {
    if (!painting) { return; }
    let x = log(s * L.p[8].w);
    let w = exp(-0.55 * (x - 1.4) * (x - 1.4));
    let r2 = dot(p, p);
    trap += w * vec4f(abs(p), r2) / (1.0 + 0.3 * r2);
    weight += w;
}

fn safe(v: vec3f) -> vec3f {
    let l = length(v);
    if (l > 1e-12) { return v / l; }
    return -L.p[3].xyz;
}
fn normal(p: vec3f, e: f32) -> vec3f {
    let k = vec2f(1.0, -1.0);
    return safe(k.xyy * map(p + k.xyy * e) + k.yyx * map(p + k.yyx * e)
        + k.yxy * map(p + k.yxy * e) + k.xxx * map(p + k.xxx * e));
}

// `dir` est compté depuis la caméra dans les zooms sans fin.
fn sky(dir: vec3f) -> vec3f {
    let h = 0.5 + 0.5 * dot(dir, normalize(vec3f(0.3, 0.2, 0.9)));
    let sway = 0.5 + 0.5 * sin(dir.x * 3.0 + L.jitter.z * 0.05 + 2.0 * sin(dir.y * 2.0));
    let base = mix(L.pal[0].rgb, L.pal[1].rgb, h * 0.6) * 0.45;
    return base + palette(L.color.x + 0.3 * h) * 0.035 * sway * (1.0 + 1.5 * L.music.x);
}

@fragment fn fs(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let aspect = L.res.x * L.res.w;
    let uv = ((frag.xy + L.jitter.xy) * L.res.zw * 2.0 - 1.0) * vec2f(aspect, -1.0);
    let dive = L.p[3].w > 0.5;
    let ro = L.p[0].xyz;
    let fov = L.p[1].w;
    let rd = normalize(L.p[3].xyz + fov * (uv.x * L.p[1].xyz + uv.y * L.p[2].xyz));
    let cone = fov * 2.0 * L.res.w; // taille d'un pixel à distance 1

    let cam = mat3x3f(L.p[1].xyz, L.p[2].xyz, L.p[3].xyz);
    let sky_dir = select(rd, rd * cam, dive);

    // Sphère englobante : rien à calculer dehors.
    let bd = dot(ro, rd);
    let disc = bd * bd - dot(ro, ro) + BOUND;
    let far = 40.0 * L.p[8].w;
    if (!dive && (disc < 0.0 || (-bd + sqrt(max(disc, 0.0))) < 0.0)) { return vec4f(sky(sky_dir), far); }
    var t = select(max(-bd - sqrt(max(disc, 0.0)), 0.0), 0.0, dive);
    let t_max = select(-bd + sqrt(max(disc, 0.0)), 9.0, dive);

    var hit = false;
    var steps = 0.0;
    var halo = 1e9;
    for (var i = 0; i < 160; i++) {
        // Agrandissement au-delà duquel un détail tient dans moins d'un pixel.
        fine = 1.2 * L.color.z / (cone * max(t, 0.02) * L.p[8].w);
        let dist = map(rd * t);
        halo = min(halo, dist / max(t, 1e-3));
        let limit = cone * t * 0.6 / L.color.z;
        if (dist < limit) { hit = true; break; }
        t += dist;
        // Le dernier pas compte peu à peu : un compte entier dessinerait des arcs.
        steps += clamp(dist / max(limit, 1e-9) - 1.0, 0.0, 1.0);
        if (t > t_max) { break; }
    }
    let glow_col = mix(L.glow.rgb, palette(L.color.x + 0.5), 0.5);
    if (!hit) {
        var col = sky(sky_dir);
        col += glow_col * exp(-halo * 150.0) * select(smoothstep(0.0, 0.25, disc), 0.5, dive) * (0.06 + 0.28 * L.music.x);
        return vec4f(col, far);
    }

    let p = rd * t;
    let eps = cone * t;
    painting = true;
    _ = map(p);
    painting = false;
    let tr = trap;
    var n: vec3f;
    if (SHEET) {
        // Paroi sans épaisseur : on mesure devant elle, jamais à cheval sur ses deux faces.
        n = normal(p - rd * eps * 2.0, eps);
        n = normal(p + n * eps * 2.5, eps);
    } else {
        n = normal(p, eps);
    }
    // Lumière principale qui tourne lentement, plus une lampe portée par la caméra.
    let la = L.jitter.z * 0.07;
    let sun = select(normalize(vec3f(cos(la), sin(la), 0.75)), cam * normalize(vec3f(0.9 * cos(la), 0.7, -0.35 + 0.5 * sin(la))), dive);
    fine *= 0.25; // ombres et creux : un relief plus grossier suffit
    var shadow = 1.0;
    var s = eps * 4.0;
    // Ombres désactivées : une pénombre moyenne garde le relief lisible.
    if (L.color.w < 0.5) { shadow = 0.7; s = 9.0; }
    // Pas un peu différents à chaque pixel et à chaque image : le lissage efface les paliers.
    let grain = fract(52.982919 * fract(dot(frag.xy + 37.0 * L.jitter.xy, vec2f(0.06711056, 0.00583715))));
    s *= 1.0 + grain;
    for (var i = 0; i < 32; i++) {
        if (s > 1.5) { break; }
        let q = p + n * eps * 2.0 + sun * s;
        let h = map(q);
        shadow = min(shadow, 14.0 * h / s);
        if (shadow < 0.01) { break; }
        s += clamp(h * (0.6 + 0.4 * grain), eps, 0.2);
    }
    shadow = clamp(shadow, 0.0, 1.0);
    var ao = 0.0;
    var w = 1.0;
    for (var i = 1; i <= 4; i++) {
        let h = 0.012 * f32(i * i);
        ao += w * max(h - 2.0 * map(p + n * h), 0.0) / h;
        w *= 0.6;
    }
    // Jamais tout à fait noir : le fond des creux garde une lueur.
    ao = mix(0.22, 1.0, clamp(1.0 - 0.55 * ao, 0.0, 1.0)) * exp(-steps * 0.006);

    let tone = L.color.x + select(0.55 * sqrt(tr.w) + 0.35 * tr.x, 0.8 * sqrt(tr.w) + 1.1 * tr.x - 0.9 * tr.y, dive);
    var albedo = palette(tone);
    albedo = mix(albedo, palette(tone + 0.4), smoothstep(0.25, 0.0, tr.z) * 0.6);
    let grey = dot(albedo, vec3f(0.3, 0.5, 0.2));
    albedo = max(mix(vec3f(grey), albedo, 1.35), vec3f(0.0)) * 1.05 + select(0.01, 0.035, dive);

    let diff = max(dot(n, sun), 0.0) * shadow;
    let head = clamp(dot(n, -rd), 0.0, 1.0);
    let half_v = normalize(sun - rd);
    let spec = pow(max(dot(n, half_v), 0.0), 48.0) * shadow;
    let rim = pow(1.0 - head, 4.0);
    let beat = 1.0 + 0.35 * L.music.x;

    var col = albedo * diff * vec3f(1.0, 0.94, 0.85) * select(1.9, 1.15, SHEET);
    col += albedo * ao * mix(L.pal[1].rgb, vec3f(0.45, 0.5, 0.6), 0.6) * 0.9;
    col += albedo * head * ao * 0.7 / (1.0 + 2.5 * t * t) * beat;
    col += L.glow.rgb * spec * (0.5 + 2.2 * L.music.z);
    col += sky(select(reflect(rd, n), reflect(rd, n) * cam, dive)) * rim * ao * 1.5;
    // Veines lumineuses au creux de la forme : le kick les allume.
    let vein = select(exp(-tr.y * 34.0) + 0.7 * exp(-tr.x * 40.0), 1.2 * exp(-tr.z * 9.0), dive);
    col += glow_col * vein * ao * (0.10 + 1.5 * L.music.z);

    // Profondeur : les lointains se fondent dans le ciel.
    let fog = 1.0 - exp(-select(0.16, 0.10, dive) * t * t);
    col = mix(col, sky(sky_dir) * select(1.6, 1.0, dive), fog);
    return vec4f(max(col, vec3f(0.0)), t * L.p[8].w);
}
