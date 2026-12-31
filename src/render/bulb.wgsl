// Doit rester identique à `scene/orbit.rs::distance`.
const BOUND: f32 = 1.6;

fn de(p: vec3f) -> f32 {
    let power = L.p[FORM].x;
    let twist = L.p[FORM].y;
    let free = free_flight();
    let c = p + select(vec3f(0.0), L.p[ORIGIN].xyz, free);
    var z = c;
    var e = p; // écart à la caméra, en vol libre
    var near = free;
    var dr = 1.0;
    var r = 0.0;
    trap = vec4f(1e9);
    if (free) {
        e = vec3f(dot(L.p[HEAD].xyz, p), dot(L.p[HEAD + 1].xyz, p), dot(L.p[HEAD + 2].xyz, p));
        z = L.p[STEPS].xyz + e;
        dr = L.p[START].x;
        trap = vec4f(0.0);
        weight = 0.0;
    }
    var classic = vec4f(1e9);
    let count = select(8, i32(L.p[COUNTS].x), free);
    var before = 0.0;
    var part = 1.0;
    share = 1.0;
    for (var i = 0; i < count; i++) {
        if (free && i == count - 1) {
            // Dernier tour : il arrive peu à peu avec la profondeur.
            before = 0.5 * log(max(r, 1e-9)) * r / dr;
            part = L.p[COUNTS].y;
            share = part;
        }
        r = length(z);
        if (r > 2.0) { break; }
        let theta = acos(clamp(z.z / max(r, 1e-9), -1.0, 1.0)) * power + twist;
        let phi = atan2(z.y, z.x) * power + twist;
        let rp = pow(max(r, 1e-9), power - 1.0);
        dr = rp * power * dr + 1.0;
        let j = STEPS + 4 * i;
        near = near && i + 1 < i32(L.p[COUNTS].w) && dot(e, e) < L.p[j].w;
        if (near) {
            // `slope` couvre le tour, le second terme le déplacement du point de départ.
            e = vec3f(dot(L.p[j + 1].xyz, e), dot(L.p[j + 2].xyz, e), dot(L.p[j + 3].xyz, e)) + p;
            z = L.p[j + 4].xyz + e;
        } else {
            z = rp * r * vec3f(sin(theta) * cos(phi), sin(theta) * sin(phi), cos(theta)) + c;
        }
        if (free) { tint(z, dr); classic = mix(classic, min(classic, vec4f(abs(z), dot(z, z))), part); } else { trap = min(trap, vec4f(abs(z), dot(z, z))); }
    }
    if (free) { settle_tint(classic); }
    return mix(before, 0.5 * log(max(r, 1e-9)) * r / dr, part);
}

