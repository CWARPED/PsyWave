// Rendu des volumes par avancées successives : on progresse de la distance libre
// estimée par `de`. Les longueurs sont comptées en « unités de vue » (`view_unit`) : dans un
// zoom sans fin, l'image est la même à toutes les échelles.
fn map(q: vec3f) -> f32 {
    return de(L.p[EYE].xyz + q * view_unit()) / view_unit();
}

/// Portée du regard, en unités de vue.
fn sight() -> f32 { return select(9.0, L.p[OLD_EYE].w, free_flight()); }
/// Taille du relief utile à la distance `t` : au loin, couleurs, ombres et creux se lisent
/// sur des formes plus grandes, sinon ils tomberaient sous le pixel.
fn relief(t: f32) -> f32 { return select(1.0, clamp(t / 6.0, 1.0, 20.0), free_flight()); }

/// Profondeur en dessous de laquelle le détail ne s'affine plus.
fn closest() -> f32 { return select(0.02, L.p[UP].w, free_flight()); }

// Couleur des zooms sans fin : seuls comptent les niveaux proches de l'échelle de la vue,
// avec un poids continu, pour que l'échange de caméra soit invisible.
fn tint(p: vec3f, s: f32) {
    if (!painting) { return; }
    // En vol libre, une fenêtre plus large : les couleurs changent moins vite en avançant.
    let free = free_flight();
    let x = log(s * select(view_unit(), L.p[TONE].x, free) * broad);
    let w = share * exp(-select(0.55, L.p[TONE].y, free) * (x - 1.4) * (x - 1.4));
    let r2 = dot(p, p);
    trap += w * vec4f(abs(p), r2) / (1.0 + 0.3 * r2);
    weight += w;
}

/// Étalement du dégradé : 1 en voyage et pour les volumes vus de loin, `SPREAD` en vol
/// libre, sans saut entre les deux.
fn vivid() -> f32 {
    if (!free_flight()) { return 1.0; }
    let near = clamp((0.55 - L.p[TONE].y) / 0.3, 0.0, 1.0) * select(1.0 - L.p[EYE].w, 1.0, endless());
    return mix(1.0, SPREAD, near);
}

// Volumes à une seule échelle, en vol libre : leurs couleurs habituelles vues de loin,
// celles des niveaux proches de la vue ensuite.
fn settle_tint(classic: vec4f) {
    trap = mix(trap / max(weight, 1e-6), classic, L.p[EYE].w);
}

fn safe(v: vec3f) -> vec3f {
    let l = length(v);
    if (l > 1e-12) { return v / l; }
    return -L.p[AHEAD].xyz;
}
fn normal(p: vec3f, e: f32) -> vec3f {
    let k = vec2f(1.0, -1.0);
    return safe(k.xyy * map(p + k.xyy * e) + k.yyx * map(p + k.yyx * e)
        + k.yxy * map(p + k.yxy * e) + k.xxx * map(p + k.xxx * e));
}

// `dir` est compté depuis la caméra dans les zooms sans fin.
fn sky(dir: vec3f) -> vec3f {
    let h = 0.5 + 0.5 * dot(dir, normalize(vec3f(0.3, 0.2, 0.9)));
    let sway = 0.5 + 0.5 * sin(dir.x * 3.0 + select(L.jitter.z * 0.05, 0.0, free_flight()) + 2.0 * sin(dir.y * 2.0));
    let base = mix(L.pal[0].rgb, L.pal[1].rgb, h * 0.6) * 0.45;
    return base + palette(L.color.x + 0.3 * h) * 0.035 * sway * (1.0 + 1.5 * L.music.x);
}

// Brume : épaisseur entre la caméra et la distance `t`. Elle est totale juste avant la fin des
// rayons, pour que les lointains s'effacent peu à peu sans jamais être coupés.
fn haze(t: f32) -> f32 {
    if (free_flight()) {
        // Très lente : en approchant d'une paroi, l'échelle rétrécit et tout le reste paraît
        // s'éloigner d'autant. Le fond doit pourtant rester visible.
        return 0.25 * log(1.0 + 0.2 * t * t) + 7.0 * smoothstep(0.4, 1.0, t / sight());
    }
    let deep = endless();
    return select(0.16, 0.055, deep) * t * t + select(0.0, 7.0 * smoothstep(5.0, 9.0, t), deep);
}
// Halo d'un bord, compté en écart au rayon : il s'éteint avec la brume, sinon il dessinerait
// le contour d'une matière qu'on ne voit plus. De près, rien ne change.
fn rim_at(dist: f32, t: f32) -> f32 {
    return dist / max(t, 1e-3) + max(haze(t) - select(1.44, 0.22, endless() && !free_flight()), 0.0) / 150.0;
}

// Éclaireur : un rayon pour 8 x 8 pixels, assez large pour les couvrir tous. Il s'arrête
// avant la première matière ; chaque pixel repart de là au lieu de traverser le vide.
@group(0) @binding(2) var scout: texture_2d<f32>;

@fragment fn ahead(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let aspect = L.res.x * L.res.w;
    let uv = (frag.xy * TILE * L.res.zw * 2.0 - 1.0) * vec2f(aspect, -1.0);
    let ro = L.p[EYE].xyz;
    let fov = fov_width();
    let rd = normalize(L.p[AHEAD].xyz + fov * (uv.x * L.p[RIGHT].xyz + uv.y * L.p[UP].xyz));
    let dive = endless();
    // Demi-diagonale du bloc, plus le décalage d'un pixel entre deux images.
    let wide = fov * 2.0 * L.res.w * (0.71 * TILE + 1.0);
    let free = free_flight();
    let away = length(select(ro, L.p[ORIGIN].xyz, free));
    var t = select(max(away - sqrt(BOUND), 0.0) / view_unit(), 0.0, dive);
    let t_max = select((away + sqrt(BOUND)) / view_unit(), sight(), dive || free);
    var halo = 1e4;
    for (var i = 0; i < 120; i++) {
        fine = 6.0 / (wide * max(t, closest()) * view_unit());
        let dist = map(rd * t);
        halo = min(halo, rim_at(dist, t));
        let gain = dist - 1.25 * wide * t;
        if (gain < 0.25 * wide * t) { break; }
        t += min(gain, cut + 0.1 * wide * t);
        if (t > t_max) { break; }
    }
    return vec4f(t * 0.998, halo, 0.0, 1.0);
}

// Bornes du volume sur un rayon, en unités de vue, et écart au bord de sa sphère.
fn span(rd: vec3f) -> vec3f {
    let free = free_flight();
    let ro = select(L.p[EYE].xyz, L.p[ORIGIN].xyz, free);
    let bd = dot(ro, rd);
    let disc = bd * bd - dot(ro, ro) + BOUND;
    let half = sqrt(max(disc, 0.0));
    let end = (-bd + half) / view_unit();
    return vec3f(max(-bd - half, 0.0) / view_unit(), select(end, min(end, sight()), free), disc);
}

struct Ray {
    ro: vec3f,
    rd: vec3f,
    uv: vec2f,
    /// Taille d'un pixel à distance 1.
    cone: f32,
};
fn ray(px: vec2f) -> Ray {
    let uv = ((px + L.jitter.xy) * L.res.zw * 2.0 - 1.0) * vec2f(L.res.x * L.res.w, -1.0);
    let fov = fov_width();
    let rd = normalize(L.p[AHEAD].xyz + fov * (uv.x * L.p[RIGHT].xyz + uv.y * L.p[UP].xyz));
    return Ray(L.p[EYE].xyz, rd, uv, fov * 2.0 * L.res.w);
}
/// Repère du ciel : celui de la caméra en voyage, fixe en vol libre, sinon le ciel et la
/// brume glisseraient sur la matière quand on tourne la tête.
fn sky_frame() -> mat3x3f {
    if (!free_flight()) { return mat3x3f(L.p[RIGHT].xyz, L.p[UP].xyz, L.p[AHEAD].xyz); }
    // Volumes à une seule échelle : le ciel y est déjà fixe dans le monde.
    if (!endless()) { return mat3x3f(vec3f(1.0, 0.0, 0.0), vec3f(0.0, 1.0, 0.0), vec3f(0.0, 0.0, 1.0)); }
    let up = L.p[SKY_UP].yzw;
    let fwd = vec3f(L.p[TONE].zw, L.p[SUN].w);
    return mat3x3f(cross(fwd, up), up, fwd);
}
fn sunlight() -> vec3f {
    // Lumière principale qui tourne lentement, plus une lampe portée par la caméra.
    if (free_flight()) { return L.p[SUN].xyz; }
    let la = L.jitter.z * 0.07;
    let cam = mat3x3f(L.p[RIGHT].xyz, L.p[UP].xyz, L.p[AHEAD].xyz);
    return select(normalize(vec3f(cos(la), sin(la), 0.75)), cam * normalize(vec3f(0.9 * cos(la), 0.7, -0.35 + 0.5 * sin(la))), endless());
}
fn facing(p: vec3f, rd: vec3f, eps: f32) -> vec3f {
    var n: vec3f;
    if (SHEET) {
        // Paroi sans épaisseur : on mesure devant elle, jamais à cheval sur ses deux faces.
        n = normal(p - rd * eps * 2.0, eps);
        n = normal(p + n * eps * 2.5, eps);
    } else {
        n = normal(p, eps);
    }
    return n;
}
/// Pixel lu ce tour-ci dans chaque carré de 2 x 2 : les quatre passent à tour de rôle.
fn turn_of() -> vec2i {
    let k = u32((L.jitter.x + 0.5) * 4.0);
    return vec2i(vec2u(k >> 1u, (k >> 1u) ^ (k & 1u)));
}
@group(0) @binding(3) var depth: texture_2d<f32>;
@group(0) @binding(4) var shade: texture_2d<f32>;

// Premier passage : distance jusqu'à la surface (en deux moitiés, pour garder la précision),
// pas parcourus et halo. Distance négative : rien de touché.
@fragment fn trace(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let aspect = L.res.x * L.res.w;
    let uv = ((frag.xy + L.jitter.xy) * L.res.zw * 2.0 - 1.0) * vec2f(aspect, -1.0);
    let dive = endless();
    let fov = fov_width();
    let rd = normalize(L.p[AHEAD].xyz + fov * (uv.x * L.p[RIGHT].xyz + uv.y * L.p[UP].xyz));
    let cone = fov * 2.0 * L.res.w; // taille d'un pixel à distance 1

    // Sphère englobante : rien à calculer dehors.
    let bounds = span(rd);
    if (!dive && (bounds.z < 0.0 || bounds.y < 0.0)) { return vec4f(-1.0, 0.0, 0.0, 1e4); }
    var t = select(bounds.x, 0.0, dive);
    let t_max = select(bounds.y, sight(), dive);

    let tile = frag.xy / TILE;
    let start = textureLoad(scout, vec2i(tile), 0);
    t = max(t, start.x);
    // Halo déjà croisé, sans bord visible entre deux blocs.
    let corner = floor(tile - 0.5);
    let f = tile - 0.5 - corner;
    let top = vec2i(ceil(L.res.xy / TILE)) - 1;
    var past = 0.0;
    for (var k = 0; k < 4; k++) {
        let o = vec2i(k & 1, k >> 1u);
        let w = select(1.0 - f, f, o == vec2i(1));
        past += w.x * w.y * textureLoad(scout, clamp(vec2i(corner) + o, vec2i(0), top), 0).y;
    }
    var hit = false;
    // Pas faits près de la matière seulement : les autres dépendent du bloc.
    let close = cone * TILE;
    var steps = 10.0;
    var halo = past;
    for (var i = 0; i < 160; i++) {
        // Agrandissement au-delà duquel un détail tient dans moins d'un pixel.
        fine = 1.2 * L.color.z / (cone * max(t, closest()) * view_unit());
        let dist = map(rd * t);
        halo = min(halo, rim_at(dist, t));
        let limit = cone * t * 0.6 / L.color.z;
        if (dist < limit) { hit = true; break; }
        t += min(dist, cut + 0.3 * limit);
        // Le dernier pas compte peu à peu : un compte entier dessinerait des arcs.
        steps += clamp(dist / max(limit, 1e-9) - 1.0, 0.0, 1.0) * (1.0 - smoothstep(0.4, 0.9, dist / (close * t)));
        if (t > t_max) { break; }
    }
    if (!hit) { return vec4f(-1.0, 0.0, steps, min(halo, 1e4)); }
    let high = unpack2x16float(pack2x16float(vec2f(t, 0.0))).x;
    return vec4f(high, t - high, steps, min(halo, 1e4));
}

// Deuxième passage, à demi-résolution : ombre portée et creux.
@fragment fn dim(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let at = min(vec2i(frag.xy) * 2 + turn_of(), vec2i(L.res.xy) - 1);
    let far = textureLoad(depth, at, 0);
    if (far.x < 0.0) { return vec4f(1.0, 0.0, -1.0, 1.0); }
    let t = far.x + far.y;
    let r = ray(vec2f(at) + 0.5);
    let eps = r.cone * t;
    let p = r.rd * t;
    fine = 1.2 * L.color.z / (r.cone * max(t, closest()) * view_unit());
    let n = facing(p, r.rd, eps);
    let sun = sunlight();
    fine *= 0.25; // ombres et creux : un relief plus grossier suffit
    var shadow = 1.0;
    let wide = relief(t);
    var s = eps * 4.0;
    // Ombres désactivées : une pénombre moyenne garde le relief lisible.
    if (L.color.w < 0.5) { shadow = 0.7; s = 1e9; }
    // Face à l'opposé de la lumière : noire de toute façon.
    if (dot(n, sun) <= 0.0) { shadow = 0.0; s = 1e9; }
    // Pas un peu différents à chaque pixel et à chaque image : le lissage efface les paliers.
    let grain = fract(52.982919 * fract(dot(frag.xy + 37.0 * L.jitter.xy, vec2f(0.06711056, 0.00583715))));
    s *= 1.0 + grain;
    for (var i = 0; i < 32; i++) {
        if (s > 1.5 * wide) { break; }
        let q = p + n * eps * 2.0 + sun * s;
        let h = map(q);
        shadow = min(shadow, 14.0 * h / s);
        if (shadow < 0.01) { break; }
        s += clamp(min(h, cut + eps) * (0.6 + 0.4 * grain), eps, 0.2 * wide);
    }
    shadow = clamp(shadow, 0.0, 1.0);
    var ao = 0.0;
    var w = 1.0;
    for (var i = 1; i <= 4; i++) {
        let h = 0.012 * wide * f32(i * i);
        ao += w * max(h - 2.0 * map(p + n * h), 0.0) / h;
        w *= 0.6;
    }
    return vec4f(shadow, ao, far.x, 1.0);
}

// Dernier passage : couleurs et lumière.
@fragment fn fs(@builtin(position) frag: vec4f) -> @location(0) vec4f {
    let r = ray(frag.xy);
    let rd = r.rd;
    let dive = endless();
    let heaven = sky_frame();
    let fixed = dive || free_flight();
    let sky_dir = select(rd, rd * heaven, fixed);
    let disc = span(rd).z;
    let far = select(40.0, 1e4, free_flight());
    let at = vec2i(frag.xy);
    let found = textureLoad(depth, at, 0);
    let t = found.x + found.y;
    let steps = found.z;
    let halo = found.w;
    let hit = found.x >= 0.0;
    let cone = r.cone;
    let glow_col = mix(L.glow.rgb, palette(L.color.x + 0.5), 0.5);
    if (!hit) {
        var col = sky(sky_dir);
        col += glow_col * exp(-halo * 150.0) * select(smoothstep(0.0, 0.25, disc), 0.5, dive) * (0.06 + 0.28 * L.music.x);
        return vec4f(col, far);
    }

    let p = rd * t;
    let eps = cone * t;
    fine = 1.2 * L.color.z / (cone * max(t, closest()) * view_unit());
    broad = relief(t);
    painting = true;
    _ = map(p);
    painting = false;
    let tr = trap;
    let n = facing(p, rd, eps);
    let sun = sunlight();
    // Ombre et creux : les quatre voisins calculés, pondérés selon qu'ils sont sur la même surface.
    let pos = (vec2f(at) - vec2f(turn_of())) * 0.5;
    let corner = floor(pos);
    let f = pos - corner;
    let top = (vec2i(L.res.xy) + 1) / 2 - 1;
    var sum = vec3f(0.0);
    for (var k = 0; k < 4; k++) {
        let o = vec2i(k & 1, k >> 1u);
        let v = textureLoad(shade, clamp(vec2i(corner) + o, vec2i(0), top), 0);
        let w = select(1.0 - f, f, o == vec2i(1)) + 0.02;
        sum += vec3f(v.xy, 1.0) * (w.x * w.y * exp(-min(abs(v.z - t) / (0.008 * t), 12.0)));
    }
    let shadow = sum.x / sum.z;
    var ao = sum.y / sum.z;
    // Jamais tout à fait noir : le fond des creux garde une lueur.
    ao = mix(0.22, 1.0, clamp(1.0 - 0.55 * ao, 0.0, 1.0)) * exp(-steps * 0.006);

    var tone = select(0.55 * sqrt(tr.w) + 0.35 * tr.x, 0.8 * sqrt(tr.w) + 1.1 * tr.x - 0.9 * tr.y, dive);
    // En vol libre, la moyenne de plusieurs niveaux resserre les couleurs autour d'une seule
    // teinte : on les étale de nouveau sur tout le dégradé.
    tone = L.color.x + tone + (tone - 0.7) * (vivid() - 1.0);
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
    col += sky(select(reflect(rd, n), reflect(rd, n) * heaven, fixed)) * rim * ao * 1.5;
    // Veines lumineuses au creux de la forme : le kick les allume.
    let vein = select(exp(-tr.y * 34.0) + 0.7 * exp(-tr.x * 40.0), 1.2 * exp(-tr.z * 9.0), dive);
    col += glow_col * vein * ao * (0.10 + 1.5 * L.music.z);

    // Profondeur : les lointains se fondent dans le ciel.
    // En vol libre de près, exactement comme le ciel : un écart dessinerait leur silhouette.
    let bright = select(mix(1.0, 1.6, select(1.0, L.p[EYE].w, free_flight())), 1.0, dive);
    col = mix(col, sky(sky_dir) * bright, 1.0 - exp(-haze(t)));
    return vec4f(max(col, vec3f(0.0)), t);
}
