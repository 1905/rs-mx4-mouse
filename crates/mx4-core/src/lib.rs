pub mod actions;
pub mod config;
pub mod hidpp;
pub mod permissions;

pub use actions::{
    ActionSpec, Modifiers, PRESET_ACTIONS, SHORTCUTS_SUPPORTED, action_keycaps,
    display_action_label, execute_action, open_app_command, parse_action,
};
pub use config::{
    ButtonConfig, Mx4Config, WheelMode, build_launch_agent_plist, launch_agent_path,
    sync_launch_agent, xml_escape,
};
pub use hidpp::{
    ApplyReport, BatteryInfo, BatteryState, CID_BACK, CID_FORWARD, CID_GESTURE, CID_HAPTIC,
    CID_MIDDLE, CID_SMART_SHIFT, ControlInfo, DeviceSnapshot, DpiCapabilities,
    FEATURE_ADJUSTABLE_DPI, FEATURE_FORCE_SENSING, FEATURE_HAPTIC, FEATURE_HIRES_WHEEL,
    FEATURE_REPROG_CONTROLS_V4, FEATURE_ROOT, FEATURE_SET, FEATURE_SMART_SHIFT_ENHANCED,
    FEATURE_UNIFIED_BATTERY, FeatureEntry, HAPTIC_WAVEFORMS, HIDPP_BLUETOOTH_DEV_INDEX,
    HIDPP_LONG_LEN, HIDPP_LONG_REPORT_ID, HIDPP_SHORT_LEN, HIDPP_SHORT_REPORT_ID, HidDeviceSummary,
    HidppReportCaps, LOGITECH_VENDOR_ID, Mx4Device, PID_MX_MASTER_4, cid_by_name, cid_label,
    decode_battery_status, decode_diverted_buttons_event, decode_hidpp_error,
    decode_unified_battery, encode_get_feature, encode_get_feature_long, encode_set_cid_reporting,
    list_logitech_devices, matches_dev_index, name_by_cid, parse_dpi_list, parse_hidpp_report_caps,
    process_diverted_frame, waveform_by_name,
};
pub use permissions::{
    PermissionStatus, check_permissions, open_accessibility_settings,
    open_input_monitoring_settings,
};

#[cfg(test)]
mod tests {
    use std::collections::{HashSet, VecDeque};
    use std::path::Path;

    use super::*;

    #[test]
    fn get_feature_frame_matches_hidpp_wire_bytes() {
        let frame = encode_get_feature(HIDPP_BLUETOOTH_DEV_INDEX, 0x0A, FEATURE_REPROG_CONTROLS_V4);
        assert_eq!(frame, [0x10, 0xFF, 0x00, 0x0A, 0x1B, 0x04, 0x00]);

        let long =
            encode_get_feature_long(HIDPP_BLUETOOTH_DEV_INDEX, 0x0A, FEATURE_REPROG_CONTROLS_V4);
        assert_eq!(&long[..7], &[0x11, 0xFF, 0x00, 0x0A, 0x1B, 0x04, 0x00]);
        assert!(long[7..].iter().all(|&b| b == 0));
    }

    #[test]
    fn report_descriptor_detects_long_only_bluetooth_interface() {
        // Minimal HID descriptor containing only Report ID 0x11 (Global item 0x85 0x11)
        let desc = [0x06, 0x43, 0xFF, 0x0A, 0x02, 0x02, 0xA1, 0x01, 0x85, 0x11, 0xC0];
        let caps = parse_hidpp_report_caps(&desc);
        assert!(!caps.supports_short);
        assert!(caps.supports_long);

        // Descriptor with both 0x10 and 0x11
        let both = [0x85, 0x10, 0x85, 0x11];
        let caps_both = parse_hidpp_report_caps(&both);
        assert!(caps_both.supports_short);
        assert!(caps_both.supports_long);
    }

    #[test]
    fn bluetooth_matches_dev_index_00_and_ff_while_bolt_is_exact() {
        assert!(matches_dev_index(0xFF, true, 0xFF));
        assert!(matches_dev_index(0xFF, true, 0x00));
        assert!(!matches_dev_index(0xFF, true, 0x02));

        assert!(matches_dev_index(0x02, false, 0x02));
        assert!(!matches_dev_index(0x02, false, 0x00));
        assert!(!matches_dev_index(0x02, false, 0xFF));
    }

    #[test]
    fn error_decoder_handles_0x8f_and_requires_full_func_sw_match() {
        let err_20 = [0x11, 0x00, 0xFF, 0x0D, 0x3A, 0x05, 0x00];
        assert!(decode_hidpp_error(&err_20, 0xFF, true, 0x0D, 0x3A).is_some());
        // Different function nibble with same sw_id must NOT match
        assert!(decode_hidpp_error(&err_20, 0xFF, true, 0x0D, 0x1A).is_none());

        let err_10 = [0x10, 0x02, 0x8F, 0x00, 0x0A, 0x09, 0x00];
        assert!(decode_hidpp_error(&err_10, 0x02, false, 0x00, 0x0A).is_some());
        assert!(decode_hidpp_error(&err_10, 0x01, false, 0x00, 0x0A).is_none());
    }

    #[test]
    fn divert_back_button_never_sets_persist_bit() {
        let frame = encode_set_cid_reporting(HIDPP_BLUETOOTH_DEV_INDEX, 0x0D, 0x0A, CID_BACK, true);
        assert_eq!(
            &frame[..8],
            &[0x11, 0xFF, 0x0D, 0x3A, 0x00, 0x53, 0x03, 0x00]
        );
        assert_eq!(frame[6] & 0x0C, 0);
        assert!(frame[8..].iter().all(|&b| b == 0));
    }

    #[test]
    fn undivert_clears_divert_flag_with_dvalid() {
        let frame =
            encode_set_cid_reporting(HIDPP_BLUETOOTH_DEV_INDEX, 0x0D, 0x0A, CID_HAPTIC, false);
        assert_eq!(
            &frame[..8],
            &[0x11, 0xFF, 0x0D, 0x3A, 0x01, 0xA0, 0x02, 0x00]
        );
    }

    #[test]
    fn decode_diverted_event_preserves_order_and_rejects_nonzero_sw_id() {
        let mut frame = [0u8; HIDPP_LONG_LEN];
        frame[..12].copy_from_slice(&[
            0x11, 0x00, 0x0D, 0x00, 0x01, 0xA0, 0x00, 0x53, 0x00, 0x00, 0x00, 0x00,
        ]);
        // Trailing bytes past the 4 CID slots (bytes 12..20) must be ignored
        frame[12] = 0x00;
        frame[13] = 0x56;
        assert_eq!(
            decode_diverted_buttons_event(&frame),
            vec![CID_HAPTIC, CID_BACK]
        );

        let mut last = HashSet::new();
        let mut queue = VecDeque::new();
        assert!(process_diverted_frame(
            &frame, 0x0D, 0xFF, true, &mut last, &mut queue
        ));
        assert_eq!(queue.into_iter().collect::<Vec<_>>(), vec![CID_HAPTIC, CID_BACK]);

        // Function-0 reply with nonzero sw_id (0x0A) must NOT corrupt button state
        let mut fn0_reply = [0u8; HIDPP_LONG_LEN];
        fn0_reply[..6].copy_from_slice(&[0x11, 0xFF, 0x0D, 0x0A, 0x09, 0x00]);
        let mut queue2 = VecDeque::new();
        assert!(!process_diverted_frame(
            &fn0_reply, 0x0D, 0xFF, true, &mut last, &mut queue2
        ));
        assert!(last.contains(&CID_BACK));
        assert!(queue2.is_empty());
    }

    #[test]
    fn unified_battery_handles_coarse_level_and_full_not_charging() {
        // Coarse-only device (caps bit 1 == 0), Good (0x04), Charge complete (3)
        let info = decode_unified_battery(Some(0x00), &[0x00, 0x04, 0x03]).unwrap();
        assert_eq!(info.percent, None);
        assert_eq!(info.coarse_level.as_deref(), Some("Good"));
        assert_eq!(info.state, BatteryState::Full);
        assert!(!info.charging);
        assert_eq!(info.display_short(), "Good");

        // Exact SOC device (caps bit 1 == 1), 85%, Charging (1)
        let info2 = decode_unified_battery(Some(0x02), &[85, 0x04, 0x01]).unwrap();
        assert_eq!(info2.percent, Some(85));
        assert_eq!(info2.state, BatteryState::Charging);
        assert!(info2.charging);
        assert_eq!(info2.display_short(), "⚡ 85%");
    }

    #[test]
    fn dpi_list_parses_mx4_range_200_to_8000_step_50() {
        // sensor 0, min=200 (0x00C8), step=50 (0xE032), max=8000 (0x1F40), terminator 0x0000
        let resp = [0x00, 0x00, 0xC8, 0xE0, 0x32, 0x1F, 0x40, 0x00, 0x00];
        let caps = parse_dpi_list(&resp).unwrap();
        assert_eq!(
            caps,
            DpiCapabilities::Range {
                min: 200,
                max: 8000,
                step: 50
            }
        );
        assert!(caps.contains(200));
        assert!(caps.contains(1600));
        assert!(caps.contains(8000));
        assert!(!caps.contains(225));
        assert!(!caps.contains(150));
    }

    #[test]
    fn action_parser_handles_shortcuts_aliases_and_trimmed_system() {
        assert_eq!(parse_action("  system  ").unwrap(), ActionSpec::System);
        assert!(!parse_action(" system ").unwrap().requires_divert());
        assert_eq!(
            parse_action("cmd+[").unwrap(),
            ActionSpec::Shortcut {
                keycode: 0x21,
                modifiers: Modifiers {
                    cmd: true,
                    ..Default::default()
                }
            }
        );
        assert!(parse_action("cmd+[").unwrap().requires_accessibility());
        assert_eq!(
            parse_action("mission-control").unwrap(),
            ActionSpec::Shortcut {
                keycode: 0x7E,
                modifiers: Modifiers {
                    ctrl: true,
                    ..Default::default()
                }
            }
        );
        let open = parse_action("open:Terminal").unwrap();
        assert_eq!(open, ActionSpec::OpenApp("Terminal".to_string()));
        assert!(!open.requires_accessibility());
        assert!(open.requires_divert());
    }

    #[test]
    fn open_app_uses_platform_launcher() {
        let cmd = open_app_command("Google Chrome");
        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let program = cmd.get_program().to_string_lossy().into_owned();
        if cfg!(target_os = "macos") {
            assert_eq!(program, "open");
            assert_eq!(args, ["-a", "Google Chrome"]);
        } else if cfg!(windows) {
            assert_eq!(program, "cmd");
            assert_eq!(args, ["/C", "start", "", "Google Chrome"]);
        } else {
            assert_eq!(program, "xdg-open");
            assert_eq!(args, ["Google Chrome"]);
        }
    }

    #[test]
    fn shortcuts_are_macos_only() {
        assert_eq!(SHORTCUTS_SUPPORTED, cfg!(target_os = "macos"));
        if !SHORTCUTS_SUPPORTED {
            let err = execute_action("cmd+c").unwrap_err();
            assert!(err.contains("only supported on macOS"), "{err}");
        }
    }

    #[test]
    fn config_load_propagates_malformed_toml_and_preserves_file() {
        let tmp = std::env::temp_dir().join(format!("rs-mx4-test-bad-{}.toml", std::process::id()));
        let bad = "dpi = [not valid toml";
        std::fs::write(&tmp, bad).unwrap();
        assert!(Mx4Config::load(&tmp).is_err());
        // ensure_exists must not overwrite existing file
        Mx4Config::default().ensure_exists(&tmp).unwrap();
        assert_eq!(std::fs::read_to_string(&tmp).unwrap(), bad);
        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn launch_agent_plist_escapes_xml_and_includes_custom_config() {
        let plist = build_launch_agent_plist(
            Path::new("/Applications/R&D/RMX4.app/Contents/MacOS/rs-mx4"),
            Some(Path::new("/tmp/a&b/custom.toml")),
        );
        assert!(plist.contains("/Applications/R&amp;D/RMX4.app/Contents/MacOS/rs-mx4"));
        assert!(plist.contains("<string>--config</string>"));
        assert!(plist.contains("<string>/tmp/a&amp;b/custom.toml</string>"));
        assert!(!plist.contains("<string>gui</string>"));
    }

    #[test]
    fn config_roundtrip_toml() {
        let cfg = Mx4Config::default();
        let encoded = toml::to_string_pretty(&cfg).unwrap();
        let decoded: Mx4Config = toml::from_str(&encoded).unwrap();
        assert_eq!(cfg, decoded);
    }
}
