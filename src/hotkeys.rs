use crate::config::Config;
use eframe::egui;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::GlobalHotKeyManager;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HotkeyAction {
    PlayClip(u64),
    PauseResumeAll,
    StopAll,
}

impl HotkeyAction {
    pub fn label(self, config: &Config) -> String {
        match self {
            HotkeyAction::PlayClip(id) => config
                .clips
                .iter()
                .find(|c| c.id == id)
                .map(|c| format!("Clip \"{}\"", c.name))
                .unwrap_or_else(|| format!("Clip #{id}")),
            HotkeyAction::PauseResumeAll => "Pause / Resume All".into(),
            HotkeyAction::StopAll => "Stop All".into(),
        }
    }
}

pub fn normalize_hotkey_spec(spec: &str) -> Result<String, String> {
    let (_mods, _code, canonical) = parse_parts(spec)?;
    Ok(canonical)
}

pub fn parse_hotkey(spec: &str) -> Result<HotKey, String> {
    let (mods, code, _) = parse_parts(spec)?;
    let modifiers = if mods.is_empty() { None } else { Some(mods) };
    Ok(HotKey::new(modifiers, code))
}

fn parse_parts(spec: &str) -> Result<(Modifiers, Code, String), String> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err("Empty hotkey".into());
    }

    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    let mut super_key = false;
    let mut key_code: Option<(Code, String)> = None;

    for raw in trimmed.split('+') {
        let token = raw.trim();
        if token.is_empty() {
            return Err(format!("Invalid hotkey syntax: \"{trimmed}\""));
        }
        let lower = token.to_ascii_lowercase();
        match lower.as_str() {
            "ctrl" | "control" => ctrl = true,
            "alt" | "option" => alt = true,
            "shift" => shift = true,
            "super" | "win" | "meta" | "cmd" => super_key = true,
            _ => {
                if key_code.is_some() {
                    return Err(format!("Multiple non-modifier keys in \"{trimmed}\""));
                }
                let parsed = parse_code(&lower)
                    .ok_or_else(|| format!("Unknown key \"{token}\" in \"{trimmed}\""))?;
                key_code = Some(parsed);
            }
        }
    }

    let (code, key_label) =
        key_code.ok_or_else(|| format!("No trigger key specified in \"{trimmed}\""))?;

    let mut mods = Modifiers::empty();
    let mut parts = Vec::new();
    if ctrl {
        mods |= Modifiers::CONTROL;
        parts.push("Ctrl".to_string());
    }
    if alt {
        mods |= Modifiers::ALT;
        parts.push("Alt".to_string());
    }
    if shift {
        mods |= Modifiers::SHIFT;
        parts.push("Shift".to_string());
    }
    if super_key {
        mods |= Modifiers::SUPER;
        parts.push("Super".to_string());
    }
    parts.push(key_label);

    Ok((mods, code, parts.join("+")))
}

fn parse_code(lower: &str) -> Option<(Code, String)> {
    if lower.len() == 1 {
        let ch = lower.chars().next()?;
        if ch.is_ascii_alphabetic() {
            let code = match ch {
                'a' => Code::KeyA,
                'b' => Code::KeyB,
                'c' => Code::KeyC,
                'd' => Code::KeyD,
                'e' => Code::KeyE,
                'f' => Code::KeyF,
                'g' => Code::KeyG,
                'h' => Code::KeyH,
                'i' => Code::KeyI,
                'j' => Code::KeyJ,
                'k' => Code::KeyK,
                'l' => Code::KeyL,
                'm' => Code::KeyM,
                'n' => Code::KeyN,
                'o' => Code::KeyO,
                'p' => Code::KeyP,
                'q' => Code::KeyQ,
                'r' => Code::KeyR,
                's' => Code::KeyS,
                't' => Code::KeyT,
                'u' => Code::KeyU,
                'v' => Code::KeyV,
                'w' => Code::KeyW,
                'x' => Code::KeyX,
                'y' => Code::KeyY,
                'z' => Code::KeyZ,
                _ => return None,
            };
            return Some((code, ch.to_ascii_uppercase().to_string()));
        }
        if ch.is_ascii_digit() {
            let code = match ch {
                '0' => Code::Digit0,
                '1' => Code::Digit1,
                '2' => Code::Digit2,
                '3' => Code::Digit3,
                '4' => Code::Digit4,
                '5' => Code::Digit5,
                '6' => Code::Digit6,
                '7' => Code::Digit7,
                '8' => Code::Digit8,
                '9' => Code::Digit9,
                _ => return None,
            };
            return Some((code, ch.to_string()));
        }
    }

    match lower {
        "f1" => Some((Code::F1, "F1".into())),
        "f2" => Some((Code::F2, "F2".into())),
        "f3" => Some((Code::F3, "F3".into())),
        "f4" => Some((Code::F4, "F4".into())),
        "f5" => Some((Code::F5, "F5".into())),
        "f6" => Some((Code::F6, "F6".into())),
        "f7" => Some((Code::F7, "F7".into())),
        "f8" => Some((Code::F8, "F8".into())),
        "f9" => Some((Code::F9, "F9".into())),
        "f10" => Some((Code::F10, "F10".into())),
        "f11" => Some((Code::F11, "F11".into())),
        "f12" => Some((Code::F12, "F12".into())),
        "f13" => Some((Code::F13, "F13".into())),
        "f14" => Some((Code::F14, "F14".into())),
        "f15" => Some((Code::F15, "F15".into())),
        "f16" => Some((Code::F16, "F16".into())),
        "f17" => Some((Code::F17, "F17".into())),
        "f18" => Some((Code::F18, "F18".into())),
        "f19" => Some((Code::F19, "F19".into())),
        "f20" => Some((Code::F20, "F20".into())),
        "f21" => Some((Code::F21, "F21".into())),
        "f22" => Some((Code::F22, "F22".into())),
        "f23" => Some((Code::F23, "F23".into())),
        "f24" => Some((Code::F24, "F24".into())),
        "numpad0" | "num0" => Some((Code::Numpad0, "Numpad0".into())),
        "numpad1" | "num1" => Some((Code::Numpad1, "Numpad1".into())),
        "numpad2" | "num2" => Some((Code::Numpad2, "Numpad2".into())),
        "numpad3" | "num3" => Some((Code::Numpad3, "Numpad3".into())),
        "numpad4" | "num4" => Some((Code::Numpad4, "Numpad4".into())),
        "numpad5" | "num5" => Some((Code::Numpad5, "Numpad5".into())),
        "numpad6" | "num6" => Some((Code::Numpad6, "Numpad6".into())),
        "numpad7" | "num7" => Some((Code::Numpad7, "Numpad7".into())),
        "numpad8" | "num8" => Some((Code::Numpad8, "Numpad8".into())),
        "numpad9" | "num9" => Some((Code::Numpad9, "Numpad9".into())),
        "space" => Some((Code::Space, "Space".into())),
        "enter" | "return" => Some((Code::Enter, "Enter".into())),
        "tab" => Some((Code::Tab, "Tab".into())),
        "insert" => Some((Code::Insert, "Insert".into())),
        "delete" | "del" => Some((Code::Delete, "Delete".into())),
        "home" => Some((Code::Home, "Home".into())),
        "end" => Some((Code::End, "End".into())),
        "pageup" | "pgup" => Some((Code::PageUp, "PageUp".into())),
        "pagedown" | "pgdn" => Some((Code::PageDown, "PageDown".into())),
        "up" | "arrowup" => Some((Code::ArrowUp, "Up".into())),
        "down" | "arrowdown" => Some((Code::ArrowDown, "Down".into())),
        "left" | "arrowleft" => Some((Code::ArrowLeft, "Left".into())),
        "right" | "arrowright" => Some((Code::ArrowRight, "Right".into())),
        "minus" | "-" => Some((Code::Minus, "Minus".into())),
        "equal" | "equals" | "=" => Some((Code::Equal, "Equal".into())),
        "bracketleft" | "[" => Some((Code::BracketLeft, "BracketLeft".into())),
        "bracketright" | "]" => Some((Code::BracketRight, "BracketRight".into())),
        "comma" | "," => Some((Code::Comma, "Comma".into())),
        "period" | "." => Some((Code::Period, "Period".into())),
        "slash" | "/" => Some((Code::Slash, "Slash".into())),
        "semicolon" | ";" => Some((Code::Semicolon, "Semicolon".into())),
        "quote" | "'" => Some((Code::Quote, "Quote".into())),
        "backquote" | "`" => Some((Code::Backquote, "Backquote".into())),
        _ => None,
    }
}

pub fn format_egui_hotkey(modifiers: egui::Modifiers, key: egui::Key) -> Option<String> {
    let key_name = match key {
        egui::Key::A => "A",
        egui::Key::B => "B",
        egui::Key::C => "C",
        egui::Key::D => "D",
        egui::Key::E => "E",
        egui::Key::F => "F",
        egui::Key::G => "G",
        egui::Key::H => "H",
        egui::Key::I => "I",
        egui::Key::J => "J",
        egui::Key::K => "K",
        egui::Key::L => "L",
        egui::Key::M => "M",
        egui::Key::N => "N",
        egui::Key::O => "O",
        egui::Key::P => "P",
        egui::Key::Q => "Q",
        egui::Key::R => "R",
        egui::Key::S => "S",
        egui::Key::T => "T",
        egui::Key::U => "U",
        egui::Key::V => "V",
        egui::Key::W => "W",
        egui::Key::X => "X",
        egui::Key::Y => "Y",
        egui::Key::Z => "Z",
        egui::Key::Num0 => "0",
        egui::Key::Num1 => "1",
        egui::Key::Num2 => "2",
        egui::Key::Num3 => "3",
        egui::Key::Num4 => "4",
        egui::Key::Num5 => "5",
        egui::Key::Num6 => "6",
        egui::Key::Num7 => "7",
        egui::Key::Num8 => "8",
        egui::Key::Num9 => "9",
        egui::Key::F1 => "F1",
        egui::Key::F2 => "F2",
        egui::Key::F3 => "F3",
        egui::Key::F4 => "F4",
        egui::Key::F5 => "F5",
        egui::Key::F6 => "F6",
        egui::Key::F7 => "F7",
        egui::Key::F8 => "F8",
        egui::Key::F9 => "F9",
        egui::Key::F10 => "F10",
        egui::Key::F11 => "F11",
        egui::Key::F12 => "F12",
        egui::Key::F13 => "F13",
        egui::Key::F14 => "F14",
        egui::Key::F15 => "F15",
        egui::Key::F16 => "F16",
        egui::Key::F17 => "F17",
        egui::Key::F18 => "F18",
        egui::Key::F19 => "F19",
        egui::Key::F20 => "F20",
        egui::Key::Space => "Space",
        egui::Key::Enter => "Enter",
        egui::Key::Tab => "Tab",
        egui::Key::Insert => "Insert",
        egui::Key::Delete => "Delete",
        egui::Key::Home => "Home",
        egui::Key::End => "End",
        egui::Key::PageUp => "PageUp",
        egui::Key::PageDown => "PageDown",
        egui::Key::ArrowUp => "Up",
        egui::Key::ArrowDown => "Down",
        egui::Key::ArrowLeft => "Left",
        egui::Key::ArrowRight => "Right",
        egui::Key::Minus => "Minus",
        egui::Key::Equals => "Equal",
        egui::Key::OpenBracket => "BracketLeft",
        egui::Key::CloseBracket => "BracketRight",
        egui::Key::Comma => "Comma",
        egui::Key::Period => "Period",
        egui::Key::Slash => "Slash",
        egui::Key::Semicolon => "Semicolon",
        egui::Key::Quote => "Quote",
        egui::Key::Backtick => "Backquote",
        _ => return None,
    };

    let mut parts = Vec::new();
    if modifiers.ctrl {
        parts.push("Ctrl");
    }
    if modifiers.alt {
        parts.push("Alt");
    }
    if modifiers.shift {
        parts.push("Shift");
    }
    if modifiers.mac_cmd || modifiers.command && !modifiers.ctrl {
        parts.push("Super");
    }
    parts.push(key_name);
    Some(parts.join("+"))
}

pub fn find_conflicts(config: &Config) -> Vec<(String, Vec<HotkeyAction>)> {
    let mut map: HashMap<String, Vec<HotkeyAction>> = HashMap::new();
    let mut record = |spec: &Option<String>, action: HotkeyAction| {
        if let Some(s) = spec.as_deref() {
            if let Ok(canon) = normalize_hotkey_spec(s) {
                map.entry(canon).or_default().push(action);
            }
        }
    };

    record(&config.hotkeys.pause_resume, HotkeyAction::PauseResumeAll);
    record(&config.hotkeys.stop_all, HotkeyAction::StopAll);
    for clip in &config.clips {
        record(&clip.hotkey, HotkeyAction::PlayClip(clip.id));
    }

    let mut conflicts: Vec<(String, Vec<HotkeyAction>)> = map
        .into_iter()
        .filter(|(_, actions)| actions.len() > 1)
        .collect();
    conflicts.sort_by(|a, b| a.0.cmp(&b.0));
    conflicts
}

/// Must stay on the main GUI thread because `GlobalHotKeyManager` is `!Send` on Windows.
pub struct HotkeyRegistry {
    manager: Option<GlobalHotKeyManager>,
    registered: Vec<HotKey>,
    id_to_action: HashMap<u32, HotkeyAction>,
}

impl HotkeyRegistry {
    pub fn new() -> (Self, Option<String>) {
        match GlobalHotKeyManager::new() {
            Ok(mgr) => (
                Self {
                    manager: Some(mgr),
                    registered: Vec::new(),
                    id_to_action: HashMap::new(),
                },
                None,
            ),
            Err(err) => (
                Self {
                    manager: None,
                    registered: Vec::new(),
                    id_to_action: HashMap::new(),
                },
                Some(format!("Global hotkeys unavailable: {err}")),
            ),
        }
    }

    pub fn id_map(&self) -> HashMap<u32, HotkeyAction> {
        self.id_to_action.clone()
    }

    pub fn sync_from_config(&mut self, config: &Config) -> Vec<String> {
        let mut warnings = Vec::new();
        let Some(manager) = self.manager.as_ref() else {
            return warnings;
        };

        if !self.registered.is_empty() {
            let _ = manager.unregister_all(&self.registered);
            self.registered.clear();
        }
        self.id_to_action.clear();

        let conflicts = find_conflicts(config);
        for (spec, actions) in &conflicts {
            let names: Vec<String> = actions.iter().map(|a| a.label(config)).collect();
            warnings.push(format!("Duplicate hotkey {spec}: {}", names.join(", ")));
        }

        let mut bindings: Vec<(String, HotkeyAction)> = Vec::new();
        if let Some(spec) = &config.hotkeys.pause_resume {
            bindings.push((spec.clone(), HotkeyAction::PauseResumeAll));
        }
        if let Some(spec) = &config.hotkeys.stop_all {
            bindings.push((spec.clone(), HotkeyAction::StopAll));
        }
        for clip in &config.clips {
            if let Some(spec) = &clip.hotkey {
                bindings.push((spec.clone(), HotkeyAction::PlayClip(clip.id)));
            }
        }

        for (spec, action) in bindings {
            let hotkey = match parse_hotkey(&spec) {
                Ok(hk) => hk,
                Err(err) => {
                    warnings.push(format!("{}: {err}", action.label(config)));
                    continue;
                }
            };
            if self.id_to_action.contains_key(&hotkey.id()) {
                continue;
            }
            if let Err(err) = manager.register(hotkey) {
                warnings.push(format!(
                    "Could not register {spec} for {}: {err}",
                    action.label(config)
                ));
                continue;
            }
            self.id_to_action.insert(hotkey.id(), action);
            self.registered.push(hotkey);
        }

        warnings
    }

    #[allow(dead_code)]
    pub fn action_for_id(&self, id: u32) -> Option<HotkeyAction> {
        self.id_to_action.get(&id).copied()
    }
}

impl Drop for HotkeyRegistry {
    fn drop(&mut self) {
        if let Some(manager) = self.manager.as_ref() {
            if !self.registered.is_empty() {
                let _ = manager.unregister_all(&self.registered);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ClipEntry;

    #[test]
    fn test_parse_hotkey_variants() {
        assert!(parse_hotkey("F1").is_ok());
        assert!(parse_hotkey("ctrl + shift + 1").is_ok());
        assert!(parse_hotkey("Alt+Numpad5").is_ok());
        assert_eq!(
            normalize_hotkey_spec("shift+control+a").unwrap(),
            "Ctrl+Shift+A"
        );
        assert!(parse_hotkey("").is_err());
        assert!(parse_hotkey("Ctrl+Alt").is_err());
        assert!(parse_hotkey("Ctrl+A+B").is_err());
        assert!(parse_hotkey("Ctrl+UnknownKey").is_err());
    }

    #[test]
    fn test_detect_conflicts_across_clips_and_globals() {
        let mut cfg = Config::default();
        cfg.hotkeys.stop_all = Some("ctrl+s".into());
        cfg.clips.push(ClipEntry {
            id: 1,
            name: "One".into(),
            hotkey: Some("Control+S".into()),
            ..ClipEntry::default()
        });
        cfg.clips.push(ClipEntry {
            id: 2,
            name: "Two".into(),
            hotkey: Some("F5".into()),
            ..ClipEntry::default()
        });
        let conflicts = find_conflicts(&cfg);
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].0, "Ctrl+S");
        assert_eq!(
            conflicts[0].1,
            vec![HotkeyAction::StopAll, HotkeyAction::PlayClip(1)]
        );
    }

    #[test]
    fn test_format_egui_hotkey_canonical() {
        let mods = egui::Modifiers {
            ctrl: true,
            shift: true,
            ..Default::default()
        };
        assert_eq!(
            format_egui_hotkey(mods, egui::Key::F1).as_deref(),
            Some("Ctrl+Shift+F1")
        );
        assert_eq!(
            format_egui_hotkey(egui::Modifiers::NONE, egui::Key::Space).as_deref(),
            Some("Space")
        );
    }
}
