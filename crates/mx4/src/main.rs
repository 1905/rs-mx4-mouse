use std::path::{Path, PathBuf};
use std::process;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::time::{Duration, Instant};

use clap::{CommandFactory, Parser, Subcommand};
use mx4_core::{
    HAPTIC_WAVEFORMS, Mx4Config, Mx4Device, check_permissions, cid_by_name, execute_action,
    list_logitech_devices, name_by_cid, parse_action, waveform_by_name,
};

#[derive(Parser)]
#[command(
    name = "rs-mx4",
    version,
    about = "Native Rust + GPUI HID++ 2.0 companion and button remapper for Logitech MX Master 4"
)]
struct Cli {
    /// Emit structured JSON output
    #[arg(long, global = true)]
    json: bool,

    /// Custom path to config.toml
    #[arg(long, global = true)]
    config: Option<PathBuf>,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// List connected Logitech HID interfaces
    Devices,
    /// Query connected MX Master 4 status (battery, DPI, haptic level, wheel mode)
    Info,
    /// Query live HID++ 2.0 feature table (0x0001) from the mouse
    Features,
    /// Show configured button bindings (and live HID++ controls if connected)
    Buttons,
    /// Bind a button to a shortcut (back, forward, gesture, haptic, smart-shift, middle)
    Bind {
        button: String,
        #[arg(long)]
        to: String,
    },
    /// Get or set hardware DPI (200..8000) via ADJUSTABLE_DPI (0x2201)
    Dpi {
        value: Option<u16>,
    },
    /// Configure haptic level (off|low|medium|high|max|0..100) or test a waveform via HAPTIC (0x19B0)
    Haptic {
        /// Level: off, low, medium, high, max, or 0..100
        #[arg(conflicts_with_all = ["play", "list"])]
        level: Option<String>,
        /// Trigger a haptic waveform (e.g. sharp-collision, knock, wave, firework)
        #[arg(long, conflicts_with_all = ["level", "list"])]
        play: Option<String>,
        /// List all 16 supported MX Master 4 haptic waveforms
        #[arg(long, conflicts_with_all = ["level", "play"])]
        list: bool,
    },
    /// Check macOS Input Monitoring and Accessibility permissions (always granted on Linux/Windows)
    Permissions,
    /// Run headless HID++ 2.0 button remapper daemon (Ctrl-C/SIGTERM releases all diverts cleanly)
    Run,
    /// Launch native GPUI menu-bar app
    Gui {
        /// Capture a PNG screenshot of the app window and exit
        #[arg(long, hide = true)]
        screenshot: Option<PathBuf>,
    },
}

fn launched_from_app_bundle() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.to_str().map(|s| s.contains(".app/Contents/MacOS/")))
        .unwrap_or(false)
}

fn main() {
    let raw_args: Vec<std::ffi::OsString> = std::env::args_os()
        .enumerate()
        .filter(|(i, a)| *i == 0 || !a.to_string_lossy().starts_with("-psn_"))
        .map(|(_, a)| a)
        .collect();
    let cli = Cli::parse_from(raw_args);
    let config_path = cli.config.unwrap_or_else(Mx4Config::default_path);

    let command = match cli.command {
        Some(cmd) => cmd,
        None if launched_from_app_bundle() => Command::Gui { screenshot: None },
        None => {
            let mut cmd = Cli::command();
            let _ = cmd.print_help();
            println!();
            process::exit(2);
        }
    };

    match command {
        Command::Devices => cmd_devices(cli.json),
        Command::Info => cmd_info(cli.json),
        Command::Features => cmd_features(cli.json),
        Command::Buttons => cmd_buttons(&config_path, cli.json),
        Command::Bind { button, to } => cmd_bind(&config_path, &button, &to, cli.json),
        Command::Dpi { value } => cmd_dpi(&config_path, value, cli.json),
        Command::Haptic { level, play, list } => {
            cmd_haptic(&config_path, level.as_deref(), play.as_deref(), list, cli.json)
        }
        Command::Permissions => cmd_permissions(cli.json),
        Command::Run => cmd_run(&config_path),
        Command::Gui { screenshot } => cmd_gui(config_path, screenshot),
    }
}

fn cmd_devices(json: bool) {
    match list_logitech_devices() {
        Ok(devs) => {
            if json {
                println!("{}", serde_json::to_string_pretty(&devs).unwrap());
            } else if devs.is_empty() {
                println!("No Logitech HID devices currently connected.");
            } else {
                for d in devs {
                    let tag = if d.is_hidpp { " [HID++]" } else { "" };
                    println!(
                        "{} ({}:{} usage_page={} usage={} if={}){tag}",
                        d.product,
                        d.vendor_id,
                        d.product_id,
                        d.usage_page,
                        d.usage,
                        d.interface_number
                    );
                }
            }
        }
        Err(e) => fail(&e),
    }
}

fn cmd_info(json: bool) {
    let mut dev = Mx4Device::connect().unwrap_or_else(|e| fail(&e));
    let snap = dev.snapshot();
    if json {
        println!("{}", serde_json::to_string_pretty(&snap).unwrap());
    } else {
        println!(
            "{} ({}, PID {}, dev_index=0x{:02X})",
            snap.product, snap.transport, snap.product_id, snap.dev_index
        );
        if let Some(bat) = &snap.battery {
            println!("  Battery:  {} ({:?})", bat.display_short(), bat.state);
        }
        if let Some(dpi) = snap.dpi {
            println!("  DPI:      {dpi}");
        }
        if let Some(h) = snap.haptic_level {
            println!("  Haptic:   {h}%");
        }
        if let Some(w) = snap.wheel_mode {
            println!("  Wheel:    {w:?}");
        }
        println!("  Features: {}", snap.feature_count);
    }
}

fn cmd_features(json: bool) {
    let mut dev = Mx4Device::connect().unwrap_or_else(|e| fail(&e));
    let feats = dev.list_features().unwrap_or_else(|e| fail(&e));
    if json {
        println!("{}", serde_json::to_string_pretty(&feats).unwrap());
    } else {
        for f in feats {
            println!("{:2}: {}  v{}  {}", f.index, f.id_hex, f.version, f.name);
        }
    }
}

fn cmd_buttons(config_path: &Path, json: bool) {
    let cfg = Mx4Config::load(config_path).unwrap_or_else(|e| fail(&e));
    let hw_controls = Mx4Device::connect()
        .ok()
        .and_then(|mut d| d.list_controls().ok());

    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "config_path": config_path,
                "bindings": cfg.buttons,
                "hardware_controls": hw_controls,
            }))
            .unwrap()
        );
    } else {
        println!("Configured bindings ({}):", config_path.display());
        for (name, act) in cfg.buttons.entries() {
            let cid = cid_by_name(name)
                .map(|c| format!("0x{c:04X}"))
                .unwrap_or_default();
            println!("  {name:<12} ({cid}) -> {act}");
        }
        if let Some(controls) = hw_controls {
            println!("\nConnected hardware controls (0x1B04):");
            for c in controls {
                println!(
                    "  {:2}: {}  {:<18} divertable={} reprog={}",
                    c.index, c.cid_hex, c.name, c.divertable, c.reprogrammable
                );
            }
        }
    }
}

fn cmd_bind(config_path: &Path, button: &str, to: &str, json: bool) {
    let normalized = to.trim();
    if let Err(e) = parse_action(normalized) {
        fail(&e);
    }
    let normalized_owned = normalized.to_string();
    if let Err(e) = Mx4Config::update(config_path, |cfg| {
        cfg.buttons.set(button, normalized_owned.clone())
    }) {
        fail(&e);
    }
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "saved": true,
                "button": button,
                "action": normalized,
                "config_path": config_path,
            }))
            .unwrap()
        );
    } else {
        println!("Saved: {button} -> {normalized} ({})", config_path.display());
    }
}

fn cmd_dpi(config_path: &Path, value: Option<u16>, json: bool) {
    let mut dev = Mx4Device::connect().unwrap_or_else(|e| fail(&e));
    if let Some(dpi) = value {
        if let Err(e) = dev.set_dpi(dpi) {
            fail(&e);
        }
        if let Err(e) = Mx4Config::update(config_path, |cfg| {
            cfg.dpi = dpi;
            Ok(())
        }) {
            fail(&format!(
                "hardware DPI set to {dpi}, but failed to persist config: {e}"
            ));
        }
    }
    let cur = dev.get_dpi();
    if json {
        println!("{}", serde_json::json!({ "dpi": cur }));
    } else if let Some(d) = cur {
        println!("DPI: {d}");
    } else {
        println!("DPI unavailable");
    }
}

fn cmd_haptic(
    config_path: &Path,
    level: Option<&str>,
    play: Option<&str>,
    list: bool,
    json: bool,
) {
    if list {
        if json {
            let items: Vec<_> = HAPTIC_WAVEFORMS
                .iter()
                .map(|(n, id)| serde_json::json!({ "name": n, "id": format!("0x{id:02X}") }))
                .collect();
            println!("{}", serde_json::to_string_pretty(&items).unwrap());
        } else {
            for (name, id) in HAPTIC_WAVEFORMS {
                println!("0x{id:02X}  {name}");
            }
        }
        return;
    }

    let mut dev = Mx4Device::connect().unwrap_or_else(|e| fail(&e));

    if let Some(wave_name) = play {
        let Some(wave_id) = waveform_by_name(wave_name) else {
            fail(&format!("unknown waveform '{wave_name}' (try --list)"));
        };
        if let Err(e) = dev.play_haptic(wave_id) {
            fail(&e);
        }
        if json {
            println!(
                "{}",
                serde_json::json!({ "played": wave_name, "id": format!("0x{wave_id:02X}") })
            );
        } else {
            println!("Played haptic waveform '{wave_name}' (0x{wave_id:02X})");
        }
        return;
    }

    if let Some(lvl_str) = level {
        let lvl: u8 = match lvl_str.trim().to_ascii_lowercase().as_str() {
            "off" => 0,
            "low" => 25,
            "med" | "medium" => 50,
            "high" => 75,
            "max" | "maximum" => 100,
            num => num
                .parse::<u8>()
                .unwrap_or_else(|_| fail(&format!("invalid haptic level '{lvl_str}'"))),
        };
        if let Err(e) = dev.set_haptic_level(lvl) {
            fail(&e);
        }
        if let Err(e) = Mx4Config::update(config_path, |cfg| {
            cfg.haptic_level = lvl;
            Ok(())
        }) {
            fail(&format!(
                "hardware haptic level set to {lvl}%, but failed to persist config: {e}"
            ));
        }
    }

    let cur = dev.get_haptic_level();
    if json {
        println!("{}", serde_json::json!({ "haptic_level": cur }));
    } else if let Some(h) = cur {
        println!("Haptic level: {h}%");
    } else {
        println!("Haptic feature (0x19B0) not reported by device");
    }
}

fn cmd_permissions(json: bool) {
    let perms = check_permissions();
    if json {
        println!("{}", serde_json::to_string_pretty(&perms).unwrap());
    } else {
        println!(
            "Input Monitoring: {}",
            if perms.input_monitoring {
                "granted"
            } else {
                "NOT granted"
            }
        );
        println!(
            "Accessibility:    {}",
            if perms.accessibility {
                "granted"
            } else {
                "NOT granted"
            }
        );
        if cfg!(target_os = "linux") {
            println!(
                "Linux has no per-app permission prompts. HID access needs the udev rule 70-rs-mx4.rules; keyboard-shortcut actions are macOS-only."
            );
        } else if cfg!(windows) {
            println!(
                "Windows has no per-app permission prompts. Keyboard-shortcut actions are macOS-only."
            );
        }
    }
}

fn cmd_run(config_path: &Path) {
    let cfg = Mx4Config::load(config_path).unwrap_or_else(|e| fail(&e));
    let stop = Arc::new(AtomicBool::new(false));
    let stop_sig = Arc::clone(&stop);
    if let Err(e) = ctrlc::set_handler(move || {
        stop_sig.store(true, Ordering::SeqCst);
    }) {
        fail(&format!(
            "cannot install SIGINT/SIGTERM cleanup handler before diverting buttons: {e}"
        ));
    }

    let (action_tx, action_rx) = mpsc::channel::<(String, String)>();
    let action_thread = std::thread::spawn(move || {
        while let Ok((btn, action)) = action_rx.recv() {
            if let Err(e) = execute_action(&action) {
                eprintln!("action error ({btn} -> {action}): {e}");
            }
        }
    });

    println!(
        "rs-mx4 daemon started (config: {}). Press Ctrl-C or send SIGTERM to release diverts and exit.",
        config_path.display()
    );

    let mut device: Option<Mx4Device> = None;
    let mut last_ping = Instant::now();
    let mut last_accessibility = check_permissions().accessibility;

    while !stop.load(Ordering::SeqCst) {
        if device.is_none() {
            match Mx4Device::connect() {
                Ok(mut dev) => {
                    println!(
                        "Connected: {} via {} (PID 0x{:04X})",
                        dev.product, dev.transport, dev.product_id
                    );
                    let acc = check_permissions().accessibility;
                    last_accessibility = acc;
                    let report = dev.apply_config(&cfg, acc);
                    for err in report.errors() {
                        eprintln!("warning: {err}");
                    }
                    if !report.skipped_accessibility.is_empty() {
                        eprintln!(
                            "warning: Accessibility not granted; skipped diverting shortcut buttons: {}",
                            report.skipped_accessibility.join(", ")
                        );
                    }
                    last_ping = Instant::now();
                    device = Some(dev);
                }
                Err(_) => {
                    for _ in 0..20 {
                        if stop.load(Ordering::SeqCst) {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    continue;
                }
            }
        }

        let acc_now = check_permissions().accessibility;
        if acc_now != last_accessibility {
            last_accessibility = acc_now;
            if let Some(dev) = device.as_mut() {
                let report = dev.apply_config(&cfg, acc_now);
                for err in report.errors() {
                    eprintln!("warning: {err}");
                }
            }
        }

        let mut disconnected: Option<String> = None;
        if let Some(dev) = device.as_mut() {
            match dev.poll_pressed_buttons(100) {
                Ok(cids) => {
                    for cid in cids {
                        if let Some(btn) = name_by_cid(cid) {
                            let action = cfg.buttons.get(btn).unwrap_or("system").to_string();
                            let _ = action_tx.send((btn.to_string(), action));
                        }
                    }
                }
                Err(e) => {
                    disconnected = Some(e);
                }
            }

            if disconnected.is_none() && last_ping.elapsed() >= Duration::from_secs(10) {
                last_ping = Instant::now();
                if let Err(e) = dev.ping() {
                    disconnected = Some(format!("liveness ping failed ({e})"));
                }
            }
        }

        if let Some(e) = disconnected {
            eprintln!("disconnected ({e}); waiting to reconnect…");
            device = None;
        }
    }

    drop(action_tx);
    let _ = action_thread.join();

    if let Some(mut dev) = device {
        let failures = dev.release_all_diverts();
        if failures.is_empty() {
            println!("Released all HID++ button diverts cleanly.");
        } else {
            for (cid, err) in failures {
                eprintln!("warning: failed to release divert for 0x{cid:04X}: {err}");
            }
        }
    }
}

#[cfg(feature = "gui")]
fn cmd_gui(config_path: PathBuf, screenshot: Option<PathBuf>) {
    mx4_gui::run(config_path, screenshot);
}

#[cfg(not(feature = "gui"))]
fn cmd_gui(_config_path: PathBuf, _screenshot: Option<PathBuf>) {
    fail("built without the `gui` feature; rebuild with `--features gui` to run `rs-mx4 gui`");
}

fn fail(msg: &str) -> ! {
    eprintln!("error: {msg}");
    process::exit(1);
}
