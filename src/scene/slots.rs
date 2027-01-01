//! Plan du tableau de paramètres envoyé à la carte graphique : une ligne = quatre nombres.
//!
//! Seul endroit où ces numéros sont écrits. Les shaders reçoivent les mêmes noms, produits
//! par [`wgsl`] : ajouter ou déplacer une ligne ici suffit, des deux côtés.

macro_rules! slots {
    ($($(#[doc = $doc:literal])* $name:ident = $value:expr;)*) => {
        $($(#[doc = $doc])* pub const $name: usize = $value;)*
        /// Les mêmes constantes, en WGSL.
        pub fn wgsl() -> String {
            [$((stringify!($name), $name)),*]
                .iter()
                .map(|(name, value)| format!("const {name}: i32 = {value};\n"))
                .collect()
        }
    };
}

slots! {
    /// Nombre de lignes.
    PARAMS = 128;

    // ---- Volumes : caméra, puis la même à l'image précédente.

    /// xyz position, w part des couleurs vues de loin (vol libre).
    EYE = 0;
    /// xyz vers la droite, w ouverture de l'objectif.
    RIGHT = 1;
    /// xyz vers le haut, w plus petite profondeur visible (vol libre).
    UP = 2;
    /// xyz vers l'avant, w 1 pour les formes à zoom sans fin.
    AHEAD = 3;
    /// w portée du regard, en unités de vue (vol libre).
    OLD_EYE = 4;
    OLD_RIGHT = 5;
    OLD_UP = 6;
    OLD_AHEAD = 7;

    // ---- Volumes : forme et lumière.

    /// xyz origine de la forme (voyage) ou position de la caméra (vol libre), w échelle de la vue.
    ORIGIN = 8;
    /// x échelle ou puissance ; y torsion, cycle, ou première paroi plate ; z 1 en vol libre ;
    /// w nombre de parois plates.
    FORM = 9;
    /// Trois lignes. xyz rotation d'un tour, w décalage (formes repliées) ou taille (inversions).
    TURN = 10;
    /// Constante de la Julia 3D, à la place de `TURN`.
    JULIA = 10;
    /// x épaisseur du tronc (Arbre), yzw haut du ciel (vol libre).
    SKY_UP = 13;
    /// x échelle des couleurs, y largeur de leur fenêtre, zw avant du ciel (xy) (vol libre).
    TONE = 14;
    /// xyz direction de la lumière, w avant du ciel (z) (vol libre).
    SUN = 15;

    // ---- À partir d'ici, la trajectoire de la caméra dans la forme.

    /// Voyage : étapes du point fixe. xyz position, w écart au carré jusqu'où la suivre.
    STOPS = 16;
    /// Vol libre, trois lignes. xyz tours déjà résumés, w point d'arrivée.
    MATRIX = 16;
    /// Formes sans fin : x agrandissement, y tours faits, z parois, w étapes.
    /// Volumes à une seule échelle : x tours restants, y part du dernier, w étapes.
    COUNTS = 19;
    /// Parois où l'espace se replie, puis étapes, puis parois plates.
    WALLS = 20;
    /// Volumes à une seule échelle, quatre lignes : tours déjà résumés.
    HEAD = 20;
    /// x dérivée de la distance, y tours résumés.
    START = 24;
    /// Étapes suivantes : une ligne par tour (Julia), deux (Mandelbox) ou quatre (Mandelbulb).
    STEPS = 25;

    // ---- Fractales 2D.

    /// x rayon, yz cosinus et sinus de la rotation, w ampleur de l'ondulation.
    MAP_VIEW = 0;
    /// x tours permis, y longueur de la trajectoire, z tours sautés, w phase de l'ondulation.
    MAP_COUNTS = 1;
    /// Début du calcul fait d'avance : xy terme en d, zw terme en d².
    MAP_AB = 2;
    /// xy terme en d³, zw bornes des couleurs.
    MAP_C = 3;
    /// Passage à l'image précédente : xy zoom et rotation, zw décalage d'alors.
    MAP_MOVE = 4;
    /// x début de la trajectoire de recalage, y formule, zw décalage de la vue.
    MAP_REF = 5;
    /// x exposant du calcul d'avance, y exposant du rayon, z nombre de lignes de `MAP_TINY`.
    MAP_SCALE = 6;
    /// Passages tout près de zéro : x tour, yz position, w exposant.
    MAP_TINY = 16;
}

/// Paramètres d'une couche, prêts pour la carte.
pub type Params = [[f32; 4]; PARAMS];
