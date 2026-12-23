use std::time::Duration;

#[cfg(not(windows))]
use std::process::Command;

pub const GITHUB_REPO: &str = "shabriafrizal/Harmonyx";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub html_url: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateStatus {
    UpToDate { latest_tag: String },
    UpdateAvailable(ReleaseInfo),
}

pub fn parse_semver(tag: &str) -> Option<(u64, u64, u64)> {
    let trimmed = tag.trim();
    let no_v = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    let core = no_v.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

pub fn is_newer_version(current: &str, latest_tag: &str) -> bool {
    match (parse_semver(current), parse_semver(latest_tag)) {
        (Some(cur), Some(lat)) => lat > cur,
        _ => false,
    }
}

pub fn parse_github_release_json(body: &str) -> Result<ReleaseInfo, String> {
    let val: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("Invalid GitHub API JSON: {e}"))?;
    let tag_name = val
        .get("tag_name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "GitHub release response is missing tag_name.".to_string())?
        .to_string();
    let html_url = val
        .get("html_url")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| s.starts_with("https://github.com/"))
        .ok_or_else(|| "GitHub release URL is missing or invalid.".to_string())?
        .to_string();
    let name = val
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&tag_name)
        .to_string();
    Ok(ReleaseInfo {
        tag_name,
        html_url,
        name,
    })
}

pub fn check_latest_release(repo: &str, current_version: &str) -> Result<UpdateStatus, String> {
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(8))
        .build();
    let resp = agent
        .get(&url)
        .set("User-Agent", &format!("Harmonyx/{current_version}"))
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("Update check failed: {e}"))?;
    let body = resp
        .into_string()
        .map_err(|e| format!("Failed reading update response: {e}"))?;
    let info = parse_github_release_json(&body)?;
    if is_newer_version(current_version, &info.tag_name) {
        Ok(UpdateStatus::UpdateAvailable(info))
    } else {
        Ok(UpdateStatus::UpToDate {
            latest_tag: info.tag_name,
        })
    }
}

pub fn open_release_url(url: &str) -> Result<(), String> {
    if !url.starts_with("https://github.com/") {
        return Err("Refusing to open unexpected URL.".into());
    }
    #[cfg(windows)]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let verb: Vec<u16> = OsStr::new("open").encode_wide().chain(Some(0)).collect();
        let target: Vec<u16> = OsStr::new(url).encode_wide().chain(Some(0)).collect();
        // Use native ShellExecuteW directly instead of spawning cmd.exe.
        let result = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                target.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        };
        if (result as isize) <= 32 {
            return Err("Could not open browser for the release URL.".into());
        }
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(url)
            .spawn()
            .map_err(|e| format!("Could not open browser: {e}"))?;
        Ok(())
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map_err(|e| format!("Could not open browser: {e}"))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_semver() {
        assert_eq!(parse_semver("1.0.0"), Some((1, 0, 0)));
        assert_eq!(parse_semver("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_semver("V2.4"), Some((2, 4, 0)));
        assert_eq!(parse_semver("v1.2.3-beta.1"), Some((1, 2, 3)));
        assert_eq!(parse_semver("invalid"), None);
        assert_eq!(parse_semver("1.2.3.4"), None);
    }

    #[test]
    fn test_is_newer_version() {
        assert!(is_newer_version("1.0.0", "v1.0.1"));
        assert!(is_newer_version("1.0.0", "v1.1.0"));
        assert!(is_newer_version("1.9.9", "v2.0.0"));
        assert!(!is_newer_version("1.1.0", "v1.1.0"));
        assert!(!is_newer_version("1.2.0", "v1.1.9"));
        assert!(!is_newer_version("1.0.0", "bad-tag"));
    }

    #[test]
    fn test_parse_github_release_json_valid_and_rejects_bad_url() {
        let valid = r#"{
            "tag_name": "v1.2.0",
            "name": "Harmonyx v1.2.0",
            "html_url": "https://github.com/shabriafrizal/Harmonyx/releases/tag/v1.2.0"
        }"#;
        let info = parse_github_release_json(valid).unwrap();
        assert_eq!(info.tag_name, "v1.2.0");
        assert_eq!(info.name, "Harmonyx v1.2.0");

        let bad_url = r#"{
            "tag_name": "v1.2.0",
            "html_url": "https://evil.example.com/download"
        }"#;
        assert!(parse_github_release_json(bad_url).is_err());
    }
}
