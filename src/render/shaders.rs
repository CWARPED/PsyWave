//! Assemblage des shaders : texte WGSL complet de chaque programme, sans carte graphique.
use crate::scene::{Kind, slots};
use std::borrow::Cow;

/// Côté d'un bloc de l'éclaireur, en pixels.
pub const TILE: u32 = 8;
/// WebGL ne sait pas lire de tampon : la trajectoire passe par une texture de cette largeur.
pub const ORBIT_ROW: usize = 1024;

const ORBIT_BUFFER: &str = "@group(0) @binding(1) var<storage, read> orbit: array<vec2f>;
fn orbit_at(i: u32) -> vec2f { return orbit[i]; }\n";
const ORBIT_TEXTURE: &str = "@group(0) @binding(1) var orbit: texture_2d<f32>;
fn orbit_at(i: u32) -> vec2f { return textureLoad(orbit, vec2i(i32(i & 1023u), i32(i >> 10u)), 0).xy; }\n";

/// Variables communes à tous les volumes.
const VOLUME: &str = "var<private> trap: vec4f;
var<private> weight: f32;
var<private> painting: bool = false;
var<private> fine: f32 = 1e30;
var<private> share: f32 = 1.0;
// Relief lu par les couleurs, plus large au loin.
var<private> broad: f32 = 1.0;
var<private> cut: f32 = 1e9;\n";

/// Un programme de scène.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Program {
    /// Fractales 2D à formule.
    Formulas,
    Bulb,
    Box,
    Julia,
    /// Formes repliées ; numéro du repli dans `kifs.wgsl`.
    Fold(i32),
    Bubbles,
    Vaults,
}

impl Program {
    pub const ALL: [Program; 13] = [
        Program::Formulas,
        Program::Bulb,
        Program::Box,
        Program::Julia,
        Program::Fold(0),
        Program::Fold(1),
        Program::Fold(2),
        Program::Fold(3),
        Program::Fold(4),
        Program::Fold(5),
        Program::Fold(6),
        Program::Bubbles,
        Program::Vaults,
    ];

    pub fn of(k: Kind) -> Self {
        match k {
            Kind::Mandelbrot | Kind::Julia | Kind::Ship | Kind::Tricorn => Program::Formulas,
            Kind::Bulb => Program::Bulb,
            Kind::Box => Program::Box,
            Kind::Julia3d => Program::Julia,
            Kind::Sponge => Program::Fold(0),
            Kind::Crystal => Program::Fold(1),
            Kind::Octa => Program::Fold(2),
            Kind::Icosa | Kind::Dodeca => Program::Fold(3),
            Kind::Flake => Program::Fold(4),
            Kind::Tree => Program::Fold(5),
            Kind::Hybrid => Program::Fold(6),
            Kind::Bubbles => Program::Bubbles,
            Kind::Vaults => Program::Vaults,
        }
    }
    /// Place dans `ALL`.
    pub fn index(self) -> usize {
        Self::ALL.iter().position(|p| *p == self).expect("programme absent de ALL")
    }
    pub fn name(self) -> &'static str {
        match self {
            Program::Formulas => "formules",
            Program::Bulb => "bulbe",
            Program::Box => "boîte",
            Program::Julia => "julia",
            Program::Fold(_) => "repliée",
            Program::Bubbles => "bulles",
            Program::Vaults => "grottes",
        }
    }
    /// Les volumes ont trois passages préparatoires : éclaireur, distance, ombres.
    pub fn solid(self) -> bool {
        self != Program::Formulas
    }

    /// `buffers` : la carte sait lire un tampon (faux en WebGL).
    pub fn source(self, buffers: bool) -> String {
        let shape: Cow<str> = match self {
            Program::Formulas => {
                let orbit = if buffers { ORBIT_BUFFER } else { ORBIT_TEXTURE };
                return layered(&format!("{orbit}{}", include_str!("flight.wgsl")));
            }
            Program::Bulb => include_str!("bulb.wgsl").into(),
            Program::Box => include_str!("box.wgsl").into(),
            Program::Julia => include_str!("julia.wgsl").into(),
            Program::Fold(n) => format!("const FOLD: i32 = {n};\n{}", include_str!("kifs.wgsl")).into(),
            Program::Bubbles | Program::Vaults => {
                let bubbles = self == Program::Bubbles;
                format!("const BUBBLES: bool = {bubbles};\n{}", include_str!("inversion.wgsl")).into()
            }
        };
        // Voûtes : parois sans épaisseur.
        let sheet = self == Program::Vaults;
        let march = include_str!("march.wgsl");
        // Étalement des couleurs en vol libre : plus faible là où le dégradé est déjà serré,
        // plus fort sur les parois lisses, sinon unies.
        let spread = match self {
            Program::Fold(5) | Program::Bubbles | Program::Vaults => "1.6",
            Program::Box | Program::Julia => "4.0",
            _ => "2.0",
        };
        layered(&format!(
            "const SHEET: bool = {sheet};\nconst SPREAD: f32 = {spread};\nconst TILE: f32 = f32({TILE});\n{VOLUME}{shape}{march}"
        ))
    }
}

/// Ajoute ce que partagent les programmes qui lisent les paramètres d'une couche.
fn layered(body: &str) -> String {
    format!("{}{}{body}", slots::wgsl(), include_str!("common.wgsl"))
}
/// Lissage dans le temps.
pub fn resolve() -> String {
    layered(include_str!("resolve.wgsl"))
}
/// Fondu, halo, limiteur de flashs et image finale.
pub fn post() -> String {
    include_str!("post.wgsl").into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{LayerUniform, PostUniform};
    use naga::valid::{Capabilities, ValidationFlags, Validator};
    use std::mem::offset_of;

    fn all() -> Vec<(String, String)> {
        let mut v = vec![("lissage".into(), resolve()), ("finition".into(), post())];
        for p in Program::ALL {
            v.push((format!("{p:?}"), p.source(true)));
        }
        v.push(("formules en WebGL".into(), Program::Formulas.source(false)));
        v
    }
    fn parse(name: &str, source: &str) -> naga::Module {
        let module =
            naga::front::wgsl::parse_str(source).unwrap_or_else(|e| panic!("{name} : {}", e.emit_to_string(source)));
        Validator::new(ValidationFlags::all(), Capabilities::SHADER_FLOAT16_IN_FLOAT32)
            .validate(&module)
            .unwrap_or_else(|e| panic!("{name} : {e:?}"));
        module
    }
    /// Champs d'une structure WGSL : nom, position en octets ; puis taille totale.
    fn fields(module: &naga::Module, name: &str) -> (Vec<(String, usize)>, usize) {
        let (_, ty) = module.types.iter().find(|(_, t)| t.name.as_deref() == Some(name)).unwrap();
        let naga::TypeInner::Struct { members, span } = &ty.inner else { panic!("{name} n'est pas une structure") };
        (members.iter().map(|m| (m.name.clone().unwrap(), m.offset as usize)).collect(), *span as usize)
    }

    #[test]
    fn tous_les_shaders_sont_valides() {
        for (name, source) in all() {
            parse(&name, &source);
        }
    }

    /// Rust et WGSL doivent ranger les mêmes champs aux mêmes places.
    #[test]
    fn memes_structures_des_deux_cotes() {
        macro_rules! layout {
            ($t:ty: $($f:ident)*) => {
                (vec![$((stringify!($f).to_string(), offset_of!($t, $f))),*], size_of::<$t>())
            };
        }
        let layer = layout!(LayerUniform: res jitter music color out_res pal glow p);
        for p in Program::ALL {
            assert_eq!(fields(&parse("scène", &p.source(true)), "Layer"), layer);
        }
        let post_layout = layout!(PostUniform: res mixing fx misc look);
        assert_eq!(fields(&parse("finition", &post()), "Post"), post_layout);
    }

    /// Les shaders sont créés sans la protection contre les boucles sans fin : chaque
    /// boucle doit donc compter ses tours elle-même.
    #[test]
    fn toutes_les_boucles_ont_une_fin() {
        for (name, source) in all() {
            let lines: Vec<&str> = source.lines().collect();
            for (i, line) in lines.iter().enumerate() {
                assert!(!line.contains("while"), "{name} : {line}");
                if line.trim().starts_with("loop") {
                    // Jusqu'à l'accolade fermante, au même retrait.
                    let end = line.replace("loop {", "}");
                    let body: Vec<_> = lines[i + 1..].iter().take_while(|l| **l != end).map(|l| l.trim()).collect();
                    assert!(body[0].starts_with("if (n >= max_iter ||"), "{name} : boucle sans fin sûre");
                    assert!(body.contains(&"n += 1u;"), "{name} : compteur absent");
                    assert!(!body.iter().any(|l| l.starts_with("continue")), "{name} : tour non compté");
                }
                if let Some(at) = line.find("for (") {
                    let mut parts = line[at..].split(';');
                    let (test, step) = (parts.nth(1).unwrap(), parts.next().unwrap());
                    let counts = ["i++", "j++", "k++", "n++"].iter().any(|s| step.trim().starts_with(s));
                    assert!(counts && test.contains('<'), "{name} : {line}");
                }
            }
        }
    }
}
