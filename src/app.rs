use crate::audio::{
    format_duration, list_output_devices, probe_audio_info, AudioEngine, ClipPlaySpec, ClipStatus,
    PlaybackSnapshot,
};
use crate::canvas::{clip_icon_from_id, draw_icon, Canvas, FontEngine, Icon, Rect, CLIP_ICON_LIST};
use crate::config::{cache_dir, cleanup_cached_file, downloads_dir, ClipEntry, Config};
use crate::hotkeys::{find_conflicts, format_winit_key, normalize_hotkey_spec, HotkeyService, RecordEvent};
use crate::media::{
    convert_to_flac, download_from_url, find_binary, install_external_tools, is_native_format,
    ExternalTool,
};
use crate::startup;
use crate::theme::{tokens_for, Color, ThemeId, ThemeTokens, CLIP_COLOR_PALETTE};
use crate::update::{
    check_latest_release, open_release_url, ReleaseInfo, UpdateStatus, CURRENT_VERSION,
    GITHUB_REPO,
};
use std::collections::{HashMap, HashSet};
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{Window, WindowId};

#[derive(Clone, Debug)]
pub enum AppUserEvent {
    Wake,
    ShowWindow,
    TrayToggleWindow,
    TrayPauseResume,
    TrayStopAll,
    TrayQuit,
}

#[derive(Clone, Debug)]
enum BackgroundEvent {
    FilesPicked(Vec<PathBuf>),
    ProfileExportPath(PathBuf),
    ProfileImportPath {
        path: PathBuf,
        replace: bool,
    },
    ToolPathPicked {
        tool: ExternalTool,
        path: PathBuf,
    },
    ClipReady {
        target_clip_id: Option<u64>,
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

enum MediaTask {
    Backfill {
        clip_id: u64,
        name: String,
        path: PathBuf,
        converted_path: Option<PathBuf>,
    },
    Import {
        job_id: u64,
        name: String,
        path: PathBuf,
        native: bool,
        ffmpeg_path: Option<String>,
        cache_dir: PathBuf,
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

#[derive(Clone, Debug, PartialEq, Eq)]
enum TextField {
    None,
    Search,
    NewCategory,
    UrlInput,
    EditClipName(u64),
    FfmpegPath,
    YtdlpPath,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum DropdownKind {
    PrimaryDevice,
    SecondaryDevice,
    Theme,
    ClipCategory(u64),
}

#[derive(Clone, Debug)]
enum HitAction {
    NavAll,
    NavFavorites,
    NavCategory(String),
    DeleteCategory(String),
    StartNewCategory,
    AddAudio,
    OpenUrlModal,
    OpenInstallModal,
    OpenSettingsModal,
    FocusSearch,
    ClearSearch,
    SetExclusive(bool),
    ToggleDropdown(DropdownKind, Rect),
    SelectPrimaryDevice(Option<String>),
    SelectSecondaryDevice(Option<String>),
    SelectTheme(ThemeId),
    SelectClipCategory(u64, String),
    ToggleMute(bool),
    RefreshDevices,
    PauseAll,
    StopAll,
    PlayToggle(u64),
    RestartClip(u64),
    StopClip(u64),
    ToggleLoop(u64),
    ToggleFavorite(u64),
    OpenEditModal(u64),
    AddClipHotkey(u64),
    RemoveClipHotkey(u64, usize),
    AddGlobalHotkey(bool),
    RemoveGlobalHotkey(bool, usize),
    OpenUpdateUrl(String),
    DismissUpdate,
    DismissToast(usize),
    CloseModal,
    ApplyEditModal,
    CancelCapture,
    SubmitUrl,
    InstallTools(Vec<ExternalTool>),
    RecheckTools,
    ToggleStartWithWindows,
    ToggleStartMinimized,
    ToggleCloseToTray,
    ToggleCheckUpdates,
    CheckUpdatesNow,
    ExportProfile,
    ImportProfile(bool),
    BrowseTool(ExternalTool),
    ResetTrim(u64),
    PreviewTrim(u64),
    ResetClipVolume(u64),
    SetClipColor(u64, Option<[u8; 3]>),
    SetClipIcon(u64, String),
    DeleteClip(u64),
    FocusTextField(TextField),
    QuitApp,
}

#[derive(Clone, Debug)]
struct HitZone {
    rect: Rect,
    action: HitAction,
}

#[derive(Clone, Debug)]
enum DragKind {
    MasterVol(bool), // true = primary
    Seek(u64, f64),  // clip_id, total_secs
    ClipVol(u64),
    TrimStart(u64, f64),
    TrimEnd(u64, f64),
    TrimPick(u64, f64),
}

#[derive(Clone, Debug)]
struct PadDrag {
    clip_id: u64,
    press_x: f32,
    press_y: f32,
    grab_dx: f32,
    grab_dy: f32,
    card_w: f32,
    card_h: f32,
    active: bool,
    changed: bool,
    original_order: Vec<u64>,
}

fn format_time_precise(ms: u64) -> String {
    let mins = ms / 60_000;
    let secs = (ms % 60_000) / 1000;
    let hundredths = (ms % 1000) / 10;
    format!("{mins}:{secs:02}.{hundredths:02}")
}

struct Toast {
    message: String,
    is_error: bool,
    expires_at: Instant,
}

struct ActiveJob {
    id: u64,
    label: String,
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

#[cfg(windows)]
fn read_clipboard_text() -> Option<String> {
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    const CF_UNICODETEXT: u32 = 13;
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let handle = GetClipboardData(CF_UNICODETEXT);
        if handle.is_null() {
            CloseClipboard();
            return None;
        }
        let ptr = GlobalLock(handle) as *const u16;
        let out = if ptr.is_null() {
            None
        } else {
            let mut len = 0usize;
            while *ptr.add(len) != 0 && len < 4096 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(ptr, len);
            Some(String::from_utf16_lossy(slice))
        };
        GlobalUnlock(handle);
        CloseClipboard();
        out
    }
}

#[cfg(not(windows))]
fn read_clipboard_text() -> Option<String> {
    None
}

fn load_window_icon() -> Option<winit::window::Icon> {
    let bytes = include_bytes!("../res/icon.png");
    let img = image::load_from_memory(bytes)
        .ok()?
        .resize_exact(64, 64, image::imageops::FilterType::Lanczos3);
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    winit::window::Icon::from_rgba(rgba.into_raw(), w, h).ok()
}

pub struct HarmonyxApp {
    window: Option<Arc<Window>>,
    context: Option<softbuffer::Context<Arc<Window>>>,
    surface: Option<softbuffer::Surface<Arc<Window>, Arc<Window>>>,
    fonts: FontEngine,
    proxy: EventLoopProxy<AppUserEvent>,
    config: Config,
    theme_id: ThemeId,
    tokens: ThemeTokens,
    engine: AudioEngine,
    hotkeys: HotkeyService,
    clip_lookup: Arc<RwLock<HashMap<u64, ClipPlaySpec>>>,
    record_rx: Receiver<RecordEvent>,
    bg_tx: Sender<BackgroundEvent>,
    bg_rx: Receiver<BackgroundEvent>,
    media_tx: Sender<MediaTask>,
    _tray_icon: Option<tray_icon::TrayIcon>,
    devices: Vec<String>,
    search_query: String,
    category_filter: CategoryFilter,
    adding_category: bool,
    new_category_input: String,
    scroll_y: f32,
    max_scroll_y: f32,
    mouse_x: f32,
    mouse_y: f32,
    modifiers: ModifiersState,
    focused_field: TextField,
    active_drag: Option<(DragKind, Rect)>,
    seek_drafts: HashMap<u64, f64>,
    hits: Vec<HitZone>,
    slider_zones: Vec<(DragKind, Rect, Rect)>,
    pad_slots: Vec<(u64, Rect)>,
    pad_drag: Option<PadDrag>,
    dropdown: Option<(DropdownKind, Rect)>,
    show_url_modal: bool,
    url_input: String,
    show_install_modal: bool,
    show_settings_modal: bool,
    edit_clip_id: Option<u64>,
    edit_backup: Option<ClipEntry>,
    ffmpeg_input: String,
    ytdlp_input: String,
    tool_ffmpeg: Option<PathBuf>,
    tool_ytdlp: Option<PathBuf>,
    installing_tools: bool,
    capture_target: Option<HotkeyCaptureTarget>,
    capture_preview: String,
    hovering_file: bool,
    jobs: Vec<ActiveJob>,
    next_job_id: u64,
    toasts: Vec<Toast>,
    available_update: Option<ReleaseInfo>,
    checking_update: bool,
    conflict_keys: HashSet<String>,
    last_audio_error: Option<String>,
    start_hidden: bool,
    initial_trim_done: bool,
    was_animating: bool,
    next_anim_redraw: Option<Instant>,
    quit_requested: bool,
}

impl HarmonyxApp {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        proxy: EventLoopProxy<AppUserEvent>,
        config: Config,
        engine: AudioEngine,
        hotkeys: HotkeyService,
        clip_lookup: Arc<RwLock<HashMap<u64, ClipPlaySpec>>>,
        record_rx: Receiver<RecordEvent>,
        tray_icon: Option<tray_icon::TrayIcon>,
        start_hidden: bool,
        startup_warns: Vec<String>,
    ) -> Self {
        let theme_id = ThemeId::from_id(&config.settings.theme);
        let tokens = tokens_for(theme_id);
        let (bg_tx, bg_rx) = mpsc::channel();
        let (media_tx, media_rx) = mpsc::channel::<MediaTask>();
        let media_bg_tx = bg_tx.clone();
        let media_proxy = proxy.clone();
        let _ = std::thread::Builder::new()
            .name("harmonyx-media".into())
            .spawn(move || {
                while let Ok(task) = media_rx.recv() {
                    match task {
                        MediaTask::Backfill {
                            clip_id,
                            name,
                            path,
                            converted_path,
                        } => {
                            let target = converted_path.as_deref().unwrap_or(&path);
                            if let Ok(probe) = probe_audio_info(target) {
                                let _ = media_bg_tx.send(BackgroundEvent::ClipReady {
                                    target_clip_id: Some(clip_id),
                                    name,
                                    path,
                                    converted_path,
                                    duration_ms: probe.duration.as_millis() as u64,
                                    waveform: probe.waveform,
                                });
                                let _ = media_proxy.send_event(AppUserEvent::Wake);
                            }
                        }
                        MediaTask::Import {
                            job_id,
                            name,
                            path,
                            native,
                            ffmpeg_path,
                            cache_dir,
                        } => {
                            let res: Result<(Option<PathBuf>, u64, Vec<u8>), String> = (|| {
                                let converted = if native {
                                    None
                                } else {
                                    Some(convert_to_flac(&path, &cache_dir, ffmpeg_path.as_deref())?)
                                };
                                let probe = probe_audio_info(converted.as_deref().unwrap_or(&path))?;
                                Ok((converted, probe.duration.as_millis() as u64, probe.waveform))
                            })();
                            match res {
                                Ok((converted_path, duration_ms, waveform)) => {
                                    let _ = media_bg_tx.send(BackgroundEvent::ClipReady {
                                        target_clip_id: None,
                                        name,
                                        path,
                                        converted_path,
                                        duration_ms,
                                        waveform,
                                    });
                                }
                                Err(err) => {
                                    let _ = media_bg_tx.send(BackgroundEvent::Toast {
                                        message: err,
                                        is_error: true,
                                    });
                                }
                            }
                            let _ = media_bg_tx.send(BackgroundEvent::JobFinished(job_id));
                            let _ = media_proxy.send_event(AppUserEvent::Wake);
                        }
                    }
                }
            });
        let ffmpeg_input = config.settings.ffmpeg_path.clone().unwrap_or_default();
        let ytdlp_input = config.settings.ytdlp_path.clone().unwrap_or_default();
        let devices = list_output_devices();

        let mut app = Self {
            window: None,
            context: None,
            surface: None,
            fonts: FontEngine::new(),
            proxy,
            config,
            theme_id,
            tokens,
            engine,
            hotkeys,
            clip_lookup,
            record_rx,
            bg_tx,
            bg_rx,
            media_tx,
            _tray_icon: tray_icon,
            devices,
            search_query: String::new(),
            category_filter: CategoryFilter::All,
            adding_category: false,
            new_category_input: String::new(),
            scroll_y: 0.0,
            max_scroll_y: 0.0,
            mouse_x: -1.0,
            mouse_y: -1.0,
            modifiers: ModifiersState::empty(),
            focused_field: TextField::None,
            active_drag: None,
            seek_drafts: HashMap::new(),
            hits: Vec::with_capacity(64),
            slider_zones: Vec::with_capacity(16),
            pad_slots: Vec::with_capacity(16),
            pad_drag: None,
            dropdown: None,
            show_url_modal: false,
            url_input: String::new(),
            show_install_modal: false,
            show_settings_modal: false,
            edit_clip_id: None,
            edit_backup: None,
            ffmpeg_input,
            ytdlp_input,
            tool_ffmpeg: None,
            tool_ytdlp: None,
            installing_tools: false,
            capture_target: None,
            capture_preview: String::new(),
            hovering_file: false,
            jobs: Vec::new(),
            next_job_id: 1,
            toasts: Vec::new(),
            available_update: None,
            checking_update: false,
            conflict_keys: HashSet::new(),
            last_audio_error: None,
            start_hidden,
            initial_trim_done: false,
            was_animating: false,
            next_anim_redraw: None,
            quit_requested: false,
        };

        for w in startup_warns {
            app.push_toast(w, true);
        }
        app.recheck_tools();
        app.sync_bridge_clips();
        app.sync_hotkeys();
        app.backfill_metadata();
        if app.config.settings.check_updates_on_startup {
            app.start_update_check(false);
        }
        app
    }

    fn request_redraw(&self) {
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    fn create_window(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            if let Some(w) = &self.window {
                w.set_visible(true);
                w.set_minimized(false);
                w.focus_window();
                w.request_redraw();
            }
            return;
        }
        let mut attrs = Window::default_attributes()
            .with_title("Harmonyx")
            .with_inner_size(LogicalSize::new(1120.0_f64, 680.0_f64))
            .with_min_inner_size(LogicalSize::new(860.0_f64, 540.0_f64));
        if let Some(icon) = load_window_icon() {
            attrs = attrs.with_window_icon(Some(icon));
        }
        if let Ok(win) = event_loop.create_window(attrs) {
            let arc = Arc::new(win);
            if let Ok(ctx) = softbuffer::Context::new(Arc::clone(&arc)) {
                if let Ok(surf) = softbuffer::Surface::new(&ctx, Arc::clone(&arc)) {
                    self.context = Some(ctx);
                    self.surface = Some(surf);
                    self.window = Some(arc);
                    self.initial_trim_done = false;
                    self.request_redraw();
                }
            }
        }
    }

    /// Destroys the OS window + framebuffer and trims memory so tray idle RAM stays tiny.
    fn has_modal_open(&self) -> bool {
        self.edit_clip_id.is_some()
            || self.show_url_modal
            || self.show_install_modal
            || self.show_settings_modal
            || self.capture_target.is_some()
    }

    fn set_cursor(&self, icon: winit::window::CursorIcon) {
        if let Some(w) = &self.window {
            w.set_cursor(icon);
        }
    }

    fn hide_to_tray(&mut self) {
        self.dropdown = None;
        self.active_drag = None;
        self.pad_drag = None;
        self.seek_drafts.clear();
        if self.capture_target.take().is_some() {
            self.capture_preview.clear();
            self.hotkeys.cancel_recording();
        }
        self.next_anim_redraw = None;
        self.set_cursor(winit::window::CursorIcon::Default);
        self.surface = None;
        self.context = None;
        self.window = None;
        self.fonts.clear_cache();
        startup::trim_working_set();
    }

    fn quit_app(&mut self, event_loop: &ActiveEventLoop) {
        self._tray_icon = None;
        self.surface = None;
        self.context = None;
        self.window = None;
        self.hotkeys.shutdown();
        self.engine.shutdown();
        event_loop.exit();
    }

    fn push_toast(&mut self, message: String, is_error: bool) {
        let secs = if is_error { 7 } else { 4 };
        self.toasts.push(Toast {
            message,
            is_error,
            expires_at: Instant::now() + Duration::from_secs(secs),
        });
        if self.toasts.len() > 3 {
            self.toasts.remove(0);
        }
        self.request_redraw();
    }

    fn save_config(&mut self) {
        if let Err(err) = self.config.save() {
            self.push_toast(format!("Save failed: {err}"), true);
        }
    }

    fn sync_bridge_clips(&self) {
        if let Ok(mut map) = self.clip_lookup.write() {
            map.clear();
            for clip in &self.config.clips {
                map.insert(clip.id, spec_for_clip(clip));
            }
        }
    }

    fn sync_hotkeys(&mut self) {
        let conflicts = find_conflicts(&self.config);
        self.conflict_keys = conflicts.into_iter().map(|(k, _)| k).collect();
        let warns = self.hotkeys.sync_from_config(&self.config);
        for w in warns {
            self.push_toast(w, true);
        }
    }

    fn recheck_tools(&mut self) {
        self.tool_ffmpeg = find_binary(self.config.settings.ffmpeg_path.as_deref(), &["ffmpeg"]);
        self.tool_ytdlp = find_binary(
            self.config.settings.ytdlp_path.as_deref(),
            &["yt-dlp", "youtube-dl"],
        );
    }

    fn missing_tools(&self) -> Vec<ExternalTool> {
        let mut out = Vec::new();
        if self.tool_ffmpeg.is_none() {
            out.push(ExternalTool::Ffmpeg);
        }
        if self.tool_ytdlp.is_none() {
            out.push(ExternalTool::Ytdlp);
        }
        out
    }

    fn start_job(&mut self, label: String) -> u64 {
        let id = self.next_job_id;
        self.next_job_id += 1;
        self.jobs.push(ActiveJob { id, label });
        id
    }

    fn start_update_check(&mut self, manual: bool) {
        if self.checking_update {
            return;
        }
        self.checking_update = true;
        let tx = self.bg_tx.clone();
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let result = check_latest_release(GITHUB_REPO, CURRENT_VERSION);
            let _ = tx.send(BackgroundEvent::UpdateResult { result, manual });
            let _ = proxy.send_event(AppUserEvent::Wake);
        });
    }

    fn start_tools_install(&mut self, tools: Vec<ExternalTool>) {
        if tools.is_empty() || self.installing_tools {
            return;
        }
        self.installing_tools = true;
        let names: Vec<&str> = tools.iter().map(|t| t.display_name()).collect();
        let job_id = self.start_job(format!("Installing {} via winget...", names.join(" & ")));
        let tx = self.bg_tx.clone();
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let (message, is_error) = match install_external_tools(&tools) {
                Ok(m) => (m, false),
                Err(e) => (e, true),
            };
            let _ = tx.send(BackgroundEvent::ToolInstalled { message, is_error });
            let _ = tx.send(BackgroundEvent::JobFinished(job_id));
            let _ = proxy.send_event(AppUserEvent::Wake);
        });
    }

    fn cleanup_unreferenced_cache(&self, candidates: Vec<PathBuf>) {
        let cdir = cache_dir();
        for conv in candidates {
            let still_used = self
                .config
                .clips
                .iter()
                .any(|c| c.converted_path.as_deref() == Some(conv.as_path()));
            if !still_used {
                cleanup_cached_file(&cdir, &conv);
            }
        }
    }

    fn backfill_metadata(&mut self) {
        let missing: Vec<(u64, String, PathBuf, Option<PathBuf>)> = self
            .config
            .clips
            .iter()
            .filter(|c| c.duration_ms == 0 || c.waveform.is_empty())
            .map(|c| (c.id, c.name.clone(), c.path.clone(), c.converted_path.clone()))
            .collect();
        for (clip_id, name, path, converted_path) in missing {
            let _ = self.media_tx.send(MediaTask::Backfill {
                clip_id,
                name,
                path,
                converted_path,
            });
        }
    }

    fn open_file_picker(&self) {
        let tx = self.bg_tx.clone();
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            if let Some(files) = rfd::FileDialog::new()
                .set_title("Add audio or media files")
                .add_filter(
                    "Audio & Video",
                    &[
                        "wav", "mp3", "flac", "ogg", "m4a", "opus", "webm", "mp4", "mkv", "aac",
                        "wma", "mov", "avi",
                    ],
                )
                .pick_files()
            {
                if !files.is_empty() {
                    let _ = tx.send(BackgroundEvent::FilesPicked(files));
                    let _ = proxy.send_event(AppUserEvent::Wake);
                }
            }
        });
    }

    fn import_paths(&mut self, paths: Vec<PathBuf>) {
        let ff_opt = self.config.settings.ffmpeg_path.clone();
        let cdir = cache_dir();
        for path in paths {
            if !path.is_file() {
                continue;
            }
            let name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Sound")
                .to_string();
            let native = is_native_format(&path);
            let job_id = self.start_job(if native {
                format!("Loading \"{name}\"...")
            } else {
                format!("Converting \"{name}\" with ffmpeg...")
            });
            let _ = self.media_tx.send(MediaTask::Import {
                job_id,
                name,
                path,
                native,
                ffmpeg_path: ff_opt.clone(),
                cache_dir: cdir.clone(),
            });
        }
    }

    fn start_url_download(&mut self, url: String) {
        let trimmed = url.trim().to_string();
        if trimmed.is_empty() {
            self.push_toast("Enter a URL to download.".into(), true);
            return;
        }
        let job_id = self.start_job("Downloading audio from URL...".into());
        let tx = self.bg_tx.clone();
        let proxy = self.proxy.clone();
        let dl_dir = downloads_dir();
        let yt = self.config.settings.ytdlp_path.clone();
        let ff = self.config.settings.ffmpeg_path.clone();
        std::thread::spawn(move || {
            let res = (|| {
                let (name, file_path) =
                    download_from_url(&trimmed, &dl_dir, yt.as_deref(), ff.as_deref())?;
                let probe = probe_audio_info(&file_path)?;
                Ok::<_, String>((
                    name,
                    file_path,
                    probe.duration.as_millis() as u64,
                    probe.waveform,
                ))
            })();
            match res {
                Ok((name, path, duration_ms, waveform)) => {
                    let _ = tx.send(BackgroundEvent::Toast {
                        message: format!("Downloaded \"{name}\""),
                        is_error: false,
                    });
                    let _ = tx.send(BackgroundEvent::ClipReady {
                        target_clip_id: None,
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
            let _ = proxy.send_event(AppUserEvent::Wake);
        });
        self.show_url_modal = false;
        self.url_input.clear();
        self.focused_field = TextField::None;
    }

    fn process_events(&mut self) -> bool {
        let mut dirty = false;
        let mut config_dirty = false;
        let mut picked = Vec::new();
        let active_cat = match &self.category_filter {
            CategoryFilter::Named(c) => c.clone(),
            _ => String::new(),
        };

        while let Ok(evt) = self.bg_rx.try_recv() {
            dirty = true;
            match evt {
                BackgroundEvent::FilesPicked(p) => picked.extend(p),
                BackgroundEvent::ProfileExportPath(p) => {
                    let name = p.file_stem().and_then(|s| s.to_str()).unwrap_or("Profile");
                    match self.config.export_profile(&p, name) {
                        Ok(()) => self.push_toast("Profile exported.".into(), false),
                        Err(e) => self.push_toast(format!("Export failed: {e}"), true),
                    }
                }
                BackgroundEvent::ProfileImportPath { path, replace } => {
                    let old_cached: Vec<PathBuf> = if replace {
                        self.config
                            .clips
                            .iter()
                            .filter_map(|c| c.converted_path.clone())
                            .collect()
                    } else {
                        Vec::new()
                    };
                    if replace {
                        self.engine.stop_all();
                        self.edit_clip_id = None;
                        self.edit_backup = None;
                    }
                    match self.config.import_profile(&path, replace) {
                        Ok(r) => {
                            if replace {
                                self.cleanup_unreferenced_cache(old_cached);
                            }
                            self.sync_bridge_clips();
                            self.sync_hotkeys();
                            self.save_config();
                            self.backfill_metadata();
                            let msg = if r.missing_files > 0 {
                                format!("Imported {} ({} missing).", r.imported_clips, r.missing_files)
                            } else {
                                format!("Imported {} clip(s).", r.imported_clips)
                            };
                            self.push_toast(msg, r.missing_files > 0);
                        }
                        Err(e) => self.push_toast(e, true),
                    }
                }
                BackgroundEvent::ToolPathPicked { tool, path } => {
                    let s = path.display().to_string();
                    match tool {
                        ExternalTool::Ffmpeg => {
                            self.ffmpeg_input = s.clone();
                            self.config.settings.ffmpeg_path = Some(s);
                        }
                        ExternalTool::Ytdlp => {
                            self.ytdlp_input = s.clone();
                            self.config.settings.ytdlp_path = Some(s);
                        }
                    }
                    self.recheck_tools();
                    self.save_config();
                }
                BackgroundEvent::ClipReady {
                    target_clip_id,
                    name,
                    path,
                    converted_path,
                    duration_ms,
                    waveform,
                } => {
                    let existing = if let Some(cid) = target_clip_id {
                        self.config.clips.iter_mut().find(|c| c.id == cid)
                    } else {
                        self.config.clips.iter_mut().find(|c| c.path == path)
                    };
                    if let Some(ex) = existing {
                        if ex.duration_ms == 0 && duration_ms > 0 {
                            ex.duration_ms = duration_ms;
                            config_dirty = true;
                        }
                        if ex.converted_path.is_none() && converted_path.is_some() {
                            ex.converted_path = converted_path;
                            config_dirty = true;
                        }
                        if ex.waveform.is_empty() && !waveform.is_empty() {
                            ex.waveform = waveform;
                            config_dirty = true;
                        }
                    } else if target_clip_id.is_none() {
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
                                self.push_toast(format!("Up to date ({latest_tag})."), false);
                            }
                        }
                        Err(err) => {
                            if manual {
                                self.push_toast(err, true);
                            }
                        }
                    }
                    if self.window.is_none() {
                        startup::trim_working_set();
                    }
                }
                BackgroundEvent::JobFinished(id) => {
                    self.jobs.retain(|j| j.id != id);
                }
                BackgroundEvent::Toast { message, is_error } => self.push_toast(message, is_error),
            }
        }

        if !picked.is_empty() {
            self.import_paths(picked);
        }
        if config_dirty {
            self.sync_bridge_clips();
            self.save_config();
        }

        while let Ok(ev) = self.record_rx.try_recv() {
            dirty = true;
            match ev {
                RecordEvent::Preview(s) => self.capture_preview = s,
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

        let now = Instant::now();
        let before = self.toasts.len();
        self.toasts.retain(|t| t.expires_at > now);
        if self.toasts.len() != before {
            dirty = true;
        }
        dirty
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
                if self.config.hotkeys.pause_resume_keys.iter().any(|s| s.eq_ignore_ascii_case(&canon)) {
                    false
                } else {
                    self.config.hotkeys.pause_resume_keys.push(canon.clone());
                    true
                }
            }
            HotkeyCaptureTarget::StopAll => {
                if self.config.hotkeys.stop_all_keys.iter().any(|s| s.eq_ignore_ascii_case(&canon)) {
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
                self.push_toast(format!("{canon} is also bound to another action."), true);
            }
        }
    }

    fn execute_action(&mut self, action: HitAction) {
        match action {
            HitAction::NavAll => {
                self.category_filter = CategoryFilter::All;
                self.scroll_y = 0.0;
            }
            HitAction::NavFavorites => {
                self.category_filter = CategoryFilter::Favorites;
                self.scroll_y = 0.0;
            }
            HitAction::NavCategory(cat) => {
                self.category_filter = CategoryFilter::Named(cat);
                self.scroll_y = 0.0;
            }
            HitAction::DeleteCategory(cat) => {
                self.config.remove_category(&cat);
                if matches!(&self.category_filter, CategoryFilter::Named(n) if n.eq_ignore_ascii_case(&cat)) {
                    self.category_filter = CategoryFilter::All;
                }
                self.save_config();
            }
            HitAction::StartNewCategory => {
                self.adding_category = true;
                self.new_category_input.clear();
                self.focused_field = TextField::NewCategory;
            }
            HitAction::AddAudio => self.open_file_picker(),
            HitAction::OpenUrlModal => {
                self.recheck_tools();
                self.show_url_modal = true;
                self.focused_field = TextField::UrlInput;
            }
            HitAction::OpenInstallModal => {
                self.recheck_tools();
                self.show_install_modal = true;
            }
            HitAction::OpenSettingsModal => {
                self.recheck_tools();
                self.show_settings_modal = true;
            }
            HitAction::FocusSearch => self.focused_field = TextField::Search,
            HitAction::ClearSearch => {
                self.search_query.clear();
                self.focused_field = TextField::Search;
            }
            HitAction::SetExclusive(v) => {
                self.config.settings.exclusive_play = v;
                self.engine.set_exclusive_play(v);
                self.save_config();
            }
            HitAction::ToggleDropdown(kind, anchor) => {
                if self.dropdown.as_ref().is_some_and(|(k, _)| *k == kind) {
                    self.dropdown = None;
                } else {
                    if matches!(kind, DropdownKind::PrimaryDevice | DropdownKind::SecondaryDevice) {
                        self.devices = list_output_devices();
                    }
                    self.dropdown = Some((kind, anchor));
                }
            }
            HitAction::SelectPrimaryDevice(dev) => {
                self.config.primary_device = dev;
                self.engine.set_devices(
                    self.config.primary_device.clone(),
                    self.config.secondary_device.clone(),
                );
                self.dropdown = None;
                self.save_config();
            }
            HitAction::SelectSecondaryDevice(dev) => {
                self.config.secondary_device = dev;
                self.engine.set_devices(
                    self.config.primary_device.clone(),
                    self.config.secondary_device.clone(),
                );
                self.dropdown = None;
                self.save_config();
            }
            HitAction::SelectTheme(tid) => {
                self.theme_id = tid;
                self.tokens = tokens_for(tid);
                self.config.settings.theme = tid.id().to_string();
                self.dropdown = None;
                self.save_config();
            }
            HitAction::SelectClipCategory(id, cat) => {
                if let Some(c) = self.config.clips.iter_mut().find(|c| c.id == id) {
                    c.category = cat;
                }
                self.dropdown = None;
            }
            HitAction::ToggleMute(primary) => {
                if primary {
                    self.config.muted.0 = !self.config.muted.0;
                } else {
                    self.config.muted.1 = !self.config.muted.1;
                }
                self.engine.set_volumes(
                    self.config.volume.0,
                    self.config.volume.1,
                    self.config.muted.0,
                    self.config.muted.1,
                );
                self.save_config();
            }
            HitAction::RefreshDevices => {
                self.devices = list_output_devices();
                self.push_toast("Refreshed audio devices.".into(), false);
            }
            HitAction::PauseAll => self.engine.toggle_pause_all(),
            HitAction::StopAll => self.engine.stop_all(),
            HitAction::PlayToggle(id) => {
                if let Some(c) = self.config.clips.iter().find(|c| c.id == id) {
                    self.engine.toggle_play_pause(id, spec_for_clip(c));
                }
            }
            HitAction::RestartClip(id) => {
                if let Some(c) = self.config.clips.iter().find(|c| c.id == id) {
                    self.engine.restart(id, spec_for_clip(c));
                }
            }
            HitAction::StopClip(id) => self.engine.stop_clip(id),
            HitAction::ToggleLoop(id) => {
                if let Some(c) = self.config.clips.iter_mut().find(|c| c.id == id) {
                    c.looped = !c.looped;
                    let looped = c.looped;
                    self.engine.set_clip_looped(id, looped);
                    self.sync_bridge_clips();
                    self.save_config();
                }
            }
            HitAction::ToggleFavorite(id) => {
                if let Some(c) = self.config.clips.iter_mut().find(|c| c.id == id) {
                    c.favorite = !c.favorite;
                }
                self.save_config();
            }
            HitAction::OpenEditModal(id) => {
                self.edit_backup = self.config.clips.iter().find(|c| c.id == id).cloned();
                self.edit_clip_id = Some(id);
                self.dropdown = None;
            }
            HitAction::AddClipHotkey(id) => {
                self.capture_target = Some(HotkeyCaptureTarget::Clip(id));
                self.capture_preview.clear();
                self.hotkeys.start_recording();
            }
            HitAction::RemoveClipHotkey(id, idx) => {
                if let Some(c) = self.config.clips.iter_mut().find(|c| c.id == id) {
                    c.remove_hotkey(idx);
                }
                self.save_config();
                self.sync_hotkeys();
            }
            HitAction::AddGlobalHotkey(is_pause) => {
                self.capture_target = Some(if is_pause {
                    HotkeyCaptureTarget::PauseResumeAll
                } else {
                    HotkeyCaptureTarget::StopAll
                });
                self.capture_preview.clear();
                self.hotkeys.start_recording();
            }
            HitAction::RemoveGlobalHotkey(is_pause, idx) => {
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
            HitAction::OpenUpdateUrl(url) => {
                if let Err(e) = open_release_url(&url) {
                    self.push_toast(e, true);
                }
            }
            HitAction::DismissUpdate => self.available_update = None,
            HitAction::DismissToast(idx) => {
                if idx < self.toasts.len() {
                    self.toasts.remove(idx);
                }
            }
            HitAction::CloseModal => {
                if self.show_settings_modal {
                    self.sync_tool_inputs_to_config();
                }
                if let Some(orig) = self.edit_backup.take() {
                    if let Some(c) = self.config.clips.iter_mut().find(|cl| cl.id == orig.id) {
                        *c = orig.clone();
                    }
                    self.engine.set_clip_volume(orig.id, orig.volume);
                    self.engine.set_clip_trim(
                        orig.id,
                        Duration::from_millis(orig.trim_start_ms),
                        orig.trim_end_ms.map(Duration::from_millis),
                    );
                    self.sync_bridge_clips();
                }
                self.show_url_modal = false;
                self.show_install_modal = false;
                self.show_settings_modal = false;
                self.edit_clip_id = None;
                self.dropdown = None;
                self.focused_field = TextField::None;
            }
            HitAction::ApplyEditModal => {
                self.edit_backup = None;
                self.edit_clip_id = None;
                self.dropdown = None;
                self.focused_field = TextField::None;
                self.sync_bridge_clips();
                self.save_config();
                self.push_toast("Sound changes applied.".into(), false);
            }
            HitAction::CancelCapture => {
                self.capture_target = None;
                self.capture_preview.clear();
                self.hotkeys.cancel_recording();
            }
            HitAction::SubmitUrl => {
                let u = self.url_input.clone();
                self.start_url_download(u);
            }
            HitAction::InstallTools(tools) => {
                self.show_install_modal = false;
                self.start_tools_install(tools);
            }
            HitAction::RecheckTools => {
                self.sync_tool_inputs_to_config();
                self.recheck_tools();
            }
            HitAction::ToggleStartWithWindows => {
                self.config.settings.start_with_windows = !self.config.settings.start_with_windows;
                if let Err(e) = startup::set_startup_enabled(
                    self.config.settings.start_with_windows,
                    self.config.settings.start_minimized,
                ) {
                    self.push_toast(e, true);
                }
                self.save_config();
            }
            HitAction::ToggleStartMinimized => {
                self.config.settings.start_minimized = !self.config.settings.start_minimized;
                if self.config.settings.start_with_windows {
                    let _ = startup::set_startup_enabled(true, self.config.settings.start_minimized);
                }
                self.save_config();
            }
            HitAction::ToggleCloseToTray => {
                self.config.settings.close_to_tray = !self.config.settings.close_to_tray;
                self.save_config();
            }
            HitAction::ToggleCheckUpdates => {
                self.config.settings.check_updates_on_startup =
                    !self.config.settings.check_updates_on_startup;
                self.save_config();
            }
            HitAction::CheckUpdatesNow => self.start_update_check(true),
            HitAction::ExportProfile => {
                let tx = self.bg_tx.clone();
                let proxy = self.proxy.clone();
                std::thread::spawn(move || {
                    if let Some(p) = rfd::FileDialog::new()
                        .set_title("Export Harmonyx Profile")
                        .add_filter("Harmonyx Profile", &["ron"])
                        .set_file_name("harmonyx-profile.ron")
                        .save_file()
                    {
                        let _ = tx.send(BackgroundEvent::ProfileExportPath(p));
                        let _ = proxy.send_event(AppUserEvent::Wake);
                    }
                });
            }
            HitAction::ImportProfile(replace) => {
                let tx = self.bg_tx.clone();
                let proxy = self.proxy.clone();
                std::thread::spawn(move || {
                    if let Some(p) = rfd::FileDialog::new()
                        .set_title(if replace { "Import (Replace)" } else { "Import (Merge)" })
                        .add_filter("Harmonyx Profile", &["ron"])
                        .pick_file()
                    {
                        let _ = tx.send(BackgroundEvent::ProfileImportPath { path: p, replace });
                        let _ = proxy.send_event(AppUserEvent::Wake);
                    }
                });
            }
            HitAction::BrowseTool(tool) => {
                let tx = self.bg_tx.clone();
                let proxy = self.proxy.clone();
                std::thread::spawn(move || {
                    if let Some(p) = rfd::FileDialog::new().pick_file() {
                        let _ = tx.send(BackgroundEvent::ToolPathPicked { tool, path: p });
                        let _ = proxy.send_event(AppUserEvent::Wake);
                    }
                });
            }
            HitAction::ResetTrim(id) => {
                if let Some(c) = self.config.clips.iter_mut().find(|c| c.id == id) {
                    c.trim_start_ms = 0;
                    c.trim_end_ms = None;
                }
                self.engine.set_clip_trim(id, Duration::ZERO, None);
                self.sync_bridge_clips();
            }
            HitAction::PreviewTrim(id) => {
                let is_playing = self
                    .engine
                    .snapshot()
                    .clips
                    .get(&id)
                    .is_some_and(|s| s.status == ClipStatus::Playing);
                if is_playing {
                    self.engine.stop_clip(id);
                } else if let Some(c) = self.config.clips.iter().find(|c| c.id == id) {
                    self.engine.restart(id, spec_for_clip(c));
                }
            }
            HitAction::ResetClipVolume(id) => {
                if let Some(c) = self.config.clips.iter_mut().find(|c| c.id == id) {
                    c.volume = 1.0;
                }
                self.engine.set_clip_volume(id, 1.0);
                self.sync_bridge_clips();
            }
            HitAction::SetClipColor(id, color) => {
                if let Some(c) = self.config.clips.iter_mut().find(|c| c.id == id) {
                    c.color = color;
                }
            }
            HitAction::SetClipIcon(id, icon) => {
                if let Some(c) = self.config.clips.iter_mut().find(|c| c.id == id) {
                    c.icon = Some(icon);
                }
            }
            HitAction::DeleteClip(id) => {
                self.engine.stop_clip(id);
                self.edit_backup = None;
                self.edit_clip_id = None;
                if let Some(i) = self.config.clips.iter().position(|c| c.id == id) {
                    let removed = self.config.clips.remove(i);
                    if let Some(conv) = removed.converted_path {
                        self.cleanup_unreferenced_cache(vec![conv]);
                    }
                    self.sync_bridge_clips();
                    self.sync_hotkeys();
                    self.save_config();
                }
            }
            HitAction::FocusTextField(f) => {
                let leaving_tool = matches!(self.focused_field, TextField::FfmpegPath | TextField::YtdlpPath)
                    && self.focused_field != f;
                self.focused_field = f;
                if leaving_tool {
                    self.sync_tool_inputs_to_config();
                }
            }
            HitAction::QuitApp => {
                self.quit_requested = true;
            }
        }
        self.request_redraw();
    }

    fn apply_drag(&mut self, px: f32) {
        let Some((kind, rect)) = self.active_drag.clone() else { return; };
        let frac = ((px - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0);
        match kind {
            DragKind::MasterVol(is_primary) => {
                if is_primary {
                    self.config.volume.0 = frac;
                } else {
                    self.config.volume.1 = frac;
                }
                self.engine.set_volumes(
                    self.config.volume.0,
                    self.config.volume.1,
                    self.config.muted.0,
                    self.config.muted.1,
                );
            }
            DragKind::Seek(id, total) => {
                let (min_s, max_s) = self
                    .config
                    .clips
                    .iter()
                    .find(|c| c.id == id)
                    .map(|c| {
                        let (ts, te) = c.effective_trim_ms();
                        (ts as f64 / 1000.0, te as f64 / 1000.0)
                    })
                    .unwrap_or((0.0, total));
                let target = (frac as f64 * total).clamp(min_s, max_s.max(min_s));
                self.seek_drafts.insert(id, target);
            }
            DragKind::ClipVol(id) => {
                let vol = frac * 2.0;
                if let Some(c) = self.config.clips.iter_mut().find(|c| c.id == id) {
                    c.volume = vol;
                }
                self.engine.set_clip_volume(id, vol);
            }
            DragKind::TrimStart(id, total_ms) => {
                if let Some(c) = self.config.clips.iter_mut().find(|c| c.id == id) {
                    let end = c.trim_end_ms.unwrap_or(c.duration_ms);
                    let min_gap = 50u64.min(c.duration_ms);
                    let max_start = end.saturating_sub(min_gap);
                    c.trim_start_ms = ((frac as f64 * total_ms).round() as u64).min(max_start);
                    self.engine.set_clip_trim(
                        id,
                        Duration::from_millis(c.trim_start_ms),
                        c.trim_end_ms.map(Duration::from_millis),
                    );
                }
            }
            DragKind::TrimEnd(id, total_ms) => {
                if let Some(c) = self.config.clips.iter_mut().find(|c| c.id == id) {
                    let min_gap = 50u64.min(c.duration_ms);
                    let min_end = c.trim_start_ms.saturating_add(min_gap).min(c.duration_ms);
                    let v = ((frac as f64 * total_ms).round() as u64).clamp(min_end, c.duration_ms);
                    c.trim_end_ms = Some(v);
                    self.engine.set_clip_trim(
                        id,
                        Duration::from_millis(c.trim_start_ms),
                        Some(Duration::from_millis(v)),
                    );
                }
            }
            DragKind::TrimPick(_, _) => {}
        }
        self.request_redraw();
    }

    fn finish_drag(&mut self) {
        if let Some((kind, _)) = self.active_drag.take() {
            match kind {
                DragKind::Seek(id, _) => {
                    if let Some(secs) = self.seek_drafts.remove(&id) {
                        if let Some(c) = self.config.clips.iter().find(|c| c.id == id) {
                            self.engine
                                .seek(id, spec_for_clip(c), Duration::from_secs_f64(secs));
                        }
                    }
                }
                DragKind::MasterVol(_) => {
                    self.save_config();
                }
                DragKind::ClipVol(_) | DragKind::TrimStart(_, _) | DragKind::TrimEnd(_, _) | DragKind::TrimPick(_, _) => {
                    self.sync_bridge_clips();
                }
            }
            self.request_redraw();
        }
    }

    fn active_text_mut(&mut self) -> Option<&mut String> {
        match &self.focused_field {
            TextField::Search => Some(&mut self.search_query),
            TextField::NewCategory => Some(&mut self.new_category_input),
            TextField::UrlInput => Some(&mut self.url_input),
            TextField::FfmpegPath => Some(&mut self.ffmpeg_input),
            TextField::YtdlpPath => Some(&mut self.ytdlp_input),
            TextField::EditClipName(id) => self
                .config
                .clips
                .iter_mut()
                .find(|c| c.id == *id)
                .map(|c| &mut c.name),
            TextField::None => None,
        }
    }

    fn sync_tool_inputs_to_config(&mut self) {
        let ff = self.ffmpeg_input.trim();
        let new_ff = if ff.is_empty() { None } else { Some(ff.to_string()) };
        let yt = self.ytdlp_input.trim();
        let new_yt = if yt.is_empty() { None } else { Some(yt.to_string()) };
        if self.config.settings.ffmpeg_path != new_ff || self.config.settings.ytdlp_path != new_yt {
            self.config.settings.ffmpeg_path = new_ff;
            self.config.settings.ytdlp_path = new_yt;
            self.recheck_tools();
            self.save_config();
        }
    }

    fn render(&mut self) {
        let Some(window) = self.window.clone() else { return; };
        let size = window.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        let (Some(nw), Some(nh)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return;
        };

        let snapshot = self.engine.snapshot();
        if snapshot.last_error != self.last_audio_error {
            if let Some(err) = snapshot.last_error.clone() {
                self.push_toast(err, true);
            }
            self.last_audio_error = snapshot.last_error.clone();
        }

        let Some(mut surface) = self.surface.take() else { return; };
        if surface.resize(nw, nh).is_ok() {
            if let Ok(mut buffer) = surface.buffer_mut() {
                let w = size.width as f32;
                let h = size.height as f32;
                self.hits.clear();
                self.slider_zones.clear();
                self.pad_slots.clear();
                let t = self.tokens;
                let mut canvas = Canvas::new(&mut buffer, size.width as usize, size.height as usize);
                canvas.clear(t.bg_canvas);

                let sidebar_w = 222.0;
                let topbar_h = 62.0;
                let dock_h = 74.0;

                self.render_sidebar(&mut canvas, Rect::new(0.0, 0.0, sidebar_w, h), &t);
                self.render_topbar(
                    &mut canvas,
                    Rect::new(sidebar_w, 0.0, w - sidebar_w, topbar_h),
                    &t,
                );

                // Optional status banner row (update / job / toast)
                let mut content_y = topbar_h;
                content_y += self.render_banners(&mut canvas, sidebar_w + 18.0, content_y, w - sidebar_w - 36.0, &t);

                let grid_rect = Rect::new(sidebar_w, content_y, w - sidebar_w, (h - content_y - dock_h).max(80.0));
                self.render_pad_grid(&mut canvas, grid_rect, &snapshot, &t);

                self.render_audio_dock(
                    &mut canvas,
                    Rect::new(sidebar_w, h - dock_h, w - sidebar_w, dock_h),
                    &snapshot,
                    &t,
                );

                // Modals
                if self.edit_clip_id.is_some() {
                    self.render_edit_modal(&mut canvas, w, h, &snapshot, &t);
                } else if self.show_install_modal {
                    self.render_install_modal(&mut canvas, w, h, &t);
                } else if self.show_url_modal {
                    self.render_url_modal(&mut canvas, w, h, &t);
                } else if self.show_settings_modal {
                    self.render_settings_modal(&mut canvas, w, h, &t);
                }
                if self.capture_target.is_some() {
                    self.render_capture_modal(&mut canvas, w, h, &t);
                }
                if self.dropdown.is_some() {
                    self.render_dropdown(&mut canvas, w, h, &t);
                }
                if self.hovering_file {
                    self.render_drag_overlay(&mut canvas, w, h, &t);
                }

                let _ = buffer.present();
            }
        }
        self.surface = Some(surface);

        // Trim transient startup/render working-set pages whenever entering idle state.
        let animating = snapshot.any_playing || !self.jobs.is_empty();
        if !self.initial_trim_done || (self.was_animating && !animating) {
            self.initial_trim_done = true;
            startup::trim_working_set();
        }
        self.was_animating = animating;
    }

    fn render_sidebar(&mut self, c: &mut Canvas<'_>, area: Rect, t: &ThemeTokens) {
        c.fill_rect(area, t.bg_sidebar);
        c.fill_rect(Rect::new(area.right() - 1.0, area.y, 1.0, area.h), t.border_default);

        // Brand mark + Harmonyx wordmark + version badge
        let badge = Rect::new(area.x + 16.0, area.y + 16.0, 34.0, 34.0);
        c.fill_rounded_rect(badge, 9.0, t.accent);
        draw_icon(c, badge.shrink(7.0), Icon::BrandWave, Color::WHITE);
        let hx = self.fonts.draw_text_centered_y(c, badge.right() + 9.0, badge.cy(), "Harmony", 16.5, true, t.text_primary);
        self.fonts.draw_text_centered_y(c, badge.right() + 9.0 + hx, badge.cy(), "x", 16.5, true, t.accent);
        let ver_txt = format!("v{CURRENT_VERSION}");
        let vw = self.fonts.measure(&ver_txt, 10.0, false) + 12.0;
        let ver_rect = Rect::new(area.right() - vw - 12.0, badge.cy() - 9.0, vw, 18.0);
        c.fill_rounded_rect(ver_rect, 9.0, t.bg_control);
        self.fonts.draw_text_centered(c, ver_rect, &ver_txt, 10.0, false, t.text_secondary);

        let mut y = area.y + 72.0;
        self.fonts.draw_text_centered_y(c, area.x + 16.0, y + 6.0, "LIBRARY", 10.5, true, t.text_secondary);
        y += 22.0;

        let all_count = self.config.clips.len();
        let fav_count = self.config.clips.iter().filter(|cl| cl.favorite).count();

        let all_rect = Rect::new(area.x + 10.0, y, area.w - 20.0, 36.0);
        self.draw_nav_item(c, all_rect, Icon::AllSounds, t.accent, "All Sounds", all_count, self.category_filter == CategoryFilter::All, t);
        self.hits.push(HitZone { rect: all_rect, action: HitAction::NavAll });
        y += 40.0;

        let fav_rect = Rect::new(area.x + 10.0, y, area.w - 20.0, 36.0);
        self.draw_nav_item(c, fav_rect, Icon::Star(true), t.warning, "Favorites", fav_count, self.category_filter == CategoryFilter::Favorites, t);
        self.hits.push(HitZone { rect: fav_rect, action: HitAction::NavFavorites });
        y += 50.0;

        self.fonts.draw_text_centered_y(c, area.x + 16.0, y + 6.0, "CATEGORIES", 10.5, true, t.text_secondary);
        y += 22.0;

        let cats = self.config.all_categories();
        let cat_limit_y = area.bottom() - 210.0;
        for cat in &cats {
            if y + 32.0 > cat_limit_y {
                break;
            }
            let cnt = self.config.clips.iter().filter(|cl| cl.category.eq_ignore_ascii_case(cat)).count();
            let active = matches!(&self.category_filter, CategoryFilter::Named(n) if n.eq_ignore_ascii_case(cat));
            let r = Rect::new(area.x + 10.0, y, area.w - 20.0, 32.0);
            let hovered = r.contains(self.mouse_x, self.mouse_y);
            if active {
                c.fill_rounded_rect(r, 8.0, t.accent_soft);
                c.fill_rounded_rect(Rect::new(r.x, r.y + 7.0, 3.0, r.h - 14.0), 1.5, t.accent);
            } else if hovered {
                c.fill_rounded_rect(r, 8.0, t.bg_control_hover);
            }
            draw_icon(c, Rect::new(r.x + 10.0, r.cy() - 7.0, 14.0, 14.0), Icon::Folder, if active { t.accent } else { t.text_secondary });
            self.fonts.draw_text_ellipsis_centered_y(c, r.x + 31.0, r.cy(), r.w - 68.0, cat, 12.5, active, if active { t.accent } else { t.text_primary });
            let del_r = Rect::new(r.right() - 24.0, r.cy() - 9.0, 18.0, 18.0);
            if hovered {
                draw_icon(c, del_r.shrink(4.0), Icon::Close, t.text_secondary);
                self.hits.push(HitZone { rect: del_r, action: HitAction::DeleteCategory(cat.clone()) });
            } else {
                let cs = format!("{cnt}");
                let cw = self.fonts.measure(&cs, 11.0, false);
                self.fonts.draw_text_centered_y(c, r.right() - cw - 10.0, r.cy(), &cs, 11.0, false, t.text_secondary);
            }
            self.hits.push(HitZone { rect: Rect::new(r.x, r.y, r.w - if hovered { 26.0 } else { 0.0 }, r.h), action: HitAction::NavCategory(cat.clone()) });
            y += 34.0;
        }

        if self.adding_category {
            let inp = Rect::new(area.x + 12.0, y, area.w - 24.0, 30.0);
            self.draw_text_input(c, inp, &self.new_category_input.clone(), "Category name...", self.focused_field == TextField::NewCategory, t);
        } else {
            let nr = Rect::new(area.x + 10.0, y, area.w - 20.0, 30.0);
            let hov = nr.contains(self.mouse_x, self.mouse_y);
            if hov {
                c.fill_rounded_rect(nr, 8.0, t.bg_control_hover);
            }
            draw_icon(c, Rect::new(nr.x + 10.0, nr.cy() - 6.0, 12.0, 12.0), Icon::Plus, t.text_secondary);
            self.fonts.draw_text_centered_y(c, nr.x + 29.0, nr.cy(), "New Category", 12.5, false, if hov { t.text_primary } else { t.text_secondary });
            self.hits.push(HitZone { rect: nr, action: HitAction::StartNewCategory });
        }

        // Bottom divider + action buttons
        let bot_y = area.bottom() - 168.0;
        c.fill_rect(Rect::new(area.x + 14.0, bot_y, area.w - 28.0, 1.0), t.border_default);

        let missing = self.missing_tools().len();
        let actions: &[(Icon, String, HitAction, Option<Color>)] = &[
            (Icon::Plus, "Add Audio".into(), HitAction::AddAudio, Some(t.accent)),
            (Icon::Link, "Import URL".into(), HitAction::OpenUrlModal, None),
            (
                Icon::Puzzle,
                if missing > 0 { format!("Install Tools ({missing})") } else { "Install Tools".into() },
                HitAction::OpenInstallModal,
                if missing > 0 { Some(t.warning) } else { None },
            ),
            (Icon::Settings, "Settings".into(), HitAction::OpenSettingsModal, None),
        ];

        for (idx, (icon, label, act, tint)) in actions.iter().enumerate() {
            let r = Rect::new(area.x + 10.0, bot_y + 10.0 + idx as f32 * 37.0, area.w - 20.0, 33.0);
            let hov = r.contains(self.mouse_x, self.mouse_y);
            if hov {
                c.fill_rounded_rect(r, 8.0, t.bg_control_hover);
            }
            let ic = tint.unwrap_or(t.text_secondary);
            let tc = tint.unwrap_or(if hov { t.text_primary } else { t.text_secondary });
            draw_icon(c, Rect::new(r.x + 10.0, r.cy() - 7.5, 15.0, 15.0), *icon, ic);
            self.fonts.draw_text_centered_y(c, r.x + 33.0, r.cy(), label, 13.0, idx == 0 || (idx == 2 && missing > 0), tc);
            self.hits.push(HitZone { rect: r, action: act.clone() });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_nav_item(
        &mut self,
        c: &mut Canvas<'_>,
        r: Rect,
        icon: Icon,
        icon_color: Color,
        label: &str,
        count: usize,
        active: bool,
        t: &ThemeTokens,
    ) {
        let hovered = r.contains(self.mouse_x, self.mouse_y);
        if active {
            c.fill_rounded_rect(r, 9.0, t.accent_soft);
            c.fill_rounded_rect(Rect::new(r.x, r.y + 8.0, 3.0, r.h - 16.0), 1.5, t.accent);
        } else if hovered {
            c.fill_rounded_rect(r, 9.0, t.bg_control_hover);
        }
        draw_icon(c, Rect::new(r.x + 12.0, r.cy() - 7.5, 15.0, 15.0), icon, if active { icon_color } else { t.text_secondary });
        self.fonts.draw_text_centered_y(c, r.x + 35.0, r.cy(), label, 13.0, active, if active { t.text_primary } else { t.text_secondary });

        let cs = format!("{count}");
        let cw = (self.fonts.measure(&cs, 11.0, false) + 12.0).max(20.0);
        let pill = Rect::new(r.right() - cw - 8.0, r.cy() - 9.5, cw, 19.0);
        c.fill_rounded_rect(pill, 9.5, if active { t.accent.with_alpha(55) } else { t.bg_control });
        self.fonts.draw_text_centered(c, pill, &cs, 11.0, false, if active { t.text_primary } else { t.text_secondary });
    }

    fn render_topbar(&mut self, c: &mut Canvas<'_>, area: Rect, t: &ThemeTokens) {
        c.fill_rect(Rect::new(area.x, area.bottom() - 1.0, area.w, 1.0), t.border_default);

        // Right controls
        let mut rx = area.right() - 18.0;
        let qa_r = Rect::new(rx - 94.0, area.cy() - 17.0, 94.0, 34.0);
        let qa_hov = qa_r.contains(self.mouse_x, self.mouse_y);
        c.fill_rounded_rect(qa_r, 8.0, if qa_hov { t.bg_control_hover } else { t.bg_control });
        c.stroke_rounded_rect(qa_r, 8.0, 1.0, t.border_default);
        self.fonts.draw_text_centered(c, qa_r, "Quick Add", 12.5, true, t.text_primary);
        self.hits.push(HitZone { rect: qa_r, action: HitAction::AddAudio });
        rx = qa_r.x - 10.0;

        // Theme button
        let theme_r = Rect::new(rx - 34.0, area.cy() - 17.0, 34.0, 34.0);
        let th_hov = theme_r.contains(self.mouse_x, self.mouse_y);
        let th_bg = if th_hov { t.bg_control_hover } else { t.bg_control };
        c.fill_rounded_rect(theme_r, 8.0, th_bg);
        c.stroke_rounded_rect(theme_r, 8.0, 1.0, t.border_default);
        draw_icon(c, theme_r.shrink(9.0), Icon::Moon(th_bg), t.text_primary);
        self.hits.push(HitZone { rect: theme_r, action: HitAction::ToggleDropdown(DropdownKind::Theme, theme_r) });
        rx = theme_r.x - 10.0;

        // Segmented Overlap | Single control
        let seg_r = Rect::new(rx - 146.0, area.cy() - 17.0, 146.0, 34.0);
        c.fill_rounded_rect(seg_r, 9.0, t.bg_control);
        c.stroke_rounded_rect(seg_r, 9.0, 1.0, t.border_default);
        let excl = self.config.settings.exclusive_play;
        let ov_r = Rect::new(seg_r.x + 3.0, seg_r.y + 3.0, 70.0, 28.0);
        let sg_r = Rect::new(seg_r.x + 73.0, seg_r.y + 3.0, 70.0, 28.0);
        if !excl {
            c.fill_rounded_rect(ov_r, 6.5, t.accent);
        } else {
            c.fill_rounded_rect(sg_r, 6.5, t.accent);
        }
        self.fonts.draw_text_centered(c, ov_r, "Overlap", 12.0, true, if !excl { t.accent_fg } else { t.text_secondary });
        self.fonts.draw_text_centered(c, sg_r, "Single", 12.0, true, if excl { t.accent_fg } else { t.text_secondary });
        self.hits.push(HitZone { rect: ov_r, action: HitAction::SetExclusive(false) });
        self.hits.push(HitZone { rect: sg_r, action: HitAction::SetExclusive(true) });
        rx = seg_r.x - 16.0;

        // Search input bar
        let search_w = (rx - (area.x + 18.0)).clamp(160.0, 440.0);
        let s_r = Rect::new(area.x + 18.0, area.cy() - 18.0, search_w, 36.0);
        let s_foc = self.focused_field == TextField::Search;
        c.fill_rounded_rect(s_r, 9.0, t.bg_surface);
        c.stroke_rounded_rect(s_r, 9.0, if s_foc { 1.5 } else { 1.0 }, if s_foc { t.accent } else { t.border_default });
        draw_icon(c, Rect::new(s_r.x + 12.0, s_r.cy() - 7.0, 14.0, 14.0), Icon::Search, t.text_secondary);
        let q = self.search_query.clone();
        if q.is_empty() {
            self.fonts.draw_text_centered_y(c, s_r.x + 34.0, s_r.cy(), "Search sounds or hotkeys...", 12.5, false, t.text_secondary);
            let k_lbl = "Ctrl + K";
            let kw = self.fonts.measure(k_lbl, 10.0, false) + 14.0;
            let k_rect = Rect::new(s_r.right() - kw - 8.0, s_r.cy() - 10.0, kw, 20.0);
            c.fill_rounded_rect(k_rect, 5.0, t.bg_control);
            c.stroke_rounded_rect(k_rect, 5.0, 1.0, t.border_default);
            self.fonts.draw_text_centered(c, k_rect, k_lbl, 10.0, false, t.text_secondary);
        } else {
            self.fonts.draw_text_ellipsis_centered_y(c, s_r.x + 34.0, s_r.cy(), s_r.w - 64.0, &q, 12.5, false, t.text_primary);
            let clr = Rect::new(s_r.right() - 26.0, s_r.cy() - 10.0, 20.0, 20.0);
            draw_icon(c, clr.shrink(5.0), Icon::Close, t.text_secondary);
            self.hits.push(HitZone { rect: clr, action: HitAction::ClearSearch });
        }
        self.hits.push(HitZone { rect: s_r, action: HitAction::FocusSearch });
    }

    fn render_banners(&mut self, c: &mut Canvas<'_>, x: f32, mut y: f32, w: f32, t: &ThemeTokens) -> f32 {
        let start_y = y;
        if let Some(info) = self.available_update.clone() {
            y += 8.0;
            let r = Rect::new(x, y, w, 36.0);
            c.fill_rounded_rect(r, 8.0, t.accent_soft);
            c.stroke_rounded_rect(r, 8.0, 1.0, t.accent);
            self.fonts.draw_text_centered_y(c, r.x + 12.0, r.cy(), &format!("Update available: {} ({})", info.name, info.tag_name), 12.5, true, t.text_primary);
            let dis = Rect::new(r.right() - 68.0, r.cy() - 12.0, 60.0, 24.0);
            c.fill_rounded_rect(dis, 6.0, t.bg_control);
            self.fonts.draw_text_centered(c, dis, "Dismiss", 11.0, false, t.text_primary);
            self.hits.push(HitZone { rect: dis, action: HitAction::DismissUpdate });
            let open_r = Rect::new(dis.x - 104.0, r.cy() - 12.0, 96.0, 24.0);
            c.fill_rounded_rect(open_r, 6.0, t.accent);
            self.fonts.draw_text_centered(c, open_r, "Open Release", 11.0, true, t.accent_fg);
            self.hits.push(HitZone { rect: open_r, action: HitAction::OpenUpdateUrl(info.html_url) });
            y += 38.0;
        }
        for job in &self.jobs {
            y += 8.0;
            let r = Rect::new(x, y, w, 32.0);
            c.fill_rounded_rect(r, 8.0, t.accent_soft);
            c.stroke_rounded_rect(r, 8.0, 1.0, t.accent);
            self.fonts.draw_text_centered_y(c, r.x + 12.0, r.cy(), &job.label, 12.0, false, t.text_primary);
            y += 34.0;
        }
        for i in 0..self.toasts.len() {
            y += 8.0;
            let toast = &self.toasts[i];
            let (bg, bd, fg) = if toast.is_error {
                (t.danger_soft, t.danger, t.danger)
            } else {
                (t.positive_soft, t.positive, t.positive)
            };
            let r = Rect::new(x, y, w, 32.0);
            c.fill_rounded_rect(r, 8.0, bg);
            c.stroke_rounded_rect(r, 8.0, 1.0, bd);
            self.fonts.draw_text_ellipsis_centered_y(c, r.x + 12.0, r.cy(), r.w - 46.0, &toast.message, 12.0, false, fg);
            let cls = Rect::new(r.right() - 28.0, r.cy() - 10.0, 20.0, 20.0);
            draw_icon(c, cls.shrink(5.0), Icon::Close, fg);
            self.hits.push(HitZone { rect: cls, action: HitAction::DismissToast(i) });
            y += 34.0;
        }
        y - start_y
    }

    fn render_pad_grid(&mut self, c: &mut Canvas<'_>, area: Rect, snap: &PlaybackSnapshot, t: &ThemeTokens) {
        let query = self.search_query.trim().to_ascii_lowercase();
        let clips: Vec<ClipEntry> = self
            .config
            .clips
            .iter()
            .filter(|cl| match &self.category_filter {
                CategoryFilter::All => true,
                CategoryFilter::Favorites => cl.favorite,
                CategoryFilter::Named(cat) => cl.category.eq_ignore_ascii_case(cat),
            })
            .filter(|cl| {
                query.is_empty()
                    || cl.name.to_ascii_lowercase().contains(&query)
                    || cl.hotkeys.iter().any(|k| k.to_ascii_lowercase().contains(&query))
            })
            .cloned()
            .collect();

        if self.config.clips.is_empty() {
            let card = Rect::new(area.cx() - 220.0, area.cy() - 110.0, 440.0, 220.0);
            c.fill_rounded_rect(card, 16.0, t.bg_surface);
            c.stroke_rounded_rect(card, 16.0, 1.0, t.border_default);
            self.fonts.draw_text_centered(c, Rect::new(card.x, card.y + 24.0, card.w, 28.0), "Welcome to Harmonyx", 20.0, true, t.text_primary);
            self.fonts.draw_text_centered(c, Rect::new(card.x, card.y + 60.0, card.w, 22.0), "Drop audio files here, add from disk, or import from YouTube.", 12.5, false, t.text_secondary);

            let add_r = Rect::new(card.cx() - 134.0, card.y + 114.0, 128.0, 38.0);
            c.fill_rounded_rect(add_r, 9.0, t.accent);
            self.fonts.draw_text_centered(c, add_r, "+ Add Audio", 13.0, true, t.accent_fg);
            self.hits.push(HitZone { rect: add_r, action: HitAction::AddAudio });

            let url_r = Rect::new(card.cx() + 6.0, card.y + 114.0, 128.0, 38.0);
            c.fill_rounded_rect(url_r, 9.0, t.bg_control);
            c.stroke_rounded_rect(url_r, 9.0, 1.0, t.border_default);
            self.fonts.draw_text_centered(c, url_r, "Import URL", 13.0, false, t.text_primary);
            self.hits.push(HitZone { rect: url_r, action: HitAction::OpenUrlModal });

            self.fonts.draw_text_centered(c, Rect::new(card.x, card.bottom() - 40.0, card.w, 20.0), "Non-blocking multi-key hotkeys • Zero GPU RAM", 11.0, false, t.text_secondary);
            return;
        }

        if clips.is_empty() {
            self.fonts.draw_text_centered(c, area, "No sounds match your filter.", 14.0, false, t.text_secondary);
            return;
        }

        let pad_x = 18.0;
        let pad_y = 14.0;
        let gap = 14.0;
        let avail_w = (area.w - pad_x * 2.0).max(260.0);
        let cols = if avail_w >= 800.0 { 3 } else if avail_w >= 520.0 { 2 } else { 1 };
        let card_w = (avail_w - gap * (cols as f32 - 1.0)) / cols as f32;
        let card_h = 138.0;
        let rows = clips.len().div_ceil(cols);
        let total_h = pad_y * 2.0 + rows as f32 * card_h + (rows.saturating_sub(1)) as f32 * gap;
        self.max_scroll_y = (total_h - area.h).max(0.0);
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll_y);

        let prev_clip = c.clip;
        c.clip = prev_clip.intersect(area);

        let dragging_id = self.pad_drag.as_ref().filter(|d| d.active).map(|d| d.clip_id);
        let mut ghost_clip: Option<ClipEntry> = None;

        for (i, clip) in clips.iter().enumerate() {
            let col = i % cols;
            let row = i / cols;
            let x = area.x + pad_x + col as f32 * (card_w + gap);
            let y = area.y + pad_y + row as f32 * (card_h + gap) - self.scroll_y;
            let rect = Rect::new(x, y, card_w, card_h);
            if rect.bottom() < area.y || rect.y > area.bottom() {
                continue;
            }
            self.pad_slots.push((clip.id, rect));
            if dragging_id == Some(clip.id) {
                // Recessed placeholder slot while the card floats under the cursor.
                c.fill_rounded_rect(rect, 12.0, t.accent_soft);
                c.stroke_rounded_rect(rect, 12.0, 1.5, t.accent);
                ghost_clip = Some(clip.clone());
            } else {
                self.render_pad_card(c, rect, clip, snap.clips.get(&clip.id), t, true, false);
            }
        }

        if let (Some(drag), Some(clip)) = (self.pad_drag.clone(), ghost_clip) {
            let gx = self.mouse_x - drag.grab_dx;
            let gy = self.mouse_y - drag.grab_dy - 3.0;
            let ghost_rect = Rect::new(gx, gy, drag.card_w, drag.card_h);
            c.draw_soft_glow(ghost_rect, 12.0, t.accent.with_alpha(95), 10.0);
            self.render_pad_card(c, ghost_rect, &clip, snap.clips.get(&clip.id), t, false, true);
        }

        c.clip = prev_clip;

        // Subtle scrollbar
        if self.max_scroll_y > 0.0 {
            let track = Rect::new(area.right() - 7.0, area.y + 8.0, 4.0, area.h - 16.0);
            let thumb_h = (track.h * (area.h / total_h)).max(28.0);
            let thumb_y = track.y + (track.h - thumb_h) * (self.scroll_y / self.max_scroll_y);
            c.fill_rounded_rect(Rect::new(track.x, thumb_y, track.w, thumb_h), 2.0, t.border_strong);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_pad_card(
        &mut self,
        c: &mut Canvas<'_>,
        rect: Rect,
        clip: &ClipEntry,
        state: Option<&crate::audio::ClipPlaybackState>,
        t: &ThemeTokens,
        interactive: bool,
        is_ghost: bool,
    ) {
        let status = state.map(|s| s.status).unwrap_or(ClipStatus::Stopped);
        let playing = status == ClipStatus::Playing;
        let paused = status == ClipStatus::Paused;
        let accent = clip.color.map(|[r, g, b]| Color::rgb(r, g, b)).unwrap_or(t.accent);
        let hovered = interactive && rect.contains(self.mouse_x, self.mouse_y);

        if is_ghost {
            c.fill_rounded_rect(rect, 12.0, t.bg_elevated);
            c.stroke_rounded_rect(rect, 12.0, 1.8, t.accent);
        } else if playing {
            c.draw_soft_glow(rect, 12.0, t.positive.with_alpha(95), 9.0);
            c.fill_rounded_rect(rect, 12.0, t.bg_surface.lerp(t.positive_soft, 0.35));
            c.stroke_rounded_rect(rect, 12.0, 1.5, t.positive);
        } else {
            c.fill_rounded_rect(rect, 12.0, if hovered { t.bg_elevated } else { t.bg_surface });
            let bd = if paused {
                t.warning
            } else if hovered {
                t.border_strong
            } else {
                t.border_default
            };
            c.stroke_rounded_rect(rect, 12.0, 1.0, bd);
        }

        // Subtle 6-dot drag grip cue on hover (or while dragging)
        if (hovered && self.pad_drag.is_none()) || is_ghost {
            let dot_col = if is_ghost { t.accent } else { t.border_strong };
            let gx0 = rect.cx() - 8.0;
            let gy0 = rect.y + 5.5;
            for col in 0..3 {
                for row in 0..2 {
                    c.fill_circle(gx0 + col as f32 * 8.0, gy0 + row as f32 * 4.0, 1.25, dot_col);
                }
            }
        }

        // Row 1: Play/Pause circle + colored vector icon + Title + Favorite Star
        let play_r = Rect::new(rect.x + 14.0, rect.y + 13.0, 38.0, 38.0);
        if playing {
            c.fill_circle(play_r.cx(), play_r.cy(), 19.0, t.positive);
            draw_icon(c, play_r.shrink(11.0), Icon::Pause, Color::rgb(0x06, 0x1A, 0x14));
        } else {
            let ph = interactive && play_r.contains(self.mouse_x, self.mouse_y);
            c.fill_circle(play_r.cx(), play_r.cy(), 19.0, if ph { accent.with_alpha(50) } else { t.bg_control });
            c.stroke_circle(play_r.cx(), play_r.cy(), 18.5, 1.2, if ph { accent } else { t.border_strong });
            draw_icon(c, play_r.shrink(11.0), Icon::Play, if ph { accent } else { t.text_primary });
        }
        if interactive {
            self.hits.push(HitZone { rect: play_r, action: HitAction::PlayToggle(clip.id) });
        }

        let star_r = Rect::new(rect.right() - 36.0, rect.y + 20.0, 24.0, 24.0);
        draw_icon(c, star_r.shrink(4.0), Icon::Star(clip.favorite), if clip.favorite { t.warning } else { t.text_secondary });
        if interactive {
            self.hits.push(HitZone { rect: star_r, action: HitAction::ToggleFavorite(clip.id) });
        }

        let icon_r = Rect::new(play_r.right() + 10.0, play_r.cy() - 8.0, 16.0, 16.0);
        draw_icon(c, icon_r, clip_icon_from_id(clip.icon.as_deref().unwrap_or("wave")), if playing { t.positive } else { accent });

        let title_x = icon_r.right() + 8.0;
        let title_w = (star_r.x - title_x - 8.0).max(40.0);
        self.fonts.draw_text_ellipsis_centered_y(c, title_x, play_r.cy(), title_w, &clip.name, 14.0, true, t.text_primary);

        // Row 2: Waveform seek bar + timestamp
        let total_secs = (clip.duration_ms as f64 / 1000.0).max(0.01);
        let (ts_ms, te_ms) = clip.effective_trim_ms();
        let trim_s_secs = ts_ms as f64 / 1000.0;
        let trim_e_secs = (te_ms as f64 / 1000.0).max(trim_s_secs);
        let cur_secs = self
            .seek_drafts
            .get(&clip.id)
            .copied()
            .unwrap_or_else(|| {
                state
                    .map(|s| s.position.as_secs_f64())
                    .unwrap_or(trim_s_secs)
                    .clamp(trim_s_secs, total_secs)
            });
        let time_str = if playing || paused || self.seek_drafts.contains_key(&clip.id) {
            format!("{} / {}", format_duration(Duration::from_secs_f64(cur_secs)), format_duration(Duration::from_millis(clip.duration_ms)))
        } else {
            format_duration(Duration::from_millis(clip.duration_ms))
        };
        let tw = self.fonts.measure(&time_str, 11.0, false);
        let wf_r = Rect::new(rect.x + 14.0, rect.y + 62.0, (rect.w - 36.0 - tw).max(60.0), 28.0);
        let prog = (cur_secs / total_secs).clamp(0.0, 1.0) as f32;
        let tr_s = (trim_s_secs / total_secs).clamp(0.0, 1.0) as f32;
        let tr_e = (trim_e_secs / total_secs).clamp(tr_s as f64, 1.0) as f32;

        let bins = if clip.waveform.is_empty() { 40 } else { clip.waveform.len() };
        let step = wf_r.w / bins as f32;
        let bw = (step * 0.56).clamp(1.5, 3.2);
        let bar_active = if playing { t.positive } else { accent };
        for i in 0..bins {
            let f = (i as f32 + 0.5) / bins as f32;
            let amp = if clip.waveform.is_empty() { 0.24 } else { (clip.waveform[i] as f32 / 100.0).max(0.12) };
            let bh = (wf_r.h * amp).max(3.0);
            let bx = wf_r.x + (i as f32 + 0.5) * step - bw * 0.5;
            let col = if f < tr_s || f > tr_e {
                t.bar_trimmed
            } else if f <= prog && (playing || paused || self.seek_drafts.contains_key(&clip.id)) {
                bar_active
            } else {
                t.bar_idle
            };
            c.fill_rounded_rect(Rect::new(bx, wf_r.cy() - bh * 0.5, bw, bh), 1.0, col);
        }
        if tr_s > 0.01 {
            c.fill_rect(Rect::new(wf_r.x + wf_r.w * tr_s, wf_r.y + 2.0, 2.0, wf_r.h - 4.0), t.positive);
        }
        if tr_e < 0.99 {
            c.fill_rect(Rect::new(wf_r.x + wf_r.w * tr_e, wf_r.y + 2.0, 2.0, wf_r.h - 4.0), t.warning);
        }
        if playing || paused || (interactive && wf_r.contains(self.mouse_x, self.mouse_y)) {
            let px = wf_r.x + wf_r.w * prog;
            c.fill_rect(Rect::new(px - 0.75, wf_r.y + 1.0, 1.5, wf_r.h - 2.0), t.text_primary);
        }
        self.fonts.draw_text_centered_y(c, rect.right() - 14.0 - tw, wf_r.cy(), &time_str, 11.0, false, if playing { t.text_primary } else { t.text_secondary });

        if interactive {
            self.slider_zones.push((DragKind::Seek(clip.id, total_secs), wf_r, wf_r));
        }

        // Row 3: Hotkey keycap pills + Loop / Edit icons
        let bot_y = rect.bottom() - 36.0;
        let edit_r = Rect::new(rect.right() - 34.0, bot_y, 22.0, 22.0);
        draw_icon(c, edit_r.shrink(4.0), Icon::Edit, t.text_secondary);
        if interactive {
            self.hits.push(HitZone { rect: edit_r, action: HitAction::OpenEditModal(clip.id) });
        }

        let loop_r = Rect::new(edit_r.x - 28.0, bot_y, 22.0, 22.0);
        draw_icon(c, loop_r.shrink(3.5), Icon::Loop, if clip.looped { t.positive } else { t.text_secondary });
        if interactive {
            self.hits.push(HitZone { rect: loop_r, action: HitAction::ToggleLoop(clip.id) });
        }

        let mut right_icons_x = loop_r.x;
        if playing || paused {
            let st_r = Rect::new(right_icons_x - 24.0, bot_y, 22.0, 22.0);
            draw_icon(c, st_r.shrink(4.5), Icon::Stop, t.danger);
            if interactive {
                self.hits.push(HitZone { rect: st_r, action: HitAction::StopClip(clip.id) });
            }
            let rs_r = Rect::new(st_r.x - 24.0, bot_y, 22.0, 22.0);
            draw_icon(c, rs_r.shrink(4.0), Icon::Restart, t.text_secondary);
            if interactive {
                self.hits.push(HitZone { rect: rs_r, action: HitAction::RestartClip(clip.id) });
            }
            right_icons_x = rs_r.x;
        }

        let mut kx = rect.x + 14.0;
        for (idx, hk) in clip.hotkeys.iter().enumerate() {
            let conflict = normalize_hotkey_spec(hk).ok().is_some_and(|n| self.conflict_keys.contains(&n));
            let label = hk.replace('+', " + ");
            let kw = self.fonts.measure(&label, 10.5, false) + 28.0;
            if kx + kw > right_icons_x - 42.0 {
                break;
            }
            let kr = Rect::new(kx, bot_y + 1.0, kw, 21.0);
            c.fill_rounded_rect(kr, 5.0, if conflict { t.danger_soft } else { t.bg_control });
            c.stroke_rounded_rect(kr, 5.0, 1.0, if conflict { t.danger } else { t.border_default });
            self.fonts.draw_text_centered_y(c, kr.x + 8.0, kr.cy(), &label, 10.5, false, if conflict { t.danger } else { t.text_primary });
            let xr = Rect::new(kr.right() - 16.0, kr.cy() - 7.0, 14.0, 14.0);
            draw_icon(c, xr.shrink(3.5), Icon::Close, if conflict { t.danger } else { t.text_secondary });
            if interactive {
                self.hits.push(HitZone { rect: xr, action: HitAction::RemoveClipHotkey(clip.id, idx) });
            }
            kx += kw + 6.0;
        }

        if kx + 48.0 <= right_icons_x {
            let plus_r = Rect::new(kx, bot_y + 1.0, 48.0, 21.0);
            let ph = interactive && plus_r.contains(self.mouse_x, self.mouse_y);
            c.fill_rounded_rect(plus_r, 5.0, if ph { t.accent_soft } else { Color::TRANSPARENT });
            c.stroke_rounded_rect(plus_r, 5.0, 1.0, if ph { t.accent } else { t.border_default });
            self.fonts.draw_text_centered(c, plus_r, "+ Key", 10.5, false, if ph { t.accent } else { t.text_secondary });
            if interactive {
                self.hits.push(HitZone { rect: plus_r, action: HitAction::AddClipHotkey(clip.id) });
            }
        }
    }

    fn render_audio_dock(&mut self, c: &mut Canvas<'_>, area: Rect, snap: &PlaybackSnapshot, t: &ThemeTokens) {
        let dock_w = (area.w - 36.0).clamp(580.0, 900.0);
        let dock = Rect::new(area.cx() - dock_w * 0.5, area.cy() - 24.0, dock_w, 48.0);
        c.fill_rounded_rect(dock, 12.0, t.bg_surface);
        c.stroke_rounded_rect(dock, 12.0, 1.0, t.border_default);

        // Allocate flexible space between the two device dropdowns and sliders so nothing overlaps at narrow widths.
        let right_w = 22.0 + 6.0 + 82.0 + 6.0 + 76.0 + 10.0; // refresh + pause + stop + right pad
        let fixed_lr = 10.0 + (4.0 + 20.0 + 2.0 + 36.0 + 10.0) + (4.0 + 20.0 + 2.0 + 36.0 + 8.0) + right_w;
        let flex_each = ((dock.w - fixed_lr) * 0.5).max(116.0);
        let slider_w = (flex_each * 0.30).clamp(44.0, 72.0);
        let dev_w = (flex_each - slider_w).max(70.0);

        let mut x = dock.x + 10.0;

        // Primary device selector + mute + slider
        let p_label = self.config.primary_device.as_deref().unwrap_or("Speakers (Default)");
        let pd_r = Rect::new(x, dock.cy() - 16.0, dev_w, 32.0);
        c.fill_rounded_rect(pd_r, 7.0, t.bg_control);
        c.stroke_rounded_rect(pd_r, 7.0, 1.0, t.border_default);
        draw_icon(c, Rect::new(pd_r.x + 8.0, pd_r.cy() - 7.0, 14.0, 14.0), Icon::Headphones, t.text_secondary);
        self.fonts.draw_text_ellipsis_centered_y(c, pd_r.x + 26.0, pd_r.cy(), (pd_r.w - 44.0).max(20.0), p_label, 11.5, false, t.text_primary);
        draw_icon(c, Rect::new(pd_r.right() - 16.0, pd_r.cy() - 5.0, 10.0, 10.0), Icon::ChevronDown, t.text_secondary);
        self.hits.push(HitZone { rect: pd_r, action: HitAction::ToggleDropdown(DropdownKind::PrimaryDevice, pd_r) });
        x = pd_r.right() + 4.0;

        let pm_r = Rect::new(x, dock.cy() - 10.0, 20.0, 20.0);
        draw_icon(c, pm_r.shrink(3.0), Icon::Speaker(!self.config.muted.0), if self.config.muted.0 { t.danger } else { t.text_secondary });
        self.hits.push(HitZone { rect: pm_r, action: HitAction::ToggleMute(true) });
        x = pm_r.right() + 2.0;

        let ps_r = Rect::new(x, dock.cy() - 10.0, slider_w, 20.0);
        self.draw_slider(c, ps_r, self.config.volume.0, t.accent, t);
        self.slider_zones.push((DragKind::MasterVol(true), ps_r, ps_r));
        let p_pct = format!("{:.0}%", self.config.volume.0 * 100.0);
        self.fonts.draw_text_centered_y(c, ps_r.right() + 4.0, dock.cy(), &p_pct, 10.5, false, t.text_secondary);
        x = ps_r.right() + 36.0;

        c.fill_rect(Rect::new(x, dock.y + 10.0, 1.0, dock.h - 20.0), t.border_default);
        x += 10.0;

        // Secondary device selector + mute + slider
        let s_label = self.config.secondary_device.as_deref().unwrap_or("Mic / Virtual Cable");
        let sd_r = Rect::new(x, dock.cy() - 16.0, dev_w, 32.0);
        c.fill_rounded_rect(sd_r, 7.0, t.bg_control);
        c.stroke_rounded_rect(sd_r, 7.0, 1.0, t.border_default);
        draw_icon(c, Rect::new(sd_r.x + 8.0, sd_r.cy() - 7.0, 14.0, 14.0), Icon::Mic, t.text_secondary);
        self.fonts.draw_text_ellipsis_centered_y(c, sd_r.x + 26.0, sd_r.cy(), (sd_r.w - 44.0).max(20.0), s_label, 11.5, false, t.text_primary);
        draw_icon(c, Rect::new(sd_r.right() - 16.0, sd_r.cy() - 5.0, 10.0, 10.0), Icon::ChevronDown, t.text_secondary);
        self.hits.push(HitZone { rect: sd_r, action: HitAction::ToggleDropdown(DropdownKind::SecondaryDevice, sd_r) });
        x = sd_r.right() + 4.0;

        let sm_r = Rect::new(x, dock.cy() - 10.0, 20.0, 20.0);
        draw_icon(c, sm_r.shrink(3.0), Icon::Speaker(!self.config.muted.1), if self.config.muted.1 { t.danger } else { t.text_secondary });
        self.hits.push(HitZone { rect: sm_r, action: HitAction::ToggleMute(false) });
        x = sm_r.right() + 2.0;

        let ss_r = Rect::new(x, dock.cy() - 10.0, slider_w, 20.0);
        self.draw_slider(c, ss_r, self.config.volume.1, t.accent, t);
        self.slider_zones.push((DragKind::MasterVol(false), ss_r, ss_r));
        let s_pct = format!("{:.0}%", self.config.volume.1 * 100.0);
        self.fonts.draw_text_centered_y(c, ss_r.right() + 4.0, dock.cy(), &s_pct, 10.5, false, t.text_secondary);

        // Right global transport buttons
        let stop_r = Rect::new(dock.right() - 86.0, dock.cy() - 16.0, 76.0, 32.0);
        let active = snap.active_count > 0;
        c.fill_rounded_rect(stop_r, 8.0, if active { t.danger_soft } else { t.bg_control });
        c.stroke_rounded_rect(stop_r, 8.0, 1.0, if active { t.danger } else { t.border_default });
        draw_icon(c, Rect::new(stop_r.x + 8.0, stop_r.cy() - 5.5, 11.0, 11.0), Icon::Stop, t.danger);
        self.fonts.draw_text_centered_y(c, stop_r.x + 23.0, stop_r.cy(), "Stop All", 11.0, true, if active { t.danger } else { t.text_primary });
        self.hits.push(HitZone { rect: stop_r, action: HitAction::StopAll });

        let pause_r = Rect::new(stop_r.x - 88.0, dock.cy() - 16.0, 82.0, 32.0);
        let paused_only = snap.any_paused && !snap.any_playing;
        c.fill_rounded_rect(pause_r, 8.0, if paused_only { t.warning_soft } else { t.bg_control });
        c.stroke_rounded_rect(pause_r, 8.0, 1.0, if paused_only { t.warning } else { t.border_default });
        draw_icon(c, Rect::new(pause_r.x + 8.0, pause_r.cy() - 5.5, 11.0, 11.0), if paused_only { Icon::Play } else { Icon::Pause }, if paused_only { t.warning } else { t.text_primary });
        self.fonts.draw_text_centered_y(c, pause_r.x + 23.0, pause_r.cy(), if paused_only { "Resume" } else { "Pause All" }, 11.0, true, t.text_primary);
        self.hits.push(HitZone { rect: pause_r, action: HitAction::PauseAll });

        let ref_r = Rect::new(pause_r.x - 28.0, dock.cy() - 11.0, 22.0, 22.0);
        draw_icon(c, ref_r.shrink(4.0), Icon::Refresh, t.text_secondary);
        self.hits.push(HitZone { rect: ref_r, action: HitAction::RefreshDevices });
    }

    fn draw_slider(&mut self, c: &mut Canvas<'_>, rect: Rect, value: f32, color: Color, t: &ThemeTokens) {
        let v = value.clamp(0.0, 1.0);
        let track = Rect::new(rect.x, rect.cy() - 2.5, rect.w, 5.0);
        c.fill_rounded_rect(track, 2.5, t.border_strong);
        c.fill_rounded_rect(Rect::new(track.x, track.y, track.w * v, track.h), 2.5, color);
        c.fill_circle(track.x + track.w * v, track.cy(), 6.5, color);
        c.fill_circle(track.x + track.w * v, track.cy(), 2.5, Color::WHITE);
    }

    fn draw_text_input(&mut self, c: &mut Canvas<'_>, rect: Rect, val: &str, hint: &str, focused: bool, t: &ThemeTokens) {
        c.fill_rounded_rect(rect, 8.0, t.bg_canvas);
        c.stroke_rounded_rect(rect, 8.0, if focused { 1.5 } else { 1.0 }, if focused { t.accent } else { t.border_default });
        if val.is_empty() {
            self.fonts.draw_text_ellipsis_centered_y(c, rect.x + 10.0, rect.cy(), rect.w - 20.0, hint, 12.0, false, t.text_secondary);
        } else {
            let show = if focused { format!("{val}|") } else { val.to_string() };
            self.fonts.draw_text_ellipsis_centered_y(c, rect.x + 10.0, rect.cy(), rect.w - 20.0, &show, 12.0, false, t.text_primary);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_modal_shell(&mut self, c: &mut Canvas<'_>, w: f32, h: f32, mw: f32, mh: f32, title: &str, t: &ThemeTokens) -> Rect {
        // Clear hit/slider zones from underlying UI so clicks never leak behind modals.
        self.hits.clear();
        self.slider_zones.clear();
        c.fill_rect(Rect::new(0.0, 0.0, w, h), Color::rgba(0, 0, 0, 155));
        let card = Rect::new((w - mw) * 0.5, (h - mh) * 0.5, mw, mh);
        c.fill_rounded_rect(card, 14.0, t.bg_surface);
        c.stroke_rounded_rect(card, 14.0, 1.0, t.border_strong);
        self.fonts.draw_text_centered_y(c, card.x + 20.0, card.y + 24.0, title, 16.0, true, t.text_primary);
        let cls = Rect::new(card.right() - 36.0, card.y + 12.0, 24.0, 24.0);
        draw_icon(c, cls.shrink(5.0), Icon::Close, t.text_secondary);
        self.hits.push(HitZone { rect: cls, action: HitAction::CloseModal });
        c.fill_rect(Rect::new(card.x + 16.0, card.y + 48.0, card.w - 32.0, 1.0), t.border_default);
        card
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_button(&mut self, c: &mut Canvas<'_>, rect: Rect, label: &str, primary: bool, danger: bool, action: HitAction, t: &ThemeTokens) {
        let hov = rect.contains(self.mouse_x, self.mouse_y);
        let (bg, bd, fg) = if danger {
            (if hov { t.danger.lerp(Color::WHITE, 0.12) } else { t.danger }, t.danger, Color::WHITE)
        } else if primary {
            (if hov { t.accent.lerp(Color::WHITE, 0.12) } else { t.accent }, t.accent, t.accent_fg)
        } else {
            (if hov { t.bg_control_hover } else { t.bg_control }, t.border_default, t.text_primary)
        };
        c.fill_rounded_rect(rect, 8.0, bg);
        c.stroke_rounded_rect(rect, 8.0, 1.0, bd);
        self.fonts.draw_text_centered(c, rect, label, 12.5, primary || danger, fg);
        self.hits.push(HitZone { rect, action });
    }

    fn render_capture_modal(&mut self, c: &mut Canvas<'_>, w: f32, h: f32, t: &ThemeTokens) {
        self.hits.clear();
        self.slider_zones.clear();
        let card = Rect::new((w - 420.0) * 0.5, (h - 200.0) * 0.5, 420.0, 200.0);
        c.fill_rect(Rect::new(0.0, 0.0, w, h), Color::rgba(0, 0, 0, 165));
        c.fill_rounded_rect(card, 14.0, t.bg_surface);
        c.stroke_rounded_rect(card, 14.0, 1.5, t.accent);
        self.fonts.draw_text_centered(c, Rect::new(card.x, card.y + 18.0, card.w, 24.0), "Record Hotkey Combination", 16.0, true, t.text_primary);

        let display = Rect::new(card.x + 28.0, card.y + 62.0, card.w - 56.0, 56.0);
        c.fill_rounded_rect(display, 10.0, t.bg_canvas);
        c.stroke_rounded_rect(display, 10.0, 1.5, t.accent);
        let txt = if self.capture_preview.is_empty() { "Waiting for keys..." } else { &self.capture_preview };
        self.fonts.draw_text_centered(c, display, txt, 18.0, true, if self.capture_preview.is_empty() { t.text_secondary } else { t.accent });

        self.fonts.draw_text_centered(c, Rect::new(card.x, card.y + 128.0, card.w, 18.0), "Hold 1-4 keys, then release to save • Esc cancels", 11.0, false, t.text_secondary);

        self.draw_button(c, Rect::new(card.cx() - 48.0, card.bottom() - 44.0, 96.0, 30.0), "Cancel", false, false, HitAction::CancelCapture, t);
    }

    fn render_url_modal(&mut self, c: &mut Canvas<'_>, w: f32, h: f32, t: &ThemeTokens) {
        let card = self.draw_modal_shell(c, w, h, 480.0, 220.0, "Import Audio from URL", t);
        self.fonts.draw_text_centered_y(c, card.x + 20.0, card.y + 68.0, "Paste a YouTube or media URL (single clip, --no-playlist):", 12.0, false, t.text_secondary);
        let inp = Rect::new(card.x + 20.0, card.y + 88.0, card.w - 40.0, 36.0);
        self.draw_text_input(c, inp, &self.url_input.clone(), "https://www.youtube.com/watch?v=...  (Ctrl+V to paste)", self.focused_field == TextField::UrlInput, t);
        self.hits.push(HitZone { rect: inp, action: HitAction::FocusTextField(TextField::UrlInput) });

        let missing = self.missing_tools();
        let mut bx = card.x + 20.0;
        for (lbl, ok) in [("yt-dlp", self.tool_ytdlp.is_some()), ("ffmpeg", self.tool_ffmpeg.is_some())] {
            let pill_txt = format!("{lbl}: {}", if ok { "OK" } else { "Missing" });
            let bw = self.fonts.measure(&pill_txt, 11.0, true) + 18.0;
            let br = Rect::new(bx, card.y + 136.0, bw, 22.0);
            c.fill_rounded_rect(br, 6.0, if ok { t.positive_soft } else { t.danger_soft });
            self.fonts.draw_text_centered(c, br, &pill_txt, 11.0, true, if ok { t.positive } else { t.danger });
            bx += bw + 8.0;
        }
        if !missing.is_empty() && !self.installing_tools {
            self.draw_button(c, Rect::new(bx, card.y + 134.0, 108.0, 26.0), "Install Missing", false, false, HitAction::InstallTools(missing), t);
        }

        self.draw_button(c, Rect::new(card.right() - 148.0, card.bottom() - 48.0, 128.0, 34.0), "Download & Add", true, false, HitAction::SubmitUrl, t);
        self.draw_button(c, Rect::new(card.right() - 240.0, card.bottom() - 48.0, 82.0, 34.0), "Cancel", false, false, HitAction::CloseModal, t);
    }

    fn render_install_modal(&mut self, c: &mut Canvas<'_>, w: f32, h: f32, t: &ThemeTokens) {
        let card = self.draw_modal_shell(c, w, h, 460.0, 232.0, "Install External Tools", t);
        self.fonts.draw_text_centered_y(c, card.x + 20.0, card.y + 68.0, "Installs official packages strictly from Microsoft WinGet:", 12.0, false, t.text_secondary);

        let f_ok = self.tool_ffmpeg.is_some();
        let y_ok = self.tool_ytdlp.is_some();
        let r1 = Rect::new(card.x + 20.0, card.y + 92.0, card.w - 40.0, 32.0);
        c.fill_rounded_rect(r1, 8.0, if f_ok { t.positive_soft } else { t.bg_control });
        self.fonts.draw_text_centered_y(c, r1.x + 12.0, r1.cy(), "ffmpeg (Gyan.FFmpeg) — auto-converts m4a/webm/mp4", 11.5, true, if f_ok { t.positive } else { t.text_primary });

        let r2 = Rect::new(card.x + 20.0, card.y + 132.0, card.w - 40.0, 32.0);
        c.fill_rounded_rect(r2, 8.0, if y_ok { t.positive_soft } else { t.bg_control });
        self.fonts.draw_text_centered_y(c, r2.x + 12.0, r2.cy(), "yt-dlp (yt-dlp.yt-dlp) — YouTube & media URL import", 11.5, true, if y_ok { t.positive } else { t.text_primary });

        let missing = self.missing_tools();
        if !missing.is_empty() {
            let lbl = if missing.len() == 2 { "Install Both".to_string() } else { format!("Install {}", missing[0].display_name()) };
            self.draw_button(c, Rect::new(card.right() - 148.0, card.bottom() - 48.0, 128.0, 34.0), &lbl, true, false, HitAction::InstallTools(missing), t);
        }
        self.draw_button(c, Rect::new(card.right() - 240.0, card.bottom() - 48.0, 82.0, 34.0), "Close", false, false, HitAction::CloseModal, t);
    }

    fn render_edit_modal(&mut self, c: &mut Canvas<'_>, w: f32, h: f32, snap: &PlaybackSnapshot, t: &ThemeTokens) {
        let Some(id) = self.edit_clip_id else { return; };
        let Some(clip) = self.config.clips.iter().find(|cl| cl.id == id).cloned() else {
            self.edit_clip_id = None;
            return;
        };
        let card = self.draw_modal_shell(c, w, h, 592.0, 534.0, "Edit Sound", t);
        let pad = 22.0;
        let inner_w = card.w - pad * 2.0;

        // Display name (card.y + 56 .. +105)
        let name_y = card.y + 56.0;
        self.fonts.draw_text_centered_y(c, card.x + pad, name_y + 6.0, "DISPLAY NAME", 10.0, true, t.text_secondary);
        let name_r = Rect::new(card.x + pad, name_y + 17.0, inner_w, 32.0);
        self.draw_text_input(c, name_r, &clip.name, "Sound name", self.focused_field == TextField::EditClipName(id), t);
        self.hits.push(HitZone { rect: name_r, action: HitAction::FocusTextField(TextField::EditClipName(id)) });

        // Volume slider row (card.y + 114 .. +153)
        let vol_y = card.y + 114.0;
        self.fonts.draw_text_centered_y(c, card.x + pad, vol_y + 6.0, "VOLUME", 10.0, true, t.text_secondary);
        let reset_vol_r = Rect::new(card.right() - pad - 108.0, vol_y + 16.0, 108.0, 26.0);
        let vol_pct = format!("{:.0}%", clip.volume * 100.0);
        let vs_r = Rect::new(card.x + pad, vol_y + 19.0, inner_w - 166.0, 20.0);
        self.draw_slider(c, vs_r, clip.volume * 0.5, t.accent, t);
        self.slider_zones.push((DragKind::ClipVol(id), vs_r, vs_r));
        self.fonts.draw_text_centered_y(c, vs_r.right() + 10.0, vs_r.cy(), &vol_pct, 12.0, true, t.text_primary);
        self.draw_button(c, reset_vol_r, "Reset to 100%", false, false, HitAction::ResetClipVolume(id), t);

        // TRIM AUDIO panel (card.y + 164 .. +338)
        let trim_box = Rect::new(card.x + pad, card.y + 164.0, inner_w, 174.0);
        c.fill_rounded_rect(trim_box, 12.0, t.bg_canvas);
        c.stroke_rounded_rect(trim_box, 12.0, 1.0, t.border_default);

        self.fonts.draw_text_centered_y(c, trim_box.x + 14.0, trim_box.y + 16.0, "TRIM AUDIO", 10.0, true, t.text_secondary);

        let total_ms = clip.duration_ms.max(1);
        let (ts_ms, te_ms) = clip.effective_trim_ms();
        let len_ms = te_ms.saturating_sub(ts_ms);
        let tr_s = (ts_ms as f32 / total_ms as f32).clamp(0.0, 1.0);
        let tr_e = (te_ms as f32 / total_ms as f32).clamp(tr_s, 1.0);

        // Info pills + Preview / Reset buttons
        let pill_y = trim_box.y + 30.0;
        let start_lbl = format!("Start  {}", format_time_precise(ts_ms));
        let len_lbl = format!("Length  {:.2}s", len_ms as f64 / 1000.0);
        let end_lbl = format!("End  {}", format_time_precise(te_ms));

        let mut px = trim_box.x + 14.0;
        for (txt, bg, fg) in [
            (&start_lbl, t.positive_soft, t.positive),
            (&len_lbl, t.bg_control, t.text_primary),
            (&end_lbl, t.warning_soft, t.warning),
        ] {
            let pw = self.fonts.measure(txt, 11.0, true) + 18.0;
            let pr = Rect::new(px, pill_y, pw, 24.0);
            c.fill_rounded_rect(pr, 12.0, bg);
            self.fonts.draw_text_centered(c, pr, txt, 11.0, true, fg);
            px += pw + 8.0;
        }

        let reset_r = Rect::new(trim_box.right() - 14.0 - 58.0, pill_y - 2.0, 58.0, 28.0);
        self.draw_button(c, reset_r, "Reset", false, false, HitAction::ResetTrim(id), t);

        let playing = snap.clips.get(&id).is_some_and(|s| s.status == ClipStatus::Playing);
        let prev_r = Rect::new(reset_r.x - 8.0 - 88.0, pill_y - 2.0, 88.0, 28.0);
        let prev_hov = prev_r.contains(self.mouse_x, self.mouse_y);
        let (p_bg, p_fg, p_icon, p_lbl) = if playing {
            (if prev_hov { t.danger.lerp(Color::WHITE, 0.12) } else { t.danger }, Color::WHITE, Icon::Stop, "Stop")
        } else {
            (if prev_hov { t.positive.lerp(Color::WHITE, 0.12) } else { t.positive }, Color::rgb(0x06, 0x1A, 0x14), Icon::Play, "Preview")
        };
        c.fill_rounded_rect(prev_r, 8.0, p_bg);
        draw_icon(c, Rect::new(prev_r.x + 12.0, prev_r.cy() - 5.5, 11.0, 11.0), p_icon, p_fg);
        self.fonts.draw_text_centered_y(c, prev_r.x + 29.0, prev_r.cy(), p_lbl, 11.5, true, p_fg);
        self.hits.push(HitZone { rect: prev_r, action: HitAction::PreviewTrim(id) });

        // Interactive waveform track with top START / END grab tabs
        let wf = Rect::new(trim_box.x + 14.0, trim_box.y + 84.0, trim_box.w - 28.0, 62.0);
        let start_x = wf.x + wf.w * tr_s;
        let end_x = wf.x + wf.w * tr_e;

        c.fill_rounded_rect(wf, 8.0, t.bg_sidebar);
        c.stroke_rounded_rect(wf, 8.0, 1.0, t.border_default);

        // Kept region soft highlight
        let kept_w = (end_x - start_x).max(2.0);
        c.fill_rect(Rect::new(start_x, wf.y + 1.0, kept_w, wf.h - 2.0), t.accent.with_alpha(28));

        // Subtle diagonal hatching on cut-off left & right regions
        let hatch_col = t.text_secondary.with_alpha(36);
        let draw_hatch = |canvas: &mut Canvas<'_>, region: Rect| {
            if region.w <= 2.0 { return; }
            let prev = canvas.clip;
            canvas.clip = prev.intersect(region);
            let step = 8.0_f32;
            let mut hx = region.x - region.h;
            while hx < region.right() + region.h {
                canvas.draw_line_aa(hx, region.bottom(), hx + region.h, region.y, 1.0, hatch_col);
                hx += step;
            }
            canvas.clip = prev;
        };
        draw_hatch(c, Rect::new(wf.x + 1.0, wf.y + 1.0, (start_x - wf.x - 1.0).max(0.0), wf.h - 2.0));
        draw_hatch(c, Rect::new(end_x, wf.y + 1.0, (wf.right() - end_x - 1.0).max(0.0), wf.h - 2.0));

        // Waveform bars: muted outside trim, vibrant blue->cyan gradient inside kept region
        let bins = if clip.waveform.is_empty() { 48 } else { clip.waveform.len() };
        let step = (wf.w - 8.0) / bins as f32;
        let bw = (step * 0.56).clamp(2.0, 5.0);
        let cyan = Color::rgb(0x38, 0xBD, 0xF8);
        for i in 0..bins {
            let f = (i as f32 + 0.5) / bins as f32;
            let amp = if clip.waveform.is_empty() { 0.3 } else { (clip.waveform[i] as f32 / 100.0).max(0.10) };
            let bh = ((wf.h - 12.0) * amp).max(4.0);
            let bx = wf.x + 4.0 + (i as f32 + 0.5) * step - bw * 0.5;
            let col = if f < tr_s || f > tr_e {
                t.bar_trimmed
            } else {
                let g = ((f - tr_s) / (tr_e - tr_s).max(0.01)).clamp(0.0, 1.0);
                t.accent.lerp(cyan, g)
            };
            c.fill_rounded_rect(Rect::new(bx, wf.cy() - bh * 0.5, bw, bh), 1.5, col);
        }

        // Top & bottom borders of the kept range
        c.fill_rect(Rect::new(start_x, wf.y, kept_w, 1.5), t.accent.lerp(cyan, 0.4));
        c.fill_rect(Rect::new(start_x, wf.bottom() - 1.5, kept_w, 1.5), t.accent.lerp(cyan, 0.4));

        // Live white playhead during preview/playback (clamped to kept range)
        let cur_ms = snap
            .clips
            .get(&id)
            .map(|s| s.position.as_millis() as u64)
            .unwrap_or(ts_ms)
            .clamp(ts_ms, te_ms);
        let play_x = wf.x + wf.w * (cur_ms as f32 / total_ms as f32).clamp(tr_s, tr_e);
        if playing {
            c.fill_rect(Rect::new(play_x - 1.0, wf.y, 2.0, wf.h), Color::WHITE);
        }

        // Vertical emerald START & amber END lines
        c.fill_rect(Rect::new(start_x - 1.5, wf.y - 2.0, 3.0, wf.h + 4.0), t.positive);
        c.fill_rect(Rect::new(end_x - 1.5, wf.y - 2.0, 3.0, wf.h + 4.0), t.warning);

        // Top pill grab tabs (separated horizontally so START and END never overlap)
        let s_tab_w = 50.0;
        let e_tab_w = 40.0;
        let mut s_tab_x = (start_x - s_tab_w * 0.5).clamp(wf.x, wf.right() - s_tab_w - e_tab_w - 4.0);
        let mut e_tab_x = (end_x - e_tab_w * 0.5).clamp(wf.x + s_tab_w + 4.0, wf.right() - e_tab_w);
        if e_tab_x < s_tab_x + s_tab_w + 4.0 {
            let mid = (start_x + end_x) * 0.5;
            s_tab_x = (mid - s_tab_w - 2.0).clamp(wf.x, wf.right() - s_tab_w - e_tab_w - 4.0);
            e_tab_x = (s_tab_x + s_tab_w + 4.0).min(wf.right() - e_tab_w);
        }
        let s_tab = Rect::new(s_tab_x, wf.y - 22.0, s_tab_w, 18.0);
        let e_tab = Rect::new(e_tab_x, wf.y - 22.0, e_tab_w, 18.0);
        c.fill_rounded_rect(s_tab, 5.0, t.positive);
        self.fonts.draw_text_centered(c, s_tab, "START", 9.5, true, Color::rgb(0x06, 0x1A, 0x14));
        c.fill_rounded_rect(e_tab, 5.0, t.warning);
        self.fonts.draw_text_centered(c, e_tab, "END", 9.5, true, Color::rgb(0x1C, 0x11, 0x02));

        // Time ruler ticks under waveform (sub-second precision for clips < 10s)
        let ruler_y = wf.bottom() + 4.0;
        for i in 0..=4 {
            let f = i as f32 / 4.0;
            let tick_ms = (total_ms as f32 * f).round() as u64;
            let rx = wf.x + wf.w * f;
            c.fill_rect(Rect::new(rx - 0.5, ruler_y, 1.0, 4.0), t.border_strong);
            let lbl = if total_ms < 10_000 {
                format_time_precise(tick_ms)
            } else {
                format_duration(Duration::from_millis(tick_ms))
            };
            let lw = self.fonts.measure(&lbl, 9.5, false);
            let lx = (rx - lw * 0.5).clamp(wf.x, wf.right() - lw);
            self.fonts.draw_text_centered_y(c, lx, ruler_y + 12.0, &lbl, 9.5, false, t.text_secondary);
        }

        // Register drag zones: fallback track picks nearest handle, explicit tabs/lines win on top
        let total_ms_f = total_ms as f64;
        self.slider_zones.push((DragKind::TrimPick(id, total_ms_f), wf, wf));
        self.slider_zones.push((DragKind::TrimStart(id, total_ms_f), Rect::new(start_x - 14.0, wf.y, 28.0, wf.h), wf));
        self.slider_zones.push((DragKind::TrimEnd(id, total_ms_f), Rect::new(end_x - 14.0, wf.y, 28.0, wf.h), wf));
        self.slider_zones.push((DragKind::TrimStart(id, total_ms_f), s_tab.expand(4.0), wf));
        self.slider_zones.push((DragKind::TrimEnd(id, total_ms_f), e_tab.expand(4.0), wf));

        // Side-by-side Category dropdown & Color swatches (card.y + 350 .. +399)
        let cat_y = card.y + 350.0;
        self.fonts.draw_text_centered_y(c, card.x + pad, cat_y + 6.0, "CATEGORY", 10.0, true, t.text_secondary);
        let cat_r = Rect::new(card.x + pad, cat_y + 17.0, 196.0, 32.0);
        c.fill_rounded_rect(cat_r, 7.0, t.bg_control);
        c.stroke_rounded_rect(cat_r, 7.0, 1.0, t.border_default);
        let cat_lbl = if clip.category.is_empty() { "Uncategorized" } else { &clip.category };
        self.fonts.draw_text_ellipsis_centered_y(c, cat_r.x + 10.0, cat_r.cy(), cat_r.w - 30.0, cat_lbl, 12.0, false, t.text_primary);
        draw_icon(c, Rect::new(cat_r.right() - 18.0, cat_r.cy() - 5.0, 10.0, 10.0), Icon::ChevronDown, t.text_secondary);
        self.hits.push(HitZone { rect: cat_r, action: HitAction::ToggleDropdown(DropdownKind::ClipCategory(id), cat_r) });

        let col_x = cat_r.right() + 22.0;
        self.fonts.draw_text_centered_y(c, col_x, cat_y + 6.0, "COLOR", 10.0, true, t.text_secondary);
        let mut sx = col_x;
        let sw_y = cat_y + 22.0;
        for (_, rgb) in CLIP_COLOR_PALETTE {
            let sr = Rect::new(sx, sw_y, 22.0, 22.0);
            c.fill_circle(sr.cx(), sr.cy(), 9.0, Color::rgb(rgb[0], rgb[1], rgb[2]));
            if clip.color == Some(*rgb) {
                c.stroke_circle(sr.cx(), sr.cy(), 11.5, 1.8, t.text_primary);
            }
            self.hits.push(HitZone { rect: sr, action: HitAction::SetClipColor(id, Some(*rgb)) });
            sx += 26.0;
        }
        self.draw_button(c, Rect::new(sx + 6.0, sw_y - 2.0, 62.0, 26.0), "Default", false, false, HitAction::SetClipColor(id, None), t);

        // Icon picker row (card.y + 410 .. +457)
        let icon_y = card.y + 410.0;
        self.fonts.draw_text_centered_y(c, card.x + pad, icon_y + 6.0, "ICON", 10.0, true, t.text_secondary);
        let mut ix = card.x + pad;
        let ic_y = icon_y + 17.0;
        for (icon_id, _) in CLIP_ICON_LIST {
            let ir = Rect::new(ix, ic_y, 30.0, 30.0);
            let sel = clip.icon.as_deref().unwrap_or("wave") == *icon_id;
            c.fill_rounded_rect(ir, 7.0, if sel { t.accent_soft } else { t.bg_control });
            c.stroke_rounded_rect(ir, 7.0, 1.0, if sel { t.accent } else { t.border_default });
            draw_icon(c, ir.shrink(6.5), clip_icon_from_id(icon_id), if sel { t.accent } else { t.text_primary });
            self.hits.push(HitZone { rect: ir, action: HitAction::SetClipIcon(id, (*icon_id).to_string()) });
            ix += 36.0;
        }

        // Footer divider & buttons (15px clear gap below Icon row; card.y + 484 .. +516)
        c.fill_rect(Rect::new(card.x + pad, card.y + 472.0, inner_w, 1.0), t.border_default);
        let footer_y = card.y + 484.0;
        self.draw_button(c, Rect::new(card.x + pad, footer_y, 118.0, 32.0), "Remove Sound", false, true, HitAction::DeleteClip(id), t);

        let apply_r = Rect::new(card.right() - pad - 84.0, footer_y, 84.0, 32.0);
        let cancel_r = Rect::new(apply_r.x - 8.0 - 76.0, footer_y, 76.0, 32.0);
        self.draw_button(c, cancel_r, "Cancel", false, false, HitAction::CloseModal, t);
        self.draw_button(c, apply_r, "Apply", true, false, HitAction::ApplyEditModal, t);
    }

    fn render_settings_modal(&mut self, c: &mut Canvas<'_>, w: f32, h: f32, t: &ThemeTokens) {
        let card = self.draw_modal_shell(c, w, h, 560.0, 524.0, "Settings", t);
        let mut y = card.y + 62.0;

        self.fonts.draw_text_centered_y(c, card.x + 20.0, y + 6.0, "STARTUP & SYSTEM TRAY", 10.5, true, t.accent);
        y += 22.0;
        for (checked, lbl, act) in [
            (self.config.settings.start_with_windows, "Start Harmonyx automatically with Windows", HitAction::ToggleStartWithWindows),
            (self.config.settings.start_minimized, "Start minimized to tray (lowest RAM)", HitAction::ToggleStartMinimized),
            (self.config.settings.close_to_tray, "Close button hides Harmonyx to tray", HitAction::ToggleCloseToTray),
        ] {
            let r = Rect::new(card.x + 20.0, y, card.w - 40.0, 24.0);
            let box_r = Rect::new(r.x, r.cy() - 8.5, 17.0, 17.0);
            c.fill_rounded_rect(box_r, 4.0, if checked { t.accent } else { t.bg_control });
            c.stroke_rounded_rect(box_r, 4.0, 1.0, if checked { t.accent } else { t.border_strong });
            if checked {
                draw_icon(c, box_r.shrink(3.5), Icon::Check, t.accent_fg);
            }
            self.fonts.draw_text_centered_y(c, box_r.right() + 10.0, r.cy(), lbl, 12.5, false, t.text_primary);
            self.hits.push(HitZone { rect: r, action: act });
            y += 28.0;
        }

        y += 10.0;
        self.fonts.draw_text_centered_y(c, card.x + 20.0, y + 6.0, "GLOBAL HOTKEYS (NON-BLOCKING)", 10.5, true, t.accent);
        y += 22.0;
        for (is_pause, lbl, keys) in [
            (true, "Pause / Resume", self.config.hotkeys.pause_resume_keys.clone()),
            (false, "Stop All", self.config.hotkeys.stop_all_keys.clone()),
        ] {
            self.fonts.draw_text_centered_y(c, card.x + 20.0, y + 11.0, lbl, 12.5, false, t.text_primary);
            let mut kx = card.x + 150.0;
            for (idx, hk) in keys.iter().enumerate() {
                let txt = hk.replace('+', " + ");
                let kw = self.fonts.measure(&txt, 10.5, false) + 28.0;
                if kx + kw > card.right() - 74.0 {
                    break;
                }
                let kr = Rect::new(kx, y, kw, 22.0);
                c.fill_rounded_rect(kr, 5.0, t.bg_control);
                c.stroke_rounded_rect(kr, 5.0, 1.0, t.border_default);
                self.fonts.draw_text_centered_y(c, kr.x + 8.0, kr.cy(), &txt, 10.5, false, t.text_primary);
                let xr = Rect::new(kr.right() - 16.0, kr.cy() - 7.0, 14.0, 14.0);
                draw_icon(c, xr.shrink(3.5), Icon::Close, t.text_secondary);
                self.hits.push(HitZone { rect: xr, action: HitAction::RemoveGlobalHotkey(is_pause, idx) });
                kx += kw + 6.0;
            }
            self.draw_button(c, Rect::new(kx, y, 52.0, 22.0), "+ Key", false, false, HitAction::AddGlobalHotkey(is_pause), t);
            y += 30.0;
        }

        y += 10.0;
        self.fonts.draw_text_centered_y(c, card.x + 20.0, y + 6.0, "SOUNDBOARD PROFILES", 10.5, true, t.accent);
        y += 22.0;
        self.draw_button(c, Rect::new(card.x + 20.0, y, 120.0, 30.0), "Export Profile", false, false, HitAction::ExportProfile, t);
        self.draw_button(c, Rect::new(card.x + 148.0, y, 124.0, 30.0), "Import (Merge)", false, false, HitAction::ImportProfile(false), t);
        self.draw_button(c, Rect::new(card.x + 280.0, y, 134.0, 30.0), "Import (Replace)", false, false, HitAction::ImportProfile(true), t);
        y += 44.0;

        self.fonts.draw_text_centered_y(c, card.x + 20.0, y + 6.0, "EXTERNAL TOOLS", 10.5, true, t.accent);
        let missing = self.missing_tools();
        if missing.len() == 2 && !self.installing_tools {
            self.draw_button(c, Rect::new(card.right() - 140.0, y - 5.0, 120.0, 24.0), "Install Both", true, false, HitAction::InstallTools(missing), t);
        } else {
            self.draw_button(c, Rect::new(card.right() - 100.0, y - 5.0, 80.0, 24.0), "Re-check", false, false, HitAction::RecheckTools, t);
        }
        y += 24.0;

        for (tool, lbl, found, val, field) in [
            (ExternalTool::Ffmpeg, "ffmpeg", self.tool_ffmpeg.is_some(), self.ffmpeg_input.clone(), TextField::FfmpegPath),
            (ExternalTool::Ytdlp, "yt-dlp", self.tool_ytdlp.is_some(), self.ytdlp_input.clone(), TextField::YtdlpPath),
        ] {
            let br = Rect::new(card.x + 20.0, y + 3.0, 88.0, 24.0);
            c.fill_rounded_rect(br, 6.0, if found { t.positive_soft } else { t.danger_soft });
            self.fonts.draw_text_centered(c, br, &format!("{lbl}: {}", if found { "OK" } else { "No" }), 11.0, true, if found { t.positive } else { t.danger });
            let inp = Rect::new(br.right() + 8.0, y, 250.0, 30.0);
            self.draw_text_input(c, inp, &val, "Auto-detect from PATH", self.focused_field == field, t);
            self.hits.push(HitZone { rect: inp, action: HitAction::FocusTextField(field) });
            self.draw_button(c, Rect::new(inp.right() + 8.0, y, 66.0, 30.0), "Browse", false, false, HitAction::BrowseTool(tool), t);
            if !found && !self.installing_tools {
                self.draw_button(c, Rect::new(inp.right() + 82.0, y, 66.0, 30.0), "Install", true, false, HitAction::InstallTools(vec![tool]), t);
            }
            y += 38.0;
        }

        y += 8.0;
        self.fonts.draw_text_centered_y(c, card.x + 20.0, y + 6.0, &format!("UPDATES (v{CURRENT_VERSION})"), 10.5, true, t.accent);
        self.draw_button(c, Rect::new(card.right() - 120.0, y - 4.0, 100.0, 26.0), if self.checking_update { "Checking..." } else { "Check Now" }, false, false, HitAction::CheckUpdatesNow, t);
        y += 26.0;
        let chk = self.config.settings.check_updates_on_startup;
        let cr = Rect::new(card.x + 20.0, y, 320.0, 22.0);
        let box_r = Rect::new(cr.x, cr.cy() - 8.5, 17.0, 17.0);
        c.fill_rounded_rect(box_r, 4.0, if chk { t.accent } else { t.bg_control });
        if chk {
            draw_icon(c, box_r.shrink(3.5), Icon::Check, t.accent_fg);
        }
        self.fonts.draw_text_centered_y(c, box_r.right() + 10.0, cr.cy(), "Check GitHub Releases on startup", 12.0, false, t.text_primary);
        self.hits.push(HitZone { rect: cr, action: HitAction::ToggleCheckUpdates });

        self.draw_button(c, Rect::new(card.right() - 142.0, card.bottom() - 44.0, 122.0, 30.0), "Quit Harmonyx", false, true, HitAction::QuitApp, t);
    }

    fn render_dropdown(&mut self, c: &mut Canvas<'_>, w: f32, h: f32, t: &ThemeTokens) {
        let Some((kind, anchor)) = self.dropdown.clone() else { return; };
        self.hits.clear();
        self.slider_zones.clear();
        let items: Vec<(String, HitAction, bool)> = match &kind {
            DropdownKind::PrimaryDevice => {
                let mut v = vec![("Default".to_string(), HitAction::SelectPrimaryDevice(None), self.config.primary_device.is_none())];
                for d in &self.devices {
                    v.push((d.clone(), HitAction::SelectPrimaryDevice(Some(d.clone())), self.config.primary_device.as_deref() == Some(d.as_str())));
                }
                v
            }
            DropdownKind::SecondaryDevice => {
                let mut v = vec![("None (Disabled)".to_string(), HitAction::SelectSecondaryDevice(None), self.config.secondary_device.is_none())];
                for d in &self.devices {
                    v.push((d.clone(), HitAction::SelectSecondaryDevice(Some(d.clone())), self.config.secondary_device.as_deref() == Some(d.as_str())));
                }
                v
            }
            DropdownKind::Theme => ThemeId::ALL
                .iter()
                .map(|&tid| (tid.label().to_string(), HitAction::SelectTheme(tid), tid == self.theme_id))
                .collect(),
            DropdownKind::ClipCategory(id) => {
                let cur = self.config.clips.iter().find(|cl| cl.id == *id).map(|cl| cl.category.clone()).unwrap_or_default();
                let mut v = vec![("Uncategorized".to_string(), HitAction::SelectClipCategory(*id, String::new()), cur.is_empty())];
                for cat in self.config.all_categories() {
                    v.push((cat.clone(), HitAction::SelectClipCategory(*id, cat.clone()), cur.eq_ignore_ascii_case(&cat)));
                }
                v
            }
        };

        let row_h = 30.0;
        let menu_h = (items.len() as f32 * row_h + 10.0).min(240.0);
        let menu_w = anchor.w.max(200.0).min(w - 20.0);
        let mx = anchor.x.min(w - menu_w - 10.0).max(10.0);
        let my = if anchor.bottom() + menu_h + 6.0 > h {
            (anchor.y - menu_h - 6.0).max(10.0)
        } else {
            anchor.bottom() + 4.0
        };
        let menu = Rect::new(mx, my, menu_w, menu_h);
        c.fill_rounded_rect(menu, 10.0, t.bg_elevated);
        c.stroke_rounded_rect(menu, 10.0, 1.0, t.border_strong);

        let prev = c.clip;
        c.clip = prev.intersect(menu);
        for (i, (label, action, sel)) in items.into_iter().enumerate() {
            let r = Rect::new(menu.x + 5.0, menu.y + 5.0 + i as f32 * row_h, menu.w - 10.0, row_h - 2.0);
            if r.y >= menu.bottom() {
                break;
            }
            if sel {
                c.fill_rounded_rect(r, 6.0, t.accent_soft);
            } else if r.contains(self.mouse_x, self.mouse_y) {
                c.fill_rounded_rect(r, 6.0, t.bg_control_hover);
            }
            self.fonts.draw_text_ellipsis_centered_y(c, r.x + 10.0, r.cy(), r.w - 20.0, &label, 12.0, sel, if sel { t.accent } else { t.text_primary });
            self.hits.push(HitZone { rect: r, action });
        }
        c.clip = prev;
    }

    fn render_drag_overlay(&mut self, c: &mut Canvas<'_>, w: f32, h: f32, t: &ThemeTokens) {
        c.fill_rect(Rect::new(0.0, 0.0, w, h), t.bg_canvas.with_alpha(215));
        let inner = Rect::new(28.0, 28.0, w - 56.0, h - 56.0);
        c.stroke_rounded_rect(inner, 16.0, 2.5, t.accent);
        self.fonts.draw_text_centered(c, inner, "Drop audio or video files to add to Harmonyx", 20.0, true, t.text_primary);
    }

    fn try_start_slider_drag(&mut self, px: f32, py: f32) -> bool {
        if let Some((mut kind, _, axis_rect)) = self.slider_zones.iter().rev().find(|(_, hit, _)| hit.contains(px, py)).cloned() {
            if let DragKind::TrimPick(id, total_ms) = kind {
                if let Some(c) = self.config.clips.iter().find(|cl| cl.id == id) {
                    let (ts, te) = c.effective_trim_ms();
                    let click_ms = ((px - axis_rect.x) / axis_rect.w.max(1.0)).clamp(0.0, 1.0) as f64 * total_ms;
                    let ds = (click_ms - ts as f64).abs();
                    let de = (click_ms - te as f64).abs();
                    kind = if ds <= de {
                        DragKind::TrimStart(id, total_ms)
                    } else {
                        DragKind::TrimEnd(id, total_ms)
                    };
                }
            }
            self.active_drag = Some((kind, axis_rect));
            self.apply_drag(px);
            return true;
        }
        false
    }
}

impl ApplicationHandler<AppUserEvent> for HarmonyxApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if !self.start_hidden && self.window.is_none() {
            self.create_window(event_loop);
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: AppUserEvent) {
        match event {
            AppUserEvent::Wake => {
                self.process_events();
                self.request_redraw();
            }
            AppUserEvent::ShowWindow => {
                self.start_hidden = false;
                self.create_window(event_loop);
            }
            AppUserEvent::TrayToggleWindow => {
                if self.window.is_some() {
                    self.hide_to_tray();
                } else {
                    self.start_hidden = false;
                    self.create_window(event_loop);
                }
            }
            AppUserEvent::TrayPauseResume => {
                self.engine.toggle_pause_all();
                self.request_redraw();
            }
            AppUserEvent::TrayStopAll => {
                self.engine.stop_all();
                self.request_redraw();
            }
            AppUserEvent::TrayQuit => {
                self.quit_app(event_loop);
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                if self.config.settings.close_to_tray {
                    self.hide_to_tray();
                } else {
                    self.quit_app(event_loop);
                }
            }
            WindowEvent::Resized(_) => self.request_redraw(),
            WindowEvent::RedrawRequested => {
                self.process_events();
                self.render();
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.mouse_x = position.x as f32;
                self.mouse_y = position.y as f32;
                if self.active_drag.is_some() {
                    self.apply_drag(self.mouse_x);
                } else if let Some(drag) = &mut self.pad_drag {
                    let mut became_active = false;
                    if !drag.active && (self.mouse_x - drag.press_x).hypot(self.mouse_y - drag.press_y) >= 6.0 {
                        drag.active = true;
                        became_active = true;
                    }
                    if drag.active {
                        if let Some((other_id, _)) = self
                            .pad_slots
                            .iter()
                            .find(|(id, r)| *id != drag.clip_id && r.contains(self.mouse_x, self.mouse_y))
                            .copied()
                        {
                            if self.config.reorder_clip(drag.clip_id, other_id) {
                                drag.changed = true;
                            }
                        }
                    }
                    if became_active {
                        self.set_cursor(winit::window::CursorIcon::Grabbing);
                    }
                    self.request_redraw();
                } else {
                    self.request_redraw();
                }
            }
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::MouseWheel { delta, .. } => {
                if self.has_modal_open() || self.dropdown.is_some() {
                    return;
                }
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y * 44.0,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32,
                };
                self.scroll_y = (self.scroll_y - dy).clamp(0.0, self.max_scroll_y);
                self.request_redraw();
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                if state == ElementState::Pressed {
                    let px = self.mouse_x;
                    let py = self.mouse_y;
                    if self.dropdown.is_none() && self.try_start_slider_drag(px, py) {
                        return;
                    }
                    let clicked = self.hits.iter().rev().find(|z| z.rect.contains(px, py)).map(|z| z.action.clone());
                    if let Some(action) = clicked {
                        let is_drop = matches!(action, HitAction::ToggleDropdown(_, _) | HitAction::SelectPrimaryDevice(_) | HitAction::SelectSecondaryDevice(_) | HitAction::SelectTheme(_) | HitAction::SelectClipCategory(_, _));
                        if !is_drop {
                            self.dropdown = None;
                        }
                        self.execute_action(action);
                    } else if !self.has_modal_open() && self.dropdown.is_none() {
                        self.focused_field = TextField::None;
                        if let Some((clip_id, rect)) = self
                            .pad_slots
                            .iter()
                            .rev()
                            .find(|(_, r)| r.contains(px, py))
                            .copied()
                        {
                            self.pad_drag = Some(PadDrag {
                                clip_id,
                                press_x: px,
                                press_y: py,
                                grab_dx: px - rect.x,
                                grab_dy: py - rect.y,
                                card_w: rect.w,
                                card_h: rect.h,
                                active: false,
                                changed: false,
                                original_order: self.config.clips.iter().map(|c| c.id).collect(),
                            });
                        }
                        self.request_redraw();
                    } else {
                        self.dropdown = None;
                        self.focused_field = TextField::None;
                        self.request_redraw();
                    }
                } else {
                    if let Some(drag) = self.pad_drag.take() {
                        self.set_cursor(winit::window::CursorIcon::Default);
                        if drag.active && drag.changed {
                            self.save_config();
                        }
                        self.request_redraw();
                    }
                    self.finish_drag();
                }
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                // Non-Windows fallback hotkey recording
                if let Some(target) = self.capture_target.clone() {
                    if !self.hotkeys.uses_raw_input() {
                        if event.logical_key == Key::Named(NamedKey::Escape) {
                            self.execute_action(HitAction::CancelCapture);
                        } else if let Some(spec) = format_winit_key(self.modifiers, &event.logical_key) {
                            self.capture_target = None;
                            self.add_hotkey_to_target(&target, &spec);
                        }
                    }
                    return;
                }

                // Ctrl+K focuses search
                if !self.has_modal_open()
                    && self.modifiers.control_key()
                    && matches!(&event.logical_key, Key::Character(s) if s.eq_ignore_ascii_case("k"))
                {
                    self.focused_field = TextField::Search;
                    self.request_redraw();
                    return;
                }

                // Ctrl+V paste into active text field
                if self.modifiers.control_key()
                    && matches!(&event.logical_key, Key::Character(s) if s.eq_ignore_ascii_case("v"))
                {
                    if let Some(clip_txt) = read_clipboard_text() {
                        let clean = clip_txt.replace(['\r', '\n'], "");
                        if let Some(buf) = self.active_text_mut() {
                            buf.push_str(&clean);
                        }
                        self.request_redraw();
                    }
                    return;
                }

                match &event.logical_key {
                    Key::Named(NamedKey::Escape) => {
                        if let Some(drag) = self.pad_drag.take() {
                            self.set_cursor(winit::window::CursorIcon::Default);
                            if drag.active {
                                let order: HashMap<u64, usize> = drag
                                    .original_order
                                    .iter()
                                    .enumerate()
                                    .map(|(i, id)| (*id, i))
                                    .collect();
                                self.config.clips.sort_by_key(|c| order.get(&c.id).copied().unwrap_or(usize::MAX));
                            }
                        } else if self.dropdown.is_some() {
                            self.dropdown = None;
                        } else if self.adding_category {
                            self.adding_category = false;
                        } else {
                            self.execute_action(HitAction::CloseModal);
                        }
                        self.request_redraw();
                    }
                    Key::Named(NamedKey::Backspace) => {
                        if let Some(buf) = self.active_text_mut() {
                            buf.pop();
                        }
                        self.request_redraw();
                    }
                    Key::Named(NamedKey::Enter) => {
                        match self.focused_field {
                            TextField::NewCategory => {
                                let name = self.new_category_input.trim().to_string();
                                if self.config.add_category(&name) {
                                    self.category_filter = CategoryFilter::Named(name);
                                    self.save_config();
                                }
                                self.adding_category = false;
                                self.new_category_input.clear();
                                self.focused_field = TextField::None;
                            }
                            TextField::UrlInput => {
                                let u = self.url_input.clone();
                                self.start_url_download(u);
                            }
                            TextField::EditClipName(_) => {
                                self.focused_field = TextField::None;
                            }
                            TextField::FfmpegPath | TextField::YtdlpPath => {
                                self.sync_tool_inputs_to_config();
                                self.focused_field = TextField::None;
                            }
                            _ => {}
                        }
                        self.request_redraw();
                    }
                    _ => {
                        if self.focused_field != TextField::None && !self.modifiers.control_key() && !self.modifiers.alt_key() {
                            if let Some(txt) = &event.text {
                                if let Some(buf) = self.active_text_mut() {
                                    for ch in txt.chars().filter(|c| !c.is_control()) {
                                        buf.push(ch);
                                    }
                                }
                                self.request_redraw();
                            }
                        }
                    }
                }
            }
            WindowEvent::HoveredFile(_) => {
                self.hovering_file = true;
                self.request_redraw();
            }
            WindowEvent::HoveredFileCancelled => {
                self.hovering_file = false;
                self.request_redraw();
            }
            WindowEvent::DroppedFile(path) => {
                self.hovering_file = false;
                self.import_paths(vec![path]);
                self.request_redraw();
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.quit_requested {
            self.quit_app(event_loop);
            return;
        }
        if self.process_events() {
            self.request_redraw();
        }
        let snap = self.engine.snapshot();
        let now = Instant::now();
        let toast_due = self.toasts.iter().map(|t| t.expires_at).min();
        if self.window.is_some() && (snap.any_playing || !self.jobs.is_empty()) {
            let target = match self.next_anim_redraw {
                Some(t) if now < t => t,
                _ => {
                    self.request_redraw();
                    let next = now + Duration::from_millis(66);
                    self.next_anim_redraw = Some(next);
                    next
                }
            };
            let wake_at = toast_due.map_or(target, |td| target.min(td));
            event_loop.set_control_flow(ControlFlow::WaitUntil(wake_at));
        } else {
            self.next_anim_redraw = None;
            if let Some(soonest) = toast_due {
                event_loop.set_control_flow(ControlFlow::WaitUntil(soonest));
            } else {
                event_loop.set_control_flow(ControlFlow::Wait);
            }
        }
    }
}
