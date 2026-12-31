// Partagé par tous les shaders de scène. Les noms des lignes de `p` (EYE, FORM...) viennent
// de `scene/slots.rs`, qui dit ce que contient chacune.
struct Layer {
    res: vec4f,      // taille rendue, inverse
    jitter: vec4f,   // décalage en pixels (xy), temps, historique valide (0/1)
    music: vec4f,    // graves, respiration, éclat du kick, accent du kick
    color: vec4f,    // décalage de palette, volume (0/1), finesse 3D, ombres (0/1)
    out_res: vec4f,  // taille finale, inverse
    pal: array<vec4f, 6>,
    glow: vec4f,
    p: array<vec4f, PARAMS>,
};
@group(0) @binding(0) var<uniform> L: Layer;

/// Contrôle manuel dans un volume : tout se compte depuis la caméra.
fn free_flight() -> bool { return L.p[FORM].z > 0.5; }
/// Forme à zoom sans fin, par opposition aux volumes à une seule échelle.
fn endless() -> bool { return L.p[AHEAD].w > 0.5; }
/// Échelle de la vue : une « unité de vue » dans le monde.
fn view_unit() -> f32 { return L.p[ORIGIN].w; }
fn fov_width() -> f32 { return L.p[RIGHT].w; }

@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(f32((i << 1u) & 2u) * 2.0 - 1.0, f32(i & 2u) * 2.0 - 1.0, 0.0, 1.0);
}
fn palette(t: f32) -> vec3f {
    let x = fract(t) * 6.0;
    let i = u32(x) % 6u;
    let f = smoothstep(0.0, 1.0, fract(x));
    return mix(L.pal[i].rgb, L.pal[(i + 1u) % 6u].rgb, f);
}
