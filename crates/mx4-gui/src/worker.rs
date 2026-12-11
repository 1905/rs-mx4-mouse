use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, Sender},
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use mx4_core::{
    ApplyReport, BatteryInfo, Mx4Config, Mx4Device, WheelMode, check_permissions, execute_action,
    name_by_cid,
};

#[derive(Debug, Clone)]
pub struct LiveState {
    pub connected: bool,
    pub product: String,
    pub transport: String,
    pub battery: Option<BatteryInfo>,
    /// Confirmed hardware values read back / acknowledged by the mouse (None when unconfirmed/offline).
    pub hw_dpi: Option<u16>,
    pub hw_haptic_level: Option<u8>,
    pub hw_wheel_mode: Option<WheelMode>,
    pub last_button: Option<String>,
    pub last_event_note: Option<String>,
    pub status_error: Option<String>,
    /// Monotonic counter bumped whenever the worker emits a new event or error note.
    pub event_seq: u64,
}

impl LiveState {
    pub fn disconnected() -> Self {
        Self {
            connected: false,
            product: "MX Master 4".to_string(),
            transport: "Searching…".to_string(),
            battery: None,
            hw_dpi: None,
            hw_haptic_level: None,
            hw_wheel_mode: None,
            last_button: None,
            last_event_note: None,
            status_error: None,
            event_seq: 0,
        }
    }

    fn set_note(&mut self, note: String) {
        self.last_event_note = Some(note);
        self.event_seq = self.event_seq.wrapping_add(1);
    }
}

pub enum WorkerCmd {
    ApplyConfig(Mx4Config),
    PlayHaptic(u8),
    Reconnect,
    Shutdown,
}

pub struct HidWorker {
    tx: Sender<WorkerCmd>,
    stop: Arc<AtomicBool>,
    state: Arc<Mutex<LiveState>>,
    handle: Option<JoinHandle<()>>,
}

impl HidWorker {
    pub fn spawn(initial_cfg: Mx4Config) -> Self {
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let state = Arc::new(Mutex::new(LiveState::disconnected()));

        let stop_bg = Arc::clone(&stop);
        let state_bg = Arc::clone(&state);

        let handle = thread::spawn(move || run_worker(initial_cfg, rx, stop_bg, state_bg));

        Self {
            tx,
            stop,
            state,
            handle: Some(handle),
        }
    }

    pub fn snapshot(&self) -> LiveState {
        self.state.lock().unwrap().clone()
    }

    pub fn send(&self, cmd: WorkerCmd) {
        let _ = self.tx.send(cmd);
    }

    /// Idempotent clean shutdown: stops the polling loop, joins the worker thread,
    /// and ensures all diverted HID++ buttons are restored before returning.
    pub fn shutdown(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.tx.send(WorkerCmd::Shutdown);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for HidWorker {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn spawn_action_executor(
    state: Arc<Mutex<LiveState>>,
) -> (Sender<(String, String)>, JoinHandle<()>) {
    let (tx, rx) = mpsc::channel::<(String, String)>();
    let handle = thread::spawn(move || {
        while let Ok((btn_name, action)) = rx.recv() {
            let res = execute_action(&action);
            let mut st = state.lock().unwrap();
            st.last_button = Some(btn_name.clone());
            match res {
                Ok(()) => st.set_note(format!("{btn_name} → {action}")),
                Err(e) => st.set_note(format!("{btn_name} error: {e}")),
            }
        }
    });
    (tx, handle)
}

fn summarize_apply(dev: &mut Mx4Device, report: &ApplyReport, st: &mut LiveState) {
    if let Some(Ok(dpi)) = report.dpi {
        st.hw_dpi = Some(dpi);
    } else if let Some(hw) = dev.get_dpi() {
        st.hw_dpi = Some(hw);
    }

    if let Some(Ok(lvl)) = report.haptic {
        st.hw_haptic_level = Some(lvl);
    } else if let Some(hw) = dev.get_haptic_level() {
        st.hw_haptic_level = Some(hw);
    }

    if let Some(Ok(mode)) = report.wheel {
        st.hw_wheel_mode = Some(mode);
    } else if let Some(hw) = dev.get_wheel_mode() {
        st.hw_wheel_mode = Some(hw);
    }

    let errs = report.errors();
    if !errs.is_empty() {
        st.set_note(format!("Hardware write warning: {}", errs[0]));
    } else if !report.skipped_accessibility.is_empty() {
        st.set_note(format!(
            "Grant Accessibility to remap: {}",
            report.skipped_accessibility.join(", ")
        ));
    }
}

fn run_worker(
    mut cfg: Mx4Config,
    rx: Receiver<WorkerCmd>,
    stop: Arc<AtomicBool>,
    state: Arc<Mutex<LiveState>>,
) {
    let (action_tx, action_handle) = spawn_action_executor(Arc::clone(&state));

    let mut device: Option<Mx4Device> = None;
    let mut last_connect_try = Instant::now() - Duration::from_secs(10);
    let mut last_battery_poll = Instant::now();
    let mut last_liveness_ping = Instant::now();
    let mut last_accessibility = check_permissions().accessibility;

    while !stop.load(Ordering::SeqCst) {
        // Drain pending UI commands first
        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                WorkerCmd::ApplyConfig(new_cfg) => {
                    cfg = new_cfg;
                    let acc = check_permissions().accessibility;
                    last_accessibility = acc;
                    if let Some(dev) = device.as_mut() {
                        let report = dev.apply_config(&cfg, acc);
                        let mut st = state.lock().unwrap();
                        summarize_apply(dev, &report, &mut st);
                        if report.errors().is_empty() && report.skipped_accessibility.is_empty() {
                            st.set_note("Applied to mouse over HID++ 2.0".to_string());
                        }
                    } else {
                        let mut st = state.lock().unwrap();
                        st.set_note("Saved (will apply when mouse connects)".to_string());
                    }
                }
                WorkerCmd::PlayHaptic(waveform) => {
                    if let Some(dev) = device.as_mut() {
                        let res = dev.play_haptic(waveform);
                        let mut st = state.lock().unwrap();
                        match res {
                            Ok(()) => st.set_note("Played haptic pulse (0x19B0)".to_string()),
                            Err(e) => st.set_note(format!("Haptic error: {e}")),
                        }
                    } else {
                        let mut st = state.lock().unwrap();
                        st.set_note("Mouse offline — cannot test haptic".to_string());
                    }
                }
                WorkerCmd::Reconnect => {
                    drop(device.take());
                    let mut st = state.lock().unwrap();
                    st.connected = false;
                    st.hw_dpi = None;
                    st.hw_haptic_level = None;
                    st.hw_wheel_mode = None;
                    st.transport = "Scanning…".to_string();
                    last_connect_try = Instant::now() - Duration::from_secs(10);
                }
                WorkerCmd::Shutdown => {
                    drop(device.take());
                    drop(action_tx);
                    let _ = action_handle.join();
                    return;
                }
            }
        }

        // Connect if disconnected (retry every 3s)
        if device.is_none() {
            if last_connect_try.elapsed() >= Duration::from_secs(3) {
                last_connect_try = Instant::now();
                match Mx4Device::connect() {
                    Ok(mut dev) => {
                        let acc = check_permissions().accessibility;
                        last_accessibility = acc;
                        let report = dev.apply_config(&cfg, acc);
                        let battery = dev.get_battery().ok();
                        let hw_dpi = dev.get_dpi();
                        let hw_haptic = dev.get_haptic_level();
                        let hw_wheel = dev.get_wheel_mode();
                        let mut st = state.lock().unwrap();
                        st.connected = true;
                        st.product = dev.product.clone();
                        st.transport = dev.transport.clone();
                        st.battery = battery;
                        st.hw_dpi = hw_dpi;
                        st.hw_haptic_level = hw_haptic;
                        st.hw_wheel_mode = hw_wheel;
                        st.status_error = None;
                        summarize_apply(&mut dev, &report, &mut st);
                        if report.errors().is_empty() && report.skipped_accessibility.is_empty() {
                            st.set_note("Connected over HID++ 2.0".to_string());
                        }
                        last_battery_poll = Instant::now();
                        last_liveness_ping = Instant::now();
                        device = Some(dev);
                    }
                    Err(err) => {
                        let mut st = state.lock().unwrap();
                        st.connected = false;
                        st.transport = "Not connected".to_string();
                        st.battery = None;
                        st.hw_dpi = None;
                        st.hw_haptic_level = None;
                        st.hw_wheel_mode = None;
                        st.status_error = Some(err);
                    }
                }
            } else {
                thread::sleep(Duration::from_millis(80));
            }
            continue;
        }

        // React immediately if macOS Accessibility permission was granted or revoked live.
        let acc_now = check_permissions().accessibility;
        if acc_now != last_accessibility {
            last_accessibility = acc_now;
            if let Some(dev) = device.as_mut() {
                let report = dev.apply_config(&cfg, acc_now);
                let mut st = state.lock().unwrap();
                summarize_apply(dev, &report, &mut st);
                if acc_now && report.errors().is_empty() {
                    st.set_note("Accessibility granted — remapping active".to_string());
                }
            }
        }

        // Poll diverted button events on connected device
        let mut disconnect_reason: Option<String> = None;
        if let Some(dev) = device.as_mut() {
            match dev.poll_pressed_buttons(60) {
                Ok(cids) => {
                    for cid in cids {
                        if let Some(btn_name) = name_by_cid(cid) {
                            let action = cfg
                                .buttons
                                .get(btn_name)
                                .unwrap_or("system")
                                .to_string();
                            let _ = action_tx.send((btn_name.to_string(), action));
                        }
                    }
                }
                Err(err) => {
                    disconnect_reason = Some(err);
                }
            }

            // Periodic slot liveness ping every 10s (catches Bolt mouse power-cycle/sleep)
            if disconnect_reason.is_none() && last_liveness_ping.elapsed() >= Duration::from_secs(10)
            {
                last_liveness_ping = Instant::now();
                if let Err(err) = dev.ping() {
                    disconnect_reason = Some(format!("device unresponsive ({err})"));
                }
            }

            // Refresh battery every 45s
            if disconnect_reason.is_none() && last_battery_poll.elapsed() >= Duration::from_secs(45)
            {
                last_battery_poll = Instant::now();
                match dev.get_battery() {
                    Ok(bat) => {
                        state.lock().unwrap().battery = Some(bat);
                    }
                    Err(err) => {
                        // Confirm liveness on battery read failure so Bolt disconnects aren't ignored
                        if dev.ping().is_err() {
                            disconnect_reason = Some(format!("battery poll failed ({err})"));
                        }
                    }
                }
            }
        }

        if let Some(err) = disconnect_reason {
            drop(device.take());
            let mut st = state.lock().unwrap();
            st.connected = false;
            st.transport = "Disconnected".to_string();
            st.battery = None;
            st.hw_dpi = None;
            st.hw_haptic_level = None;
            st.hw_wheel_mode = None;
            st.status_error = Some(err.clone());
            st.set_note(format!("Reconnecting… ({err})"));
            last_connect_try = Instant::now() - Duration::from_secs(2);
        }
    }

    drop(device.take());
    drop(action_tx);
    let _ = action_handle.join();
}
