use directories::UserDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};

pub const CONFIG_VERSION: u32 = 1;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct ClipEntry {
    pub id: u64,
    pub name: String,
    pub path: PathBuf,
    pub converted_path: Option<PathBuf>,
    pub duration_ms: u64,
    pub hotkey: Option<String>,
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
        }
    }
}

impl ClipEntry {
    pub fn playback_path(&self) -> &Path {
        self.converted_path.as_deref().unwrap_or(&self.path)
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
    pub ffmpeg_path: Option<String>,
    pub ytdlp_path: Option<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            start_with_windows: false,
            start_minimized: false,
            close_to_tray: true,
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

    pub fn load_from_path(path: &Path) -> Self {
        let Ok(text) = fs::read_to_string(path) else {
            return Self::default();
        };
        if let Ok(legacy) = ron::from_str::<LegacyConfig>(&text) {
            let mut cfg = Config {
                volume: (legacy.volume.0.clamp(0.0, 1.0), legacy.volume.1.clamp(0.0, 1.0)),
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
                    converted_path: None,
                    duration_ms: 0,
                    hotkey: None,
                });
            }
            return cfg;
        }
        if let Ok(mut cfg) = ron::from_str::<Config>(&text) {
            cfg.volume.0 = cfg.volume.0.clamp(0.0, 1.0);
            cfg.volume.1 = cfg.volume.1.clamp(0.0, 1.0);
            let max_id = cfg.clips.iter().map(|c| c.id).max().unwrap_or(0);
            if cfg.next_clip_id <= max_id {
                cfg.next_clip_id = max_id + 1;
            }
            return cfg;
        }
        Self::default()
    }

    pub fn save_to_path(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let pretty = ron::ser::PrettyConfig::new()
            .depth_limit(4)
            .separate_tuple_members(true);
        let serialized = ron::ser::to_string_pretty(self, pretty)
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

    pub fn save(&self) -> std::io::Result<()> {
        self.save_to_path(&config_path())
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
            clips: vec![ClipEntry {
                id: 4,
                name: "Airhorn".into(),
                path: PathBuf::from("C:/sounds/airhorn.mp3"),
                converted_path: Some(PathBuf::from("C:/cache/airhorn.flac")),
                duration_ms: 4200,
                hotkey: Some("Ctrl+1".into()),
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
        assert_eq!(loaded.clips[0].name, "boom.wav");
        assert_eq!(loaded.clips[1].id, 2);
        assert_eq!(loaded.next_clip_id, 3);
        assert!((loaded.volume.0 - 0.6).abs() < f32::EPSILON);
        assert!((loaded.volume.1 - 0.4).abs() < f32::EPSILON);
        assert_eq!(loaded.primary_device, None);
        assert_eq!(loaded.secondary_device, None);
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
