struct Post {
    res: vec4f,     // taille finale, inverse
    mixing: vec4f,  // fondu 0..1, couche 0 présente, couche 1 présente, mode doux
    fx: vec4f,      // accent, rayon de l'onde, force de l'onde, temps
    misc: vec4f,    // durée de l'image, remise à zéro, halo, luminosité
    look: vec4f,    // contraste, saturation, coins sombres
};
@group(0) @binding(0) var<uniform> P: Post;
@group(0) @binding(1) var a: texture_2d<f32>;
@group(0) @binding(2) var b: texture_2d<f32>;
@group(0) @binding(3) var c: texture_2d<f32>;
@group(0) @binding(4) var smp: sampler;

@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(f32((i << 1u) & 2u) * 2.0 - 1.0, f32(i & 2u) * 2.0 - 1.0, 0.0, 1.0);
}
fn lum(x: vec3f) -> f32 { return dot(x, vec3f(0.2126, 0.7152, 0.0722)); }
fn tonemap(x: vec3f) -> vec3f {
    let y = x * 0.85;
    let t = (y * (2.51 * y + 0.03)) / (y * (2.43 * y + 0.59) + 0.14);
    return clamp(t, vec3f(0.0), vec3f(1.0));
}

// Mélange des deux scènes : les zones claires de la nouvelle percent d'abord.
@fragment fn blend(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let at = vec2i(frag.xy);
    let m = P.mixing.x;
    if (P.mixing.z < 0.5 || m <= 0.0) { return vec4f(textureLoad(a, at, 0).rgb, 1.0); }
    if (P.mixing.y < 0.5 || m >= 1.0) { return vec4f(textureLoad(b, at, 0).rgb, 1.0); }
    let x = textureLoad(a, at, 0).rgb;
    let y = textureLoad(b, at, 0).rgb;
    let bias = clamp(lum(y) - lum(x), -0.5, 0.5) * 0.7;
    let k = smoothstep(0.0, 1.0, clamp(m + bias * 4.0 * m * (1.0 - m), 0.0, 1.0));
    return vec4f(mix(x, y, k), 1.0);
}

@fragment fn down(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let t = 1.0 / vec2f(textureDimensions(a));
    let uv = frag.xy * 2.0 * t;
    var s = textureSampleLevel(a, smp, uv, 0.0).rgb * 0.5;
    s += textureSampleLevel(a, smp, uv + t * vec2f(1.0, 1.0), 0.0).rgb * 0.125;
    s += textureSampleLevel(a, smp, uv + t * vec2f(-1.0, 1.0), 0.0).rgb * 0.125;
    s += textureSampleLevel(a, smp, uv + t * vec2f(1.0, -1.0), 0.0).rgb * 0.125;
    s += textureSampleLevel(a, smp, uv + t * vec2f(-1.0, -1.0), 0.0).rgb * 0.125;
    return vec4f(min(s, vec3f(24.0)), 1.0);
}
@fragment fn up(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    // a : niveau plus flou ; b : niveau courant
    let uv = frag.xy / vec2f(textureDimensions(b));
    let t = 1.0 / vec2f(textureDimensions(a));
    var s = textureSampleLevel(a, smp, uv, 0.0).rgb * 0.36;
    for (var i = 0; i < 4; i++) {
        let o = array(vec2f(1.0, 0.0), vec2f(-1.0, 0.0), vec2f(0.0, 1.0), vec2f(0.0, -1.0))[i];
        s += textureSampleLevel(a, smp, uv + t * o * 1.3, 0.0).rgb * 0.16;
    }
    return vec4f(textureLoad(b, vec2i(frag.xy), 0).rgb * 0.55 + s * 0.62, 1.0);
}

// Limiteur de flashs : la luminosité moyenne affichée ne peut s'écarter que d'une
// bande étroite autour de sa valeur récente. Sortie : gain, référence, valide.
@fragment fn meter(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let before = textureLoad(b, vec2i(0), 0);
    let accent = 1.0 + 0.16 * P.fx.x;
    var now = 0.0;
    for (var j = 0; j < 12; j++) {
        for (var i = 0; i < 20; i++) {
            let uv = (vec2f(f32(i), f32(j)) + 0.5) / vec2f(20.0, 12.0);
            now += lum(tonemap(textureSampleLevel(a, smp, uv, 0.0).rgb * accent));
        }
    }
    now /= 240.0;
    if (before.z < 0.5 || P.misc.y > 0.5) { return vec4f(1.0, now, 1.0, 1.0); }
    let band = select(0.035, 0.012, P.mixing.w > 0.5) / (max(P.misc.w * P.misc.w, 1.0) * max(P.look.x, 1.0));
    let shown = clamp(now, before.y - band, before.y + band);
    let slow = before.y + (shown - before.y) * (1.0 - exp(-P.misc.x / 0.35));
    let gain = clamp(shown / max(now, 0.004), 0.35, 1.5);
    return vec4f(gain, slow, 1.0, 1.0);
}

@fragment fn final_pass(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let uv = frag.xy * P.res.zw;
    let gain = textureLoad(c, vec2i(0), 0).x;
    var col = textureLoad(a, vec2i(frag.xy), 0).rgb;
    let bloom = textureSampleLevel(b, smp, uv, 0.0).rgb;
    col = col * 0.90 + bloom * 0.17 * P.misc.z;
    let q = (uv * 2.0 - 1.0) * vec2f(P.res.x * P.res.w, 1.0);
    // Onde discrète lancée par une attaque franche.
    let w = (length(q) - P.fx.y * 1.9) * 5.0;
    col *= 1.0 + 0.30 * P.fx.z * exp(-w * w) * exp(-P.fx.y * 1.6);
    col *= 1.0 + 0.16 * P.fx.x;
    col *= 1.0 - 0.13 * dot(q, q) * 0.45 * P.look.z;
    col = tonemap(col) * min(gain, 1.0) + tonemap(col * max(gain, 1.0)) - tonemap(col);
    col *= P.misc.w;
    if (P.look.x != 1.0) { col = 0.18 * pow(max(col, vec3f(1e-6)) / 0.18, vec3f(P.look.x)); }
    col = clamp(mix(vec3f(lum(col)), col, P.look.y), vec3f(0.0), vec3f(1.0));
    col = select(1.055 * pow(max(col, vec3f(0.0)), vec3f(1.0 / 2.4)) - 0.055, col * 12.92, col < vec3f(0.0031308));
    // Tramage : évite les bandes dans les dégradés sombres.
    let g = fract(52.9829189 * fract(dot(frag.xy + 5.588 * floor(P.fx.w * 60.0 % 64.0), vec2f(0.06711056, 0.00583715))));
    return vec4f(col + (g - 0.5) / 255.0, 1.0);
}
