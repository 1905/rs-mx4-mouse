use serde::Serialize;

#[derive(Debug, Clone, Copy, Serialize)]
pub struct PermissionStatus {
    pub accessibility: bool,
    pub input_monitoring: bool,
}

#[cfg(target_os = "macos")]
pub fn check_permissions() -> PermissionStatus {
    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXIsProcessTrusted() -> bool;
    }

    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOHIDCheckAccess(request_type: u32) -> u32;
    }

    // kIOHIDRequestTypeListenEvent = 1; kIOHIDAccessTypeGranted = 0
    const K_IOHID_REQUEST_TYPE_LISTEN_EVENT: u32 = 1;
    const K_IOHID_ACCESS_TYPE_GRANTED: u32 = 0;

    let accessibility = unsafe { AXIsProcessTrusted() };
    let input_monitoring =
        unsafe { IOHIDCheckAccess(K_IOHID_REQUEST_TYPE_LISTEN_EVENT) == K_IOHID_ACCESS_TYPE_GRANTED };

    PermissionStatus {
        accessibility,
        input_monitoring,
    }
}

/// Linux and Windows have no per-app Input Monitoring / Accessibility gate.
/// Linux HID access is granted by the udev rule (`packaging/99-rs-mx4.rules`) instead.
#[cfg(not(target_os = "macos"))]
pub fn check_permissions() -> PermissionStatus {
    PermissionStatus {
        accessibility: true,
        input_monitoring: true,
    }
}

/// Open System Settings → Privacy & Security → Accessibility (macOS only; no-op elsewhere).
pub fn open_accessibility_settings() {
    #[cfg(target_os = "macos")]
    open_system_settings_pane("Privacy_Accessibility");
}

/// Open System Settings → Privacy & Security → Input Monitoring (macOS only; no-op elsewhere).
pub fn open_input_monitoring_settings() {
    #[cfg(target_os = "macos")]
    open_system_settings_pane("Privacy_ListenEvent");
}

#[cfg(target_os = "macos")]
fn open_system_settings_pane(anchor: &str) {
    let _ = std::process::Command::new("open")
        .arg(format!(
            "x-apple.systempreferences:com.apple.preference.security?{anchor}"
        ))
        .spawn();
}
