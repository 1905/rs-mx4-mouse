mod tray;
mod worker;

use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

use gpui::{
    App, Application, Bounds, Context, FontWeight, Global, KeyBinding, TitlebarOptions, Window,
    WindowBounds, WindowOptions, actions, div, point, prelude::*, px, rgb, rgba, size,
};
use mx4_core::{
    Mx4Config, PRESET_ACTIONS, PermissionStatus, WheelMode, action_keycaps, check_permissions,
    display_action_label, open_accessibility_settings, open_input_monitoring_settings,
    sync_launch_agent,
};
use tray::{TrayController, take_tray_clicked};
use worker::{HidWorker, LiveState, WorkerCmd};

actions!(mx4_app, [Quit, CloseWindow]);

const BUTTON_META: &[(&str, &str)] = &[
    ("back", "Back"),
    ("forward", "Forward"),
    ("gesture", "Gesture Button"),
    ("haptic", "Haptic Thumb"),
    ("smart-shift", "Smart Shift"),
    ("middle", "Middle Click"),
];

const DPI_PRESETS: &[u16] = &[800, 1200, 1600, 2400, 4000];
const HAPTIC_PRESETS: &[(&str, u8)] = &[("Off", 0), ("Low", 25), ("Med", 50), ("High", 75)];

/// App-level runtime kept alive when the settings window is closed so menu-bar remapping continues.
struct AppRuntime {
    tray: Option<TrayController>,
    worker: Option<HidWorker>,
    config_path: PathBuf,
    initial_config_error: Option<String>,
    preview_perms_banner: bool,
}

impl Global for AppRuntime {}

impl AppRuntime {
    fn shutdown(&mut self) {
        if let Some(mut worker) = self.worker.take() {
            worker.shutdown();
        }
        let _ = self.tray.take();
    }
}

struct Mx4View {
    config_path: PathBuf,
    config: Mx4Config,
    config_load_error: Option<String>,
    live: LiveState,
    perms: PermissionStatus,
    preview_perms_banner: bool,
    selected: usize,
    picker_open: bool,
    status_toast: Option<String>,
    last_seen_event_seq: u64,
}

impl Mx4View {
    fn new(cx: &mut Context<Self>) -> Self {
        let (config_path, initial_config_error, live, preview_perms_banner) = {
            let rt = cx.global::<AppRuntime>();
            let snap = rt
                .worker
                .as_ref()
                .map(HidWorker::snapshot)
                .unwrap_or_else(LiveState::disconnected);
            (
                rt.config_path.clone(),
                rt.initial_config_error.clone(),
                snap,
                rt.preview_perms_banner,
            )
        };

        let (config, config_load_error) = match Mx4Config::load(&config_path) {
            Ok(cfg) => (cfg, None),
            Err(e) => (Mx4Config::default(), Some(initial_config_error.unwrap_or(e))),
        };
        let perms = check_permissions();
        let last_seen_event_seq = live.event_seq;

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let ok = this.update(cx, |view, cx| {
                    view.sync_from_worker(cx);
                });
                if ok.is_err() {
                    break;
                }
            }
        })
        .detach();

        Self {
            config_path,
            config,
            config_load_error,
            live,
            perms,
            preview_perms_banner,
            selected: 0,
            picker_open: false,
            status_toast: None,
            last_seen_event_seq,
        }
    }

    fn sync_from_worker(&mut self, cx: &mut Context<Self>) {
        let snap = cx
            .global::<AppRuntime>()
            .worker
            .as_ref()
            .map(HidWorker::snapshot)
            .unwrap_or_else(LiveState::disconnected);
        let perms = check_permissions();

        let new_worker_event = snap.event_seq != self.last_seen_event_seq;
        let changed = snap.connected != self.live.connected
            || snap.product != self.live.product
            || snap.transport != self.live.transport
            || snap.battery != self.live.battery
            || snap.hw_dpi != self.live.hw_dpi
            || snap.hw_haptic_level != self.live.hw_haptic_level
            || snap.hw_wheel_mode != self.live.hw_wheel_mode
            || snap.last_button != self.live.last_button
            || snap.last_event_note != self.live.last_event_note
            || new_worker_event
            || perms.accessibility != self.perms.accessibility
            || perms.input_monitoring != self.perms.input_monitoring;

        if let Some(ref btn) = snap.last_button {
            if Some(btn) != self.live.last_button.as_ref() {
                if let Some(idx) = BUTTON_META.iter().position(|(id, _)| id == &btn.as_str()) {
                    self.selected = idx;
                }
            }
        }

        // Let newer worker results/errors take precedence over older local UI toasts.
        if new_worker_event {
            self.last_seen_event_seq = snap.event_seq;
            self.status_toast = None;
        }

        self.live = snap;
        self.perms = perms;

        if changed {
            cx.notify();
        }
    }

    fn send_worker(&self, cmd: WorkerCmd, cx: &App) {
        if let Some(worker) = cx.global::<AppRuntime>().worker.as_ref() {
            worker.send(cmd);
        }
    }

    /// Reload latest on-disk `config.toml` under lock, apply a single-field edit,
    /// atomically persist, and forward the updated config to the HID++ worker.
    fn update_config_field<F>(&mut self, toast: String, cx: &mut Context<Self>, mutate: F)
    where
        F: FnOnce(&mut Mx4Config) -> Result<(), String>,
    {
        match Mx4Config::update(&self.config_path, mutate) {
            Ok(updated) => {
                self.config = updated.clone();
                self.config_load_error = None;
                self.status_toast = Some(toast);
                self.send_worker(WorkerCmd::ApplyConfig(updated), cx);
            }
            Err(e) => {
                self.status_toast = Some(format!("Config not saved: {e}"));
            }
        }
        cx.notify();
    }

    fn set_selected_action(&mut self, action: &str, cx: &mut Context<Self>) {
        if let Some(&(btn_id, _)) = BUTTON_META.get(self.selected) {
            let act_owned = action.to_string();
            self.picker_open = false;
            self.update_config_field(format!("{btn_id} → {action}"), cx, |cfg| {
                cfg.buttons.set(btn_id, act_owned)
            });
        }
    }
}

impl Render for Mx4View {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self.selected;
        let picker_open = self.picker_open;
        let connected = self.live.connected;
        let battery = self.live.battery.clone();
        // Prefer confirmed hardware state when connected, falling back to saved config.
        let active_dpi = if connected {
            self.live.hw_dpi.unwrap_or(self.config.dpi)
        } else {
            self.config.dpi
        };
        let active_haptic = if connected {
            self.live.hw_haptic_level.unwrap_or(self.config.haptic_level)
        } else {
            self.config.haptic_level
        };
        let active_wheel = if connected {
            self.live.hw_wheel_mode.unwrap_or(self.config.wheel_mode)
        } else {
            self.config.wheel_mode
        };
        let autostart = self.config.autostart;
        let config_path_open = self.config_path.clone();
        let missing_acc = self.preview_perms_banner || !self.perms.accessibility;
        let missing_hid = self.preview_perms_banner || !self.perms.input_monitoring;
        let needs_perms = missing_acc || missing_hid;

        let bat_color = if !connected {
            rgb(0x6E737B)
        } else if battery.as_ref().is_some_and(mx4_core::BatteryInfo::is_low) {
            rgb(0xFF5F56)
        } else {
            rgb(0x3AD26A)
        };

        let bat_text = if !connected {
            "Offline".to_string()
        } else if let Some(b) = &battery {
            b.display_short()
        } else {
            "HID++".to_string()
        };

        let root = div()
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .bg(rgb(0x1E2024))
            .text_color(rgb(0xF0F1F2))
            .px(px(18.))
            .pt(px(34.))
            .pb(px(14.))
            .gap(px(10.))
            // Header: MX Master 4 · Bluetooth · ● 85% + Reconnect
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_baseline()
                            .gap(px(8.))
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(15.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(self.live.product.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .text_color(rgb(0x9DA2A8))
                                    .child(self.live.transport.clone()),
                            ),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(5.))
                                    .child(div().w(px(7.)).h(px(7.)).rounded(px(99.)).bg(bat_color))
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .text_color(rgb(0xC2C6CC))
                                            .child(bat_text),
                                    ),
                            )
                            .child(
                                div()
                                    .id("reconnect-btn")
                                    .px(px(7.))
                                    .py(px(2.))
                                    .rounded(px(5.))
                                    .bg(rgb(0x2D3036))
                                    .border_1()
                                    .border_color(rgb(0x3F434B))
                                    .text_size(px(11.))
                                    .text_color(rgb(0xC8CCD2))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.send_worker(WorkerCmd::Reconnect, cx);
                                        this.status_toast = Some("Scanning HID++…".to_string());
                                        cx.notify();
                                    }))
                                    .child("↻"),
                            ),
                    ),
            );

        // Scrollable middle region so banners and the inline preset picker never clip the footer.
        let mut body = div()
            .id("main-body")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(9.));

        // Show non-destructive banner if config.toml failed to parse
        if let Some(cfg_err) = &self.config_load_error {
            body = body.child(
                div()
                    .w_full()
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(7.))
                    .bg(rgba(0x521E1ECC))
                    .border_1()
                    .border_color(rgba(0xC44949AA))
                    .text_size(px(11.))
                    .text_color(rgb(0xFFBFBF))
                    .child(format!("Config parse error (file untouched): {cfg_err}")),
            );
        }

        // Optional macOS permission banner (only shown if missing)
        if needs_perms {
            body = body.child(
                div()
                    .w_full()
                    .overflow_hidden()
                    .px(px(10.))
                    .py(px(8.))
                    .rounded(px(8.))
                    .bg(rgba(0x453512CC))
                    .border_1()
                    .border_color(rgba(0xB88928AA))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(0xF6D58E))
                            .child("Permissions needed"),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.))
                            .when(missing_hid, |el| {
                                el.child(
                                    div()
                                        .id("perm-hid")
                                        .px(px(8.))
                                        .py(px(3.))
                                        .rounded(px(5.))
                                        .bg(rgb(0x634E1E))
                                        .border_1()
                                        .border_color(rgba(0xD4A64488))
                                        .text_size(px(11.))
                                        .text_color(rgb(0xFFF6DE))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            open_input_monitoring_settings();
                                            this.status_toast = Some(
                                                "Requested Input Monitoring — enable RMX4 in System Settings".to_string(),
                                            );
                                            cx.notify();
                                        }))
                                        .child("Input Monitoring"),
                                )
                            })
                            .when(missing_acc, |el| {
                                el.child(
                                    div()
                                        .id("perm-acc")
                                        .px(px(8.))
                                        .py(px(3.))
                                        .rounded(px(5.))
                                        .bg(rgb(0x634E1E))
                                        .border_1()
                                        .border_color(rgba(0xD4A64488))
                                        .text_size(px(11.))
                                        .text_color(rgb(0xFFF6DE))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            open_accessibility_settings();
                                            this.status_toast = Some(
                                                "Requested Accessibility — enable RMX4 in System Settings".to_string(),
                                            );
                                            cx.notify();
                                        }))
                                        .child("Accessibility"),
                                )
                            }),
                    ),
            );
        }

        // Subtitle / live hint
        let hint_text = self
            .status_toast
            .clone()
            .or_else(|| self.live.last_event_note.clone())
            .unwrap_or_else(|| "Click any button below to remap".to_string());
        body = body.child(
            div()
                .text_size(px(11.5))
                .text_color(rgb(0x8D939B))
                .child(hint_text),
        );

        // Button remapper card
        let mut btn_list = div()
            .flex()
            .flex_col()
            .rounded(px(9.))
            .bg(rgb(0x25272C))
            .border_1()
            .border_color(rgb(0x34373E))
            .p(px(4.))
            .gap(px(2.));

        for (idx, &(btn_id, label)) in BUTTON_META.iter().enumerate() {
            let is_sel = idx == selected;
            let action = self
                .config
                .buttons
                .get(btn_id)
                .unwrap_or("system")
                .to_string();
            let is_system = action.trim().eq_ignore_ascii_case("system")
                || action.trim().eq_ignore_ascii_case("none")
                || action.trim().is_empty();

            let right_el = if let Some(caps) = action_keycaps(&action) {
                div()
                    .flex()
                    .flex_row()
                    .gap(px(4.))
                    .children(caps.into_iter().map(|k| {
                        div()
                            .min_w(px(21.))
                            .px(px(5.))
                            .py(px(2.))
                            .rounded(px(4.))
                            .border_1()
                            .border_color(if is_sel {
                                rgba(0xFFFFFF66)
                            } else {
                                rgba(0x52565EFF)
                            })
                            .bg(if is_sel {
                                rgba(0xFFFFFF30)
                            } else {
                                rgba(0x31343BFF)
                            })
                            .text_size(px(11.5))
                            .text_center()
                            .child(k)
                    }))
                    .into_any_element()
            } else {
                div()
                    .text_size(px(12.5))
                    .text_color(if is_system && !is_sel {
                        rgb(0x80868E)
                    } else {
                        rgb(0xF0F1F2)
                    })
                    .child(display_action_label(&action))
                    .into_any_element()
            };

            btn_list = btn_list.child(
                div()
                    .id(("btn-row", idx))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(6.))
                    .bg(if is_sel {
                        rgb(0x2F64E0)
                    } else {
                        rgb(0x25272C)
                    })
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.selected == idx {
                            this.picker_open = !this.picker_open;
                        } else {
                            this.selected = idx;
                            this.picker_open = true;
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(if is_sel {
                                FontWeight::MEDIUM
                            } else {
                                FontWeight::NORMAL
                            })
                            .child(label),
                    )
                    .child(right_el),
            );

            // Inline compact action picker under the selected row when open
            if is_sel && picker_open {
                let current_action = action.trim().to_string();
                btn_list = btn_list.child(
                    div()
                        .px(px(6.))
                        .py(px(6.))
                        .rounded(px(6.))
                        .bg(rgb(0x1C1E22))
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(4.))
                        .children(PRESET_ACTIONS.iter().enumerate().map(|(pi, &(act, title))| {
                            let active = act.eq_ignore_ascii_case(&current_action);
                            div()
                                .id(("preset", pi))
                                .px(px(7.))
                                .py(px(3.))
                                .rounded(px(5.))
                                .bg(if active {
                                    rgb(0x2F64E0)
                                } else {
                                    rgb(0x2B2E34)
                                })
                                .border_1()
                                .border_color(if active {
                                    rgb(0x638DF0)
                                } else {
                                    rgb(0x3C4048)
                                })
                                .text_size(px(11.))
                                .text_color(rgb(0xEAECEF))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.set_selected_action(act, cx);
                                }))
                                .child(title)
                        })),
                );
            }
        }

        body = body.child(btn_list);

        // Hardware Controls Card: DPI + Haptics (0x19B0) + SmartShift Wheel
        let hw_card = div()
            .flex()
            .flex_col()
            .rounded(px(9.))
            .bg(rgb(0x25272C))
            .border_1()
            .border_color(rgb(0x34373E))
            .px(px(12.))
            .py(px(9.))
            .gap(px(8.))
            // DPI row
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(rgb(0xB8BDC4))
                            .child("DPI"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(4.))
                            .children(DPI_PRESETS.iter().enumerate().map(|(i, &val)| {
                                let active = active_dpi == val;
                                div()
                                    .id(("dpi", i))
                                    .px(px(7.))
                                    .py(px(3.))
                                    .rounded(px(5.))
                                    .bg(if active {
                                        rgb(0x2F64E0)
                                    } else {
                                        rgb(0x30333A)
                                    })
                                    .text_size(px(11.5))
                                    .text_color(if active {
                                        rgb(0xFFFFFF)
                                    } else {
                                        rgb(0xC6CBD1)
                                    })
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.update_config_field(
                                            format!("DPI → {val}"),
                                            cx,
                                            |cfg| {
                                                cfg.dpi = val;
                                                Ok(())
                                            },
                                        );
                                    }))
                                    .child(format!("{val}"))
                            })),
                    ),
            )
            // Haptic feedback row (0x19B0)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(rgb(0xB8BDC4))
                            .child("Haptic"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(4.))
                            .children(HAPTIC_PRESETS.iter().enumerate().map(|(i, &(lbl, lvl))| {
                                let active = active_haptic == lvl;
                                div()
                                    .id(("haptic", i))
                                    .px(px(7.))
                                    .py(px(3.))
                                    .rounded(px(5.))
                                    .bg(if active {
                                        rgb(0x2F64E0)
                                    } else {
                                        rgb(0x30333A)
                                    })
                                    .text_size(px(11.5))
                                    .text_color(if active {
                                        rgb(0xFFFFFF)
                                    } else {
                                        rgb(0xC6CBD1)
                                    })
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.update_config_field(
                                            format!("Haptic → {lbl}"),
                                            cx,
                                            |cfg| {
                                                cfg.haptic_level = lvl;
                                                Ok(())
                                            },
                                        );
                                    }))
                                    .child(lbl)
                            }))
                            .child(
                                div()
                                    .id("haptic-test")
                                    .px(px(7.))
                                    .py(px(3.))
                                    .rounded(px(5.))
                                    .bg(if connected {
                                        rgb(0x2B3B31)
                                    } else {
                                        rgb(0x2C2E33)
                                    })
                                    .border_1()
                                    .border_color(if connected {
                                        rgb(0x3D6A4B)
                                    } else {
                                        rgb(0x3D4047)
                                    })
                                    .text_size(px(11.5))
                                    .text_color(if connected {
                                        rgb(0x88E5A2)
                                    } else {
                                        rgb(0x7A8088)
                                    })
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if !this.live.connected {
                                            this.status_toast =
                                                Some("Mouse offline — cannot test haptic".to_string());
                                        } else {
                                            this.status_toast =
                                                Some("Testing haptic (0x19B0)…".to_string());
                                            this.send_worker(WorkerCmd::PlayHaptic(0x02), cx);
                                        }
                                        cx.notify();
                                    }))
                                    .child("Test"),
                            ),
                    ),
            )
            // SmartShift wheel row
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(rgb(0xB8BDC4))
                            .child("Wheel"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(4.))
                            .child(
                                div()
                                    .id("wheel-ratchet")
                                    .px(px(8.))
                                    .py(px(3.))
                                    .rounded(px(5.))
                                    .bg(if active_wheel == WheelMode::Ratchet {
                                        rgb(0x2F64E0)
                                    } else {
                                        rgb(0x30333A)
                                    })
                                    .text_size(px(11.5))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.update_config_field(
                                            "Wheel → Ratchet".to_string(),
                                            cx,
                                            |cfg| {
                                                cfg.wheel_mode = WheelMode::Ratchet;
                                                Ok(())
                                            },
                                        );
                                    }))
                                    .child("Ratchet"),
                            )
                            .child(
                                div()
                                    .id("wheel-free")
                                    .px(px(8.))
                                    .py(px(3.))
                                    .rounded(px(5.))
                                    .bg(if active_wheel == WheelMode::FreeSpin {
                                        rgb(0x2F64E0)
                                    } else {
                                        rgb(0x30333A)
                                    })
                                    .text_size(px(11.5))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.update_config_field(
                                            "Wheel → Free-spin".to_string(),
                                            cx,
                                            |cfg| {
                                                cfg.wheel_mode = WheelMode::FreeSpin;
                                                Ok(())
                                            },
                                        );
                                    }))
                                    .child("Free-spin"),
                            ),
                    ),
            );

        body = body.child(hw_card);

        // Footer: Autostart LaunchAgent toggle + Open config.toml + Quit
        let footer = div()
            .flex_shrink_0()
            .pt(px(9.))
            .border_t_1()
            .border_color(rgb(0x2E3138))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .child(
                div()
                    .id("autostart-toggle")
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        let desired = !this.config.autostart;
                        match sync_launch_agent(desired, Some(&this.config_path)) {
                            Ok(()) => {
                                let label = if desired {
                                    "LaunchAgent enabled"
                                } else {
                                    "LaunchAgent removed"
                                };
                                this.update_config_field(label.to_string(), cx, |cfg| {
                                    cfg.autostart = desired;
                                    Ok(())
                                });
                            }
                            Err(e) => {
                                this.status_toast = Some(format!("Autostart error: {e}"));
                                cx.notify();
                            }
                        }
                    }))
                    .child(
                        div()
                            .w(px(28.))
                            .h(px(16.))
                            .p(px(2.))
                            .rounded(px(99.))
                            .bg(if autostart {
                                rgb(0x30B75B)
                            } else {
                                rgb(0x4E525A)
                            })
                            .flex()
                            .flex_row()
                            .when(autostart, |d| d.justify_end())
                            .when(!autostart, |d| d.justify_start())
                            .items_center()
                            .child(
                                div()
                                    .w(px(12.))
                                    .h(px(12.))
                                    .rounded(px(99.))
                                    .bg(rgb(0xFFFFFF)),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(0x9DA2A8))
                            .child("Launch at login"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .id("open-config")
                            .text_size(px(12.))
                            .text_color(rgb(0x7FA8FF))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                // Only create if missing — never overwrite external edits.
                                if let Err(e) = this.config.ensure_exists(&config_path_open) {
                                    this.status_toast = Some(format!("Open failed: {e}"));
                                    cx.notify();
                                    return;
                                }
                                let _ = std::process::Command::new("open")
                                    .arg(&config_path_open)
                                    .spawn();
                            }))
                            .child("config.toml"),
                    )
                    .child(
                        div()
                            .id("quit-btn")
                            .text_size(px(12.))
                            .text_color(rgb(0x8D939B))
                            .cursor_pointer()
                            .on_click(|_, _, cx| cx.quit())
                            .child("Quit"),
                    ),
            );

        root.child(body).child(footer)
    }
}

fn open_or_focus_settings_window(cx: &mut App) {
    if let Some(existing) = cx.windows().into_iter().next() {
        let _ = existing.update(cx, |_, window, _| {
            window.activate_window();
        });
        cx.activate(true);
        return;
    }

    let bounds = Bounds::centered(None, size(px(420.), px(565.)), cx);
    let _ = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(400.), px(520.))),
            app_id: Some("rs-mx4".to_string()),
            titlebar: Some(TitlebarOptions {
                title: Some("RMX4".into()),
                // Transparent title bar + traffic lights is a macOS look. Linux/Windows keep the
                // native title bar so the window always has visible close/minimize controls.
                appears_transparent: cfg!(target_os = "macos"),
                traffic_light_position: Some(point(px(12.), px(12.))),
            }),
            ..Default::default()
        },
        |_window, cx| cx.new(Mx4View::new),
    );
    cx.activate(true);
}

pub fn run(config_path: PathBuf, screenshot_path: Option<PathBuf>) {
    let signal_quit = Arc::new(AtomicBool::new(false));
    let signal_quit_cb = Arc::clone(&signal_quit);
    if let Err(e) = ctrlc::set_handler(move || {
        signal_quit_cb.store(true, Ordering::SeqCst);
    }) {
        eprintln!("warning: could not install SIGINT/SIGTERM handler: {e}");
    }

    let (initial_cfg, initial_config_error) = match Mx4Config::load(&config_path) {
        Ok(cfg) => (cfg, None),
        Err(e) => {
            eprintln!("warning: {e}");
            (Mx4Config::default(), Some(e))
        }
    };

    let app = Application::new();
    app.on_reopen(open_or_focus_settings_window);
    app.run(move |cx: &mut App| {
        let tray = TrayController::install();
        let worker = HidWorker::spawn(initial_cfg.clone());
        let preview_perms_banner =
            screenshot_path.is_some() && std::env::var_os("RMX4_PREVIEW_PERMS").is_some();
        cx.set_global(AppRuntime {
            tray: Some(tray),
            worker: Some(worker),
            config_path: config_path.clone(),
            initial_config_error: initial_config_error.clone(),
            preview_perms_banner,
        });

        cx.bind_keys([
            // `secondary` = Cmd on macOS, Ctrl on Linux/Windows.
            KeyBinding::new("secondary-q", Quit, None),
            KeyBinding::new("secondary-w", CloseWindow, None),
        ]);
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.on_action(|_: &CloseWindow, cx| {
            if let Some(win) = cx.active_window() {
                let _ = win.update(cx, |_, window, _| window.remove_window());
            }
        });

        // Linux/Windows have no menu-bar tray yet: closing the last window would leave an
        // invisible process holding button diverts, so quit (and release diverts) instead.
        if !cfg!(target_os = "macos") {
            cx.on_window_closed(|cx| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
        }

        // Release all HID++ button diverts and remove NSStatusItem cleanly on Quit / SIGTERM.
        cx.on_app_quit(|cx| {
            cx.global_mut::<AppRuntime>().shutdown();
            async {}
        })
        .detach();

        // Optional self-window screenshot mode (`rs-mx4 gui --screenshot <path>`)
        if let Some(out_path) = screenshot_path.clone() {
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(900))
                    .await;
                let _ = cx.update(|cx| {
                    if let Err(e) = capture_own_window_png(&out_path) {
                        eprintln!("screenshot error: {e}");
                    }
                    cx.quit();
                });
            })
            .detach();
        }

        // App-level loop: keeps menu-bar icon fresh, handles tray clicks to reopen settings,
        // and routes SIGINT/SIGTERM into clean GPUI quit even when all windows are closed.
        let sig_loop = Arc::clone(&signal_quit);
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                let should_quit = sig_loop.load(Ordering::SeqCst);
                let clicked = take_tray_clicked();
                let res = cx.update(|cx| {
                    if should_quit {
                        cx.quit();
                        return;
                    }
                    let rt = cx.global_mut::<AppRuntime>();
                    if let (Some(tray), Some(worker)) = (rt.tray.as_mut(), rt.worker.as_ref()) {
                        let snap = worker.snapshot();
                        let bat_lbl = snap.battery.as_ref().map(mx4_core::BatteryInfo::display_short);
                        tray.set_status(snap.connected, bat_lbl.as_deref());
                    }
                    if clicked {
                        open_or_focus_settings_window(cx);
                    }
                });
                if res.is_err() || should_quit {
                    break;
                }
            }
        })
        .detach();

        open_or_focus_settings_window(cx);
    });
}

#[cfg(target_os = "macos")]
#[allow(unexpected_cfgs)]
fn capture_own_window_png(path: &std::path::Path) -> Result<(), String> {
    use cocoa::base::{BOOL, YES, id, nil};
    use cocoa::foundation::NSString;
    use objc::{class, msg_send, sel, sel_impl};

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGRect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGWindowListCreateImage(
            screen_bounds: CGRect,
            list_option: u32,
            window_id: u32,
            image_option: u32,
        ) -> *mut std::ffi::c_void;
        fn CGImageRelease(image: *mut std::ffi::c_void);
    }

    const K_OPTION_INCLUDING_WINDOW: u32 = 1 << 3;
    const K_IMAGE_BEST_RESOLUTION: u32 = 1 << 3;
    const NS_BITMAP_IMAGE_FILE_TYPE_PNG: usize = 4;
    let cg_rect_null = CGRect {
        x: f64::INFINITY,
        y: f64::INFINITY,
        w: 0.0,
        h: 0.0,
    };

    unsafe {
        let app: id = msg_send![class!(NSApplication), sharedApplication];
        let windows: id = msg_send![app, windows];
        let count: usize = msg_send![windows, count];
        let mut target_wid: Option<u32> = None;
        for i in 0..count {
            let win: id = msg_send![windows, objectAtIndex: i];
            let visible: BOOL = msg_send![win, isVisible];
            let level: isize = msg_send![win, level];
            let num: isize = msg_send![win, windowNumber];
            let frame: cocoa::foundation::NSRect = msg_send![win, frame];
            if visible == YES && level == 0 && frame.size.width >= 200.0 && num > 0 {
                target_wid = Some(num as u32);
                break;
            }
        }
        let wid = target_wid.ok_or_else(|| "no visible RMX4 settings window to capture".to_string())?;
        let cg_img = CGWindowListCreateImage(
            cg_rect_null,
            K_OPTION_INCLUDING_WINDOW,
            wid,
            K_IMAGE_BEST_RESOLUTION,
        );
        if cg_img.is_null() {
            return Err("CGWindowListCreateImage returned null".to_string());
        }
        let rep: id = msg_send![class!(NSBitmapImageRep), alloc];
        let rep: id = msg_send![rep, initWithCGImage: cg_img];
        CGImageRelease(cg_img);
        if rep == nil {
            return Err("NSBitmapImageRep initWithCGImage failed".to_string());
        }
        let props: id = msg_send![class!(NSDictionary), dictionary];
        let png_data: id = msg_send![
            rep,
            representationUsingType: NS_BITMAP_IMAGE_FILE_TYPE_PNG
            properties: props
        ];
        let _: () = msg_send![rep, release];
        if png_data == nil {
            return Err("PNG representation failed".to_string());
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("create dir: {e}"))?;
        }
        let ns_path: id = NSString::alloc(nil).init_str(&path.to_string_lossy());
        let ok: BOOL = msg_send![png_data, writeToFile: ns_path atomically: YES];
        let _: () = msg_send![ns_path, release];
        if ok != YES {
            return Err(format!("failed to write PNG to {}", path.display()));
        }
        Ok(())
    }
}

#[cfg(not(target_os = "macos"))]
fn capture_own_window_png(_path: &std::path::Path) -> Result<(), String> {
    Err("window screenshot capture is only supported on macOS".to_string())
}
