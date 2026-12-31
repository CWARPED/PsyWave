//! Manette de jeu : même disposition sur PC et dans le navigateur.

/// Boutons, dans l'ordre standard des navigateurs (noms de la manette Xbox).
pub mod button {
    pub const A: u32 = 1 << 0;
    pub const B: u32 = 1 << 1;
    pub const X: u32 = 1 << 2;
    pub const Y: u32 = 1 << 3;
    pub const LB: u32 = 1 << 4;
    pub const RB: u32 = 1 << 5;
    pub const BACK: u32 = 1 << 8;
    pub const START: u32 = 1 << 9;
    pub const R3: u32 = 1 << 11;
    pub const UP: u32 = 1 << 12;
    pub const DOWN: u32 = 1 << 13;
    pub const LEFT: u32 = 1 << 14;
    pub const RIGHT: u32 = 1 << 15;
}
use button::*;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pad {
    /// Manches : droite, haut, de -1 à 1.
    pub left: [f32; 2],
    pub right: [f32; 2],
    /// Gâchettes gauche et droite, de 0 à 1.
    pub pull: [f32; 2],
    pub buttons: u32,
}

/// Zone morte, puis réponse douce : précis au centre, plein au bord.
fn stick(v: [f32; 2]) -> [f32; 2] {
    let l = v[0].hypot(v[1]);
    if !l.is_finite() || l < DEAD {
        return [0.0; 2];
    }
    let k = ((l - DEAD) / (0.96 - DEAD)).min(1.0);
    v.map(|x| x / l * k.powf(1.7))
}
const DEAD: f32 = 0.16;

impl Pad {
    /// Valeurs brutes rendues utilisables.
    pub fn tidy(self) -> Self {
        Self {
            left: stick(self.left),
            right: stick(self.right),
            pull: self.pull.map(|v| if v > 0.06 { v.min(1.0) } else { 0.0 }),
            buttons: self.buttons,
        }
    }
    pub fn held(&self, b: u32) -> bool {
        self.buttons & b != 0
    }
    /// Vrai si l'on y touche.
    pub fn busy(&self) -> bool {
        let t = self.tidy();
        t.buttons != 0 || t.left != [0.0; 2] || t.right != [0.0; 2] || t.pull != [0.0; 2]
    }
    /// Gâchettes : la droite accélère, la gauche ralentit.
    pub fn pace(&self) -> f32 {
        (1.0 + 2.0 * self.pull[1]) * (1.0 - 0.85 * self.pull[0])
    }
    /// Raccourcis demandés par les boutons qui viennent d'être enfoncés (touches du clavier).
    pub fn orders(&self, before: u32) -> Vec<&'static str> {
        let map = [
            (A, "n"),
            (B, "b"),
            (X, " "),
            (Y, "v"),
            (BACK, "Tab"),
            (START, "m"),
            (R3, "r"),
            (UP, "+"),
            (DOWN, "-"),
            (LEFT, "c"),
            (RIGHT, "p"),
        ];
        let new = self.buttons & !before;
        map.iter().filter(|m| new & m.0 != 0).map(|m| m.1).collect()
    }
}

#[test]
fn manche_au_repos_et_boutons() {
    let p = Pad { left: [0.1, -0.1], right: [0.0, 1.0], pull: [0.02, 1.0], buttons: A | LB }.tidy();
    assert_eq!((p.left, p.right[1], p.pull), ([0.0; 2], 1.0, [0.0, 1.0]));
    // Un bouton tenu ne répète pas son action ; LB n'en a pas.
    assert_eq!((p.orders(0), p.orders(A)), (vec!["n"], vec![]));
    assert!(stick([0.5, 0.0])[0] < 0.4 && stick([-1.0, 0.0])[0] <= -0.999);
}
