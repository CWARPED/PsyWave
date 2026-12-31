//! Clavier, souris et manette : ce que chaque geste demande à l'appli.
use crate::App;
use crate::screen::Screen;
use psywave::pad::Pad;
use psywave::settings::MAX_SPEED;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};
use winit::window::{CursorGrabMode, WindowId};

impl App {
    /// En vol 3D, la souris est cachée et prise ; ailleurs, elle est rendue.
    pub fn hold_mouse(&mut self) {
        let want = self.director.manual() && self.director.solid() && !self.panel && self.focused;
        let Some(s) = &self.screen else { return };
        if want == self.locked {
            return;
        }
        if want {
            let w = &s.window;
            let done =
                w.set_cursor_grab(CursorGrabMode::Locked).or_else(|_| w.set_cursor_grab(CursorGrabMode::Confined));
            // Refusé (fenêtre pas encore active) : on réessaie à l'image suivante.
            if done.is_err() {
                return;
            }
            w.set_cursor_visible(false);
        } else {
            let _ = s.window.set_cursor_grab(CursorGrabMode::None);
        }
        self.cursor = !want;
        self.locked = want;
        self.grab = None;
    }
    pub fn gamepad(&mut self, el: &ActiveEventLoop) {
        let r = self.pads.read();
        if r.arrived {
            self.note = (
                "Manette : manches  diriger     Y  contrôle manuel     A  plongée suivante     X  autre fractale"
                    .into(),
                Instant::now() + Duration::from_secs(5),
            );
        }
        let pad = if self.focused { r.pad.tidy() } else { Pad::default() };
        self.director.pad = pad;
        for k in pad.orders(self.buttons) {
            let key = match k {
                " " => Key::Named(NamedKey::Space),
                "Tab" => Key::Named(NamedKey::Tab),
                c => Key::Character(c.into()),
            };
            self.key(&key, el);
        }
        self.buttons = pad.buttons;
    }

    pub fn manual(&mut self) {
        let on = !self.director.manual();
        self.director.set_manual(on);
        self.flight = [false; 6];
        self.grab = None;
        if on {
            self.help_until = Instant::now() + Duration::from_secs(8);
            self.say("Contrôle manuel");
        } else {
            self.say("Plongée automatique");
        }
    }
    /// Molette et touches + / - : vitesse, ou zoom sur la souris dans une carte 2D.
    fn wheel(&mut self, up: f32) {
        if !self.director.manual() {
            return self.speed(0.1 * up);
        }
        if let (false, Some(s)) = (self.director.solid(), &self.screen) {
            let half = s.config.height as f32 / 2.0;
            let h = &mut self.director.hand;
            h.zoom += up;
            h.aim = [self.mouse[0] / half - s.config.width as f32 / s.config.height as f32, 1.0 - self.mouse[1] / half];
            return;
        }
        let h = &mut self.director.hand;
        h.speed = (h.speed * 1.15f32.powf(up)).clamp(0.1, 4.0);
        let v = h.speed * 100.0;
        self.say(format!("Vitesse : {v:.0} %"));
    }

    fn speed(&mut self, by: f32) {
        self.settings.speed = ((self.settings.speed + by).clamp(0.0, MAX_SPEED) * 20.0).round() / 20.0;
        let v = (self.settings.speed * 100.0).round();
        self.say(if v > 0.0 { format!("Vitesse : {v} %") } else { "Arrêt".into() });
    }
    fn back(&mut self) {
        let done = self.director.dive_back();
        self.say(if done { "Plongée précédente" } else { "Pas de plongée précédente" });
    }

    /// Direction demandée : flèches, sinon distance glissée à la souris.
    fn steer(&self) -> [f32; 2] {
        let [left, right, down, up] = self.arrows.map(|on| on as u8 as f32);
        if let (Some(from), Some(s)) = (self.grab, &self.screen) {
            let k = 4.0 / s.config.height as f32;
            let [x, y] = [(self.mouse[0] - from[0]) * k, (from[1] - self.mouse[1]) * k];
            return [x, y].map(|v| v.clamp(-1.0, 1.0));
        }
        [right - left, up - down]
    }

    pub fn key(&mut self, key: &Key, el: &ActiveEventLoop) {
        match key.as_ref() {
            Key::Named(NamedKey::Escape) if self.panel => self.panel = false,
            Key::Named(NamedKey::Escape) if self.director.manual() => self.manual(),
            Key::Named(NamedKey::Escape) => el.exit(),
            Key::Named(NamedKey::Space) => {
                let k = self.director.next_kind();
                self.say(k.name());
            }
            Key::Named(NamedKey::Tab) => {
                self.settings.solid = !self.settings.solid;
                self.say(if self.settings.solid { "Mode 3D" } else { "Mode 2D" });
            }
            Key::Character(c) => match c.to_lowercase().as_str() {
                "m" => self.panel = !self.panel,
                "n" => {
                    self.director.dive_again();
                    self.say("Plongée suivante");
                }
                "b" => self.back(),
                "v" => self.manual(),
                "r" if self.director.manual() => self.director.hand.face = true,
                "+" | "=" => self.wheel(2.0),
                "-" => self.wheel(-2.0),
                "p" => {
                    self.director.next_palette();
                    let n = self.director.palette_name();
                    self.say(format!("Palette : {n}"));
                }
                "c" => {
                    self.settings.evolve = !self.settings.evolve;
                    let on = self.settings.evolve;
                    self.say(if on { "Couleurs évolutives" } else { "Couleurs fixes" });
                }
                "d" => {
                    self.settings.soft = !self.settings.soft;
                    let on = self.settings.soft;
                    self.say(if on { "Mode doux activé" } else { "Mode doux désactivé" });
                }
                "f" => self.settings.fullscreen = !self.settings.fullscreen,
                "i" => self.settings.stats = !self.settings.stats,
                "h" => self.help_until = Instant::now() + Duration::from_secs(6),
                _ => {}
            },
            _ => {}
        }
    }

    /// Touches simulées par `--touches` (essais).
    pub fn simulate_keys(&mut self, el: &ActiveEventLoop) {
        let age = self.started.elapsed().as_secs_f32();
        while let Some(i) = self.opt.keys.iter().position(|k| age >= k.0) {
            let k = self.opt.keys.remove(i).1;
            let place = |names: &[&str]| names.iter().position(|n| *n == k);
            if let (true, Some(i)) = (self.director.manual(), place(&["z", "s", "q", "d", "a", "e"])) {
                self.flight[i] = !self.flight[i];
            } else if let Some(i) = place(&["gauche", "droite", "bas", "haut"]) {
                self.arrows[i] = !self.arrows[i];
            } else {
                self.key(&Key::Character(k.into()), el);
            }
        }
    }

    /// Transmet à la scène les touches et la souris tenues.
    pub fn command(&mut self) {
        if !self.director.manual() {
            self.director.pilot.steer = self.steer();
            return;
        }
        let on = |i: usize| self.flight[i] as u8 as f32;
        let [left, right, down, up] = self.arrows.map(|on| on as u8 as f32);
        let h = &mut self.director.hand;
        h.go = [on(3) - on(2), 0.0, on(0) - on(1)];
        h.turn = [right - left, up - down];
        h.roll = on(5) - on(4);
        self.director.invert = self.settings.invert;
        if self.director.eye().is_some_and(|e| e.1) && self.note.1 < Instant::now() {
            self.say("R  retrouver la fractale");
        }
    }

    /// Touche physique : vol et flèches se tiennent, le reste agit à l'appui.
    fn typed(&mut self, event: &KeyEvent, synthetic: bool, el: &ActiveEventLoop) {
        let down = event.state == ElementState::Pressed;
        if let (true, false, Some(i)) = (self.director.manual(), synthetic, flight(&event.physical_key)) {
            self.flight[i] = down;
        } else if let Some(i) = arrow(&event.logical_key) {
            self.arrows[i] = down;
        } else if down && !event.repeat && !synthetic {
            // `synthetic` : frappe recréée par le système quand la fenêtre prend le focus.
            self.key(&event.logical_key, el);
        }
    }

    fn pointed(&mut self, at: [f32; 2]) {
        let from = std::mem::replace(&mut self.mouse, at);
        if let (true, Some(_), Some(s)) = (self.director.manual(), self.grab, &self.screen) {
            let k = 2.0 / s.config.height as f32;
            let d = &mut self.director.hand.drag;
            *d = [d[0] + (at[0] - from[0]) * k, d[1] - (at[1] - from[1]) * k];
            return; // en vol, pas d'aide à chaque mouvement
        }
        self.help_until = self.help_until.max(Instant::now() + Duration::from_millis(2500));
    }
}

/// Place d'une flèche du clavier dans `App::arrows`.
fn arrow(k: &Key) -> Option<usize> {
    let Key::Named(k) = k else { return None };
    use NamedKey::{ArrowDown, ArrowLeft, ArrowRight, ArrowUp};
    [ArrowLeft, ArrowRight, ArrowDown, ArrowUp].iter().position(|a| a == k)
}

/// Touches de vol, par leur place : Z S Q D A E sur un clavier français, W S A D Q E ailleurs.
fn flight(k: &PhysicalKey) -> Option<usize> {
    use KeyCode::{KeyA, KeyD, KeyE, KeyQ, KeyS, KeyW};
    let PhysicalKey::Code(k) = k else { return None };
    [KeyW, KeyS, KeyA, KeyD, KeyQ, KeyE].iter().position(|a| a == k)
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.screen.is_none() {
            match Screen::open(el, &self.settings, self.opt.captures.is_some()) {
                Ok(s) => {
                    s.window.request_redraw();
                    self.screen = Some(s);
                    self.last = Instant::now();
                    self.help_until = self.last + Duration::from_secs(6);
                }
                Err(e) => {
                    self.error = Some(e);
                    el.exit();
                }
            }
        }
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta: (x, y) } = event
            && self.locked
        {
            // Radians par point de souris, comme dans la plupart des jeux.
            let k = 0.0022 * self.settings.mouse;
            let up = if self.settings.invert { k } else { -k };
            let d = &mut self.director.hand.drag;
            *d = [d[0] + x as f32 * k, d[1] + y as f32 * up];
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if let Some(s) = &mut self.screen {
            // Le clavier reste aux raccourcis : le panneau se pilote à la souris.
            if !matches!(event, WindowEvent::KeyboardInput { .. }) {
                let _ = s.egui.on_window_event(&s.window, &event);
            }
        }
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(size) => {
                if let Some(s) = &mut self.screen {
                    s.resize(size.width, size.height);
                }
            }
            WindowEvent::Moved(_) => {
                if let Some(s) = &mut self.screen {
                    s.follow_monitor();
                }
            }
            WindowEvent::KeyboardInput { event, is_synthetic, .. } => self.typed(&event, is_synthetic, el),
            WindowEvent::Focused(true) => self.focused = true,
            WindowEvent::Focused(false) => {
                self.focused = false;
                self.arrows = [false; 4];
                self.flight = [false; 6];
                self.grab = None;
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                let free = !self.panel
                    && !self.locked
                    && self.screen.as_ref().is_some_and(|s| !s.egui.egui_ctx().is_pointer_over_egui());
                self.grab = (state == ElementState::Pressed && free).then_some(self.mouse);
            }
            WindowEvent::MouseWheel { delta, .. } if !self.panel => {
                let up = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    // Pavé tactile : beaucoup de petits pas.
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 60.0,
                };
                self.wheel(up.clamp(-2.0, 2.0));
            }
            WindowEvent::CursorMoved { .. } if self.locked => {}
            WindowEvent::CursorMoved { position, .. } => self.pointed([position.x as f32, position.y as f32]),
            WindowEvent::RedrawRequested => {
                self.frame(el);
                if let Some(s) = &self.screen {
                    s.window.request_redraw();
                }
            }
            _ => {}
        }
    }
}
