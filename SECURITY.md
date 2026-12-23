# Security & Windows Trust

Harmonyx is designed to be transparent, minimal, and free of behaviors that trigger antivirus heuristics:

- **No keyboard hooks / non-blocking input:** On Windows, global hotkeys use passive Win32 Raw Input (`RIDEV_INPUTSINK` on an `HWND_MESSAGE` window) — Harmonyx never installs a `SetWindowsHookEx` hook, never blocks or swallows your keystrokes, and ignores keystrokes except to match your configured soundboard shortcuts (or while the **Record Hotkey** modal is explicitly open).
- **No hidden shell spawning for URLs:** Opening a GitHub release link uses native Win32 `ShellExecuteW` directly (never `cmd.exe /C start`).
- **Standard least-privilege manifest:** [app.manifest](app.manifest) declares `requestedExecutionLevel level="asInvoker"` (never requests Administrator), Windows 10/11 compatibility, and `PerMonitorV2` DPI awareness.
- **Explicit user consent:** Auto-start with Windows (`HKCU\...\Run\Harmonyx`) is **off by default**. Installing `ffmpeg` (`Gyan.FFmpeg`) and `yt-dlp` (`yt-dlp.yt-dlp`) only runs when you explicitly click **Install**, strictly using `--source winget`.
- **Safe input handling:** URL downloads validate `http://`/`https://` schemes and pass `--` before the URL to prevent option injection; update links are restricted to `https://github.com/`. Cache cleanup only removes files strictly inside `Documents/Harmonyx/cache/`.
- **No telemetry:** The only outbound network request is the optional GitHub Releases update check (`api.github.com`), which you can disable in Settings.
- **Verifiable releases:** Every tagged GitHub Release ships with `SHA256SUMS.txt` and GitHub SLSA build provenance attestations (verify with `gh attestation verify <file> --repo shabriafrizal/Harmonyx`).

## Why Windows SmartScreen May Still Show "Unknown Publisher"

Code hardening eliminates suspicious *behavior*, **not** Windows SmartScreen reputation prompts for newly published open-source `.exe` files without an Authenticode signature. Removing the "Unknown publisher" warning completely requires signing `Harmonyx.exe` with a trusted code-signing certificate (e.g., **Azure Trusted Signing**, **SignPath.io** free for OSS, or an OV/EV certificate).

### Enabling Automatic Authenticode Signing in CI

[`.github/workflows/release.yml`](.github/workflows/release.yml) already supports automatic signing if you add these repository secrets in **GitHub → Settings → Secrets and variables → Actions**:
- `WINDOWS_CERT_PFX_BASE64`: base64-encoded `.pfx` code-signing certificate
- `WINDOWS_CERT_PASSWORD`: password for the `.pfx` file

If those secrets are absent, CI builds cleanly without signing and still attaches `SHA256SUMS.txt` and SLSA build provenance.
