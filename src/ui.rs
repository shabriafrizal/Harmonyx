use crate::audio::{
    format_duration, list_output_devices, probe_audio_info, AudioEngine, ClipPlaySpec, ClipStatus,
    PlaybackSnapshot,
};
use crate::config::{cache_dir, cleanup_cached_file, downloads_dir, ClipEntry, Config};
use crate::hotkeys::{
    find_conflicts, format_egui_hotkey, normalize_hotkey_spec, HotkeyService, RecordEvent,
};
use crate::media::{
    convert_to_flac, download_from_url, find_binary, install_external_tools, is_native_format,
    ExternalTool,
};
use crate::startup;
use crate::theme::{apply_theme, ThemeId, ThemeTokens};
use crate::update::{
    check_latest_release, open_release_url, ReleaseInfo, UpdateStatus, CURRENT_VERSION,
    GITHUB_REPO,
};
use crate::widgets::{
    hotkey_pill, icon_button, paint_brand_mark, paint_clip_icon, tool_badge,
    transport_circle_button, transport_small_button, waveform_seek_bar, IconKind,
    CLIP_COLOR_PALETTE, CLIP_ICONS,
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
    pub clip_lookup: Arc<RwLock<HashMap<u64, ClipPlaySpec>>>,
    pub window_visible: AtomicBool,
    pub shutdown: AtomicBool,
}

impl SharedBridgeState {
    pub fn new(initial_visible: bool) -> Self {
        Self {
            clip_lookup: Arc::new(RwLock::new(HashMap::new())),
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
    theme_id: ThemeId,
    tokens: ThemeTokens,
    engine: AudioEngine,
    hotkeys: HotkeyService,
    record_rx: Receiver<RecordEvent>,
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
    capture_preview: String,
    renaming_clip: Option<(u64, String)>,
    seek_drafts: HashMap<u64, f64>,
    last_audio_error: Option<String>,
    conflict_keys: HashSet<String>,
    available_update: Option<ReleaseInfo>,
    checking_update: bool,
}

impl HarmonyApp {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        config: Config,
        engine: AudioEngine,
        hotkeys: HotkeyService,
        record_rx: Receiver<RecordEvent>,
        bridge: Arc<SharedBridgeState>,
        tray_icon: Option<tray_icon::TrayIcon>,
        startup_warning: Option<String>,
    ) -> Self {
        let theme_id = ThemeId::from_id(&config.settings.theme);
        let tokens = apply_theme(&cc.egui_ctx, theme_id);

        let (bg_tx, bg_rx) = mpsc::channel();
        let devices = list_output_devices();
        let ffmpeg_input = config.settings.ffmpeg_path.clone().unwrap_or_default();
        let ytdlp_input = config.settings.ytdlp_path.clone().unwrap_or_default();

        let mut app = Self {
            config,
            theme_id,
            tokens,
            engine,
            hotkeys,
            record_rx,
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
            capture_preview: String::new(),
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

    fn set_theme(&mut self, ctx: &egui::Context, new_theme: ThemeId) {
        if self.theme_id != new_theme {
            self.theme_id = new_theme;
            self.tokens = apply_theme(ctx, new_theme);
            self.config.settings.theme = new_theme.id().to_string();
            self.save_config();
        }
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
        for warn in warnings {
            self.push_toast(warn, true);
        }
    }

    fn begin_hotkey_capture(&mut self, target: HotkeyCaptureTarget) {
        self.capture_target = Some(target);
        self.capture_preview.clear();
        self.hotkeys.start_recording();
    }

    fn cancel_hotkey_capture(&mut self) {
        self.capture_target = None;
        self.capture_preview.clear();
        self.hotkeys.cancel_recording();
    }

    fn add_hotkey_to_target(&mut self, target: &HotkeyCaptureTarget, spec: &str) {
        let Ok(canon) = normalize_hotkey_spec(spec) else {
            self.push_toast(format!("Invalid hotkey: {spec}"), true);
            return;
        };
        let added = match target {
            HotkeyCaptureTarget::Clip(id) => self
                .config
                .clips
                .iter_mut()
                .find(|c| c.id == *id)
                .is_some_and(|c| c.add_hotkey(&canon)),
            HotkeyCaptureTarget::PauseResumeAll => {
                if self
                    .config
                    .hotkeys
                    .pause_resume_keys
                    .iter()
                    .any(|s| s.eq_ignore_ascii_case(&canon))
                {
                    false
                } else {
                    self.config.hotkeys.pause_resume_keys.push(canon.clone());
                    true
                }
            }
            HotkeyCaptureTarget::StopAll => {
                if self
                    .config
                    .hotkeys
                    .stop_all_keys
                    .iter()
                    .any(|s| s.eq_ignore_ascii_case(&canon))
                {
                    false
                } else {
                    self.config.hotkeys.stop_all_keys.push(canon.clone());
                    true
                }
            }
        };
        if added {
            self.save_config();
            self.sync_hotkeys();
            if self.conflict_keys.contains(&canon) {
                self.push_toast(
                    format!("{canon} is also bound to another action."),
                    true,
                );
            }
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
                Ok::<_, String>((
                    name,
                    file_path,
                    probe.duration.as_millis() as u64,
                    probe.waveform,
                ))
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
                        "Imported {} clip(s) ({} file(s) missing on disk).",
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

    fn process_hotkey_recording(&mut self, ctx: &egui::Context) {
        if self.hotkeys.uses_raw_input() {
            while let Ok(ev) = self.record_rx.try_recv() {
                match ev {
                    RecordEvent::Preview(s) => {
                        self.capture_preview = s;
                    }
                    RecordEvent::Committed(spec) => {
                        if let Some(target) = self.capture_target.take() {
                            self.capture_preview.clear();
                            self.add_hotkey_to_target(&target, &spec);
                        }
                    }
                    RecordEvent::Cancelled => {
                        self.capture_target = None;
                        self.capture_preview.clear();
                    }
                }
            }
            return;
        }

        // Fallback egui recorder on non-Windows platforms.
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
                    self.cancel_hotkey_capture();
                    return;
                }
                if let Some(spec) = format_egui_hotkey(mods, key) {
                    self.capture_target = None;
                    self.capture_preview.clear();
                    self.add_hotkey_to_target(&target, &spec);
                    return;
                }
            }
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

    fn draw_sidebar(&mut self, ctx: &egui::Context) {
        let t = self.tokens;
        let categories = self.config.all_categories();
        let all_count = self.config.clips.len();
        let fav_count = self.config.clips.iter().filter(|c| c.favorite).count();
        let missing = self.missing_tools();

        let mut add_cat: Option<String> = None;
        let mut remove_cat: Option<String> = None;

        egui::SidePanel::left("sidebar")
            .exact_width(210.0)
            .resizable(false)
            .frame(
                Frame::NONE
                    .fill(t.bg_sidebar)
                    .inner_margin(Margin::symmetric(12, 14))
                    .stroke(Stroke::new(1.0_f32, t.border_default)),
            )
            .show(ctx, |ui| {
                // Brand
                ui.horizontal(|ui| {
                    let (logo_rect, _) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::hover());
                    paint_brand_mark(ui.painter(), logo_rect, &t);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(
                            RichText::new("HARMONY")
                                .size(15.0)
                                .strong()
                                .color(t.text_primary),
                        );
                        ui.label(
                            RichText::new(format!("v{CURRENT_VERSION}"))
                                .size(10.5)
                                .color(t.text_secondary),
                        );
                    });
                });

                ui.add_space(16.0);

                // Library navigation
                ui.label(
                    RichText::new("LIBRARY")
                        .size(10.5)
                        .strong()
                        .color(t.text_secondary),
                );
                ui.add_space(2.0);
                if nav_row(
                    ui,
                    &t,
                    "All Sounds",
                    all_count,
                    self.category_filter == CategoryFilter::All,
                )
                .clicked()
                {
                    self.category_filter = CategoryFilter::All;
                }
                if nav_row(
                    ui,
                    &t,
                    "Favorites",
                    fav_count,
                    self.category_filter == CategoryFilter::Favorites,
                )
                .clicked()
                {
                    self.category_filter = CategoryFilter::Favorites;
                }

                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("CATEGORIES")
                            .size(10.5)
                            .strong()
                            .color(t.text_secondary),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Label::new(RichText::new("+").size(14.0).color(t.accent))
                                    .sense(Sense::click()),
                            )
                            .on_hover_text("Create category")
                            .clicked()
                        {
                            self.adding_category = true;
                        }
                    });
                });

                egui::ScrollArea::vertical()
                    .id_salt("sidebar_cats")
                    .max_height((ui.available_height() - 190.0).max(60.0))
                    .show(ui, |ui| {
                        for cat in &categories {
                            let count = self
                                .config
                                .clips
                                .iter()
                                .filter(|c| c.category.eq_ignore_ascii_case(cat))
                                .count();
                            let active = matches!(&self.category_filter, CategoryFilter::Named(n) if n.eq_ignore_ascii_case(cat));
                            let row_bg = if active {
                                t.accent_soft
                            } else {
                                Color32::TRANSPARENT
                            };
                            Frame::NONE
                                .fill(row_bg)
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::symmetric(8, 5))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let lbl = ui.add_sized(
                                            [ui.available_width() - 36.0, 18.0],
                                            egui::Label::new(
                                                RichText::new(cat).size(13.0).color(if active {
                                                    t.accent
                                                } else {
                                                    t.text_primary
                                                }),
                                            )
                                            .truncate()
                                            .sense(Sense::click()),
                                        );
                                        if lbl.clicked() {
                                            self.category_filter =
                                                CategoryFilter::Named(cat.clone());
                                        }
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            if ui
                                                .add(
                                                    egui::Label::new(
                                                        RichText::new("x")
                                                            .size(10.5)
                                                            .color(t.text_secondary),
                                                    )
                                                    .sense(Sense::click()),
                                                )
                                                .on_hover_text("Delete category")
                                                .clicked()
                                            {
                                                remove_cat = Some(cat.clone());
                                            }
                                            ui.label(
                                                RichText::new(format!("{count}"))
                                                    .size(11.0)
                                                    .color(t.text_secondary),
                                            );
                                        });
                                    });
                                });
                        }

                        if self.adding_category {
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut self.new_category_input)
                                    .desired_width(f32::INFINITY)
                                    .hint_text("Category name"),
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
                        }
                    });

                // Bottom action stack
                ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                    ui.spacing_mut().item_spacing.y = 7.0;

                    if ui
                        .add(
                            egui::Button::new(RichText::new("Settings").size(13.0))
                                .fill(t.bg_control)
                                .stroke(Stroke::new(1.0_f32, t.border_default))
                                .corner_radius(CornerRadius::same(8))
                                .min_size(Vec2::new(ui.available_width(), 32.0)),
                        )
                        .clicked()
                    {
                        self.recheck_tools();
                        self.show_settings_modal = true;
                    }

                    if !missing.is_empty() && !self.installing_tools {
                        let lbl = format!("Install Tools ({})", missing.len());
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(lbl).size(12.5).strong().color(t.accent),
                                )
                                .fill(t.accent_soft)
                                .stroke(Stroke::new(1.0_f32, t.accent))
                                .corner_radius(CornerRadius::same(8))
                                .min_size(Vec2::new(ui.available_width(), 32.0)),
                            )
                            .on_hover_text("Install missing ffmpeg / yt-dlp via official WinGet")
                            .clicked()
                        {
                            self.recheck_tools();
                            self.show_install_modal = true;
                        }
                    }

                    if ui
                        .add(
                            egui::Button::new(RichText::new("Import URL").size(13.0))
                                .fill(t.bg_control)
                                .stroke(Stroke::new(1.0_f32, t.border_default))
                                .corner_radius(CornerRadius::same(8))
                                .min_size(Vec2::new(ui.available_width(), 32.0)),
                        )
                        .clicked()
                    {
                        self.recheck_tools();
                        self.show_url_modal = true;
                    }

                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("+ Add Audio")
                                    .size(13.5)
                                    .strong()
                                    .color(t.accent_fg),
                            )
                            .fill(t.accent)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(8))
                            .min_size(Vec2::new(ui.available_width(), 36.0)),
                        )
                        .clicked()
                    {
                        self.open_file_picker(ctx);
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

    fn draw_top_bar(&mut self, ctx: &egui::Context) {
        let t = self.tokens;
        let mut selected_theme = self.theme_id;
        let mut exclusive_changed = false;

        egui::TopBottomPanel::top("top_bar")
            .frame(
                Frame::NONE
                    .fill(t.bg_canvas)
                    .inner_margin(Margin::symmetric(18, 12))
                    .stroke(Stroke::new(1.0_f32, t.border_default)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let search_w = (ui.available_width() - 320.0).clamp(140.0, 380.0);
                    let extra = if self.search_query.is_empty() {
                        0.0
                    } else {
                        26.0
                    };
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.search_query)
                            .desired_width(search_w - extra)
                            .hint_text("Search sounds or hotkeys...")
                            .margin(Margin::symmetric(12, 7)),
                    );
                    if !self.search_query.is_empty()
                        && ui.small_button("x").on_hover_text("Clear search").clicked()
                    {
                        self.search_query.clear();
                        resp.request_focus();
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        // Astryx theme picker
                        egui::ComboBox::from_id_salt("theme_picker")
                            .width(126.0)
                            .selected_text(self.theme_id.label())
                            .show_ui(ui, |ui| {
                                for &tid in ThemeId::ALL {
                                    ui.selectable_value(&mut selected_theme, tid, tid.label());
                                }
                            });

                        // Segmented Overlap / Single mode switch
                        let excl = self.config.settings.exclusive_play;
                        Frame::NONE
                            .fill(t.bg_control)
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::same(3))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 2.0;
                                    if mode_segment(ui, &t, "Overlap", !excl)
                                        .on_hover_text("Play multiple sounds together")
                                        .clicked()
                                        && excl
                                    {
                                        self.config.settings.exclusive_play = false;
                                        exclusive_changed = true;
                                    }
                                    if mode_segment(ui, &t, "Single", excl)
                                        .on_hover_text("Playing a sound stops any other sound")
                                        .clicked()
                                        && !excl
                                    {
                                        self.config.settings.exclusive_play = true;
                                        exclusive_changed = true;
                                    }
                                });
                            });
                    });
                });
            });

        if selected_theme != self.theme_id {
            self.set_theme(ctx, selected_theme);
        }
        if exclusive_changed {
            self.engine
                .set_exclusive_play(self.config.settings.exclusive_play);
            self.save_config();
        }
    }

    fn draw_banners(&mut self, ctx: &egui::Context) {
        let t = self.tokens;
        let now = Instant::now();
        self.toasts.retain(|toast| toast.expires_at > now);

        if self.available_update.is_none() && self.jobs.is_empty() && self.toasts.is_empty() {
            return;
        }

        let mut open_update_url: Option<String> = None;
        let mut dismiss_update = false;

        egui::TopBottomPanel::top("status_banners")
            .frame(
                Frame::NONE
                    .fill(t.bg_canvas)
                    .inner_margin(Margin::symmetric(18, 6)),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;

                if let Some(info) = &self.available_update {
                    Frame::NONE
                        .fill(t.accent_soft)
                        .stroke(Stroke::new(1.0_f32, t.accent))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "Update available: {} ({})",
                                        info.name, info.tag_name
                                    ))
                                    .size(12.5)
                                    .strong()
                                    .color(t.text_primary),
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
                                                    .color(t.accent_fg),
                                            )
                                            .fill(t.accent)
                                            .stroke(Stroke::NONE)
                                            .corner_radius(CornerRadius::same(6)),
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
                        .fill(t.accent_soft)
                        .stroke(Stroke::new(1.0_f32, t.accent))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(
                                    RichText::new(&job.label).size(12.5).color(t.text_primary),
                                );
                            });
                        });
                }

                let mut dismiss_idx = None;
                for (i, toast) in self.toasts.iter().enumerate() {
                    let (bg, border, fg) = if toast.is_error {
                        (t.danger_soft, t.danger, t.danger)
                    } else {
                        (t.positive_soft, t.positive, t.positive)
                    };
                    Frame::NONE
                        .fill(bg)
                        .stroke(Stroke::new(1.0_f32, border))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(12, 7))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&toast.message).size(12.5).color(fg));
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
        let t = self.tokens;
        let mut device_changed = false;
        let mut vol_changed = false;

        egui::TopBottomPanel::bottom("bottom_mixer")
            .frame(
                Frame::NONE
                    .fill(t.bg_sidebar)
                    .inner_margin(Margin::symmetric(18, 12))
                    .stroke(Stroke::new(1.0_f32, t.border_default)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;

                        // Primary output (Speakers / Headphones)
                        ui.horizontal(|ui| {
                            ui.allocate_ui_with_layout(
                                Vec2::new(86.0, 22.0),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new("Speakers")
                                            .size(12.5)
                                            .strong()
                                            .color(t.text_secondary),
                                    );
                                },
                            );

                            let current_label = self
                                .config
                                .primary_device
                                .as_deref()
                                .unwrap_or("Default");
                            egui::ComboBox::from_id_salt("primary_device_combo")
                                .width(210.0)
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
                                &t,
                                IconKind::Speaker(!self.config.muted.0),
                                if self.config.muted.0 {
                                    t.danger
                                } else {
                                    t.text_primary
                                },
                                "Mute / unmute speakers",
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
                                    .size(11.5)
                                    .color(t.text_secondary),
                            );

                            if icon_button(
                                ui,
                                &t,
                                IconKind::Restart,
                                t.text_secondary,
                                "Refresh audio devices",
                            )
                            .clicked()
                            {
                                self.devices = list_output_devices();
                                self.push_toast("Refreshed audio devices.".into(), false);
                            }
                        });

                        // Secondary output (Microphone / Virtual Cable)
                        ui.horizontal(|ui| {
                            ui.allocate_ui_with_layout(
                                Vec2::new(86.0, 22.0),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new("Mic / Cable")
                                            .size(12.5)
                                            .strong()
                                            .color(t.text_secondary),
                                    );
                                },
                            );

                            let current_label = self
                                .config
                                .secondary_device
                                .as_deref()
                                .unwrap_or("None (Disabled)");
                            egui::ComboBox::from_id_salt("secondary_device_combo")
                                .width(210.0)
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
                                &t,
                                IconKind::Speaker(!self.config.muted.1),
                                if self.config.muted.1 {
                                    t.danger
                                } else {
                                    t.text_primary
                                },
                                "Mute / unmute mic output",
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
                                    .size(11.5)
                                    .color(t.text_secondary),
                            );
                        });
                    });

                    // Global transport buttons
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let stop_active = snapshot.active_count > 0;
                        let stop_sub = self
                            .config
                            .hotkeys
                            .stop_all_keys
                            .first()
                            .map(String::as_str)
                            .unwrap_or("No key");
                        let stop_btn = egui::Button::new(
                            RichText::new(format!("Stop All\n{stop_sub}"))
                                .size(11.5)
                                .strong()
                                .color(if stop_active {
                                    Color32::WHITE
                                } else {
                                    t.text_secondary
                                }),
                        )
                        .fill(if stop_active { t.danger } else { t.bg_control })
                        .stroke(Stroke::new(
                            1.0_f32,
                            if stop_active {
                                t.danger
                            } else {
                                t.border_default
                            },
                        ))
                        .corner_radius(CornerRadius::same(10))
                        .min_size(Vec2::new(104.0, 48.0));
                        if ui.add_enabled(stop_active, stop_btn).clicked() {
                            self.engine.stop_all();
                        }

                        let pause_lbl = if snapshot.any_paused && !snapshot.any_playing {
                            "Resume"
                        } else {
                            "Pause All"
                        };
                        let pause_sub = self
                            .config
                            .hotkeys
                            .pause_resume_keys
                            .first()
                            .map(String::as_str)
                            .unwrap_or("No key");
                        let pause_btn = egui::Button::new(
                            RichText::new(format!("{pause_lbl}\n{pause_sub}"))
                                .size(11.5)
                                .strong()
                                .color(if stop_active {
                                    t.text_primary
                                } else {
                                    t.text_secondary
                                }),
                        )
                        .fill(if snapshot.any_paused && !snapshot.any_playing {
                            t.warning_soft
                        } else {
                            t.bg_control
                        })
                        .stroke(Stroke::new(
                            1.0_f32,
                            if snapshot.any_paused && !snapshot.any_playing {
                                t.warning
                            } else {
                                t.border_default
                            },
                        ))
                        .corner_radius(CornerRadius::same(10))
                        .min_size(Vec2::new(104.0, 48.0));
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
        let t = self.tokens;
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
            .filter(|c| {
                if query.is_empty() {
                    return true;
                }
                c.name.to_ascii_lowercase().contains(&query)
                    || c.hotkeys
                        .iter()
                        .any(|hk| hk.to_ascii_lowercase().contains(&query))
            })
            .map(|c| c.id)
            .collect();

        let mut remove_hk: Option<(u64, usize)> = None;
        let mut commit_rename: Option<(u64, String)> = None;
        let mut cancel_rename = false;
        let mut toggle_fav: Option<u64> = None;
        let mut toggle_loop: Option<u64> = None;

        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(t.bg_canvas).inner_margin(Margin::same(18)))
            .show(ctx, |ui| {
                if self.config.clips.is_empty() {
                    self.draw_empty_state(ui, ctx);
                    return;
                }
                if filtered_ids.is_empty() {
                    ui.centered_and_justified(|ui| {
                        ui.label(
                            RichText::new("No sounds match your current filter.")
                                .size(14.5)
                                .color(t.text_secondary),
                        );
                    });
                    return;
                }

                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let avail = ui.available_width();
                        let cols = ((avail / 380.0).floor() as usize).clamp(1, 3);
                        let spacing = 14.0;
                        let card_width =
                            ((avail - spacing * (cols as f32 - 1.0)) / cols as f32).max(300.0);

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
                                            &mut remove_hk,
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
        if let Some((clip_id, hk_idx)) = remove_hk {
            if let Some(clip) = self.config.clips.iter_mut().find(|c| c.id == clip_id) {
                clip.remove_hotkey(hk_idx);
            }
            self.save_config();
            self.sync_hotkeys();
        }
    }

    fn draw_empty_state(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.tokens;
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.22).max(32.0));
            Frame::NONE
                .fill(t.bg_surface)
                .stroke(Stroke::new(1.0_f32, t.border_default))
                .corner_radius(CornerRadius::same(16))
                .inner_margin(Margin::symmetric(44, 36))
                .show(ui, |ui| {
                    ui.set_max_width(440.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("Welcome to Harmony")
                                .size(22.0)
                                .strong()
                                .color(t.text_primary),
                        );
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(
                                "Drag and drop audio/video files anywhere here, add files from disk, or import straight from YouTube.",
                            )
                            .size(13.5)
                            .color(t.text_secondary),
                        );
                        ui.add_space(20.0);
                        ui.horizontal(|ui| {
                            ui.add_space(56.0);
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("+ Add Audio")
                                            .size(14.0)
                                            .strong()
                                            .color(t.accent_fg),
                                    )
                                    .fill(t.accent)
                                    .stroke(Stroke::NONE)
                                    .corner_radius(CornerRadius::same(9))
                                    .min_size(Vec2::new(140.0, 38.0)),
                                )
                                .clicked()
                            {
                                self.open_file_picker(ctx);
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Import URL")
                                            .size(14.0)
                                            .color(t.text_primary),
                                    )
                                    .fill(t.bg_control)
                                    .stroke(Stroke::new(1.0_f32, t.border_default))
                                    .corner_radius(CornerRadius::same(9))
                                    .min_size(Vec2::new(124.0, 38.0)),
                                )
                                .clicked()
                            {
                                self.recheck_tools();
                                self.show_url_modal = true;
                            }
                        });
                        ui.add_space(16.0);
                        ui.label(
                            RichText::new("Hotkeys never block your typing • Bind multiple combos per sound")
                                .size(11.5)
                                .color(t.text_secondary),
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
        remove_hk: &mut Option<(u64, usize)>,
        commit_rename: &mut Option<(u64, String)>,
        cancel_rename: &mut bool,
        toggle_fav: &mut Option<u64>,
        toggle_loop: &mut Option<u64>,
    ) {
        let t = self.tokens;
        let status = state.map(|s| s.status).unwrap_or(ClipStatus::Stopped);
        let duration = Duration::from_millis(clip.duration_ms);
        let position = state.map(|s| s.position).unwrap_or(Duration::ZERO);
        let clip_accent = clip
            .color
            .map(|[r, g, b]| Color32::from_rgb(r, g, b))
            .unwrap_or(t.accent);
        let border_color = match status {
            ClipStatus::Playing => t.positive,
            ClipStatus::Paused => t.warning,
            ClipStatus::Stopped => clip
                .color
                .map(|[r, g, b]| Color32::from_rgb(r, g, b).linear_multiply(0.5))
                .unwrap_or(t.border_default),
        };
        let is_renaming = self
            .renaming_clip
            .as_ref()
            .is_some_and(|(id, _)| *id == clip.id);
        let spec = spec_for_clip(clip);

        let frame_resp = Frame::NONE
            .fill(if status == ClipStatus::Playing {
                t.bg_elevated
            } else {
                t.bg_surface
            })
            .stroke(Stroke::new(
                if status == ClipStatus::Stopped {
                    1.0_f32
                } else {
                    1.8_f32
                },
                border_color,
            ))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin {
                left: 16,
                right: 14,
                top: 13,
                bottom: 13,
            })
            .show(ui, |ui| {
                ui.set_width((width - 30.0).max(260.0));
                ui.spacing_mut().item_spacing.y = 10.0;

                // Header: big play circle, icon, title, star, Edit button
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;

                    let play_icon = if status == ClipStatus::Playing {
                        IconKind::Pause
                    } else {
                        IconKind::Play
                    };
                    let play_fill = if status == ClipStatus::Playing {
                        t.positive
                    } else {
                        clip_accent
                    };
                    if transport_circle_button(
                        ui,
                        36.0,
                        play_icon,
                        play_fill,
                        t.accent_fg,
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

                    let title_w = (ui.available_width() - 80.0).max(80.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(title_w, 36.0),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;
                                let (icon_rect, _) =
                                    ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                                paint_clip_icon(
                                    ui.painter(),
                                    icon_rect,
                                    clip.icon.as_deref().unwrap_or("wave"),
                                    clip_accent,
                                );
                                if is_renaming {
                                    if let Some((_, ref mut draft)) = self.renaming_clip {
                                        let resp = ui.add(
                                            egui::TextEdit::singleline(draft)
                                                .desired_width(title_w - 22.0)
                                                .margin(Margin::symmetric(4, 1)),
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
                                        [(title_w - 22.0).max(40.0), 19.0],
                                        egui::Label::new(
                                            RichText::new(&clip.name)
                                                .size(14.0)
                                                .strong()
                                                .color(t.text_primary),
                                        )
                                        .truncate(),
                                    );
                                    if title_resp.double_clicked() {
                                        self.renaming_clip = Some((clip.id, clip.name.clone()));
                                    }
                                    title_resp.on_hover_text(format!(
                                        "{}\nDouble-click to rename",
                                        clip.path.display()
                                    ));
                                }
                            });

                            let (trim_s_ms, trim_e_ms) = clip.effective_trim_ms();
                            let display_secs = self
                                .seek_drafts
                                .get(&clip.id)
                                .copied()
                                .unwrap_or_else(|| {
                                    position
                                        .as_secs_f64()
                                        .min(duration.as_secs_f64().max(0.01))
                                });
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.label(
                                    RichText::new(format!(
                                        "{} / {}",
                                        format_duration(Duration::from_secs_f64(display_secs)),
                                        format_duration(duration)
                                    ))
                                    .monospace()
                                    .size(10.5)
                                    .color(t.text_secondary),
                                );
                                if (clip.volume - 1.0).abs() > 0.01 {
                                    small_tag(
                                        ui,
                                        &format!("{:.0}%", clip.volume * 100.0),
                                        t.accent_soft,
                                        t.accent,
                                    );
                                }
                                if clip.is_trimmed() {
                                    small_tag(
                                        ui,
                                        &format!(
                                            "{}-{}",
                                            format_duration(Duration::from_millis(trim_s_ms)),
                                            format_duration(Duration::from_millis(trim_e_ms))
                                        ),
                                        t.warning_soft,
                                        t.warning,
                                    );
                                }
                            });
                        },
                    );

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if icon_button(
                            ui,
                            &t,
                            IconKind::More,
                            if self.customize_clip_id == Some(clip.id) {
                                t.accent
                            } else {
                                t.text_secondary
                            },
                            "Edit volume, trim, category, color, icon, order & delete",
                        )
                        .clicked()
                        {
                            self.customize_clip_id = Some(clip.id);
                        }
                        if icon_button(
                            ui,
                            &t,
                            IconKind::Star(clip.favorite),
                            if clip.favorite {
                                t.warning
                            } else {
                                t.text_secondary
                            },
                            "Toggle favorite",
                        )
                        .clicked()
                        {
                            *toggle_fav = Some(clip.id);
                        }
                    });
                });

                // Waveform seek bar row + compact secondary transport
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    let total_secs = duration.as_secs_f64().max(0.01);
                    let (trim_s_ms, trim_e_ms) = clip.effective_trim_ms();
                    let display_secs = self
                        .seek_drafts
                        .get(&clip.id)
                        .copied()
                        .unwrap_or_else(|| position.as_secs_f64().min(total_secs));

                    let bar_w = (ui.available_width() - 96.0).max(80.0);
                    let wf_res = waveform_seek_bar(
                        ui,
                        &t,
                        bar_w,
                        34.0,
                        &clip.waveform,
                        display_secs,
                        total_secs,
                        trim_s_ms as f64 / 1000.0,
                        trim_e_ms as f64 / 1000.0,
                        if status == ClipStatus::Playing {
                            t.positive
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

                    if transport_small_button(ui, &t, IconKind::Restart, None, "Restart").clicked()
                    {
                        self.engine.restart(clip.id, spec.clone());
                    }
                    if transport_small_button(ui, &t, IconKind::Stop, None, "Stop").clicked() {
                        self.engine.stop_clip(clip.id);
                    }
                    if transport_small_button(
                        ui,
                        &t,
                        IconKind::Loop,
                        if clip.looped { Some(clip_accent) } else { None },
                        "Toggle loop",
                    )
                    .clicked()
                    {
                        *toggle_loop = Some(clip.id);
                    }
                });

                // Multi-hotkey pills row + "+ Key"
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(5.0, 4.0);
                    for (idx, hk) in clip.hotkeys.iter().enumerate() {
                        let conflict = normalize_hotkey_spec(hk)
                            .ok()
                            .is_some_and(|n| self.conflict_keys.contains(&n));
                        if hotkey_pill(ui, &t, hk, conflict) {
                            *remove_hk = Some((clip.id, idx));
                        }
                    }
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("+ Key").size(10.5).color(t.accent),
                            )
                            .fill(t.accent_soft)
                            .stroke(Stroke::new(1.0_f32, t.accent.linear_multiply(0.5)))
                            .corner_radius(CornerRadius::same(6))
                            .min_size(Vec2::new(46.0, 20.0)),
                        )
                        .on_hover_text("Add a key or multi-key combination")
                        .clicked()
                    {
                        self.begin_hotkey_capture(HotkeyCaptureTarget::Clip(clip.id));
                    }
                });
            });

        if clip.color.is_some() {
            let r = frame_resp.response.rect;
            let stripe = Rect::from_min_max(
                r.left_top() + Vec2::new(1.0, 8.0),
                egui::Pos2::new(r.left() + 4.5, r.bottom() - 8.0),
            );
            ui.painter()
                .rect_filled(stripe, CornerRadius::same(2), clip_accent);
        }
    }

    fn draw_capture_modal(&mut self, ctx: &egui::Context) {
        let Some(target) = self.capture_target.clone() else {
            return;
        };
        let t = self.tokens;
        let target_name = match &target {
            HotkeyCaptureTarget::Clip(id) => self
                .config
                .clips
                .iter()
                .find(|c| c.id == *id)
                .map(|c| format!("Add shortcut for \"{}\"", c.name))
                .unwrap_or_else(|| "Add clip shortcut".into()),
            HotkeyCaptureTarget::PauseResumeAll => "Add shortcut for Pause / Resume All".into(),
            HotkeyCaptureTarget::StopAll => "Add shortcut for Stop All".into(),
        };
        let mut cancel = false;

        egui::Window::new("Record Hotkey")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(400.0, 170.0))
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.spacing_mut().item_spacing.y = 12.0;
                    ui.label(RichText::new(target_name).size(13.5).color(t.text_secondary));
                    Frame::NONE
                        .fill(t.bg_canvas)
                        .stroke(Stroke::new(1.5_f32, t.accent))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(20, 16))
                        .show(ui, |ui| {
                            let text = if self.capture_preview.is_empty() {
                                "Waiting for keys..."
                            } else {
                                &self.capture_preview
                            };
                            ui.label(
                                RichText::new(text)
                                    .monospace()
                                    .size(20.0)
                                    .strong()
                                    .color(if self.capture_preview.is_empty() {
                                        t.text_secondary
                                    } else {
                                        t.accent
                                    }),
                            );
                        });
                    ui.label(
                        RichText::new("Hold any 1–4 keys (e.g. Ctrl+Shift+1 or Alt+Q+W), then release • Esc cancels")
                            .size(11.5)
                            .color(t.text_secondary),
                    );
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });

        if cancel {
            self.cancel_hotkey_capture();
        }
    }

    fn draw_customize_modal(&mut self, ctx: &egui::Context) {
        let Some(clip_id) = self.customize_clip_id else {
            return;
        };
        let t = self.tokens;
        let categories = self.config.all_categories();
        let mut open = true;
        let mut dirty = false;
        let mut update_vol: Option<f32> = None;
        let mut update_trim: Option<(Duration, Option<Duration>)> = None;
        let mut update_loop: Option<bool> = None;
        let mut move_delta: Option<isize> = None;
        let mut delete_clip = false;

        let Some(clip_idx) = self.config.clips.iter().position(|c| c.id == clip_id) else {
            self.customize_clip_id = None;
            return;
        };
        let clip_name = self.config.clips[clip_idx].name.clone();

        egui::Window::new(format!("Edit: {clip_name}"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(450.0, 390.0))
            .show(ctx, |ui| {
                let clip = &mut self.config.clips[clip_idx];
                ui.spacing_mut().item_spacing.y = 10.0;

                ui.label(RichText::new("Clip Volume").strong().color(t.accent));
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

                ui.label(RichText::new("Trim Range (seconds)").strong().color(t.accent));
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

                ui.horizontal(|ui| {
                    ui.label(RichText::new("Category:").strong().color(t.accent));
                    let sel_text = if clip.category.is_empty() {
                        "Uncategorized"
                    } else {
                        &clip.category
                    };
                    egui::ComboBox::from_id_salt("clip_category_combo")
                        .width(190.0)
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

                ui.horizontal(|ui| {
                    ui.label(RichText::new("Color:").strong().color(t.accent));
                    for (label, rgb) in CLIP_COLOR_PALETTE {
                        let col = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                        let selected = clip.color == Some(*rgb);
                        let (r, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
                        ui.painter().circle_filled(r.center(), 8.5, col);
                        if selected {
                            ui.painter().circle_stroke(
                                r.center(),
                                10.5,
                                Stroke::new(1.8_f32, t.text_primary),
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

                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Icon:").strong().color(t.accent));
                    for (id, label) in CLIP_ICONS {
                        let selected = clip.icon.as_deref().unwrap_or("wave") == *id;
                        let (r, resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
                        ui.painter().rect_filled(
                            r,
                            CornerRadius::same(6),
                            if selected { t.accent_soft } else { t.bg_control },
                        );
                        ui.painter().rect_stroke(
                            r,
                            CornerRadius::same(6),
                            Stroke::new(
                                1.0_f32,
                                if selected { t.accent } else { t.border_default },
                            ),
                            StrokeKind::Inside,
                        );
                        paint_clip_icon(
                            ui.painter(),
                            r.shrink(5.0),
                            id,
                            if selected { t.accent } else { t.text_primary },
                        );
                        if resp.on_hover_text(*label).clicked() {
                            clip.icon = Some((*id).to_string());
                            dirty = true;
                        }
                    }
                });

                ui.separator();

                ui.horizontal(|ui| {
                    if ui.button("Move Up").clicked() {
                        move_delta = Some(-1);
                    }
                    if ui.button("Move Down").clicked() {
                        move_delta = Some(1);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Remove Sound").color(Color32::WHITE),
                                )
                                .fill(t.danger)
                                .stroke(Stroke::NONE)
                                .corner_radius(CornerRadius::same(7)),
                            )
                            .clicked()
                        {
                            delete_clip = true;
                        }
                    });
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
        if let Some(delta) = move_delta {
            self.move_clip(clip_id, delta);
        }
        if delete_clip {
            self.remove_clip(clip_id);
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
        let t = self.tokens;
        let rect = ctx.screen_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("drag_overlay"),
        ));
        painter.rect_filled(rect, 0.0, t.bg_canvas.linear_multiply(0.88));
        let inner = rect.shrink(24.0);
        painter.rect_stroke(
            inner,
            CornerRadius::same(16),
            Stroke::new(2.0_f32, t.accent),
            StrokeKind::Inside,
        );
        painter.text(
            inner.center(),
            Align2::CENTER_CENTER,
            "Drop audio or video files to add to Harmony",
            FontId::proportional(20.0),
            t.text_primary,
        );
    }

    fn draw_install_modal(&mut self, ctx: &egui::Context) {
        if !self.show_install_modal {
            return;
        }
        let t = self.tokens;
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
                    .color(t.text_secondary),
                );
                tool_badge(ui, &t, "ffmpeg (Gyan.FFmpeg)", self.tool_status.ffmpeg.is_some());
                tool_badge(ui, &t, "yt-dlp (yt-dlp.yt-dlp)", self.tool_status.ytdlp.is_some());
                ui.label(
                    RichText::new("Nothing is downloaded or run until you click Install.")
                        .size(11.5)
                        .color(t.text_secondary),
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
                                    RichText::new(label).strong().color(t.accent_fg),
                                )
                                .fill(t.accent)
                                .stroke(Stroke::NONE)
                                .corner_radius(CornerRadius::same(7)),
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
        let t = self.tokens;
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
                        .color(t.text_secondary),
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
                    tool_badge(ui, &t, "yt-dlp", self.tool_status.ytdlp.is_some());
                    tool_badge(ui, &t, "ffmpeg", self.tool_status.ffmpeg.is_some());
                    if !missing.is_empty()
                        && !self.installing_tools
                        && ui
                            .add(
                                egui::Button::new(
                                    RichText::new(if missing.len() == 2 {
                                        "Install Both"
                                    } else {
                                        "Install Missing"
                                    })
                                    .color(t.accent),
                                )
                                .fill(t.accent_soft),
                            )
                            .clicked()
                    {
                        install_req = Some(missing.clone());
                    }
                });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Download & Add").strong().color(t.accent_fg),
                            )
                            .fill(t.accent)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(7)),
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
        let t = self.tokens;
        let mut open = self.show_settings_modal;
        let mut startup_dirty = false;
        let mut settings_dirty = false;
        let mut recheck = false;
        let mut install_req: Option<Vec<ExternalTool>> = None;
        let missing_tools = self.missing_tools();
        let mut do_export = false;
        let mut do_import_mode: Option<bool> = None;
        let mut do_update_check = false;
        let mut remove_global: Option<(bool, usize)> = None;
        let mut start_global_rec: Option<HotkeyCaptureTarget> = None;

        egui::Window::new("Settings")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(560.0, 510.0))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 9.0;

                    // Startup & tray
                    ui.label(RichText::new("Startup & System Tray").strong().color(t.accent));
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

                    // Global transport multi-hotkeys
                    ui.label(
                        RichText::new("Global Hotkeys (non-blocking — keyboard typing still works)")
                            .strong()
                            .color(t.accent),
                    );
                    for (is_pause, label, keys) in [
                        (
                            true,
                            "Pause / Resume All",
                            self.config.hotkeys.pause_resume_keys.clone(),
                        ),
                        (
                            false,
                            "Stop All",
                            self.config.hotkeys.stop_all_keys.clone(),
                        ),
                    ] {
                        ui.horizontal_wrapped(|ui| {
                            ui.allocate_ui_with_layout(
                                Vec2::new(140.0, 22.0),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.label(label);
                                },
                            );
                            for (idx, hk) in keys.iter().enumerate() {
                                let conflict = normalize_hotkey_spec(hk)
                                    .ok()
                                    .is_some_and(|n| self.conflict_keys.contains(&n));
                                if hotkey_pill(ui, &t, hk, conflict) {
                                    remove_global = Some((is_pause, idx));
                                }
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("+ Key").size(11.0).color(t.accent),
                                    )
                                    .fill(t.accent_soft)
                                    .corner_radius(CornerRadius::same(6)),
                                )
                                .clicked()
                            {
                                start_global_rec = Some(if is_pause {
                                    HotkeyCaptureTarget::PauseResumeAll
                                } else {
                                    HotkeyCaptureTarget::StopAll
                                });
                            }
                        });
                    }

                    ui.separator();

                    // Profiles
                    ui.label(RichText::new("Soundboard Profiles").strong().color(t.accent));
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

                    // External tools
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("External Tools").strong().color(t.accent));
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
                                                .color(t.accent),
                                        )
                                        .fill(t.accent_soft),
                                    )
                                    .clicked()
                            {
                                install_req =
                                    Some(vec![ExternalTool::Ffmpeg, ExternalTool::Ytdlp]);
                            }
                        });
                    });

                    ui.horizontal(|ui| {
                        tool_badge(ui, &t, "ffmpeg", self.tool_status.ffmpeg.is_some());
                        ui.add(
                            egui::TextEdit::singleline(&mut self.ffmpeg_input)
                                .desired_width(220.0)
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
                                    egui::Button::new(RichText::new("Install").color(t.accent))
                                        .fill(t.accent_soft),
                                )
                                .clicked()
                        {
                            install_req = Some(vec![ExternalTool::Ffmpeg]);
                        }
                    });

                    ui.horizontal(|ui| {
                        tool_badge(ui, &t, "yt-dlp", self.tool_status.ytdlp.is_some());
                        ui.add(
                            egui::TextEdit::singleline(&mut self.ytdlp_input)
                                .desired_width(220.0)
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
                                    egui::Button::new(RichText::new("Install").color(t.accent))
                                        .fill(t.accent_soft),
                                )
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
                                .color(t.accent),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add_enabled(
                                    !self.checking_update,
                                    egui::Button::new(if self.checking_update {
                                        "Checking..."
                                    } else {
                                        "Check Now"
                                    }),
                                )
                                .clicked()
                            {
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
            });

        if !open {
            self.show_settings_modal = false;
        }
        if recheck {
            self.recheck_tools();
        }
        if let Some((is_pause, idx)) = remove_global {
            let vec = if is_pause {
                &mut self.config.hotkeys.pause_resume_keys
            } else {
                &mut self.config.hotkeys.stop_all_keys
            };
            if idx < vec.len() {
                vec.remove(idx);
                self.save_config();
                self.sync_hotkeys();
            }
        }
        if let Some(target) = start_global_rec {
            self.begin_hotkey_capture(target);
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
        self.process_hotkey_recording(ctx);
        self.handle_dropped_files(ctx);

        let snapshot = self.engine.snapshot();
        if snapshot.last_error != self.last_audio_error {
            if let Some(err) = snapshot.last_error.clone() {
                self.push_toast(err, true);
            }
            self.last_audio_error = snapshot.last_error.clone();
        }

        self.draw_sidebar(ctx);
        self.draw_top_bar(ctx);
        self.draw_banners(ctx);
        self.draw_bottom_mixer(ctx, &snapshot);
        self.draw_clip_grid(ctx, &snapshot);
        self.draw_drag_overlay(ctx);
        self.draw_customize_modal(ctx);
        self.draw_install_modal(ctx);
        self.draw_url_modal(ctx);
        self.draw_settings_modal(ctx);
        self.draw_capture_modal(ctx);

        if self.bridge.window_visible.load(Ordering::Relaxed) {
            if snapshot.any_playing || !self.jobs.is_empty() {
                ctx.request_repaint_after(Duration::from_millis(66));
            } else if let Some(soonest) = self.toasts.iter().map(|t| t.expires_at).min() {
                ctx.request_repaint_after(soonest.saturating_duration_since(Instant::now()));
            }
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.hotkeys.shutdown();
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

fn nav_row(
    ui: &mut egui::Ui,
    t: &ThemeTokens,
    label: &str,
    count: usize,
    active: bool,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::click());
    let bg = if active {
        t.accent_soft
    } else if resp.hovered() {
        t.bg_control_hover
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, CornerRadius::same(8), bg);
    ui.painter().text(
        egui::Pos2::new(rect.left() + 10.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        if active { t.accent } else { t.text_primary },
    );
    ui.painter().text(
        egui::Pos2::new(rect.right() - 10.0, rect.center().y),
        Align2::RIGHT_CENTER,
        format!("{count}"),
        FontId::proportional(11.0),
        if active { t.accent } else { t.text_secondary },
    );
    resp
}

fn mode_segment(ui: &mut egui::Ui, t: &ThemeTokens, label: &str, active: bool) -> egui::Response {
    ui.add(
        egui::Button::new(
            RichText::new(label)
                .size(12.0)
                .strong()
                .color(if active { t.accent_fg } else { t.text_secondary }),
        )
        .fill(if active { t.accent } else { Color32::TRANSPARENT })
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(6))
        .min_size(Vec2::new(62.0, 24.0)),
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
