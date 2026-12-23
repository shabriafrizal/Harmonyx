use crate::audio::{
    format_duration, list_output_devices, probe_duration, AudioEngine, ClipStatus, PlaybackSnapshot,
};
use crate::config::{
    cache_dir, cleanup_cached_file, downloads_dir, ClipEntry, Config,
};
use crate::hotkeys::{find_conflicts, format_egui_hotkey, HotkeyAction, HotkeyRegistry};
use crate::media::{convert_to_flac, download_from_url, find_binary, is_native_format};
use crate::startup;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2, Rect,
    RichText, Sense, Stroke, StrokeKind, Vec2, ViewportCommand,
};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

// Studio dark palette
const BG_CANVAS: Color32 = Color32::from_rgb(0x0B, 0x0E, 0x14);
const BG_PANEL: Color32 = Color32::from_rgb(0x10, 0x14, 0x1D);
const BG_CARD: Color32 = Color32::from_rgb(0x15, 0x1B, 0x26);
const BG_CARD_HOVER: Color32 = Color32::from_rgb(0x1B, 0x23, 0x32);
const BG_CONTROL: Color32 = Color32::from_rgb(0x1F, 0x28, 0x38);
const BORDER_SUBTLE: Color32 = Color32::from_rgb(0x25, 0x2F, 0x42);
const ACCENT: Color32 = Color32::from_rgb(0x00, 0xB4, 0xFF);
const ACCENT_SOFT: Color32 = Color32::from_rgb(0x0A, 0x34, 0x4A);
const PLAYING_GREEN: Color32 = Color32::from_rgb(0x10, 0xB9, 0x81);
const PAUSED_AMBER: Color32 = Color32::from_rgb(0xF5, 0x9E, 0x0B);
const DANGER_RED: Color32 = Color32::from_rgb(0xEF, 0x44, 0x44);
const DANGER_SOFT: Color32 = Color32::from_rgb(0x3F, 0x17, 0x1A);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(0xEB, 0xF0, 0xF7);
const TEXT_MUTED: Color32 = Color32::from_rgb(0x8B, 0x95, 0xA8);

#[derive(Clone, Debug)]
pub enum BackgroundEvent {
    FilesPicked(Vec<PathBuf>),
    ClipReady {
        name: String,
        path: PathBuf,
        converted_path: Option<PathBuf>,
        duration_ms: u64,
    },
    JobFinished(u64),
    Toast {
        message: String,
        is_error: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum HotkeyCaptureTarget {
    Clip(u64),
    PauseResumeAll,
    StopAll,
}

#[derive(Clone, Debug)]
struct Toast {
    message: String,
    is_error: bool,
    expires_at: Instant,
}

struct ActiveJob {
    id: u64,
    label: String,
}

#[derive(Default)]
struct ToolStatus {
    ffmpeg: Option<PathBuf>,
    ytdlp: Option<PathBuf>,
}

pub struct SharedBridgeState {
    pub hotkey_map: RwLock<HashMap<u32, HotkeyAction>>,
    pub clip_lookup: RwLock<HashMap<u64, (PathBuf, Duration)>>,
    pub window_visible: AtomicBool,
    pub shutdown: AtomicBool,
}

impl SharedBridgeState {
    pub fn new(initial_visible: bool) -> Self {
        Self {
            hotkey_map: RwLock::new(HashMap::new()),
            clip_lookup: RwLock::new(HashMap::new()),
            window_visible: AtomicBool::new(initial_visible),
            shutdown: AtomicBool::new(false),
        }
    }
}

pub struct HarmonyApp {
    config: Config,
    engine: AudioEngine,
    hotkeys: HotkeyRegistry,
    bridge: Arc<SharedBridgeState>,
    // Keep TrayIcon alive on the main thread for the entire lifetime of the app.
    _tray_icon: Option<tray_icon::TrayIcon>,
    devices: Vec<String>,
    search_query: String,
    bg_tx: Sender<BackgroundEvent>,
    bg_rx: Receiver<BackgroundEvent>,
    next_job_id: u64,
    jobs: Vec<ActiveJob>,
    toasts: Vec<Toast>,
    show_url_modal: bool,
    url_input: String,
    show_settings_modal: bool,
    ffmpeg_input: String,
    ytdlp_input: String,
    tool_status: ToolStatus,
    capture_target: Option<HotkeyCaptureTarget>,
    renaming_clip: Option<(u64, String)>,
    seek_drafts: HashMap<u64, f64>,
    last_audio_error: Option<String>,
    conflict_keys: HashSet<String>,
}

impl HarmonyApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        config: Config,
        engine: AudioEngine,
        hotkeys: HotkeyRegistry,
        bridge: Arc<SharedBridgeState>,
        tray_icon: Option<tray_icon::TrayIcon>,
        startup_warning: Option<String>,
    ) -> Self {
        apply_theme(&cc.egui_ctx);

        let (bg_tx, bg_rx) = mpsc::channel();
        let devices = list_output_devices();
        let ffmpeg_input = config.settings.ffmpeg_path.clone().unwrap_or_default();
        let ytdlp_input = config.settings.ytdlp_path.clone().unwrap_or_default();

        let mut app = Self {
            config,
            engine,
            hotkeys,
            bridge,
            _tray_icon: tray_icon,
            devices,
            search_query: String::new(),
            bg_tx,
            bg_rx,
            next_job_id: 1,
            jobs: Vec::new(),
            toasts: Vec::new(),
            show_url_modal: false,
            url_input: String::new(),
            show_settings_modal: false,
            ffmpeg_input,
            ytdlp_input,
            tool_status: ToolStatus::default(),
            capture_target: None,
            renaming_clip: None,
            seek_drafts: HashMap::new(),
            last_audio_error: None,
            conflict_keys: HashSet::new(),
        };

        if let Some(warn) = startup_warning {
            app.push_toast(warn, true);
        }

        app.recheck_tools();
        app.sync_bridge_clips();
        app.sync_hotkeys();
        app.backfill_missing_durations(&cc.egui_ctx);

        app
    }

    fn push_toast(&mut self, message: String, is_error: bool) {
        let secs = if is_error { 7 } else { 4 };
        self.toasts.push(Toast {
            message,
            is_error,
            expires_at: Instant::now() + Duration::from_secs(secs),
        });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    fn save_config(&mut self) {
        if let Err(err) = self.config.save() {
            self.push_toast(format!("Failed to save config: {err}"), true);
        }
    }

    fn sync_bridge_clips(&self) {
        if let Ok(mut map) = self.bridge.clip_lookup.write() {
            map.clear();
            for clip in &self.config.clips {
                map.insert(
                    clip.id,
                    (
                        clip.playback_path().to_path_buf(),
                        Duration::from_millis(clip.duration_ms),
                    ),
                );
            }
        }
    }

    fn sync_hotkeys(&mut self) {
        let conflicts = find_conflicts(&self.config);
        self.conflict_keys = conflicts.into_iter().map(|(k, _)| k).collect();
        let warnings = self.hotkeys.sync_from_config(&self.config);
        if let Ok(mut map) = self.bridge.hotkey_map.write() {
            *map = self.hotkeys.id_map();
        }
        for warn in warnings {
            self.push_toast(warn, true);
        }
    }

    fn recheck_tools(&mut self) {
        self.tool_status.ffmpeg = find_binary(self.config.settings.ffmpeg_path.as_deref(), &["ffmpeg"]);
        self.tool_status.ytdlp = find_binary(
            self.config.settings.ytdlp_path.as_deref(),
            &["yt-dlp", "youtube-dl"],
        );
    }

    fn start_job(&mut self, label: String) -> u64 {
        let id = self.next_job_id;
        self.next_job_id += 1;
        self.jobs.push(ActiveJob { id, label });
        id
    }

    fn backfill_missing_durations(&mut self, ctx: &egui::Context) {
        let missing: Vec<(String, PathBuf, Option<PathBuf>)> = self
            .config
            .clips
            .iter()
            .filter(|c| c.duration_ms == 0)
            .map(|c| (c.name.clone(), c.path.clone(), c.converted_path.clone()))
            .collect();
        if missing.is_empty() {
            return;
        }
        let tx = self.bg_tx.clone();
        let ctx_clone = ctx.clone();
        for (name, path, converted) in missing {
            let tx_item = tx.clone();
            let ctx_item = ctx_clone.clone();
            std::thread::spawn(move || {
                let target = converted.as_deref().unwrap_or(&path);
                if let Ok(dur) = probe_duration(target) {
                    let _ = tx_item.send(BackgroundEvent::ClipReady {
                        name,
                        path,
                        converted_path: converted,
                        duration_ms: dur.as_millis() as u64,
                    });
                    ctx_item.request_repaint();
                }
            });
        }
    }

    fn open_file_picker(&self, ctx: &egui::Context) {
        let tx = self.bg_tx.clone();
        let ctx_clone = ctx.clone();
        std::thread::spawn(move || {
            let files = rfd::FileDialog::new()
                .set_title("Add audio or media files")
                .add_filter(
                    "Audio & Video",
                    &[
                        "wav", "mp3", "flac", "ogg", "m4a", "opus", "webm", "mp4", "mkv", "aac",
                        "wma", "mov", "avi",
                    ],
                )
                .pick_files();
            if let Some(paths) = files {
                if !paths.is_empty() {
                    let _ = tx.send(BackgroundEvent::FilesPicked(paths));
                    ctx_clone.request_repaint();
                }
            }
        });
    }

    fn import_paths(&mut self, paths: Vec<PathBuf>, ctx: &egui::Context) {
        let ffmpeg_override = self.config.settings.ffmpeg_path.clone();
        for path in paths {
            if !path.is_file() {
                continue;
            }
            let display_name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Sound")
                .to_string();
            let native = is_native_format(&path);
            let job_label = if native {
                format!("Loading \"{display_name}\"...")
            } else {
                format!("Converting \"{display_name}\" with ffmpeg...")
            };
            let job_id = self.start_job(job_label);
            let tx = self.bg_tx.clone();
            let ctx_clone = ctx.clone();
            let ff_opt = ffmpeg_override.clone();
            let cdir = cache_dir();

            std::thread::spawn(move || {
                let result: Result<(Option<PathBuf>, u64), String> = (|| {
                    let converted = if native {
                        None
                    } else {
                        Some(convert_to_flac(&path, &cdir, ff_opt.as_deref())?)
                    };
                    let probe_target = converted.as_deref().unwrap_or(&path);
                    let dur = probe_duration(probe_target)?;
                    Ok((converted, dur.as_millis() as u64))
                })();

                match result {
                    Ok((converted_path, duration_ms)) => {
                        let _ = tx.send(BackgroundEvent::ClipReady {
                            name: display_name,
                            path,
                            converted_path,
                            duration_ms,
                        });
                    }
                    Err(err) => {
                        let _ = tx.send(BackgroundEvent::Toast {
                            message: err,
                            is_error: true,
                        });
                    }
                }
                let _ = tx.send(BackgroundEvent::JobFinished(job_id));
                ctx_clone.request_repaint();
            });
        }
    }

    fn start_url_download(&mut self, url: String, ctx: &egui::Context) {
        let trimmed = url.trim().to_string();
        if trimmed.is_empty() {
            self.push_toast("Enter a URL to download.".into(), true);
            return;
        }
        let job_id = self.start_job("Downloading audio from URL...".into());
        let tx = self.bg_tx.clone();
        let ctx_clone = ctx.clone();
        let dl_dir = downloads_dir();
        let ytdlp_override = self.config.settings.ytdlp_path.clone();
        let ffmpeg_override = self.config.settings.ffmpeg_path.clone();

        std::thread::spawn(move || {
            let result = (|| {
                let (name, file_path) = download_from_url(
                    &trimmed,
                    &dl_dir,
                    ytdlp_override.as_deref(),
                    ffmpeg_override.as_deref(),
                )?;
                let dur = probe_duration(&file_path)?;
                Ok::<_, String>((name, file_path, dur.as_millis() as u64))
            })();

            match result {
                Ok((name, path, duration_ms)) => {
                    let _ = tx.send(BackgroundEvent::Toast {
                        message: format!("Downloaded \"{name}\""),
                        is_error: false,
                    });
                    let _ = tx.send(BackgroundEvent::ClipReady {
                        name,
                        path,
                        converted_path: None,
                        duration_ms,
                    });
                }
                Err(err) => {
                    let _ = tx.send(BackgroundEvent::Toast {
                        message: err,
                        is_error: true,
                    });
                }
            }
            let _ = tx.send(BackgroundEvent::JobFinished(job_id));
            ctx_clone.request_repaint();
        });

        self.show_url_modal = false;
        self.url_input.clear();
    }

    fn process_background_events(&mut self, ctx: &egui::Context) {
        let mut config_dirty = false;
        let mut files_to_import: Vec<PathBuf> = Vec::new();

        while let Ok(evt) = self.bg_rx.try_recv() {
            match evt {
                BackgroundEvent::FilesPicked(paths) => files_to_import.extend(paths),
                BackgroundEvent::ClipReady {
                    name,
                    path,
                    converted_path,
                    duration_ms,
                } => {
                    if let Some(existing) = self.config.clips.iter_mut().find(|c| c.path == path) {
                        if existing.duration_ms == 0 && duration_ms > 0 {
                            existing.duration_ms = duration_ms;
                            config_dirty = true;
                        }
                        if existing.converted_path.is_none() && converted_path.is_some() {
                            existing.converted_path = converted_path;
                            config_dirty = true;
                        }
                    } else {
                        let id = self.config.allocate_id();
                        self.config.clips.push(ClipEntry {
                            id,
                            name,
                            path,
                            converted_path,
                            duration_ms,
                            hotkey: None,
                        });
                        config_dirty = true;
                    }
                }
                BackgroundEvent::JobFinished(job_id) => {
                    self.jobs.retain(|j| j.id != job_id);
                }
                BackgroundEvent::Toast { message, is_error } => {
                    self.push_toast(message, is_error);
                }
            }
        }

        if !files_to_import.is_empty() {
            self.import_paths(files_to_import, ctx);
        }

        if config_dirty {
            self.sync_bridge_clips();
            self.save_config();
        }
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if !dropped.is_empty() {
            self.import_paths(dropped, ctx);
        }
    }

    fn handle_hotkey_capture(&mut self, ctx: &egui::Context) {
        let Some(target) = self.capture_target.clone() else {
            return;
        };

        let events = ctx.input(|i| (i.modifiers, i.events.clone()));
        let (mods, evts) = events;

        for ev in evts {
            if let egui::Event::Key {
                key,
                pressed: true,
                repeat: false,
                ..
            } = ev
            {
                if key == egui::Key::Escape {
                    self.capture_target = None;
                    return;
                }
                if key == egui::Key::Backspace {
                    self.assign_hotkey(&target, None);
                    self.capture_target = None;
                    return;
                }
                if let Some(spec) = format_egui_hotkey(mods, key) {
                    self.assign_hotkey(&target, Some(spec));
                    self.capture_target = None;
                    return;
                }
            }
        }
    }

    fn assign_hotkey(&mut self, target: &HotkeyCaptureTarget, spec: Option<String>) {
        match target {
            HotkeyCaptureTarget::Clip(id) => {
                if let Some(clip) = self.config.clips.iter_mut().find(|c| c.id == *id) {
                    clip.hotkey = spec;
                }
            }
            HotkeyCaptureTarget::PauseResumeAll => {
                self.config.hotkeys.pause_resume = spec;
            }
            HotkeyCaptureTarget::StopAll => {
                self.config.hotkeys.stop_all = spec;
            }
        }
        self.save_config();
        self.sync_hotkeys();
    }

    fn remove_clip(&mut self, clip_id: u64) {
        self.engine.stop_clip(clip_id);
        self.seek_drafts.remove(&clip_id);
        if let Some(pos) = self.config.clips.iter().position(|c| c.id == clip_id) {
            let removed = self.config.clips.remove(pos);
            if let Some(converted) = removed.converted_path {
                cleanup_cached_file(&cache_dir(), &converted);
            }
            self.sync_bridge_clips();
            self.save_config();
            self.sync_hotkeys();
        }
    }

    fn move_clip(&mut self, clip_id: u64, delta: isize) {
        let Some(idx) = self.config.clips.iter().position(|c| c.id == clip_id) else {
            return;
        };
        let new_idx = idx as isize + delta;
        if new_idx < 0 || new_idx >= self.config.clips.len() as isize {
            return;
        }
        self.config.clips.swap(idx, new_idx as usize);
        self.save_config();
    }

    fn draw_top_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("top_bar")
            .frame(
                Frame::NONE
                    .fill(BG_PANEL)
                    .inner_margin(Margin::symmetric(16, 10))
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;

                    // Brand mark + title
                    let (logo_rect, _) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
                    paint_brand_mark(ui.painter(), logo_rect);
                    ui.label(
                        RichText::new("HARMONY")
                            .size(16.0)
                            .strong()
                            .color(ACCENT),
                    );
                    let count_text = format!("{}", self.config.clips.len());
                    Frame::NONE
                        .fill(BG_CONTROL)
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(7, 2))
                        .show(ui, |ui| {
                            ui.label(RichText::new(count_text).size(11.0).color(TEXT_MUTED));
                        });

                    ui.add_space(10.0);

                    // Search box
                    let search_w = (ui.available_width() - 310.0).clamp(120.0, 320.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(search_w, 28.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            let extra = if self.search_query.is_empty() { 0.0 } else { 24.0 };
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut self.search_query)
                                    .desired_width(search_w - extra)
                                    .hint_text("Search clips...")
                                    .margin(Margin::symmetric(10, 5)),
                            );
                            if !self.search_query.is_empty()
                                && ui
                                    .small_button("x")
                                    .on_hover_text("Clear search")
                                    .clicked()
                            {
                                self.search_query.clear();
                                resp.request_focus();
                            }
                        },
                    );

                    // Right-aligned primary actions
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;

                        let settings_btn = egui::Button::new(
                            RichText::new("Settings").size(13.0).color(TEXT_PRIMARY),
                        )
                        .fill(BG_CONTROL)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(7))
                        .min_size(Vec2::new(82.0, 30.0));
                        if ui.add(settings_btn).clicked() {
                            self.recheck_tools();
                            self.show_settings_modal = true;
                        }

                        let url_btn = egui::Button::new(
                            RichText::new("Import URL").size(13.0).color(TEXT_PRIMARY),
                        )
                        .fill(BG_CONTROL)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(7))
                        .min_size(Vec2::new(96.0, 30.0));
                        if ui.add(url_btn).clicked() {
                            self.recheck_tools();
                            self.show_url_modal = true;
                        }

                        let add_btn = egui::Button::new(
                            RichText::new("+ Add Files")
                                .size(13.0)
                                .strong()
                                .color(Color32::from_rgb(0x06, 0x10, 0x18)),
                        )
                        .fill(ACCENT)
                        .corner_radius(CornerRadius::same(7))
                        .min_size(Vec2::new(98.0, 30.0));
                        if ui.add(add_btn).clicked() {
                            self.open_file_picker(ctx);
                        }
                    });
                });
            });
    }

    fn draw_banners(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        self.toasts.retain(|t| t.expires_at > now);

        if self.jobs.is_empty() && self.toasts.is_empty() {
            return;
        }

        egui::TopBottomPanel::top("status_banners")
            .frame(
                Frame::NONE
                    .fill(BG_CANVAS)
                    .inner_margin(Margin::symmetric(16, 6)),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                for job in &self.jobs {
                    Frame::NONE
                        .fill(ACCENT_SOFT)
                        .stroke(Stroke::new(1.0_f32, ACCENT.linear_multiply(0.5)))
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(Margin::symmetric(12, 6))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(RichText::new(&job.label).size(12.5).color(TEXT_PRIMARY));
                            });
                        });
                }

                let mut dismiss_idx = None;
                for (i, toast) in self.toasts.iter().enumerate() {
                    let (bg, border, text_color) = if toast.is_error {
                        (DANGER_SOFT, DANGER_RED, Color32::from_rgb(0xFC, 0xA5, 0xA5))
                    } else {
                        (
                            Color32::from_rgb(0x0F, 0x29, 0x22),
                            PLAYING_GREEN,
                            Color32::from_rgb(0xA7, 0xF3, 0xD0),
                        )
                    };
                    Frame::NONE
                        .fill(bg)
                        .stroke(Stroke::new(1.0_f32, border))
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(Margin::symmetric(12, 6))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&toast.message).size(12.5).color(text_color));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.small_button("Dismiss").clicked() {
                                        dismiss_idx = Some(i);
                                    }
                                });
                            });
                        });
                }
                if let Some(i) = dismiss_idx {
                    self.toasts.remove(i);
                }
            });
    }

    fn draw_bottom_mixer(&mut self, ctx: &egui::Context, snapshot: &PlaybackSnapshot) {
        let mut device_changed = false;
        let mut vol_changed = false;

        egui::TopBottomPanel::bottom("bottom_mixer")
            .frame(
                Frame::NONE
                    .fill(BG_PANEL)
                    .inner_margin(Margin::symmetric(16, 10))
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    // Left: dual device & volume mixer
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;

                        // Primary row
                        ui.horizontal(|ui| {
                            ui.allocate_ui_with_layout(
                                Vec2::new(72.0, 22.0),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new("Primary").size(12.5).strong().color(TEXT_MUTED),
                                    );
                                },
                            );

                            let current_label = self
                                .config
                                .primary_device
                                .as_deref()
                                .unwrap_or("Default");
                            egui::ComboBox::from_id_salt("primary_device_combo")
                                .width(220.0)
                                .selected_text(current_label)
                                .show_ui(ui, |ui| {
                                    if ui
                                        .selectable_value(
                                            &mut self.config.primary_device,
                                            None,
                                            "Default",
                                        )
                                        .clicked()
                                    {
                                        device_changed = true;
                                    }
                                    for dev in &self.devices {
                                        if ui
                                            .selectable_value(
                                                &mut self.config.primary_device,
                                                Some(dev.clone()),
                                                dev,
                                            )
                                            .clicked()
                                        {
                                            device_changed = true;
                                        }
                                    }
                                });

                            if icon_button(
                                ui,
                                IconKind::Speaker(!self.config.muted.0),
                                if self.config.muted.0 { DANGER_RED } else { TEXT_PRIMARY },
                                "Mute / unmute primary output",
                            )
                            .clicked()
                            {
                                self.config.muted.0 = !self.config.muted.0;
                                vol_changed = true;
                            }

                            let mut pct = (self.config.volume.0 * 100.0).round();
                            if ui
                                .add(
                                    egui::Slider::new(&mut pct, 0.0..=100.0)
                                        .show_value(false)
                                        .fixed_decimals(0),
                                )
                                .changed()
                            {
                                self.config.volume.0 = pct / 100.0;
                                vol_changed = true;
                            }
                            ui.label(
                                RichText::new(format!("{pct:3.0}%"))
                                    .monospace()
                                    .size(12.0)
                                    .color(TEXT_MUTED),
                            );

                            if icon_button(ui, IconKind::Restart, TEXT_MUTED, "Refresh audio devices")
                                .clicked()
                            {
                                self.devices = list_output_devices();
                                self.push_toast("Refreshed audio devices.".into(), false);
                            }
                        });

                        // Secondary row
                        ui.horizontal(|ui| {
                            ui.allocate_ui_with_layout(
                                Vec2::new(72.0, 22.0),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new("Mic / Out 2")
                                            .size(12.5)
                                            .strong()
                                            .color(TEXT_MUTED),
                                    );
                                },
                            );

                            let current_label = self
                                .config
                                .secondary_device
                                .as_deref()
                                .unwrap_or("None (Disabled)");
                            egui::ComboBox::from_id_salt("secondary_device_combo")
                                .width(220.0)
                                .selected_text(current_label)
                                .show_ui(ui, |ui| {
                                    if ui
                                        .selectable_value(
                                            &mut self.config.secondary_device,
                                            None,
                                            "None (Disabled)",
                                        )
                                        .clicked()
                                    {
                                        device_changed = true;
                                    }
                                    for dev in &self.devices {
                                        if ui
                                            .selectable_value(
                                                &mut self.config.secondary_device,
                                                Some(dev.clone()),
                                                dev,
                                            )
                                            .clicked()
                                        {
                                            device_changed = true;
                                        }
                                    }
                                });

                            if icon_button(
                                ui,
                                IconKind::Speaker(!self.config.muted.1),
                                if self.config.muted.1 { DANGER_RED } else { TEXT_PRIMARY },
                                "Mute / unmute secondary output",
                            )
                            .clicked()
                            {
                                self.config.muted.1 = !self.config.muted.1;
                                vol_changed = true;
                            }

                            let mut pct = (self.config.volume.1 * 100.0).round();
                            if ui
                                .add(
                                    egui::Slider::new(&mut pct, 0.0..=100.0)
                                        .show_value(false)
                                        .fixed_decimals(0),
                                )
                                .changed()
                            {
                                self.config.volume.1 = pct / 100.0;
                                vol_changed = true;
                            }
                            ui.label(
                                RichText::new(format!("{pct:3.0}%"))
                                    .monospace()
                                    .size(12.0)
                                    .color(TEXT_MUTED),
                            );
                        });
                    });

                    // Right: Global Pause / Resume & Stop All transport controls
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;

                        let stop_key = self
                            .config
                            .hotkeys
                            .stop_all
                            .as_deref()
                            .unwrap_or("No key");
                        let stop_active = snapshot.active_count > 0;
                        let stop_btn = egui::Button::new(
                            RichText::new(format!("STOP ALL\n{stop_key}"))
                                .size(11.5)
                                .strong()
                                .color(if stop_active {
                                    Color32::WHITE
                                } else {
                                    TEXT_MUTED
                                }),
                        )
                        .fill(if stop_active { DANGER_RED } else { BG_CONTROL })
                        .stroke(Stroke::new(
                            1.0_f32,
                            if stop_active { DANGER_RED } else { BORDER_SUBTLE },
                        ))
                        .corner_radius(CornerRadius::same(8))
                        .min_size(Vec2::new(106.0, 46.0));
                        if ui.add_enabled(stop_active, stop_btn).clicked() {
                            self.engine.stop_all();
                        }

                        let pause_label = if snapshot.any_paused && !snapshot.any_playing {
                            "RESUME"
                        } else {
                            "PAUSE"
                        };
                        let pause_key = self
                            .config
                            .hotkeys
                            .pause_resume
                            .as_deref()
                            .unwrap_or("No key");
                        let pause_btn = egui::Button::new(
                            RichText::new(format!("{pause_label}\n{pause_key}"))
                                .size(11.5)
                                .strong()
                                .color(if stop_active {
                                    TEXT_PRIMARY
                                } else {
                                    TEXT_MUTED
                                }),
                        )
                        .fill(if snapshot.any_paused && !snapshot.any_playing {
                            PAUSED_AMBER.linear_multiply(0.25)
                        } else {
                            BG_CONTROL
                        })
                        .stroke(Stroke::new(
                            1.0_f32,
                            if snapshot.any_paused && !snapshot.any_playing {
                                PAUSED_AMBER
                            } else {
                                BORDER_SUBTLE
                            },
                        ))
                        .corner_radius(CornerRadius::same(8))
                        .min_size(Vec2::new(106.0, 46.0));
                        if ui.add_enabled(stop_active, pause_btn).clicked() {
                            self.engine.toggle_pause_all();
                        }
                    });
                });
            });

        if device_changed {
            self.engine.set_devices(
                self.config.primary_device.clone(),
                self.config.secondary_device.clone(),
            );
            self.save_config();
        }
        if vol_changed {
            self.engine.set_volumes(
                self.config.volume.0,
                self.config.volume.1,
                self.config.muted.0,
                self.config.muted.1,
            );
            self.save_config();
        }
    }

    fn draw_clip_grid(&mut self, ctx: &egui::Context, snapshot: &PlaybackSnapshot) {
        let query = self.search_query.trim().to_ascii_lowercase();
        let filtered_ids: Vec<u64> = self
            .config
            .clips
            .iter()
            .filter(|c| query.is_empty() || c.name.to_ascii_lowercase().contains(&query))
            .map(|c| c.id)
            .collect();

        let mut remove_id: Option<u64> = None;
        let mut move_action: Option<(u64, isize)> = None;
        let mut commit_rename: Option<(u64, String)> = None;
        let mut cancel_rename = false;

        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(BG_CANVAS).inner_margin(Margin::same(16)))
            .show(ctx, |ui| {
                if self.config.clips.is_empty() {
                    self.draw_empty_state(ui, ctx);
                    return;
                }
                if filtered_ids.is_empty() {
                    ui.centered_and_justified(|ui| {
                        ui.label(
                            RichText::new("No clips match your search.")
                                .size(14.0)
                                .color(TEXT_MUTED),
                        );
                    });
                    return;
                }

                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let avail = ui.available_width();
                        let cols = ((avail / 340.0).floor() as usize).clamp(1, 4);
                        let spacing = 12.0;
                        let card_width =
                            ((avail - spacing * (cols as f32 - 1.0)) / cols as f32).max(240.0);

                        egui::Grid::new("soundboard_grid")
                            .num_columns(cols)
                            .spacing(Vec2::splat(spacing))
                            .show(ui, |ui| {
                                for (idx, clip_id) in filtered_ids.iter().enumerate() {
                                    if let Some(clip) =
                                        self.config.clips.iter().find(|c| c.id == *clip_id).cloned()
                                    {
                                        let state = snapshot.clips.get(&clip.id);
                                        self.draw_clip_card(
                                            ui,
                                            &clip,
                                            state,
                                            card_width,
                                            &mut remove_id,
                                            &mut move_action,
                                            &mut commit_rename,
                                            &mut cancel_rename,
                                        );
                                    }
                                    if (idx + 1) % cols == 0 {
                                        ui.end_row();
                                    }
                                }
                            });
                    });
            });

        if cancel_rename {
            self.renaming_clip = None;
        }
        if let Some((id, new_name)) = commit_rename {
            let trimmed = new_name.trim().to_string();
            if !trimmed.is_empty() {
                if let Some(clip) = self.config.clips.iter_mut().find(|c| c.id == id) {
                    clip.name = trimmed;
                    self.save_config();
                }
            }
            self.renaming_clip = None;
        }
        if let Some((id, delta)) = move_action {
            self.move_clip(id, delta);
        }
        if let Some(id) = remove_id {
            self.remove_clip(id);
        }
    }

    fn draw_empty_state(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.25).max(32.0));
            Frame::NONE
                .fill(BG_CARD)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(Margin::symmetric(40, 32))
                .show(ui, |ui| {
                    ui.set_max_width(420.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("Your soundboard is empty")
                                .size(20.0)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(
                                "Drop audio or video files anywhere in this window, add files from disk, or import a clip from YouTube.",
                            )
                            .size(13.5)
                            .color(TEXT_MUTED),
                        );
                        ui.add_space(18.0);
                        ui.horizontal(|ui| {
                            ui.add_space(45.0);
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("+ Add Audio Files")
                                            .size(13.5)
                                            .strong()
                                            .color(Color32::from_rgb(0x06, 0x10, 0x18)),
                                    )
                                    .fill(ACCENT)
                                    .corner_radius(CornerRadius::same(8))
                                    .min_size(Vec2::new(148.0, 36.0)),
                                )
                                .clicked()
                            {
                                self.open_file_picker(ctx);
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Import URL")
                                            .size(13.5)
                                            .color(TEXT_PRIMARY),
                                    )
                                    .fill(BG_CONTROL)
                                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                    .corner_radius(CornerRadius::same(8))
                                    .min_size(Vec2::new(124.0, 36.0)),
                                )
                                .clicked()
                            {
                                self.recheck_tools();
                                self.show_url_modal = true;
                            }
                        });
                        ui.add_space(14.0);
                        ui.label(
                            RichText::new("Supports WAV, MP3, FLAC, OGG directly — other formats auto-convert via ffmpeg")
                                .size(11.5)
                                .color(TEXT_MUTED),
                        );
                    });
                });
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_clip_card(
        &mut self,
        ui: &mut egui::Ui,
        clip: &ClipEntry,
        state: Option<&crate::audio::ClipPlaybackState>,
        width: f32,
        remove_id: &mut Option<u64>,
        move_action: &mut Option<(u64, isize)>,
        commit_rename: &mut Option<(u64, String)>,
        cancel_rename: &mut bool,
    ) {
        let status = state.map(|s| s.status).unwrap_or(ClipStatus::Stopped);
        let duration = Duration::from_millis(clip.duration_ms);
        let position = state.map(|s| s.position).unwrap_or(Duration::ZERO);
        let border_color = match status {
            ClipStatus::Playing => PLAYING_GREEN,
            ClipStatus::Paused => PAUSED_AMBER,
            ClipStatus::Stopped => BORDER_SUBTLE,
        };
        let border_width = if status == ClipStatus::Stopped { 1.0_f32 } else { 1.5_f32 };
        let is_renaming = self
            .renaming_clip
            .as_ref()
            .is_some_and(|(id, _)| *id == clip.id);

        Frame::NONE
            .fill(if status == ClipStatus::Playing {
                BG_CARD_HOVER
            } else {
                BG_CARD
            })
            .stroke(Stroke::new(border_width, border_color))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.set_width((width - 24.0).max(200.0));
                ui.spacing_mut().item_spacing.y = 10.0;

                // Header row: status dot, title, hotkey chip, reorder & remove
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;

                    let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                    let dot_color = match status {
                        ClipStatus::Playing => PLAYING_GREEN,
                        ClipStatus::Paused => PAUSED_AMBER,
                        ClipStatus::Stopped => Color32::from_rgb(0x47, 0x52, 0x67),
                    };
                    ui.painter()
                        .circle_filled(dot_rect.center(), 4.5, dot_color);

                    let right_controls_w = 148.0;
                    let title_w = (ui.available_width() - right_controls_w).max(60.0);

                    if is_renaming {
                        if let Some((_, ref mut draft)) = self.renaming_clip {
                            let resp = ui.add(
                                egui::TextEdit::singleline(draft)
                                    .desired_width(title_w)
                                    .margin(Margin::symmetric(4, 2)),
                            );
                            resp.request_focus();
                            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                *cancel_rename = true;
                            } else if ui.input(|i| i.key_pressed(egui::Key::Enter))
                                || resp.lost_focus()
                            {
                                *commit_rename = Some((clip.id, draft.clone()));
                            }
                        }
                    } else {
                        let title_resp = ui.add_sized(
                            [title_w, 20.0],
                            egui::Label::new(
                                RichText::new(&clip.name)
                                    .size(13.5)
                                    .strong()
                                    .color(TEXT_PRIMARY),
                            )
                            .truncate(),
                        );
                        if title_resp.double_clicked() {
                            self.renaming_clip = Some((clip.id, clip.name.clone()));
                        }
                        title_resp.on_hover_text(format!(
                            "{}\n(Double-click to rename)",
                            clip.path.display()
                        ));
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;

                        if icon_button(ui, IconKind::Close, TEXT_MUTED, "Remove clip").clicked() {
                            *remove_id = Some(clip.id);
                        }
                        if ui
                            .add(
                                egui::Button::new(RichText::new("v").size(10.0).color(TEXT_MUTED))
                                    .fill(Color32::TRANSPARENT)
                                    .min_size(Vec2::new(16.0, 20.0)),
                            )
                            .on_hover_text("Move down")
                            .clicked()
                        {
                            *move_action = Some((clip.id, 1));
                        }
                        if ui
                            .add(
                                egui::Button::new(RichText::new("^").size(10.0).color(TEXT_MUTED))
                                    .fill(Color32::TRANSPARENT)
                                    .min_size(Vec2::new(16.0, 20.0)),
                            )
                            .on_hover_text("Move up")
                            .clicked()
                        {
                            *move_action = Some((clip.id, -1));
                        }

                        // Hotkey chip
                        let capturing =
                            self.capture_target == Some(HotkeyCaptureTarget::Clip(clip.id));
                        let has_conflict = clip
                            .hotkey
                            .as_deref()
                            .and_then(|s| crate::hotkeys::normalize_hotkey_spec(s).ok())
                            .is_some_and(|norm| self.conflict_keys.contains(&norm));

                        let chip_text = if capturing {
                            "Press key..."
                        } else {
                            clip.hotkey.as_deref().unwrap_or("Set Key")
                        };
                        let chip_bg = if capturing {
                            ACCENT_SOFT
                        } else if has_conflict {
                            DANGER_SOFT
                        } else {
                            BG_CONTROL
                        };
                        let chip_border = if capturing {
                            ACCENT
                        } else if has_conflict {
                            DANGER_RED
                        } else {
                            BORDER_SUBTLE
                        };
                        let chip_resp = ui.add(
                            egui::Button::new(
                                RichText::new(chip_text).size(11.0).color(if capturing {
                                    ACCENT
                                } else if has_conflict {
                                    DANGER_RED
                                } else if clip.hotkey.is_some() {
                                    TEXT_PRIMARY
                                } else {
                                    TEXT_MUTED
                                }),
                            )
                            .fill(chip_bg)
                            .stroke(Stroke::new(1.0_f32, chip_border))
                            .corner_radius(CornerRadius::same(5))
                            .min_size(Vec2::new(62.0, 22.0)),
                        );
                        if chip_resp.clicked() {
                            self.capture_target = if capturing {
                                None
                            } else {
                                Some(HotkeyCaptureTarget::Clip(clip.id))
                            };
                        }
                        chip_resp.on_hover_text(if has_conflict {
                            "Duplicate hotkey! Click to reassign, Backspace to clear."
                        } else {
                            "Click to bind global hotkey (Backspace clears, Esc cancels)."
                        });
                    });
                });

                // Controls & Seek row
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;

                    let play_icon = if status == ClipStatus::Playing {
                        IconKind::Pause
                    } else {
                        IconKind::Play
                    };
                    let play_fill = if status == ClipStatus::Playing {
                        PLAYING_GREEN
                    } else {
                        ACCENT
                    };
                    if transport_circle_button(
                        ui,
                        play_icon,
                        play_fill,
                        Color32::from_rgb(0x06, 0x10, 0x18),
                        if status == ClipStatus::Playing {
                            "Pause"
                        } else {
                            "Play"
                        },
                    )
                    .clicked()
                    {
                        self.engine.toggle_play_pause(
                            clip.id,
                            clip.playback_path().to_path_buf(),
                            duration,
                        );
                    }

                    if transport_small_button(ui, IconKind::Restart, "Restart from 00:00").clicked()
                    {
                        self.engine.restart(
                            clip.id,
                            clip.playback_path().to_path_buf(),
                            duration,
                        );
                    }

                    if transport_small_button(ui, IconKind::Stop, "Stop").clicked() {
                        self.engine.stop_clip(clip.id);
                    }

                    let total_secs = duration.as_secs_f64().max(0.01);
                    let display_secs = self
                        .seek_drafts
                        .get(&clip.id)
                        .copied()
                        .unwrap_or_else(|| position.as_secs_f64().min(total_secs));
                    let mut slider_val = display_secs;

                    let time_text = format!(
                        "{} / {}",
                        format_duration(Duration::from_secs_f64(slider_val)),
                        format_duration(duration)
                    );
                    let slider_w = (ui.available_width() - 88.0).max(60.0);

                    let prev_spacing = ui.spacing().slider_width;
                    ui.spacing_mut().slider_width = slider_w;
                    let slider_resp = ui.add(
                        egui::Slider::new(&mut slider_val, 0.0..=total_secs)
                            .show_value(false)
                            .trailing_fill(true),
                    );
                    ui.spacing_mut().slider_width = prev_spacing;

                    if slider_resp.dragged() {
                        self.seek_drafts.insert(clip.id, slider_val);
                    } else if slider_resp.drag_stopped()
                        || (slider_resp.changed() && !slider_resp.dragged())
                    {
                        let target = Duration::from_secs_f64(slider_val);
                        self.seek_drafts.remove(&clip.id);
                        self.engine.seek(
                            clip.id,
                            clip.playback_path().to_path_buf(),
                            duration,
                            target,
                        );
                    } else if self.seek_drafts.contains_key(&clip.id) && !slider_resp.dragged() {
                        self.seek_drafts.remove(&clip.id);
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(time_text)
                                .monospace()
                                .size(11.0)
                                .color(TEXT_MUTED),
                        );
                    });
                });
            });
    }

    fn draw_drag_overlay(&self, ctx: &egui::Context) {
        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
        if !hovering {
            return;
        }
        let rect = ctx.screen_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("drag_overlay"),
        ));
        painter.rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(11, 14, 20, 210));
        let inner = rect.shrink(24.0);
        painter.rect_stroke(
            inner,
            CornerRadius::same(14),
            Stroke::new(2.0_f32, ACCENT),
            StrokeKind::Inside,
        );
        painter.text(
            inner.center(),
            Align2::CENTER_CENTER,
            "Drop audio or video files to add to Harmony",
            FontId::proportional(20.0),
            TEXT_PRIMARY,
        );
    }

    fn draw_url_modal(&mut self, ctx: &egui::Context) {
        if !self.show_url_modal {
            return;
        }
        let mut open = self.show_url_modal;
        let mut submit = false;
        egui::Window::new("Import Audio from URL")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(460.0, 170.0))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                ui.label(
                    RichText::new("Paste a YouTube or supported media URL (single clip, --no-playlist):")
                        .size(12.5)
                        .color(TEXT_MUTED),
                );
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut self.url_input)
                        .desired_width(f32::INFINITY)
                        .hint_text("https://www.youtube.com/watch?v=..."),
                );
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    submit = true;
                }

                ui.horizontal(|ui| {
                    tool_badge(ui, "yt-dlp / youtube-dl", self.tool_status.ytdlp.is_some());
                    tool_badge(ui, "ffmpeg", self.tool_status.ffmpeg.is_some());
                });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Download & Add")
                                    .strong()
                                    .color(Color32::from_rgb(0x06, 0x10, 0x18)),
                            )
                            .fill(ACCENT)
                            .corner_radius(CornerRadius::same(6)),
                        )
                        .clicked()
                    {
                        submit = true;
                    }
                    if ui.button("Cancel").clicked() {
                        self.show_url_modal = false;
                    }
                });
            });

        if !open {
            self.show_url_modal = false;
        }
        if submit {
            let url = self.url_input.clone();
            self.start_url_download(url, ctx);
        }
    }

    fn draw_settings_modal(&mut self, ctx: &egui::Context) {
        if !self.show_settings_modal {
            return;
        }
        let mut open = self.show_settings_modal;
        let mut startup_dirty = false;
        let mut settings_dirty = false;
        let mut recheck = false;

        egui::Window::new("Settings")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(500.0, 380.0))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;

                // Startup & tray
                ui.label(RichText::new("Startup & System Tray").strong().color(ACCENT));
                if ui
                    .checkbox(
                        &mut self.config.settings.start_with_windows,
                        "Start Harmony automatically with Windows",
                    )
                    .changed()
                {
                    startup_dirty = true;
                    settings_dirty = true;
                }
                if ui
                    .checkbox(
                        &mut self.config.settings.start_minimized,
                        "Start minimized to system tray (lowest idle RAM)",
                    )
                    .changed()
                {
                    if self.config.settings.start_with_windows {
                        startup_dirty = true;
                    }
                    settings_dirty = true;
                }
                if ui
                    .checkbox(
                        &mut self.config.settings.close_to_tray,
                        "Close button hides Harmony to the system tray",
                    )
                    .changed()
                {
                    settings_dirty = true;
                }

                ui.separator();

                // Global transport hotkeys
                ui.label(RichText::new("Global Transport Hotkeys").strong().color(ACCENT));
                self.draw_global_hotkey_row(
                    ui,
                    "Pause / Resume All",
                    HotkeyCaptureTarget::PauseResumeAll,
                );
                self.draw_global_hotkey_row(ui, "Stop All", HotkeyCaptureTarget::StopAll);

                ui.separator();

                // External tools
                ui.horizontal(|ui| {
                    ui.label(RichText::new("External Tools").strong().color(ACCENT));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("Re-check").clicked() {
                            recheck = true;
                        }
                    });
                });

                ui.horizontal(|ui| {
                    tool_badge(ui, "ffmpeg", self.tool_status.ffmpeg.is_some());
                    ui.add(
                        egui::TextEdit::singleline(&mut self.ffmpeg_input)
                            .desired_width(240.0)
                            .hint_text("Auto-detect from PATH"),
                    );
                    if ui.small_button("Browse").clicked() {
                        if let Some(p) = rfd::FileDialog::new().pick_file() {
                            self.ffmpeg_input = p.display().to_string();
                            settings_dirty = true;
                            recheck = true;
                        }
                    }
                });

                ui.horizontal(|ui| {
                    tool_badge(ui, "yt-dlp", self.tool_status.ytdlp.is_some());
                    ui.add(
                        egui::TextEdit::singleline(&mut self.ytdlp_input)
                            .desired_width(240.0)
                            .hint_text("Auto-detect (yt-dlp / youtube-dl)"),
                    );
                    if ui.small_button("Browse").clicked() {
                        if let Some(p) = rfd::FileDialog::new().pick_file() {
                            self.ytdlp_input = p.display().to_string();
                            settings_dirty = true;
                            recheck = true;
                        }
                    }
                });

                let ff_norm = opt_non_empty(&self.ffmpeg_input);
                let yt_norm = opt_non_empty(&self.ytdlp_input);
                if ff_norm != self.config.settings.ffmpeg_path {
                    self.config.settings.ffmpeg_path = ff_norm;
                    settings_dirty = true;
                }
                if yt_norm != self.config.settings.ytdlp_path {
                    self.config.settings.ytdlp_path = yt_norm;
                    settings_dirty = true;
                }
            });

        if !open {
            self.show_settings_modal = false;
        }
        if recheck {
            self.recheck_tools();
        }
        if startup_dirty {
            if let Err(err) = startup::set_startup_enabled(
                self.config.settings.start_with_windows,
                self.config.settings.start_minimized,
            ) {
                self.push_toast(err, true);
            }
        }
        if settings_dirty {
            self.save_config();
        }
    }

    fn draw_global_hotkey_row(
        &mut self,
        ui: &mut egui::Ui,
        label: &str,
        target: HotkeyCaptureTarget,
    ) {
        let current = match &target {
            HotkeyCaptureTarget::PauseResumeAll => self.config.hotkeys.pause_resume.clone(),
            HotkeyCaptureTarget::StopAll => self.config.hotkeys.stop_all.clone(),
            HotkeyCaptureTarget::Clip(_) => None,
        };
        let capturing = self.capture_target.as_ref() == Some(&target);
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(150.0, 24.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.label(label);
                },
            );
            let txt = if capturing {
                "Press key combo..."
            } else {
                current.as_deref().unwrap_or("Not bound")
            };
            if ui
                .add(
                    egui::Button::new(RichText::new(txt).color(if capturing {
                        ACCENT
                    } else {
                        TEXT_PRIMARY
                    }))
                    .fill(if capturing { ACCENT_SOFT } else { BG_CONTROL })
                    .stroke(Stroke::new(1.0_f32, if capturing { ACCENT } else { BORDER_SUBTLE }))
                    .min_size(Vec2::new(150.0, 26.0)),
                )
                .clicked()
            {
                self.capture_target = if capturing { None } else { Some(target.clone()) };
            }
            if current.is_some() && ui.small_button("Clear").clicked() {
                self.assign_hotkey(&target, None);
            }
        });
    }
}

impl eframe::App for HarmonyApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Intercept window close so clicking 'X' hides to tray for low idle RAM.
        if ctx.input(|i| i.viewport().close_requested())
            && !self.bridge.shutdown.load(Ordering::Relaxed)
            && self.config.settings.close_to_tray
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            self.bridge.window_visible.store(false, Ordering::Relaxed);
            startup::trim_working_set();
            return;
        }

        self.process_background_events(ctx);
        self.handle_dropped_files(ctx);
        self.handle_hotkey_capture(ctx);

        let snapshot = self.engine.snapshot();
        if snapshot.last_error != self.last_audio_error {
            if let Some(err) = snapshot.last_error.clone() {
                self.push_toast(err, true);
            }
            self.last_audio_error = snapshot.last_error.clone();
        }

        self.draw_top_bar(ctx);
        self.draw_banners(ctx);
        self.draw_bottom_mixer(ctx, &snapshot);
        self.draw_clip_grid(ctx, &snapshot);
        self.draw_drag_overlay(ctx);
        self.draw_url_modal(ctx);
        self.draw_settings_modal(ctx);

        // Event-driven repainting: 0 Hz when completely idle, ~15 Hz only while animating playback/jobs.
        if self.bridge.window_visible.load(Ordering::Relaxed) {
            if snapshot.any_playing || !self.jobs.is_empty() {
                ctx.request_repaint_after(Duration::from_millis(66));
            } else if let Some(soonest) = self.toasts.iter().map(|t| t.expires_at).min() {
                ctx.request_repaint_after(soonest.saturating_duration_since(Instant::now()));
            }
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.engine.shutdown();
    }
}

fn opt_non_empty(s: &str) -> Option<String> {
    let t = s.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}

fn apply_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = BG_PANEL;
    visuals.panel_fill = BG_CANVAS;
    visuals.extreme_bg_color = BG_CARD;
    visuals.override_text_color = Some(TEXT_PRIMARY);
    visuals.widgets.noninteractive.bg_fill = BG_CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.inactive.bg_fill = BG_CONTROL;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(6);
    visuals.widgets.hovered.bg_fill = BG_CARD_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT.linear_multiply(0.7));
    visuals.widgets.hovered.corner_radius = CornerRadius::same(6);
    visuals.widgets.active.bg_fill = ACCENT_SOFT;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.selection.bg_fill = ACCENT.linear_multiply(0.35);
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    ctx.set_visuals(visuals);
}

fn tool_badge(ui: &mut egui::Ui, name: &str, found: bool) {
    let (bg, fg, txt) = if found {
        (
            Color32::from_rgb(0x0F, 0x29, 0x22),
            PLAYING_GREEN,
            format!("{name}: OK"),
        )
    } else {
        (DANGER_SOFT, DANGER_RED, format!("{name}: Missing"))
    };
    Frame::NONE
        .fill(bg)
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.label(RichText::new(txt).size(11.0).strong().color(fg));
        });
}

#[derive(Clone, Copy)]
enum IconKind {
    Play,
    Pause,
    Stop,
    Restart,
    Close,
    Speaker(bool),
}

fn paint_brand_mark(painter: &egui::Painter, rect: Rect) {
    painter.rect_filled(rect, CornerRadius::same(5), ACCENT_SOFT);
    let bars = [(0.22, 0.35), (0.50, 0.72), (0.78, 0.48)];
    for (fx, fh) in bars {
        let x = rect.left() + rect.width() * fx;
        let half = rect.height() * fh * 0.5;
        painter.line_segment(
            [Pos2::new(x, rect.center().y - half), Pos2::new(x, rect.center().y + half)],
            Stroke::new(2.4_f32, ACCENT),
        );
    }
}

fn transport_circle_button(
    ui: &mut egui::Ui,
    icon: IconKind,
    fill: Color32,
    fg: Color32,
    tooltip: &str,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
    let bg = if resp.hovered() {
        fill.linear_multiply(1.12)
    } else {
        fill
    };
    ui.painter().circle_filled(rect.center(), 14.5, bg);
    paint_icon(ui.painter(), rect.shrink(8.0), icon, fg);
    resp.on_hover_text(tooltip)
}

fn transport_small_button(ui: &mut egui::Ui, icon: IconKind, tooltip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
    let bg = if resp.hovered() {
        BG_CARD_HOVER
    } else {
        BG_CONTROL
    };
    ui.painter().rect_filled(rect, CornerRadius::same(6), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0_f32, if resp.hovered() { ACCENT } else { BORDER_SUBTLE }),
        StrokeKind::Inside,
    );
    paint_icon(ui.painter(), rect.shrink(7.0), icon, TEXT_PRIMARY);
    resp.on_hover_text(tooltip)
}

fn icon_button(
    ui: &mut egui::Ui,
    icon: IconKind,
    color: Color32,
    tooltip: &str,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), BG_CONTROL);
    }
    paint_icon(ui.painter(), rect.shrink(5.0), icon, color);
    resp.on_hover_text(tooltip)
}

fn paint_icon(painter: &egui::Painter, rect: Rect, icon: IconKind, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.5;
    match icon {
        IconKind::Play => {
            let pts = vec![
                Pos2::new(c.x - r * 0.55, c.y - r * 0.85),
                Pos2::new(c.x - r * 0.55, c.y + r * 0.85),
                Pos2::new(c.x + r * 0.85, c.y),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        IconKind::Pause => {
            let w = r * 0.42;
            let h = r * 0.82;
            painter.rect_filled(
                Rect::from_center_size(Pos2::new(c.x - r * 0.45, c.y), Vec2::new(w, h * 2.0)),
                CornerRadius::same(1),
                color,
            );
            painter.rect_filled(
                Rect::from_center_size(Pos2::new(c.x + r * 0.45, c.y), Vec2::new(w, h * 2.0)),
                CornerRadius::same(1),
                color,
            );
        }
        IconKind::Stop => {
            painter.rect_filled(
                Rect::from_center_size(c, Vec2::splat(r * 1.45)),
                CornerRadius::same(2),
                color,
            );
        }
        IconKind::Restart => {
            let steps = 16;
            let start = std::f32::consts::FRAC_PI_4;
            let end = start + std::f32::consts::TAU * 0.78;
            let pts: Vec<Pos2> = (0..=steps)
                .map(|i| {
                    let a = start + (end - start) * (i as f32 / steps as f32);
                    Pos2::new(c.x + a.cos() * r * 0.82, c.y + a.sin() * r * 0.82)
                })
                .collect();
            painter.add(egui::Shape::line(pts, Stroke::new(1.7_f32, color)));
            let tip = Pos2::new(c.x + start.cos() * r * 0.82, c.y + start.sin() * r * 0.82);
            painter.circle_filled(tip, 1.8, color);
        }
        IconKind::Close => {
            let d = r * 0.72;
            painter.line_segment(
                [Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)],
                Stroke::new(1.7_f32, color),
            );
            painter.line_segment(
                [Pos2::new(c.x - d, c.y + d), Pos2::new(c.x + d, c.y - d)],
                Stroke::new(1.7_f32, color),
            );
        }
        IconKind::Speaker(active) => {
            let cone = vec![
                Pos2::new(c.x - r * 0.85, c.y - r * 0.35),
                Pos2::new(c.x - r * 0.35, c.y - r * 0.35),
                Pos2::new(c.x + r * 0.15, c.y - r * 0.8),
                Pos2::new(c.x + r * 0.15, c.y + r * 0.8),
                Pos2::new(c.x - r * 0.35, c.y + r * 0.35),
                Pos2::new(c.x - r * 0.85, c.y + r * 0.35),
            ];
            painter.add(egui::Shape::convex_polygon(cone, color, Stroke::NONE));
            if active {
                painter.line_segment(
                    [
                        Pos2::new(c.x + r * 0.52, c.y - r * 0.42),
                        Pos2::new(c.x + r * 0.52, c.y + r * 0.42),
                    ],
                    Stroke::new(1.5_f32, color),
                );
                painter.line_segment(
                    [
                        Pos2::new(c.x + r * 0.85, c.y - r * 0.65),
                        Pos2::new(c.x + r * 0.85, c.y + r * 0.65),
                    ],
                    Stroke::new(1.3_f32, color),
                );
            } else {
                painter.line_segment(
                    [
                        Pos2::new(c.x + r * 0.42, c.y - r * 0.42),
                        Pos2::new(c.x + r * 0.92, c.y + r * 0.42),
                    ],
                    Stroke::new(1.7_f32, color),
                );
            }
        }
    }
}
