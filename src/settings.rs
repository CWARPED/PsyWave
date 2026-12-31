//! Réglages de l'utilisateur, gardés d'un lancement à l'autre dans un petit fichier texte.
use crate::scene::{Cycle, Kind};
use std::fmt::Write;
use std::path::PathBuf;

pub const MAX_SPEED: f32 = 2.5;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Dernier mode utilisé : 3D ou 2D.
    pub solid: bool,
    pub cycle: Cycle,
    pub palette: usize,
    /// Vitesse des plongées : 0 = arrêt, 1 = normale.
    pub speed: f32,
    /// Sensibilité de la souris en contrôle manuel : 1 = normale.
    pub mouse: f32,
    /// Regard haut et bas inversés (souris et manette).
    pub invert: bool,
    /// Le dégradé avance de lui-même, même à l'arrêt.
    pub drift: bool,
    pub evolve: bool,
    /// Durée d'une palette quand les couleurs évoluent, en secondes.
    pub palette_secs: f32,
    pub intensity: f32,
    pub soft: bool,
    pub auto_scale: bool,
    pub scale: f32,
    /// 0 = celle de l'écran.
    pub fps_limit: u32,
    pub detail: f32,
    pub shadows: bool,
    pub glow: f32,
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub fullscreen: bool,
    pub stats: bool,
    /// Écouter un micro plutôt que le son du PC.
    pub mic: bool,
    /// Identifiant du micro choisi ; vide = celui par défaut.
    pub mic_id: String,
    /// Chercher une nouvelle version au démarrage.
    pub check_updates: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            solid: false,
            cycle: Cycle::default(),
            palette: 0,
            speed: 1.0,
            mouse: 1.0,
            invert: false,
            drift: true,
            evolve: false,
            palette_secs: 30.0,
            intensity: 1.0,
            soft: false,
            auto_scale: true,
            scale: 0.75,
            fps_limit: 0,
            detail: 1.0,
            shadows: true,
            glow: 1.0,
            brightness: 1.0,
            contrast: 1.0,
            saturation: 1.0,
            fullscreen: true,
            stats: false,
            mic: false,
            mic_id: String::new(),
            check_updates: true,
        }
    }
}

fn path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("PSYWAVE_REGLAGES") {
        return Some(p.into());
    }
    if cfg!(windows) {
        return Some(PathBuf::from(std::env::var_os("APPDATA")?).join("PsyWave/reglages.txt"));
    }
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")))?;
    Some(base.join("psywave/reglages.txt"))
}

impl Settings {
    pub fn load() -> Self {
        path().and_then(|p| std::fs::read_to_string(p).ok()).map_or_else(Self::default, |t| Self::parse(&t))
    }

    pub fn quality(&self) -> crate::render::Quality {
        crate::render::Quality {
            detail: self.detail,
            shadows: self.shadows,
            glow: self.glow,
            brightness: self.brightness,
            contrast: self.contrast,
            saturation: self.saturation,
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        let Some(p) = path() else { return Ok(()) };
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // Écrit à côté puis remplace : jamais de fichier à moitié écrit.
        let tmp = p.with_extension("tmp");
        std::fs::write(&tmp, self.to_text())?;
        std::fs::rename(tmp, p)
    }

    pub fn to_text(&self) -> String {
        let mut t = String::new();
        let off: Vec<String> = Kind::ALL
            .into_iter()
            .filter(|k| !self.cycle.enabled[*k as usize])
            .map(|k| format!("{k:?}"))
            .collect();
        let mut put = |k: &str, v: String| {
            let _ = writeln!(t, "{k} = {v}");
        };
        put("mode_3d", self.solid.to_string());
        put("fractales_exclues", off.join(" "));
        put("changement_auto", self.cycle.auto.to_string());
        put("changement_secondes", self.cycle.period.to_string());
        put("changement_passages_forts", self.cycle.surges.to_string());
        put("vitesse", self.speed.to_string());
        put("souris", self.mouse.to_string());
        put("regard_inverse", self.invert.to_string());
        put("palette", self.palette.to_string());
        put("defilement_couleurs", self.drift.to_string());
        put("couleurs_evolutives", self.evolve.to_string());
        put("palette_secondes", self.palette_secs.to_string());
        put("intensite", self.intensity.to_string());
        put("mode_doux", self.soft.to_string());
        put("resolution_auto", self.auto_scale.to_string());
        put("resolution", self.scale.to_string());
        put("images_max", self.fps_limit.to_string());
        put("details_3d", self.detail.to_string());
        put("ombres", self.shadows.to_string());
        put("halo", self.glow.to_string());
        put("luminosite", self.brightness.to_string());
        put("contraste", self.contrast.to_string());
        put("saturation", self.saturation.to_string());
        put("plein_ecran", self.fullscreen.to_string());
        put("mesures", self.stats.to_string());
        put("micro", self.mic.to_string());
        put("micro_appareil", self.mic_id.clone());
        put("chercher_mises_a_jour", self.check_updates.to_string());
        t
    }

    /// Toute ligne absente ou abîmée garde sa valeur par défaut.
    pub fn parse(text: &str) -> Self {
        let mut s = Self::default();
        fn flag(v: &str, to: &mut bool) {
            if let Ok(x) = v.parse() {
                *to = x;
            }
        }
        fn num(v: &str, to: &mut f32, lo: f32, hi: f32) {
            if let Ok(x) = v.parse::<f32>()
                && x.is_finite()
            {
                *to = x.clamp(lo, hi);
            }
        }
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim();
            match k.trim() {
                "mode_3d" => flag(v, &mut s.solid),
                "fractales_exclues" => {
                    for k in Kind::ALL {
                        s.cycle.enabled[k as usize] =
                            !v.split_whitespace().any(|n| n == format!("{k:?}"));
                    }
                }
                "changement_auto" => flag(v, &mut s.cycle.auto),
                "changement_secondes" => num(v, &mut s.cycle.period, 10.0, 600.0),
                "changement_passages_forts" => flag(v, &mut s.cycle.surges),
                "palette" => {
                    s.palette = v.parse().unwrap_or(0) % crate::scene::palette::PALETTES.len()
                }
                "vitesse" => num(v, &mut s.speed, 0.0, MAX_SPEED),
                "souris" => num(v, &mut s.mouse, 0.2, 3.0),
                "regard_inverse" => flag(v, &mut s.invert),
                "defilement_couleurs" => flag(v, &mut s.drift),
                "couleurs_evolutives" => flag(v, &mut s.evolve),
                "palette_secondes" => num(v, &mut s.palette_secs, 5.0, 120.0),
                "intensite" => num(v, &mut s.intensity, 0.0, 1.5),
                "mode_doux" => flag(v, &mut s.soft),
                "resolution_auto" => flag(v, &mut s.auto_scale),
                "resolution" => num(v, &mut s.scale, 0.3, 1.0),
                "images_max" => s.fps_limit = v.parse().ok().filter(|f| *f >= 24).unwrap_or(0),
                "details_3d" => num(v, &mut s.detail, 0.5, 1.6),
                "ombres" => flag(v, &mut s.shadows),
                "halo" => num(v, &mut s.glow, 0.0, 2.0),
                "luminosite" => num(v, &mut s.brightness, 0.6, 1.4),
                "contraste" => num(v, &mut s.contrast, 0.7, 1.5),
                "saturation" => num(v, &mut s.saturation, 0.0, 1.6),
                "plein_ecran" => flag(v, &mut s.fullscreen),
                "mesures" => flag(v, &mut s.stats),
                "micro" => flag(v, &mut s.mic),
                "micro_appareil" => s.mic_id = v.into(),
                "chercher_mises_a_jour" => flag(v, &mut s.check_updates),
                _ => {}
            }
        }
        // Chaque mode garde au moins une fractale.
        for solid in [false, true] {
            if s.cycle.count(solid) == 0 {
                s.cycle.set_all(solid, true);
            }
        }
        s
    }
}

#[test]
fn les_reglages_survivent_a_un_aller_retour() {
    let mut s = Settings { solid: true, palette: 3, evolve: true, fps_limit: 60, ..Default::default() };
    s.cycle.enabled[Kind::Tree as usize] = false;
    s.cycle.enabled[Kind::Julia as usize] = false;
    s.cycle.period = 42.0;
    s.cycle.auto = false;
    s.brightness = 1.15;
    s.speed = 0.25;
    s.drift = false;
    (s.contrast, s.saturation) = (1.2, 0.35);
    s.mic = true;
    s.check_updates = false;
    s.mic_id = "{0.0.1.00000000}.{a=b}".into();
    assert_eq!(Settings::parse(&s.to_text()), s);
    // Fichier abîmé : rien ne casse, les valeurs restent dans leurs bornes.
    let bad = Settings::parse("palette = 99\nluminosite = NaN\nhalo = 50\n???\nfractales_exclues = Mandelbrot Julia Ship Tricorn");
    assert!(bad.palette < 6 && bad.brightness == 1.0 && bad.glow == 2.0 && bad.cycle.count(false) == 4);
}
