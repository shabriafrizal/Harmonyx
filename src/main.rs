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

use app::{AppUserEvent, HarmonyApp};
use audio::AudioEngine;
use config::{config_path, Config};
use hotkeys::HotkeyService;
use single_instance::SingleInstance;
use std::collections::HashMap;
use std::sync::{mpsc, Arc, RwLock};
use std::time::Duration;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use winit::event_loop::{EventLoop, EventLoopProxy};

fn build_tray_icon() -> Option<(
    tray_icon::TrayIcon,
    tray_icon::menu::MenuId,
    tray_icon::menu::MenuId,
    tray_icon::menu::MenuId,
    tray_icon::menu::MenuId,
)> {
    let bytes = include_bytes!("../res/logo.png");
    let img = image::load_from_memory(bytes)
        .ok()?
        .resize_exact(32, 32, image::imageops::FilterType::Lanczos3);
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let icon = tray_icon::Icon::from_rgba(rgba.into_raw(), w, h).ok()?;

    let menu = Menu::new();
    let show = MenuItem::new("Show / Hide", true, None);
    let pause = MenuItem::new("Pause / Resume", true, None);
    let stop = MenuItem::new("Stop All", true, None);
    let quit = MenuItem::new("Quit Harmony", true, None);
    let _ = menu.append(&show);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&pause);
    let _ = menu.append(&stop);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&quit);

    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("Harmony Soundboard")
        .with_icon(icon)
        .build()
        .ok()?;
    Some((
        tray,
        show.id().clone(),
        pause.id().clone(),
        stop.id().clone(),
        quit.id().clone(),
    ))
}

fn spawn_tray_listener(
    proxy: EventLoopProxy<AppUserEvent>,
    show_id: tray_icon::menu::MenuId,
    pause_id: tray_icon::menu::MenuId,
    stop_id: tray_icon::menu::MenuId,
    quit_id: tray_icon::menu::MenuId,
) {
    let tray_rx = TrayIconEvent::receiver().clone();
    let menu_rx = MenuEvent::receiver().clone();
    let _ = std::thread::Builder::new()
        .name("harmony-tray".into())
        .spawn(move || loop {
            while let Ok(ev) = tray_rx.try_recv() {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = ev
                {
                    let _ = proxy.send_event(AppUserEvent::TrayToggleWindow);
                }
            }
            while let Ok(ev) = menu_rx.try_recv() {
                if ev.id == show_id {
                    let _ = proxy.send_event(AppUserEvent::TrayToggleWindow);
                } else if ev.id == pause_id {
                    let _ = proxy.send_event(AppUserEvent::TrayPauseResume);
                } else if ev.id == stop_id {
                    let _ = proxy.send_event(AppUserEvent::TrayStopAll);
                } else if ev.id == quit_id {
                    let _ = proxy.send_event(AppUserEvent::TrayQuit);
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(30));
        });
}

fn main() {
    let start_minimized_arg = std::env::args().any(|a| a == "--minimized");
    let Ok(instance) = SingleInstance::new("Harmony") else {
        return;
    };
    if !instance.is_single() {
        return;
    }

    let config = Config::load_from_path(&config_path());
    let start_hidden = start_minimized_arg || config.settings.start_minimized;

    let Ok(event_loop) = EventLoop::<AppUserEvent>::with_user_event().build() else {
        return;
    };
    let proxy = event_loop.create_proxy();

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

    let tray_icon = build_tray_icon().map(|(tray, s, p, st, q)| {
        spawn_tray_listener(proxy.clone(), s, p, st, q);
        tray
    });

    let mut app = HarmonyApp::new(
        proxy,
        config,
        engine,
        hotkeys,
        clip_lookup,
        record_rx,
        tray_icon,
        start_hidden,
        hk_warn,
    );
    if start_hidden {
        startup::trim_working_set();
    }
    let _ = event_loop.run_app(&mut app);
}
