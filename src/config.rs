use directories::UserDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};

pub const CONFIG_VERSION: u32 = 3;

fn default_clip_volume() -> f32 {
    1.0
}

fn default_true() -> bool {
    true
}

fn default_theme_id() -> String {
    "neutral-dark".to_string()
}

fn push_unique_hotkey(list: &mut Vec<String>, spec: &str) {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return;
    }
    if !list.iter().any(|s| s.eq_ignore_ascii_case(trimmed)) {
        list.push(trimmed.to_string());
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct ClipEntry {
    pub id: u64,
    pub name: String,
    pub path: PathBuf,
    pub converted_path: Option<PathBuf>,
    pub duration_ms: u64,
    /// Multi-hotkey combinations bound to this clip (replaces legacy single `hotkey`).
    pub hotkeys: Vec<String>,
    /// Legacy v1.0/v1.1 single-hotkey field kept strictly for transparent migration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hotkey: Option<String>,
    #[serde(default = "default_clip_volume")]
    pub volume: f32,
    pub trim_start_ms: u64,
    pub trim_end_ms: Option<u64>,
    pub looped: bool,
    pub category: String,
    pub favorite: bool,
    pub color: Option<[u8; 3]>,
    pub icon: Option<String>,
    pub waveform: Vec<u8>,
}

impl Default for ClipEntry {
    fn default() -> Self {
        Self {
            id: 0,
            name: String::new(),
            path: PathBuf::new(),
            converted_path: None,
            duration_ms: 0,
            hotkeys: Vec::new(),
            hotkey: None,
            volume: 1.0,
            trim_start_ms: 0,
            trim_end_ms: None,
            looped: false,
            category: String::new(),
            favorite: false,
            color: None,
            icon: None,
            waveform: Vec::new(),
        }
    }
}

impl ClipEntry {
    pub fn playback_path(&self) -> &Path {
        self.converted_path.as_deref().unwrap_or(&self.path)
    }

    pub fn effective_trim_ms(&self) -> (u64, u64) {
        let start = self.trim_start_ms.min(self.duration_ms);
        let end = self
            .trim_end_ms
            .unwrap_or(self.duration_ms)
            .clamp(start, self.duration_ms);
        (start, end)
    }

    pub fn add_hotkey(&mut self, spec: &str) -> bool {
        let trimmed = spec.trim();
        if trimmed.is_empty() || self.hotkeys.iter().any(|s| s.eq_ignore_ascii_case(trimmed)) {
            return false;
        }
        self.hotkeys.push(trimmed.to_string());
        true
    }

    pub fn remove_hotkey(&mut self, index: usize) {
        if index < self.hotkeys.len() {
            self.hotkeys.remove(index);
        }
    }

    pub fn sanitize(&mut self) {
        self.volume = self.volume.clamp(0.0, 2.0);
        if self.duration_ms > 0 {
            let (s, _e) = self.effective_trim_ms();
            self.trim_start_ms = s;
            if let Some(end) = self.trim_end_ms {
                self.trim_end_ms = Some(end.clamp(s, self.duration_ms));
            }
        }
        if let Some(old) = self.hotkey.take() {
            push_unique_hotkey(&mut self.hotkeys, &old);
        }
        let mut deduped = Vec::with_capacity(self.hotkeys.len());
        for hk in &self.hotkeys {
            push_unique_hotkey(&mut deduped, hk);
        }
        self.hotkeys = deduped;
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct GlobalHotkeys {
    pub pause_resume_keys: Vec<String>,
    pub stop_all_keys: Vec<String>,
    /// Legacy v1.0/v1.1 fields kept strictly for transparent migration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pause_resume: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_all: Option<String>,
}

impl GlobalHotkeys {
    pub fn sanitize(&mut self) {
        if let Some(old) = self.pause_resume.take() {
            push_unique_hotkey(&mut self.pause_resume_keys, &old);
        }
        if let Some(old) = self.stop_all.take() {
            push_unique_hotkey(&mut self.stop_all_keys, &old);
        }
        let mut pr = Vec::with_capacity(self.pause_resume_keys.len());
        for k in &self.pause_resume_keys {
            push_unique_hotkey(&mut pr, k);
        }
        self.pause_resume_keys = pr;

        let mut st = Vec::with_capacity(self.stop_all_keys.len());
        for k in &self.stop_all_keys {
            push_unique_hotkey(&mut st, k);
        }
        self.stop_all_keys = st;
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct AppSettings {
    pub start_with_windows: bool,
    pub start_minimized: bool,
    pub close_to_tray: bool,
    pub exclusive_play: bool,
    #[serde(default = "default_true")]
    pub check_updates_on_startup: bool,
    #[serde(default = "default_theme_id")]
    pub theme: String,
    pub ffmpeg_path: Option<String>,
    pub ytdlp_path: Option<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            start_with_windows: false,
            start_minimized: false,
            close_to_tray: true,
            exclusive_play: false,
            check_updates_on_startup: true,
            theme: default_theme_id(),
            ffmpeg_path: None,
            ytdlp_path: None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Config {
    pub version: u32,
    pub next_clip_id: u64,
    pub categories: Vec<String>,
    pub clips: Vec<ClipEntry>,
    pub volume: (f32, f32),
    pub primary_device: Option<String>,
    pub secondary_device: Option<String>,
    pub muted: (bool, bool),
    pub hotkeys: GlobalHotkeys,
    pub settings: AppSettings,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            next_clip_id: 1,
            categories: Vec::new(),
            clips: Vec::new(),
            volume: (0.8, 0.8),
            primary_device: None,
            secondary_device: None,
            muted: (false, false),
            hotkeys: GlobalHotkeys::default(),
            settings: AppSettings::default(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct ProfileExport {
    pub format_version: u32,
    pub name: String,
    pub categories: Vec<String>,
    pub clips: Vec<ClipEntry>,
    pub hotkeys: GlobalHotkeys,
}

impl Default for ProfileExport {
    fn default() -> Self {
        Self {
            format_version: 1,
            name: "Harmonyx Profile".into(),
            categories: Vec::new(),
            clips: Vec::new(),
            hotkeys: GlobalHotkeys::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProfileImportReport {
    pub imported_clips: usize,
    pub missing_files: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LegacyClip {
    path: PathBuf,
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LegacyConfig {
    clips: Vec<LegacyClip>,
    volume: (f32, f32),
    #[allow(dead_code)]
    device: (usize, usize),
}

fn push_unique_category(list: &mut Vec<String>, cat: &str) {
    let trimmed = cat.trim();
    if trimmed.is_empty() {
        return;
    }
    if !list.iter().any(|c| c.eq_ignore_ascii_case(trimmed)) {
        list.push(trimmed.to_string());
    }
}

fn write_atomic_ron<T: Serialize>(value: &T, path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let pretty = ron::ser::PrettyConfig::new()
        .depth_limit(4)
        .separate_tuple_members(true);
    let serialized = ron::ser::to_string_pretty(value, pretty)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;

    let tmp_path = path.with_extension("ron.tmp");
    {
        let mut file = fs::File::create(&tmp_path)?;
        file.write_all(serialized.as_bytes())?;
        file.flush()?;
        file.sync_all()?;
    }

    if let Err(err) = fs::rename(&tmp_path, path) {
        if path.exists() {
            fs::remove_file(path)?;
            fs::rename(&tmp_path, path)?;
        } else {
            return Err(err);
        }
    }
    Ok(())
}

impl Config {
    pub fn allocate_id(&mut self) -> u64 {
        let max_existing = self.clips.iter().map(|c| c.id).max().unwrap_or(0);
        if self.next_clip_id <= max_existing {
            self.next_clip_id = max_existing + 1;
        }
        let id = self.next_clip_id;
        self.next_clip_id += 1;
        id
    }

    pub fn all_categories(&self) -> Vec<String> {
        let mut list = Vec::new();
        for cat in &self.categories {
            push_unique_category(&mut list, cat);
        }
        for clip in &self.clips {
            push_unique_category(&mut list, &clip.category);
        }
        list
    }

    pub fn add_category(&mut self, name: &str) -> bool {
        let trimmed = name.trim();
        if trimmed.is_empty()
            || self
                .categories
                .iter()
                .any(|c| c.eq_ignore_ascii_case(trimmed))
        {
            return false;
        }
        self.categories.push(trimmed.to_string());
        true
    }

    pub fn remove_category(&mut self, name: &str) {
        self.categories.retain(|c| !c.eq_ignore_ascii_case(name));
        for clip in &mut self.clips {
            if clip.category.eq_ignore_ascii_case(name) {
                clip.category.clear();
            }
        }
    }

    pub fn reorder_clip(&mut self, dragged_id: u64, target_id: u64) -> bool {
        let (Some(from), Some(to)) = (
            self.clips.iter().position(|c| c.id == dragged_id),
            self.clips.iter().position(|c| c.id == target_id),
        ) else {
            return false;
        };
        if from == to {
            return false;
        }
        let item = self.clips.remove(from);
        self.clips.insert(to, item);
        true
    }

    pub fn load_with_fallback_checked(primary: &Path, legacy: &Path) -> (Self, Option<String>) {
        if primary.exists() {
            return Self::load_from_path_checked(primary);
        }
        if legacy.exists() {
            let (cfg, warn) = Self::load_from_path_checked(legacy);
            if warn.is_none() {
                let _ = cfg.save_to_path(primary);
            }
            return (cfg, warn);
        }
        (Self::default(), None)
    }

    #[cfg(test)]
    pub fn load_with_fallback(primary: &Path, legacy: &Path) -> Self {
        Self::load_with_fallback_checked(primary, legacy).0
    }

    pub fn load_or_migrate_with_warning() -> (Self, Option<String>) {
        Self::load_with_fallback_checked(&config_path(), &legacy_harmony_config_path())
    }

    pub fn load_from_path_checked(path: &Path) -> (Self, Option<String>) {
        if !path.exists() {
            return (Self::default(), None);
        }
        let text = match fs::read_to_string(path) {
            Ok(t) => t,
            Err(err) => {
                return (Self::default(), Some(format!("Could not read config: {err}")));
            }
        };
        if let Ok(legacy) = ron::from_str::<LegacyConfig>(&text) {
            let mut cfg = Config {
                volume: (
                    legacy.volume.0.clamp(0.0, 1.0),
                    legacy.volume.1.clamp(0.0, 1.0),
                ),
                primary_device: None,
                secondary_device: None,
                ..Config::default()
            };
            for clip in legacy.clips {
                let id = cfg.allocate_id();
                cfg.clips.push(ClipEntry {
                    id,
                    name: clip.name,
                    path: clip.path,
                    ..ClipEntry::default()
                });
            }
            return (cfg, None);
        }
        if let Ok(mut cfg) = ron::from_str::<Config>(&text) {
            cfg.version = CONFIG_VERSION;
            cfg.volume.0 = cfg.volume.0.clamp(0.0, 1.0);
            cfg.volume.1 = cfg.volume.1.clamp(0.0, 1.0);
            cfg.hotkeys.sanitize();
            for clip in &mut cfg.clips {
                clip.sanitize();
            }
            let max_id = cfg.clips.iter().map(|c| c.id).max().unwrap_or(0);
            if cfg.next_clip_id <= max_id {
                cfg.next_clip_id = max_id + 1;
            }
            return (cfg, None);
        }
        let bak = path.with_extension("ron.bak");
        let _ = fs::copy(path, &bak);
        let bak_name = bak
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("harmonyx.ron.bak");
        (
            Self::default(),
            Some(format!("Config was unreadable; backed up to {bak_name}")),
        )
    }

    #[cfg(test)]
    pub fn load_from_path(path: &Path) -> Self {
        Self::load_from_path_checked(path).0
    }

    pub fn save_to_path(&self, path: &Path) -> std::io::Result<()> {
        write_atomic_ron(self, path)
    }

    pub fn save(&self) -> std::io::Result<()> {
        self.save_to_path(&config_path())
    }

    pub fn export_profile(&self, path: &Path, name: &str) -> std::io::Result<()> {
        let profile = ProfileExport {
            format_version: 2,
            name: name.trim().to_string(),
            categories: self.all_categories(),
            clips: self.clips.clone(),
            hotkeys: self.hotkeys.clone(),
        };
        write_atomic_ron(&profile, path)
    }

    pub fn import_profile(
        &mut self,
        path: &Path,
        replace: bool,
    ) -> Result<ProfileImportReport, String> {
        let text = fs::read_to_string(path)
            .map_err(|e| format!("Could not read profile {}: {e}", path.display()))?;
        let mut profile: ProfileExport = ron::from_str(&text)
            .map_err(|e| format!("Invalid Harmonyx profile format: {e}"))?;
        profile.hotkeys.sanitize();

        if replace {
            self.clips.clear();
            self.categories.clear();
            self.next_clip_id = 1;
            self.hotkeys = profile.hotkeys.clone();
        } else {
            for k in &profile.hotkeys.pause_resume_keys {
                push_unique_hotkey(&mut self.hotkeys.pause_resume_keys, k);
            }
            for k in &profile.hotkeys.stop_all_keys {
                push_unique_hotkey(&mut self.hotkeys.stop_all_keys, k);
            }
        }

        for cat in &profile.categories {
            push_unique_category(&mut self.categories, cat);
        }

        let mut missing_files = 0usize;
        let imported_clips = profile.clips.len();
        for mut clip in profile.clips {
            clip.id = self.allocate_id();
            clip.sanitize();
            push_unique_category(&mut self.categories, &clip.category);
            if !clip.playback_path().is_file() {
                missing_files += 1;
            }
            self.clips.push(clip);
        }

        Ok(ProfileImportReport {
            imported_clips,
            missing_files,
        })
    }
}

pub fn app_data_dir() -> PathBuf {
    let base = UserDirs::new()
        .and_then(|dirs| dirs.document_dir().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("Harmonyx")
}

pub fn config_path() -> PathBuf {
    app_data_dir().join("harmonyx.ron")
}

pub fn legacy_harmony_config_path() -> PathBuf {
    let base = UserDirs::new()
        .and_then(|dirs| dirs.document_dir().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("Harmony").join("harmony.ron")
}

pub fn cache_dir() -> PathBuf {
    app_data_dir().join("cache")
}

pub fn downloads_dir() -> PathBuf {
    app_data_dir().join("downloads")
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// Deletes `path` only when it resolves inside `cache_root`. Never removes user files.
pub fn cleanup_cached_file(cache_root: &Path, path: &Path) -> bool {
    let (Ok(canon_root), Ok(canon_target)) = (fs::canonicalize(cache_root), fs::canonicalize(path))
    else {
        let norm_root = normalize_lexical(cache_root);
        let norm_target = normalize_lexical(path);
        if norm_target.starts_with(&norm_root) && norm_target.is_file() {
            return fs::remove_file(&norm_target).is_ok();
        }
        return false;
    };

    if canon_target.starts_with(&canon_root) && canon_target.is_file() {
        return fs::remove_file(&canon_target).is_ok();
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("harmony_cfg_test_{label}_{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn test_multiple_hotkeys_roundtrip() {
        let dir = unique_temp_dir("multi_hk");
        let path = dir.join("harmony.ron");
        let cfg = Config {
            version: CONFIG_VERSION,
            next_clip_id: 5,
            categories: vec!["Memes".into()],
            clips: vec![ClipEntry {
                id: 4,
                name: "Airhorn".into(),
                path: PathBuf::from("C:/sounds/airhorn.mp3"),
                hotkeys: vec!["Ctrl+Shift+1".into(), "Alt+Q+W".into(), "F13".into()],
                hotkey: None,
                volume: 1.25,
                trim_start_ms: 200,
                trim_end_ms: Some(3800),
                looped: true,
                category: "Memes".into(),
                favorite: true,
                color: Some([0, 180, 255]),
                icon: Some("horn".into()),
                waveform: vec![10, 50, 90, 40],
                converted_path: Some(PathBuf::from("C:/cache/airhorn.flac")),
                duration_ms: 4200,
            }],
            volume: (0.75, 0.5),
            primary_device: Some("Speakers".into()),
            secondary_device: Some("CABLE Input".into()),
            muted: (false, true),
            hotkeys: GlobalHotkeys {
                pause_resume_keys: vec!["Ctrl+Alt+P".into(), "F9".into()],
                stop_all_keys: vec!["Ctrl+Alt+S".into()],
                pause_resume: None,
                stop_all: None,
            },
            settings: AppSettings {
                start_with_windows: true,
                start_minimized: true,
                close_to_tray: true,
                exclusive_play: true,
                check_updates_on_startup: false,
                theme: "matcha".into(),
                ffmpeg_path: Some("C:/ffmpeg/bin/ffmpeg.exe".into()),
                ytdlp_path: None,
            },
        };
        cfg.save_to_path(&path).unwrap();
        let loaded = Config::load_from_path(&path);
        assert_eq!(loaded, cfg);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v11_single_hotkey_migrates_to_multi_hotkeys() {
        let dir = unique_temp_dir("v11_compat");
        let path = dir.join("harmony.ron");
        let v11 = r#"(
            version: 2,
            next_clip_id: 2,
            clips: [
                (
                    id: 1,
                    name: "Ding",
                    path: "C:/sounds/ding.wav",
                    duration_ms: 1500,
                    hotkey: Some("F1"),
                ),
            ],
            hotkeys: (
                pause_resume: Some("Ctrl+P"),
                stop_all: Some("Ctrl+S"),
            ),
        )"#;
        fs::write(&path, v11).unwrap();
        let loaded = Config::load_from_path(&path);
        assert_eq!(loaded.clips[0].hotkeys, vec!["F1".to_string()]);
        assert_eq!(loaded.clips[0].hotkey, None);
        assert_eq!(loaded.hotkeys.pause_resume_keys, vec!["Ctrl+P".to_string()]);
        assert_eq!(loaded.hotkeys.stop_all_keys, vec!["Ctrl+S".to_string()]);
        assert_eq!(loaded.settings.theme, "neutral-dark");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_legacy_v014_config_migration() {
        let dir = unique_temp_dir("legacy");
        let path = dir.join("harmony.ron");
        let legacy = r#"(
            clips: [
                (path: "C:/sounds/boom.wav", name: "boom.wav"),
                (path: "C:/sounds/clap.ogg", name: "clap.ogg"),
            ],
            volume: (0.6, 0.4),
            device: (0, 2),
        )"#;
        fs::write(&path, legacy).unwrap();
        let loaded = Config::load_from_path(&path);
        assert_eq!(loaded.clips.len(), 2);
        assert_eq!(loaded.clips[0].id, 1);
        assert!((loaded.clips[0].volume - 1.0).abs() < f32::EPSILON);
        assert_eq!(loaded.clips[1].id, 2);
        assert_eq!(loaded.next_clip_id, 3);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_profile_export_and_merge_import_remaps_ids() {
        let dir = unique_temp_dir("profile_merge");
        let profile_path = dir.join("pack.harmony.ron");
        let real_audio = dir.join("exists.wav");
        fs::write(&real_audio, b"fake").unwrap();

        let mut src = Config::default();
        src.add_category("Stream");
        src.clips.push(ClipEntry {
            id: 1,
            name: "Intro".into(),
            path: real_audio.clone(),
            category: "Stream".into(),
            hotkeys: vec!["Ctrl+1".into(), "F5".into()],
            ..ClipEntry::default()
        });
        src.export_profile(&profile_path, "Stream Pack").unwrap();

        let mut dst = Config::default();
        let existing_id = dst.allocate_id();
        dst.clips.push(ClipEntry {
            id: existing_id,
            name: "Existing".into(),
            path: real_audio,
            ..ClipEntry::default()
        });

        let report = dst.import_profile(&profile_path, false).unwrap();
        assert_eq!(report.imported_clips, 1);
        assert_eq!(report.missing_files, 0);
        assert_eq!(dst.clips.len(), 2);
        assert_eq!(dst.clips[1].id, 2);
        assert_eq!(dst.clips[1].hotkeys, vec!["Ctrl+1", "F5"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_profile_replace_import_counts_missing_files() {
        let dir = unique_temp_dir("profile_replace");
        let profile_path = dir.join("pack.harmony.ron");

        let mut src = Config::default();
        src.clips.push(ClipEntry {
            id: 9,
            name: "Gone".into(),
            path: dir.join("does_not_exist_xyz.wav"),
            ..ClipEntry::default()
        });
        src.export_profile(&profile_path, "Missing Pack").unwrap();

        let mut dst = Config::default();
        let report = dst.import_profile(&profile_path, true).unwrap();
        assert_eq!(report.imported_clips, 1);
        assert_eq!(report.missing_files, 1);
        assert_eq!(dst.clips[0].id, 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_cleanup_cached_file_ignores_outside_paths() {
        let dir = unique_temp_dir("cleanup");
        let cache = dir.join("cache");
        fs::create_dir_all(&cache).unwrap();
        let inside = cache.join("temp.flac");
        let outside = dir.join("user.mp3");
        fs::write(&inside, b"abc").unwrap();
        fs::write(&outside, b"xyz").unwrap();

        assert!(!cleanup_cached_file(&cache, &outside));
        assert!(outside.exists());
        assert!(cleanup_cached_file(&cache, &inside));
        assert!(!inside.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_migrate_from_legacy_harmony_config_path() {
        let dir = unique_temp_dir("rebrand_migrate");
        let legacy = dir.join("Harmony").join("harmony.ron");
        let primary = dir.join("Harmonyx").join("harmonyx.ron");
        let mut src = Config::default();
        src.clips.push(ClipEntry {
            id: 7,
            name: "Airhorn".into(),
            path: dir.join("airhorn.wav"),
            hotkeys: vec!["Shift+A".into()],
            ..ClipEntry::default()
        });
        src.save_to_path(&legacy).unwrap();

        let loaded = Config::load_with_fallback(&primary, &legacy);
        assert_eq!(loaded.clips.len(), 1);
        assert_eq!(loaded.clips[0].name, "Airhorn");
        assert!(primary.exists(), "migrated config should be written to new Harmonyx path");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_reorder_clip_forward_backward_and_noop() {
        let mut cfg = Config::default();
        for id in [1, 2, 3] {
            cfg.clips.push(ClipEntry {
                id,
                name: format!("c{id}"),
                ..ClipEntry::default()
            });
        }
        let ids = |c: &Config| c.clips.iter().map(|x| x.id).collect::<Vec<_>>();

        assert!(!cfg.reorder_clip(2, 2));
        assert!(!cfg.reorder_clip(99, 1));
        assert!(!cfg.reorder_clip(1, 99));
        assert_eq!(ids(&cfg), vec![1, 2, 3]);

        assert!(cfg.reorder_clip(1, 3));
        assert_eq!(ids(&cfg), vec![2, 3, 1]);

        assert!(cfg.reorder_clip(1, 2));
        assert_eq!(ids(&cfg), vec![1, 2, 3]);
    }

    #[test]
    fn test_corrupt_config_creates_backup_and_warns() {
        let dir = unique_temp_dir("corrupt_bak");
        let path = dir.join("harmonyx.ron");
        let bad = "{not valid ron!!";
        fs::write(&path, bad).unwrap();

        let (cfg, warn) = Config::load_from_path_checked(&path);
        assert!(warn.is_some());
        assert!(cfg.clips.is_empty());
        let bak = path.with_extension("ron.bak");
        assert!(bak.exists());
        assert_eq!(fs::read_to_string(&bak).unwrap(), bad);
        let _ = fs::remove_dir_all(&dir);
    }
}
