use crate::audio::{format_duration, list_output_devices, probe_audio_info, AudioEngine, ClipPlaySpec, ClipStatus, PlaybackSnapshot};
use crate::config::{cache_dir, cleanup_cached_file, downloads_dir, ClipEntry, Config};
use crate::hotkeys::{find_conflicts, format_egui_hotkey, normalize_hotkey_spec, HotkeyRegistry};
use crate::media::{
    convert_to_flac, download_from_url, find_binary, install_external_tools, is_native_format,
    ExternalTool,
};
use crate::startup;
use crate::update::{
    check_latest_release, open_release_url, ReleaseInfo, UpdateStatus, CURRENT_VERSION,
    GITHUB_REPO,
};
use crate::widgets::{
    apply_theme, icon_button, paint_brand_mark, paint_clip_icon, tool_badge,
    transport_circle_button, transport_small_button, waveform_seek_bar, IconKind, ACCENT,
    ACCENT_SOFT, BG_CANVAS, BG_CARD, BG_CARD_HOVER, BG_CONTROL, BG_PANEL, BORDER_SUBTLE,
    CLIP_COLOR_PALETTE, CLIP_ICONS, DANGER_RED, DANGER_SOFT, PAUSED_AMBER, PLAYING_GREEN,
    TEXT_MUTED, TEXT_PRIMARY,
};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Rect, RichText,
    Sense, Stroke, StrokeKind, Vec2, ViewportCommand,
};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub enum BackgroundEvent {
    FilesPicked(Vec<PathBuf>),
    ClipReady {
        name: String,
        path: PathBuf,
        converted_path: Option<PathBuf>,
        duration_ms: u64,
        waveform: Vec<u8>,
    },
    ToolInstalled {
        message: String,
        is_error: bool,
    },
    UpdateResult {
        result: Result<UpdateStatus, String>,
        manual: bool,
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

#[derive(Clone, Debug, PartialEq, Eq)]
enum CategoryFilter {
    All,
    Favorites,
    Named(String),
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
    pub hotkey_map: RwLock<HashMap<u32, crate::hotkeys::HotkeyAction>>,
    pub clip_lookup: RwLock<HashMap<u64, ClipPlaySpec>>,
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

pub fn spec_for_clip(clip: &ClipEntry) -> ClipPlaySpec {
    ClipPlaySpec {
        path: clip.playback_path().to_path_buf(),
        duration: Duration::from_millis(clip.duration_ms),
        volume: clip.volume,
        trim_start: Duration::from_millis(clip.trim_start_ms),
        trim_end: clip.trim_end_ms.map(Duration::from_millis),
        looped: clip.looped,
    }
}

pub struct HarmonyApp {
    config: Config,
    engine: AudioEngine,
    hotkeys: HotkeyRegistry,
    bridge: Arc<SharedBridgeState>,
    _tray_icon: Option<tray_icon::TrayIcon>,
    devices: Vec<String>,
    search_query: String,
    category_filter: CategoryFilter,
    adding_category: bool,
    new_category_input: String,
    bg_tx: Sender<BackgroundEvent>,
    bg_rx: Receiver<BackgroundEvent>,
    next_job_id: u64,
    jobs: Vec<ActiveJob>,
    toasts: Vec<Toast>,
    show_url_modal: bool,
    url_input: String,
    show_settings_modal: bool,
    show_install_modal: bool,
    installing_tools: bool,
    customize_clip_id: Option<u64>,
    ffmpeg_input: String,
    ytdlp_input: String,
    tool_status: ToolStatus,
    capture_target: Option<HotkeyCaptureTarget>,
    renaming_clip: Option<(u64, String)>,
    seek_drafts: HashMap<u64, f64>,
    last_audio_error: Option<String>,
    conflict_keys: HashSet<String>,
    available_update: Option<ReleaseInfo>,
    checking_update: bool,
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
            category_filter: CategoryFilter::All,
            adding_category: false,
            new_category_input: String::new(),
            bg_tx,
            bg_rx,
            next_job_id: 1,
            jobs: Vec::new(),
            toasts: Vec::new(),
            show_url_modal: false,
            url_input: String::new(),
            show_settings_modal: false,
            show_install_modal: false,
            installing_tools: false,
            customize_clip_id: None,
            ffmpeg_input,
            ytdlp_input,
            tool_status: ToolStatus::default(),
            capture_target: None,
            renaming_clip: None,
            seek_drafts: HashMap::new(),
            last_audio_error: None,
            conflict_keys: HashSet::new(),
            available_update: None,
            checking_update: false,
        };

        if let Some(warn) = startup_warning {
            app.push_toast(warn, true);
        }

        app.recheck_tools();
        app.sync_bridge_clips();
        app.sync_hotkeys();
        app.backfill_missing_metadata(&cc.egui_ctx);

        if app.config.settings.check_updates_on_startup {
            app.start_update_check(&cc.egui_ctx, false);
        }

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
                map.insert(clip.id, spec_for_clip(clip));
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
        self.tool_status.ffmpeg =
            find_binary(self.config.settings.ffmpeg_path.as_deref(), &["ffmpeg"]);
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

    fn start_update_check(&mut self, ctx: &egui::Context, manual: bool) {
        if self.checking_update {
            return;
        }
        self.checking_update = true;
        let tx = self.bg_tx.clone();
        let ctx_clone = ctx.clone();
        std::thread::spawn(move || {
            let result = check_latest_release(GITHUB_REPO, CURRENT_VERSION);
            let _ = tx.send(BackgroundEvent::UpdateResult { result, manual });
            ctx_clone.request_repaint();
        });
    }

    fn missing_tools(&self) -> Vec<ExternalTool> {
        let mut missing = Vec::new();
        if self.tool_status.ffmpeg.is_none() {
            missing.push(ExternalTool::Ffmpeg);
        }
        if self.tool_status.ytdlp.is_none() {
            missing.push(ExternalTool::Ytdlp);
        }
        missing
    }

    fn start_tools_install(&mut self, tools: Vec<ExternalTool>, ctx: &egui::Context) {
        if tools.is_empty() || self.installing_tools {
            return;
        }
        self.installing_tools = true;
        let names: Vec<&str> = tools.iter().map(|t| t.display_name()).collect();
        let job_id = self.start_job(format!("Installing {} via winget...", names.join(" & ")));
        let tx = self.bg_tx.clone();
        let ctx_clone = ctx.clone();
        std::thread::spawn(move || {
            match install_external_tools(&tools) {
                Ok(msg) => {
                    let _ = tx.send(BackgroundEvent::ToolInstalled {
                        message: msg,
                        is_error: false,
                    });
                }
                Err(err) => {
                    let _ = tx.send(BackgroundEvent::ToolInstalled {
                        message: err,
                        is_error: true,
                    });
                }
            }
            let _ = tx.send(BackgroundEvent::JobFinished(job_id));
            ctx_clone.request_repaint();
        });
    }

    fn backfill_missing_metadata(&mut self, ctx: &egui::Context) {
        let missing: Vec<(String, PathBuf, Option<PathBuf>)> = self
            .config
            .clips
            .iter()
            .filter(|c| c.duration_ms == 0 || c.waveform.is_empty())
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
                if let Ok(probe) = probe_audio_info(target) {
                    let _ = tx_item.send(BackgroundEvent::ClipReady {
                        name,
                        path,
                        converted_path: converted,
                        duration_ms: probe.duration.as_millis() as u64,
                        waveform: probe.waveform,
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
                let result: Result<(Option<PathBuf>, u64, Vec<u8>), String> = (|| {
                    let converted = if native {
                        None
                    } else {
                        Some(convert_to_flac(&path, &cdir, ff_opt.as_deref())?)
                    };
                    let probe_target = converted.as_deref().unwrap_or(&path);
                    let probe = probe_audio_info(probe_target)?;
                    Ok((converted, probe.duration.as_millis() as u64, probe.waveform))
                })();

                match result {
                    Ok((converted_path, duration_ms, waveform)) => {
                        let _ = tx.send(BackgroundEvent::ClipReady {
                            name: display_name,
                            path,
                            converted_path,
                            duration_ms,
                            waveform,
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
                let probe = probe_audio_info(&file_path)?;
                Ok::<_, String>((name, file_path, probe.duration.as_millis() as u64, probe.waveform))
            })();

            match result {
                Ok((name, path, duration_ms, waveform)) => {
                    let _ = tx.send(BackgroundEvent::Toast {
                        message: format!("Downloaded \"{name}\""),
                        is_error: false,
                    });
                    let _ = tx.send(BackgroundEvent::ClipReady {
                        name,
                        path,
                        converted_path: None,
                        duration_ms,
                        waveform,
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

    fn export_profile_dialog(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Export Harmony Profile")
            .add_filter("Harmony Profile", &["ron"])
            .set_file_name("harmony-profile.ron")
            .save_file()
        {
            let name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Harmony Profile");
            match self.config.export_profile(&path, name) {
                Ok(()) => self.push_toast(format!("Exported profile to {}", path.display()), false),
                Err(err) => self.push_toast(format!("Export failed: {err}"), true),
            }
        }
    }

    fn import_profile_dialog(&mut self, replace: bool, ctx: &egui::Context) {
        let Some(path) = rfd::FileDialog::new()
            .set_title(if replace {
                "Import Profile (Replace)"
            } else {
                "Import Profile (Merge)"
            })
            .add_filter("Harmony Profile", &["ron"])
            .pick_file()
        else {
            return;
        };

        if replace {
            self.engine.stop_all();
            self.customize_clip_id = None;
        }
        match self.config.import_profile(&path, replace) {
            Ok(report) => {
                self.sync_bridge_clips();
                self.sync_hotkeys();
                self.save_config();
                self.backfill_missing_metadata(ctx);
                let msg = if report.missing_files > 0 {
                    format!(
                        "Imported {} clip(s) ({} audio file(s) not found on disk).",
                        report.imported_clips, report.missing_files
                    )
                } else {
                    format!("Imported {} clip(s).", report.imported_clips)
                };
                self.push_toast(msg, report.missing_files > 0);
            }
            Err(err) => self.push_toast(err, true),
        }
    }

    fn process_background_events(&mut self, ctx: &egui::Context) {
        let mut config_dirty = false;
        let mut files_to_import: Vec<PathBuf> = Vec::new();
        let active_cat = match &self.category_filter {
            CategoryFilter::Named(c) => c.clone(),
            _ => String::new(),
        };

        while let Ok(evt) = self.bg_rx.try_recv() {
            match evt {
                BackgroundEvent::FilesPicked(paths) => files_to_import.extend(paths),
                BackgroundEvent::ClipReady {
                    name,
                    path,
                    converted_path,
                    duration_ms,
                    waveform,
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
                        if existing.waveform.is_empty() && !waveform.is_empty() {
                            existing.waveform = waveform;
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
                            waveform,
                            category: active_cat.clone(),
                            ..ClipEntry::default()
                        });
                        config_dirty = true;
                    }
                }
                BackgroundEvent::ToolInstalled { message, is_error } => {
                    self.installing_tools = false;
                    self.recheck_tools();
                    self.push_toast(message, is_error);
                }
                BackgroundEvent::UpdateResult { result, manual } => {
                    self.checking_update = false;
                    match result {
                        Ok(UpdateStatus::UpdateAvailable(info)) => {
                            self.available_update = Some(info);
                        }
                        Ok(UpdateStatus::UpToDate { latest_tag }) => {
                            self.available_update = None;
                            if manual {
                                self.push_toast(
                                    format!("You're up to date (latest: {latest_tag})."),
                                    false,
                                );
                            }
                        }
                        Err(err) => {
                            if manual {
                                self.push_toast(err, true);
                            }
                        }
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

        let (mods, evts) = ctx.input(|i| (i.modifiers, i.events.clone()));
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
        if self.customize_clip_id == Some(clip_id) {
            self.customize_clip_id = None;
        }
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

                    let (logo_rect, _) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
                    paint_brand_mark(ui.painter(), logo_rect);
                    ui.label(RichText::new("HARMONY").size(16.0).strong().color(ACCENT));
                    Frame::NONE
                        .fill(BG_CONTROL)
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(7, 2))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!("{}", self.config.clips.len()))
                                    .size(11.0)
                                    .color(TEXT_MUTED),
                            );
                        });

                    ui.add_space(10.0);

                    let search_w = (ui.available_width() - 420.0).clamp(100.0, 300.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(search_w, 28.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            let extra = if self.search_query.is_empty() {
                                0.0
                            } else {
                                24.0
                            };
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

                        let missing = self.missing_tools();
                        if !missing.is_empty() && !self.installing_tools {
                            let tip_names: Vec<&str> =
                                missing.iter().map(|t| t.display_name()).collect();
                            let install_btn = egui::Button::new(
                                RichText::new("Install Tools").size(12.5).strong().color(ACCENT),
                            )
                            .fill(ACCENT_SOFT)
                            .stroke(Stroke::new(1.0_f32, ACCENT))
                            .corner_radius(CornerRadius::same(7))
                            .min_size(Vec2::new(100.0, 30.0));
                            if ui
                                .add(install_btn)
                                .on_hover_text(format!(
                                    "Install missing {} via official Microsoft WinGet",
                                    tip_names.join(" & ")
                                ))
                                .clicked()
                            {
                                self.recheck_tools();
                                self.show_install_modal = true;
                            }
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

    fn draw_category_bar(&mut self, ctx: &egui::Context) {
        let categories = self.config.all_categories();
        let mut remove_cat: Option<String> = None;
        let mut add_cat: Option<String> = None;

        egui::TopBottomPanel::top("category_bar")
            .frame(
                Frame::NONE
                    .fill(BG_CANVAS)
                    .inner_margin(Margin::symmetric(16, 6))
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE)),
            )
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);

                    if category_pill(ui, "All", self.category_filter == CategoryFilter::All).clicked()
                    {
                        self.category_filter = CategoryFilter::All;
                    }
                    let fav_count = self.config.clips.iter().filter(|c| c.favorite).count();
                    let fav_label = if fav_count > 0 {
                        format!("Favorites ({fav_count})")
                    } else {
                        "Favorites".into()
                    };
                    if category_pill(
                        ui,
                        &fav_label,
                        self.category_filter == CategoryFilter::Favorites,
                    )
                    .clicked()
                    {
                        self.category_filter = CategoryFilter::Favorites;
                    }

                    for cat in &categories {
                        let active = matches!(&self.category_filter, CategoryFilter::Named(n) if n.eq_ignore_ascii_case(cat));
                        Frame::NONE
                            .fill(if active { ACCENT_SOFT } else { BG_CONTROL })
                            .stroke(Stroke::new(
                                1.0_f32,
                                if active { ACCENT } else { BORDER_SUBTLE },
                            ))
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::symmetric(8, 3))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    let lbl = ui.add(
                                        egui::Label::new(
                                            RichText::new(cat)
                                                .size(12.0)
                                                .color(if active { ACCENT } else { TEXT_PRIMARY }),
                                        )
                                        .sense(Sense::click()),
                                    );
                                    if lbl.clicked() {
                                        self.category_filter = CategoryFilter::Named(cat.clone());
                                    }
                                    if ui
                                        .add(
                                            egui::Label::new(
                                                RichText::new("x").size(10.5).color(TEXT_MUTED),
                                            )
                                            .sense(Sense::click()),
                                        )
                                        .on_hover_text("Delete category")
                                        .clicked()
                                    {
                                        remove_cat = Some(cat.clone());
                                    }
                                });
                            });
                    }

                    if self.adding_category {
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut self.new_category_input)
                                .desired_width(110.0)
                                .hint_text("Category name")
                                .margin(Margin::symmetric(6, 2)),
                        );
                        resp.request_focus();
                        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                            self.adding_category = false;
                            self.new_category_input.clear();
                        } else if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            let val = self.new_category_input.trim().to_string();
                            if !val.is_empty() {
                                add_cat = Some(val);
                            }
                            self.adding_category = false;
                            self.new_category_input.clear();
                        }
                    } else if ui
                        .add(
                            egui::Button::new(RichText::new("+ Category").size(11.5).color(TEXT_MUTED))
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                .corner_radius(CornerRadius::same(12)),
                        )
                        .clicked()
                    {
                        self.adding_category = true;
                    }
                });
            });

        if let Some(cat) = add_cat {
            if self.config.add_category(&cat) {
                self.category_filter = CategoryFilter::Named(cat);
                self.save_config();
            }
        }
        if let Some(cat) = remove_cat {
            self.config.remove_category(&cat);
            if matches!(&self.category_filter, CategoryFilter::Named(n) if n.eq_ignore_ascii_case(&cat))
            {
                self.category_filter = CategoryFilter::All;
            }
            self.save_config();
        }
    }

    fn draw_banners(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        self.toasts.retain(|t| t.expires_at > now);

        if self.available_update.is_none() && self.jobs.is_empty() && self.toasts.is_empty() {
            return;
        }

        let mut open_update_url: Option<String> = None;
        let mut dismiss_update = false;

        egui::TopBottomPanel::top("status_banners")
            .frame(
                Frame::NONE
                    .fill(BG_CANVAS)
                    .inner_margin(Margin::symmetric(16, 6)),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;

                if let Some(info) = &self.available_update {
                    Frame::NONE
                        .fill(ACCENT_SOFT)
                        .stroke(Stroke::new(1.0_f32, ACCENT))
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(Margin::symmetric(12, 6))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "Update available: {} ({}) — you are on v{CURRENT_VERSION}",
                                        info.name, info.tag_name
                                    ))
                                    .size(12.5)
                                    .strong()
                                    .color(TEXT_PRIMARY),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.small_button("Dismiss").clicked() {
                                        dismiss_update = true;
                                    }
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("Open Release")
                                                    .size(12.0)
                                                    .strong()
                                                    .color(Color32::from_rgb(0x06, 0x10, 0x18)),
                                            )
                                            .fill(ACCENT)
                                            .corner_radius(CornerRadius::same(5)),
                                        )
                                        .clicked()
                                    {
                                        open_update_url = Some(info.html_url.clone());
                                    }
                                });
                            });
                        });
                }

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

        if dismiss_update {
            self.available_update = None;
        }
        if let Some(url) = open_update_url {
            if let Err(err) = open_release_url(&url) {
                self.push_toast(err, true);
            }
        }
    }

    fn draw_bottom_mixer(&mut self, ctx: &egui::Context, snapshot: &PlaybackSnapshot) {
        let mut device_changed = false;
        let mut vol_changed = false;
        let mut exclusive_changed = false;

        egui::TopBottomPanel::bottom("bottom_mixer")
            .frame(
                Frame::NONE
                    .fill(BG_PANEL)
                    .inner_margin(Margin::symmetric(16, 10))
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;

                        // Primary output row
                        ui.horizontal(|ui| {
                            ui.allocate_ui_with_layout(
                                Vec2::new(72.0, 22.0),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new("Primary")
                                            .size(12.5)
                                            .strong()
                                            .color(TEXT_MUTED),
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
                                if self.config.muted.0 {
                                    DANGER_RED
                                } else {
                                    TEXT_PRIMARY
                                },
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

                            if icon_button(
                                ui,
                                IconKind::Restart,
                                TEXT_MUTED,
                                "Refresh audio devices",
                            )
                            .clicked()
                            {
                                self.devices = list_output_devices();
                                self.push_toast("Refreshed audio devices.".into(), false);
                            }
                        });

                        // Secondary output row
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
                                if self.config.muted.1 {
                                    DANGER_RED
                                } else {
                                    TEXT_PRIMARY
                                },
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
                            if stop_active {
                                DANGER_RED
                            } else {
                                BORDER_SUBTLE
                            },
                        ))
                        .corner_radius(CornerRadius::same(8))
                        .min_size(Vec2::new(98.0, 46.0));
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
                        .min_size(Vec2::new(98.0, 46.0));
                        if ui.add_enabled(stop_active, pause_btn).clicked() {
                            self.engine.toggle_pause_all();
                        }

                        // Exclusive / Overlap playback mode toggle
                        let excl = self.config.settings.exclusive_play;
                        let mode_btn = egui::Button::new(
                            RichText::new(if excl {
                                "MODE\nSingle"
                            } else {
                                "MODE\nOverlap"
                            })
                            .size(11.0)
                            .strong()
                            .color(if excl { ACCENT } else { TEXT_PRIMARY }),
                        )
                        .fill(if excl { ACCENT_SOFT } else { BG_CONTROL })
                        .stroke(Stroke::new(
                            1.0_f32,
                            if excl { ACCENT } else { BORDER_SUBTLE },
                        ))
                        .corner_radius(CornerRadius::same(8))
                        .min_size(Vec2::new(82.0, 46.0));
                        if ui
                            .add(mode_btn)
                            .on_hover_text(
                                "Single: playing a clip stops others. Overlap: multiple clips play together.",
                            )
                            .clicked()
                        {
                            self.config.settings.exclusive_play = !excl;
                            exclusive_changed = true;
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
        if exclusive_changed {
            self.engine
                .set_exclusive_play(self.config.settings.exclusive_play);
            self.save_config();
        }
    }

    fn draw_clip_grid(&mut self, ctx: &egui::Context, snapshot: &PlaybackSnapshot) {
        let query = self.search_query.trim().to_ascii_lowercase();
        let filtered_ids: Vec<u64> = self
            .config
            .clips
            .iter()
            .filter(|c| match &self.category_filter {
                CategoryFilter::All => true,
                CategoryFilter::Favorites => c.favorite,
                CategoryFilter::Named(cat) => c.category.eq_ignore_ascii_case(cat),
            })
            .filter(|c| query.is_empty() || c.name.to_ascii_lowercase().contains(&query))
            .map(|c| c.id)
            .collect();

        let mut remove_id: Option<u64> = None;
        let mut move_action: Option<(u64, isize)> = None;
        let mut commit_rename: Option<(u64, String)> = None;
        let mut cancel_rename = false;
        let mut toggle_fav: Option<u64> = None;
        let mut toggle_loop: Option<u64> = None;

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
                            RichText::new("No clips match the current filter.")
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
                        let cols = ((avail / 380.0).floor() as usize).clamp(1, 3);
                        let spacing = 12.0;
                        let card_width =
                            ((avail - spacing * (cols as f32 - 1.0)) / cols as f32).max(280.0);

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
                                            &mut toggle_fav,
                                            &mut toggle_loop,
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
        if let Some(id) = toggle_fav {
            if let Some(clip) = self.config.clips.iter_mut().find(|c| c.id == id) {
                clip.favorite = !clip.favorite;
                self.save_config();
            }
        }
        if let Some(id) = toggle_loop {
            if let Some(clip) = self.config.clips.iter_mut().find(|c| c.id == id) {
                clip.looped = !clip.looped;
                let new_loop = clip.looped;
                self.engine.set_clip_looped(id, new_loop);
                self.sync_bridge_clips();
                self.save_config();
            }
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
            ui.add_space((ui.available_height() * 0.22).max(32.0));
            Frame::NONE
                .fill(BG_CARD)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(Margin::symmetric(40, 32))
                .show(ui, |ui| {
                    ui.set_max_width(430.0);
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
                            ui.add_space(50.0);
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
                            RichText::new(
                                "WAV, MP3, FLAC, OGG play natively — other formats auto-convert via ffmpeg",
                            )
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
        toggle_fav: &mut Option<u64>,
        toggle_loop: &mut Option<u64>,
    ) {
        let status = state.map(|s| s.status).unwrap_or(ClipStatus::Stopped);
        let duration = Duration::from_millis(clip.duration_ms);
        let position = state.map(|s| s.position).unwrap_or(Duration::ZERO);
        let clip_accent = clip
            .color
            .map(|[r, g, b]| Color32::from_rgb(r, g, b))
            .unwrap_or(ACCENT);
        let border_color = match status {
            ClipStatus::Playing => PLAYING_GREEN,
            ClipStatus::Paused => PAUSED_AMBER,
            ClipStatus::Stopped => clip
                .color
                .map(|[r, g, b]| Color32::from_rgb(r, g, b).linear_multiply(0.45))
                .unwrap_or(BORDER_SUBTLE),
        };
        let border_width = if status == ClipStatus::Stopped {
            1.0_f32
        } else {
            1.6_f32
        };
        let is_renaming = self
            .renaming_clip
            .as_ref()
            .is_some_and(|(id, _)| *id == clip.id);
        let spec = spec_for_clip(clip);

        let frame_resp = Frame::NONE
            .fill(if status == ClipStatus::Playing {
                BG_CARD_HOVER
            } else {
                BG_CARD
            })
            .stroke(Stroke::new(border_width, border_color))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin {
                left: 14,
                right: 12,
                top: 10,
                bottom: 10,
            })
            .show(ui, |ui| {
                ui.set_width((width - 26.0).max(240.0));
                ui.spacing_mut().item_spacing.y = 8.0;

                // Header row
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;

                    let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                    paint_clip_icon(
                        ui.painter(),
                        icon_rect,
                        clip.icon.as_deref().unwrap_or("wave"),
                        if status == ClipStatus::Playing {
                            PLAYING_GREEN
                        } else {
                            clip_accent
                        },
                    );

                    let right_controls_w = 192.0;
                    let title_w = (ui.available_width() - right_controls_w).max(56.0);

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
                        ui.spacing_mut().item_spacing.x = 2.0;

                        if icon_button(ui, IconKind::Close, TEXT_MUTED, "Remove clip").clicked() {
                            *remove_id = Some(clip.id);
                        }
                        if ui
                            .add(
                                egui::Button::new(RichText::new("v").size(9.5).color(TEXT_MUTED))
                                    .fill(Color32::TRANSPARENT)
                                    .min_size(Vec2::new(15.0, 20.0)),
                            )
                            .on_hover_text("Move down")
                            .clicked()
                        {
                            *move_action = Some((clip.id, 1));
                        }
                        if ui
                            .add(
                                egui::Button::new(RichText::new("^").size(9.5).color(TEXT_MUTED))
                                    .fill(Color32::TRANSPARENT)
                                    .min_size(Vec2::new(15.0, 20.0)),
                            )
                            .on_hover_text("Move up")
                            .clicked()
                        {
                            *move_action = Some((clip.id, -1));
                        }
                        if icon_button(
                            ui,
                            IconKind::More,
                            if self.customize_clip_id == Some(clip.id) {
                                ACCENT
                            } else {
                                TEXT_MUTED
                            },
                            "Customize volume, trim, category, color & icon",
                        )
                        .clicked()
                        {
                            self.customize_clip_id = Some(clip.id);
                        }
                        if icon_button(
                            ui,
                            IconKind::Star(clip.favorite),
                            if clip.favorite {
                                PAUSED_AMBER
                            } else {
                                TEXT_MUTED
                            },
                            "Toggle favorite",
                        )
                        .clicked()
                        {
                            *toggle_fav = Some(clip.id);
                        }

                        // Hotkey chip
                        let capturing =
                            self.capture_target == Some(HotkeyCaptureTarget::Clip(clip.id));
                        let has_conflict = clip
                            .hotkey
                            .as_deref()
                            .and_then(|s| normalize_hotkey_spec(s).ok())
                            .is_some_and(|norm| self.conflict_keys.contains(&norm));

                        let chip_text = if capturing {
                            "Press..."
                        } else {
                            clip.hotkey.as_deref().unwrap_or("Key")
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
                            egui::Button::new(RichText::new(chip_text).size(10.5).color(
                                if capturing {
                                    ACCENT
                                } else if has_conflict {
                                    DANGER_RED
                                } else if clip.hotkey.is_some() {
                                    TEXT_PRIMARY
                                } else {
                                    TEXT_MUTED
                                },
                            ))
                            .fill(chip_bg)
                            .stroke(Stroke::new(1.0_f32, chip_border))
                            .corner_radius(CornerRadius::same(5))
                            .min_size(Vec2::new(50.0, 21.0)),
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

                // Transport + Waveform seek bar row
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;

                    let play_icon = if status == ClipStatus::Playing {
                        IconKind::Pause
                    } else {
                        IconKind::Play
                    };
                    let play_fill = if status == ClipStatus::Playing {
                        PLAYING_GREEN
                    } else {
                        clip_accent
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
                        self.engine.toggle_play_pause(clip.id, spec.clone());
                    }

                    if transport_small_button(ui, IconKind::Restart, None, "Restart").clicked() {
                        self.engine.restart(clip.id, spec.clone());
                    }

                    if transport_small_button(ui, IconKind::Stop, None, "Stop").clicked() {
                        self.engine.stop_clip(clip.id);
                    }

                    if transport_small_button(
                        ui,
                        IconKind::Loop,
                        if clip.looped { Some(clip_accent) } else { None },
                        "Toggle loop",
                    )
                    .clicked()
                    {
                        *toggle_loop = Some(clip.id);
                    }

                    let total_secs = duration.as_secs_f64().max(0.01);
                    let (trim_s_ms, trim_e_ms) = clip.effective_trim_ms();
                    let display_secs = self
                        .seek_drafts
                        .get(&clip.id)
                        .copied()
                        .unwrap_or_else(|| position.as_secs_f64().min(total_secs));

                    let bar_w = (ui.available_width() - 82.0).max(70.0);
                    let wf_res = waveform_seek_bar(
                        ui,
                        bar_w,
                        28.0,
                        &clip.waveform,
                        display_secs,
                        total_secs,
                        trim_s_ms as f64 / 1000.0,
                        trim_e_ms as f64 / 1000.0,
                        if status == ClipStatus::Playing {
                            PLAYING_GREEN
                        } else {
                            clip_accent
                        },
                    );
                    if let Some(drag_secs) = wf_res.dragging_secs {
                        self.seek_drafts.insert(clip.id, drag_secs);
                    } else if let Some(commit_secs) = wf_res.commit_secs {
                        self.seek_drafts.remove(&clip.id);
                        self.engine
                            .seek(clip.id, spec.clone(), Duration::from_secs_f64(commit_secs));
                    } else {
                        self.seek_drafts.remove(&clip.id);
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let time_text = format!(
                            "{} / {}",
                            format_duration(Duration::from_secs_f64(display_secs)),
                            format_duration(duration)
                        );
                        ui.label(
                            RichText::new(time_text)
                                .monospace()
                                .size(10.5)
                                .color(TEXT_MUTED),
                        );
                    });
                });

                // Compact badge row when custom metadata exists
                let has_vol = (clip.volume - 1.0).abs() > 0.01;
                let has_trim = clip.is_trimmed();
                let has_cat = !clip.category.is_empty();
                if has_vol || has_trim || has_cat {
                    let (trim_s_ms, trim_e_ms) = clip.effective_trim_ms();
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if has_cat {
                            small_tag(ui, &clip.category, BG_CONTROL, TEXT_MUTED);
                        }
                        if has_vol {
                            small_tag(
                                ui,
                                &format!("{:.0}%", clip.volume * 100.0),
                                ACCENT_SOFT,
                                ACCENT,
                            );
                        }
                        if has_trim {
                            small_tag(
                                ui,
                                &format!(
                                    "Trim {}-{}",
                                    format_duration(Duration::from_millis(trim_s_ms)),
                                    format_duration(Duration::from_millis(trim_e_ms))
                                ),
                                PAUSED_AMBER.linear_multiply(0.2),
                                PAUSED_AMBER,
                            );
                        }
                    });
                }
            });

        // Paint left custom color accent bar on card
        if clip.color.is_some() {
            let r = frame_resp.response.rect;
            let stripe = Rect::from_min_max(
                r.left_top() + Vec2::new(1.0, 6.0),
                egui::Pos2::new(r.left() + 4.0, r.bottom() - 6.0),
            );
            ui.painter()
                .rect_filled(stripe, CornerRadius::same(2), clip_accent);
        }
    }

    fn draw_customize_modal(&mut self, ctx: &egui::Context) {
        let Some(clip_id) = self.customize_clip_id else {
            return;
        };
        let categories = self.config.all_categories();
        let mut open = true;
        let mut dirty = false;
        let mut update_vol: Option<f32> = None;
        let mut update_trim: Option<(Duration, Option<Duration>)> = None;
        let mut update_loop: Option<bool> = None;

        let Some(clip_idx) = self.config.clips.iter().position(|c| c.id == clip_id) else {
            self.customize_clip_id = None;
            return;
        };
        let clip_name = self.config.clips[clip_idx].name.clone();

        egui::Window::new(format!("Customize: {clip_name}"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(430.0, 340.0))
            .show(ctx, |ui| {
                let clip = &mut self.config.clips[clip_idx];
                ui.spacing_mut().item_spacing.y = 10.0;

                // Per-clip volume
                ui.label(RichText::new("Clip Volume").strong().color(ACCENT));
                let mut vol_pct = (clip.volume * 100.0).round();
                ui.horizontal(|ui| {
                    if ui
                        .add(egui::Slider::new(&mut vol_pct, 0.0..=200.0).suffix("%"))
                        .changed()
                    {
                        clip.volume = (vol_pct / 100.0).clamp(0.0, 2.0);
                        update_vol = Some(clip.volume);
                        dirty = true;
                    }
                    if ui.small_button("100%").clicked() {
                        clip.volume = 1.0;
                        update_vol = Some(1.0);
                        dirty = true;
                    }
                });

                // Trim range
                ui.label(RichText::new("Trim Range (seconds)").strong().color(ACCENT));
                let total_s = (clip.duration_ms as f64 / 1000.0).max(0.1);
                let mut start_s = clip.trim_start_ms as f64 / 1000.0;
                let mut end_s = clip
                    .trim_end_ms
                    .unwrap_or(clip.duration_ms)
                    .min(clip.duration_ms) as f64
                    / 1000.0;
                let mut trim_changed = false;
                ui.horizontal(|ui| {
                    ui.label("Start:");
                    if ui
                        .add(
                            egui::Slider::new(&mut start_s, 0.0..=total_s)
                                .fixed_decimals(2)
                                .suffix("s"),
                        )
                        .changed()
                    {
                        if start_s > end_s {
                            end_s = start_s;
                        }
                        trim_changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("End:  ");
                    if ui
                        .add(
                            egui::Slider::new(&mut end_s, 0.0..=total_s)
                                .fixed_decimals(2)
                                .suffix("s"),
                        )
                        .changed()
                    {
                        if end_s < start_s {
                            start_s = end_s;
                        }
                        trim_changed = true;
                    }
                    if ui.small_button("Reset").clicked() {
                        clip.trim_start_ms = 0;
                        clip.trim_end_ms = None;
                        update_trim = Some((Duration::ZERO, None));
                        dirty = true;
                    }
                });
                if trim_changed {
                    clip.trim_start_ms = (start_s * 1000.0).round() as u64;
                    clip.trim_end_ms = Some((end_s * 1000.0).round() as u64);
                    update_trim = Some((
                        Duration::from_millis(clip.trim_start_ms),
                        clip.trim_end_ms.map(Duration::from_millis),
                    ));
                    dirty = true;
                }

                if ui.checkbox(&mut clip.looped, "Loop clip playback").changed() {
                    update_loop = Some(clip.looped);
                    dirty = true;
                }

                ui.separator();

                // Category
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Category:").strong().color(ACCENT));
                    let sel_text = if clip.category.is_empty() {
                        "Uncategorized"
                    } else {
                        &clip.category
                    };
                    egui::ComboBox::from_id_salt("clip_category_combo")
                        .width(180.0)
                        .selected_text(sel_text)
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_value(&mut clip.category, String::new(), "Uncategorized")
                                .clicked()
                            {
                                dirty = true;
                            }
                            for cat in &categories {
                                if ui
                                    .selectable_value(&mut clip.category, cat.clone(), cat)
                                    .clicked()
                                {
                                    dirty = true;
                                }
                            }
                        });
                });

                // Color swatches
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Color:").strong().color(ACCENT));
                    for (label, rgb) in CLIP_COLOR_PALETTE {
                        let col = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                        let selected = clip.color == Some(*rgb);
                        let (r, resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
                        ui.painter().circle_filled(r.center(), 8.5, col);
                        if selected {
                            ui.painter().circle_stroke(
                                r.center(),
                                10.0,
                                Stroke::new(1.8_f32, TEXT_PRIMARY),
                            );
                        }
                        if resp.on_hover_text(*label).clicked() {
                            clip.color = Some(*rgb);
                            dirty = true;
                        }
                    }
                    if ui.small_button("Default").clicked() {
                        clip.color = None;
                        dirty = true;
                    }
                });

                // Icon selector
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Icon:").strong().color(ACCENT));
                    for (id, label) in CLIP_ICONS {
                        let selected = clip.icon.as_deref().unwrap_or("wave") == *id;
                        let (r, resp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
                        ui.painter().rect_filled(
                            r,
                            CornerRadius::same(5),
                            if selected { ACCENT_SOFT } else { BG_CONTROL },
                        );
                        ui.painter().rect_stroke(
                            r,
                            CornerRadius::same(5),
                            Stroke::new(
                                1.0_f32,
                                if selected { ACCENT } else { BORDER_SUBTLE },
                            ),
                            StrokeKind::Inside,
                        );
                        paint_clip_icon(
                            ui.painter(),
                            r.shrink(4.0),
                            id,
                            if selected { ACCENT } else { TEXT_PRIMARY },
                        );
                        if resp.on_hover_text(*label).clicked() {
                            clip.icon = Some((*id).to_string());
                            dirty = true;
                        }
                    }
                });
            });

        if let Some(vol) = update_vol {
            self.engine.set_clip_volume(clip_id, vol);
        }
        if let Some((s, e)) = update_trim {
            self.engine.set_clip_trim(clip_id, s, e);
        }
        if let Some(l) = update_loop {
            self.engine.set_clip_looped(clip_id, l);
        }
        if dirty {
            self.sync_bridge_clips();
            self.save_config();
        }
        if !open {
            self.customize_clip_id = None;
        }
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

    fn draw_install_modal(&mut self, ctx: &egui::Context) {
        if !self.show_install_modal {
            return;
        }
        let mut open = self.show_install_modal;
        let missing = self.missing_tools();
        let mut confirm_install: Option<Vec<ExternalTool>> = None;

        egui::Window::new("Install External Tools")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(450.0, 210.0))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                ui.label(
                    RichText::new(
                        "Harmony uses official Microsoft WinGet packages (strictly --source winget) to add extra media formats and URL downloading:",
                    )
                    .size(12.5)
                    .color(TEXT_MUTED),
                );
                ui.horizontal(|ui| {
                    tool_badge(ui, "ffmpeg (Gyan.FFmpeg)", self.tool_status.ffmpeg.is_some());
                });
                ui.horizontal(|ui| {
                    tool_badge(ui, "yt-dlp (yt-dlp.yt-dlp)", self.tool_status.ytdlp.is_some());
                });
                ui.label(
                    RichText::new("No browser downloads, no bundled executables, and nothing runs until you click Install.")
                        .size(11.5)
                        .color(TEXT_MUTED),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if !missing.is_empty() {
                        let label = if missing.len() == 2 {
                            "Install ffmpeg & yt-dlp".to_string()
                        } else {
                            format!("Install {}", missing[0].display_name())
                        };
                        if ui
                            .add_enabled(
                                !self.installing_tools,
                                egui::Button::new(
                                    RichText::new(label)
                                        .strong()
                                        .color(Color32::from_rgb(0x06, 0x10, 0x18)),
                                )
                                .fill(ACCENT)
                                .corner_radius(CornerRadius::same(6)),
                            )
                            .clicked()
                        {
                            confirm_install = Some(missing.clone());
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        self.show_install_modal = false;
                    }
                });
            });

        if !open {
            self.show_install_modal = false;
        }
        if let Some(tools) = confirm_install {
            self.show_install_modal = false;
            self.start_tools_install(tools, ctx);
        }
    }

    fn draw_url_modal(&mut self, ctx: &egui::Context) {
        if !self.show_url_modal {
            return;
        }
        let mut open = self.show_url_modal;
        let mut submit = false;
        let mut install_req: Option<Vec<ExternalTool>> = None;
        let missing = self.missing_tools();

        egui::Window::new("Import Audio from URL")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(470.0, 175.0))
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
                    tool_badge(ui, "yt-dlp", self.tool_status.ytdlp.is_some());
                    tool_badge(ui, "ffmpeg", self.tool_status.ffmpeg.is_some());
                    if !missing.is_empty() && !self.installing_tools {
                        let lbl = if missing.len() == 2 {
                            "Install Both"
                        } else {
                            "Install Missing"
                        };
                        if ui
                            .add(
                                egui::Button::new(RichText::new(lbl).color(ACCENT))
                                    .fill(ACCENT_SOFT),
                            )
                            .clicked()
                        {
                            install_req = Some(missing.clone());
                        }
                    }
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
        if let Some(tools) = install_req {
            self.start_tools_install(tools, ctx);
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
        let mut install_req: Option<Vec<ExternalTool>> = None;
        let missing_tools = self.missing_tools();
        let mut do_export = false;
        let mut do_import_mode: Option<bool> = None;
        let mut do_update_check = false;

        egui::Window::new("Settings")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(540.0, 480.0))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 9.0;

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

                // Profiles
                ui.label(RichText::new("Soundboard Profiles").strong().color(ACCENT));
                ui.horizontal(|ui| {
                    if ui.button("Export Profile...").clicked() {
                        do_export = true;
                    }
                    if ui.button("Import (Merge)...").clicked() {
                        do_import_mode = Some(false);
                    }
                    if ui.button("Import (Replace)...").clicked() {
                        do_import_mode = Some(true);
                    }
                });

                ui.separator();

                // External tools + one-click installer
                ui.horizontal(|ui| {
                    ui.label(RichText::new("External Tools").strong().color(ACCENT));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("Re-check").clicked() {
                            recheck = true;
                        }
                        if missing_tools.len() == 2
                            && !self.installing_tools
                            && ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Install Both (ffmpeg & yt-dlp)")
                                            .size(11.5)
                                            .color(ACCENT),
                                    )
                                    .fill(ACCENT_SOFT),
                                )
                                .on_hover_text("Install Gyan.FFmpeg and yt-dlp.yt-dlp via winget")
                                .clicked()
                        {
                            install_req = Some(vec![ExternalTool::Ffmpeg, ExternalTool::Ytdlp]);
                        }
                    });
                });

                ui.horizontal(|ui| {
                    tool_badge(ui, "ffmpeg", self.tool_status.ffmpeg.is_some());
                    ui.add(
                        egui::TextEdit::singleline(&mut self.ffmpeg_input)
                            .desired_width(210.0)
                            .hint_text("Auto-detect from PATH"),
                    );
                    if ui.small_button("Browse").clicked() {
                        if let Some(p) = rfd::FileDialog::new().pick_file() {
                            self.ffmpeg_input = p.display().to_string();
                            settings_dirty = true;
                            recheck = true;
                        }
                    }
                    if self.tool_status.ffmpeg.is_none()
                        && !self.installing_tools
                        && ui
                            .add(
                                egui::Button::new(RichText::new("Install").color(ACCENT))
                                    .fill(ACCENT_SOFT),
                            )
                            .on_hover_text("Install Gyan.FFmpeg via official winget")
                            .clicked()
                    {
                        install_req = Some(vec![ExternalTool::Ffmpeg]);
                    }
                });

                ui.horizontal(|ui| {
                    tool_badge(ui, "yt-dlp", self.tool_status.ytdlp.is_some());
                    ui.add(
                        egui::TextEdit::singleline(&mut self.ytdlp_input)
                            .desired_width(210.0)
                            .hint_text("Auto-detect (yt-dlp / youtube-dl)"),
                    );
                    if ui.small_button("Browse").clicked() {
                        if let Some(p) = rfd::FileDialog::new().pick_file() {
                            self.ytdlp_input = p.display().to_string();
                            settings_dirty = true;
                            recheck = true;
                        }
                    }
                    if self.tool_status.ytdlp.is_none()
                        && !self.installing_tools
                        && ui
                            .add(
                                egui::Button::new(RichText::new("Install").color(ACCENT))
                                    .fill(ACCENT_SOFT),
                            )
                            .on_hover_text("Install yt-dlp.yt-dlp via official winget")
                            .clicked()
                    {
                        install_req = Some(vec![ExternalTool::Ytdlp]);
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

                ui.separator();

                // Updates
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("Updates (Harmony v{CURRENT_VERSION})"))
                            .strong()
                            .color(ACCENT),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let btn = ui.add_enabled(
                            !self.checking_update,
                            egui::Button::new(if self.checking_update {
                                "Checking..."
                            } else {
                                "Check Now"
                            }),
                        );
                        if btn.clicked() {
                            do_update_check = true;
                        }
                    });
                });
                if ui
                    .checkbox(
                        &mut self.config.settings.check_updates_on_startup,
                        "Check GitHub Releases for updates on startup",
                    )
                    .changed()
                {
                    settings_dirty = true;
                }
            });

        if !open {
            self.show_settings_modal = false;
        }
        if recheck {
            self.recheck_tools();
        }
        if let Some(tools) = install_req {
            self.start_tools_install(tools, ctx);
        }
        if do_export {
            self.export_profile_dialog();
        }
        if let Some(replace) = do_import_mode {
            self.import_profile_dialog(replace, ctx);
        }
        if do_update_check {
            self.start_update_check(ctx, true);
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
                    .stroke(Stroke::new(
                        1.0_f32,
                        if capturing { ACCENT } else { BORDER_SUBTLE },
                    ))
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
        self.draw_category_bar(ctx);
        self.draw_banners(ctx);
        self.draw_bottom_mixer(ctx, &snapshot);
        self.draw_clip_grid(ctx, &snapshot);
        self.draw_drag_overlay(ctx);
        self.draw_customize_modal(ctx);
        self.draw_install_modal(ctx);
        self.draw_url_modal(ctx);
        self.draw_settings_modal(ctx);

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

fn category_pill(ui: &mut egui::Ui, label: &str, active: bool) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).size(12.0).color(if active {
            ACCENT
        } else {
            TEXT_PRIMARY
        }))
        .fill(if active { ACCENT_SOFT } else { BG_CONTROL })
        .stroke(Stroke::new(
            1.0_f32,
            if active { ACCENT } else { BORDER_SUBTLE },
        ))
        .corner_radius(CornerRadius::same(12)),
    )
}

fn small_tag(ui: &mut egui::Ui, text: &str, bg: Color32, fg: Color32) {
    Frame::NONE
        .fill(bg)
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(5, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(10.0).color(fg));
        });
}
