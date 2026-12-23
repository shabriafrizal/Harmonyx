<p align="center">
  <img src="res/logo.png" />
</p>

<p align="center">A fast, low-idle-RAM software soundboard written in Rust</p>

## Features
- **Native dark studio GUI (`eframe`/`egui`)** with responsive card grid, search filter, inline clip rename, drag-and-drop file import, and reorder controls.
- **Dual output devices** (Primary + optional Secondary / Mic virtual cable) with independent volume and mute controls.
- **Low idle RAM:** lazy streaming audio via `rodio` (streams open only during playback and drop immediately when idle), event-driven GUI repainting (0 Hz idle), and working-set trimming when hidden to the system tray.
- **System tray & Windows startup:** optional **Start with Windows**, **Start minimized to tray** (`--minimized`), and **Close button hides to tray** right in Settings.
- **Global hotkeys (`RegisterHotKey`):** per-clip play, global Pause/Resume All, and global Stop All with click-to-record UI and duplicate-shortcut conflict detection.
- **Seeking:** interactive per-clip scrubber synchronized across both outputs while playing, paused, or stopped.
- **`ffmpeg` auto-conversion:** non-native formats (`m4a`, `opus`, `webm`, `mp4`, `mkv`, `aac`, `wma`, etc.) auto-convert in the background to seekable FLAC in `Documents/Harmony/cache/`.
- **`yt-dlp` / `youtube-dl` import:** download audio directly from a URL (`--no-playlist`) into `Documents/Harmony/downloads/`.

## Supported Platforms
| OS            | Support |
| ------------- |:-------:|
| Windows       | ✅ |
| Linux         | 🆗 |
| MacOS         | 🆗 |

✅ = Tested and working 🆗 = Untested (startup registry toggle & working-set trim are Windows-only)

## Supported Codecs
| Codec         | Playback | Duration | Seeking |
| ------------- |:--------:|:--------:|:-------:|
| WAV           | ✅ | ✅ | ✅ |
| MP3           | ✅ | ✅ | ✅ |
| FLAC          | ✅ | ✅ | ✅ |
| Vorbis (OGG)  | ✅ | ✅ | ✅ |

Additional audio/video formats are converted automatically via `ffmpeg` (auto-detected on `PATH` or configurable in Settings).

## 1.0 Roadmap
| Feature                | Completed |
| ---------------------- |:---------:|
| Play hotkey support    | ✅ |
| Pause hotkey support   | ✅ |
| Stop hotkey support    | ✅ |
| youtube-dl integration | ✅ |
| ffmpeg auto conversion | ✅ |
| Seeking in clip        | ✅ |

## Future Roadmap (1.1+)
| Feature                                          | Completed |
| ------------------------------------------------ |:---------:|
| Per-clip volume & trim (start/end range)         | ❌ |
| Categories / pages & clip favorites              | ❌ |
| Loop mode & exclusive-play (single vs overlap)   | ❌ |
| Waveform preview on the seek bar                 | ❌ |
| Custom clip colors & icons                       | ❌ |
| Soundboard profile export / import               | ❌ |
| One-click `ffmpeg` & `yt-dlp` installer helper   | ❌ |
| GitHub Releases auto-update checker              | ❌ |
| Linux & macOS CI release builds                  | ❌ |

## Mic Injection
To inject audio into your microphone for voice applications, select a virtual audio device as the **Secondary (Mic / Out 2)** output:
- https://vb-audio.com/Cable/
- https://jackaudio.org/

## Optional External Tools
Harmony works out of the box for WAV, MP3, FLAC, and OGG files. For extra features, install:
- **ffmpeg** (auto-conversion for `m4a`, `opus`, `webm`, `mp4`, etc.)
- **yt-dlp** (or `youtube-dl`) for URL importing

Paths are auto-detected from `PATH` or can be customized in **Settings → External Tools**.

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

Config, cache, and downloads are stored in `Documents/Harmony/`. Existing v0.1.4 `harmony.ron` files migrate automatically.
