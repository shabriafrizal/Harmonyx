use rodio::cpal::traits::{DeviceTrait, HostTrait};
use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink, Source};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, RwLock};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipStatus {
    Stopped,
    Playing,
    Paused,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipPlaybackState {
    pub status: ClipStatus,
    pub position: Duration,
    pub duration: Duration,
}

#[derive(Clone, Debug, Default)]
pub struct PlaybackSnapshot {
    pub clips: HashMap<u64, ClipPlaybackState>,
    pub any_playing: bool,
    pub any_paused: bool,
    pub active_count: usize,
    pub last_error: Option<String>,
}

enum AudioCommand {
    PlayOrRestart {
        clip_id: u64,
        path: PathBuf,
        duration: Duration,
    },
    TogglePlayPause {
        clip_id: u64,
        path: PathBuf,
        duration: Duration,
    },
    Restart {
        clip_id: u64,
        path: PathBuf,
        duration: Duration,
    },
    StopClip {
        clip_id: u64,
    },
    Seek {
        clip_id: u64,
        path: PathBuf,
        duration: Duration,
        target: Duration,
    },
    TogglePauseAll,
    StopAll,
    SetVolumes {
        primary: f32,
        secondary: f32,
        primary_muted: bool,
        secondary_muted: bool,
    },
    SetDevices {
        primary: Option<String>,
        secondary: Option<String>,
    },
    Shutdown,
}

struct ActiveClip {
    primary: Sink,
    secondary: Option<Sink>,
    path: PathBuf,
    duration: Duration,
    paused: bool,
    last_pos: Duration,
}

impl ActiveClip {
    fn is_finished(&self) -> bool {
        let primary_done = self.primary.empty();
        let secondary_done = self.secondary.as_ref().is_none_or(Sink::empty);
        primary_done && secondary_done
    }

    fn current_pos(&self) -> Duration {
        let pos = self.primary.get_pos();
        clamp_seek_position(pos, self.duration)
    }

    fn set_volumes(&self, primary_vol: f32, secondary_vol: f32) {
        self.primary.set_volume(primary_vol);
        if let Some(sec) = &self.secondary {
            sec.set_volume(secondary_vol);
        }
    }

    fn pause(&mut self) {
        self.last_pos = self.current_pos();
        self.primary.pause();
        if let Some(sec) = &self.secondary {
            sec.pause();
        }
        self.paused = true;
    }

    fn play(&mut self) {
        self.primary.play();
        if let Some(sec) = &self.secondary {
            sec.play();
        }
        self.paused = false;
    }

    fn stop(self) {
        self.primary.stop();
        if let Some(sec) = self.secondary {
            sec.stop();
        }
    }
}

struct WorkerState {
    primary_device: Option<String>,
    secondary_device: Option<String>,
    primary_volume: f32,
    secondary_volume: f32,
    primary_muted: bool,
    secondary_muted: bool,
    // Kept as Option so streams & OS audio buffers are completely freed whenever idle.
    primary_stream: Option<(OutputStream, OutputStreamHandle, String)>,
    secondary_stream: Option<(OutputStream, OutputStreamHandle, String)>,
    active_clips: HashMap<u64, ActiveClip>,
    last_error: Option<String>,
}

impl WorkerState {
    fn effective_volumes(&self) -> (f32, f32) {
        let p = if self.primary_muted {
            0.0
        } else {
            self.primary_volume.clamp(0.0, 1.0)
        };
        let s = if self.secondary_muted {
            0.0
        } else {
            self.secondary_volume.clamp(0.0, 1.0)
        };
        (p, s)
    }

    fn drop_streams(&mut self) {
        self.primary_stream = None;
        self.secondary_stream = None;
    }

    fn clear_all_and_release(&mut self) {
        for (_, clip) in self.active_clips.drain() {
            clip.stop();
        }
        self.drop_streams();
    }

    fn ensure_streams(&mut self) -> Result<(), String> {
        let host = rodio::cpal::default_host();

        if self.primary_stream.is_none() {
            let (device, resolved_name) = match &self.primary_device {
                Some(name) => find_device_by_name(&host, name)
                    .map(|d| (d, name.clone()))
                    .or_else(|| {
                        host.default_output_device().map(|d| {
                            let n = d.name().unwrap_or_else(|_| "Default".into());
                            (d, n)
                        })
                    })
                    .ok_or_else(|| "No audio output device available.".to_string())?,
                None => host
                    .default_output_device()
                    .map(|d| {
                        let n = d.name().unwrap_or_else(|_| "Default".into());
                        (d, n)
                    })
                    .ok_or_else(|| "No default audio output device available.".to_string())?,
            };
            let (stream, handle) = OutputStream::try_from_device(&device)
                .map_err(|e| format!("Failed to open primary audio device \"{resolved_name}\": {e}"))?;
            self.primary_stream = Some((stream, handle, resolved_name));
        }

        let primary_name = self
            .primary_stream
            .as_ref()
            .map(|(_, _, n)| n.clone())
            .unwrap_or_default();

        if let Some(sec_name) = self.secondary_device.clone() {
            // Avoid opening the same physical device twice and doubling audio output.
            if sec_name != primary_name && self.secondary_stream.is_none() {
                if let Some(device) = find_device_by_name(&host, &sec_name) {
                    match OutputStream::try_from_device(&device) {
                        Ok((stream, handle)) => {
                            self.secondary_stream = Some((stream, handle, sec_name));
                        }
                        Err(err) => {
                            self.last_error = Some(format!(
                                "Secondary device \"{sec_name}\" unavailable: {err}"
                            ));
                        }
                    }
                } else {
                    self.last_error =
                        Some(format!("Secondary device \"{sec_name}\" not found."));
                }
            } else if sec_name == primary_name {
                self.secondary_stream = None;
            }
        } else {
            self.secondary_stream = None;
        }

        Ok(())
    }

    fn open_clip(
        &mut self,
        path: &Path,
        duration: Duration,
        offset: Duration,
        start_paused: bool,
    ) -> Result<ActiveClip, String> {
        self.ensure_streams()?;
        let (p_vol, s_vol) = self.effective_volumes();
        let target = clamp_seek_position(offset, duration);

        let primary_handle = &self
            .primary_stream
            .as_ref()
            .ok_or_else(|| "Primary audio stream unavailable.".to_string())?
            .1;
        let primary = create_sink_at(primary_handle, path, target, p_vol, start_paused)?;

        let secondary = if let Some((_, sec_handle, _)) = &self.secondary_stream {
            match create_sink_at(sec_handle, path, target, s_vol, start_paused) {
                Ok(s) => Some(s),
                Err(err) => {
                    self.last_error = Some(format!("Secondary playback error: {err}"));
                    None
                }
            }
        } else {
            None
        };

        Ok(ActiveClip {
            primary,
            secondary,
            path: path.to_path_buf(),
            duration,
            paused: start_paused,
            last_pos: target,
        })
    }

    fn start_clip(
        &mut self,
        clip_id: u64,
        path: PathBuf,
        duration: Duration,
        offset: Duration,
        start_paused: bool,
    ) {
        if let Some(existing) = self.active_clips.remove(&clip_id) {
            existing.stop();
        }
        match self.open_clip(&path, duration, offset, start_paused) {
            Ok(clip) => {
                self.last_error = None;
                self.active_clips.insert(clip_id, clip);
            }
            Err(err) => {
                self.last_error = Some(err);
                if self.active_clips.is_empty() {
                    self.drop_streams();
                }
            }
        }
    }

    fn seek_clip(&mut self, clip_id: u64, path: PathBuf, duration: Duration, target: Duration) {
        let clamped = clamp_seek_position(target, duration);
        if let Some(clip) = self.active_clips.get_mut(&clip_id) {
            let mut ok = clip.primary.try_seek(clamped).is_ok();
            if ok {
                if let Some(sec) = &clip.secondary {
                    ok = sec.try_seek(clamped).is_ok();
                }
            }
            if ok {
                clip.last_pos = clamped;
                self.last_error = None;
                return;
            }
            // Fallback when the underlying decoder cannot seek in place.
            let was_paused = clip.paused;
            let clip_path = clip.path.clone();
            let clip_dur = clip.duration;
            self.start_clip(clip_id, clip_path, clip_dur, clamped, was_paused);
        } else {
            self.start_clip(clip_id, path, duration, clamped, false);
        }
    }

    fn reap_finished(&mut self) {
        let finished: Vec<u64> = self
            .active_clips
            .iter()
            .filter(|(_, clip)| clip.is_finished())
            .map(|(id, _)| *id)
            .collect();
        for id in finished {
            if let Some(clip) = self.active_clips.remove(&id) {
                clip.stop();
            }
        }
        if self.active_clips.is_empty() {
            self.drop_streams();
        }
    }

    fn handle_command(&mut self, cmd: AudioCommand) -> bool {
        match cmd {
            AudioCommand::PlayOrRestart {
                clip_id,
                path,
                duration,
            } => {
                if let Some(clip) = self.active_clips.get_mut(&clip_id) {
                    if clip.paused {
                        clip.play();
                        return true;
                    }
                }
                self.start_clip(clip_id, path, duration, Duration::ZERO, false);
            }
            AudioCommand::TogglePlayPause {
                clip_id,
                path,
                duration,
            } => {
                if let Some(clip) = self.active_clips.get_mut(&clip_id) {
                    if clip.paused {
                        clip.play();
                    } else {
                        clip.pause();
                    }
                } else {
                    self.start_clip(clip_id, path, duration, Duration::ZERO, false);
                }
            }
            AudioCommand::Restart {
                clip_id,
                path,
                duration,
            } => {
                self.start_clip(clip_id, path, duration, Duration::ZERO, false);
            }
            AudioCommand::StopClip { clip_id } => {
                if let Some(clip) = self.active_clips.remove(&clip_id) {
                    clip.stop();
                }
                if self.active_clips.is_empty() {
                    self.drop_streams();
                }
            }
            AudioCommand::Seek {
                clip_id,
                path,
                duration,
                target,
            } => {
                self.seek_clip(clip_id, path, duration, target);
            }
            AudioCommand::TogglePauseAll => {
                let any_playing = self.active_clips.values().any(|c| !c.paused);
                if any_playing {
                    for clip in self.active_clips.values_mut() {
                        if !clip.paused {
                            clip.pause();
                        }
                    }
                } else {
                    for clip in self.active_clips.values_mut() {
                        if clip.paused {
                            clip.play();
                        }
                    }
                }
            }
            AudioCommand::StopAll => {
                self.clear_all_and_release();
            }
            AudioCommand::SetVolumes {
                primary,
                secondary,
                primary_muted,
                secondary_muted,
            } => {
                self.primary_volume = primary.clamp(0.0, 1.0);
                self.secondary_volume = secondary.clamp(0.0, 1.0);
                self.primary_muted = primary_muted;
                self.secondary_muted = secondary_muted;
                let (p, s) = self.effective_volumes();
                for clip in self.active_clips.values() {
                    clip.set_volumes(p, s);
                }
            }
            AudioCommand::SetDevices { primary, secondary } => {
                self.primary_device = primary;
                self.secondary_device = secondary;
                self.clear_all_and_release();
            }
            AudioCommand::Shutdown => {
                self.clear_all_and_release();
                return false;
            }
        }
        true
    }

    fn write_snapshot(&self, snapshot: &Arc<RwLock<PlaybackSnapshot>>) {
        let mut clips = HashMap::with_capacity(self.active_clips.len());
        let mut any_playing = false;
        let mut any_paused = false;

        for (id, clip) in &self.active_clips {
            let status = if clip.paused {
                any_paused = true;
                ClipStatus::Paused
            } else {
                any_playing = true;
                ClipStatus::Playing
            };
            let pos = if clip.paused {
                clip.last_pos
            } else {
                clip.current_pos()
            };
            clips.insert(
                *id,
                ClipPlaybackState {
                    status,
                    position: pos,
                    duration: clip.duration,
                },
            );
        }

        if let Ok(mut guard) = snapshot.write() {
            guard.clips = clips;
            guard.any_playing = any_playing;
            guard.any_paused = any_paused;
            guard.active_count = self.active_clips.len();
            guard.last_error = self.last_error.clone();
        }
    }
}

fn find_device_by_name(host: &rodio::cpal::Host, target: &str) -> Option<rodio::cpal::Device> {
    host.output_devices()
        .ok()?
        .find(|d| d.name().ok().as_deref() == Some(target))
}

fn create_sink_at(
    handle: &OutputStreamHandle,
    path: &Path,
    offset: Duration,
    volume: f32,
    start_paused: bool,
) -> Result<Sink, String> {
    let file = File::open(path).map_err(|e| format!("Could not open {}: {e}", path.display()))?;
    let source = Decoder::new(BufReader::new(file))
        .map_err(|e| format!("Could not decode {}: {e}", path.display()))?;
    let sink = Sink::try_new(handle).map_err(|e| format!("Could not create audio sink: {e}"))?;
    sink.set_volume(volume);
    if start_paused {
        sink.pause();
    }
    sink.append(source);
    if offset > Duration::ZERO {
        let _ = sink.try_seek(offset);
    }
    if !start_paused {
        sink.play();
    }
    Ok(sink)
}

#[derive(Clone)]
pub struct AudioEngine {
    tx: Sender<AudioCommand>,
    snapshot: Arc<RwLock<PlaybackSnapshot>>,
}

impl AudioEngine {
    pub fn new(
        primary_device: Option<String>,
        secondary_device: Option<String>,
        volume: (f32, f32),
        muted: (bool, bool),
    ) -> Self {
        let (tx, rx) = mpsc::channel::<AudioCommand>();
        let snapshot = Arc::new(RwLock::new(PlaybackSnapshot::default()));
        let worker_snapshot = Arc::clone(&snapshot);

        let _ = std::thread::Builder::new()
            .name("harmony-audio".into())
            .spawn(move || {
                let mut state = WorkerState {
                    primary_device,
                    secondary_device,
                    primary_volume: volume.0.clamp(0.0, 1.0),
                    secondary_volume: volume.1.clamp(0.0, 1.0),
                    primary_muted: muted.0,
                    secondary_muted: muted.1,
                    primary_stream: None,
                    secondary_stream: None,
                    active_clips: HashMap::new(),
                    last_error: None,
                };

                loop {
                    let keep_running = if state.active_clips.is_empty() {
                        match rx.recv() {
                            Ok(cmd) => state.handle_command(cmd),
                            Err(_) => false,
                        }
                    } else {
                        match rx.recv_timeout(Duration::from_millis(80)) {
                            Ok(cmd) => state.handle_command(cmd),
                            Err(RecvTimeoutError::Timeout) => true,
                            Err(RecvTimeoutError::Disconnected) => false,
                        }
                    };

                    state.reap_finished();
                    state.write_snapshot(&worker_snapshot);

                    if !keep_running {
                        break;
                    }
                }
            });

        Self { tx, snapshot }
    }

    pub fn play_or_restart(&self, clip_id: u64, path: PathBuf, duration: Duration) {
        let _ = self.tx.send(AudioCommand::PlayOrRestart {
            clip_id,
            path,
            duration,
        });
    }

    pub fn toggle_play_pause(&self, clip_id: u64, path: PathBuf, duration: Duration) {
        let _ = self.tx.send(AudioCommand::TogglePlayPause {
            clip_id,
            path,
            duration,
        });
    }

    pub fn restart(&self, clip_id: u64, path: PathBuf, duration: Duration) {
        let _ = self.tx.send(AudioCommand::Restart {
            clip_id,
            path,
            duration,
        });
    }

    pub fn stop_clip(&self, clip_id: u64) {
        let _ = self.tx.send(AudioCommand::StopClip { clip_id });
    }

    pub fn seek(&self, clip_id: u64, path: PathBuf, duration: Duration, target: Duration) {
        let _ = self.tx.send(AudioCommand::Seek {
            clip_id,
            path,
            duration,
            target,
        });
    }

    pub fn toggle_pause_all(&self) {
        let _ = self.tx.send(AudioCommand::TogglePauseAll);
    }

    pub fn stop_all(&self) {
        let _ = self.tx.send(AudioCommand::StopAll);
    }

    pub fn set_volumes(&self, primary: f32, secondary: f32, primary_muted: bool, secondary_muted: bool) {
        let _ = self.tx.send(AudioCommand::SetVolumes {
            primary,
            secondary,
            primary_muted,
            secondary_muted,
        });
    }

    pub fn set_devices(&self, primary: Option<String>, secondary: Option<String>) {
        let _ = self
            .tx
            .send(AudioCommand::SetDevices { primary, secondary });
    }

    pub fn shutdown(&self) {
        let _ = self.tx.send(AudioCommand::Shutdown);
    }

    pub fn snapshot(&self) -> PlaybackSnapshot {
        self.snapshot
            .read()
            .map(|s| s.clone())
            .unwrap_or_default()
    }
}

pub fn list_output_devices() -> Vec<String> {
    let host = rodio::cpal::default_host();
    let mut seen = HashSet::new();
    let mut list = Vec::new();
    if let Ok(devices) = host.output_devices() {
        for device in devices {
            if let Ok(name) = device.name() {
                if seen.insert(name.clone()) {
                    list.push(name);
                }
            }
        }
    }
    list.sort();
    list
}

pub fn probe_duration(path: &Path) -> Result<Duration, String> {
    let file = File::open(path).map_err(|e| format!("Could not open {}: {e}", path.display()))?;
    let source = Decoder::new(BufReader::new(file))
        .map_err(|e| format!("Unsupported or invalid audio file {}: {e}", path.display()))?;
    let sample_rate = source.sample_rate().max(1) as u64;
    let channels = source.channels().max(1) as u64;
    // rodio 0.19's symphonia total_duration() can be off by u32::MAX ns on exact-second files.
    let samples = source.count() as u64;
    let frames = samples / channels;
    Ok(Duration::from_secs_f64(frames as f64 / sample_rate as f64))
}

pub fn clamp_seek_position(target: Duration, total: Duration) -> Duration {
    if target > total {
        total
    } else {
        target
    }
}

pub fn format_duration(duration: Duration) -> String {
    let total_secs = duration.as_secs();
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    if mins >= 60 {
        let hrs = mins / 60;
        let rem_mins = mins % 60;
        format!("{hrs}:{rem_mins:02}:{secs:02}")
    } else {
        format!("{mins:02}:{secs:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn write_test_wav(path: &Path, sample_rate: u32, duration_secs: f32) {
        let num_samples = (sample_rate as f32 * duration_secs) as u32;
        let data_size = num_samples * 2;
        let file_size = 36 + data_size;
        let mut f = File::create(path).unwrap();
        f.write_all(b"RIFF").unwrap();
        f.write_all(&file_size.to_le_bytes()).unwrap();
        f.write_all(b"WAVE").unwrap();
        f.write_all(b"fmt ").unwrap();
        f.write_all(&16u32.to_le_bytes()).unwrap();
        f.write_all(&1u16.to_le_bytes()).unwrap(); // PCM
        f.write_all(&1u16.to_le_bytes()).unwrap(); // mono
        f.write_all(&sample_rate.to_le_bytes()).unwrap();
        f.write_all(&(sample_rate * 2).to_le_bytes()).unwrap(); // byte rate
        f.write_all(&2u16.to_le_bytes()).unwrap(); // block align
        f.write_all(&16u16.to_le_bytes()).unwrap(); // bits per sample
        f.write_all(b"data").unwrap();
        f.write_all(&data_size.to_le_bytes()).unwrap();
        let silence = vec![0u8; data_size as usize];
        f.write_all(&silence).unwrap();
    }

    #[test]
    fn test_probe_duration_on_generated_wav() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("harmony_probe_{nanos}.wav"));
        write_test_wav(&path, 44_100, 1.0);
        let dur = probe_duration(&path).unwrap();
        let ms = dur.as_millis();
        assert!((980..=1020).contains(&ms), "expected ~1000ms, got {ms}ms");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn test_clamp_seek_position() {
        let total = Duration::from_secs(10);
        assert_eq!(
            clamp_seek_position(Duration::from_secs(4), total),
            Duration::from_secs(4)
        );
        assert_eq!(clamp_seek_position(Duration::from_secs(15), total), total);
    }

    #[test]
    fn test_format_duration_mm_ss() {
        assert_eq!(format_duration(Duration::from_secs(0)), "00:00");
        assert_eq!(format_duration(Duration::from_secs(65)), "01:05");
        assert_eq!(format_duration(Duration::from_secs(3661)), "1:01:01");
    }

    #[test]
    fn test_engine_state_transitions_and_idle_cleanup() {
        let engine = AudioEngine::new(None, None, (0.5, 0.5), (false, false));
        engine.set_volumes(0.9, 0.2, false, true);
        engine.stop_all();
        std::thread::sleep(Duration::from_millis(50));
        let snap = engine.snapshot();
        assert_eq!(snap.active_count, 0);
        assert!(!snap.any_playing);
        assert!(!snap.any_paused);
        engine.shutdown();
    }
}
