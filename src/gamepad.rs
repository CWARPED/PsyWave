//! Lecture des manettes, branchées à tout moment. La dernière utilisée commande.
use psywave::pad::{Pad, button::*};

#[cfg(target_os = "linux")]
pub use linux::Pads;
#[cfg(windows)]
pub use windows::Pads;

/// Ce que renvoie chaque lecture : état, et vrai si une manette vient d'arriver.
#[derive(Clone, Copy, Default)]
pub struct Reading {
    pub pad: Pad,
    pub arrived: bool,
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use evdev::{AbsoluteAxisCode as Abs, Device, EventSummary, KeyCode as Key};
    use std::collections::{HashMap, HashSet};
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    #[derive(Default)]
    struct State {
        pads: HashMap<PathBuf, (Pad, Instant)>,
        chosen: Option<PathBuf>,
        /// Boutons enfoncés depuis la dernière lecture : un appui bref n'est jamais perdu.
        tapped: u32,
        arrived: bool,
    }
    pub struct Pads(Arc<Mutex<State>>);

    impl Pads {
        pub fn new() -> Self {
            let state = Arc::new(Mutex::new(State::default()));
            let shared = state.clone();
            // Nouveaux appareils : une recherche toutes les deux secondes.
            std::thread::spawn(move || {
                let mut known = HashSet::new();
                loop {
                    let found: HashSet<PathBuf> = std::fs::read_dir("/dev/input")
                        .into_iter()
                        .flatten()
                        .flatten()
                        .map(|e| e.path())
                        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("event")))
                        .collect();
                    known.retain(|p| found.contains(p));
                    for p in found {
                        if known.contains(&p) {
                            continue;
                        }
                        // Juste après le branchement, l'accès peut encore être refusé : on réessaiera.
                        let Ok(d) = Device::open(&p) else { continue };
                        known.insert(p.clone());
                        if d.supported_keys().is_some_and(|k| k.contains(Key::BTN_SOUTH))
                            && d.supported_absolute_axes().is_some_and(|a| a.contains(Abs::ABS_X))
                        {
                            log::info!("manette : {}", d.name().unwrap_or("?"));
                            let shared = shared.clone();
                            std::thread::spawn(move || read(d, p, &shared));
                        }
                    }
                    std::thread::sleep(Duration::from_secs(2));
                }
            });
            Self(state)
        }

        pub fn read(&mut self) -> Reading {
            let mut s = self.0.lock().unwrap();
            // Une même manette peut apparaître deux fois (Steam) : on ne change que si
            // celle qui commande est au repos depuis un moment.
            let idle = s
                .chosen
                .as_ref()
                .and_then(|c| s.pads.get(c))
                .is_none_or(|(p, t)| !p.busy() && t.elapsed().as_secs() >= 1);
            if idle && let Some(p) = s.pads.iter().find(|(_, (p, _))| p.busy()).map(|(k, _)| k.clone()) {
                s.chosen = Some(p);
            }
            let mut pad = s.chosen.as_ref().and_then(|c| s.pads.get(c)).map_or(Pad::default(), |p| p.0);
            pad.buttons |= std::mem::take(&mut s.tapped);
            Reading { pad, arrived: std::mem::take(&mut s.arrived) }
        }
    }

    fn read(mut d: Device, path: PathBuf, shared: &Mutex<State>) {
        // Sur Xbox et compatibles, X et Y sont rangés à l'inverse de Sony et Nintendo.
        let swapped = !matches!(d.input_id().vendor(), 0x054c | 0x057e);
        let range: HashMap<u16, (f32, f32)> = d
            .get_absinfo()
            .into_iter()
            .flatten()
            .map(|(a, i)| (a.0, (i.minimum() as f32, i.maximum() as f32)))
            .collect();
        let unit = |a: Abs, v: i32| {
            let (lo, hi) = range.get(&a.0).copied().unwrap_or((-1.0, 1.0));
            (v as f32 - lo) / (hi - lo).max(1.0)
        };
        // Vieilles manettes : second manche sur Z et RZ, gâchettes en simples boutons.
        let classic = !range.contains_key(&Abs::ABS_RX.0);
        let mut pad = Pad::default();
        {
            let mut s = shared.lock().unwrap();
            s.arrived = true;
            s.pads.insert(path.clone(), (pad, Instant::now()));
        }
        while let Ok(events) = d.fetch_events() {
            let mut tapped = 0;
            for e in events {
                match e.destructure() {
                    EventSummary::Key(_, key, v) => {
                        let bit = match key {
                            Key::BTN_SOUTH => A,
                            Key::BTN_EAST => B,
                            Key::BTN_NORTH => {
                                if swapped {
                                    X
                                } else {
                                    Y
                                }
                            }
                            Key::BTN_WEST => {
                                if swapped {
                                    Y
                                } else {
                                    X
                                }
                            }
                            Key::BTN_TL => LB,
                            Key::BTN_TR => RB,
                            Key::BTN_SELECT => BACK,
                            Key::BTN_START => START,
                            Key::BTN_THUMBR => R3,
                            Key::BTN_DPAD_UP => UP,
                            Key::BTN_DPAD_DOWN => DOWN,
                            Key::BTN_DPAD_LEFT => LEFT,
                            Key::BTN_DPAD_RIGHT => RIGHT,
                            Key::BTN_TL2 if !range.contains_key(&Abs::ABS_Z.0) || classic => {
                                pad.pull[0] = v.min(1) as f32;
                                0
                            }
                            Key::BTN_TR2 if !range.contains_key(&Abs::ABS_RZ.0) || classic => {
                                pad.pull[1] = v.min(1) as f32;
                                0
                            }
                            _ => 0,
                        };
                        if v != 0 {
                            tapped |= bit
                        }
                        if v != 0 { pad.buttons |= bit } else { pad.buttons &= !bit }
                    }
                    EventSummary::AbsoluteAxis(_, a, v) => {
                        let full = 2.0 * unit(a, v) - 1.0;
                        let mut cross = |no: u32, yes: u32| {
                            pad.buttons &= !(no | yes);
                            let on = if v < 0 {
                                no
                            } else if v > 0 {
                                yes
                            } else {
                                0
                            };
                            pad.buttons |= on;
                            tapped |= on;
                        };
                        match a {
                            Abs::ABS_X => pad.left[0] = full,
                            Abs::ABS_Y => pad.left[1] = -full,
                            Abs::ABS_RX => pad.right[0] = full,
                            Abs::ABS_RY => pad.right[1] = -full,
                            Abs::ABS_Z if classic => pad.right[0] = full,
                            Abs::ABS_RZ if classic => pad.right[1] = -full,
                            Abs::ABS_Z => pad.pull[0] = unit(a, v),
                            Abs::ABS_RZ => pad.pull[1] = unit(a, v),
                            Abs::ABS_HAT0X => cross(LEFT, RIGHT),
                            Abs::ABS_HAT0Y => cross(UP, DOWN),
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
            let mut s = shared.lock().unwrap();
            let moved = pad.busy() || tapped != 0;
            if s.chosen.is_none() && moved {
                s.chosen = Some(path.clone());
            }
            if s.chosen.as_ref() == Some(&path) {
                s.tapped |= tapped;
            }
            if let Some(p) = s.pads.get_mut(&path) {
                p.0 = pad;
                if moved {
                    p.1 = Instant::now();
                }
            }
        }
        // Débranchée : plus rien ne doit rester enfoncé.
        shared.lock().unwrap().pads.remove(&path);
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use gilrs::{Axis, Button, EventType, GamepadId, Gilrs};

    pub struct Pads {
        gilrs: Option<Gilrs>,
        chosen: Option<GamepadId>,
    }
    impl Pads {
        pub fn new() -> Self {
            let gilrs = Gilrs::new().map_err(|e| log::warn!("manettes : {e}")).ok();
            Self { gilrs, chosen: None }
        }
        pub fn read(&mut self) -> Reading {
            let Some(g) = &mut self.gilrs else { return Reading::default() };
            let mut arrived = false;
            while let Some(e) = g.next_event() {
                match e.event {
                    EventType::Connected => arrived = true,
                    EventType::ButtonPressed(..) => self.chosen = Some(e.id),
                    EventType::AxisChanged(_, v, _) if v.abs() > 0.4 => self.chosen = Some(e.id),
                    _ => {}
                }
            }
            let Some(p) = self.chosen.and_then(|id| g.connected_gamepad(id)) else {
                return Reading { arrived, ..Default::default() };
            };
            let map = [
                (Button::South, A),
                (Button::East, B),
                (Button::West, X),
                (Button::North, Y),
                (Button::LeftTrigger, LB),
                (Button::RightTrigger, RB),
                (Button::Select, BACK),
                (Button::Start, START),
                (Button::RightThumb, R3),
                (Button::DPadUp, UP),
                (Button::DPadDown, DOWN),
                (Button::DPadLeft, LEFT),
                (Button::DPadRight, RIGHT),
            ];
            let pull = |b| p.button_data(b).map_or(0.0, |d| d.value());
            let pad = Pad {
                left: [p.value(Axis::LeftStickX), p.value(Axis::LeftStickY)],
                right: [p.value(Axis::RightStickX), p.value(Axis::RightStickY)],
                pull: [pull(Button::LeftTrigger2), pull(Button::RightTrigger2)],
                buttons: map.iter().filter(|m| p.is_pressed(m.0)).fold(0, |b, m| b | m.1),
            };
            Reading { pad, arrived }
        }
    }
}
