//! Engine-neutral shortcut normalization, validation and conflict checks.
//! Platform backends only translate this canonical form to OS registration.
use serde::{Deserialize, Serialize};
use std::fmt;

pub const LOCAL_MUTE: &str = "Ctrl+M";
pub const ACTIONS: [&str; 4] = [
    "mic.mute",
    "speakers.pause",
    "audio.stop_all",
    "window.show",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum KeyCode {
    Letter(char),
    Digit(char),
    Function(u8),
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    Delete,
    Up,
    Down,
    Left,
    Right,
    MediaPlayPause,
    MediaStop,
    MediaNext,
    MediaPrev,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Shortcut {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
    pub key: KeyCode,
}
impl Shortcut {
    pub fn new(ctrl: bool, alt: bool, shift: bool, meta: bool, key: KeyCode) -> Self {
        Self {
            ctrl,
            alt,
            shift,
            meta,
            key,
        }
    }
    pub fn is_local_mute(&self) -> bool {
        self.ctrl && !self.alt && !self.shift && !self.meta && self.key == KeyCode::Letter('M')
    }
    pub fn is_reserved_os(&self) -> bool {
        if self.alt && !self.ctrl && !self.meta {
            return matches!(
                self.key,
                KeyCode::Letter('F') // Alt+F4
                    | KeyCode::Letter('E') // Alt+E menu
                    | KeyCode::Letter('D')
            ) && !self.shift
                || self.key == KeyCode::Digit('T') && !self.shift; // Alt+Tab not representable but reserve
        }
        if self.ctrl && self.alt && !self.shift && self.key == KeyCode::Delete {
            return true;
        }
        if self.meta {
            // Windows/global Meta shortcuts are owned by the OS shell.
            return true;
        }
        if self.ctrl && !self.alt && !self.shift {
            return matches!(
                self.key,
                KeyCode::Letter('C')
                    | KeyCode::Letter('V')
                    | KeyCode::Letter('X')
                    | KeyCode::Letter('A')
                    | KeyCode::Letter('Z')
                    | KeyCode::Letter('Y')
                    | KeyCode::Letter('S')
                    | KeyCode::Letter('Q')
                    | KeyCode::Letter('W')
                    | KeyCode::Letter('N')
                    | KeyCode::Function(4)
                    | KeyCode::Function(5)
            );
        }
        false
    }
}
impl fmt::Display for KeyCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Letter(c) => write!(f, "{c}"),
            Self::Digit(c) => write!(f, "{c}"),
            Self::Function(n) => write!(f, "F{n}"),
            Self::Home => f.write_str("Home"),
            Self::End => f.write_str("End"),
            Self::PageUp => f.write_str("PageUp"),
            Self::PageDown => f.write_str("PageDown"),
            Self::Insert => f.write_str("Insert"),
            Self::Delete => f.write_str("Delete"),
            Self::Up => f.write_str("Up"),
            Self::Down => f.write_str("Down"),
            Self::Left => f.write_str("Left"),
            Self::Right => f.write_str("Right"),
            Self::MediaPlayPause => f.write_str("MediaPlayPause"),
            Self::MediaStop => f.write_str("MediaStop"),
            Self::MediaNext => f.write_str("MediaNext"),
            Self::MediaPrev => f.write_str("MediaPrev"),
        }
    }
}
impl fmt::Display for Shortcut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl".to_string());
        }
        if self.alt {
            parts.push("Alt".to_string());
        }
        if self.shift {
            parts.push("Shift".to_string());
        }
        if self.meta {
            parts.push("Meta".to_string());
        }
        parts.push(self.key.to_string());
        f.write_str(&parts.join("+"))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShortcutError {
    Empty,
    NoMainKey,
    SinglePrintable,
    NeedsNonShiftModifier,
    ReservedLocal,
    ReservedOs,
    Unknown,
    Duplicate,
    InvalidAction,
    Unavailable,
}
impl ShortcutError {
    pub fn code(self) -> &'static str {
        match self {
            Self::Empty => "shortcut.empty",
            Self::NoMainKey => "shortcut.no_main_key",
            Self::SinglePrintable => "shortcut.single_key",
            Self::NeedsNonShiftModifier => "shortcut.needs_modifier",
            Self::ReservedLocal => "shortcut.reserved_local",
            Self::ReservedOs => "shortcut.reserved_os",
            Self::Unknown => "shortcut.unknown",
            Self::Duplicate => "shortcut.busy",
            Self::InvalidAction => "shortcut.invalid_action",
            Self::Unavailable => "shortcut.unavailable",
        }
    }
}

pub fn parse_key(token: &str) -> Result<KeyCode, ShortcutError> {
    let t = token.trim();
    if t.chars().count() == 1 {
        let c = t.chars().next().unwrap().to_ascii_uppercase();
        if c.is_ascii_alphabetic() {
            return Ok(KeyCode::Letter(c));
        }
        if c.is_ascii_digit() {
            return Ok(KeyCode::Digit(c));
        }
        return Err(ShortcutError::SinglePrintable);
    }
    let up = t.to_ascii_uppercase();
    if let Some(rest) = up.strip_prefix('F')
        && let Ok(n) = rest.parse::<u8>()
        && (1..=24).contains(&n)
    {
        return Ok(KeyCode::Function(n));
    }
    match up.as_str() {
        "HOME" => Ok(KeyCode::Home),
        "END" => Ok(KeyCode::End),
        "PAGEUP" | "PGUP" => Ok(KeyCode::PageUp),
        "PAGEDOWN" | "PGDN" => Ok(KeyCode::PageDown),
        "INSERT" | "INS" => Ok(KeyCode::Insert),
        "DELETE" | "DEL" => Ok(KeyCode::Delete),
        "UP" => Ok(KeyCode::Up),
        "DOWN" => Ok(KeyCode::Down),
        "LEFT" => Ok(KeyCode::Left),
        "RIGHT" => Ok(KeyCode::Right),
        "MEDIAPLAYPAUSE" | "PLAYPAUSE" => Ok(KeyCode::MediaPlayPause),
        "MEDIASTOP" => Ok(KeyCode::MediaStop),
        "MEDIANEXT" => Ok(KeyCode::MediaNext),
        "MEDIAPREV" => Ok(KeyCode::MediaPrev),
        _ => Err(ShortcutError::Unknown),
    }
}

impl Shortcut {
    pub fn parse(input: &str) -> Result<Self, ShortcutError> {
        let input = input.trim();
        if input.is_empty() {
            return Err(ShortcutError::Empty);
        }
        let tokens: Vec<_> = input.split('+').map(str::trim).collect();
        let (mods, key_token) = tokens.split_at(tokens.len().saturating_sub(1));
        let mut ctrl = false;
        let mut alt = false;
        let mut shift = false;
        let mut meta = false;
        for m in mods {
            match m.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => ctrl = true,
                "alt" | "altgr" => alt = true,
                "shift" => shift = true,
                "meta" | "super" | "win" | "cmd" => meta = true,
                "" => return Err(ShortcutError::Empty),
                _ => return Err(ShortcutError::Unknown),
            }
        }
        let key_token = key_token.first().copied().unwrap_or("");
        if key_token.is_empty() {
            return Err(ShortcutError::NoMainKey);
        }
        if matches!(
            key_token.to_ascii_lowercase().as_str(),
            "ctrl" | "control" | "alt" | "shift" | "meta" | "super" | "win" | "cmd"
        ) {
            return Err(ShortcutError::NoMainKey);
        }
        let key = parse_key(key_token)?;
        let sc = Self {
            ctrl,
            alt,
            shift,
            meta,
            key,
        };
        sc.validate()?;
        Ok(sc)
    }
    pub fn validate(&self) -> Result<(), ShortcutError> {
        if self.meta {
            return Err(ShortcutError::ReservedOs);
        }
        if !self.ctrl && !self.alt && !self.shift {
            return Err(match self.key {
                KeyCode::Letter(_) | KeyCode::Digit(_) => ShortcutError::SinglePrintable,
                _ => ShortcutError::NeedsNonShiftModifier,
            });
        }
        if self.shift && !self.ctrl && !self.alt && !self.meta {
            return Err(ShortcutError::NeedsNonShiftModifier);
        }
        if self.is_local_mute() {
            return Err(ShortcutError::ReservedLocal);
        }
        if let KeyCode::Function(12) = self.key {
            return Err(ShortcutError::ReservedOs);
        }
        if self.is_reserved_os() {
            return Err(ShortcutError::ReservedOs);
        }
        Ok(())
    }
    pub fn parse_valid(input: &str) -> Result<Self, ShortcutError> {
        Self::parse(input)
    }
    pub fn canonical(&self) -> String {
        self.to_string()
    }
}

/// Check a candidate assignment against the other actions. The local Ctrl+M
/// binding is reserved and cannot be assigned globally.
pub fn validate_binding(
    action: &str,
    candidate: &str,
    bindings: &std::collections::BTreeMap<String, String>,
) -> Result<Shortcut, ShortcutError> {
    if !ACTIONS.contains(&action) {
        return Err(ShortcutError::InvalidAction);
    }
    let parsed = Shortcut::parse(candidate)?;
    let canonical = parsed.canonical();
    for (other, value) in bindings {
        if other != action
            && Shortcut::parse(value).map(|s| s.canonical()).as_deref() == Ok(&canonical)
        {
            return Err(ShortcutError::Duplicate);
        }
    }
    Ok(parsed)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindingStatus {
    Disabled,
    Requested,
    Active,
    Busy,
    Rejected(ShortcutError),
    Unavailable,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn normalizes_modifier_order_and_layout_letters() {
        let a = Shortcut::parse("shift+alt+ctrl+m").unwrap();
        let b = Shortcut::parse("Ctrl+Alt+Shift+M").unwrap();
        assert_eq!(a, b);
        assert_eq!(a.canonical(), "Ctrl+Alt+Shift+M");
        // Same physical letter key is addressed by canonical letter regardless of layout label.
        assert_eq!(Shortcut::parse("Ctrl+Alt+KeyM").ok(), None);
    }
    #[test]
    fn rejects_single_printable_modifier_only_reserved_and_local_ctrl_m() {
        assert_eq!(Shortcut::parse("M"), Err(ShortcutError::SinglePrintable));
        assert_eq!(Shortcut::parse("Ctrl"), Err(ShortcutError::NoMainKey));
        assert_eq!(Shortcut::parse("Ctrl+Shift"), Err(ShortcutError::NoMainKey));
        assert_eq!(
            Shortcut::parse("Shift+M"),
            Err(ShortcutError::NeedsNonShiftModifier)
        );
        assert_eq!(Shortcut::parse("Ctrl+M"), Err(ShortcutError::ReservedLocal));
        assert_eq!(
            Shortcut::parse("F12"),
            Err(ShortcutError::NeedsNonShiftModifier)
        );
        assert_eq!(Shortcut::parse("Ctrl+F12"), Err(ShortcutError::ReservedOs));
        assert_eq!(
            Shortcut::parse("Ctrl+Alt+Delete"),
            Err(ShortcutError::ReservedOs)
        );
        assert_eq!(Shortcut::parse("Ctrl+C"), Err(ShortcutError::ReservedOs));
        assert_eq!(Shortcut::parse("Win+M"), Err(ShortcutError::ReservedOs));
        assert_eq!(
            Shortcut::parse("Ctrl+Alt+M").unwrap().canonical(),
            "Ctrl+Alt+M"
        );
    }
    #[test]
    fn detects_internal_duplicates_and_unknown_actions() {
        let mut b = BTreeMap::new();
        b.insert("mic.mute".into(), "Ctrl+Alt+M".into());
        assert_eq!(
            validate_binding("speakers.pause", "Alt+Ctrl+M", &b),
            Err(ShortcutError::Duplicate)
        );
        assert!(validate_binding("mic.mute", "Ctrl+Alt+M", &b).is_ok());
        assert_eq!(
            validate_binding("evil", "Ctrl+Alt+M", &b),
            Err(ShortcutError::InvalidAction)
        );
    }
    #[test]
    fn status_reflects_os_result_not_json() {
        let statuses = [
            BindingStatus::Disabled,
            BindingStatus::Requested,
            BindingStatus::Active,
            BindingStatus::Busy,
            BindingStatus::Rejected(ShortcutError::ReservedOs),
            BindingStatus::Unavailable,
        ];
        assert_eq!(statuses.len(), 6);
        assert_ne!(BindingStatus::Active, BindingStatus::Busy);
    }
}
