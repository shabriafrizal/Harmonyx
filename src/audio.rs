use rodio::cpal::traits::{DeviceTrait, HostTrait};
use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink, Source};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, RwLock};
use std::time::Duration;

pub const WAVEFORM_BINS: usize = 48;

#[derive(Clone, Debug)]
pub struct AudioProbe {
    pub duration: Duration,
    pub waveform: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ClipPlaySpec {
    pub path: PathBuf,
    pub duration: Duration,
    pub volume: f32,
    pub trim_start: Duration,
    pub trim_end: Option<Duration>,
    pub looped: bool,
}

impl ClipPlaySpec {
    pub fn effective_bounds(&self) -> (Duration, Duration) {
        let start = self.trim_start.min(self.duration);
        let end = self
            .trim_end
            .unwrap_or(self.duration)
            .clamp(start, self.duration);
        (start, end)
    }
}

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
        spec: ClipPlaySpec,
    },
    TogglePlayPause {
        clip_id: u64,
        spec: ClipPlaySpec,
    },
    Restart {
        clip_id: u64,
        spec: ClipPlaySpec,
    },
    StopClip {
        clip_id: u64,
    },
    Seek {
        clip_id: u64,
        spec: ClipPlaySpec,
        target: Duration,
    },
    SetClipVolume {
        clip_id: u64,
        volume: f32,
    },
    SetClipLooped {
        clip_id: u64,
        looped: bool,
    },
    SetClipTrim {
        clip_id: u64,
        trim_start: Duration,
        trim_end: Option<Duration>,
    },
    SetExclusivePlay {
        enabled: bool,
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
    spec: ClipPlaySpec,
    base_offset: Duration,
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
        clamp_seek_position(self.base_offset + self.primary.get_pos(), self.spec.duration)
    }

    fn set_volumes(&self, master_primary: f32, master_secondary: f32) {
        let clip_vol = self.spec.volume.clamp(0.0, 2.0);
        self.primary.set_volume((master_primary * clip_vol).clamp(0.0, 2.0));
        if let Some(sec) = &self.secondary {
            sec.set_volume((master_secondary * clip_vol).clamp(0.0, 2.0));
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
    exclusive_play: bool,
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
            let (stream, handle) = OutputStream::try_from_device(&device).map_err(|e| {
                format!("Failed to open primary audio device \"{resolved_name}\": {e}")
            })?;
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
        spec: &ClipPlaySpec,
        offset: Duration,
        start_paused: bool,
    ) -> Result<ActiveClip, String> {
        self.ensure_streams()?;
        let (master_p, master_s) = self.effective_volumes();
        let clip_vol = spec.volume.clamp(0.0, 2.0);
        let (trim_start, trim_end) = spec.effective_bounds();
        let target = if trim_end > trim_start {
            offset.clamp(trim_start, trim_end)
        } else {
            clamp_seek_position(offset, spec.duration)
        };
        let end_opt = if spec.trim_end.is_some() && trim_end > target {
            Some(trim_end)
        } else {
            None
        };

        let primary_handle = &self
            .primary_stream
            .as_ref()
            .ok_or_else(|| "Primary audio stream unavailable.".to_string())?
            .1;
        let primary = create_sink_at(
            primary_handle,
            &spec.path,
            target,
            end_opt,
            (master_p * clip_vol).clamp(0.0, 2.0),
            start_paused,
        )?;

        let secondary = if let Some((_, sec_handle, _)) = &self.secondary_stream {
            match create_sink_at(
                sec_handle,
                &spec.path,
                target,
                end_opt,
                (master_s * clip_vol).clamp(0.0, 2.0),
                start_paused,
            ) {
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
            spec: spec.clone(),
            base_offset: target,
            paused: start_paused,
            last_pos: target,
        })
    }

    fn start_clip(&mut self, clip_id: u64, spec: ClipPlaySpec, offset: Duration, start_paused: bool) {
        if self.exclusive_play {
            let others: Vec<u64> = self
                .active_clips
                .keys()
                .copied()
                .filter(|id| *id != clip_id)
                .collect();
            for other_id in others {
                if let Some(existing) = self.active_clips.remove(&other_id) {
                    existing.stop();
                }
            }
        }
        if let Some(existing) = self.active_clips.remove(&clip_id) {
            existing.stop();
        }
        match self.open_clip(&spec, offset, start_paused) {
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

    fn seek_clip(&mut self, clip_id: u64, spec: ClipPlaySpec, target: Duration) {
        let active_info = self
            .active_clips
            .get(&clip_id)
            .map(|c| (c.paused, c.spec.clone()));
        let (was_paused, effective_spec) = active_info.unwrap_or((false, spec));
        let (trim_start, trim_end) = effective_spec.effective_bounds();
        let clamped = if trim_end > trim_start {
            target.clamp(trim_start, trim_end)
        } else {
            clamp_seek_position(target, effective_spec.duration)
        };
        // Reopen with skip_duration/take_duration so trim bounds and base_offset stay sample-accurate.
        self.start_clip(clip_id, effective_spec, clamped, was_paused);
    }

    fn tick_active_clips(&mut self) {
        let mut to_stop = Vec::new();
        let mut to_loop: Vec<(u64, ClipPlaySpec, Duration)> = Vec::new();

        for (id, clip) in &self.active_clips {
            if clip.paused {
                continue;
            }
            let (trim_start, trim_end) = clip.spec.effective_bounds();
            let hit_trim_end = trim_end > trim_start
                && clip.spec.trim_end.is_some()
                && clip.current_pos() >= trim_end;
            if hit_trim_end || clip.is_finished() {
                if clip.spec.looped {
                    to_loop.push((*id, clip.spec.clone(), trim_start));
                } else {
                    to_stop.push(*id);
                }
            }
        }

        for id in to_stop {
            if let Some(clip) = self.active_clips.remove(&id) {
                clip.stop();
            }
        }

        for (id, spec, start) in to_loop {
            self.start_clip(id, spec, start, false);
        }

        if self.active_clips.is_empty() {
            self.drop_streams();
        }
    }

    fn handle_command(&mut self, cmd: AudioCommand) -> bool {
        match cmd {
            AudioCommand::PlayOrRestart { clip_id, spec } => {
                let (trim_start, trim_end) = spec.effective_bounds();
                if let Some(clip) = self.active_clips.get_mut(&clip_id) {
                    if clip.paused {
                        if clip.last_pos < trim_start
                            || (trim_end > trim_start && clip.last_pos >= trim_end)
                        {
                            self.start_clip(clip_id, spec, trim_start, false);
                        } else {
                            clip.play();
                        }
                        return true;
                    }
                }
                self.start_clip(clip_id, spec, trim_start, false);
            }
            AudioCommand::TogglePlayPause { clip_id, spec } => {
                let (trim_start, trim_end) = spec.effective_bounds();
                if let Some(clip) = self.active_clips.get_mut(&clip_id) {
                    if clip.paused {
                        if clip.last_pos < trim_start
                            || (trim_end > trim_start && clip.last_pos >= trim_end)
                        {
                            self.start_clip(clip_id, spec, trim_start, false);
                        } else {
                            clip.play();
                        }
                    } else {
                        clip.pause();
                    }
                } else {
                    self.start_clip(clip_id, spec, trim_start, false);
                }
            }
            AudioCommand::Restart { clip_id, spec } => {
                let (start, _) = spec.effective_bounds();
                self.start_clip(clip_id, spec, start, false);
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
                spec,
                target,
            } => {
                self.seek_clip(clip_id, spec, target);
            }
            AudioCommand::SetClipVolume { clip_id, volume } => {
                let (master_p, master_s) = self.effective_volumes();
                if let Some(clip) = self.active_clips.get_mut(&clip_id) {
                    clip.spec.volume = volume.clamp(0.0, 2.0);
                    clip.set_volumes(master_p, master_s);
                }
            }
            AudioCommand::SetClipLooped { clip_id, looped } => {
                if let Some(clip) = self.active_clips.get_mut(&clip_id) {
                    clip.spec.looped = looped;
                }
            }
            AudioCommand::SetClipTrim {
                clip_id,
                trim_start,
                trim_end,
            } => {
                let should_stop = if let Some(clip) = self.active_clips.get_mut(&clip_id) {
                    clip.spec.trim_start = trim_start;
                    clip.spec.trim_end = trim_end;
                    let (ts, te) = clip.spec.effective_bounds();
                    let pos = if clip.paused { clip.last_pos } else { clip.current_pos() };
                    pos < ts || (te > ts && pos >= te)
                } else {
                    false
                };
                if should_stop {
                    if let Some(clip) = self.active_clips.remove(&clip_id) {
                        clip.stop();
                    }
                    if self.active_clips.is_empty() {
                        self.drop_streams();
                    }
                }
            }
            AudioCommand::SetExclusivePlay { enabled } => {
                self.exclusive_play = enabled;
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
                    duration: clip.spec.duration,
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
    trim_end: Option<Duration>,
    volume: f32,
    start_paused: bool,
) -> Result<Sink, String> {
    let file = File::open(path).map_err(|e| format!("Could not open {}: {e}", path.display()))?;
    let source = Decoder::new(BufReader::new(file))
        .map_err(|e| format!("Could not decode {}: {e}", path.display()))?;
    let sink = Sink::try_new(handle).map_err(|e| format!("Could not create audio sink: {e}"))?;
    sink.set_volume(volume);
    // Pause before appending so zero samples before trim_start can leak out.
    sink.pause();
    match (offset > Duration::ZERO, trim_end.filter(|&e| e > offset)) {
        (true, Some(end)) => {
            sink.append(source.skip_duration(offset).take_duration(end.saturating_sub(offset)));
        }
        (true, None) => {
            sink.append(source.skip_duration(offset));
        }
        (false, Some(end)) => {
            sink.append(source.take_duration(end));
        }
        (false, None) => {
            sink.append(source);
        }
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
        exclusive_play: bool,
    ) -> Self {
        let (tx, rx) = mpsc::channel::<AudioCommand>();
        let snapshot = Arc::new(RwLock::new(PlaybackSnapshot::default()));
        let worker_snapshot = Arc::clone(&snapshot);

        let _ = std::thread::Builder::new()
            .name("harmonyx-audio".into())
            .spawn(move || {
                let mut state = WorkerState {
                    primary_device,
                    secondary_device,
                    primary_volume: volume.0.clamp(0.0, 1.0),
                    secondary_volume: volume.1.clamp(0.0, 1.0),
                    primary_muted: muted.0,
                    secondary_muted: muted.1,
                    exclusive_play,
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
                        match rx.recv_timeout(Duration::from_millis(25)) {
                            Ok(cmd) => state.handle_command(cmd),
                            Err(RecvTimeoutError::Timeout) => true,
                            Err(RecvTimeoutError::Disconnected) => false,
                        }
                    };

                    state.tick_active_clips();
                    state.write_snapshot(&worker_snapshot);

                    if !keep_running {
                        break;
                    }
                }
            });

        Self { tx, snapshot }
    }

    pub fn play_or_restart(&self, clip_id: u64, spec: ClipPlaySpec) {
        let _ = self.tx.send(AudioCommand::PlayOrRestart { clip_id, spec });
    }

    pub fn toggle_play_pause(&self, clip_id: u64, spec: ClipPlaySpec) {
        let _ = self.tx.send(AudioCommand::TogglePlayPause { clip_id, spec });
    }

    pub fn restart(&self, clip_id: u64, spec: ClipPlaySpec) {
        let _ = self.tx.send(AudioCommand::Restart { clip_id, spec });
    }

    pub fn stop_clip(&self, clip_id: u64) {
        let _ = self.tx.send(AudioCommand::StopClip { clip_id });
    }

    pub fn seek(&self, clip_id: u64, spec: ClipPlaySpec, target: Duration) {
        let _ = self.tx.send(AudioCommand::Seek {
            clip_id,
            spec,
            target,
        });
    }

    pub fn set_clip_volume(&self, clip_id: u64, volume: f32) {
        let _ = self.tx.send(AudioCommand::SetClipVolume { clip_id, volume });
    }

    pub fn set_clip_looped(&self, clip_id: u64, looped: bool) {
        let _ = self.tx.send(AudioCommand::SetClipLooped { clip_id, looped });
    }

    pub fn set_clip_trim(&self, clip_id: u64, trim_start: Duration, trim_end: Option<Duration>) {
        let _ = self.tx.send(AudioCommand::SetClipTrim {
            clip_id,
            trim_start,
            trim_end,
        });
    }

    pub fn set_exclusive_play(&self, enabled: bool) {
        let _ = self.tx.send(AudioCommand::SetExclusivePlay { enabled });
    }

    pub fn toggle_pause_all(&self) {
        let _ = self.tx.send(AudioCommand::TogglePauseAll);
    }

    pub fn stop_all(&self) {
        let _ = self.tx.send(AudioCommand::StopAll);
    }

    pub fn set_volumes(
        &self,
        primary: f32,
        secondary: f32,
        primary_muted: bool,
        secondary_muted: bool,
    ) {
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
        self.snapshot.read().map(|s| s.clone()).unwrap_or_default()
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

fn downsample_peaks(chunks: &[u16], bins: usize) -> Vec<u8> {
    if chunks.is_empty() || bins == 0 {
        return vec![0; bins];
    }
    let max_peak = chunks.iter().copied().max().unwrap_or(0) as f32;
    if max_peak <= 0.0 {
        return vec![0; bins];
    }
    let mut out = Vec::with_capacity(bins);
    for i in 0..bins {
        let start = i * chunks.len() / bins;
        let end = ((i + 1) * chunks.len() / bins).max(start + 1).min(chunks.len());
        let peak = chunks[start..end].iter().copied().max().unwrap_or(0) as f32;
        let scaled = ((peak / max_peak) * 100.0).round().clamp(0.0, 100.0) as u8;
        out.push(scaled);
    }
    out
}

/// Single-pass duration + 48-bin waveform envelope probe.
/// Bypasses `rodio` 0.19's `total_duration()`, which overflows by `u32::MAX` ns on exact-second files.
pub fn probe_audio_info(path: &Path) -> Result<AudioProbe, String> {
    let file = File::open(path).map_err(|e| format!("Could not open {}: {e}", path.display()))?;
    let source = Decoder::new(BufReader::new(file))
        .map_err(|e| format!("Unsupported or invalid audio file {}: {e}", path.display()))?;
    let sample_rate = source.sample_rate().max(1) as u64;
    let channels = source.channels().max(1) as u64;

    const CHUNK_SAMPLES: usize = 2048;
    let mut chunk_peaks: Vec<u16> = Vec::with_capacity(256);
    let mut cur_peak: u16 = 0;
    let mut in_chunk: usize = 0;
    let mut total_samples: u64 = 0;

    for sample in source {
        let abs = sample.unsigned_abs();
        if abs > cur_peak {
            cur_peak = abs;
        }
        in_chunk += 1;
        total_samples += 1;
        if in_chunk >= CHUNK_SAMPLES {
            chunk_peaks.push(cur_peak);
            cur_peak = 0;
            in_chunk = 0;
        }
    }
    if in_chunk > 0 {
        chunk_peaks.push(cur_peak);
    }

    let frames = total_samples / channels;
    let duration = Duration::from_secs_f64(frames as f64 / sample_rate as f64);
    let waveform = downsample_peaks(&chunk_peaks, WAVEFORM_BINS);
    Ok(AudioProbe { duration, waveform })
}

#[allow(dead_code)]
pub fn probe_duration(path: &Path) -> Result<Duration, String> {
    probe_audio_info(path).map(|p| p.duration)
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

    fn write_test_wav(path: &Path, sample_rate: u32, duration_secs: f32, freq_hz: f32) {
        let num_samples = (sample_rate as f32 * duration_secs) as u32;
        let data_size = num_samples * 2;
        let file_size = 36 + data_size;
        let mut f = File::create(path).unwrap();
        f.write_all(b"RIFF").unwrap();
        f.write_all(&file_size.to_le_bytes()).unwrap();
        f.write_all(b"WAVE").unwrap();
        f.write_all(b"fmt ").unwrap();
        f.write_all(&16u32.to_le_bytes()).unwrap();
        f.write_all(&1u16.to_le_bytes()).unwrap();
        f.write_all(&1u16.to_le_bytes()).unwrap();
        f.write_all(&sample_rate.to_le_bytes()).unwrap();
        f.write_all(&(sample_rate * 2).to_le_bytes()).unwrap();
        f.write_all(&2u16.to_le_bytes()).unwrap();
        f.write_all(&16u16.to_le_bytes()).unwrap();
        f.write_all(b"data").unwrap();
        f.write_all(&data_size.to_le_bytes()).unwrap();
        for i in 0..num_samples {
            let s = if freq_hz > 0.0 {
                let t = i as f32 / sample_rate as f32;
                ((t * freq_hz * std::f32::consts::TAU).sin() * 24_000.0) as i16
            } else {
                0i16
            };
            f.write_all(&s.to_le_bytes()).unwrap();
        }
    }

    #[test]
    fn test_probe_audio_info_waveform_and_duration() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("harmonyx_probe_{nanos}.wav"));
        write_test_wav(&path, 44_100, 1.0, 440.0);
        let probe = probe_audio_info(&path).unwrap();
        let ms = probe.duration.as_millis();
        assert!((980..=1020).contains(&ms), "expected ~1000ms, got {ms}ms");
        assert_eq!(probe.waveform.len(), WAVEFORM_BINS);
        let max_bin = *probe.waveform.iter().max().unwrap();
        assert!(max_bin > 80 && max_bin <= 100, "unexpected peak bin: {max_bin}");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn test_clip_play_spec_effective_bounds() {
        let normal = ClipPlaySpec {
            path: PathBuf::from("a.wav"),
            duration: Duration::from_secs(10),
            volume: 1.0,
            trim_start: Duration::from_secs(2),
            trim_end: Some(Duration::from_secs(8)),
            looped: false,
        };
        assert_eq!(
            normal.effective_bounds(),
            (Duration::from_secs(2), Duration::from_secs(8))
        );

        let inverted = ClipPlaySpec {
            trim_start: Duration::from_secs(9),
            trim_end: Some(Duration::from_secs(4)),
            ..normal.clone()
        };
        assert_eq!(
            inverted.effective_bounds(),
            (Duration::from_secs(9), Duration::from_secs(9))
        );

        let over = ClipPlaySpec {
            trim_start: Duration::from_secs(1),
            trim_end: Some(Duration::from_secs(99)),
            ..normal
        };
        assert_eq!(
            over.effective_bounds(),
            (Duration::from_secs(1), Duration::from_secs(10))
        );
    }

    #[test]
    fn test_downsample_peaks_to_48_bins() {
        assert_eq!(downsample_peaks(&[], WAVEFORM_BINS).len(), WAVEFORM_BINS);
        assert!(downsample_peaks(&[0, 0, 0], WAVEFORM_BINS)
            .iter()
            .all(|&v| v == 0));
        let peaks = downsample_peaks(&[100, 200, 400, 200], 4);
        assert_eq!(peaks, vec![25, 50, 100, 50]);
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
        let engine = AudioEngine::new(None, None, (0.5, 0.5), (false, false), false);
        engine.set_volumes(0.9, 0.2, false, true);
        engine.set_exclusive_play(true);
        engine.stop_all();
        std::thread::sleep(Duration::from_millis(50));
        let snap = engine.snapshot();
        assert_eq!(snap.active_count, 0);
        assert!(!snap.any_playing);
        assert!(!snap.any_paused);
        engine.shutdown();
    }

    #[test]
    fn test_trimmed_source_skips_prefix_and_stops_at_trim_end() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("harmonyx_trim_{nanos}.wav"));
        let sr = 44_100u32;
        let total_frames = sr;
        let data_size = total_frames * 2;
        let file_size = 36 + data_size;
        {
            let mut f = File::create(&path).unwrap();
            f.write_all(b"RIFF").unwrap();
            f.write_all(&file_size.to_le_bytes()).unwrap();
            f.write_all(b"WAVE").unwrap();
            f.write_all(b"fmt ").unwrap();
            f.write_all(&16u32.to_le_bytes()).unwrap();
            f.write_all(&1u16.to_le_bytes()).unwrap();
            f.write_all(&1u16.to_le_bytes()).unwrap();
            f.write_all(&sr.to_le_bytes()).unwrap();
            f.write_all(&(sr * 2).to_le_bytes()).unwrap();
            f.write_all(&2u16.to_le_bytes()).unwrap();
            f.write_all(&16u16.to_le_bytes()).unwrap();
            f.write_all(b"data").unwrap();
            f.write_all(&data_size.to_le_bytes()).unwrap();
            for i in 0..total_frames {
                let t = i as f32 / sr as f32;
                let s = if (0.4..0.7).contains(&t) {
                    ((t * 440.0 * std::f32::consts::TAU).sin() * 20_000.0) as i16
                } else {
                    0i16
                };
                f.write_all(&s.to_le_bytes()).unwrap();
            }
        }
        let file = File::open(&path).unwrap();
        let src = Decoder::new(BufReader::new(file))
            .unwrap()
            .skip_duration(Duration::from_millis(400))
            .take_duration(Duration::from_millis(300));
        let samples: Vec<i16> = src.collect();
        let expected = (sr as f32 * 0.3) as usize;
        let diff = samples.len().abs_diff(expected);
        assert!(
            diff <= expected / 20,
            "expected ~{expected} trimmed samples, got {}",
            samples.len()
        );
        // First 20ms must already contain tone (no prefix silence leaked).
        let first_peak = samples.iter().take(882).map(|s| s.unsigned_abs()).max().unwrap_or(0);
        assert!(first_peak > 10_000, "prefix silence leaked into trimmed source: peak={first_peak}");
        let _ = std::fs::remove_file(&path);
    }
}
