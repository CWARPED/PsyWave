// Mandelbulb par avancées successives : on progresse de la distance libre estimée.
// `de` doit rester identique à `scene/bulb.rs::distance`.
var<private> trap: vec4f;

fn de(p: vec3f) -> f32 {
    let power = L.p[0].w;
    let twist = L.p[2].w;
    var z = p;
    var dr = 1.0;
    var r = 0.0;
    trap = vec4f(1e9);
    for (var i = 0; i < 8; i++) {
        r = length(z);
        if (r > 2.0) { break; }
        let theta = acos(clamp(z.z / max(r, 1e-9), -1.0, 1.0)) * power + twist;
        let phi = atan2(z.y, z.x) * power + twist;
        let rp = pow(max(r, 1e-9), power - 1.0);
        dr = rp * power * dr + 1.0;
        z = rp * r * vec3f(sin(theta) * cos(phi), sin(theta) * sin(phi), cos(theta)) + p;
        trap = min(trap, vec4f(abs(z), dot(z, z)));
    }
    return 0.5 * log(max(r, 1e-9)) * r / dr;
}

fn normal(p: vec3f, e: f32) -> vec3f {
    let k = vec2f(1.0, -1.0);
    return normalize(k.xyy * de(p + k.xyy * e) + k.yyx * de(p + k.yyx * e)
        + k.yxy * de(p + k.yxy * e) + k.xxx * de(p + k.xxx * e));
}

fn sky(dir: vec3f) -> vec3f {
    let h = 0.5 + 0.5 * dot(dir, normalize(vec3f(0.3, 0.2, 0.9)));
    let sway = 0.5 + 0.5 * sin(dir.x * 3.0 + L.jitter.z * 0.05 + 2.0 * sin(dir.y * 2.0));
    let base = mix(L.pal[0].rgb, L.pal[1].rgb, h * 0.6) * 0.45;
    return base + palette(L.color.x + 0.3 * h) * 0.035 * sway * (1.0 + 1.5 * L.music.x);
}

@fragment fn fs(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let aspect = L.res.x * L.res.w;
    let uv = ((frag.xy + L.jitter.xy) * L.res.zw * 2.0 - 1.0) * vec2f(aspect, -1.0);
    let ro = L.p[0].xyz;
    let fov = L.p[1].w;
    let rd = normalize(L.p[3].xyz + fov * (uv.x * L.p[1].xyz + uv.y * L.p[2].xyz));
    let cone = fov * 2.0 * L.res.w; // taille d'un pixel à distance 1

    // Sphère englobante : rien à calculer dehors.
    let bd = dot(ro, rd);
    let disc = bd * bd - dot(ro, ro) + 1.6;
    let far = 40.0;
    if (disc < 0.0 || (-bd + sqrt(max(disc, 0.0))) < 0.0) { return vec4f(sky(rd), far); }
    var t = max(-bd - sqrt(disc), 0.0);
    let t_max = -bd + sqrt(disc);

    var hit = false;
    var steps = 0.0;
    var halo = 1e9;
    for (var i = 0; i < 160; i++) {
        let dist = de(ro + rd * t);
        halo = min(halo, dist / t);
        if (dist < cone * t * 0.6) { hit = true; break; }
        t += dist;
        steps += 1.0;
        if (t > t_max) { break; }
    }
    let glow_col = mix(L.glow.rgb, palette(L.color.x + 0.5), 0.5);
    if (!hit) {
        var col = sky(rd);
        col += glow_col * exp(-halo * 150.0) * smoothstep(0.0, 0.25, disc) * (0.06 + 0.28 * L.music.x);
        return vec4f(col, far);
    }

    let p = ro + rd * t;
    let eps = cone * t;
    _ = de(p);
    let tr = trap;
    let n = normal(p, eps);
    // Lumière principale qui tourne lentement, plus une lampe portée par la caméra.
    let la = L.jitter.z * 0.07;
    let sun = normalize(vec3f(cos(la), sin(la), 0.75));
    var shadow = 1.0;
    var s = eps * 4.0;
    for (var i = 0; i < 28; i++) {
        let q = p + n * eps * 2.0 + sun * s;
        let h = de(q);
        shadow = min(shadow, 14.0 * h / s);
        if (shadow < 0.01 || s > 1.5) { break; }
        s += clamp(h, eps, 0.2);
    }
    shadow = clamp(shadow, 0.0, 1.0);
    var ao = 0.0;
    var w = 1.0;
    for (var i = 1; i <= 4; i++) {
        let h = 0.012 * f32(i * i);
        ao += w * max(h - 2.0 * de(p + n * h), 0.0) / h;
        w *= 0.6;
    }
    ao = clamp(1.0 - 0.55 * ao, 0.0, 1.0) * exp(-steps * 0.006);

    let tone = L.color.x + 0.55 * sqrt(tr.w) + 0.35 * tr.x;
    var albedo = palette(tone);
    albedo = mix(albedo, palette(tone + 0.4), smoothstep(0.25, 0.0, tr.z) * 0.6);
    let grey = dot(albedo, vec3f(0.3, 0.5, 0.2));
    albedo = max(mix(vec3f(grey), albedo, 1.35), vec3f(0.0)) * 1.25 + 0.02;

    let diff = max(dot(n, sun), 0.0) * shadow;
    let head = clamp(dot(n, -rd), 0.0, 1.0);
    let half_v = normalize(sun - rd);
    let spec = pow(max(dot(n, half_v), 0.0), 48.0) * shadow;
    let rim = pow(1.0 - head, 4.0);
    let beat = 1.0 + 0.35 * L.music.x;

    var col = albedo * diff * vec3f(1.0, 0.94, 0.85) * 2.6;
    col += albedo * ao * mix(L.pal[1].rgb, vec3f(0.45, 0.5, 0.6), 0.6) * 0.9;
    col += albedo * head * ao * 0.7 / (1.0 + 2.5 * t * t) * beat;
    col += L.glow.rgb * spec * (0.5 + 2.2 * L.music.z);
    col += sky(reflect(rd, n)) * rim * ao * 1.5;
    // Veines lumineuses au creux de la forme : les aigus les allument.
    let vein = exp(-tr.y * 34.0) + 0.7 * exp(-tr.x * 40.0);
    col += glow_col * vein * ao * (0.10 + 1.5 * L.music.z);

    // Profondeur : les lointains se fondent dans le ciel.
    let fog = 1.0 - exp(-0.16 * t * t);
    col = mix(col, sky(rd) * 1.6, fog);
    return vec4f(max(col, vec3f(0.0)), t);
}
