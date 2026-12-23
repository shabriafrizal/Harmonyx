use crate::audio::{AudioEngine, ClipPlaySpec};
use crate::config::Config;
use eframe::egui;
use std::collections::{BTreeSet, HashMap};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, RwLock};

pub const MAX_CHORD_KEYS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum KeyToken {
    // Modifiers ordered first for canonical display: Ctrl+Alt+Shift+Super+<Key>
    Ctrl,
    Alt,
    Shift,
    Super,
    A,
    B,
    C,
    D,
    E,
    F,
    G,
    H,
    I,
    J,
    K,
    L,
    M,
    N,
    O,
    P,
    Q,
    R,
    S,
    T,
    U,
    V,
    W,
    X,
    Y,
    Z,
    Digit0,
    Digit1,
    Digit2,
    Digit3,
    Digit4,
    Digit5,
    Digit6,
    Digit7,
    Digit8,
    Digit9,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
    F13,
    F14,
    F15,
    F16,
    F17,
    F18,
    F19,
    F20,
    F21,
    F22,
    F23,
    F24,
    Numpad0,
    Numpad1,
    Numpad2,
    Numpad3,
    Numpad4,
    Numpad5,
    Numpad6,
    Numpad7,
    Numpad8,
    Numpad9,
    NumpadAdd,
    NumpadSub,
    NumpadMul,
    NumpadDiv,
    NumpadDec,
    Space,
    Enter,
    Tab,
    Insert,
    Delete,
    Home,
    End,
    PageUp,
    PageDown,
    Up,
    Down,
    Left,
    Right,
    Minus,
    Equal,
    BracketLeft,
    BracketRight,
    Comma,
    Period,
    Slash,
    Semicolon,
    Quote,
    Backquote,
    Backslash,
    Escape,
}

impl KeyToken {
    pub fn is_modifier(self) -> bool {
        matches!(
            self,
            KeyToken::Ctrl | KeyToken::Alt | KeyToken::Shift | KeyToken::Super
        )
    }

    pub fn label(self) -> &'static str {
        match self {
            KeyToken::Ctrl => "Ctrl",
            KeyToken::Alt => "Alt",
            KeyToken::Shift => "Shift",
            KeyToken::Super => "Super",
            KeyToken::A => "A",
            KeyToken::B => "B",
            KeyToken::C => "C",
            KeyToken::D => "D",
            KeyToken::E => "E",
            KeyToken::F => "F",
            KeyToken::G => "G",
            KeyToken::H => "H",
            KeyToken::I => "I",
            KeyToken::J => "J",
            KeyToken::K => "K",
            KeyToken::L => "L",
            KeyToken::M => "M",
            KeyToken::N => "N",
            KeyToken::O => "O",
            KeyToken::P => "P",
            KeyToken::Q => "Q",
            KeyToken::R => "R",
            KeyToken::S => "S",
            KeyToken::T => "T",
            KeyToken::U => "U",
            KeyToken::V => "V",
            KeyToken::W => "W",
            KeyToken::X => "X",
            KeyToken::Y => "Y",
            KeyToken::Z => "Z",
            KeyToken::Digit0 => "0",
            KeyToken::Digit1 => "1",
            KeyToken::Digit2 => "2",
            KeyToken::Digit3 => "3",
            KeyToken::Digit4 => "4",
            KeyToken::Digit5 => "5",
            KeyToken::Digit6 => "6",
            KeyToken::Digit7 => "7",
            KeyToken::Digit8 => "8",
            KeyToken::Digit9 => "9",
            KeyToken::F1 => "F1",
            KeyToken::F2 => "F2",
            KeyToken::F3 => "F3",
            KeyToken::F4 => "F4",
            KeyToken::F5 => "F5",
            KeyToken::F6 => "F6",
            KeyToken::F7 => "F7",
            KeyToken::F8 => "F8",
            KeyToken::F9 => "F9",
            KeyToken::F10 => "F10",
            KeyToken::F11 => "F11",
            KeyToken::F12 => "F12",
            KeyToken::F13 => "F13",
            KeyToken::F14 => "F14",
            KeyToken::F15 => "F15",
            KeyToken::F16 => "F16",
            KeyToken::F17 => "F17",
            KeyToken::F18 => "F18",
            KeyToken::F19 => "F19",
            KeyToken::F20 => "F20",
            KeyToken::F21 => "F21",
            KeyToken::F22 => "F22",
            KeyToken::F23 => "F23",
            KeyToken::F24 => "F24",
            KeyToken::Numpad0 => "Numpad0",
            KeyToken::Numpad1 => "Numpad1",
            KeyToken::Numpad2 => "Numpad2",
            KeyToken::Numpad3 => "Numpad3",
            KeyToken::Numpad4 => "Numpad4",
            KeyToken::Numpad5 => "Numpad5",
            KeyToken::Numpad6 => "Numpad6",
            KeyToken::Numpad7 => "Numpad7",
            KeyToken::Numpad8 => "Numpad8",
            KeyToken::Numpad9 => "Numpad9",
            KeyToken::NumpadAdd => "NumpadAdd",
            KeyToken::NumpadSub => "NumpadSub",
            KeyToken::NumpadMul => "NumpadMul",
            KeyToken::NumpadDiv => "NumpadDiv",
            KeyToken::NumpadDec => "NumpadDec",
            KeyToken::Space => "Space",
            KeyToken::Enter => "Enter",
            KeyToken::Tab => "Tab",
            KeyToken::Insert => "Insert",
            KeyToken::Delete => "Delete",
            KeyToken::Home => "Home",
            KeyToken::End => "End",
            KeyToken::PageUp => "PageUp",
            KeyToken::PageDown => "PageDown",
            KeyToken::Up => "Up",
            KeyToken::Down => "Down",
            KeyToken::Left => "Left",
            KeyToken::Right => "Right",
            KeyToken::Minus => "Minus",
            KeyToken::Equal => "Equal",
            KeyToken::BracketLeft => "BracketLeft",
            KeyToken::BracketRight => "BracketRight",
            KeyToken::Comma => "Comma",
            KeyToken::Period => "Period",
            KeyToken::Slash => "Slash",
            KeyToken::Semicolon => "Semicolon",
            KeyToken::Quote => "Quote",
            KeyToken::Backquote => "Backquote",
            KeyToken::Backslash => "Backslash",
            KeyToken::Escape => "Escape",
        }
    }

    pub fn from_token_str(raw: &str) -> Option<Self> {
        let lower = raw.trim().to_ascii_lowercase();
        if lower.len() == 1 {
            return match lower.chars().next()? {
                'a' => Some(KeyToken::A),
                'b' => Some(KeyToken::B),
                'c' => Some(KeyToken::C),
                'd' => Some(KeyToken::D),
                'e' => Some(KeyToken::E),
                'f' => Some(KeyToken::F),
                'g' => Some(KeyToken::G),
                'h' => Some(KeyToken::H),
                'i' => Some(KeyToken::I),
                'j' => Some(KeyToken::J),
                'k' => Some(KeyToken::K),
                'l' => Some(KeyToken::L),
                'm' => Some(KeyToken::M),
                'n' => Some(KeyToken::N),
                'o' => Some(KeyToken::O),
                'p' => Some(KeyToken::P),
                'q' => Some(KeyToken::Q),
                'r' => Some(KeyToken::R),
                's' => Some(KeyToken::S),
                't' => Some(KeyToken::T),
                'u' => Some(KeyToken::U),
                'v' => Some(KeyToken::V),
                'w' => Some(KeyToken::W),
                'x' => Some(KeyToken::X),
                'y' => Some(KeyToken::Y),
                'z' => Some(KeyToken::Z),
                '0' => Some(KeyToken::Digit0),
                '1' => Some(KeyToken::Digit1),
                '2' => Some(KeyToken::Digit2),
                '3' => Some(KeyToken::Digit3),
                '4' => Some(KeyToken::Digit4),
                '5' => Some(KeyToken::Digit5),
                '6' => Some(KeyToken::Digit6),
                '7' => Some(KeyToken::Digit7),
                '8' => Some(KeyToken::Digit8),
                '9' => Some(KeyToken::Digit9),
                '-' => Some(KeyToken::Minus),
                '=' => Some(KeyToken::Equal),
                '[' => Some(KeyToken::BracketLeft),
                ']' => Some(KeyToken::BracketRight),
                ',' => Some(KeyToken::Comma),
                '.' => Some(KeyToken::Period),
                '/' => Some(KeyToken::Slash),
                ';' => Some(KeyToken::Semicolon),
                '\'' => Some(KeyToken::Quote),
                '`' => Some(KeyToken::Backquote),
                '\\' => Some(KeyToken::Backslash),
                _ => None,
            };
        }

        match lower.as_str() {
            "ctrl" | "control" => Some(KeyToken::Ctrl),
            "alt" | "option" => Some(KeyToken::Alt),
            "shift" => Some(KeyToken::Shift),
            "super" | "win" | "meta" | "cmd" => Some(KeyToken::Super),
            "f1" => Some(KeyToken::F1),
            "f2" => Some(KeyToken::F2),
            "f3" => Some(KeyToken::F3),
            "f4" => Some(KeyToken::F4),
            "f5" => Some(KeyToken::F5),
            "f6" => Some(KeyToken::F6),
            "f7" => Some(KeyToken::F7),
            "f8" => Some(KeyToken::F8),
            "f9" => Some(KeyToken::F9),
            "f10" => Some(KeyToken::F10),
            "f11" => Some(KeyToken::F11),
            "f12" => Some(KeyToken::F12),
            "f13" => Some(KeyToken::F13),
            "f14" => Some(KeyToken::F14),
            "f15" => Some(KeyToken::F15),
            "f16" => Some(KeyToken::F16),
            "f17" => Some(KeyToken::F17),
            "f18" => Some(KeyToken::F18),
            "f19" => Some(KeyToken::F19),
            "f20" => Some(KeyToken::F20),
            "f21" => Some(KeyToken::F21),
            "f22" => Some(KeyToken::F22),
            "f23" => Some(KeyToken::F23),
            "f24" => Some(KeyToken::F24),
            "numpad0" | "num0" => Some(KeyToken::Numpad0),
            "numpad1" | "num1" => Some(KeyToken::Numpad1),
            "numpad2" | "num2" => Some(KeyToken::Numpad2),
            "numpad3" | "num3" => Some(KeyToken::Numpad3),
            "numpad4" | "num4" => Some(KeyToken::Numpad4),
            "numpad5" | "num5" => Some(KeyToken::Numpad5),
            "numpad6" | "num6" => Some(KeyToken::Numpad6),
            "numpad7" | "num7" => Some(KeyToken::Numpad7),
            "numpad8" | "num8" => Some(KeyToken::Numpad8),
            "numpad9" | "num9" => Some(KeyToken::Numpad9),
            "numpadadd" | "numadd" => Some(KeyToken::NumpadAdd),
            "numpadsub" | "numsub" | "numpadminus" => Some(KeyToken::NumpadSub),
            "numpadmul" | "nummul" => Some(KeyToken::NumpadMul),
            "numpaddiv" | "numdiv" => Some(KeyToken::NumpadDiv),
            "numpaddec" | "numdec" => Some(KeyToken::NumpadDec),
            "space" => Some(KeyToken::Space),
            "enter" | "return" => Some(KeyToken::Enter),
            "tab" => Some(KeyToken::Tab),
            "insert" => Some(KeyToken::Insert),
            "delete" | "del" => Some(KeyToken::Delete),
            "home" => Some(KeyToken::Home),
            "end" => Some(KeyToken::End),
            "pageup" | "pgup" => Some(KeyToken::PageUp),
            "pagedown" | "pgdn" => Some(KeyToken::PageDown),
            "up" | "arrowup" => Some(KeyToken::Up),
            "down" | "arrowdown" => Some(KeyToken::Down),
            "left" | "arrowleft" => Some(KeyToken::Left),
            "right" | "arrowright" => Some(KeyToken::Right),
            "minus" => Some(KeyToken::Minus),
            "equal" | "equals" => Some(KeyToken::Equal),
            "bracketleft" => Some(KeyToken::BracketLeft),
            "bracketright" => Some(KeyToken::BracketRight),
            "comma" => Some(KeyToken::Comma),
            "period" => Some(KeyToken::Period),
            "slash" => Some(KeyToken::Slash),
            "semicolon" => Some(KeyToken::Semicolon),
            "quote" => Some(KeyToken::Quote),
            "backquote" => Some(KeyToken::Backquote),
            "backslash" => Some(KeyToken::Backslash),
            "escape" | "esc" => Some(KeyToken::Escape),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct HotkeyChord {
    pub keys: BTreeSet<KeyToken>,
}

impl HotkeyChord {
    pub fn format_chord(&self) -> String {
        format_keys(&self.keys)
    }
}

pub fn format_keys(keys: &BTreeSet<KeyToken>) -> String {
    keys.iter()
        .map(|k| k.label())
        .collect::<Vec<_>>()
        .join("+")
}

pub fn parse_chord(spec: &str) -> Result<HotkeyChord, String> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err("Empty hotkey".into());
    }
    let mut keys = BTreeSet::new();
    for raw in trimmed.split('+') {
        let token = raw.trim();
        if token.is_empty() {
            return Err(format!("Invalid hotkey syntax: \"{trimmed}\""));
        }
        let parsed = KeyToken::from_token_str(token)
            .ok_or_else(|| format!("Unknown key \"{token}\" in \"{trimmed}\""))?;
        if parsed == KeyToken::Escape {
            return Err("Escape is reserved to cancel recording.".into());
        }
        keys.insert(parsed);
    }
    if keys.is_empty() {
        return Err("Empty hotkey".into());
    }
    if keys.len() > MAX_CHORD_KEYS {
        return Err(format!("Maximum {MAX_CHORD_KEYS} keys per combination."));
    }
    Ok(HotkeyChord { keys })
}

pub fn normalize_hotkey_spec(spec: &str) -> Result<String, String> {
    Ok(parse_chord(spec)?.format_chord())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HotkeyAction {
    PlayClip(u64),
    PauseResumeAll,
    StopAll,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordEvent {
    Preview(String),
    Committed(String),
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EngineEvent {
    None,
    Triggered(HotkeyAction),
    RecordPreview(String),
    RecordCommitted(String),
    RecordCancelled,
}

struct RecorderState {
    active: BTreeSet<KeyToken>,
    peak: BTreeSet<KeyToken>,
}

/// Pure rising-edge chord detector with longest-match priority and stuck-key pruning.
pub struct ChordEngine {
    held: BTreeSet<KeyToken>,
    bindings: Vec<(HotkeyChord, HotkeyAction)>,
    recording: Option<RecorderState>,
}

impl ChordEngine {
    pub fn new() -> Self {
        Self {
            held: BTreeSet::new(),
            bindings: Vec::new(),
            recording: None,
        }
    }

    pub fn set_bindings(&mut self, bindings: Vec<(HotkeyChord, HotkeyAction)>) {
        self.bindings = bindings;
    }

    pub fn start_recording(&mut self) {
        self.recording = Some(RecorderState {
            active: BTreeSet::new(),
            peak: BTreeSet::new(),
        });
    }

    pub fn cancel_recording(&mut self) {
        self.recording = None;
    }

    pub fn on_key_down(
        &mut self,
        key: KeyToken,
        is_still_held: impl Fn(KeyToken) -> bool,
    ) -> EngineEvent {
        // Prune keys dropped by focus changes, Alt+Tab, or Win+L so chords never get stuck.
        self.held.retain(|&k| k == key || is_still_held(k));

        if let Some(rec) = &mut self.recording {
            if key == KeyToken::Escape {
                self.recording = None;
                return EngineEvent::RecordCancelled;
            }
            if !rec.active.contains(&key) {
                rec.active.insert(key);
                if rec.peak.len() < MAX_CHORD_KEYS {
                    rec.peak.insert(key);
                }
                return EngineEvent::RecordPreview(format_keys(&rec.peak));
            }
            return EngineEvent::None;
        }

        // Ignore OS key auto-repeat while key is already held.
        if !self.held.insert(key) {
            return EngineEvent::None;
        }

        // Fire only the most specific (longest) chord containing the newly pressed key.
        let best = self
            .bindings
            .iter()
            .filter(|(chord, _)| chord.keys.contains(&key) && chord.keys.is_subset(&self.held))
            .max_by_key(|(chord, _)| chord.keys.len())
            .map(|(_, action)| *action);

        match best {
            Some(action) => EngineEvent::Triggered(action),
            None => EngineEvent::None,
        }
    }

    pub fn on_key_up(&mut self, key: KeyToken) -> EngineEvent {
        self.held.remove(&key);
        if let Some(rec) = &mut self.recording {
            rec.active.remove(&key);
            if !rec.peak.is_empty() && (rec.active.is_empty() || !key.is_modifier()) {
                let committed = format_keys(&rec.peak);
                self.recording = None;
                return EngineEvent::RecordCommitted(committed);
            }
        }
        EngineEvent::None
    }
}

pub fn collect_bindings(config: &Config) -> Vec<(HotkeyChord, HotkeyAction)> {
    let mut out = Vec::new();
    for spec in &config.hotkeys.pause_resume_keys {
        if let Ok(chord) = parse_chord(spec) {
            out.push((chord, HotkeyAction::PauseResumeAll));
        }
    }
    for spec in &config.hotkeys.stop_all_keys {
        if let Ok(chord) = parse_chord(spec) {
            out.push((chord, HotkeyAction::StopAll));
        }
    }
    for clip in &config.clips {
        for spec in &clip.hotkeys {
            if let Ok(chord) = parse_chord(spec) {
                out.push((chord, HotkeyAction::PlayClip(clip.id)));
            }
        }
    }
    out
}

pub fn find_conflicts(config: &Config) -> Vec<(String, Vec<HotkeyAction>)> {
    let mut map: HashMap<String, Vec<HotkeyAction>> = HashMap::new();
    for (chord, action) in collect_bindings(config) {
        map.entry(chord.format_chord()).or_default().push(action);
    }
    let mut conflicts: Vec<(String, Vec<HotkeyAction>)> = map
        .into_iter()
        .filter(|(_, actions)| actions.len() > 1)
        .collect();
    conflicts.sort_by(|a, b| a.0.cmp(&b.0));
    conflicts
}

pub fn format_egui_hotkey(modifiers: egui::Modifiers, key: egui::Key) -> Option<String> {
    let token = match key {
        egui::Key::A => KeyToken::A,
        egui::Key::B => KeyToken::B,
        egui::Key::C => KeyToken::C,
        egui::Key::D => KeyToken::D,
        egui::Key::E => KeyToken::E,
        egui::Key::F => KeyToken::F,
        egui::Key::G => KeyToken::G,
        egui::Key::H => KeyToken::H,
        egui::Key::I => KeyToken::I,
        egui::Key::J => KeyToken::J,
        egui::Key::K => KeyToken::K,
        egui::Key::L => KeyToken::L,
        egui::Key::M => KeyToken::M,
        egui::Key::N => KeyToken::N,
        egui::Key::O => KeyToken::O,
        egui::Key::P => KeyToken::P,
        egui::Key::Q => KeyToken::Q,
        egui::Key::R => KeyToken::R,
        egui::Key::S => KeyToken::S,
        egui::Key::T => KeyToken::T,
        egui::Key::U => KeyToken::U,
        egui::Key::V => KeyToken::V,
        egui::Key::W => KeyToken::W,
        egui::Key::X => KeyToken::X,
        egui::Key::Y => KeyToken::Y,
        egui::Key::Z => KeyToken::Z,
        egui::Key::Num0 => KeyToken::Digit0,
        egui::Key::Num1 => KeyToken::Digit1,
        egui::Key::Num2 => KeyToken::Digit2,
        egui::Key::Num3 => KeyToken::Digit3,
        egui::Key::Num4 => KeyToken::Digit4,
        egui::Key::Num5 => KeyToken::Digit5,
        egui::Key::Num6 => KeyToken::Digit6,
        egui::Key::Num7 => KeyToken::Digit7,
        egui::Key::Num8 => KeyToken::Digit8,
        egui::Key::Num9 => KeyToken::Digit9,
        egui::Key::F1 => KeyToken::F1,
        egui::Key::F2 => KeyToken::F2,
        egui::Key::F3 => KeyToken::F3,
        egui::Key::F4 => KeyToken::F4,
        egui::Key::F5 => KeyToken::F5,
        egui::Key::F6 => KeyToken::F6,
        egui::Key::F7 => KeyToken::F7,
        egui::Key::F8 => KeyToken::F8,
        egui::Key::F9 => KeyToken::F9,
        egui::Key::F10 => KeyToken::F10,
        egui::Key::F11 => KeyToken::F11,
        egui::Key::F12 => KeyToken::F12,
        egui::Key::F13 => KeyToken::F13,
        egui::Key::F14 => KeyToken::F14,
        egui::Key::F15 => KeyToken::F15,
        egui::Key::F16 => KeyToken::F16,
        egui::Key::F17 => KeyToken::F17,
        egui::Key::F18 => KeyToken::F18,
        egui::Key::F19 => KeyToken::F19,
        egui::Key::F20 => KeyToken::F20,
        egui::Key::Space => KeyToken::Space,
        egui::Key::Enter => KeyToken::Enter,
        egui::Key::Tab => KeyToken::Tab,
        egui::Key::Insert => KeyToken::Insert,
        egui::Key::Delete => KeyToken::Delete,
        egui::Key::Home => KeyToken::Home,
        egui::Key::End => KeyToken::End,
        egui::Key::PageUp => KeyToken::PageUp,
        egui::Key::PageDown => KeyToken::PageDown,
        egui::Key::ArrowUp => KeyToken::Up,
        egui::Key::ArrowDown => KeyToken::Down,
        egui::Key::ArrowLeft => KeyToken::Left,
        egui::Key::ArrowRight => KeyToken::Right,
        egui::Key::Minus => KeyToken::Minus,
        egui::Key::Equals => KeyToken::Equal,
        egui::Key::OpenBracket => KeyToken::BracketLeft,
        egui::Key::CloseBracket => KeyToken::BracketRight,
        egui::Key::Comma => KeyToken::Comma,
        egui::Key::Period => KeyToken::Period,
        egui::Key::Slash => KeyToken::Slash,
        egui::Key::Semicolon => KeyToken::Semicolon,
        egui::Key::Quote => KeyToken::Quote,
        egui::Key::Backtick => KeyToken::Backquote,
        egui::Key::Backslash => KeyToken::Backslash,
        _ => return None,
    };

    let mut set = BTreeSet::new();
    if modifiers.ctrl {
        set.insert(KeyToken::Ctrl);
    }
    if modifiers.alt {
        set.insert(KeyToken::Alt);
    }
    if modifiers.shift {
        set.insert(KeyToken::Shift);
    }
    if modifiers.mac_cmd || (modifiers.command && !modifiers.ctrl) {
        set.insert(KeyToken::Super);
    }
    set.insert(token);
    Some(format_keys(&set))
}

// ---------- Windows passive Raw Input backend (never blocks normal typing) ----------

#[cfg(windows)]
mod platform {
    use super::*;
    use std::ffi::OsStr;
    use std::mem::size_of;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};
    use std::sync::atomic::{AtomicIsize, Ordering};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_MENU, VK_SHIFT};
    use windows_sys::Win32::UI::Input::{
        GetRawInputData, RegisterRawInputDevices, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE,
        RAWINPUTHEADER, RAWKEYBOARD, RIDEV_INPUTSINK, RID_INPUT, RIM_TYPEKEYBOARD,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
        PostMessageW, PostQuitMessage, RegisterClassExW, TranslateMessage, HWND_MESSAGE, MSG,
        RI_KEY_BREAK, RI_KEY_E0, WM_CLOSE, WM_DESTROY, WM_INPUT, WNDCLASSEXW,
    };

    struct RawInputContext {
        chord_engine: Arc<Mutex<ChordEngine>>,
        audio: AudioEngine,
        clip_lookup: Arc<RwLock<HashMap<u64, ClipPlaySpec>>>,
        record_tx: Sender<RecordEvent>,
        egui_ctx: egui::Context,
    }

    static GLOBAL_CTX: Mutex<Option<RawInputContext>> = Mutex::new(None);

    fn vkey_for_token(token: KeyToken) -> Option<i32> {
        let vk: u16 = match token {
            KeyToken::Ctrl => VK_CONTROL,
            KeyToken::Alt => VK_MENU,
            KeyToken::Shift => VK_SHIFT,
            KeyToken::Super => 0x5B,
            KeyToken::A => 0x41,
            KeyToken::B => 0x42,
            KeyToken::C => 0x43,
            KeyToken::D => 0x44,
            KeyToken::E => 0x45,
            KeyToken::F => 0x46,
            KeyToken::G => 0x47,
            KeyToken::H => 0x48,
            KeyToken::I => 0x49,
            KeyToken::J => 0x4A,
            KeyToken::K => 0x4B,
            KeyToken::L => 0x4C,
            KeyToken::M => 0x4D,
            KeyToken::N => 0x4E,
            KeyToken::O => 0x4F,
            KeyToken::P => 0x50,
            KeyToken::Q => 0x51,
            KeyToken::R => 0x52,
            KeyToken::S => 0x53,
            KeyToken::T => 0x54,
            KeyToken::U => 0x55,
            KeyToken::V => 0x56,
            KeyToken::W => 0x57,
            KeyToken::X => 0x58,
            KeyToken::Y => 0x59,
            KeyToken::Z => 0x5A,
            KeyToken::Digit0 => 0x30,
            KeyToken::Digit1 => 0x31,
            KeyToken::Digit2 => 0x32,
            KeyToken::Digit3 => 0x33,
            KeyToken::Digit4 => 0x34,
            KeyToken::Digit5 => 0x35,
            KeyToken::Digit6 => 0x36,
            KeyToken::Digit7 => 0x37,
            KeyToken::Digit8 => 0x38,
            KeyToken::Digit9 => 0x39,
            KeyToken::F1 => 0x70,
            KeyToken::F2 => 0x71,
            KeyToken::F3 => 0x72,
            KeyToken::F4 => 0x73,
            KeyToken::F5 => 0x74,
            KeyToken::F6 => 0x75,
            KeyToken::F7 => 0x76,
            KeyToken::F8 => 0x77,
            KeyToken::F9 => 0x78,
            KeyToken::F10 => 0x79,
            KeyToken::F11 => 0x7A,
            KeyToken::F12 => 0x7B,
            KeyToken::F13 => 0x7C,
            KeyToken::F14 => 0x7D,
            KeyToken::F15 => 0x7E,
            KeyToken::F16 => 0x7F,
            KeyToken::F17 => 0x80,
            KeyToken::F18 => 0x81,
            KeyToken::F19 => 0x82,
            KeyToken::F20 => 0x83,
            KeyToken::F21 => 0x84,
            KeyToken::F22 => 0x85,
            KeyToken::F23 => 0x86,
            KeyToken::F24 => 0x87,
            KeyToken::Numpad0 => 0x60,
            KeyToken::Numpad1 => 0x61,
            KeyToken::Numpad2 => 0x62,
            KeyToken::Numpad3 => 0x63,
            KeyToken::Numpad4 => 0x64,
            KeyToken::Numpad5 => 0x65,
            KeyToken::Numpad6 => 0x66,
            KeyToken::Numpad7 => 0x67,
            KeyToken::Numpad8 => 0x68,
            KeyToken::Numpad9 => 0x69,
            KeyToken::NumpadAdd => 0x6B,
            KeyToken::NumpadSub => 0x6D,
            KeyToken::NumpadMul => 0x6A,
            KeyToken::NumpadDiv => 0x6F,
            KeyToken::NumpadDec => 0x6E,
            KeyToken::Space => 0x20,
            KeyToken::Enter => 0x0D,
            KeyToken::Tab => 0x09,
            KeyToken::Insert => 0x2D,
            KeyToken::Delete => 0x2E,
            KeyToken::Home => 0x24,
            KeyToken::End => 0x23,
            KeyToken::PageUp => 0x21,
            KeyToken::PageDown => 0x22,
            KeyToken::Up => 0x26,
            KeyToken::Down => 0x28,
            KeyToken::Left => 0x25,
            KeyToken::Right => 0x27,
            KeyToken::Minus => 0xBD,
            KeyToken::Equal => 0xBB,
            KeyToken::BracketLeft => 0xDB,
            KeyToken::BracketRight => 0xDD,
            KeyToken::Comma => 0xBC,
            KeyToken::Period => 0xBE,
            KeyToken::Slash => 0xBF,
            KeyToken::Semicolon => 0xBA,
            KeyToken::Quote => 0xDE,
            KeyToken::Backquote => 0xC0,
            KeyToken::Backslash => 0xDC,
            KeyToken::Escape => 0x1B,
        };
        Some(vk as i32)
    }

    fn is_token_physically_held(token: KeyToken) -> bool {
        if token == KeyToken::Super {
            let l = unsafe { GetAsyncKeyState(0x5B) };
            let r = unsafe { GetAsyncKeyState(0x5C) };
            return (l & (0x8000u16 as i16)) != 0 || (r & (0x8000u16 as i16)) != 0;
        }
        let Some(vk) = vkey_for_token(token) else {
            return false;
        };
        let state = unsafe { GetAsyncKeyState(vk) };
        (state & (0x8000u16 as i16)) != 0
    }

    fn map_raw_keyboard(kb: &RAWKEYBOARD) -> Option<KeyToken> {
        let vk = kb.VKey;
        let is_e0 = (kb.Flags & RI_KEY_E0 as u16) != 0;
        // Ignore fake overrun/sentinel virtual key codes.
        if vk == 0xFF {
            return None;
        }

        // Disambiguate numpad vs navigation keys using RI_KEY_E0.
        let tok = match vk {
            0x10 | 0xA0 | 0xA1 => KeyToken::Shift,
            0x11 | 0xA2 | 0xA3 => KeyToken::Ctrl,
            0x12 | 0xA4 | 0xA5 => KeyToken::Alt,
            0x5B | 0x5C => KeyToken::Super,
            0x2D => {
                if is_e0 {
                    KeyToken::Insert
                } else {
                    KeyToken::Numpad0
                }
            }
            0x2E => {
                if is_e0 {
                    KeyToken::Delete
                } else {
                    KeyToken::NumpadDec
                }
            }
            0x24 => {
                if is_e0 {
                    KeyToken::Home
                } else {
                    KeyToken::Numpad7
                }
            }
            0x23 => {
                if is_e0 {
                    KeyToken::End
                } else {
                    KeyToken::Numpad1
                }
            }
            0x21 => {
                if is_e0 {
                    KeyToken::PageUp
                } else {
                    KeyToken::Numpad9
                }
            }
            0x22 => {
                if is_e0 {
                    KeyToken::PageDown
                } else {
                    KeyToken::Numpad3
                }
            }
            0x25 => {
                if is_e0 {
                    KeyToken::Left
                } else {
                    KeyToken::Numpad4
                }
            }
            0x27 => {
                if is_e0 {
                    KeyToken::Right
                } else {
                    KeyToken::Numpad6
                }
            }
            0x26 => {
                if is_e0 {
                    KeyToken::Up
                } else {
                    KeyToken::Numpad8
                }
            }
            0x28 => {
                if is_e0 {
                    KeyToken::Down
                } else {
                    KeyToken::Numpad2
                }
            }
            0x0C => KeyToken::Numpad5,
            0x60 => KeyToken::Numpad0,
            0x61 => KeyToken::Numpad1,
            0x62 => KeyToken::Numpad2,
            0x63 => KeyToken::Numpad3,
            0x64 => KeyToken::Numpad4,
            0x65 => KeyToken::Numpad5,
            0x66 => KeyToken::Numpad6,
            0x67 => KeyToken::Numpad7,
            0x68 => KeyToken::Numpad8,
            0x69 => KeyToken::Numpad9,
            0x6A => KeyToken::NumpadMul,
            0x6B => KeyToken::NumpadAdd,
            0x6D => KeyToken::NumpadSub,
            0x6E => KeyToken::NumpadDec,
            0x6F => KeyToken::NumpadDiv,
            0x41 => KeyToken::A,
            0x42 => KeyToken::B,
            0x43 => KeyToken::C,
            0x44 => KeyToken::D,
            0x45 => KeyToken::E,
            0x46 => KeyToken::F,
            0x47 => KeyToken::G,
            0x48 => KeyToken::H,
            0x49 => KeyToken::I,
            0x4A => KeyToken::J,
            0x4B => KeyToken::K,
            0x4C => KeyToken::L,
            0x4D => KeyToken::M,
            0x4E => KeyToken::N,
            0x4F => KeyToken::O,
            0x50 => KeyToken::P,
            0x51 => KeyToken::Q,
            0x52 => KeyToken::R,
            0x53 => KeyToken::S,
            0x54 => KeyToken::T,
            0x55 => KeyToken::U,
            0x56 => KeyToken::V,
            0x57 => KeyToken::W,
            0x58 => KeyToken::X,
            0x59 => KeyToken::Y,
            0x5A => KeyToken::Z,
            0x30 => KeyToken::Digit0,
            0x31 => KeyToken::Digit1,
            0x32 => KeyToken::Digit2,
            0x33 => KeyToken::Digit3,
            0x34 => KeyToken::Digit4,
            0x35 => KeyToken::Digit5,
            0x36 => KeyToken::Digit6,
            0x37 => KeyToken::Digit7,
            0x38 => KeyToken::Digit8,
            0x39 => KeyToken::Digit9,
            0x70 => KeyToken::F1,
            0x71 => KeyToken::F2,
            0x72 => KeyToken::F3,
            0x73 => KeyToken::F4,
            0x74 => KeyToken::F5,
            0x75 => KeyToken::F6,
            0x76 => KeyToken::F7,
            0x77 => KeyToken::F8,
            0x78 => KeyToken::F9,
            0x79 => KeyToken::F10,
            0x7A => KeyToken::F11,
            0x7B => KeyToken::F12,
            0x7C => KeyToken::F13,
            0x7D => KeyToken::F14,
            0x7E => KeyToken::F15,
            0x7F => KeyToken::F16,
            0x80 => KeyToken::F17,
            0x81 => KeyToken::F18,
            0x82 => KeyToken::F19,
            0x83 => KeyToken::F20,
            0x84 => KeyToken::F21,
            0x85 => KeyToken::F22,
            0x86 => KeyToken::F23,
            0x87 => KeyToken::F24,
            0x20 => KeyToken::Space,
            0x0D => KeyToken::Enter,
            0x09 => KeyToken::Tab,
            0x1B => KeyToken::Escape,
            0xBD => KeyToken::Minus,
            0xBB => KeyToken::Equal,
            0xDB => KeyToken::BracketLeft,
            0xDD => KeyToken::BracketRight,
            0xBC => KeyToken::Comma,
            0xBE => KeyToken::Period,
            0xBF => KeyToken::Slash,
            0xBA => KeyToken::Semicolon,
            0xDE => KeyToken::Quote,
            0xC0 => KeyToken::Backquote,
            0xDC => KeyToken::Backslash,
            _ => return None,
        };
        Some(tok)
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_INPUT => {
                let mut size: u32 = 0;
                let header_size = size_of::<RAWINPUTHEADER>() as u32;
                GetRawInputData(
                    lparam as HRAWINPUT,
                    RID_INPUT,
                    null_mut(),
                    &mut size,
                    header_size,
                );
                if size > 0 && size as usize <= size_of::<RAWINPUT>() + 64 {
                    let mut buf = [0u8; 128];
                    let read = GetRawInputData(
                        lparam as HRAWINPUT,
                        RID_INPUT,
                        buf.as_mut_ptr().cast(),
                        &mut size,
                        header_size,
                    );
                    if read != u32::MAX && read as usize >= header_size as usize {
                        let raw = &*(buf.as_ptr().cast::<RAWINPUT>());
                        if raw.header.dwType == RIM_TYPEKEYBOARD {
                            let kb = &raw.data.keyboard;
                            let is_up = (kb.Flags & RI_KEY_BREAK as u16) != 0;
                            if let Some(token) = map_raw_keyboard(kb) {
                                handle_key_event(token, is_up);
                            }
                        }
                    }
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_CLOSE => {
                DestroyWindow(hwnd);
                0
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    fn handle_key_event(token: KeyToken, is_up: bool) {
        let (event, action_ctx) = {
            let Ok(guard) = GLOBAL_CTX.lock() else {
                return;
            };
            let Some(ctx) = guard.as_ref() else {
                return;
            };
            let ev = if let Ok(mut engine) = ctx.chord_engine.lock() {
                if is_up {
                    engine.on_key_up(token)
                } else {
                    engine.on_key_down(token, is_token_physically_held)
                }
            } else {
                EngineEvent::None
            };
            let clone = match ev {
                EngineEvent::None => None,
                _ => Some((
                    ctx.audio.clone(),
                    Arc::clone(&ctx.clip_lookup),
                    ctx.record_tx.clone(),
                    ctx.egui_ctx.clone(),
                )),
            };
            (ev, clone)
        };

        let Some((audio, clip_lookup, record_tx, egui_ctx)) = action_ctx else {
            return;
        };

        match event {
            EngineEvent::Triggered(HotkeyAction::PlayClip(clip_id)) => {
                let spec = clip_lookup
                    .read()
                    .ok()
                    .and_then(|m| m.get(&clip_id).cloned());
                if let Some(spec) = spec {
                    audio.play_or_restart(clip_id, spec);
                    egui_ctx.request_repaint();
                }
            }
            EngineEvent::Triggered(HotkeyAction::PauseResumeAll) => {
                audio.toggle_pause_all();
                egui_ctx.request_repaint();
            }
            EngineEvent::Triggered(HotkeyAction::StopAll) => {
                audio.stop_all();
                egui_ctx.request_repaint();
            }
            EngineEvent::RecordPreview(s) => {
                let _ = record_tx.send(RecordEvent::Preview(s));
                egui_ctx.request_repaint();
            }
            EngineEvent::RecordCommitted(s) => {
                let _ = record_tx.send(RecordEvent::Committed(s));
                egui_ctx.request_repaint();
            }
            EngineEvent::RecordCancelled => {
                let _ = record_tx.send(RecordEvent::Cancelled);
                egui_ctx.request_repaint();
            }
            EngineEvent::None => {}
        }
    }

    pub struct HotkeyService {
        chord_engine: Arc<Mutex<ChordEngine>>,
        hwnd: Arc<AtomicIsize>,
    }

    impl HotkeyService {
        pub fn start(
            audio: AudioEngine,
            clip_lookup: Arc<RwLock<HashMap<u64, ClipPlaySpec>>>,
            record_tx: Sender<RecordEvent>,
            egui_ctx: egui::Context,
        ) -> (Self, Option<String>) {
            let chord_engine = Arc::new(Mutex::new(ChordEngine::new()));
            let hwnd_store = Arc::new(AtomicIsize::new(0));
            let hwnd_thread = Arc::clone(&hwnd_store);

            if let Ok(mut slot) = GLOBAL_CTX.lock() {
                *slot = Some(RawInputContext {
                    chord_engine: Arc::clone(&chord_engine),
                    audio,
                    clip_lookup,
                    record_tx,
                    egui_ctx,
                });
            }

            let _ = std::thread::Builder::new()
                .name("harmony-rawinput".into())
                .spawn(move || unsafe {
                    let class_name: Vec<u16> = OsStr::new("HarmonyRawInputWindow")
                        .encode_wide()
                        .chain(Some(0))
                        .collect();
                    let hinstance = GetModuleHandleW(null());
                    let wc = WNDCLASSEXW {
                        cbSize: size_of::<WNDCLASSEXW>() as u32,
                        style: 0,
                        lpfnWndProc: Some(wnd_proc),
                        cbClsExtra: 0,
                        cbWndExtra: 0,
                        hInstance: hinstance,
                        hIcon: null_mut(),
                        hCursor: null_mut(),
                        hbrBackground: null_mut(),
                        lpszMenuName: null(),
                        lpszClassName: class_name.as_ptr(),
                        hIconSm: null_mut(),
                    };
                    RegisterClassExW(&wc);

                    let hwnd = CreateWindowExW(
                        0,
                        class_name.as_ptr(),
                        class_name.as_ptr(),
                        0,
                        0,
                        0,
                        0,
                        0,
                        HWND_MESSAGE,
                        null_mut(),
                        hinstance,
                        null(),
                    );
                    if hwnd.is_null() {
                        return;
                    }
                    hwnd_thread.store(hwnd as isize, Ordering::Release);

                    // Passive Raw Input sink: observes keystrokes globally without blocking typing.
                    let rid = [RAWINPUTDEVICE {
                        usUsagePage: 0x01,
                        usUsage: 0x06,
                        dwFlags: RIDEV_INPUTSINK,
                        hwndTarget: hwnd,
                    }];
                    let _ = RegisterRawInputDevices(
                        rid.as_ptr(),
                        rid.len() as u32,
                        size_of::<RAWINPUTDEVICE>() as u32,
                    );

                    let mut msg: MSG = std::mem::zeroed();
                    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    hwnd_thread.store(0, Ordering::Release);
                });

            (
                Self {
                    chord_engine,
                    hwnd: hwnd_store,
                },
                None,
            )
        }

        pub fn sync_from_config(&self, config: &Config) -> Vec<String> {
            let bindings = collect_bindings(config);
            if let Ok(mut engine) = self.chord_engine.lock() {
                engine.set_bindings(bindings);
            }
            find_conflicts(config)
                .into_iter()
                .map(|(spec, _)| format!("Duplicate hotkey: {spec}"))
                .collect()
        }

        pub fn start_recording(&self) {
            if let Ok(mut engine) = self.chord_engine.lock() {
                engine.start_recording();
            }
        }

        pub fn cancel_recording(&self) {
            if let Ok(mut engine) = self.chord_engine.lock() {
                engine.cancel_recording();
            }
        }

        pub fn uses_raw_input(&self) -> bool {
            true
        }

        pub fn shutdown(&self) {
            let raw = self.hwnd.swap(0, Ordering::AcqRel);
            if raw != 0 {
                unsafe {
                    PostMessageW(raw as HWND, WM_CLOSE, 0, 0);
                }
            }
            if let Ok(mut slot) = GLOBAL_CTX.lock() {
                *slot = None;
            }
        }
    }

    impl Drop for HotkeyService {
        fn drop(&mut self) {
            self.shutdown();
        }
    }
}

// ---------- Non-Windows fallback (Linux / macOS CI) ----------

#[cfg(not(windows))]
mod platform {
    use super::*;
    use global_hotkey::hotkey::{Code, HotKey, Modifiers};
    use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
    use std::sync::atomic::{AtomicBool, Ordering};

    pub struct HotkeyService {
        manager: Option<GlobalHotKeyManager>,
        registered: Mutex<Vec<HotKey>>,
        id_map: Arc<RwLock<HashMap<u32, HotkeyAction>>>,
        shutdown: Arc<AtomicBool>,
    }

    fn key_to_code(tok: KeyToken) -> Option<Code> {
        match tok {
            KeyToken::A => Some(Code::KeyA),
            KeyToken::B => Some(Code::KeyB),
            KeyToken::C => Some(Code::KeyC),
            KeyToken::D => Some(Code::KeyD),
            KeyToken::E => Some(Code::KeyE),
            KeyToken::F => Some(Code::KeyF),
            KeyToken::G => Some(Code::KeyG),
            KeyToken::H => Some(Code::KeyH),
            KeyToken::I => Some(Code::KeyI),
            KeyToken::J => Some(Code::KeyJ),
            KeyToken::K => Some(Code::KeyK),
            KeyToken::L => Some(Code::KeyL),
            KeyToken::M => Some(Code::KeyM),
            KeyToken::N => Some(Code::KeyN),
            KeyToken::O => Some(Code::KeyO),
            KeyToken::P => Some(Code::KeyP),
            KeyToken::Q => Some(Code::KeyQ),
            KeyToken::R => Some(Code::KeyR),
            KeyToken::S => Some(Code::KeyS),
            KeyToken::T => Some(Code::KeyT),
            KeyToken::U => Some(Code::KeyU),
            KeyToken::V => Some(Code::KeyV),
            KeyToken::W => Some(Code::KeyW),
            KeyToken::X => Some(Code::KeyX),
            KeyToken::Y => Some(Code::KeyY),
            KeyToken::Z => Some(Code::KeyZ),
            KeyToken::Digit0 => Some(Code::Digit0),
            KeyToken::Digit1 => Some(Code::Digit1),
            KeyToken::Digit2 => Some(Code::Digit2),
            KeyToken::Digit3 => Some(Code::Digit3),
            KeyToken::Digit4 => Some(Code::Digit4),
            KeyToken::Digit5 => Some(Code::Digit5),
            KeyToken::Digit6 => Some(Code::Digit6),
            KeyToken::Digit7 => Some(Code::Digit7),
            KeyToken::Digit8 => Some(Code::Digit8),
            KeyToken::Digit9 => Some(Code::Digit9),
            KeyToken::F1 => Some(Code::F1),
            KeyToken::F2 => Some(Code::F2),
            KeyToken::F3 => Some(Code::F3),
            KeyToken::F4 => Some(Code::F4),
            KeyToken::F5 => Some(Code::F5),
            KeyToken::F6 => Some(Code::F6),
            KeyToken::F7 => Some(Code::F7),
            KeyToken::F8 => Some(Code::F8),
            KeyToken::F9 => Some(Code::F9),
            KeyToken::F10 => Some(Code::F10),
            KeyToken::F11 => Some(Code::F11),
            KeyToken::F12 => Some(Code::F12),
            KeyToken::Space => Some(Code::Space),
            KeyToken::Enter => Some(Code::Enter),
            _ => None,
        }
    }

    impl HotkeyService {
        pub fn start(
            audio: AudioEngine,
            clip_lookup: Arc<RwLock<HashMap<u64, ClipPlaySpec>>>,
            _record_tx: Sender<RecordEvent>,
            egui_ctx: egui::Context,
        ) -> (Self, Option<String>) {
            let id_map = Arc::new(RwLock::new(HashMap::new()));
            let shutdown = Arc::new(AtomicBool::new(false));
            let map_clone = Arc::clone(&id_map);
            let sd_clone = Arc::clone(&shutdown);
            let rx = GlobalHotKeyEvent::receiver().clone();

            let (manager, warn) = match GlobalHotKeyManager::new() {
                Ok(m) => (Some(m), None),
                Err(e) => (None, Some(format!("Global hotkeys unavailable: {e}"))),
            };

            std::thread::spawn(move || {
                while !sd_clone.load(Ordering::Relaxed) {
                    while let Ok(ev) = rx.try_recv() {
                        if ev.state != HotKeyState::Pressed {
                            continue;
                        }
                        let action = map_clone.read().ok().and_then(|m| m.get(&ev.id).copied());
                        match action {
                            Some(HotkeyAction::PlayClip(id)) => {
                                if let Some(spec) =
                                    clip_lookup.read().ok().and_then(|m| m.get(&id).cloned())
                                {
                                    audio.play_or_restart(id, spec);
                                }
                            }
                            Some(HotkeyAction::PauseResumeAll) => audio.toggle_pause_all(),
                            Some(HotkeyAction::StopAll) => audio.stop_all(),
                            None => {}
                        }
                        egui_ctx.request_repaint();
                    }
                    std::thread::sleep(std::time::Duration::from_millis(25));
                }
            });

            (
                Self {
                    manager,
                    registered: Mutex::new(Vec::new()),
                    id_map,
                    shutdown,
                },
                warn,
            )
        }

        pub fn sync_from_config(&self, config: &Config) -> Vec<String> {
            let mut warnings = Vec::new();
            let Some(mgr) = self.manager.as_ref() else {
                return warnings;
            };
            if let Ok(mut reg) = self.registered.lock() {
                if !reg.is_empty() {
                    let _ = mgr.unregister_all(&reg);
                    reg.clear();
                }
                if let Ok(mut map) = self.id_map.write() {
                    map.clear();
                    for (chord, action) in collect_bindings(config) {
                        let mut mods = Modifiers::empty();
                        let mut non_mod = None;
                        for &k in &chord.keys {
                            match k {
                                KeyToken::Ctrl => mods |= Modifiers::CONTROL,
                                KeyToken::Alt => mods |= Modifiers::ALT,
                                KeyToken::Shift => mods |= Modifiers::SHIFT,
                                KeyToken::Super => mods |= Modifiers::SUPER,
                                other => non_mod = key_to_code(other),
                            }
                        }
                        if let Some(code) = non_mod {
                            let hk = HotKey::new(
                                if mods.is_empty() { None } else { Some(mods) },
                                code,
                            );
                            if mgr.register(hk).is_ok() {
                                map.insert(hk.id(), action);
                                reg.push(hk);
                            } else {
                                warnings.push(format!("Could not register {}", chord.format_chord()));
                            }
                        }
                    }
                }
            }
            warnings
        }

        pub fn start_recording(&self) {}
        pub fn cancel_recording(&self) {}
        pub fn uses_raw_input(&self) -> bool {
            false
        }
        pub fn shutdown(&self) {
            self.shutdown.store(true, Ordering::Relaxed);
        }
    }
}

pub use platform::HotkeyService;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ClipEntry;

    #[test]
    fn test_parse_multi_key_chords_and_canonical_order() {
        assert_eq!(normalize_hotkey_spec("shift+control+1").unwrap(), "Ctrl+Shift+1");
        assert_eq!(normalize_hotkey_spec("w+q+alt").unwrap(), "Alt+Q+W");
        assert_eq!(normalize_hotkey_spec("num5").unwrap(), "Numpad5");
        assert_eq!(normalize_hotkey_spec("f13").unwrap(), "F13");
        assert!(parse_chord("").is_err());
        assert!(parse_chord("Escape").is_err());
        assert!(parse_chord("Ctrl+Alt+Shift+A+B").is_err());
    }

    #[test]
    fn test_chord_engine_rising_edge_and_longest_match_priority() {
        let mut engine = ChordEngine::new();
        engine.set_bindings(vec![
            (parse_chord("1").unwrap(), HotkeyAction::PlayClip(1)),
            (parse_chord("Ctrl+1").unwrap(), HotkeyAction::PlayClip(2)),
        ]);

        assert_eq!(
            engine.on_key_down(KeyToken::Ctrl, |_| true),
            EngineEvent::None
        );
        // With Ctrl held, pressing 1 must fire ONLY Ctrl+1 (longest match), not 1.
        assert_eq!(
            engine.on_key_down(KeyToken::Digit1, |_| true),
            EngineEvent::Triggered(HotkeyAction::PlayClip(2))
        );
        // Repeated key-down while held must be ignored.
        assert_eq!(
            engine.on_key_down(KeyToken::Digit1, |_| true),
            EngineEvent::None
        );
        engine.on_key_up(KeyToken::Digit1);
        engine.on_key_up(KeyToken::Ctrl);

        // Plain 1 triggers Clip 1.
        assert_eq!(
            engine.on_key_down(KeyToken::Digit1, |_| true),
            EngineEvent::Triggered(HotkeyAction::PlayClip(1))
        );
    }

    #[test]
    fn test_chord_engine_prunes_stuck_keys() {
        let mut engine = ChordEngine::new();
        engine.set_bindings(vec![
            (parse_chord("1").unwrap(), HotkeyAction::PlayClip(1)),
            (parse_chord("Ctrl+1").unwrap(), HotkeyAction::PlayClip(2)),
        ]);
        // Simulate Ctrl pressed earlier but physically released while unfocused (Alt+Tab).
        engine.on_key_down(KeyToken::Ctrl, |_| false);
        assert_eq!(
            engine.on_key_down(KeyToken::Digit1, |_| false),
            EngineEvent::Triggered(HotkeyAction::PlayClip(1))
        );
    }

    #[test]
    fn test_chord_engine_recording_preview_commit_and_escape_cancel() {
        let mut engine = ChordEngine::new();
        engine.start_recording();
        assert_eq!(
            engine.on_key_down(KeyToken::Ctrl, |_| true),
            EngineEvent::RecordPreview("Ctrl".into())
        );
        assert_eq!(
            engine.on_key_down(KeyToken::Shift, |_| true),
            EngineEvent::RecordPreview("Ctrl+Shift".into())
        );
        assert_eq!(
            engine.on_key_down(KeyToken::Digit3, |_| true),
            EngineEvent::RecordPreview("Ctrl+Shift+3".into())
        );
        assert_eq!(
            engine.on_key_up(KeyToken::Digit3),
            EngineEvent::RecordCommitted("Ctrl+Shift+3".into())
        );

        engine.start_recording();
        assert_eq!(
            engine.on_key_down(KeyToken::Escape, |_| true),
            EngineEvent::RecordCancelled
        );
    }

    #[test]
    fn test_detect_conflicts_across_multi_hotkeys() {
        let mut cfg = Config::default();
        cfg.hotkeys.stop_all_keys = vec!["ctrl+s".into(), "F9".into()];
        cfg.clips.push(ClipEntry {
            id: 1,
            name: "One".into(),
            hotkeys: vec!["Control+S".into(), "Alt+Q+W".into()],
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
}
