use std::process::Command;

use crate::permissions::check_permissions;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionSpec {
    System,
    Shortcut { keycode: u16, modifiers: Modifiers },
    OpenApp(String),
}

impl ActionSpec {
    /// Returns true if this action requires macOS Accessibility (`CGEventPost`).
    pub fn requires_accessibility(&self) -> bool {
        matches!(self, ActionSpec::Shortcut { .. })
    }

    /// Returns true if the mouse button must be diverted in HID++ to execute this action.
    pub fn requires_divert(&self) -> bool {
        !matches!(self, ActionSpec::System)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub cmd: bool,
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}

pub const PRESET_ACTIONS: &[(&str, &str)] = &[
    ("cmd+[", "Back (⌘[)"),
    ("cmd+]", "Forward (⌘])"),
    ("mission-control", "Mission Control"),
    ("app-expose", "App Exposé"),
    ("cmd+shift+4", "Screenshot (⇧⌘4)"),
    ("desktop-left", "Desktop Left (⌃←)"),
    ("desktop-right", "Desktop Right (⌃→)"),
    ("spotlight", "Spotlight (⌘Space)"),
    ("cmd+c", "Copy (⌘C)"),
    ("cmd+v", "Paste (⌘V)"),
    ("cmd+w", "Close Tab (⌘W)"),
    ("system", "System Default"),
];

pub fn display_action_label(action: &str) -> String {
    match action.trim().to_ascii_lowercase().as_str() {
        "" | "system" | "none" => "System Default".to_string(),
        "mission-control" => "Mission Control".to_string(),
        "app-expose" => "App Exposé".to_string(),
        "show-desktop" => "Show Desktop".to_string(),
        "desktop-left" => "Desktop Left".to_string(),
        "desktop-right" => "Desktop Right".to_string(),
        "spotlight" => "Spotlight".to_string(),
        "screenshot" => "Screenshot".to_string(),
        other => other.to_string(),
    }
}

/// Format an action into individual keycap tokens for GUI rendering (if it is a keyboard combo).
pub fn action_keycaps(action: &str) -> Option<Vec<String>> {
    let norm = action.trim().to_ascii_lowercase();
    let canonical = match norm.as_str() {
        "" | "system" | "none" | "mission-control" | "app-expose" | "show-desktop" => return None,
        "desktop-left" => "ctrl+left",
        "desktop-right" => "ctrl+right",
        "spotlight" => "cmd+space",
        "screenshot" => "cmd+shift+4",
        other if other.starts_with("open:") => return None,
        other => other,
    };

    let mut caps = Vec::new();
    for part in canonical.split('+').map(str::trim).filter(|s| !s.is_empty()) {
        let cap = match part {
            "ctrl" | "control" => "⌃".to_string(),
            "alt" | "opt" | "option" => "⌥".to_string(),
            "shift" => "⇧".to_string(),
            "cmd" | "command" | "meta" | "super" => "⌘".to_string(),
            "left" => "←".to_string(),
            "right" => "→".to_string(),
            "up" => "↑".to_string(),
            "down" => "↓".to_string(),
            "space" => "Space".to_string(),
            "tab" => "⇥".to_string(),
            "enter" | "return" => "↩".to_string(),
            "esc" | "escape" => "⎋".to_string(),
            "backspace" | "delete" => "⌫".to_string(),
            k => k.to_ascii_uppercase(),
        };
        caps.push(cap);
    }
    if caps.is_empty() { None } else { Some(caps) }
}

pub fn parse_action(raw: &str) -> Result<ActionSpec, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("system")
        || trimmed.eq_ignore_ascii_case("none")
    {
        return Ok(ActionSpec::System);
    }
    if let Some(app) = trimmed.strip_prefix("open:") {
        let app = app.trim();
        if app.is_empty() {
            return Err("open: action requires an app name".to_string());
        }
        return Ok(ActionSpec::OpenApp(app.to_string()));
    }

    let lower = trimmed.to_ascii_lowercase();
    let expanded = match lower.as_str() {
        "mission-control" => "ctrl+up",
        "app-expose" => "ctrl+down",
        "desktop-left" => "ctrl+left",
        "desktop-right" => "ctrl+right",
        "show-desktop" => "f11",
        "spotlight" => "cmd+space",
        "screenshot" => "cmd+shift+4",
        other => other,
    };

    let mut modifiers = Modifiers::default();
    let mut key_token: Option<&str> = None;

    for part in expanded.split('+').map(str::trim).filter(|s| !s.is_empty()) {
        match part {
            "cmd" | "command" | "meta" | "super" => modifiers.cmd = true,
            "shift" => modifiers.shift = true,
            "alt" | "opt" | "option" => modifiers.alt = true,
            "ctrl" | "control" => modifiers.ctrl = true,
            tok => {
                if key_token.is_some() {
                    return Err(format!("multiple key tokens in shortcut '{raw}'"));
                }
                key_token = Some(tok);
            }
        }
    }

    let tok = key_token.ok_or_else(|| format!("missing key in shortcut '{raw}'"))?;
    let keycode =
        macos_keycode(tok).ok_or_else(|| format!("unsupported key '{tok}' in '{raw}'"))?;

    Ok(ActionSpec::Shortcut { keycode, modifiers })
}

/// Carbon / macOS virtual keycodes (ANSI US layout).
pub fn macos_keycode(key: &str) -> Option<u16> {
    match key {
        "a" => Some(0x00),
        "s" => Some(0x01),
        "d" => Some(0x02),
        "f" => Some(0x03),
        "h" => Some(0x04),
        "g" => Some(0x05),
        "z" => Some(0x06),
        "x" => Some(0x07),
        "c" => Some(0x08),
        "v" => Some(0x09),
        "b" => Some(0x0B),
        "q" => Some(0x0C),
        "w" => Some(0x0D),
        "e" => Some(0x0E),
        "r" => Some(0x0F),
        "y" => Some(0x10),
        "t" => Some(0x11),
        "1" => Some(0x12),
        "2" => Some(0x13),
        "3" => Some(0x14),
        "4" => Some(0x15),
        "6" => Some(0x16),
        "5" => Some(0x17),
        "=" => Some(0x18),
        "9" => Some(0x19),
        "7" => Some(0x1A),
        "-" => Some(0x1B),
        "8" => Some(0x1C),
        "0" => Some(0x1D),
        "]" => Some(0x1E),
        "o" => Some(0x1F),
        "u" => Some(0x20),
        "[" => Some(0x21),
        "i" => Some(0x22),
        "p" => Some(0x23),
        "enter" | "return" => Some(0x24),
        "l" => Some(0x25),
        "j" => Some(0x26),
        "'" => Some(0x27),
        "k" => Some(0x28),
        ";" => Some(0x29),
        "\\" => Some(0x2A),
        "," => Some(0x2B),
        "/" => Some(0x2C),
        "n" => Some(0x2D),
        "m" => Some(0x2E),
        "." => Some(0x2F),
        "tab" => Some(0x30),
        "space" => Some(0x31),
        "`" => Some(0x32),
        "backspace" | "delete" => Some(0x33),
        "esc" | "escape" => Some(0x35),
        "f1" => Some(0x7A),
        "f2" => Some(0x78),
        "f3" => Some(0x63),
        "f4" => Some(0x76),
        "f5" => Some(0x60),
        "f6" => Some(0x61),
        "f7" => Some(0x62),
        "f8" => Some(0x64),
        "f9" => Some(0x65),
        "f10" => Some(0x6D),
        "f11" => Some(0x67),
        "f12" => Some(0x6F),
        "left" => Some(0x7B),
        "right" => Some(0x7C),
        "down" => Some(0x7D),
        "up" => Some(0x7E),
        _ => None,
    }
}

/// True when this build can post synthetic keyboard shortcuts (macOS `CGEventPost` only).
/// On other platforms shortcut-bound buttons are never diverted, so they keep their native behavior.
pub const SHORTCUTS_SUPPORTED: bool = cfg!(target_os = "macos");

/// Execute an action string (macOS `CGEventPost`, or the platform app launcher for `open:`).
/// Collects the launcher's exit status so errors are reported and no zombies accumulate.
pub fn execute_action(action: &str) -> Result<(), String> {
    match parse_action(action)? {
        ActionSpec::System => Ok(()),
        ActionSpec::OpenApp(app) => open_app(&app),
        ActionSpec::Shortcut { keycode, modifiers } => {
            if !SHORTCUTS_SUPPORTED {
                return Err("keyboard shortcut actions are only supported on macOS".to_string());
            }
            if !check_permissions().accessibility {
                return Err("Accessibility permission not granted (cannot post shortcut)".to_string());
            }
            post_key_combo(keycode, modifiers)
        }
    }
}

/// Build the platform launcher command for an `open:<app>` action.
/// macOS: `open -a <app>`; Linux/BSD: `xdg-open <app>`; Windows: `cmd /C start "" <app>`.
pub fn open_app_command(app: &str) -> Command {
    #[cfg(target_os = "macos")]
    {
        let mut cmd = Command::new("open");
        cmd.args(["-a", app]);
        cmd
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut cmd = Command::new("cmd");
        cmd.args(["/C", "start", "", app]);
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let mut cmd = Command::new("xdg-open");
        cmd.arg(app);
        cmd
    }
}

fn open_app(app: &str) -> Result<(), String> {
    let output = open_app_command(app)
        .output()
        .map_err(|e| format!("open app '{app}': {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let detail = if stderr.is_empty() {
            format!("exit status {}", output.status)
        } else {
            stderr
        };
        return Err(format!("open app '{app}' failed: {detail}"));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn post_key_combo(keycode: u16, modifiers: Modifiers) -> Result<(), String> {
    use core_graphics::event::{CGEvent, CGEventFlags, CGEventTapLocation};
    use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};

    let mut flags = CGEventFlags::CGEventFlagNull;
    if modifiers.cmd {
        flags |= CGEventFlags::CGEventFlagCommand;
    }
    if modifiers.shift {
        flags |= CGEventFlags::CGEventFlagShift;
    }
    if modifiers.alt {
        flags |= CGEventFlags::CGEventFlagAlternate;
    }
    if modifiers.ctrl {
        flags |= CGEventFlags::CGEventFlagControl;
    }

    let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState)
        .map_err(|_| "failed to create CGEventSource".to_string())?;
    let down = CGEvent::new_keyboard_event(source.clone(), keycode, true)
        .map_err(|_| "failed to create keydown CGEvent".to_string())?;
    down.set_flags(flags);
    down.post(CGEventTapLocation::HID);

    let up = CGEvent::new_keyboard_event(source, keycode, false)
        .map_err(|_| "failed to create keyup CGEvent".to_string())?;
    up.set_flags(flags);
    up.post(CGEventTapLocation::HID);
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn post_key_combo(_keycode: u16, _modifiers: Modifiers) -> Result<(), String> {
    Err("keyboard shortcut actions are only supported on macOS".to_string())
}
