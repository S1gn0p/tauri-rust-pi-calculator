#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod memory;
mod pi;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Manager, State, WindowEvent};

use memory::{bytes_to_mb, default_limit_bytes, format_bytes, mb_to_bytes, system_memory};
use pi::{MemoryPolicy, WorkerCommand};

struct AppState {
    policy: Arc<Mutex<MemoryPolicy>>,
    cmd_tx: Mutex<Option<Sender<WorkerCommand>>>,
    abort: Mutex<Option<Arc<AtomicBool>>>,
    worker_alive: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    clearing: Arc<AtomicBool>,
    closing: Arc<AtomicBool>,
    lifecycle: Mutex<()>,
}

impl AppState {
    fn new() -> Self {
        let limit = default_limit_bytes();
        Self {
            policy: Arc::new(Mutex::new(MemoryPolicy::Limited { limit_bytes: limit })),
            cmd_tx: Mutex::new(None),
            abort: Mutex::new(None),
            worker_alive: Arc::new(AtomicBool::new(false)),
            paused: Arc::new(AtomicBool::new(false)),
            clearing: Arc::new(AtomicBool::new(false)),
            closing: Arc::new(AtomicBool::new(false)),
            lifecycle: Mutex::new(()),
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
        mica_applied: is_mica_applied(),
        executable_dir: pi::executable_dir().to_string_lossy().into_owned(),
    }
}

fn is_mica_applied() -> bool {
    #[cfg(target_os = "windows")]
    {
        MICA_APPLIED.load(Ordering::SeqCst)
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

#[tauri::command]
fn start_calculation(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let _guard = state.lifecycle.lock().unwrap();
    if state.closing.load(Ordering::SeqCst) {
        return Err("应用正在关闭".into());
    }
    if state.worker_alive.load(Ordering::SeqCst) {
        return Ok(());
    }
    let (cmd_tx, cmd_rx) = mpsc::channel();
    let abort = Arc::new(AtomicBool::new(false));
    state.worker_alive.store(true, Ordering::SeqCst);
    state.paused.store(false, Ordering::SeqCst);
    state.clearing.store(false, Ordering::SeqCst);
    *state.cmd_tx.lock().unwrap() = Some(cmd_tx);
    *state.abort.lock().unwrap() = Some(abort.clone());
    if let Err(e) = pi::start_worker(
        app,
        state.policy.clone(),
        abort,
        state.worker_alive.clone(),
        cmd_rx,
    ) {
        state.worker_alive.store(false, Ordering::SeqCst);
        *state.cmd_tx.lock().unwrap() = None;
        *state.abort.lock().unwrap() = None;
        return Err(e);
    }
    Ok(())
}

#[tauri::command]
fn pause_calculation(state: State<'_, AppState>) -> Result<(), String> {
    let _guard = state.lifecycle.lock().unwrap();
    if !state.worker_alive.load(Ordering::SeqCst) || state.paused.load(Ordering::SeqCst) {
        return Ok(());
    }
    if let Some(abort) = state.abort.lock().unwrap().as_ref() {
        abort.store(true, Ordering::SeqCst);
    }
    if let Some(tx) = state.cmd_tx.lock().unwrap().as_ref() {
        let _ = tx.send(WorkerCommand::Pause);
    }
    state.paused.store(true, Ordering::SeqCst);
    Ok(())
}

#[tauri::command]
fn resume_calculation(state: State<'_, AppState>) -> Result<(), String> {
    let _guard = state.lifecycle.lock().unwrap();
    if !state.worker_alive.load(Ordering::SeqCst) || !state.paused.load(Ordering::SeqCst) {
        return Ok(());
    }
    if let Some(tx) = state.cmd_tx.lock().unwrap().as_ref() {
        let _ = tx.send(WorkerCommand::Resume);
    }
    state.paused.store(false, Ordering::SeqCst);
    Ok(())
}

#[tauri::command]
fn clear_calculation(state: State<'_, AppState>, app: AppHandle) -> Result<(), String> {
    let _guard = state.lifecycle.lock().unwrap();
    if state.clearing.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    if !state.worker_alive.load(Ordering::SeqCst) {
        // No worker: nothing to save, just tell frontend to reset.
        state.clearing.store(false, Ordering::SeqCst);
        let _ = tauri::Emitter::emit(
            &app,
            "pi-event",
            pi::PiEvent::Cleared {
                path: None,
                error: None,
            },
        );
        return Ok(());
    }
    if let Some(abort) = state.abort.lock().unwrap().as_ref() {
        abort.store(true, Ordering::SeqCst);
    }
    if let Some(tx) = state.cmd_tx.lock().unwrap().take() {
        let _ = tx.send(WorkerCommand::Clear);
    }
    state.paused.store(false, Ordering::SeqCst);
    // Worker will emit Cleared and exit; clearing flag reset by worker-exit watcher
    // (or by a small timeout guard below) is not needed because exit guard sets
    // worker_alive false and frontend gets Cleared. We reset clearing here so a
    // later clear after finish is possible.
    state.clearing.store(false, Ordering::SeqCst);
    Ok(())
}

#[tauri::command]
fn set_memory_limit_mb(state: State<'_, AppState>, mb: u64) -> Result<(), String> {
    let total = system_memory()
        .map(|m| m.total_bytes)
        .unwrap_or(4 * 1024 * 1024 * 1024);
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
fn windows_build_number() -> Option<u32> {
    use winreg::enums::HKEY_LOCAL_MACHINE;
    use winreg::RegKey;
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let key = hklm
        .open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")
        .ok()?;
    // CurrentBuild is a string like "22631"; CurrentBuildNumber may also exist.
    let s: String = key
        .get_value("CurrentBuildNumber")
        .or_else(|_| key.get_value("CurrentBuild"))
        .ok()?;
    s.parse::<u32>().ok()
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

#[cfg(target_os = "windows")]
static MICA_APPLIED: AtomicBool = AtomicBool::new(false);

#[cfg(target_os = "windows")]
fn apply_theme_attributes(window: &tauri::WebviewWindow, dark: bool) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::ffi::c_void;

    const DWMWA_USE_IMMERSIVE_DARK_MODE_BEFORE_20H1: u32 = 19;
    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;

    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(hwnd: *mut c_void, attr: u32, value: *const u32, size: u32)
            -> i32;
    }

    let hwnd = match window.window_handle() {
        Ok(handle) => match handle.as_raw() {
            RawWindowHandle::Win32(w) => w.hwnd.get() as *mut c_void,
            _ => return,
        },
        Err(_) => return,
    };
    unsafe {
        let dark_u32 = dark as u32;
        // Attribute 20 is the modern one; 19 for older Win10 builds.
        let attr = if windows_build_number().unwrap_or(0) > 18985 {
            DWMWA_USE_IMMERSIVE_DARK_MODE
        } else {
            DWMWA_USE_IMMERSIVE_DARK_MODE_BEFORE_20H1
        };
        let _ = DwmSetWindowAttribute(hwnd, attr, &dark_u32 as *const u32, 4);
    }
}

#[cfg(target_os = "windows")]
fn apply_fluent_window(window: &tauri::WebviewWindow, dark: bool) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::ffi::c_void;

    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
    const DWMWA_MICA_EFFECT: u32 = 1029;
    const DWMWCP_ROUND: u32 = 2;
    const DWMSBT_MAINWINDOW: u32 = 2;
    const DWMSBT_NONE: u32 = 1;

    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(hwnd: *mut c_void, attr: u32, value: *const u32, size: u32)
            -> i32;
        fn DwmExtendFrameIntoClientArea(hwnd: *mut c_void, margins: *const i32) -> i32;
    }

    #[repr(C)]
    struct AccentPolicy {
        state: i32,
        flags: i32,
        gradient_color: u32,
        animation_id: i32,
    }

    #[repr(C)]
    struct WindowCompositionAttributeData {
        attribute: u32,
        data: *mut c_void,
        size: usize,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(module_name: *const u16) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, proc_name: *const u8) -> *mut c_void;
    }

    let hwnd = match window.window_handle() {
        Ok(handle) => match handle.as_raw() {
            RawWindowHandle::Win32(w) => w.hwnd.get() as *mut c_void,
            _ => return,
        },
        Err(_) => return,
    };

    apply_theme_attributes(window, dark);
    let _ = window.set_background_color(Some(tauri::window::Color(0, 0, 0, 0)));

    unsafe {
        let corner = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const u32,
            4,
        );

        let mut mica = false;
        let build = windows_build_number().unwrap_or(0);
        if build >= 22621 {
            let margins = [-1i32; 4];
            let _ = DwmExtendFrameIntoClientArea(hwnd, margins.as_ptr());
            mica = DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                &DWMSBT_MAINWINDOW as *const u32,
                4,
            ) == 0;
        } else if build >= 22000 {
            let margins = [-1i32; 4];
            let _ = DwmExtendFrameIntoClientArea(hwnd, margins.as_ptr());
            let enabled = 1u32;
            mica = DwmSetWindowAttribute(hwnd, DWMWA_MICA_EFFECT, &enabled as *const u32, 4) == 0;
        }

        if !mica {
            let none = DWMSBT_NONE;
            let disabled = 0u32;
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &none as *const u32, 4);
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_MICA_EFFECT, &disabled as *const u32, 4);

            let accent = AccentPolicy {
                state: 4,
                flags: 2,
                gradient_color: if dark { 0xCC202020 } else { 0xCCF3F3F3 },
                animation_id: 0,
            };
            let mut data = WindowCompositionAttributeData {
                attribute: 19,
                data: &accent as *const AccentPolicy as *mut c_void,
                size: std::mem::size_of::<AccentPolicy>(),
            };
            let user32_name: Vec<u16> = "user32.dll".encode_utf16().chain(Some(0)).collect();
            let user32 = GetModuleHandleW(user32_name.as_ptr());
            if !user32.is_null() {
                let proc = GetProcAddress(user32, b"SetWindowCompositionAttribute\0".as_ptr());
                if !proc.is_null() {
                    let set_window_composition_attribute: unsafe extern "system" fn(
                        *mut c_void,
                        *mut WindowCompositionAttributeData,
                    )
                        -> i32 = std::mem::transmute(proc);
                    let _ = set_window_composition_attribute(hwnd, &mut data);
                }
            }
        }
        MICA_APPLIED.store(mica, Ordering::SeqCst);
    }
}

#[cfg(not(target_os = "windows"))]
fn apply_fluent_window(_window: &tauri::WebviewWindow, _dark: bool) {}

fn main() {
    tauri::Builder::default()
        .manage(AppState::new())
        .invoke_handler(tauri::generate_handler![
            initial_state,
            start_calculation,
            pause_calculation,
            resume_calculation,
            clear_calculation,
            set_memory_limit_mb,
            set_unlimited
        ])
        .setup(|app| {
            if let Some(window) = app.get_webview_window("main") {
                apply_fluent_window(&window, system_dark_mode());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            match event {
                WindowEvent::CloseRequested { api, .. } => {
                    let state = window.app_handle().state::<AppState>();
                    if !state.worker_alive.load(Ordering::SeqCst) {
                        return;
                    }
                    // Prevent close while we save; only one waiter thread.
                    api.prevent_close();
                    if state.closing.swap(true, Ordering::SeqCst) {
                        return;
                    }
                    if let Some(abort) = state.abort.lock().unwrap().as_ref() {
                        abort.store(true, Ordering::SeqCst);
                    }
                    if let Some(tx) = state.cmd_tx.lock().unwrap().take() {
                        let _ = tx.send(WorkerCommand::Clear);
                    }
                    let win = window.clone();
                    let alive = state.worker_alive.clone();
                    std::thread::spawn(move || {
                        let wait_until = Instant::now() + Duration::from_secs(120);
                        while alive.load(Ordering::SeqCst) && Instant::now() < wait_until {
                            std::thread::sleep(Duration::from_millis(30));
                        }
                        let _ = win.destroy();
                    });
                }
                WindowEvent::ThemeChanged(theme) => {
                    #[cfg(target_os = "windows")]
                    {
                        let dark = matches!(theme, tauri::Theme::Dark);
                        if let Some(webview) =
                            window.app_handle().get_webview_window(window.label())
                        {
                            apply_fluent_window(&webview, dark);
                        }
                    }
                    #[cfg(not(target_os = "windows"))]
                    {
                        let _ = (window, theme);
                    }
                }
                _ => {}
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running Tauri application");
}
