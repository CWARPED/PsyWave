//! Panneau de réglages. Il modifie seulement `Settings` et renvoie les demandes.
use egui::{Align2, Color32, RichText, Ui, vec2};
use psywave::audio::Mic;
use psywave::scene::{Kind, palette::PALETTES};
use psywave::settings::{MAX_SPEED, Settings};
use psywave::update::{State, VERSION};

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Tab {
    #[default]
    Fractals,
    Colors,
    Image,
    Sound,
}

/// Ce que le panneau doit savoir de l'appli.
pub struct Now {
    pub kind: Kind,
    pub remaining: Option<f32>,
    /// L'utilisateur tient les commandes.
    pub manual: bool,
    pub palette: usize,
    /// Résolution calculée en ce moment (part de celle de l'écran).
    pub scale: f32,
    pub refresh: f32,
    /// `None` : liste pas encore lue.
    pub mics: Option<Vec<Mic>>,
    /// La source envoie bien quelque chose, même du silence.
    pub alive: bool,
    pub level: f32,
    pub hears: bool,
    /// 0 = inconnu.
    pub bpm: f32,
    pub update: State,
    /// L'appli peut se remplacer elle-même.
    pub self_update: bool,
}

#[derive(Default)]
#[must_use]
pub struct Asked {
    pub show: Option<Kind>,
    /// Nouvelle plongée dans la même fractale.
    pub again: bool,
    /// Retour à la plongée d'avant.
    pub back: bool,
    /// Prendre ou rendre les commandes.
    pub manual: bool,
    pub close: bool,
    pub update: Option<Step>,
}

impl Asked {
    /// Réunit deux demandes.
    pub fn or(self, o: Asked) -> Self {
        Self {
            show: self.show.or(o.show),
            again: self.again || o.again,
            back: self.back || o.back,
            manual: self.manual || o.manual,
            close: self.close || o.close,
            update: self.update.or(o.update),
        }
    }
}

/// Étapes d'une mise à jour, chacune sur un clic.
pub enum Step {
    Check,
    Install,
    Restart,
    OpenPage,
}

const ACCENT: Color32 = Color32::from_rgb(64, 150, 190);

pub fn style(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = vec2(8.0, 8.0);
        s.spacing.button_padding = vec2(10.0, 5.0);
        s.spacing.interact_size.y = 26.0;
        s.spacing.slider_width = 170.0;
        s.visuals.selection.bg_fill = ACCENT;
        s.visuals.selection.stroke.color = Color32::WHITE;
        s.visuals.slider_trailing_fill = true;
        s.interaction.selectable_labels = false;
        for f in s.text_styles.values_mut() {
            f.size = f.size.max(14.0);
        }
    });
}

/// Bouton discret, visible seulement quand la souris bouge.
pub fn opener(ctx: &egui::Context, alpha: f32, update: &State) -> bool {
    let news = matches!(update, State::Available(_) | State::Ready(_));
    let (text, fill) =
        if news { ("Mise à jour disponible", ACCENT) } else { ("Réglages", Color32::from_black_alpha(170)) };
    egui::Area::new(egui::Id::unique("ouvrir"))
        .anchor(Align2::RIGHT_TOP, [-24.0, 24.0])
        .show(ctx, |ui| {
            ui.set_opacity(alpha);
            let b = egui::Button::new(RichText::new(text).size(16.0))
                .fill(fill)
                .corner_radius(10)
                .min_size(vec2(110.0, 38.0));
            ui.add(b).clicked()
        })
        .inner
}

pub fn panel(ctx: &egui::Context, s: &mut Settings, tab: &mut Tab, now: &Now) -> Asked {
    let mut asked = Asked::default();
    let height = ctx.content_rect().height();
    egui::Area::new(egui::Id::unique("reglages")).anchor(Align2::RIGHT_TOP, [-24.0, 24.0]).show(ctx, |ui| {
        egui::Frame::new()
            .fill(Color32::from_rgba_unmultiplied(14, 16, 22, 235))
            .corner_radius(12)
            .inner_margin(16)
            .show(ui, |ui| {
                ui.set_width(330.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    ui.spacing_mut().button_padding.x = 8.0;
                    for (t, name) in [
                        (Tab::Fractals, "Fractales"),
                        (Tab::Colors, "Couleurs"),
                        (Tab::Image, "Image"),
                        (Tab::Sound, "Son"),
                    ] {
                        ui.selectable_value(tab, t, RichText::new(name).size(16.0));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        asked.close = ui.button(RichText::new("×").size(18.0)).on_hover_text("Fermer").clicked();
                    });
                });
                ui.separator();
                let room = (height - 172.0).max(120.0);
                // Sans hauteur minimale, le panneau garderait la taille de l'onglet précédent.
                egui::ScrollArea::vertical().max_height(room).min_scrolled_height(room).show(ui, |ui| {
                    ui.set_width(330.0);
                    match tab {
                        Tab::Fractals => fractals(ui, s, now, &mut asked),
                        Tab::Colors => colors(ui, s, now),
                        Tab::Image => image(ui, s, now),
                        Tab::Sound => sound(ui, s, now),
                    }
                });
                ui.separator();
                asked.update = version(ui, now);
            });
    });
    asked
}

/// Pied du panneau : version en cours et mise à jour.
fn version(ui: &mut Ui, now: &Now) -> Option<Step> {
    let current = format!("PsyWave {VERSION}");
    let (text, action) = match &now.update {
        State::Idle => (current, Some(("Chercher une mise à jour", Step::Check))),
        State::Checking => ("Recherche…".into(), None),
        State::UpToDate => (format!("{current}, à jour"), None),
        State::Available(v) if now.self_update => {
            (format!("Version {v} disponible"), Some(("Mettre à jour", Step::Install)))
        }
        State::Available(v) => (format!("Version {v} disponible"), Some(("Télécharger", Step::OpenPage))),
        State::Downloading(p) => (format!("Téléchargement : {}", percent(*p)), None),
        State::Ready(v) => (format!("Version {v} installée"), Some(("Redémarrer", Step::Restart))),
        State::Failed(e, true) => (e.clone(), Some(("Réessayer", Step::Check))),
        State::Failed(e, false) => (e.clone(), Some(("Page web", Step::OpenPage))),
    };
    let mut asked = None;
    ui.horizontal(|ui| {
        ui.set_min_height(28.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some((label, step)) = action {
                let main = matches!(step, Step::Install | Step::Restart);
                let b = egui::Button::new(label);
                if ui.add(if main { b.fill(ACCENT) } else { b }).clicked() {
                    asked = Some(step);
                }
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(egui::Label::new(text).truncate());
            });
        });
    });
    asked
}

fn row(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(vec2(92.0, 26.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_width(92.0);
            ui.label(name);
        });
        add(ui);
    });
}
fn slide(
    ui: &mut Ui,
    name: &str,
    v: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    step: f64,
    show: impl Fn(f32) -> String,
) {
    row(ui, name, |ui| {
        ui.add(egui::Slider::new(v, range).step_by(step).show_value(false));
        ui.label(show(*v));
    });
}
fn percent(v: f32) -> String {
    format!("{:.0} %", v * 100.0)
}
fn time(v: f32) -> String {
    let v = v.round() as u32;
    match (v / 60, v % 60) {
        (0, s) => format!("{s} s"),
        (m, 0) => format!("{m} min"),
        (m, s) => format!("{m} min {s:02}"),
    }
}

fn fractals(ui: &mut Ui, s: &mut Settings, now: &Now, asked: &mut Asked) {
    ui.horizontal(|ui| {
        ui.selectable_value(&mut s.solid, false, "   2D   ");
        ui.selectable_value(&mut s.solid, true, "   3D   ");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Tout cocher").clicked() {
                s.cycle.set_all(s.solid, true);
            }
        });
    });
    ui.weak("Case : dans le cycle. Nom : voir maintenant.");
    let kinds: Vec<Kind> = Kind::ALL.into_iter().filter(|k| k.solid() == s.solid).collect();
    let rows = kinds.len().div_ceil(2);
    ui.horizontal_top(|ui| {
        for column in kinds.chunks(rows) {
            ui.vertical(|ui| {
                ui.set_width(158.0);
                ui.spacing_mut().item_spacing.y = 2.0;
                for &k in column {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        let mut on = s.cycle.enabled[k as usize];
                        // La dernière case cochée ne peut pas être retirée.
                        let last = on && s.cycle.count(s.solid) == 1;
                        ui.add_enabled_ui(!last, |ui| ui.checkbox(&mut on, ""));
                        s.cycle.enabled[k as usize] = on;
                        let name = k
                            .name()
                            .trim_end_matches(" infini")
                            .trim_end_matches(" infinie")
                            .trim_end_matches(" infinies");
                        if ui.selectable_label(k == now.kind, name).clicked() {
                            asked.show = Some(k);
                        }
                    });
                }
            });
        }
    });
    ui.separator();
    ui.label("Plongée");
    ui.horizontal(|ui| {
        asked.back = ui.button("Précédente  (B)").clicked();
        asked.again = ui.button("Suivante  (N)").on_hover_text("Même fractale, autre trajet").clicked();
    });
    slide(ui, "Vitesse", &mut s.speed, 0.0..=MAX_SPEED, 0.05, percent);
    ui.weak("Orienter : flèches, ou glisser la souris.");
    let text = if now.manual { "Revenir à l'automatique  (V)" } else { "Contrôle manuel  (V)" };
    asked.manual = ui.button(text).clicked();
    slide(ui, "Souris", &mut s.mouse, 0.2..=3.0, 0.05, percent);
    ui.checkbox(&mut s.invert, "Inverser haut et bas");
    ui.separator();
    ui.checkbox(&mut s.cycle.auto, "Changer automatiquement");
    ui.add_enabled_ui(s.cycle.auto, |ui| {
        row(ui, "Toutes les", |ui| {
            ui.add(
                egui::Slider::new(&mut s.cycle.period, 10.0..=600.0).logarithmic(true).step_by(5.0).show_value(false),
            );
            ui.label(time(s.cycle.period));
        });
        ui.checkbox(&mut s.cycle.surges, "Plus tôt sur un passage fort");
    });
    if let Some(t) = now.remaining {
        ui.weak(format!("Prochain changement : {}", time(t.ceil())));
    }
}

fn colors(ui: &mut Ui, s: &mut Settings, now: &Now) {
    for (i, p) in PALETTES.iter().enumerate() {
        let (rect, hit) = ui.allocate_exact_size(vec2(326.0, 34.0), egui::Sense::click());
        let paint = ui.painter_at(rect);
        // Dégradé de la palette, en lumière d'écran.
        let n = 48;
        let w = rect.width() / n as f32;
        for k in 0..n {
            let x = k as f32 / n as f32 * 5.0;
            let (a, b) = (p.stops[x as usize], p.stops[x as usize + 1]);
            let c = [0, 1, 2].map(|c| {
                let v = a[c] + (b[c] - a[c]) * x.fract();
                (v.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8
            });
            let r = egui::Rect::from_min_size(rect.min + vec2(k as f32 * w, 0.0), vec2(w + 1.0, rect.height()));
            paint.rect_filled(r, 0.0, Color32::from_rgb(c[0], c[1], c[2]));
        }
        let on = i == now.palette;
        let line = if on {
            3.0
        } else if hit.hovered() {
            1.5
        } else {
            0.0
        };
        paint.rect_stroke(rect, 4.0, egui::Stroke::new(line, Color32::WHITE), egui::StrokeKind::Inside);
        let at = rect.left_center() + vec2(12.0, 0.0);
        let font = egui::FontId::proportional(16.0);
        paint.text(at + vec2(1.0, 1.0), Align2::LEFT_CENTER, p.name, font.clone(), Color32::BLACK);
        paint.text(at, Align2::LEFT_CENTER, p.name, font, Color32::WHITE);
        if hit.clicked() {
            s.palette = i;
        }
    }
    ui.checkbox(&mut s.drift, "Défilement des couleurs");
    ui.checkbox(&mut s.evolve, "Couleurs évolutives");
    ui.add_enabled_ui(s.evolve, |ui| {
        slide(ui, "Une palette", &mut s.palette_secs, 5.0..=120.0, 5.0, time);
    });
    ui.separator();
    slide(ui, "Réaction", &mut s.intensity, 0.0..=1.5, 0.05, percent);
    ui.checkbox(&mut s.soft, "Mode doux");
}

fn image(ui: &mut Ui, s: &mut Settings, now: &Now) {
    ui.checkbox(&mut s.auto_scale, "Résolution automatique");
    if s.auto_scale {
        ui.weak(format!("En ce moment : {}", percent(now.scale)));
    } else {
        slide(ui, "Résolution", &mut s.scale, 0.3..=1.0, 0.05, percent);
    }
    row(ui, "Images/s", |ui| {
        ui.selectable_value(&mut s.fps_limit, 0, "Écran");
        for f in [120, 60, 30] {
            if now.refresh > f as f32 + 5.0 || s.fps_limit == f {
                ui.selectable_value(&mut s.fps_limit, f, f.to_string());
            }
        }
    });
    ui.separator();
    row(ui, "Détails 3D", |ui| {
        ui.selectable_value(&mut s.detail, 0.5, "Légers");
        ui.selectable_value(&mut s.detail, 1.0, "Normaux");
        ui.selectable_value(&mut s.detail, 1.6, "Fins");
    });
    ui.checkbox(&mut s.shadows, "Ombres 3D");
    slide(ui, "Halo", &mut s.glow, 0.0..=2.0, 0.1, percent);
    slide(ui, "Luminosité", &mut s.brightness, 0.6..=1.4, 0.05, percent);
    slide(ui, "Contraste", &mut s.contrast, 0.7..=1.5, 0.05, percent);
    slide(ui, "Saturation", &mut s.saturation, 0.0..=1.6, 0.05, percent);
    ui.separator();
    ui.checkbox(&mut s.fullscreen, "Plein écran");
    ui.checkbox(&mut s.stats, "Afficher les mesures");
    ui.checkbox(&mut s.check_updates, "Chercher les mises à jour au démarrage");
    if ui.button("Réglages d'image par défaut").clicked() {
        let d = Settings::default();
        (s.auto_scale, s.scale, s.fps_limit) = (d.auto_scale, d.scale, d.fps_limit);
        (s.detail, s.shadows, s.glow, s.brightness) = (d.detail, d.shadows, d.glow, d.brightness);
        (s.contrast, s.saturation) = (d.contrast, d.saturation);
    }
}

fn sound(ui: &mut Ui, s: &mut Settings, now: &Now) {
    ui.horizontal(|ui| {
        ui.selectable_value(&mut s.mic, false, "  Son du PC  ");
        ui.selectable_value(&mut s.mic, true, "  Micro  ");
    });
    if s.mic {
        let mics = now.mics.as_deref().unwrap_or_default();
        let mut choice = |ui: &mut Ui, id: &str, name: &str| {
            // Un nom très long est coupé plutôt que d'élargir le panneau.
            let on = s.mic_id == id;
            let b = egui::Button::selectable(on, name).truncate();
            if ui.add(b).clicked() {
                s.mic_id = id.into();
            }
        };
        choice(ui, "", "Micro par défaut");
        for m in mics {
            choice(ui, &m.id, &m.name);
        }
        if now.mics.as_ref().is_some_and(Vec::is_empty) {
            ui.weak("Aucun micro trouvé.");
        } else if now.mics.is_some() && !s.mic_id.is_empty() && mics.iter().all(|m| m.id != s.mic_id) {
            ui.weak("Micro choisi débranché : celui par défaut le remplace.");
        }
    }
    ui.separator();
    // Niveau brut, de -60 dB à 0.
    let db = 20.0 * now.level.max(1e-6).log10();
    let fill = if now.alive { ((db + 60.0) / 60.0).clamp(0.0, 1.0) } else { 0.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(326.0, 12.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 4.0, Color32::from_gray(45));
    let full = egui::Rect::from_min_size(rect.min, vec2(rect.width() * fill, rect.height()));
    ui.painter().rect_filled(full, 4.0, if now.hears { ACCENT } else { Color32::from_gray(110) });
    ui.weak(match (now.alive, now.hears, now.bpm > 0.0) {
        (false, ..) => "Aucun son reçu".into(),
        (_, false, _) if s.mic => "En attente de musique".into(),
        (_, false, _) => "Silence".into(),
        (_, _, true) => format!("Son reçu, {:.0} BPM", now.bpm),
        _ => "Son reçu".into(),
    });
}
