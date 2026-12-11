use serde::Serialize;

#[derive(Debug, Clone, Copy, Serialize)]
pub struct PermissionStatus {
    pub accessibility: bool,
    pub input_monitoring: bool,
}

#[cfg(target_os = "macos")]
const K_IOHID_REQUEST_TYPE_LISTEN_EVENT: u32 = 1;
#[cfg(target_os = "macos")]
const K_IOHID_ACCESS_TYPE_GRANTED: u32 = 0;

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

    let accessibility = unsafe { AXIsProcessTrusted() };
    let input_monitoring =
        unsafe { IOHIDCheckAccess(K_IOHID_REQUEST_TYPE_LISTEN_EVENT) == K_IOHID_ACCESS_TYPE_GRANTED };

    PermissionStatus {
        accessibility,
        input_monitoring,
    }
}

/// Linux and Windows have no per-app Input Monitoring / Accessibility gate.
/// Linux HID access is granted by the udev rule (`packaging/70-rs-mx4.rules`) instead.
#[cfg(not(target_os = "macos"))]
pub fn check_permissions() -> PermissionStatus {
    PermissionStatus {
        accessibility: true,
        input_monitoring: true,
    }
}

/// Prompt macOS to register this app in Accessibility TCC and open System Settings → Accessibility.
pub fn open_accessibility_settings() {
    #[cfg(target_os = "macos")]
    {
        request_accessibility_access();
        open_system_settings_pane("Privacy_Accessibility");
    }
}

/// Prompt macOS to register this app in Input Monitoring TCC and open System Settings → Input Monitoring.
pub fn open_input_monitoring_settings() {
    #[cfg(target_os = "macos")]
    {
        request_input_monitoring_access();
        open_system_settings_pane("Privacy_ListenEvent");
    }
}

#[cfg(target_os = "macos")]
fn request_input_monitoring_access() {
    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOHIDRequestAccess(request_type: u32) -> bool;
    }

    // Registers the app bundle in System Settings → Privacy & Security → Input Monitoring
    // and presents the macOS authorization prompt if not yet decided.
    unsafe {
        let _ = IOHIDRequestAccess(K_IOHID_REQUEST_TYPE_LISTEN_EVENT);
    }
}

#[cfg(target_os = "macos")]
fn request_accessibility_access() {
    use std::ffi::c_void;

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        static kAXTrustedCheckOptionPrompt: *const c_void;
        fn AXIsProcessTrustedWithOptions(options: *const c_void) -> bool;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFBooleanTrue: *const c_void;
        static kCFTypeDictionaryKeyCallBacks: c_void;
        static kCFTypeDictionaryValueCallBacks: c_void;
        fn CFDictionaryCreate(
            allocator: *const c_void,
            keys: *const *const c_void,
            values: *const *const c_void,
            num_values: isize,
            key_callbacks: *const c_void,
            value_callbacks: *const c_void,
        ) -> *const c_void;
        fn CFRelease(cf: *const c_void);
    }

    unsafe {
        let keys = [kAXTrustedCheckOptionPrompt];
        let values = [kCFBooleanTrue];
        let dict = CFDictionaryCreate(
            std::ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            1,
            &kCFTypeDictionaryKeyCallBacks as *const c_void,
            &kCFTypeDictionaryValueCallBacks as *const c_void,
        );
        if !dict.is_null() {
            let _ = AXIsProcessTrustedWithOptions(dict);
            CFRelease(dict);
        }
    }
}

#[cfg(target_os = "macos")]
fn open_system_settings_pane(anchor: &str) {
    let _ = std::process::Command::new("open")
        .arg(format!(
            "x-apple.systempreferences:com.apple.preference.security?{anchor}"
        ))
        .spawn();
}
