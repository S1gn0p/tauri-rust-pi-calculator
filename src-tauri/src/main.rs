#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! π 计算器 — Tauri 2 + Windows 11 Fluent 2 / WinUI 3 style desktop app.
//!
//! The visual layer lives in `web/` (HTML / CSS / vanilla ES modules) and uses
//! Fluent 2 tokens, Mica (native DWM backdrop on Windows 11 + CSS simulation),
//! sliding NavigationView indicator, Reveal hover highlights and Win11 controls.
//! This Rust backend provides high-speed Chudnovsky binary-splitting π
//! computation, memory policy enforcement and saving next to the executable.

mod memory;
mod pi;

use std::sync::atomic::{AtomicBool, Ordering};

/// Set during setup when the Windows 11 DWM Mica backdrop was applied.
static MICA_APPLIED: AtomicBool = AtomicBool::new(false);
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Listener, Manager, State};

use memory::{bytes_to_mb, default_limit_bytes, format_bytes, mb_to_bytes, system_memory};
use pi::{MemoryPolicy, WorkerCommand};

struct AppState {
    policy: Arc<Mutex<MemoryPolicy>>,
    cmd_tx: Arc<Mutex<Option<Sender<WorkerCommand>>>>,
    abort: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    cleared: Arc<AtomicBool>,
}

impl AppState {
    fn new() -> Self {
        let limit = default_limit_bytes();
        Self {
            policy: Arc::new(Mutex::new(MemoryPolicy::Limited { limit_bytes: limit })),
            cmd_tx: Arc::new(Mutex::new(None)),
            abort: Arc::new(AtomicBool::new(false)),
            running: Arc::new(AtomicBool::new(false)),
            paused: Arc::new(AtomicBool::new(false)),
            cleared: Arc::new(AtomicBool::new(true)),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct InitialState {
    total_memory_bytes: u64,
    total_memory_label: String,
    default_limit_mb: u64,
    default_limit_label: String,
    limit_mb: u64,
    unlimited: bool,
    dark_mode: bool,
    mica_applied: bool,
    executable_dir: String,
}

#[tauri::command]
fn initial_state(state: State<'_, AppState>) -> InitialState {
    let total = system_memory().map(|m| m.total_bytes).unwrap_or(0);
    let default_limit = default_limit_bytes();
    let slider_max = bytes_to_mb(total).max(4096);
    let (limit_mb, unlimited) = match *state.policy.lock().unwrap() {
        MemoryPolicy::Limited { limit_bytes } => (bytes_to_mb(limit_bytes), false),
        MemoryPolicy::Unlimited => (bytes_to_mb(default_limit), true),
    };
    InitialState {
        total_memory_bytes: total,
        total_memory_label: format_bytes(total),
        default_limit_mb: bytes_to_mb(default_limit).min(slider_max),
        default_limit_label: format_bytes(default_limit),
        limit_mb: limit_mb.clamp(1, slider_max),
        unlimited,
        dark_mode: system_dark_mode(),
        mica_applied: MICA_APPLIED.load(Ordering::SeqCst),
        executable_dir: pi::executable_dir().to_string_lossy().into_owned(),
    }
}

#[tauri::command]
fn mica_applied() -> bool {
    MICA_APPLIED.load(Ordering::SeqCst)
}

#[tauri::command]
fn start_calculation(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    if state.running.load(Ordering::SeqCst) {
        return Ok(());
    }
    let (cmd_tx, cmd_rx) = mpsc::channel();
    *state.cmd_tx.lock().unwrap() = Some(cmd_tx);
    state.running.store(true, Ordering::SeqCst);
    state.paused.store(false, Ordering::SeqCst);
    state.cleared.store(false, Ordering::SeqCst);
    state.abort.store(false, Ordering::SeqCst);

    pi::start_worker(app, state.policy.clone(), state.abort.clone(), cmd_rx);
    Ok(())
}

#[tauri::command]
fn pause_calculation(state: State<'_, AppState>) -> Result<(), String> {
    if !state.running.load(Ordering::SeqCst) || state.paused.load(Ordering::SeqCst) {
        return Ok(());
    }
    // Cancel an in-flight precision stage immediately.
    state.abort.store(true, Ordering::SeqCst);
    if let Some(tx) = state.cmd_tx.lock().unwrap().as_ref() {
        let _ = tx.send(WorkerCommand::Pause);
    }
    state.paused.store(true, Ordering::SeqCst);
    Ok(())
}

#[tauri::command]
fn resume_calculation(state: State<'_, AppState>) -> Result<(), String> {
    if !state.running.load(Ordering::SeqCst) || !state.paused.load(Ordering::SeqCst) {
        return Ok(());
    }
    state.abort.store(false, Ordering::SeqCst);
    if let Some(tx) = state.cmd_tx.lock().unwrap().as_ref() {
        let _ = tx.send(WorkerCommand::Resume);
    }
    state.paused.store(false, Ordering::SeqCst);
    Ok(())
}

#[tauri::command]
fn clear_calculation(state: State<'_, AppState>) -> Result<(), String> {
    if !state.running.load(Ordering::SeqCst) {
        return Ok(());
    }
    state.abort.store(true, Ordering::SeqCst);
    if let Some(tx) = state.cmd_tx.lock().unwrap().take() {
        let _ = tx.send(WorkerCommand::Clear);
    }
    state.running.store(false, Ordering::SeqCst);
    state.paused.store(false, Ordering::SeqCst);
    Ok(())
}

#[tauri::command]
fn set_memory_limit_mb(state: State<'_, AppState>, mb: u64) -> Result<(), String> {
    let total = system_memory().map(|m| m.total_bytes).unwrap_or(4 * 1024 * 1024 * 1024);
    let slider_max = bytes_to_mb(total).max(4096);
    let mb = mb.clamp(1, slider_max);
    let mut policy = state.policy.lock().unwrap();
    if let MemoryPolicy::Limited { .. } = *policy {
        *policy = MemoryPolicy::Limited {
            limit_bytes: mb_to_bytes(mb),
        };
    }
    Ok(())
}

#[tauri::command]
fn set_unlimited(state: State<'_, AppState>, unlimited: bool) -> Result<(), String> {
    let mut policy = state.policy.lock().unwrap();
    *policy = if unlimited {
        MemoryPolicy::Unlimited
    } else {
        MemoryPolicy::Limited {
            limit_bytes: default_limit_bytes(),
        }
    };
    Ok(())
}

#[cfg(target_os = "windows")]
fn system_dark_mode() -> bool {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let key = hkcu.open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    match key.and_then(|k| k.get_value::<u32, _>("AppsUseLightTheme")) {
        Ok(0) => true,
        _ => false,
    }
}

#[cfg(not(target_os = "windows"))]
fn system_dark_mode() -> bool {
    false
}

/// Apply native Windows 11 Mica backdrop, rounded window corners and a
/// system-following dark/light title bar via DWM.
#[cfg(target_os = "windows")]
fn apply_fluent_window(window: &tauri::WebviewWindow) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::ffi::c_void;

    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
    const DWMWCP_ROUND: u32 = 2;
    const DWMSBT_MAINWINDOW: u32 = 2;
    const DWMSBT_TRANSIENTWINDOW: u32 = 3;

    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: *mut c_void,
            attr: u32,
            value: *const u32,
            size: u32,
        ) -> i32;
    }

    let hwnd = match window.window_handle() {
        Ok(handle) => match handle.as_raw() {
            RawWindowHandle::Win32(w) => w.hwnd.get() as *mut c_void,
            _ => return,
        },
        Err(_) => return,
    };
    unsafe {
        let dark = system_dark_mode() as u32;
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const u32,
            4,
        );
        let corner = DWMWCP_ROUND;
        DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &corner, 4);
        // Windows 11 22H2+: Mica; fall back to Acrylic (transient window).
        let mut backdrop = DWMSBT_MAINWINDOW;
        if DwmSetWindowAttribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &backdrop, 4) == 0 {
            MICA_APPLIED.store(true, Ordering::SeqCst);
        } else {
            backdrop = DWMSBT_TRANSIENTWINDOW;
            if DwmSetWindowAttribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &backdrop, 4) == 0 {
                MICA_APPLIED.store(true, Ordering::SeqCst);
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn apply_fluent_window(_window: &tauri::WebviewWindow) {}

fn main() {
    tauri::Builder::default()
        .manage(AppState::new())
        .invoke_handler(tauri::generate_handler![
            initial_state,
            mica_applied,
            start_calculation,
            pause_calculation,
            resume_calculation,
            clear_calculation,
            set_memory_limit_mb,
            set_unlimited
        ])
        .setup(|app| {
            if let Some(window) = app.get_webview_window("main") {
                apply_fluent_window(&window);
            }
            // Track worker completion so (a) closing the window waits for the
            // final result file to be written and (b) auto-stop resets the UI
            // state so the user can start a new calculation.
            let cleared = app.state::<AppState>().cleared.clone();
            let running = app.state::<AppState>().running.clone();
            let paused = app.state::<AppState>().paused.clone();
            let cmd_tx = app.state::<AppState>().cmd_tx.clone();
            app.handle().listen("pi-event", move |event| {
                let payload = event.payload();
                if payload.contains("\"type\":\"cleared\"")
                    || payload.contains("\"type\":\"error\"")
                    || payload.contains("已自动保存并停止")
                {
                    cleared.store(true, Ordering::SeqCst);
                    running.store(false, Ordering::SeqCst);
                    paused.store(false, Ordering::SeqCst);
                    let _ = cmd_tx.lock().unwrap().take();
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let state = window.app_handle().state::<AppState>();
                if state.running.load(Ordering::SeqCst) {
                    // Postpone the close so the worker can write the final result
                    // file first, without blocking the main event loop (which
                    // would deadlock event emission to the WebView).
                    api.prevent_close();
                    state.abort.store(true, Ordering::SeqCst);
                    if let Some(tx) = state.cmd_tx.lock().unwrap().take() {
                        let _ = tx.send(WorkerCommand::Clear);
                    }
                    let win = window.clone();
                    let cleared = state.cleared.clone();
                    std::thread::spawn(move || {
                        let wait_until = Instant::now() + Duration::from_secs(5);
                        while !cleared.load(Ordering::SeqCst) && Instant::now() < wait_until {
                            std::thread::sleep(Duration::from_millis(20));
                        }
                        let _ = win.close();
                    });
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running Tauri application");
}
