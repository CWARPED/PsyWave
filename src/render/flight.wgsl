// Fractales à formule, par perturbation : chaque pixel ne calcule que son écart à une
// trajectoire de référence, ce que le 32 bits sait faire même à un zoom de 10^13.
// `orbit_at` : tampon sur PC, texture en WebGL (voir `ORBIT_BUFFER`, `ORBIT_TEXTURE`).

fn cmul(a: vec2f, b: vec2f) -> vec2f {
    return vec2f(a.x * b.x - a.y * b.y, a.x * b.y + a.y * b.x);
}

@fragment fn fs(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let aspect = L.res.x * L.res.w;
    var uv = ((frag.xy + L.jitter.xy) * L.res.zw * 2.0 - 1.0) * vec2f(aspect, -1.0);
    let radius = L.p[MAP_VIEW].x;
    let warp = L.p[MAP_VIEW].w;
    let phase = L.p[MAP_COUNTS].w;
    // Déformation (lente) : ondulation ample et lente, nulle au centre.
    let q = uv * 1.7;
    uv += warp * vec2f(sin(q.y * 1.3 + phase) - sin(phase), cos(q.x * 1.1 - phase * 0.8) - cos(phase * 0.8));
    uv += L.p[MAP_REF].zw; // du point de référence au centre de la vue
    let d = vec2f(uv.x * L.p[MAP_VIEW].y - uv.y * L.p[MAP_VIEW].z, uv.x * L.p[MAP_VIEW].z + uv.y * L.p[MAP_VIEW].y);

    let dc = d * radius;
    let across = 2.0 * L.res.w; // un pixel, en rayons
    let px = radius * across;
    let max_iter = u32(L.p[MAP_COUNTS].x);
    let total = u32(L.p[MAP_COUNTS].y);
    let skip = u32(L.p[MAP_COUNTS].z);
    let rebase = u32(L.p[MAP_REF].x);
    let kind = u32(L.p[MAP_REF].y); // 0 Mandelbrot, 1 Julia, 2 navire, 3 tricorne
    let a = L.p[MAP_AB].xy;
    let b = L.p[MAP_AB].zw;
    let c = L.p[MAP_C].xy;
    let d2 = cmul(d, d);
    let mirrors = kind >= 2u;
    var m = skip;
    var n = skip;
    var last = select(total, rebase, kind == 1u) - 1u;
    var trap = 1e9;
    var grad: vec2f; // sens de fuite le plus rapide, par pixel

    // Écart et dérivée (deux lignes), tous deux à multiplier par 2^e.
    var e = i32(L.p[MAP_SCALE].x);
    var w = select(cmul(a, d) + cmul(b, d2) + cmul(c, cmul(d2, d)), vec2f(dot(a, d), dot(b, d)), mirrors);
    let slope = (a + 2.0 * cmul(b, d) + 3.0 * cmul(c, d2)) * across;
    var jx = select(vec2f(slope.x, -slope.y), a * across, mirrors);
    var jy = select(slope.yx, b * across, mirrors);
    // Très profond : l'écart est trop petit pour le 32 bits, on suit son exposant à part.
    for (; e < -30 && n < max_iter; n++) {
        let up = exp2(f32(min(-e, 100)));
        var o = orbit_at(m);
        var scaled = o * up;
        var s = exp2(f32(max(e, -120)));
        var next = e;
        if (m > 0u && m != rebase && all(o == vec2f(0.0))) {
            for (var i = 0; i < i32(L.p[MAP_SCALE].z); i++) {
                let t = L.p[MAP_TINY + i];
                if (u32(t.x) == m) { scaled = t.yz * exp2(clamp(t.w - f32(e), -100.0, 60.0)); break; }
            }
            // Tout près de zéro, l'écart se multiplie par lui-même.
            o = scaled;
            s = 1.0;
            next = 2 * e;
        }
        if (m >= last) {
            // Trajectoire finie avant que l'écart ne compte : la vue entière la suit.
            w = o + s * w;
            jx *= s;
            jy *= s;
            e = 0;
            m = rebase;
            last = total - 1u;
            break;
        }
        if (dot(scaled + w, scaled + w) < dot(w, w)) {
            w = scaled + w;
            m = rebase;
            last = total - 1u;
            o = vec2f(0.0);
            scaled = o;
            s = 1.0;
            next = 2 * e;
        }
        let z = o + s * w;
        let more = exp2(clamp(L.p[MAP_SCALE].y - f32(next), -120.0, 60.0)) * select(1.0, 0.0, kind == 1u);
        let flip = select(1.0, select(-1.0, 1.0, (scaled.x + w.x >= 0.0) == (scaled.y + w.y >= 0.0)), kind == 2u) * select(1.0, -1.0, kind == 3u);
        let was = select(1.0, select(-1.0, 1.0, (o.x >= 0.0) == (o.y >= 0.0)), kind == 2u) * select(1.0, -1.0, kind == 3u);
        let nx = 2.0 * (z.x * jx - z.y * jy) + vec2f(more * across, 0.0);
        jy = 2.0 * flip * (z.y * jx + z.x * jy) + vec2f(0.0, more * across);
        jx = nx;
        let g = o.x * w.y + o.y * w.x + s * w.x * w.y;
        let xy = flip * select(2.0 * o.x * scaled.y + g, g, flip == was);
        w = vec2f((2.0 * o.x + s * w.x) * w.x - (2.0 * o.y + s * w.y) * w.y, 2.0 * xy) + more * d;
        e = next;
        m += 1u;
        // On garde l'écart autour de 1.
        let size = max(max(abs(w.x), abs(w.y)), max(max(abs(jx.x), abs(jx.y)), max(abs(jy.x), abs(jy.y))));
        if (size > 0.0 && (size < 1e-3 || size > 1e3)) {
            let k = floor(log2(size));
            let f = exp2(-k);
            w *= f;
            jx *= f;
            jy *= f;
            e += i32(k);
        }
    }
    let unscale = exp2(f32(max(e, -120)));
    var dz = w * unscale;
    jx *= unscale;
    jy *= unscale;
    var z = orbit_at(m) + dz;
    var r2 = dot(z, z);

    if (kind < 2u) {
        // Dérivée exprimée en « par pixel » : reste dans les bornes du 32 bits.
        var der = vec2f(jx.x, jy.x);
        let shift = select(dc, vec2f(0.0), kind == 1u);
        let grow = select(px, 0.0, kind == 1u);
        loop {
            if (n >= max_iter || r2 > 65536.0) { break; }
            if (r2 < dot(dz, dz) || m >= last) { dz = z; m = rebase; last = total - 1u; }
            der = 2.0 * cmul(z, der) + vec2f(grow, 0.0);
            dz = cmul(2.0 * orbit_at(m) + dz, dz) + shift;
            m += 1u;
            n += 1u;
            z = orbit_at(m) + dz;
            r2 = dot(z, z);
            if (n > 1u) { trap = min(trap, r2); }
        }
        grad = cmul(z, vec2f(der.x, -der.y)) / sqrt(r2);
    } else {
        // Formules à miroir : dérivée complète (deux lignes jx, jy).
        loop {
            if (n >= max_iter || r2 > 65536.0) { break; }
            if (r2 < dot(dz, dz) || m >= last) { dz = z; m = 0u; }
            let o = orbit_at(m);
            let s = select(-1.0, select(-1.0, 1.0, z.x * z.y >= 0.0), kind == 2u);
            let nx = 2.0 * (z.x * jx - z.y * jy) + vec2f(px, 0.0);
            jy = 2.0 * s * (z.y * jx + z.x * jy) + vec2f(0.0, px);
            jx = nx;
            let e = o.x * dz.y + o.y * dz.x + dz.x * dz.y;
            var w = -e;
            if (kind == 2u) {
                // |c + e| - |c| sans perte de chiffres.
                let q = o.x * o.y;
                if (q >= 0.0) { w = select(-e - 2.0 * q, e, q + e >= 0.0); }
                else { w = select(-e, e + 2.0 * q, q + e > 0.0); }
            }
            dz = vec2f((2.0 * o.x + dz.x) * dz.x - (2.0 * o.y + dz.y) * dz.y, 2.0 * w) + dc;
            m += 1u;
            n += 1u;
            z = orbit_at(m) + dz;
            r2 = dot(z, z);
            if (n > 1u) { trap = min(trap, r2); }
        }
        grad = (z.x * jx + z.y * jy) / sqrt(r2);
    }

    let light_dir = normalize(vec2f(0.6, 0.8));
    if (r2 <= 65536.0) {
        // Intérieur : jamais un aplat noir, un relief sombre et lent.
        let t = sqrt(trap);
        let col = palette(L.color.x + 0.15 * log(t + 0.02)) * 0.10 + L.pal[0].rgb * 0.5;
        return vec4f(col * (0.7 + 0.5 * L.music.x), 1.0);
    }
    let r = sqrt(r2);
    let mu = f32(n) - log2(log2(r));
    let dl = max(length(grad), 1e-30);
    let dist = r * log(r) / dl;       // distance au bord, en pixels
    let nrm = grad / dl;
    let light = clamp(0.5 + 0.5 * dot(nrm, light_dir), 0.0, 1.0);

    let lo = L.p[MAP_C].z;
    let hi = L.p[MAP_C].w;
    let x = max(mu - lo, 0.0) / max(hi - lo, 1.0);
    let t = L.color.x + 0.85 * log(1.0 + 2.5 * x) - 0.1 * min(lo - mu, 0.0) / max(hi - lo, 1.0);
    var col = palette(t);
    col *= mix(0.45, 1.35, light * light * (3.0 - 2.0 * light));
    // Reflet, plus vif sur le kick.
    col += L.glow.rgb * pow(light, 60.0) * (0.02 + 0.30 * L.music.z);
    // Filaments : ce qui est plus fin qu'un pixel devient une ligne nette, pas du bruit.
    let hue = palette(L.color.x + 0.42 + 0.10 * log(1.0 + x));
    let line_col = hue * (0.55 + 0.5 * L.music.z) + L.glow.rgb * (0.05 + 0.55 * L.music.z);
    let h = dist * L.res.w * 1080.0;  // indépendant de la résolution
    col += (0.5 * hue + 0.5 * L.glow.rgb) * (0.06 + 0.30 * L.music.z) * exp(-h * 0.14);
    col = mix(line_col, col, smoothstep(0.0, 1.5, dist));
    return vec4f(max(col, vec3f(0.0)), 1.0);
}
