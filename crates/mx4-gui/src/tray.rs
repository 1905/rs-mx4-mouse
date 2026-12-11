#![allow(unexpected_cfgs)]
//! Native macOS menu bar (`NSStatusItem`) with custom Retina mouse silhouette icon
//! and live green connection indicator via Cocoa/ObjC.

use std::sync::atomic::{AtomicBool, Ordering};

static TRAY_CLICKED: AtomicBool = AtomicBool::new(false);

/// Returns `true` once per tray icon click so the app-level event loop can reopen/focus settings.
pub fn take_tray_clicked() -> bool {
    TRAY_CLICKED.swap(false, Ordering::SeqCst)
}

#[cfg(target_os = "macos")]
mod imp {
    use std::ffi::c_void;
    use std::sync::{Once, atomic::Ordering};

    use cocoa::base::{BOOL, NO, YES, id, nil};
    use cocoa::foundation::{NSData, NSSize, NSString};
    use objc::declare::ClassDecl;
    use objc::runtime::{Class, Object, Sel};
    use objc::{class, msg_send, sel, sel_impl};

    use super::TRAY_CLICKED;

    pub struct TrayController {
        status_item: id,
        target: id,
        last_connected: Option<bool>,
        last_dark: Option<bool>,
        last_tip: Option<String>,
    }

    impl TrayController {
        pub fn install() -> Self {
            unsafe {
                let status_bar: id = msg_send![class!(NSStatusBar), systemStatusBar];
                let status_item: id = msg_send![status_bar, statusItemWithLength: -1.0_f64];
                let _: id = msg_send![status_item, retain];

                let target = create_click_target();
                let button: id = msg_send![status_item, button];
                if button != nil {
                    let _: () = msg_send![button, setTarget: target];
                    let _: () = msg_send![button, setAction: sel!(trayClicked:)];
                }

                let mut ctrl = Self {
                    status_item,
                    target,
                    last_connected: None,
                    last_dark: None,
                    last_tip: None,
                };
                ctrl.set_status(false, None);
                ctrl
            }
        }

        pub fn set_status(&mut self, connected: bool, battery_label: Option<&str>) {
            unsafe {
                let button: id = msg_send![self.status_item, button];
                if button == nil {
                    return;
                }
                let is_dark = is_button_dark_appearance(button);
                if self.last_connected != Some(connected) || self.last_dark != Some(is_dark) {
                    self.last_connected = Some(connected);
                    self.last_dark = Some(is_dark);

                    let png = render_mouse_tray_png(connected, is_dark);
                    let data: id = NSData::dataWithBytes_length_(
                        nil,
                        png.as_ptr() as *const c_void,
                        png.len() as u64,
                    );
                    let image: id = msg_send![class!(NSImage), alloc];
                    let image: id = msg_send![image, initWithData: data];
                    if image != nil {
                        let _: () = msg_send![image, setSize: NSSize::new(18.0, 18.0)];
                        let template: BOOL = if connected { NO } else { YES };
                        let _: () = msg_send![image, setTemplate: template];
                        let _: () = msg_send![button, setImage: image];
                        let _: () = msg_send![image, release];
                    }
                }

                let tip = match (connected, battery_label) {
                    (true, Some(lbl)) => format!("RMX4 — MX Master 4 ({lbl})"),
                    (true, None) => "RMX4 — MX Master 4 connected".to_string(),
                    (false, _) => "RMX4 — Searching for MX Master 4".to_string(),
                };
                if self.last_tip.as_deref() != Some(tip.as_str()) {
                    let ns_tip: id = NSString::alloc(nil).init_str(&tip);
                    let _: () = msg_send![button, setToolTip: ns_tip];
                    let _: () = msg_send![ns_tip, release];
                    self.last_tip = Some(tip);
                }
            }
        }
    }

    impl Drop for TrayController {
        fn drop(&mut self) {
            unsafe {
                if self.status_item != nil {
                    let button: id = msg_send![self.status_item, button];
                    if button != nil {
                        let _: () = msg_send![button, setTarget: nil];
                        let null_sel: Sel = std::mem::zeroed();
                        let _: () = msg_send![button, setAction: null_sel];
                    }
                    let status_bar: id = msg_send![class!(NSStatusBar), systemStatusBar];
                    let _: () = msg_send![status_bar, removeStatusItem: self.status_item];
                    let _: () = msg_send![self.status_item, release];
                    self.status_item = nil;
                }
                if self.target != nil {
                    let _: () = msg_send![self.target, release];
                    self.target = nil;
                }
            }
        }
    }

    unsafe fn is_button_dark_appearance(button: id) -> bool {
        unsafe {
            let appearance: id = msg_send![button, effectiveAppearance];
            if appearance == nil {
                return true;
            }
            let name: id = msg_send![appearance, name];
            if name == nil {
                return true;
            }
            let utf8: *const i8 = msg_send![name, UTF8String];
            if utf8.is_null() {
                return true;
            }
            std::ffi::CStr::from_ptr(utf8)
                .to_string_lossy()
                .contains("Dark")
        }
    }

    static REGISTER_TARGET: Once = Once::new();

    unsafe fn create_click_target() -> id {
        unsafe {
            REGISTER_TARGET.call_once(|| {
                let superclass = class!(NSObject);
                if let Some(mut decl) = ClassDecl::new("Mx4TrayTarget", superclass) {
                    extern "C" fn tray_clicked(_this: &Object, _cmd: Sel, _sender: id) {
                        TRAY_CLICKED.store(true, Ordering::SeqCst);
                        unsafe {
                            let app: id = msg_send![class!(NSApplication), sharedApplication];
                            let _: () = msg_send![app, activateIgnoringOtherApps: YES];
                        }
                    }
                    decl.add_method(
                        sel!(trayClicked:),
                        tray_clicked as extern "C" fn(&Object, Sel, id),
                    );
                    decl.register();
                }
            });
            let cls = Class::get("Mx4TrayTarget").expect("Mx4TrayTarget registered");
            let obj: id = msg_send![cls, alloc];
            let obj: id = msg_send![obj, init];
            obj
        }
    }

    /// 36x36 (@2x Retina) clean geometric mouse silhouette with optional live emerald dot.
    fn render_mouse_tray_png(connected: bool, is_dark_menubar: bool) -> Vec<u8> {
        const W: usize = 36;
        const H: usize = 36;
        let mut rgba = vec![0u8; W * H * 4];

        let fg: [f32; 3] = if !connected {
            [0.0, 0.0, 0.0]
        } else if is_dark_menubar {
            [244.0, 246.0, 250.0]
        } else {
            [28.0, 32.0, 38.0]
        };

        for y in 0..H {
            for x in 0..W {
                let (mut ar, mut ag, mut ab, mut aa) = (0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32);
                for sy in 0..4 {
                    for sx in 0..4 {
                        let px = x as f32 + (sx as f32 + 0.5) * 0.25;
                        let py = y as f32 + (sy as f32 + 0.5) * 0.25;

                        // Rounded pill mouse outline centered at (16.5, 18.5)
                        let d_outer = sd_rounded_box(px, py, 16.5, 18.5, 9.2, 13.5, 8.8);
                        let d_inner = sd_rounded_box(px, py, 16.5, 18.5, 6.4, 10.7, 6.0);
                        let on_shell = d_outer <= 0.0 && d_inner >= 0.0;
                        // Scroll wheel pill inside top half
                        let on_wheel = sd_rounded_box(px, py, 16.5, 13.2, 1.5, 3.4, 1.4) <= 0.0;

                        let (mut pr, mut pg, mut pb, mut pa) = (0.0, 0.0, 0.0, 0.0);
                        if on_shell || on_wheel {
                            pr = fg[0];
                            pg = fg[1];
                            pb = fg[2];
                            pa = 1.0;
                        }

                        if connected {
                            let dx = px - 28.5;
                            let dy = py - 8.5;
                            let dist = (dx * dx + dy * dy).sqrt();
                            if dist <= 4.6 {
                                pr = 52.0;
                                pg = 211.0;
                                pb = 106.0;
                                pa = 1.0;
                            } else if dist <= 6.8 {
                                pr = 0.0;
                                pg = 0.0;
                                pb = 0.0;
                                pa = 0.0;
                            }
                        }

                        ar += pr * pa;
                        ag += pg * pa;
                        ab += pb * pa;
                        aa += pa;
                    }
                }
                let idx = (y * W + x) * 4;
                if aa > 0.0 {
                    rgba[idx] = (ar / aa).clamp(0.0, 255.0) as u8;
                    rgba[idx + 1] = (ag / aa).clamp(0.0, 255.0) as u8;
                    rgba[idx + 2] = (ab / aa).clamp(0.0, 255.0) as u8;
                    rgba[idx + 3] = ((aa / 16.0) * 255.0).clamp(0.0, 255.0) as u8;
                }
            }
        }
        encode_uncompressed_png(W as u32, H as u32, &rgba)
    }

    fn sd_rounded_box(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, r: f32) -> f32 {
        let qx = (px - cx).abs() - (hx - r);
        let qy = (py - cy).abs() - (hy - r);
        let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
        outside + qx.max(qy).min(0.0) - r
    }

    fn encode_uncompressed_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
        let mut raw = Vec::with_capacity(height as usize * (1 + width as usize * 4));
        for row in 0..height as usize {
            raw.push(0); // filter type 0 (None)
            let start = row * width as usize * 4;
            raw.extend_from_slice(&rgba[start..start + width as usize * 4]);
        }

        // Minimal valid zlib stream using uncompressed DEFLATE stored blocks (no extra dep).
        let mut zlib = Vec::with_capacity(raw.len() + 32);
        zlib.push(0x78);
        zlib.push(0x01);
        for (i, chunk) in raw.chunks(65535).enumerate() {
            let last = (i + 1) * 65535 >= raw.len();
            zlib.push(if last { 0x01 } else { 0x00 });
            let len = chunk.len() as u16;
            zlib.extend_from_slice(&len.to_le_bytes());
            zlib.extend_from_slice(&(!len).to_le_bytes());
            zlib.extend_from_slice(chunk);
        }
        let adler = adler32(&raw);
        zlib.extend_from_slice(&adler.to_be_bytes());

        let mut png = Vec::new();
        png.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);

        let mut ihdr = Vec::with_capacity(13);
        ihdr.extend_from_slice(&width.to_be_bytes());
        ihdr.extend_from_slice(&height.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
        write_chunk(&mut png, b"IHDR", &ihdr);
        write_chunk(&mut png, b"IDAT", &zlib);
        write_chunk(&mut png, b"IEND", &[]);
        png
    }

    fn write_chunk(dst: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]) {
        dst.extend_from_slice(&(data.len() as u32).to_be_bytes());
        dst.extend_from_slice(tag);
        dst.extend_from_slice(data);
        let mut crc_buf = Vec::with_capacity(4 + data.len());
        crc_buf.extend_from_slice(tag);
        crc_buf.extend_from_slice(data);
        dst.extend_from_slice(&crc32(&crc_buf).to_be_bytes());
    }

    fn adler32(data: &[u8]) -> u32 {
        const MOD: u32 = 65521;
        let (mut a, mut b) = (1u32, 0u32);
        for &byte in data {
            a = (a + byte as u32) % MOD;
            b = (b + a) % MOD;
        }
        (b << 16) | a
    }

    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &byte in data {
            crc ^= byte as u32;
            for _ in 0..8 {
                crc = if crc & 1 != 0 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    pub struct TrayController;
    impl TrayController {
        pub fn install() -> Self {
            Self
        }
        pub fn set_status(&mut self, _connected: bool, _battery_label: Option<&str>) {}
    }
}

pub use imp::TrayController;
