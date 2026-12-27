use std::collections::hash_map::DefaultHasher;
use std::ffi::OsString;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const NATIVE_EXTENSIONS: &[&str] = &["wav", "mp3", "flac", "ogg"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExternalTool {
    Ffmpeg,
    Ytdlp,
}

impl ExternalTool {
    pub fn display_name(self) -> &'static str {
        match self {
            ExternalTool::Ffmpeg => "ffmpeg",
            ExternalTool::Ytdlp => "yt-dlp",
        }
    }
}

pub fn install_tool_command(tool: ExternalTool) -> (&'static str, Vec<&'static str>) {
    match tool {
        ExternalTool::Ffmpeg => (
            "winget",
            vec![
                "install",
                "--id",
                "Gyan.FFmpeg",
                "--source",
                "winget",
                "-e",
                "--accept-package-agreements",
                "--accept-source-agreements",
            ],
        ),
        ExternalTool::Ytdlp => (
            "winget",
            vec![
                "install",
                "--id",
                "yt-dlp.yt-dlp",
                "--source",
                "winget",
                "-e",
                "--accept-package-agreements",
                "--accept-source-agreements",
            ],
        ),
    }
}

pub fn install_external_tools(tools: &[ExternalTool]) -> Result<String, String> {
    if tools.is_empty() {
        return Ok("All requested tools are already installed.".into());
    }
    let mut ok_msgs = Vec::new();
    let mut err_msgs = Vec::new();
    for &tool in tools {
        match install_external_tool(tool) {
            Ok(msg) => ok_msgs.push(msg),
            Err(err) => err_msgs.push(err),
        }
    }
    if err_msgs.is_empty() {
        Ok(ok_msgs.join(" "))
    } else if ok_msgs.is_empty() {
        Err(err_msgs.join(" | "))
    } else {
        Err(format!("{} | {}", ok_msgs.join(" "), err_msgs.join(" | ")))
    }
}

pub fn is_native_format(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| {
            let lower = ext.to_ascii_lowercase();
            NATIVE_EXTENSIONS.contains(&lower.as_str())
        })
        .unwrap_or(false)
}

#[cfg(windows)]
fn extra_windows_search_dirs() -> Vec<PathBuf> {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;

    let mut dirs = Vec::new();
    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(PathBuf::from(local_app_data).join(r"Microsoft\WinGet\Links"));
    }
    if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey("Environment") {
        if let Ok(p) = key.get_value::<String, _>("Path") {
            dirs.extend(std::env::split_paths(&p));
        }
    }
    if let Ok(key) = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment")
    {
        if let Ok(p) = key.get_value::<String, _>("Path") {
            dirs.extend(std::env::split_paths(&p));
        }
    }
    dirs
}

#[cfg(not(windows))]
fn extra_windows_search_dirs() -> Vec<PathBuf> {
    Vec::new()
}

pub fn find_binary(override_path: Option<&str>, names: &[&str]) -> Option<PathBuf> {
    if let Some(custom) = override_path.map(str::trim).filter(|s| !s.is_empty()) {
        let p = PathBuf::from(custom);
        if p.is_file() {
            return Some(p);
        }
    }

    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
    {
        dirs.push(dir);
    }
    if let Some(pv) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&pv));
    }
    dirs.extend(extra_windows_search_dirs());

    for name in names {
        let candidates: Vec<String> =
            if cfg!(windows) && !name.to_ascii_lowercase().ends_with(".exe") {
                vec![format!("{name}.exe"), (*name).to_string()]
            } else {
                vec![(*name).to_string()]
            };

        for dir in &dirs {
            for cand in &candidates {
                let full = dir.join(cand);
                if full.is_file() {
                    return Some(full);
                }
            }
        }
    }

    None
}

#[cfg(windows)]
pub fn install_external_tool(tool: ExternalTool) -> Result<String, String> {
    let winget = find_binary(None, &["winget"])
        .ok_or_else(|| "winget not found. Install App Installer from Microsoft Store.".to_string())?;
    let (_cmd, raw_args) = install_tool_command(tool);
    let args: Vec<OsString> = raw_args.into_iter().map(OsString::from).collect();
    let out = run_hidden(&winget, &args)?;
    let code = out.status.code().unwrap_or(-1);
    // 0x8A15002B (-1978335189): package already installed / no applicable upgrade found.
    if out.status.success() || code == -1978335189 {
        let bin_names: &[&str] = match tool {
            ExternalTool::Ffmpeg => &["ffmpeg"],
            ExternalTool::Ytdlp => &["yt-dlp", "youtube-dl"],
        };
        if find_binary(None, bin_names).is_some() {
            Ok(format!("{} is installed and ready.", tool.display_name()))
        } else {
            Ok(format!(
                "{} installation finished. Click Re-check in Settings if not detected yet.",
                tool.display_name()
            ))
        }
    } else {
        Err(format!(
            "Failed to install {}: {}",
            tool.display_name(),
            snippet(if out.stderr.is_empty() {
                &out.stdout
            } else {
                &out.stderr
            })
        ))
    }
}

#[cfg(not(windows))]
pub fn install_external_tool(tool: ExternalTool) -> Result<String, String> {
    let hint = match tool {
        ExternalTool::Ffmpeg => "Install ffmpeg with your package manager (e.g. `brew install ffmpeg` or `sudo apt install ffmpeg`).",
        ExternalTool::Ytdlp => "Install yt-dlp with your package manager (e.g. `brew install yt-dlp` or `pip install yt-dlp`).",
    };
    Err(hint.to_string())
}

pub fn build_ffmpeg_convert_args(input: &Path, output: &Path) -> Vec<OsString> {
    vec![
        OsString::from("-y"),
        OsString::from("-i"),
        input.as_os_str().to_os_string(),
        OsString::from("-vn"),
        OsString::from("-c:a"),
        OsString::from("flac"),
        output.as_os_str().to_os_string(),
    ]
}

pub fn validate_download_url(url: &str) -> Result<String, String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err("Please enter a URL.".into());
    }
    if trimmed.starts_with('-') {
        return Err("Invalid URL: cannot start with '-'.".into());
    }
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .ok_or_else(|| "URL must start with http:// or https://".to_string())?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host.is_empty() || host.contains(char::is_whitespace) {
        return Err("URL is missing a valid host.".into());
    }
    Ok(trimmed.to_string())
}

pub fn build_ytdlp_args(
    url: &str,
    output_dir: &Path,
    ffmpeg_bin: Option<&Path>,
) -> Vec<OsString> {
    let template = output_dir.join("%(title).80s [%(id)s].%(ext)s");
    let mut args = vec![
        OsString::from("--no-playlist"),
        OsString::from("-x"),
        OsString::from("--audio-format"),
        OsString::from("flac"),
        OsString::from("--audio-quality"),
        OsString::from("0"),
        OsString::from("--print"),
        OsString::from("after_move:filepath"),
        OsString::from("-o"),
        template.as_os_str().to_os_string(),
    ];
    if let Some(ff) = ffmpeg_bin {
        args.push(OsString::from("--ffmpeg-location"));
        args.push(ff.as_os_str().to_os_string());
    }
    // Terminate option parsing so user-supplied URLs cannot be interpreted as flags.
    args.push(OsString::from("--"));
    args.push(OsString::from(url));
    args
}

fn cache_filename_for(input: &Path) -> String {
    let stem: String = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("clip")
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .take(48)
        .collect();
    let mut hasher = DefaultHasher::new();
    input.to_string_lossy().hash(&mut hasher);
    let hash = hasher.finish();
    format!("{stem}_{hash:016x}.flac")
}

fn snippet(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let trimmed = text.trim();
    let last_lines: Vec<&str> = trimmed.lines().rev().take(4).collect();
    let joined: String = last_lines.into_iter().rev().collect::<Vec<_>>().join(" | ");
    if joined.chars().count() > 240 {
        let head: String = joined.chars().take(240).collect();
        format!("{head}...")
    } else {
        joined
    }
}

fn run_hidden(bin: &Path, args: &[OsString]) -> Result<std::process::Output, String> {
    let mut cmd = Command::new(bin);
    cmd.args(args);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.output()
        .map_err(|e| format!("Failed to start {}: {e}", bin.display()))
}

pub fn convert_to_flac(
    input: &Path,
    cache_dir: &Path,
    ffmpeg_override: Option<&str>,
) -> Result<PathBuf, String> {
    let ffmpeg = find_binary(ffmpeg_override, &["ffmpeg"]).ok_or_else(|| {
        "ffmpeg not found. Click Install in Settings → External Tools to install it.".to_string()
    })?;

    fs::create_dir_all(cache_dir)
        .map_err(|e| format!("Could not create cache folder {}: {e}", cache_dir.display()))?;
    let output_path = cache_dir.join(cache_filename_for(input));
    let args = build_ffmpeg_convert_args(input, &output_path);
    let out = run_hidden(&ffmpeg, &args)?;
    if !out.status.success() {
        let _ = fs::remove_file(&output_path);
        return Err(format!(
            "ffmpeg conversion failed for {}: {}",
            input.display(),
            snippet(&out.stderr)
        ));
    }
    if !output_path.is_file() {
        return Err(format!(
            "ffmpeg exited cleanly but did not produce {}",
            output_path.display()
        ));
    }
    Ok(output_path)
}

pub fn download_from_url(
    url: &str,
    downloads_dir: &Path,
    ytdlp_override: Option<&str>,
    ffmpeg_override: Option<&str>,
) -> Result<(String, PathBuf), String> {
    let clean_url = validate_download_url(url)?;
    let bin = find_binary(ytdlp_override, &["yt-dlp", "youtube-dl"]).ok_or_else(|| {
        "yt-dlp / youtube-dl not found. Click Install in Settings → External Tools.".to_string()
    })?;
    let ffmpeg = find_binary(ffmpeg_override, &["ffmpeg"]);
    fs::create_dir_all(downloads_dir).map_err(|e| {
        format!(
            "Could not create downloads folder {}: {e}",
            downloads_dir.display()
        )
    })?;

    let args = build_ytdlp_args(&clean_url, downloads_dir, ffmpeg.as_deref());
    let out = run_hidden(&bin, &args)?;
    if !out.status.success() {
        return Err(format!(
            "Download failed: {}",
            snippet(if out.stderr.is_empty() {
                &out.stdout
            } else {
                &out.stderr
            })
        ));
    }

    let stdout = String::from_utf8_lossy(&out.stdout);
    let file_path = stdout
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .ok_or_else(|| {
            "Download completed but the output audio file path could not be detected.".to_string()
        })?;

    let display_name = file_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Downloaded clip")
        .to_string();
    Ok((display_name, file_path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn test_is_native_format() {
        assert!(is_native_format(Path::new("a.wav")));
        assert!(is_native_format(Path::new("B.MP3")));
        assert!(is_native_format(Path::new("c.flac")));
        assert!(is_native_format(Path::new("d.OGG")));
        assert!(!is_native_format(Path::new("e.m4a")));
        assert!(!is_native_format(Path::new("f.webm")));
        assert!(!is_native_format(Path::new("g.mp4")));
        assert!(!is_native_format(Path::new("noext")));
    }

    #[test]
    fn test_validate_download_url_accepts_http_https_and_rejects_flags_or_invalid() {
        assert_eq!(
            validate_download_url("  https://www.youtube.com/watch?v=dQw4w9WgXcQ ").unwrap(),
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ"
        );
        assert!(validate_download_url("http://example.com/clip").is_ok());
        assert!(validate_download_url("").is_err());
        assert!(validate_download_url("--exec calc").is_err());
        assert!(validate_download_url("file:///C:/secret.txt").is_err());
        assert!(validate_download_url("https://").is_err());
    }

    #[test]
    fn test_build_ffmpeg_convert_args() {
        let args = build_ffmpeg_convert_args(Path::new("in.webm"), Path::new("out.flac"));
        let strs: Vec<_> = args.iter().map(|s| s.to_string_lossy().to_string()).collect();
        assert_eq!(
            strs,
            vec!["-y", "-i", "in.webm", "-vn", "-c:a", "flac", "out.flac"]
        );
    }

    #[test]
    fn test_build_ytdlp_args_includes_no_playlist_and_separator() {
        let args = build_ytdlp_args(
            "https://youtu.be/abc",
            Path::new("C:/dl"),
            Some(Path::new("C:/ffmpeg.exe")),
        );
        let strs: Vec<_> = args.iter().map(|s| s.to_string_lossy().to_string()).collect();
        assert!(strs.contains(&"--no-playlist".to_string()));
        assert!(strs.contains(&"--ffmpeg-location".to_string()));
        let sep = strs.iter().position(|s| s == "--").unwrap();
        assert_eq!(strs[sep + 1], "https://youtu.be/abc");
    }

    #[test]
    fn test_install_tool_command_args() {
        let (cmd, args) = install_tool_command(ExternalTool::Ffmpeg);
        assert_eq!(cmd, "winget");
        assert!(args.contains(&"Gyan.FFmpeg"));
        assert!(args.contains(&"--source"));
        assert!(args.contains(&"winget"));
        let (cmd2, args2) = install_tool_command(ExternalTool::Ytdlp);
        assert_eq!(cmd2, "winget");
        assert!(args2.contains(&"yt-dlp.yt-dlp"));
        assert!(args2.contains(&"--source"));
        assert!(args2.contains(&"winget"));
    }

    #[test]
    fn test_find_binary_prefers_override_and_fallback_order() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("harmonyx_bin_test_{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        let fake_override = dir.join("custom_ffmpeg.exe");
        fs::write(&fake_override, b"").unwrap();

        let found = find_binary(fake_override.to_str(), &["nonexistent_harmonyx_tool_xyz"]);
        assert_eq!(found, Some(fake_override));

        let missing = find_binary(Some("C:/no/such/binary.exe"), &["nonexistent_harmonyx_tool_xyz"]);
        assert_eq!(missing, None);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_snippet_truncates_multibyte_utf8_without_panicking() {
        let accented = "é".repeat(300);
        let out_a = snippet(accented.as_bytes());
        assert!(out_a.ends_with("..."));
        assert_eq!(out_a.chars().count(), 240 + 3);

        let emoji = "🎵".repeat(300);
        let out_e = snippet(emoji.as_bytes());
        assert!(out_e.ends_with("..."));
        assert_eq!(out_e.chars().count(), 240 + 3);
    }
}
