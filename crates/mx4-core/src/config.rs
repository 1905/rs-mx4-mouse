use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

pub const LAUNCH_AGENT_LABEL: &str = "io.github.1905.rsmx4";
const CONFIG_DIR_NAME: &str = "rs-mx4";
const CONFIG_FILE_NAME: &str = "config.toml";
static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ButtonConfig {
    #[serde(default = "default_back")]
    pub back: String,
    #[serde(default = "default_forward")]
    pub forward: String,
    #[serde(default = "default_gesture")]
    pub gesture: String,
    #[serde(default = "default_haptic")]
    pub haptic: String,
    #[serde(default = "default_system")]
    pub smart_shift: String,
    #[serde(default = "default_system")]
    pub middle: String,
}

fn default_back() -> String {
    "cmd+[".to_string()
}
fn default_forward() -> String {
    "cmd+]".to_string()
}
fn default_gesture() -> String {
    "mission-control".to_string()
}
fn default_haptic() -> String {
    "cmd+shift+4".to_string()
}
fn default_system() -> String {
    "system".to_string()
}

impl Default for ButtonConfig {
    fn default() -> Self {
        Self {
            back: default_back(),
            forward: default_forward(),
            gesture: default_gesture(),
            haptic: default_haptic(),
            smart_shift: default_system(),
            middle: default_system(),
        }
    }
}

impl ButtonConfig {
    pub fn get(&self, key: &str) -> Option<&str> {
        match key {
            "back" => Some(&self.back),
            "forward" => Some(&self.forward),
            "gesture" => Some(&self.gesture),
            "haptic" => Some(&self.haptic),
            "smart-shift" | "smart_shift" => Some(&self.smart_shift),
            "middle" => Some(&self.middle),
            _ => None,
        }
    }

    pub fn set(&mut self, key: &str, action: String) -> Result<(), String> {
        let normalized = action.trim().to_string();
        match key {
            "back" => self.back = normalized,
            "forward" => self.forward = normalized,
            "gesture" => self.gesture = normalized,
            "haptic" => self.haptic = normalized,
            "smart-shift" | "smart_shift" => self.smart_shift = normalized,
            "middle" => self.middle = normalized,
            other => {
                return Err(format!(
                    "unknown button '{other}' (expected: back, forward, gesture, haptic, smart-shift, middle)"
                ));
            }
        }
        Ok(())
    }

    pub fn entries(&self) -> [(&'static str, &str); 6] {
        [
            ("back", self.back.as_str()),
            ("forward", self.forward.as_str()),
            ("gesture", self.gesture.as_str()),
            ("haptic", self.haptic.as_str()),
            ("smart-shift", self.smart_shift.as_str()),
            ("middle", self.middle.as_str()),
        ]
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum WheelMode {
    #[default]
    Ratchet,
    FreeSpin,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Mx4Config {
    #[serde(default)]
    pub autostart: bool,
    #[serde(default = "default_dpi")]
    pub dpi: u16,
    #[serde(default = "default_haptic_level")]
    pub haptic_level: u8,
    #[serde(default)]
    pub wheel_mode: WheelMode,
    #[serde(default)]
    pub buttons: ButtonConfig,
}

fn default_dpi() -> u16 {
    1600
}
fn default_haptic_level() -> u8 {
    50
}

impl Default for Mx4Config {
    fn default() -> Self {
        Self {
            autostart: false,
            dpi: default_dpi(),
            haptic_level: default_haptic_level(),
            wheel_mode: WheelMode::Ratchet,
            buttons: ButtonConfig::default(),
        }
    }
}

impl Mx4Config {
    /// Default config location:
    /// - Linux / macOS: `$XDG_CONFIG_HOME/rs-mx4/config.toml`, else `$HOME/.config/rs-mx4/config.toml`
    /// - Windows: `%APPDATA%\rs-mx4\config.toml`, else `%USERPROFILE%\AppData\Roaming\rs-mx4\config.toml`
    pub fn default_path() -> PathBuf {
        #[cfg(windows)]
        let base = config_base_windows(
            std::env::var_os("APPDATA"),
            std::env::var_os("USERPROFILE"),
        );
        #[cfg(not(windows))]
        let base = config_base_unix(
            std::env::var_os("XDG_CONFIG_HOME"),
            std::env::var_os("HOME"),
        );
        base.join(CONFIG_DIR_NAME).join(CONFIG_FILE_NAME)
    }

    /// Load config from `path`. Returns defaults ONLY when the file does not exist.
    /// Read errors and malformed TOML are propagated so invalid configs are never silently overwritten.
    pub fn load(path: &Path) -> Result<Self, String> {
        match fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text)
                .map_err(|e| format!("invalid config TOML at {}: {e}", path.display())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("read config {}: {e}", path.display())),
        }
    }

    /// Atomically persist config to `path` (write temp sibling + rename).
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let text = toml::to_string_pretty(self).map_err(|e| format!("encode config: {e}"))?;
        atomic_write_file(path, text.as_bytes()).map_err(|e| format!("write config: {e}"))
    }

    /// Create `path` with current config ONLY if it does not already exist (never clobbers existing file).
    pub fn ensure_exists(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create config dir: {e}"))?;
        }
        let text = toml::to_string_pretty(self).map_err(|e| format!("encode config: {e}"))?;
        match OpenOptions::new().write(true).create_new(true).open(path) {
            Ok(mut file) => file
                .write_all(text.as_bytes())
                .map_err(|e| format!("write config: {e}")),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
            Err(e) => Err(format!("create config {}: {e}", path.display())),
        }
    }

    /// Hold an exclusive lock on a sibling lockfile, reload the latest on-disk config,
    /// apply `mutate`, and atomically write the updated config back.
    pub fn update<F>(path: &Path, mutate: F) -> Result<Self, String>
    where
        F: FnOnce(&mut Self) -> Result<(), String>,
    {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create config dir: {e}"))?;
        }
        let _guard = ConfigFileLock::acquire(path)?;
        let mut cfg = Self::load(path)?;
        mutate(&mut cfg)?;
        cfg.save(path)?;
        Ok(cfg)
    }
}

/// XDG base dir: an absolute `$XDG_CONFIG_HOME`, else `$HOME/.config`, else `./.config`.
fn config_base_unix(xdg_config_home: Option<OsString>, home: Option<OsString>) -> PathBuf {
    if let Some(xdg) = xdg_config_home.map(PathBuf::from)
        && xdg.is_absolute()
    {
        return xdg;
    }
    home.filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".config")
}

/// Roaming app data: `%APPDATA%`, else `%USERPROFILE%\AppData\Roaming`, else `.`.
#[cfg(any(windows, test))]
fn config_base_windows(appdata: Option<OsString>, userprofile: Option<OsString>) -> PathBuf {
    if let Some(appdata) = appdata.filter(|a| !a.is_empty()) {
        return PathBuf::from(appdata);
    }
    match userprofile.filter(|u| !u.is_empty()) {
        Some(profile) => PathBuf::from(profile).join("AppData").join("Roaming"),
        None => PathBuf::from("."),
    }
}

/// Config path a macOS LaunchAgent resolves: launchd sets `HOME` but not `XDG_CONFIG_HOME`.
fn launchd_default_config_path() -> PathBuf {
    config_base_unix(None, std::env::var_os("HOME"))
        .join(CONFIG_DIR_NAME)
        .join(CONFIG_FILE_NAME)
}

/// Rename `from` over `to`, replacing an existing `to`.
/// Unix `rename(2)` is atomic. On Windows `std::fs::rename` also replaces an existing file
/// (`MoveFileExW(MOVEFILE_REPLACE_EXISTING)` / POSIX rename semantics), but it fails with
/// "access denied" while another process (antivirus, indexer, editor) briefly holds `to`
/// open without delete sharing, so retry for a short time.
fn replace_file(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        let mut attempt = 0;
        loop {
            match fs::rename(from, to) {
                Err(e) if e.kind() == io::ErrorKind::PermissionDenied && attempt < 20 => {
                    attempt += 1;
                    std::thread::sleep(std::time::Duration::from_millis(25));
                }
                res => return res,
            }
        }
    }
    #[cfg(not(windows))]
    {
        fs::rename(from, to)
    }
}

fn atomic_write_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create dir {}: {e}", parent.display()))?;
    }
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let fname = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("config.toml");
    let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_path = parent.join(format!(".{fname}.tmp.{}.{seq}", std::process::id()));

    let write_res = (|| -> io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(e.to_string());
    }

    if let Err(e) = replace_file(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(e.to_string());
    }
    Ok(())
}

/// Exclusive advisory lock on a sibling `.config.toml.lock` file
/// (`flock` on Unix, `LockFileEx` on Windows, via `std::fs::File::lock`).
struct ConfigFileLock {
    _file: fs::File,
}

impl ConfigFileLock {
    fn acquire(config_path: &Path) -> Result<Self, String> {
        let lock_name = format!(
            ".{}.lock",
            config_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("config.toml")
        );
        let lock_path = config_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(lock_name);
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)
            .map_err(|e| format!("open config lock {}: {e}", lock_path.display()))?;

        file.lock()
            .map_err(|e| format!("lock config {}: {e}", lock_path.display()))?;
        Ok(Self { _file: file })
    }
}

pub fn launch_agent_path() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join("Library")
        .join("LaunchAgents")
        .join(format!("{LAUNCH_AGENT_LABEL}.plist"))
}

pub fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

/// Build an XML-escaped macOS LaunchAgent plist for `exe` and optional custom `config_path`.
pub fn build_launch_agent_plist(exe: &Path, config_path: Option<&Path>) -> String {
    let exe_str = exe.to_string_lossy();
    let mut args = vec![exe_str.into_owned()];
    if !args[0].contains(".app/Contents/MacOS/") {
        args.push("gui".to_string());
    }
    if let Some(cfg) = config_path
        && cfg != launchd_default_config_path()
    {
        args.push("--config".to_string());
        args.push(cfg.to_string_lossy().into_owned());
    }

    let args_xml = args
        .iter()
        .map(|a| format!("        <string>{}</string>", xml_escape(a)))
        .collect::<Vec<_>>()
        .join("\n");

    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{label}</string>
    <key>ProgramArguments</key>
    <array>
{args_xml}
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <false/>
</dict>
</plist>
"#,
        label = xml_escape(LAUNCH_AGENT_LABEL),
    )
}

/// Install or remove a macOS user LaunchAgent pointing at the current `rs-mx4` executable.
/// On other platforms enabling autostart returns an error; disabling is a no-op.
#[cfg(not(target_os = "macos"))]
pub fn sync_launch_agent(enabled: bool, _config_path: Option<&Path>) -> Result<(), String> {
    if enabled {
        Err("launch at login (LaunchAgent) is only supported on macOS".to_string())
    } else {
        Ok(())
    }
}

/// Install or remove a macOS user LaunchAgent pointing at the current `rs-mx4` executable.
#[cfg(target_os = "macos")]
pub fn sync_launch_agent(enabled: bool, config_path: Option<&Path>) -> Result<(), String> {
    let plist_path = launch_agent_path();
    if !enabled {
        if plist_path.exists() {
            fs::remove_file(&plist_path).map_err(|e| format!("remove launch agent: {e}"))?;
        }
        return Ok(());
    }

    let exe = std::env::current_exe().map_err(|e| format!("resolve current exe: {e}"))?;
    let plist = build_launch_agent_plist(&exe, config_path);
    atomic_write_file(&plist_path, plist.as_bytes())
        .map_err(|e| format!("write launch agent: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(s: &str) -> Option<OsString> {
        Some(OsString::from(s))
    }

    #[test]
    #[cfg(unix)]
    fn unix_base_prefers_absolute_xdg_config_home() {
        assert_eq!(
            config_base_unix(os("/xdg/cfg"), os("/home/u")),
            PathBuf::from("/xdg/cfg")
        );
        // Relative or empty XDG_CONFIG_HOME is ignored (XDG Base Directory spec).
        assert_eq!(
            config_base_unix(os("rel/cfg"), os("/home/u")),
            PathBuf::from("/home/u/.config")
        );
        assert_eq!(
            config_base_unix(os(""), os("/home/u")),
            PathBuf::from("/home/u/.config")
        );
        assert_eq!(config_base_unix(None, None), PathBuf::from("./.config"));
    }

    #[test]
    fn windows_base_uses_appdata_then_userprofile() {
        assert_eq!(
            config_base_windows(os("C:/Users/u/AppData/Roaming"), os("C:/Users/u")),
            PathBuf::from("C:/Users/u/AppData/Roaming")
        );
        assert_eq!(
            config_base_windows(None, os("C:/Users/u")),
            PathBuf::from("C:/Users/u").join("AppData").join("Roaming")
        );
        assert_eq!(config_base_windows(os(""), None), PathBuf::from("."));
    }

    #[test]
    fn default_path_ends_with_rs_mx4_config_toml() {
        let p = Mx4Config::default_path();
        assert!(p.ends_with(Path::new("rs-mx4").join("config.toml")));
    }

    #[test]
    fn atomic_write_replaces_existing_file_and_leaves_no_temp_files() {
        let dir = std::env::temp_dir().join(format!(
            "rs-mx4-test-atomic-{}-{}",
            std::process::id(),
            TMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let path = dir.join("config.toml");
        atomic_write_file(&path, b"first").unwrap();
        atomic_write_file(&path, b"second").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "second");

        let cfg = Mx4Config::update(&path, |c| {
            c.dpi = 3200;
            Ok(())
        });
        // "second" is not valid TOML: update must refuse and leave the file untouched.
        assert!(cfg.is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "second");

        fs::remove_file(&path).unwrap();
        let cfg = Mx4Config::update(&path, |c| {
            c.dpi = 3200;
            Ok(())
        })
        .unwrap();
        assert_eq!(cfg.dpi, 3200);
        assert_eq!(Mx4Config::load(&path).unwrap().dpi, 3200);

        let leftovers: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(".tmp."))
            .collect();
        assert!(leftovers.is_empty(), "temp files left: {leftovers:?}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn launch_agent_is_macos_only() {
        assert!(sync_launch_agent(true, None).is_err());
        assert!(sync_launch_agent(false, None).is_ok());
    }
}
