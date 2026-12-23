use directories::UserDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};

pub const CONFIG_VERSION: u32 = 2;

fn default_clip_volume() -> f32 {
    1.0
}

fn default_true() -> bool {
    true
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct ClipEntry {
    pub id: u64,
    pub name: String,
    pub path: PathBuf,
    pub converted_path: Option<PathBuf>,
    pub duration_ms: u64,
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

    pub fn is_trimmed(&self) -> bool {
        if self.duration_ms == 0 {
            return false;
        }
        let (s, e) = self.effective_trim_ms();
        s > 50 || e + 50 < self.duration_ms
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
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct GlobalHotkeys {
    pub pause_resume: Option<String>,
    pub stop_all: Option<String>,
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
            name: "Harmony Profile".into(),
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

    pub fn load_from_path(path: &Path) -> Self {
        let Ok(text) = fs::read_to_string(path) else {
            return Self::default();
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
            return cfg;
        }
        if let Ok(mut cfg) = ron::from_str::<Config>(&text) {
            cfg.version = CONFIG_VERSION;
            cfg.volume.0 = cfg.volume.0.clamp(0.0, 1.0);
            cfg.volume.1 = cfg.volume.1.clamp(0.0, 1.0);
            for clip in &mut cfg.clips {
                clip.sanitize();
            }
            let max_id = cfg.clips.iter().map(|c| c.id).max().unwrap_or(0);
            if cfg.next_clip_id <= max_id {
                cfg.next_clip_id = max_id + 1;
            }
            return cfg;
        }
        Self::default()
    }

    pub fn save_to_path(&self, path: &Path) -> std::io::Result<()> {
        write_atomic_ron(self, path)
    }

    pub fn save(&self) -> std::io::Result<()> {
        self.save_to_path(&config_path())
    }

    pub fn export_profile(&self, path: &Path, name: &str) -> std::io::Result<()> {
        let profile = ProfileExport {
            format_version: 1,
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
        let profile: ProfileExport = ron::from_str(&text)
            .map_err(|e| format!("Invalid Harmony profile format: {e}"))?;

        if replace {
            self.clips.clear();
            self.categories.clear();
            self.next_clip_id = 1;
            self.hotkeys = profile.hotkeys.clone();
        } else {
            if self.hotkeys.pause_resume.is_none() {
                self.hotkeys.pause_resume = profile.hotkeys.pause_resume;
            }
            if self.hotkeys.stop_all.is_none() {
                self.hotkeys.stop_all = profile.hotkeys.stop_all;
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
    base.join("Harmony")
}

pub fn config_path() -> PathBuf {
    app_data_dir().join("harmony.ron")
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
    fn test_v1_config_roundtrip() {
        let dir = unique_temp_dir("roundtrip");
        let path = dir.join("harmony.ron");
        let cfg = Config {
            version: CONFIG_VERSION,
            next_clip_id: 5,
            categories: vec!["Memes".into(), "SFX".into()],
            clips: vec![ClipEntry {
                id: 4,
                name: "Airhorn".into(),
                path: PathBuf::from("C:/sounds/airhorn.mp3"),
                converted_path: Some(PathBuf::from("C:/cache/airhorn.flac")),
                duration_ms: 4200,
                hotkey: Some("Ctrl+1".into()),
                volume: 1.25,
                trim_start_ms: 200,
                trim_end_ms: Some(3800),
                looped: true,
                category: "Memes".into(),
                favorite: true,
                color: Some([0, 180, 255]),
                icon: Some("horn".into()),
                waveform: vec![10, 50, 90, 40],
            }],
            volume: (0.75, 0.5),
            primary_device: Some("Speakers".into()),
            secondary_device: Some("CABLE Input".into()),
            muted: (false, true),
            hotkeys: GlobalHotkeys {
                pause_resume: Some("Ctrl+P".into()),
                stop_all: Some("Ctrl+S".into()),
            },
            settings: AppSettings {
                start_with_windows: true,
                start_minimized: true,
                close_to_tray: true,
                exclusive_play: true,
                check_updates_on_startup: false,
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
    fn test_v10_config_loads_with_v11_defaults() {
        let dir = unique_temp_dir("v10_compat");
        let path = dir.join("harmony.ron");
        let v10 = r#"(
            version: 1,
            next_clip_id: 2,
            clips: [
                (
                    id: 1,
                    name: "Ding",
                    path: "C:/sounds/ding.wav",
                    converted_path: None,
                    duration_ms: 1500,
                    hotkey: Some("F1"),
                ),
            ],
            volume: (0.8, 0.8),
            primary_device: None,
            secondary_device: None,
            muted: (false, false),
            hotkeys: (pause_resume: None, stop_all: None),
            settings: (
                start_with_windows: false,
                start_minimized: false,
                close_to_tray: true,
                ffmpeg_path: None,
                ytdlp_path: None,
            ),
        )"#;
        fs::write(&path, v10).unwrap();
        let loaded = Config::load_from_path(&path);
        assert_eq!(loaded.clips.len(), 1);
        assert!((loaded.clips[0].volume - 1.0).abs() < f32::EPSILON);
        assert_eq!(loaded.clips[0].trim_start_ms, 0);
        assert_eq!(loaded.clips[0].trim_end_ms, None);
        assert!(!loaded.clips[0].looped);
        assert!(!loaded.clips[0].favorite);
        assert!(loaded.settings.check_updates_on_startup);
        assert!(!loaded.settings.exclusive_play);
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
        assert!((loaded.volume.0 - 0.6).abs() < f32::EPSILON);
        assert!((loaded.volume.1 - 0.4).abs() < f32::EPSILON);
        assert_eq!(loaded.primary_device, None);
        assert_eq!(loaded.secondary_device, None);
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
            favorite: true,
            volume: 1.4,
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
        assert_eq!(dst.clips[0].id, 1);
        assert_eq!(dst.clips[1].id, 2);
        assert_eq!(dst.clips[1].name, "Intro");
        assert!(dst.all_categories().contains(&"Stream".to_string()));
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
        dst.clips.push(ClipEntry {
            id: 1,
            name: "Old".into(),
            ..ClipEntry::default()
        });
        let report = dst.import_profile(&profile_path, true).unwrap();
        assert_eq!(report.imported_clips, 1);
        assert_eq!(report.missing_files, 1);
        assert_eq!(dst.clips.len(), 1);
        assert_eq!(dst.clips[0].id, 1);
        assert_eq!(dst.clips[0].name, "Gone");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_atomic_save_overwrites_existing() {
        let dir = unique_temp_dir("overwrite");
        let path = dir.join("harmony.ron");
        let mut cfg = Config::default();
        cfg.save_to_path(&path).unwrap();
        cfg.volume = (0.3, 0.9);
        cfg.save_to_path(&path).unwrap();
        let loaded = Config::load_from_path(&path);
        assert!((loaded.volume.0 - 0.3).abs() < f32::EPSILON);
        assert!((loaded.volume.1 - 0.9).abs() < f32::EPSILON);
        assert!(!path.with_extension("ron.tmp").exists());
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

        let traversal = cache.join("..").join("user.mp3");
        assert!(!cleanup_cached_file(&cache, &traversal));
        assert!(outside.exists());

        let _ = fs::remove_dir_all(&dir);
    }
}
