use std::path::Path;

#[cfg(windows)]
const RUN_KEY_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(windows)]
const RUN_VALUE_NAME: &str = "Harmonyx";
#[cfg(windows)]
const LEGACY_RUN_VALUE_NAME: &str = "Harmony";

pub fn format_startup_command(exe_path: &Path, start_minimized: bool) -> String {
    if start_minimized {
        format!("\"{}\" --minimized", exe_path.display())
    } else {
        format!("\"{}\"", exe_path.display())
    }
}

#[cfg(windows)]
pub fn set_startup_enabled(enabled: bool, start_minimized: bool) -> Result<(), String> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu
        .create_subkey(RUN_KEY_PATH)
        .map_err(|e| format!("Could not open Windows startup registry key: {e}"))?;

    if enabled {
        let exe = std::env::current_exe()
            .map_err(|e| format!("Could not resolve Harmonyx executable path: {e}"))?;
        let cmd = format_startup_command(&exe, start_minimized);
        key.set_value(RUN_VALUE_NAME, &cmd)
            .map_err(|e| format!("Could not write startup entry: {e}"))?;
        // Remove legacy Harmony startup key so it does not launch alongside Harmonyx.
        let _ = key.delete_value(LEGACY_RUN_VALUE_NAME);
    } else {
        match key.delete_value(RUN_VALUE_NAME) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("Could not remove startup entry: {e}")),
        }
        let _ = key.delete_value(LEGACY_RUN_VALUE_NAME);
    }
    Ok(())
}

#[cfg(windows)]
#[allow(dead_code)]
pub fn is_startup_enabled() -> bool {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN_KEY_PATH)
        .and_then(|k| k.get_value::<String, _>(RUN_VALUE_NAME))
        .is_ok()
}

/// Hints Windows to page out unused working-set memory when hidden to the tray.
#[cfg(windows)]
pub fn trim_working_set() {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
    unsafe {
        SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

#[cfg(not(windows))]
pub fn set_startup_enabled(_enabled: bool, _start_minimized: bool) -> Result<(), String> {
    Err("Windows startup toggle is only supported on Windows.".into())
}

#[cfg(not(windows))]
#[allow(dead_code)]
pub fn is_startup_enabled() -> bool {
    false
}

#[cfg(not(windows))]
pub fn trim_working_set() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_startup_command_with_and_without_minimized() {
        let exe = Path::new(r"C:\Program Files\Harmonyx\harmonyx.exe");
        assert_eq!(
            format_startup_command(exe, false),
            r#""C:\Program Files\Harmonyx\harmonyx.exe""#
        );
        assert_eq!(
            format_startup_command(exe, true),
            r#""C:\Program Files\Harmonyx\harmonyx.exe" --minimized"#
        );
    }
}
