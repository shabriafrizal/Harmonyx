#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod audio;
mod config;
mod hotkeys;
mod media;
mod startup;
mod theme;
mod update;
mod canvas;

use app::{AppUserEvent, HarmonyxApp};
use audio::AudioEngine;
use config::Config;
use hotkeys::HotkeyService;
use single_instance::SingleInstance;
use std::collections::HashMap;
use std::sync::{mpsc, Arc, RwLock};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use winit::event_loop::{EventLoop, EventLoopProxy};

#[cfg(windows)]
const SHOW_WINDOW_EVENT_NAME: &str = "Local\\HarmonyxShowWindowEvent";

#[cfg(windows)]
fn signal_existing_instance() {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenEventW, SetEvent, EVENT_MODIFY_STATE};
    let name: Vec<u16> = OsStr::new(SHOW_WINDOW_EVENT_NAME)
        .encode_wide()
        .chain(Some(0))
        .collect();
    unsafe {
        let handle = OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr());
        if !handle.is_null() {
            SetEvent(handle);
            CloseHandle(handle);
        }
    }
}

#[cfg(windows)]
fn spawn_show_window_listener(proxy: EventLoopProxy<AppUserEvent>) {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject, INFINITE};
    let name: Vec<u16> = OsStr::new(SHOW_WINDOW_EVENT_NAME)
        .encode_wide()
        .chain(Some(0))
        .collect();
    let handle = unsafe { CreateEventW(std::ptr::null(), 0, 0, name.as_ptr()) } as usize;
    if handle == 0 {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("harmonyx-single-instance".into())
        .spawn(move || loop {
            let res = unsafe { WaitForSingleObject(handle as _, INFINITE) };
            if res == 0 {
                if proxy.send_event(AppUserEvent::ShowWindow).is_err() {
                    break;
                }
            } else {
                break;
            }
        });
}

#[cfg(not(windows))]
fn signal_existing_instance() {}

#[cfg(not(windows))]
fn spawn_show_window_listener(_proxy: EventLoopProxy<AppUserEvent>) {}

fn build_tray_icon() -> Option<tray_icon::TrayIcon> {
    let bytes = include_bytes!("../res/icon.png");
    let img = image::load_from_memory(bytes)
        .ok()?
        .resize_exact(32, 32, image::imageops::FilterType::Lanczos3);
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let icon = tray_icon::Icon::from_rgba(rgba.into_raw(), w, h).ok()?;

    let menu = Menu::new();
    let show = MenuItem::with_id("show", "Show / Hide", true, None);
    let pause = MenuItem::with_id("pause", "Pause / Resume", true, None);
    let stop = MenuItem::with_id("stop", "Stop All", true, None);
    let quit = MenuItem::with_id("quit", "Quit Harmonyx", true, None);
    let _ = menu.append(&show);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&pause);
    let _ = menu.append(&stop);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&quit);

    TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_tooltip("Harmonyx Soundboard")
        .with_icon(icon)
        .build()
        .ok()
}

fn install_tray_handlers(proxy: EventLoopProxy<AppUserEvent>) {
    let tray_proxy = proxy.clone();
    TrayIconEvent::set_event_handler(Some(move |ev: TrayIconEvent| {
        if let TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } = ev
        {
            let _ = tray_proxy.send_event(AppUserEvent::TrayToggleWindow);
        }
    }));
    MenuEvent::set_event_handler(Some(move |ev: MenuEvent| match ev.id.0.as_str() {
        "show" => {
            let _ = proxy.send_event(AppUserEvent::TrayToggleWindow);
        }
        "pause" => {
            let _ = proxy.send_event(AppUserEvent::TrayPauseResume);
        }
        "stop" => {
            let _ = proxy.send_event(AppUserEvent::TrayStopAll);
        }
        "quit" => {
            let _ = proxy.send_event(AppUserEvent::TrayQuit);
        }
        _ => {}
    }));
}

fn main() {
    let start_minimized_arg = std::env::args().any(|a| a == "--minimized");
    let Ok(instance) = SingleInstance::new("Harmonyx") else {
        return;
    };
    if !instance.is_single() {
        signal_existing_instance();
        return;
    }

    let (config, cfg_warn) = Config::load_or_migrate_with_warning();
    let start_hidden = start_minimized_arg || config.settings.start_minimized;

    let Ok(event_loop) = EventLoop::<AppUserEvent>::with_user_event().build() else {
        return;
    };
    let proxy = event_loop.create_proxy();
    spawn_show_window_listener(proxy.clone());

    let engine = AudioEngine::new(
        config.primary_device.clone(),
        config.secondary_device.clone(),
        config.volume,
        config.muted,
        config.settings.exclusive_play,
    );

    let clip_lookup = Arc::new(RwLock::new(HashMap::new()));
    let (record_tx, record_rx) = mpsc::channel();
    let wake_proxy = proxy.clone();
    let wake_ui: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        let _ = wake_proxy.send_event(AppUserEvent::Wake);
    });
    let (hotkeys, hk_warn) =
        HotkeyService::start(engine.clone(), Arc::clone(&clip_lookup), record_tx, wake_ui);

    install_tray_handlers(proxy.clone());
    let tray_icon = build_tray_icon();

    let mut startup_warns = Vec::new();
    if let Some(w) = cfg_warn {
        startup_warns.push(w);
    }
    if let Some(w) = hk_warn {
        startup_warns.push(w);
    }

    let mut app = HarmonyxApp::new(
        proxy,
        config,
        engine,
        hotkeys,
        clip_lookup,
        record_rx,
        tray_icon,
        start_hidden,
        startup_warns,
    );
    if start_hidden {
        startup::trim_working_set();
    }
    let _ = event_loop.run_app(&mut app);
    drop(app);
    drop(instance);
    // Guarantee detached background threads (e.g. startup update check) cannot keep the process alive after Quit.
    std::process::exit(0);
}
