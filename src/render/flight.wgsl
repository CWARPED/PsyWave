// Fractales à formule, par perturbation : chaque pixel ne calcule que son écart à une
// trajectoire de référence, ce que le 32 bits sait faire même à un zoom de 10^13.
// `orbit_at` : tampon sur PC, texture en WebGL (voir `ORBIT_BUFFER`, `ORBIT_TEXTURE`).

fn cmul(a: vec2f, b: vec2f) -> vec2f {
    return vec2f(a.x * b.x - a.y * b.y, a.x * b.y + a.y * b.x);
}

@fragment fn fs(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let aspect = L.res.x * L.res.w;
    var uv = ((frag.xy + L.jitter.xy) * L.res.zw * 2.0 - 1.0) * vec2f(aspect, -1.0);
    let radius = L.p[0].x;
    let warp = L.p[0].w;
    let phase = L.p[1].w;
    // Déformation (lente) : ondulation ample et lente, nulle au centre.
    let q = uv * 1.7;
    uv += warp * vec2f(sin(q.y * 1.3 + phase) - sin(phase), cos(q.x * 1.1 - phase * 0.8) - cos(phase * 0.8));
    uv += L.p[5].zw; // du point de référence au centre de la vue
    let d = vec2f(uv.x * L.p[0].y - uv.y * L.p[0].z, uv.x * L.p[0].z + uv.y * L.p[0].y);

    let dc = d * radius;
    let px = radius * 2.0 * L.res.w;
    let max_iter = u32(L.p[1].x);
    let total = u32(L.p[1].y);
    let skip = u32(L.p[1].z);
    let rebase = u32(L.p[5].x);
    let kind = u32(L.p[5].y); // 0 Mandelbrot, 1 Julia, 2 navire, 3 tricorne
    let a = L.p[2].xy;
    let b = L.p[2].zw;
    let c = L.p[3].xy;
    let d2 = cmul(d, d);
    var m = skip;
    var n = skip;
    var last = select(total, rebase, kind == 1u) - 1u;
    var dz = cmul(a, d) + cmul(b, d2) + cmul(c, cmul(d2, d));
    var z = orbit_at(m) + dz;
    var r2 = dot(z, z);
    var trap = 1e9;
    var grad: vec2f; // sens de fuite le plus rapide, par pixel

    if (kind < 2u) {
        // Dérivée exprimée en « par pixel » : reste dans les bornes du 32 bits.
        var der = (a + 2.0 * cmul(b, d) + 3.0 * cmul(c, d2)) * (px / radius);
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
        var jx = vec2f(0.0);
        var jy = vec2f(0.0);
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

    let lo = L.p[3].z;
    let hi = L.p[3].w;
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
