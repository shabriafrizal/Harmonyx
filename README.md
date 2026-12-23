<p align="center">
  <img src="res/logo.png" />
</p>

<p align="center">A fast, low-idle-RAM software soundboard written in Rust</p>

## Features
- **Astryx-inspired semantic UI (`eframe`/`egui`):** clean left sidebar navigation rail, spacious sound cards, search across titles & shortcuts, inline clip rename, drag-and-drop import, and **5 switchable themes** (`Neutral Dark`, `Neutral Light`, `Gothic`, `Matcha`, `Warm Stone`).
- **Waveform seek bar & clip customization:** interactive 48-bin waveform preview with hover timestamp, trim start/end markers, per-clip volume (0–200%), loop toggle, 8 accent colors, and 9 vector icons.
- **Categories, favorites & profiles:** organize clips into custom category tabs and Favorites, and export/import soundboard profiles (merge or replace).
- **Dual output devices** (Speakers + optional Mic / Virtual Cable) with independent volume/mute controls and **Single vs. Overlap** playback mode.
- **Low idle RAM:** lazy streaming audio via `rodio` (streams open only during playback and drop immediately when idle), event-driven GUI repainting (0 Hz idle), and working-set trimming when hidden to the system tray.
- **System tray & Windows startup:** optional **Start with Windows**, **Start minimized to tray** (`--minimized`), and **Close button hides to tray** right in Settings.
- **Non-blocking multi-key hotkeys (Windows Raw Input):** passive `RIDEV_INPUTSINK` listener **never blocks or swallows your typing**, supports arbitrary 1–4 key combinations (e.g. `Ctrl+Shift+1`, `Alt+Q+W`, `Numpad5`, `F13`), **multiple bindings per clip/global action**, stuck-key pruning, and a live key-recording modal.
- **`ffmpeg` auto-conversion & `yt-dlp` import:** non-native formats (`m4a`, `opus`, `webm`, `mp4`, `mkv`, `aac`, `wma`, etc.) auto-convert to seekable FLAC; download audio from URLs (`--no-playlist`); one-click installer via `winget` in Settings.
- **Auto-update checker:** checks GitHub Releases on startup or on demand from Settings.

## Supported Platforms
| OS            | Support |
| ------------- |:-------:|
| Windows       | ✅ |
| Linux         | 🆗 |
| MacOS         | 🆗 |

✅ = Tested and working 🆗 = Built in CI (startup registry toggle, working-set trim & `winget` installer are Windows-only)

## Supported Codecs
| Codec         | Playback | Duration | Seeking |
| ------------- |:--------:|:--------:|:-------:|
| WAV           | ✅ | ✅ | ✅ |
| MP3           | ✅ | ✅ | ✅ |
| FLAC          | ✅ | ✅ | ✅ |
| Vorbis (OGG)  | ✅ | ✅ | ✅ |

Additional audio/video formats are converted automatically via `ffmpeg` (auto-detected on `PATH`, installable via one click on Windows, or configurable in Settings).

## 1.0 Roadmap
| Feature                | Completed |
| ---------------------- |:---------:|
| Play hotkey support    | ✅ |
| Pause hotkey support   | ✅ |
| Stop hotkey support    | ✅ |
| youtube-dl integration | ✅ |
| ffmpeg auto conversion | ✅ |
| Seeking in clip        | ✅ |

## 1.1 Roadmap
| Feature                                          | Completed |
| ------------------------------------------------ |:---------:|
| Per-clip volume & trim (start/end range)         | ✅ |
| Categories / pages & clip favorites              | ✅ |
| Loop mode & exclusive-play (single vs overlap)   | ✅ |
| Waveform preview on the seek bar                 | ✅ |
| Custom clip colors & icons                       | ✅ |
| Soundboard profile export / import               | ✅ |
| One-click `ffmpeg` & `yt-dlp` installer helper   | ✅ |
| GitHub Releases auto-update checker              | ✅ |
| Linux & macOS CI release builds                  | ✅ |

## Mic Injection
To inject audio into your microphone for voice applications, select a virtual audio device as the **Secondary (Mic / Out 2)** output:
- https://vb-audio.com/Cable/
- https://jackaudio.org/

## Optional External Tools
Harmony works out of the box for WAV, MP3, FLAC, and OGG files. For extra features, install:
- **ffmpeg** (auto-conversion for `m4a`, `opus`, `webm`, `mp4`, etc.)
- **yt-dlp** (or `youtube-dl`) for URL importing

On Windows, click **Install Tools** in the top bar (or **Install Both** inside **Settings → External Tools**) to install official packages via Microsoft WinGet (`--source winget`), or set custom binary paths manually.

## Security & Windows Trust
Harmony uses native `RegisterHotKey` (no keyboard hooks), native `ShellExecuteW` (no `cmd.exe` spawning), an `asInvoker` Windows manifest with full PE metadata, `SHA256SUMS.txt`, and GitHub SLSA build provenance. See [SECURITY.md](SECURITY.md) for details and optional Authenticode signing setup to remove SmartScreen "Unknown publisher" warnings.

## Building & Testing
Requires stable Rust (2021 edition — no nightly toolchain required):

```shell
cargo test
cargo build --release
```

Pass `--minimized` to launch straight into the system tray:

```shell
target\release\harmony.exe --minimized
```

Config, cache, and downloads are stored in `Documents/Harmony/`. Existing v0.1.4 and v1.0 `harmony.ron` files migrate automatically.
