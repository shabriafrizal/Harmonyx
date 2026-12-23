#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod config;
mod hotkeys;
mod media;
mod startup;
mod ui;
mod update;
mod widgets;

use audio::AudioEngine;
use config::{config_path, Config};
use eframe::egui::{self, ViewportBuilder, ViewportCommand};
use global_hotkey::{GlobalHotKeyEvent, HotKeyState};
use hotkeys::{HotkeyAction, HotkeyRegistry};
use single_instance::SingleInstance;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use ui::{HarmonyApp, SharedBridgeState};

fn load_app_icon_rgba() -> Option<(Vec<u8>, u32, u32)> {
    let bytes = include_bytes!("../res/logo.png");
    let img = image::load_from_memory(bytes).ok()?.resize_exact(
        64,
        64,
        image::imageops::FilterType::Lanczos3,
    );
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    Some((rgba.into_raw(), w, h))
}

fn spawn_event_bridge(
    ctx: egui::Context,
    engine: AudioEngine,
    bridge: Arc<SharedBridgeState>,
    show_id: tray_icon::menu::MenuId,
    pause_id: tray_icon::menu::MenuId,
    stop_id: tray_icon::menu::MenuId,
    quit_id: tray_icon::menu::MenuId,
) {
    let hk_rx = GlobalHotKeyEvent::receiver().clone();
    let tray_rx = TrayIconEvent::receiver().clone();
    let menu_rx = MenuEvent::receiver().clone();

    let toggle_window = |ctx: &egui::Context, bridge: &SharedBridgeState| {
        let now_visible = !bridge.window_visible.load(Ordering::Relaxed);
        bridge.window_visible.store(now_visible, Ordering::Relaxed);
        ctx.send_viewport_cmd(ViewportCommand::Visible(now_visible));
        if now_visible {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        } else {
            startup::trim_working_set();
        }
        ctx.request_repaint();
    };

    let _ = std::thread::Builder::new()
        .name("harmony-events".into())
        .spawn(move || loop {
            if bridge.shutdown.load(Ordering::Relaxed) {
                break;
            }

            while let Ok(event) = hk_rx.try_recv() {
                if event.state != HotKeyState::Pressed {
                    continue;
                }
                let action = bridge
                    .hotkey_map
                    .read()
                    .ok()
                    .and_then(|m| m.get(&event.id).copied());
                match action {
                    Some(HotkeyAction::PlayClip(clip_id)) => {
                        let target = bridge
                            .clip_lookup
                            .read()
                            .ok()
                            .and_then(|m| m.get(&clip_id).cloned());
                        if let Some(spec) = target {
                            engine.play_or_restart(clip_id, spec);
                        }
                    }
                    Some(HotkeyAction::PauseResumeAll) => engine.toggle_pause_all(),
                    Some(HotkeyAction::StopAll) => engine.stop_all(),
                    None => {}
                }
                if bridge.window_visible.load(Ordering::Relaxed) {
                    ctx.request_repaint();
                }
            }

            while let Ok(event) = tray_rx.try_recv() {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                {
                    toggle_window(&ctx, &bridge);
                }
            }

            while let Ok(event) = menu_rx.try_recv() {
                if event.id == show_id {
                    toggle_window(&ctx, &bridge);
                } else if event.id == pause_id {
                    engine.toggle_pause_all();
                    if bridge.window_visible.load(Ordering::Relaxed) {
                        ctx.request_repaint();
                    }
                } else if event.id == stop_id {
                    engine.stop_all();
                    if bridge.window_visible.load(Ordering::Relaxed) {
                        ctx.request_repaint();
                    }
                } else if event.id == quit_id {
                    bridge.shutdown.store(true, Ordering::Relaxed);
                    engine.shutdown();
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                    ctx.request_repaint();
                    return;
                }
            }

            std::thread::sleep(Duration::from_millis(25));
        });
}

fn main() -> eframe::Result<()> {
    let start_minimized_arg = std::env::args().any(|a| a == "--minimized");

    let Ok(instance) = SingleInstance::new("Harmony") else {
        return Ok(());
    };
    if !instance.is_single() {
        return Ok(());
    }

    let config = Config::load_from_path(&config_path());
    let start_hidden = start_minimized_arg || config.settings.start_minimized;

    let engine = AudioEngine::new(
        config.primary_device.clone(),
        config.secondary_device.clone(),
        config.volume,
        config.muted,
        config.settings.exclusive_play,
    );

    let icon_rgba = load_app_icon_rgba();
    let viewport_icon = icon_rgba.as_ref().map(|(rgba, w, h)| {
        Arc::new(egui::IconData {
            rgba: rgba.clone(),
            width: *w,
            height: *h,
        })
    });

    let mut viewport = ViewportBuilder::default()
        .with_title("Harmony")
        .with_inner_size([1160.0, 720.0])
        .with_min_inner_size([740.0, 480.0])
        .with_visible(!start_hidden);
    if let Some(icon) = viewport_icon {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    let tray_icon_rgba = icon_rgba;

    eframe::run_native(
        "Harmony",
        options,
        Box::new(move |cc| {
            let (hotkeys, hk_warn) = HotkeyRegistry::new();

            let tray_menu = Menu::new();
            let show_item = MenuItem::new("Show / Hide", true, None);
            let pause_item = MenuItem::new("Pause / Resume", true, None);
            let stop_item = MenuItem::new("Stop All", true, None);
            let quit_item = MenuItem::new("Quit Harmony", true, None);
            let _ = tray_menu.append(&show_item);
            let _ = tray_menu.append(&PredefinedMenuItem::separator());
            let _ = tray_menu.append(&pause_item);
            let _ = tray_menu.append(&stop_item);
            let _ = tray_menu.append(&PredefinedMenuItem::separator());
            let _ = tray_menu.append(&quit_item);

            let tray_icon = (|| {
                let (rgba, w, h) = tray_icon_rgba?;
                let icon = tray_icon::Icon::from_rgba(rgba, w, h).ok()?;
                TrayIconBuilder::new()
                    .with_menu(Box::new(tray_menu))
                    .with_tooltip("Harmony Soundboard")
                    .with_icon(icon)
                    .build()
                    .ok()
            })();

            let bridge = Arc::new(SharedBridgeState::new(!start_hidden));
            spawn_event_bridge(
                cc.egui_ctx.clone(),
                engine.clone(),
                Arc::clone(&bridge),
                show_item.id().clone(),
                pause_item.id().clone(),
                stop_item.id().clone(),
                quit_item.id().clone(),
            );

            if start_hidden {
                startup::trim_working_set();
            }

            Ok(Box::new(HarmonyApp::new(
                cc, config, engine, hotkeys, bridge, tray_icon, hk_warn,
            )))
        }),
    )
}
