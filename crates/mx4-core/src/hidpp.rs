use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

use hidapi::{HidApi, HidDevice};
use serde::Serialize;

use crate::actions::{ActionSpec, SHORTCUTS_SUPPORTED, parse_action};
use crate::config::{Mx4Config, WheelMode};

pub const LOGITECH_VENDOR_ID: u16 = 0x046D;
pub const PID_MX_MASTER_4: u16 = 0xB042;
pub const PID_MX_MASTER_4_BUSINESS: u16 = 0xB048;
pub const PID_MX_MASTER_3S: u16 = 0xB034;
pub const PID_LOGI_BOLT_RECEIVER: u16 = 0xC548;

pub const USAGE_PAGE_HIDPP_BLE: u16 = 0xFF43;
pub const USAGE_PAGE_HIDPP_USB: u16 = 0xFF00;

pub const HIDPP_SHORT_REPORT_ID: u8 = 0x10;
pub const HIDPP_LONG_REPORT_ID: u8 = 0x11;
pub const HIDPP_SHORT_LEN: usize = 7;
pub const HIDPP_LONG_LEN: usize = 20;
pub const HIDPP_BLUETOOTH_DEV_INDEX: u8 = 0xFF;

// Known HID++ 2.0 feature IDs
pub const FEATURE_ROOT: u16 = 0x0000;
pub const FEATURE_SET: u16 = 0x0001;
pub const FEATURE_DEVICE_NAME: u16 = 0x0005;
pub const FEATURE_BATTERY_STATUS: u16 = 0x1000;
pub const FEATURE_UNIFIED_BATTERY: u16 = 0x1004;
pub const FEATURE_HAPTIC: u16 = 0x19B0;
pub const FEATURE_FORCE_SENSING: u16 = 0x19C0;
pub const FEATURE_REPROG_CONTROLS_V4: u16 = 0x1B04;
pub const FEATURE_SMART_SHIFT: u16 = 0x2110;
pub const FEATURE_SMART_SHIFT_ENHANCED: u16 = 0x2111;
pub const FEATURE_HIRES_WHEEL: u16 = 0x2121;
pub const FEATURE_ADJUSTABLE_DPI: u16 = 0x2201;

// HID++ 2.0 DEVICE_NAME (0x0005) fn 0x02 device type values
const DEVICE_TYPE_MOUSE: u8 = 3;
const DEVICE_TYPE_TRACKPAD: u8 = 4;
const DEVICE_TYPE_TRACKBALL: u8 = 5;

// MX Master 4 Control IDs (verified against Solaar special_keys.py & issue #3264)
pub const CID_LEFT: u16 = 0x0050;
pub const CID_RIGHT: u16 = 0x0051;
pub const CID_MIDDLE: u16 = 0x0052;
pub const CID_BACK: u16 = 0x0053;
pub const CID_FORWARD: u16 = 0x0056;
pub const CID_GESTURE: u16 = 0x00C3;
pub const CID_SMART_SHIFT: u16 = 0x00C4;
pub const CID_VIRTUAL_GESTURE: u16 = 0x00D7;
pub const CID_HAPTIC: u16 = 0x01A0;

/// 16 waveforms supported by MX Master 4 HAPTIC feature (`0x19B0`).
pub const HAPTIC_WAVEFORMS: &[(&str, u8)] = &[
    ("sharp-state-change", 0x00),
    ("damp-state-change", 0x01),
    ("sharp-collision", 0x02),
    ("damp-collision", 0x03),
    ("subtle-collision", 0x04),
    ("happy-alert", 0x05),
    ("angry-alert", 0x06),
    ("completed", 0x07),
    ("square", 0x08),
    ("wave", 0x09),
    ("firework", 0x0A),
    ("mad", 0x0B),
    ("knock", 0x0C),
    ("jingle", 0x0D),
    ("ringing", 0x0E),
    ("whisper-collision", 0x1B),
];

pub fn waveform_by_name(name: &str) -> Option<u8> {
    let lower = name.trim().to_ascii_lowercase();
    HAPTIC_WAVEFORMS
        .iter()
        .find(|(n, _)| *n == lower)
        .map(|(_, id)| *id)
        .or_else(|| {
            lower
                .strip_prefix("0x")
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        })
        .or_else(|| lower.parse::<u8>().ok())
}

pub fn cid_by_name(name: &str) -> Option<u16> {
    match name.trim().to_ascii_lowercase().as_str() {
        "middle" => Some(CID_MIDDLE),
        "back" => Some(CID_BACK),
        "forward" => Some(CID_FORWARD),
        "gesture" => Some(CID_GESTURE),
        "smart-shift" | "smart_shift" => Some(CID_SMART_SHIFT),
        "haptic" => Some(CID_HAPTIC),
        _ => None,
    }
}

pub fn name_by_cid(cid: u16) -> Option<&'static str> {
    match cid {
        CID_MIDDLE => Some("middle"),
        CID_BACK => Some("back"),
        CID_FORWARD => Some("forward"),
        CID_GESTURE => Some("gesture"),
        CID_SMART_SHIFT => Some("smart-shift"),
        CID_HAPTIC => Some("haptic"),
        _ => None,
    }
}

pub fn cid_label(cid: u16) -> &'static str {
    match cid {
        CID_LEFT => "Left Button",
        CID_RIGHT => "Right Button",
        CID_MIDDLE => "Middle Button",
        CID_BACK => "Back Button",
        CID_FORWARD => "Forward Button",
        CID_GESTURE => "Gesture Button",
        CID_SMART_SHIFT => "Smart Shift",
        CID_HAPTIC => "Haptic Thumb",
        CID_VIRTUAL_GESTURE => "Virtual Gesture",
        _ => "Unknown Control",
    }
}

pub fn feature_name(id: u16) -> &'static str {
    match id {
        FEATURE_ROOT => "ROOT",
        FEATURE_SET => "FEATURE_SET",
        FEATURE_DEVICE_NAME => "DEVICE_NAME",
        FEATURE_BATTERY_STATUS => "BATTERY_STATUS",
        FEATURE_UNIFIED_BATTERY => "UNIFIED_BATTERY",
        FEATURE_HAPTIC => "HAPTIC",
        FEATURE_FORCE_SENSING => "FORCE_SENSING_BUTTON",
        FEATURE_REPROG_CONTROLS_V4 => "REPROG_CONTROLS_V4",
        FEATURE_SMART_SHIFT => "SMART_SHIFT",
        FEATURE_SMART_SHIFT_ENHANCED => "SMART_SHIFT_ENHANCED",
        FEATURE_HIRES_WHEEL => "HIRES_WHEEL",
        FEATURE_ADJUSTABLE_DPI => "ADJUSTABLE_DPI",
        _ => "OTHER",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HidppReportCaps {
    pub supports_short: bool,
    pub supports_long: bool,
}

/// Inspect a raw USB/BLE HID Report Descriptor to determine whether short (`0x10`)
/// and/or long (`0x11`) HID++ report IDs are exposed on this interface.
pub fn parse_hidpp_report_caps(desc: &[u8]) -> HidppReportCaps {
    let mut saw_short = false;
    let mut saw_long = false;
    let mut i = 0;

    while i < desc.len() {
        let prefix = desc[i];
        if prefix == 0xFE {
            // Long item: 0xFE, bDataSize, bLongItemTag, data...
            if i + 1 >= desc.len() {
                break;
            }
            let data_len = desc[i + 1] as usize;
            i = i.saturating_add(3 + data_len);
            continue;
        }

        let size_code = prefix & 0x03;
        let data_len = if size_code == 3 { 4 } else { size_code as usize };
        let item_type = (prefix >> 2) & 0x03; // 1 == Global
        let item_tag = (prefix >> 4) & 0x0F; // 8 == Report ID

        if item_type == 1 && item_tag == 8 && data_len >= 1 && i + 1 < desc.len() {
            match desc[i + 1] {
                HIDPP_SHORT_REPORT_ID => saw_short = true,
                HIDPP_LONG_REPORT_ID => saw_long = true,
                _ => {}
            }
        }

        i = i.saturating_add(1 + data_len);
    }

    if saw_short || saw_long {
        HidppReportCaps {
            supports_short: saw_short,
            supports_long: saw_long,
        }
    } else {
        HidppReportCaps {
            supports_short: true,
            supports_long: true,
        }
    }
}

/// Check if an incoming HID++ frame's device index matches our target device.
/// Direct Bluetooth devices may reply with `0x00` or `0xFF`; Bolt receivers require exact slot match.
pub fn matches_dev_index(expected: u8, is_bluetooth: bool, actual: u8) -> bool {
    if is_bluetooth {
        actual == expected || actual == 0x00 || actual == HIDPP_BLUETOOTH_DEV_INDEX
    } else {
        actual == expected
    }
}

/// Decode a HID++ 2.0 (`0xFF`) or HID++ 1.0 receiver (`0x8F`) error frame matching `(feat_idx, func_sw)`.
pub fn decode_hidpp_error(
    frame: &[u8],
    expected_dev: u8,
    is_bluetooth: bool,
    feat_idx: u8,
    func_sw: u8,
) -> Option<String> {
    if frame.len() < 6 {
        return None;
    }
    if frame[0] != HIDPP_SHORT_REPORT_ID && frame[0] != HIDPP_LONG_REPORT_ID {
        return None;
    }
    if !matches_dev_index(expected_dev, is_bluetooth, frame[1]) {
        return None;
    }
    if frame[2] == 0xFF && frame[3] == feat_idx && frame[4] == func_sw {
        return Some(format!(
            "HID++ 2.0 error 0x{:02X} on feature 0x{:02X} fn {}",
            frame[5],
            feat_idx,
            func_sw >> 4
        ));
    }
    if frame[2] == 0x8F && frame[3] == feat_idx && frame[4] == func_sw {
        return Some(format!(
            "HID++ 1.0 receiver error 0x{:02X} on sub_id 0x{:02X} addr 0x{:02X}",
            frame[5], feat_idx, func_sw
        ));
    }
    None
}

#[derive(Debug, Clone, Serialize)]
pub struct HidDeviceSummary {
    pub product: String,
    pub vendor_id: String,
    pub product_id: String,
    pub usage_page: String,
    pub usage: String,
    pub interface_number: i32,
    pub is_hidpp: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct FeatureEntry {
    pub index: u8,
    pub id: u16,
    pub id_hex: String,
    pub name: String,
    pub version: u8,
}

#[derive(Debug, Clone, Serialize)]
pub struct ControlInfo {
    pub index: u8,
    pub cid: u16,
    pub cid_hex: String,
    pub name: String,
    pub divertable: bool,
    pub reprogrammable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum BatteryState {
    Discharging,
    Charging,
    SlowCharging,
    Full,
    Error,
    Unknown(u8),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BatteryInfo {
    pub percent: Option<u8>,
    pub coarse_level: Option<String>,
    pub state: BatteryState,
    pub charging: bool,
}

impl BatteryInfo {
    pub fn display_short(&self) -> String {
        let val = if let Some(p) = self.percent {
            format!("{p}%")
        } else if let Some(lvl) = &self.coarse_level {
            lvl.clone()
        } else if self.state == BatteryState::Full {
            "Full".to_string()
        } else {
            "HID++".to_string()
        };

        if self.charging {
            format!("⚡ {val}")
        } else {
            val
        }
    }

    pub fn is_low(&self) -> bool {
        if let Some(p) = self.percent {
            return p <= 15;
        }
        matches!(self.coarse_level.as_deref(), Some("Low" | "Critical"))
    }
}

/// Decode `UNIFIED_BATTERY` (`0x1004`) fn `0x01` reply using optional capability byte 1 from fn `0x00`.
pub fn decode_unified_battery(caps_flags: Option<u8>, status: &[u8]) -> Option<BatteryInfo> {
    if status.len() < 3 {
        return None;
    }
    let supports_soc = caps_flags.map(|f| (f & 0x02) != 0);
    let raw_pct = status[0];
    let percent = match supports_soc {
        Some(true) => Some(raw_pct.min(100)),
        Some(false) => None,
        None => (raw_pct > 0 && raw_pct <= 100).then_some(raw_pct),
    };

    let coarse_level = match status[1] {
        m if (m & 0x08) != 0 => Some("Full".to_string()),
        m if (m & 0x04) != 0 => Some("Good".to_string()),
        m if (m & 0x02) != 0 => Some("Low".to_string()),
        m if (m & 0x01) != 0 => Some("Critical".to_string()),
        _ => None,
    };

    let (state, charging) = match status[2] {
        0 => (BatteryState::Discharging, false),
        1 => (BatteryState::Charging, true),
        2 => (BatteryState::SlowCharging, true),
        3 => (BatteryState::Full, false),
        4 => (BatteryState::Error, false),
        other => (BatteryState::Unknown(other), false),
    };

    Some(BatteryInfo {
        percent,
        coarse_level,
        state,
        charging,
    })
}

/// Decode legacy `BATTERY_STATUS` (`0x1000`) fn `0x00` reply.
pub fn decode_battery_status(status: &[u8]) -> Option<BatteryInfo> {
    if status.len() < 3 {
        return None;
    }
    let (state, charging) = match status[2] {
        0 => (BatteryState::Discharging, false),
        1 | 2 => (BatteryState::Charging, true),
        3 => (BatteryState::Full, false),
        4 => (BatteryState::SlowCharging, true),
        5..=7 => (BatteryState::Error, false),
        other => (BatteryState::Unknown(other), false),
    };
    Some(BatteryInfo {
        percent: Some(status[0].min(100)),
        coarse_level: None,
        state,
        charging,
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum DpiCapabilities {
    Range { min: u16, max: u16, step: u16 },
    Discrete(Vec<u16>),
}

impl DpiCapabilities {
    pub fn contains(&self, dpi: u16) -> bool {
        match self {
            DpiCapabilities::Range { min, max, step } => {
                dpi >= *min && dpi <= *max && (*step == 0 || (dpi - *min) % *step == 0)
            }
            DpiCapabilities::Discrete(vals) => vals.contains(&dpi),
        }
    }

    pub fn describe(&self) -> String {
        match self {
            DpiCapabilities::Range { min, max, step } => {
                if *step > 0 {
                    format!("{min}..={max} (step {step})")
                } else {
                    format!("{min}..={max}")
                }
            }
            DpiCapabilities::Discrete(vals) => format!("{vals:?}"),
        }
    }
}

/// Decode `ADJUSTABLE_DPI` (`0x2201`) fn `0x01` (`getSensorDpiList`) response.
pub fn parse_dpi_list(resp: &[u8]) -> Option<DpiCapabilities> {
    if resp.len() < 3 {
        return None;
    }
    let mut vals = Vec::new();
    for chunk in resp[1..].chunks_exact(2) {
        let v = u16::from_be_bytes([chunk[0], chunk[1]]);
        if v == 0 {
            break;
        }
        vals.push(v);
    }
    if vals.is_empty() {
        return None;
    }
    if vals.len() >= 3 && vals[1] >= 0xE000 {
        let min = vals[0];
        let step = vals[1] - 0xE000;
        let max = vals[2];
        if min <= max {
            return Some(DpiCapabilities::Range { min, max, step });
        }
    }
    Some(DpiCapabilities::Discrete(vals))
}

#[derive(Debug, Clone, Default)]
pub struct ApplyReport {
    pub dpi: Option<Result<u16, String>>,
    pub haptic: Option<Result<u8, String>>,
    pub wheel: Option<Result<WheelMode, String>>,
    pub buttons: Vec<(String, Result<bool, String>)>,
    pub skipped_accessibility: Vec<String>,
    pub invalid_bindings: Vec<(String, String)>,
}

impl ApplyReport {
    pub fn errors(&self) -> Vec<String> {
        let mut errs = Vec::new();
        if let Some(Err(e)) = &self.dpi {
            errs.push(format!("DPI: {e}"));
        }
        if let Some(Err(e)) = &self.haptic {
            errs.push(format!("Haptic: {e}"));
        }
        if let Some(Err(e)) = &self.wheel {
            errs.push(format!("Wheel: {e}"));
        }
        for (btn, res) in &self.buttons {
            if let Err(e) = res {
                errs.push(format!("Button {btn}: {e}"));
            }
        }
        for (btn, e) in &self.invalid_bindings {
            errs.push(format!("Invalid binding {btn}: {e}"));
        }
        errs
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct DeviceSnapshot {
    pub product: String,
    pub transport: String,
    pub product_id: String,
    pub dev_index: u8,
    pub battery: Option<BatteryInfo>,
    pub dpi: Option<u16>,
    pub dpi_capabilities: Option<DpiCapabilities>,
    pub haptic_level: Option<u8>,
    pub wheel_mode: Option<WheelMode>,
    pub feature_count: usize,
}

/// Platform hint shown when no mouse can be opened.
#[cfg(target_os = "macos")]
const NO_DEVICE_HINT: &str = "check Bluetooth / Input Monitoring";
#[cfg(target_os = "linux")]
const NO_DEVICE_HINT: &str =
    "check Bluetooth / hidraw access: install the udev rule 70-rs-mx4.rules and reconnect";
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
const NO_DEVICE_HINT: &str = "check Bluetooth / USB receiver connection";

/// Enumerate all connected Logitech HID interfaces via `hidapi` (IOHIDManager on macOS, hidraw on Linux, HID API on Windows).
pub fn list_logitech_devices() -> Result<Vec<HidDeviceSummary>, String> {
    let api = HidApi::new().map_err(|e| format!("hidapi init: {e}"))?;
    let mut out = Vec::new();
    for dev in api.device_list() {
        if dev.vendor_id() == LOGITECH_VENDOR_ID {
            let up = dev.usage_page();
            out.push(HidDeviceSummary {
                product: dev
                    .product_string()
                    .unwrap_or("Logitech HID Device")
                    .to_string(),
                vendor_id: format!("0x{:04X}", dev.vendor_id()),
                product_id: format!("0x{:04X}", dev.product_id()),
                usage_page: format!("0x{:04X}", up),
                usage: format!("0x{:04X}", dev.usage()),
                interface_number: dev.interface_number(),
                is_hidpp: up == USAGE_PAGE_HIDPP_BLE || up == USAGE_PAGE_HIDPP_USB,
            });
        }
    }
    Ok(out)
}

/// Build a 7-byte HID++ 2.0 `Root.getFeature(feature_id)` frame (short report `0x10`).
pub fn encode_get_feature(dev_index: u8, sw_id: u8, feature_id: u16) -> [u8; HIDPP_SHORT_LEN] {
    let [hi, lo] = feature_id.to_be_bytes();
    [
        HIDPP_SHORT_REPORT_ID,
        dev_index,
        0x00,
        sw_id & 0x0F,
        hi,
        lo,
        0x00,
    ]
}

/// Build a 20-byte HID++ 2.0 `Root.getFeature(feature_id)` frame (long report `0x11`)
/// for long-report-only Bluetooth interfaces such as MX Master 4.
pub fn encode_get_feature_long(dev_index: u8, sw_id: u8, feature_id: u16) -> [u8; HIDPP_LONG_LEN] {
    let [hi, lo] = feature_id.to_be_bytes();
    let mut frame = [0u8; HIDPP_LONG_LEN];
    frame[0] = HIDPP_LONG_REPORT_ID;
    frame[1] = dev_index;
    frame[2] = 0x00;
    frame[3] = sw_id & 0x0F;
    frame[4] = hi;
    frame[5] = lo;
    frame
}

/// Build a 20-byte HID++ 2.0 `REPROG_CONTROLS_V4.setCidReporting` frame (fn 3).
/// Never sets the `persist` bit so power-cycling always restores factory behavior.
pub fn encode_set_cid_reporting(
    dev_index: u8,
    feature_index: u8,
    sw_id: u8,
    cid: u16,
    divert: bool,
) -> [u8; HIDPP_LONG_LEN] {
    let mut frame = [0u8; HIDPP_LONG_LEN];
    let [cid_hi, cid_lo] = cid.to_be_bytes();
    frame[0] = HIDPP_LONG_REPORT_ID;
    frame[1] = dev_index;
    frame[2] = feature_index;
    frame[3] = 0x30 | (sw_id & 0x0F);
    frame[4] = cid_hi;
    frame[5] = cid_lo;
    // bit 0: divert, bit 1: dvalid (apply divert bit); persist bits stay 0.
    frame[6] = if divert { 0x03 } else { 0x02 };
    frame
}

/// Parse pressed CIDs from a `divertedButtonsEvent` notification (20-byte long frame, event 0, `sw_id == 0`).
/// Decodes only the 4 defined 16-bit CID slots (bytes 4..12) in exact report order.
pub fn decode_diverted_buttons_event(frame: &[u8]) -> Vec<u16> {
    if frame.len() < 12 || frame[0] != HIDPP_LONG_REPORT_ID || frame[3] != 0x00 {
        return Vec::new();
    }
    let mut cids = Vec::with_capacity(4);
    for chunk in frame[4..12].chunks_exact(2) {
        let cid = u16::from_be_bytes([chunk[0], chunk[1]]);
        if cid == 0 {
            break;
        }
        if !cids.contains(&cid) {
            cids.push(cid);
        }
    }
    cids
}

/// Feed a raw incoming HID++ frame into the button-event state machine.
/// Preserves press order and ignores function-0 replies with nonzero `sw_id`.
pub fn process_diverted_frame(
    frame: &[u8],
    reprog_idx: u8,
    expected_dev: u8,
    is_bluetooth: bool,
    last_pressed: &mut HashSet<u16>,
    pending_presses: &mut VecDeque<u16>,
) -> bool {
    if frame.len() < 12
        || frame[0] != HIDPP_LONG_REPORT_ID
        || !matches_dev_index(expected_dev, is_bluetooth, frame[1])
        || frame[2] != reprog_idx
        || frame[3] != 0x00
    {
        return false;
    }
    let current = decode_diverted_buttons_event(frame);
    for &cid in &current {
        if !last_pressed.contains(&cid) {
            pending_presses.push_back(cid);
        }
    }
    *last_pressed = current.into_iter().collect();
    true
}

/// Active HID++ 2.0 session with a connected Logitech MX mouse.
pub struct Mx4Device {
    handle: HidDevice,
    pub product: String,
    pub transport: String,
    pub product_id: u16,
    pub dev_index: u8,
    is_bluetooth: bool,
    supports_short: bool,
    supports_long: bool,
    sw_id: u8,
    feature_cache: HashMap<u16, (u8, u8)>,
    dpi_caps_cache: Option<DpiCapabilities>,
    diverted_cids: HashSet<u16>,
    last_pressed: HashSet<u16>,
    pending_presses: VecDeque<u16>,
    link_reset_reason: Option<String>,
}

impl Mx4Device {
    /// Discover and open an MX Master 4 (or compatible HID++ 2.0 Logitech mouse) over Bluetooth or Bolt.
    /// Verifies pointing-device type & mouse capabilities so Bolt keyboards or unrelated devices are skipped.
    pub fn connect() -> Result<Self, String> {
        let api = HidApi::new().map_err(|e| format!("hidapi init: {e}"))?;

        let mut candidates: Vec<_> = api
            .device_list()
            .filter(|d| d.vendor_id() == LOGITECH_VENDOR_ID)
            .filter(|d| {
                let up = d.usage_page();
                up == USAGE_PAGE_HIDPP_BLE || up == USAGE_PAGE_HIDPP_USB
            })
            .collect();

        // Prefer MX Master 4 direct Bluetooth first, then Business, then 3S, then Bolt receiver.
        candidates.sort_by_key(|d| match d.product_id() {
            PID_MX_MASTER_4 => 0,
            PID_MX_MASTER_4_BUSINESS => 1,
            PID_MX_MASTER_3S => 2,
            PID_LOGI_BOLT_RECEIVER => 3,
            _ => 4,
        });

        let mut last_err =
            format!("no Logitech HID++ mouse found ({NO_DEVICE_HINT})");
        let mut best: Option<(u8, Self)> = None;

        for info in candidates {
            let pid = info.product_id();
            let is_bolt = pid == PID_LOGI_BOLT_RECEIVER;
            let is_bluetooth = !is_bolt && info.usage_page() == USAGE_PAGE_HIDPP_BLE;
            let transport = if is_bluetooth {
                "Bluetooth".to_string()
            } else {
                "Logi Bolt".to_string()
            };
            let product = info
                .product_string()
                .unwrap_or("Logitech MX Mouse")
                .to_string();

            let handle = match info.open_device(&api) {
                Ok(h) => h,
                Err(e) => {
                    last_err = format!("cannot open {product} (0x{pid:04X}): {e}");
                    continue;
                }
            };

            let mut desc = [0u8; 4096];
            let caps = match handle.get_report_descriptor(&mut desc) {
                Ok(n) if n > 0 => parse_hidpp_report_caps(&desc[..n]),
                _ => HidppReportCaps {
                    supports_short: true,
                    supports_long: true,
                },
            };

            let indices: &[u8] = if is_bolt {
                &[1, 2, 3, 4, 5, 6]
            } else {
                &[HIDPP_BLUETOOTH_DEV_INDEX]
            };

            let mut dev = Self {
                handle,
                product: product.clone(),
                transport: transport.clone(),
                product_id: pid,
                dev_index: indices[0],
                is_bluetooth,
                supports_short: caps.supports_short,
                supports_long: caps.supports_long,
                sw_id: 0x0A,
                feature_cache: HashMap::new(),
                dpi_caps_cache: None,
                diverted_cids: HashSet::new(),
                last_pressed: HashSet::new(),
                pending_presses: VecDeque::new(),
                link_reset_reason: None,
            };

            let mut best_slot: Option<(u8, u8, String)> = None;

            for &dev_idx in indices {
                dev.dev_index = dev_idx;
                dev.feature_cache.clear();
                dev.dpi_caps_cache = None;
                dev.last_pressed.clear();
                dev.pending_presses.clear();
                dev.link_reset_reason = None;

                // Probe FEATURE_SET (0x0001) to confirm HID++ 2.0 responsiveness.
                if dev.resolve_feature(FEATURE_SET).is_err() {
                    last_err =
                        format!("device 0x{pid:04X} slot {dev_idx} did not respond to HID++ 2.0");
                    continue;
                }

                // Reject non-pointing devices (e.g. MX Keys keyboard in Bolt slot 1).
                if let Ok(dev_type) = dev.read_device_type() {
                    if !matches!(
                        dev_type,
                        DEVICE_TYPE_MOUSE | DEVICE_TYPE_TRACKPAD | DEVICE_TYPE_TRACKBALL
                    ) {
                        last_err = format!(
                            "skipped non-mouse HID++ device type {dev_type} at slot {dev_idx}"
                        );
                        continue;
                    }
                }

                // Require at least one mouse capability (REPROG_CONTROLS_V4 or ADJUSTABLE_DPI).
                let has_reprog = dev.resolve_feature(FEATURE_REPROG_CONTROLS_V4).is_ok();
                let has_dpi = dev.resolve_feature(FEATURE_ADJUSTABLE_DPI).is_ok();
                if !has_reprog && !has_dpi {
                    last_err = format!(
                        "skipped device 0x{pid:04X} slot {dev_idx}: missing mouse HID++ features"
                    );
                    continue;
                }

                let has_haptic = dev.resolve_feature(FEATURE_HAPTIC).is_ok();
                let resolved_name = dev
                    .read_device_name()
                    .ok()
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| product.clone());

                let name_lc = resolved_name.to_ascii_lowercase();
                let priority = if pid == PID_MX_MASTER_4
                    || pid == PID_MX_MASTER_4_BUSINESS
                    || has_haptic
                    || name_lc.contains("mx master 4")
                {
                    0
                } else if pid == PID_MX_MASTER_3S
                    || name_lc.contains("mx master")
                    || name_lc.contains("mx anywhere")
                    || name_lc.contains("mx vertical")
                    || name_lc.contains("mx ergo")
                {
                    1
                } else {
                    2
                };

                if best_slot.as_ref().is_none_or(|(p, _, _)| priority < *p) {
                    best_slot = Some((priority, dev_idx, resolved_name));
                }

                // Found an MX Master 4 — stop probing further slots on this handle.
                if priority == 0 {
                    break;
                }
            }

            if let Some((priority, win_slot, win_name)) = best_slot {
                // Re-anchor dev on the winning slot if we probed further slots after it.
                if dev.dev_index != win_slot {
                    dev.dev_index = win_slot;
                    dev.feature_cache.clear();
                    dev.dpi_caps_cache = None;
                    dev.last_pressed.clear();
                    dev.pending_presses.clear();
                    dev.link_reset_reason = None;
                    let _ = dev.resolve_feature(FEATURE_SET);
                    let _ = dev.resolve_feature(FEATURE_REPROG_CONTROLS_V4);
                }
                dev.product = win_name;
                if priority == 0 {
                    return Ok(dev);
                }
                if best.as_ref().is_none_or(|(p, _)| priority < *p) {
                    best = Some((priority, dev));
                }
            }
        }

        if let Some((_, dev)) = best {
            return Ok(dev);
        }

        Err(last_err)
    }

    fn next_sw_id(&mut self) -> u8 {
        self.sw_id = if self.sw_id >= 0x0F {
            0x02
        } else {
            self.sw_id + 1
        };
        self.sw_id
    }

    fn process_incoming_frame(&mut self, frame: &[u8]) {
        if frame.len() < 5 {
            return;
        }
        if frame[0] != HIDPP_SHORT_REPORT_ID && frame[0] != HIDPP_LONG_REPORT_ID {
            return;
        }

        // Bolt receiver HID++ 1.0 Device Connection notification (sub_id = 0x41)
        if !self.is_bluetooth && frame[1] == self.dev_index && frame[2] == 0x41 {
            self.last_pressed.clear();
            let link_offline = (frame[4] & 0x40) != 0;
            self.link_reset_reason = Some(if link_offline {
                "Bolt device went offline".to_string()
            } else {
                "Bolt device reconnected (diverts reset)".to_string()
            });
            return;
        }

        if let Some(&(reprog_idx, _)) = self.feature_cache.get(&FEATURE_REPROG_CONTROLS_V4) {
            process_diverted_frame(
                frame,
                reprog_idx,
                self.dev_index,
                self.is_bluetooth,
                &mut self.last_pressed,
                &mut self.pending_presses,
            );
        }
    }

    fn write_frame(&mut self, feat_idx: u8, func_sw: u8, params: &[u8]) -> Result<(), String> {
        let want_short = self.supports_short && params.len() <= 3;

        if want_short {
            let mut frame = [0u8; HIDPP_SHORT_LEN];
            frame[0] = HIDPP_SHORT_REPORT_ID;
            frame[1] = self.dev_index;
            frame[2] = feat_idx;
            frame[3] = func_sw;
            frame[4..4 + params.len()].copy_from_slice(params);
            match self.handle.write(&frame) {
                Ok(_) => return Ok(()),
                Err(e) if self.supports_long => {
                    // Long-report-only interface rejected 0x10; switch permanently to padded 0x11.
                    self.supports_short = false;
                    let _ = e;
                }
                Err(e) => return Err(format!("hid write short: {e}")),
            }
        }

        let mut frame = [0u8; HIDPP_LONG_LEN];
        frame[0] = HIDPP_LONG_REPORT_ID;
        frame[1] = self.dev_index;
        frame[2] = feat_idx;
        frame[3] = func_sw;
        let n = params.len().min(HIDPP_LONG_LEN - 4);
        frame[4..4 + n].copy_from_slice(&params[..n]);
        self.handle
            .write(&frame)
            .map_err(|e| format!("hid write long: {e}"))?;
        Ok(())
    }

    /// Perform a HID++ 2.0 request and wait for the matching response frame.
    /// Any unrelated diverted button events or receiver link notifications arriving while
    /// waiting are preserved by the central frame dispatcher instead of being discarded.
    pub fn request(&mut self, feat_idx: u8, func_id: u8, params: &[u8]) -> Result<Vec<u8>, String> {
        let sw_id = self.next_sw_id();
        let func_sw = ((func_id & 0x0F) << 4) | (sw_id & 0x0F);

        self.write_frame(feat_idx, func_sw, params)?;

        let deadline = Instant::now() + Duration::from_millis(600);
        let mut buf = [0u8; 64];

        while Instant::now() < deadline {
            let rem = deadline
                .saturating_duration_since(Instant::now())
                .as_millis()
                .min(200) as i32;
            let n = self
                .handle
                .read_timeout(&mut buf, rem.max(10))
                .map_err(|e| format!("hid read: {e}"))?;
            if n < 5 {
                continue;
            }
            let frame = &buf[..n];
            if frame[0] != HIDPP_SHORT_REPORT_ID && frame[0] != HIDPP_LONG_REPORT_ID {
                continue;
            }
            if let Some(err_msg) =
                decode_hidpp_error(frame, self.dev_index, self.is_bluetooth, feat_idx, func_sw)
            {
                return Err(err_msg);
            }
            if matches_dev_index(self.dev_index, self.is_bluetooth, frame[1])
                && frame[2] == feat_idx
                && frame[3] == func_sw
            {
                return Ok(frame[4..n].to_vec());
            }

            // Not our reply — dispatch so button presses/releases and link resets are never lost.
            self.process_incoming_frame(frame);
        }

        Err(format!(
            "HID++ timeout on feature 0x{feat_idx:02X} fn {func_id}"
        ))
    }

    /// Liveness check via `ROOT` (`0x0000`) fn `0x01` (`ping`).
    pub fn ping(&mut self) -> Result<(), String> {
        let resp = self.request(0x00, 0x01, &[0x00, 0x00, 0xAA])?;
        if resp.len() >= 3 && resp[2] == 0xAA {
            Ok(())
        } else {
            Err("HID++ ping reply mismatch".to_string())
        }
    }

    pub fn resolve_feature(&mut self, feature_id: u16) -> Result<(u8, u8), String> {
        if feature_id == FEATURE_ROOT {
            return Ok((0, 0));
        }
        if let Some(&entry) = self.feature_cache.get(&feature_id) {
            return Ok(entry);
        }
        let [hi, lo] = feature_id.to_be_bytes();
        let resp = self.request(0x00, 0x00, &[hi, lo])?;
        if resp.len() < 3 || resp[0] == 0 {
            return Err(format!("feature 0x{feature_id:04X} not supported"));
        }
        let entry = (resp[0], resp[2]);
        self.feature_cache.insert(feature_id, entry);
        Ok(entry)
    }

    pub fn read_device_type(&mut self) -> Result<u8, String> {
        let (idx, _) = self.resolve_feature(FEATURE_DEVICE_NAME)?;
        let resp = self.request(idx, 0x02, &[])?;
        resp.first()
            .copied()
            .ok_or_else(|| "empty device type response".to_string())
    }

    pub fn read_device_name(&mut self) -> Result<String, String> {
        let (idx, _) = self.resolve_feature(FEATURE_DEVICE_NAME)?;
        let len_resp = self.request(idx, 0x00, &[])?;
        let total = *len_resp.first().unwrap_or(&0) as usize;
        if total == 0 {
            return Ok(String::new());
        }
        let mut bytes = Vec::with_capacity(total);
        while bytes.len() < total {
            let chunk = self.request(idx, 0x01, &[bytes.len() as u8])?;
            let need = (total - bytes.len()).min(chunk.len());
            bytes.extend_from_slice(&chunk[..need]);
            if need == 0 {
                break;
            }
        }
        Ok(String::from_utf8_lossy(&bytes)
            .trim_matches('\0')
            .to_string())
    }

    /// Enumerate all HID++ 2.0 features via `FEATURE_SET` (`0x0001`).
    /// `getCount` excludes ROOT (index 0), so valid indices are `1..=count`.
    pub fn list_features(&mut self) -> Result<Vec<FeatureEntry>, String> {
        let (fs_idx, _) = self.resolve_feature(FEATURE_SET)?;
        let count_resp = self.request(fs_idx, 0x00, &[])?;
        let count = *count_resp
            .first()
            .ok_or_else(|| "empty FEATURE_SET getCount response".to_string())?;

        let mut out = Vec::with_capacity(count as usize + 1);
        out.push(FeatureEntry {
            index: 0,
            id: FEATURE_ROOT,
            id_hex: format!("0x{FEATURE_ROOT:04X}"),
            name: feature_name(FEATURE_ROOT).to_string(),
            version: 0,
        });

        for i in 1..=count {
            let r = self
                .request(fs_idx, 0x01, &[i])
                .map_err(|e| format!("read feature index {i}: {e}"))?;
            if r.len() < 3 {
                return Err(format!(
                    "short feature-set entry at index {i} ({} bytes)",
                    r.len()
                ));
            }
            let id = u16::from_be_bytes([r[0], r[1]]);
            let ver = if r.len() >= 4 { r[3] } else { 0 };
            self.feature_cache.insert(id, (i, ver));
            out.push(FeatureEntry {
                index: i,
                id,
                id_hex: format!("0x{id:04X}"),
                name: feature_name(id).to_string(),
                version: ver,
            });
        }
        Ok(out)
    }

    pub fn get_battery(&mut self) -> Result<BatteryInfo, String> {
        if let Ok((idx, _)) = self.resolve_feature(FEATURE_UNIFIED_BATTERY) {
            let caps_flags = self
                .request(idx, 0x00, &[])
                .ok()
                .and_then(|r| r.get(1).copied());
            let r = self.request(idx, 0x01, &[])?;
            return decode_unified_battery(caps_flags, &r)
                .ok_or_else(|| "short UNIFIED_BATTERY response".to_string());
        }
        if let Ok((idx, _)) = self.resolve_feature(FEATURE_BATTERY_STATUS) {
            let r = self.request(idx, 0x00, &[])?;
            return decode_battery_status(&r)
                .ok_or_else(|| "short BATTERY_STATUS response".to_string());
        }
        Err("no battery feature supported".to_string())
    }

    pub fn get_dpi_capabilities(&mut self) -> Option<DpiCapabilities> {
        if let Some(cached) = &self.dpi_caps_cache {
            return Some(cached.clone());
        }
        let (idx, _) = self.resolve_feature(FEATURE_ADJUSTABLE_DPI).ok()?;
        let r = self.request(idx, 0x01, &[0x00]).ok()?;
        let caps = parse_dpi_list(&r)?;
        self.dpi_caps_cache = Some(caps.clone());
        Some(caps)
    }

    pub fn get_dpi(&mut self) -> Option<u16> {
        let (idx, _) = self.resolve_feature(FEATURE_ADJUSTABLE_DPI).ok()?;
        let r = self.request(idx, 0x02, &[0x00]).ok()?;
        if r.len() < 3 {
            return None;
        }
        let active = u16::from_be_bytes([r[1], r[2]]);
        if active != 0 {
            return Some(active);
        }
        if r.len() >= 5 {
            let default_dpi = u16::from_be_bytes([r[3], r[4]]);
            if default_dpi != 0 {
                return Some(default_dpi);
            }
        }
        None
    }

    pub fn set_dpi(&mut self, dpi: u16) -> Result<(), String> {
        let caps = self.get_dpi_capabilities().unwrap_or(DpiCapabilities::Range {
            min: 200,
            max: 8000,
            step: 50,
        });
        if !caps.contains(dpi) {
            return Err(format!(
                "unsupported DPI {dpi} (supported: {})",
                caps.describe()
            ));
        }
        let (idx, _) = self.resolve_feature(FEATURE_ADJUSTABLE_DPI)?;
        let [hi, lo] = dpi.to_be_bytes();
        self.request(idx, 0x03, &[0x00, hi, lo])?;
        Ok(())
    }

    pub fn get_haptic_level(&mut self) -> Option<u8> {
        let (idx, _) = self.resolve_feature(FEATURE_HAPTIC).ok()?;
        let r = self.request(idx, 0x01, &[]).ok()?;
        if r.len() >= 2 {
            if (r[0] & 0x01) == 0 {
                Some(0)
            } else {
                Some(r[1].min(100))
            }
        } else {
            None
        }
    }

    /// Update haptic enabled flag (bit 0) and intensity while preserving other flag bits
    /// (such as bit 1 power-saving mode).
    pub fn set_haptic_level(&mut self, level: u8) -> Result<(), String> {
        if level > 100 {
            return Err(format!("haptic level {level} out of range (expected 0..=100)"));
        }
        let (idx, _) = self.resolve_feature(FEATURE_HAPTIC)?;
        let cur = self.request(idx, 0x01, &[])?;
        let prev_flags = cur.first().copied().unwrap_or(0);
        let prev_intensity = cur.get(1).copied().unwrap_or(50);

        let params = if level == 0 {
            [prev_flags & !0x01, prev_intensity]
        } else {
            [prev_flags | 0x01, level]
        };
        self.request(idx, 0x02, &params)?;
        Ok(())
    }

    pub fn play_haptic(&mut self, waveform_id: u8) -> Result<(), String> {
        let (idx, _) = self.resolve_feature(FEATURE_HAPTIC)?;
        self.request(idx, 0x04, &[waveform_id])?;
        Ok(())
    }

    pub fn get_wheel_mode(&mut self) -> Option<WheelMode> {
        if let Ok((idx, _)) = self.resolve_feature(FEATURE_SMART_SHIFT_ENHANCED) {
            if let Ok(r) = self.request(idx, 0x01, &[]) {
                if !r.is_empty() {
                    return Some(if r[0] == 1 {
                        WheelMode::FreeSpin
                    } else {
                        WheelMode::Ratchet
                    });
                }
            }
        }
        None
    }

    /// Switch SmartShift wheel mode without modifying auto-disengage threshold or ratchet torque
    /// (bytes 1 and 2 are `0x00` = preserve existing hardware values).
    pub fn set_wheel_mode(&mut self, mode: WheelMode) -> Result<(), String> {
        let (idx, _) = self.resolve_feature(FEATURE_SMART_SHIFT_ENHANCED)?;
        let mode_byte = match mode {
            WheelMode::FreeSpin => 0x01,
            WheelMode::Ratchet => 0x02,
        };
        self.request(idx, 0x02, &[mode_byte, 0x00, 0x00])?;
        Ok(())
    }

    pub fn list_controls(&mut self) -> Result<Vec<ControlInfo>, String> {
        let (idx, _) = self.resolve_feature(FEATURE_REPROG_CONTROLS_V4)?;
        let count_resp = self.request(idx, 0x00, &[])?;
        let count = *count_resp.first().unwrap_or(&0);
        let mut out = Vec::with_capacity(count as usize);
        for i in 0..count {
            let r = self
                .request(idx, 0x01, &[i])
                .map_err(|e| format!("read control index {i}: {e}"))?;
            if r.len() >= 5 {
                let cid = u16::from_be_bytes([r[0], r[1]]);
                let flags = r[4];
                out.push(ControlInfo {
                    index: i,
                    cid,
                    cid_hex: format!("0x{cid:04X}"),
                    name: cid_label(cid).to_string(),
                    reprogrammable: (flags & 0x10) != 0,
                    divertable: (flags & 0x20) != 0,
                });
            }
        }
        Ok(out)
    }

    /// Read current diversion state for `cid` via `REPROG_CONTROLS_V4.getCidReporting` (fn 2).
    pub fn get_cid_diverted(&mut self, cid: u16) -> Result<bool, String> {
        let (idx, _) = self.resolve_feature(FEATURE_REPROG_CONTROLS_V4)?;
        let [cid_hi, cid_lo] = cid.to_be_bytes();
        let r = self.request(idx, 0x02, &[cid_hi, cid_lo])?;
        if r.len() < 3 {
            return Err(format!("short getCidReporting reply for 0x{cid:04X}"));
        }
        Ok((r[2] & 0x01) != 0)
    }

    /// Divert or undivert `cid` (never persistent).
    /// Tracks attempted diverts before writing and reconciles uncertain timeouts via `getCidReporting`.
    pub fn set_divert(&mut self, cid: u16, divert: bool) -> Result<(), String> {
        let (idx, _) = self.resolve_feature(FEATURE_REPROG_CONTROLS_V4)?;
        let [cid_hi, cid_lo] = cid.to_be_bytes();
        let flags = if divert { 0x03 } else { 0x02 };

        if divert {
            // Track before sending so even if the ack is lost, teardown attempts restoration.
            self.diverted_cids.insert(cid);
        }

        match self.request(idx, 0x03, &[cid_hi, cid_lo, flags, 0x00, 0x00]) {
            Ok(_) => {
                if !divert {
                    self.diverted_cids.remove(&cid);
                }
                Ok(())
            }
            Err(err) => {
                // Reconcile uncertain write via getCidReporting.
                if let Ok(actual) = self.get_cid_diverted(cid) {
                    if actual {
                        self.diverted_cids.insert(cid);
                    } else {
                        self.diverted_cids.remove(&cid);
                    }
                    if actual == divert {
                        return Ok(());
                    }
                }
                Err(err)
            }
        }
    }

    /// Apply configured button diverts & hardware settings (non-persistent).
    /// Uses parsed `ActionSpec` for diversion decisions, respects `accessibility_granted`,
    /// rejects invalid bindings before diverting, and returns per-setting outcomes.
    pub fn apply_config(&mut self, cfg: &Mx4Config, accessibility_granted: bool) -> ApplyReport {
        let mut report = ApplyReport::default();

        report.dpi = Some(self.set_dpi(cfg.dpi).map(|()| cfg.dpi));
        if self.resolve_feature(FEATURE_HAPTIC).is_ok() {
            report.haptic = Some(
                self.set_haptic_level(cfg.haptic_level)
                    .map(|()| cfg.haptic_level),
            );
        }
        if self.resolve_feature(FEATURE_SMART_SHIFT_ENHANCED).is_ok() {
            report.wheel = Some(self.set_wheel_mode(cfg.wheel_mode).map(|()| cfg.wheel_mode));
        }

        for (btn, raw_action) in cfg.buttons.entries() {
            let Some(cid) = cid_by_name(btn) else {
                continue;
            };

            let want_divert = match parse_action(raw_action) {
                Ok(ActionSpec::System) => false,
                Ok(ActionSpec::OpenApp(_)) => true,
                Ok(ActionSpec::Shortcut { .. }) if !SHORTCUTS_SUPPORTED => {
                    // Never divert a button whose action this platform cannot post:
                    // the button would go dead instead of keeping its native behavior.
                    report.invalid_bindings.push((
                        btn.to_string(),
                        "keyboard shortcuts are only supported on macOS; button left native"
                            .to_string(),
                    ));
                    false
                }
                Ok(ActionSpec::Shortcut { .. }) => {
                    if accessibility_granted {
                        true
                    } else {
                        report.skipped_accessibility.push(btn.to_string());
                        false
                    }
                }
                Err(e) => {
                    report.invalid_bindings.push((btn.to_string(), e));
                    false
                }
            };

            let should_write = want_divert || self.diverted_cids.contains(&cid);
            if should_write {
                let res = self.set_divert(cid, want_divert).map(|()| want_divert);
                report.buttons.push((btn.to_string(), res));
            }
        }

        report
    }

    /// Release all tracked diverted buttons back to factory behavior.
    /// Returns per-CID errors for any buttons that failed to restore.
    pub fn release_all_diverts(&mut self) -> Vec<(u16, String)> {
        let cids: Vec<u16> = self.diverted_cids.iter().copied().collect();
        let mut failures = Vec::new();
        for cid in cids {
            if let Err(e) = self.set_divert(cid, false) {
                failures.push((cid, e));
            }
        }
        failures
    }

    pub fn snapshot(&mut self) -> DeviceSnapshot {
        let feature_count = self.list_features().map(|v| v.len()).unwrap_or(0);
        DeviceSnapshot {
            product: self.product.clone(),
            transport: self.transport.clone(),
            product_id: format!("0x{:04X}", self.product_id),
            dev_index: self.dev_index,
            battery: self.get_battery().ok(),
            dpi: self.get_dpi(),
            dpi_capabilities: self.get_dpi_capabilities(),
            haptic_level: self.get_haptic_level(),
            wheel_mode: self.get_wheel_mode(),
            feature_count,
        }
    }

    /// Poll for newly pressed diverted button CIDs (edge-triggered on press, in report order).
    /// Also drains any presses captured while a synchronous HID++ request was in flight.
    pub fn poll_pressed_buttons(&mut self, timeout_ms: i32) -> Result<Vec<u16>, String> {
        if let Some(reason) = self.link_reset_reason.take() {
            return Err(reason);
        }

        if !self.pending_presses.is_empty() {
            return Ok(self.pending_presses.drain(..).collect());
        }

        // Ensure REPROG_CONTROLS_V4 feature index is cached so process_incoming_frame recognizes it.
        let _ = self.resolve_feature(FEATURE_REPROG_CONTROLS_V4)?;

        let mut buf = [0u8; 64];
        let n = self
            .handle
            .read_timeout(&mut buf, timeout_ms)
            .map_err(|e| format!("hid poll: {e}"))?;

        if n > 0 {
            self.process_incoming_frame(&buf[..n]);
        }

        if let Some(reason) = self.link_reset_reason.take() {
            return Err(reason);
        }

        Ok(self.pending_presses.drain(..).collect())
    }
}

impl Drop for Mx4Device {
    fn drop(&mut self) {
        let _ = self.release_all_diverts();
    }
}
