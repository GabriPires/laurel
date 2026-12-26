//! Recording pipeline for PoC-E1: one capture source, game and microphone audio
//! on separate tracks plus the mix the user chose, one video encoder, a libobs
//! replay buffer and the output of whole sessions (session.rs). The two outputs share
//! the encoders and run apart: the app says which one records.
//!
//! Specs: capture.*, record.replay-buffer, record.buffer-storage, record.full-session,
//! record.screenshots, quality.encoding, quality.container, audio.* (wiki/specs/).

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::frames;
use crate::gap;
use crate::hook_stop;
use crate::obs::{
    self, clear_output_channel, cstr, encoder_takes_textures, ffi, list_source_property, opt_string, watch_audio_events, watch_shared_texture_failures, AudioEvent, Data,
    Encoder, Obs, Output, Scene, SharedSource, SoundClock, Source, WatchedOutput, note_stop_signal, take_nvenc_texture_failure,
};
use crate::session::{NewFile, SessionOutput};

const VIDEO_CHANNEL: u32 = 0;
const GAME_AUDIO_CHANNEL: u32 = 1;
/// All PC audio, only while the mix asks for it.
const PC_AUDIO_CHANNEL: u32 = 2;
const MIC_CHANNEL: u32 = 3;

/// Audio mixer bits: track 1 is the mix the user chose, track 2 the game, track 3
/// the microphone (decision D12, revised 2026-10-24).
const MIX_TRACK: u32 = 1 << 0;
const GAME_TRACK: u32 = 1 << 1;
const MIC_TRACK: u32 = 1 << 2;

/// E_ACCESSDENIED: Windows' privacy settings keep the microphone from desktop apps.
const ACCESS_DENIED: &str = "80070005";
/// A denied microphone is closed, which ends OBS's tries every 3 s, and is tried
/// again after this long, the wait doubling up to MIC_RETRY_MAX.
const MIC_RETRY_FIRST: Duration = Duration::from_secs(60);
const MIC_RETRY_MAX: Duration = Duration::from_secs(300);

/// Seconds between keyframes, for every video encoder.
pub const KEYINT_SECS: i64 = 1;

/// The process the game capture source is hooked into, from its "hooked" signal.
/// Feeds the library (game name) and, later, the game audio capture (D12).
#[derive(Clone, Debug, Default)]
pub struct GameInfo {
    pub title: String,
    pub class: String,
    pub exe: String,
}

/// What the game capture's signal callbacks share with the recorder and with the
/// thread that points the game audio source at the hooked process.
#[derive(Default)]
struct GameWatch {
    game: Mutex<Option<GameInfo>>,
    /// Feeds the game audio binder; None when there is no game audio source.
    binder: Mutex<Option<Sender<GameInfo>>>,
    /// Executable (or test window spec) the game audio follows.
    audio_bound: Mutex<Option<String>>,
}

/// Game capture sources by name ("capture", "capture-2", "game-try"), for the thread
/// that moves one to shared-memory capture when OBS cannot open its shared texture:
/// the game renders on another GPU than the engine (A13 of the stability tests).
/// The hook then copies each frame through system memory (OBS's multi-adapter
/// compatibility); Direct3D 12 has no such path in OBS, and the app falls back to
/// the game's window as before.
#[derive(Default)]
struct TextureWatch {
    /// Name, source, and whether it was already moved to shared memory.
    sources: Mutex<Vec<(String, SharedSource, bool)>>,
}

impl TextureWatch {
    fn register(&self, name: &str, source: &Source) {
        let mut sources = self.sources.lock().unwrap();
        sources.retain(|(n, _, _)| n != name);
        sources.push((name.to_string(), SharedSource::of(source), false));
    }

    fn unregister(&self, name: &str) {
        self.sources.lock().unwrap().retain(|(n, _, _)| n != name);
    }

    fn clear(&self) {
        self.sources.lock().unwrap().clear();
    }
}

/// What the microphone's thread waits for besides OBS's lines and the orders.
#[derive(Clone, Copy, Debug, PartialEq)]
enum MicTimer {
    /// Windows denies the microphone (A16): try again then.
    Denied,
    /// The chosen device is not connected: look for it again then.
    Missing,
}

/// How often a microphone that is not connected is looked for while it should be open.
const MIC_LOOK_AGAIN: Duration = Duration::from_secs(10);

/// Whether a microphone device is connected: the chosen one, or any for "default".
/// OBS lists its own "default" item first.
fn mic_connected(device: &str) -> bool {
    let devices = list_source_property("wasapi_input_capture", "device_id");
    if device == "default" {
        devices.iter().any(|(_, id)| id != "default")
    } else {
        devices.iter().any(|(_, id)| id == device)
    }
}

/// The microphone (spec audio.mic) as its own thread sees it. OBS opens a WASAPI
/// device when its source is created and lets it go only when the source is
/// destroyed; taking the source off its channel only stops OBS's tries. So this
/// thread alone creates and destroys the microphone's source, which exists only
/// while the microphone should be open (A20 of the stability tests): the player's
/// switch is on, the recorder records a game or the screen, Windows does not deny it
/// (A16) and its device is connected. An open Bluetooth headset microphone puts the
/// headset in call mode.
struct Mic {
    enabled: bool,
    device: String,
    noise: MicNoise,
    recording: bool,
    mixers: u32,
    source: Option<Source>,
    /// The noise suppression filter on the open source, when the player wants one.
    filter: Option<Source>,
    /// The last Windows error: OBS logs it only on the first failure in a row.
    code: Option<String>,
    /// The wait before the next try while Windows denies it.
    wait: Duration,
    timer: Option<(Instant, MicTimer)>,
    state: Arc<Mutex<Value>>,
}

impl Mic {
    /// Tells the app the microphone's state ("off", "idle", "starting", "ok",
    /// "failed", "denied" or "missing"), once per change.
    fn report(&self, now: &str) {
        // "noiseFilters": the filters OBS has on the open source (0 when closed).
        let filters = self.source.as_ref().map_or(0, Source::filter_count);
        let value = json!({ "state": now, "code": self.code, "enabled": self.enabled, "device": self.device, "noise": self.noise.name(), "noiseFilters": filters });
        let mut current = self.state.lock().unwrap();
        if *current != value {
            log!("[laurel] microphone {now}{}", self.code.as_ref().map_or(String::new(), |c| format!(" ({c})")));
            *current = value.clone();
            crate::rpc::notify("microphone", value);
        }
    }

    fn wanted(&self) -> bool {
        self.enabled && self.recording
    }

    /// The state of a microphone closed on purpose.
    fn report_closed(&self) {
        self.report(if self.enabled { "idle" } else { "off" });
    }

    /// Opens the microphone if it should be open and is not: a new source on the
    /// chosen device, unless Windows denies it (until the next try) or the device is
    /// not connected (looked for again every MIC_LOOK_AGAIN).
    fn open(&mut self) {
        if self.source.is_some() || !self.wanted() || self.timer.is_some_and(|(_, t)| t == MicTimer::Denied) {
            return;
        }
        if !mic_connected(&self.device) {
            self.timer = Some((Instant::now() + MIC_LOOK_AGAIN, MicTimer::Missing));
            self.report("missing");
            return;
        }
        self.timer = None;
        match Source::new("wasapi_input_capture", "microphone", &Data::new().str("device_id", &self.device)) {
            Ok(source) => {
                source.set_audio_mixers(self.mixers);
                self.source = Some(source);
                self.apply_noise();
                if let Some(source) = &self.source {
                    source.set_output_channel(MIC_CHANNEL);
                }
                log!("[laurel] microphone open ({})", self.device);
                self.report("starting");
            }
            Err(e) => {
                log!("[laurel] microphone: {e}");
                self.report("failed");
            }
        }
    }

    /// Puts the noise suppression the player chose on the open source: the filter
    /// there goes, and a new one comes unless the choice is off.
    fn apply_noise(&mut self) {
        let Some(source) = &self.source else { return };
        if let Some(filter) = self.filter.take() {
            source.remove_filter(&filter);
        }
        if self.noise == MicNoise::Off {
            return;
        }
        match Source::private(NOISE_FILTER, "microphone noise suppression", &Data::new().str("method", self.noise.name())) {
            Ok(filter) => {
                source.add_filter(&filter);
                log!("[laurel] microphone noise suppression: {} ({} filter on the source)", self.noise.name(), source.filter_count());
                self.filter = Some(filter);
            }
            Err(e) => log!("[laurel] microphone noise suppression: {e}"),
        }
    }

    /// Closes the microphone: its source goes, and with it OBS's hold on the device.
    fn close(&mut self, why: &str) {
        // The source lets its filter go when it is destroyed.
        self.filter = None;
        if let Some(source) = self.source.take() {
            clear_output_channel(MIC_CHANNEL);
            drop(source);
            log!("[laurel] microphone closed: {why}");
        }
    }

    fn handle(&mut self, event: AudioEvent) {
        match event {
            AudioEvent::Recording(on) => {
                if on == self.recording {
                    return;
                }
                self.recording = on;
                // Each new recording tries a denied microphone once more.
                self.timer = None;
                if on {
                    self.open();
                } else {
                    self.close("not recording");
                    self.report_closed();
                }
            }
            AudioEvent::Choice { enabled, device } => {
                let moved = device != self.device;
                self.enabled = enabled;
                self.device = device;
                if moved || !enabled {
                    self.close(if enabled { "another device" } else { "switched off" });
                    self.timer = None;
                    self.code = None;
                    self.wait = MIC_RETRY_FIRST;
                }
                log!("[laurel] microphone {} ({})", if enabled { "on" } else { "off" }, self.device);
                if self.wanted() {
                    self.open();
                } else {
                    self.report_closed();
                }
            }
            AudioEvent::Mixers(mask) => {
                self.mixers = mask;
                if let Some(source) = &self.source {
                    source.set_audio_mixers(mask);
                }
            }
            AudioEvent::Noise(noise) => {
                if noise == self.noise {
                    return;
                }
                self.noise = noise;
                log!("[laurel] microphone noise suppression {}", noise.name());
                self.apply_noise();
                // The state carries the choice and the filters on the source.
                let now = self.state.lock().unwrap()["state"].as_str().unwrap_or("off").to_string();
                self.report(&now);
            }
            AudioEvent::Retry => {
                self.wait = MIC_RETRY_FIRST;
                self.timer = None;
                log!("[laurel] microphone: trying again (asked)");
                self.close("trying again");
                if self.wanted() {
                    self.open();
                } else {
                    self.report_closed();
                }
            }
            AudioEvent::Failed { source, code } if source == "microphone" => {
                if self.source.is_none() {
                    return; // a line from a source already closed
                }
                if code.is_some() {
                    self.code = code;
                }
                if self.code.as_deref() == Some(ACCESS_DENIED) {
                    self.close("Windows denies it");
                    log!("[laurel] microphone: Windows denies it; next try in {} s", self.wait.as_secs());
                    self.timer = Some((Instant::now() + self.wait, MicTimer::Denied));
                    self.wait = (self.wait * 2).min(MIC_RETRY_MAX);
                    self.report("denied");
                } else if !mic_connected(&self.device) {
                    // OBS would try a device that is gone every 3 s, a log line each.
                    self.close("device not connected");
                    self.timer = Some((Instant::now() + MIC_LOOK_AGAIN, MicTimer::Missing));
                    self.report("missing");
                } else {
                    self.report("failed");
                }
            }
            AudioEvent::Started { source } if source == "microphone" => {
                if self.source.is_none() {
                    return;
                }
                self.code = None;
                self.wait = MIC_RETRY_FIRST;
                self.timer = None;
                self.report("ok");
            }
            _ => {}
        }
    }

    fn timeout(&mut self) {
        if let Some((_, MicTimer::Denied)) = self.timer.take() {
            log!("[laurel] microphone: trying again (timer)");
        }
        self.open();
    }
}

/// Starts the microphone's thread (see Mic), closed until the recorder says it
/// records. It ends when the recorder drops its sender and the log watch stops.
fn spawn_microphone(enabled: bool, device: String, noise: MicNoise, events: Receiver<AudioEvent>, state: Arc<Mutex<Value>>) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let mut mic = Mic {
            enabled,
            device,
            noise,
            recording: false,
            mixers: MIC_TRACK | MIX_TRACK,
            source: None,
            filter: None,
            code: None,
            wait: MIC_RETRY_FIRST,
            timer: None,
            state,
        };
        mic.report_closed();
        loop {
            let event = match mic.timer {
                Some((at, _)) => events.recv_timeout(at.saturating_duration_since(Instant::now())),
                None => events.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match event {
                Ok(event) => mic.handle(event),
                Err(RecvTimeoutError::Timeout) => mic.timeout(),
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        mic.close("engine stopping");
    })
}

/// Moves a game capture whose shared texture OBS cannot open to shared-memory
/// capture, once per source. Runs on its own thread: OBS logs the failure from
/// the graphics thread, inside the source's tick.
fn spawn_texture_watch(watch: Arc<TextureWatch>) -> JoinHandle<()> {
    let (tx, rx) = channel::<String>();
    watch_shared_texture_failures(Some(tx));
    std::thread::spawn(move || {
        for name in rx {
            let source = {
                let mut sources = watch.sources.lock().unwrap();
                sources.iter_mut().find(|(n, _, moved)| *n == name && !*moved).map(|(_, source, moved)| {
                    *moved = true;
                    source.share()
                })
            };
            // A24: on a lost device every shared texture fails to open; that is
            // not a game on another GPU, and the engine is about to start again.
            if let (Some(_), Some(reason)) = (&source, crate::health::device_lost()) {
                log!("[laurel] game capture '{name}': the graphics device is lost ({reason}), not trying shared-memory capture");
                crate::health::wake();
                continue;
            }
            if let Some(source) = source {
                log!("[laurel] game capture '{name}': OBS cannot open the game's shared texture (the game runs on another GPU); trying shared-memory capture");
                source.update(&Data::new().bool("sli_compatibility", true));
            }
        }
    })
}

/// What track 1, the one players play, mixes (spec audio.separate-tracks, D12
/// revised 2026-10-24). Tracks 2 and 3 stay the game and the microphone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AudioMix {
    Game,
    GameMic,
    /// Everything the default output device plays, which already holds the game,
    /// and the microphone (spec audio.all-pc).
    PcMic,
}

impl AudioMix {
    pub fn parse(s: &str) -> Option<AudioMix> {
        match s {
            "game" => Some(AudioMix::Game),
            "game-mic" => Some(AudioMix::GameMic),
            "pc-mic" => Some(AudioMix::PcMic),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            AudioMix::Game => "game",
            AudioMix::GameMic => "game-mic",
            AudioMix::PcMic => "pc-mic",
        }
    }
}

/// Noise suppression on the microphone (spec audio.mic-processing, friends'
/// request of 2026-11-07): off by default, or one of the two methods of OBS's
/// filter (obs-filters, noise_suppress_filter version 2): Speex, light on the CPU,
/// or RNNoise, a better result for more CPU. The filter runs on the microphone's
/// source, so track 3 and the track 1 mix both get the cleaned voice.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum MicNoise {
    #[default]
    Off,
    Speex,
    RNNoise,
}

impl MicNoise {
    pub fn parse(s: &str) -> Option<MicNoise> {
        match s {
            "off" => Some(MicNoise::Off),
            "speex" => Some(MicNoise::Speex),
            "rnnoise" => Some(MicNoise::RNNoise),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            MicNoise::Off => "off",
            MicNoise::Speex => "speex",
            MicNoise::RNNoise => "rnnoise",
        }
    }
}

/// OBS's noise suppression filter: version 2 of noise_suppress_filter (libobs
/// registers versioned ids as "<id>_v<version>"; version 1 is obsolete).
const NOISE_FILTER: &str = "noise_suppress_filter_v2";

/// A libobs window spec `title:class:exe`, with ':' and '#' escaped as libobs does.
fn window_spec(game: &GameInfo) -> String {
    let enc = |s: &str| s.replace('#', "#22").replace(':', "#3A");
    format!("{}:{}:{}", enc(&game.title), enc(&game.class), enc(&game.exe))
}

/// Match the window's title, otherwise any window of the same executable. The app
/// finds games by executable (spec game.detection); titles can change.
const MATCH_TITLE_THEN_EXE: i64 = 2;

/// The game window a capture names: the app names the detected game's window both
/// for game capture and for the window capture it falls back to.
fn named_window(capture: &Capture) -> Option<&str> {
    match capture {
        Capture::Window(spec) | Capture::Game(Some(spec)) => Some(spec),
        _ => None,
    }
}

/// Whether a capture records a game, whose audio the game audio source follows.
/// On its output channel the source is active, and an active process audio source
/// without its window tries again every 3 s, logging each try (OBS win-wasapi): it
/// stays off the channel while there is no game.
fn expects_game(capture: &Capture) -> bool {
    matches!(capture, Capture::Window(_) | Capture::Game(_))
}

/// The executable of a window spec, unescaped.
fn spec_exe(spec: &str) -> String {
    spec.rsplit(':').next().unwrap_or_default().replace("#3A", ":").replace("#22", "#")
}

/// Game audio source settings that capture a window's process (spec audio.per-app).
fn follow_settings(spec: &str) -> Data {
    Data::new().str("window", spec).int("priority", MATCH_TITLE_THEN_EXE)
}

/// Records that the game audio now follows this window's process.
fn followed(spec: &str, watch: &GameWatch) {
    let exe = spec_exe(spec);
    log!("[laurel] game audio follows {exe}");
    *watch.audio_bound.lock().unwrap() = Some(exe);
}

#[derive(Clone, Debug)]
pub enum Capture {
    /// Monitor by index in the `monitor_capture` device list, with the capture
    /// method value of that source (0 automatic, 1 DXGI duplication, 2 WGC).
    Monitor { index: usize, method: i64 },
    /// Monitor by its `monitor_capture` device id (spec capture.screen), which stays
    /// the same when the monitor order changes.
    MonitorId(String),
    /// Window by libobs window spec `title:class:exe`.
    Window(String),
    /// Game capture of any fullscreen application, or of a specific window.
    Game(Option<String>),
    /// No capture source: the app found no game (spec game.detection).
    None,
}

/// A video encoder the recorder may use, with its settings; the recorder tries
/// them in order (spec quality.encoding).
pub struct VideoChoice {
    pub id: String,
    pub settings: Data,
}

#[derive(Clone, Debug)]
pub struct RecorderConfig {
    pub capture: Capture,
    pub cursor: bool,
    pub bitrate_kbps: i64,
    pub buffer_secs: i64,
    /// Game audio on track 2 and, with `AudioMix::PcMic`, PC audio on track 1.
    pub desktop_audio: bool,
    pub mix: AudioMix,
    /// Tests: bind the game audio to this window spec from the start.
    pub game_audio: Option<String>,
    /// Whether there is a microphone track at all (tests run without one).
    pub mic: bool,
    /// The player's microphone switch and device, "default" for Windows' default
    /// communications device (spec audio.mic).
    pub mic_enabled: bool,
    pub mic_device: String,
    /// Noise suppression on the microphone (spec audio.mic-processing).
    pub mic_noise: MicNoise,
    pub clips_dir: PathBuf,
    pub output_size: (u32, u32),
    pub fps: u32,
    /// The canvas the capture is fitted into.
    pub canvas: (u32, u32),
    /// When false only the capture source is created (no audio, encoders or
    /// replay buffer); used to measure capture cost in isolation.
    pub record: bool,
    /// Build the replay buffer without starting it; the app starts it when it finds
    /// a game (spec game.detection).
    pub start_paused: bool,
}

pub struct Recorder {
    // Field order matters for drop: outputs first, then encoders, then sources.
    /// The replay buffer.
    output: Option<Output>,
    /// Whether the replay buffer was last told to record. OBS keeps one told to stop
    /// active for a moment longer (see set_recording), and one that a gap in the video
    /// ended is started again (see recover).
    replay_wanted: bool,
    /// The gap in the video at which the outputs ended (A41), until `recover` is done.
    gap: Option<Gap>,
    /// The recording of whole sessions (spec record.full-session).
    session: Option<SessionOutput>,
    video: Option<Encoder>,
    _encoders: Vec<Encoder>,
    game_audio: Option<Source>,
    /// Exists only while the mix is `AudioMix::PcMic`.
    pc_audio: Option<Source>,
    mix: AudioMix,
    desktop_audio: bool,
    capture: Option<Source>,
    /// What `capture` records, and its source's name (see switch_capture).
    target: Capture,
    capture_name: &'static str,
    /// While a game is recorded by its window (the fallback), a game capture of the
    /// same window tried on top of it, with that window's spec (see set_probe).
    probe: Option<(String, Source)>,
    /// Fits the capture into the canvas; it is what the video channel shows.
    scene: Scene,
    /// Shared with the signal callbacks (stable pointer) and the audio binder.
    game: Arc<GameWatch>,
    watching_game: bool,
    binder_thread: Option<JoinHandle<()>>,
    /// Game captures that may move to shared memory (A13), and the thread doing it.
    textures: Arc<TextureWatch>,
    texture_thread: Option<JoinHandle<()>>,
    /// Clears the stop signals the engine leaves in game hooks (A34).
    hook_stop: hook_stop::Watch,
    /// The microphone's state for the app (A16), the way to give its thread orders
    /// (see Mic), and that thread.
    mic_state: Arc<Mutex<Value>>,
    mic_tx: Option<Sender<AudioEvent>>,
    mic_thread: Option<JoinHandle<()>>,
    /// The player's microphone switch, device and noise suppression, and whether
    /// the microphone's thread was last told that the recorder records (A20).
    mic_enabled: bool,
    mic_device: String,
    mic_noise: MicNoise,
    mic_recording: bool,
    replay_signals: *mut ReplaySignals,
    replay_rx: Receiver<ReplaySignal>,
    output_size: (u32, u32),
    /// Whether captures draw the mouse cursor (spec capture.cursor).
    cursor: bool,
    /// The video encoders to try, the one in use, and the ones that failed with why.
    video_choices: Vec<VideoChoice>,
    video_index: usize,
    fallbacks: Vec<(String, String)>,
    /// A28: the NVENC encoder OBS rerouted the texture encoder to, and why.
    encoder_copy: Option<(String, String)>,
    /// The watch on the frames while an output records: the ones the encoder skips (A37),
    /// and the gaps (A41).
    frames: Option<frames::Watch>,
}

/// A gap in the video at which the outputs ended (A41).
struct Gap {
    /// How much video it skipped.
    skipped: Duration,
    found: Instant,
    sound: SoundClock,
}

/// How long a recording waits for OBS's sound after a gap; it starts anyway then.
const SOUND_LIMIT: Duration = Duration::from_secs(120);
/// How long a request to start waits for it: the app waits 10 s for the answer.
const SOUND_LIMIT_ASKED: Duration = Duration::from_secs(5);

/// What the replay buffer says to a clip being saved.
enum ReplaySignal {
    Saved,
    /// It ended, and answers no save asked for before.
    Stopped,
}

/// What OBS's threads share with the recorder about the replay buffer.
struct ReplaySignals {
    tx: Sender<ReplaySignal>,
    /// Whether it signaled its stop since it last started.
    stopped: AtomicBool,
}

unsafe extern "C" fn on_replay_saved(data: *mut c_void, _cd: *mut ffi::calldata_t) {
    let signals = &*(data as *const ReplaySignals);
    let _ = signals.tx.send(ReplaySignal::Saved);
}

unsafe extern "C" fn on_replay_stopped(data: *mut c_void, cd: *mut ffi::calldata_t) {
    let signals = &*(data as *const ReplaySignals);
    signals.stopped.store(true, Ordering::SeqCst);
    let _ = signals.tx.send(ReplaySignal::Stopped);
    let _ = note_stop_signal(cd);
}

/// Each packet, right before the replay buffer gets it: at a gap (A41) it ends there.
unsafe extern "C" fn on_replay_packet(output: *mut ffi::obs_output_t, _packet: *mut c_void, _time: *mut ffi::encoder_packet_time, param: *mut c_void) {
    let signals = &*(param as *const ReplaySignals);
    if gap::pending() && !signals.stopped.load(Ordering::SeqCst) {
        gap::end(output);
    }
}

/// The two outputs, for the threads that watch them.
fn watched(replay_buffer: &Output, session: &SessionOutput) -> Vec<WatchedOutput> {
    vec![replay_buffer.watched("replay buffer", || false), session.watched()]
}

impl Recorder {
    pub fn start(obs: &Obs, cfg: &RecorderConfig, video_choices: Vec<VideoChoice>) -> Result<Recorder, String> {
        // Watch the game capture before anything else: with the hook already in the
        // game, "hooked" can fire before the rest of the pipeline exists.
        let game = Arc::new(GameWatch::default());
        let textures = Arc::new(TextureWatch::default());
        let texture_thread = Some(spawn_texture_watch(textures.clone()));
        let capture = create_capture(obs, &cfg.capture, cfg.cursor, "capture")?;
        let watching_game = capture.as_ref().is_some_and(|c| connect_game_signals(c, &cfg.capture, &game));
        if let (Capture::Game(_), Some(source)) = (&cfg.capture, &capture) {
            textures.register("capture", source);
        }
        let mut scene = Scene::new("laurel-canvas", cfg.canvas)?;
        scene.set(capture.as_ref());
        // Before the scene shows the capture, which starts its hook attempts; if the
        // start fails, it is dropped before the scene and the capture, so that nothing
        // is cleared at the end.
        let hook_stop = hook_stop::Watch::start();
        scene.set_output_channel(VIDEO_CHANNEL);
        let (tx, replay_rx) = channel();
        let replay_signals = Box::into_raw(Box::new(ReplaySignals { tx, stopped: AtomicBool::new(false) }));
        if !cfg.record {
            return Ok(Recorder {
                output: None,
                replay_wanted: false,
                gap: None,
                session: None,
                video: None,
                _encoders: vec![],
                game_audio: None,
                pc_audio: None,
                mix: cfg.mix,
                desktop_audio: false,
                capture,
                target: cfg.capture.clone(),
                capture_name: "capture",
                probe: None,
                scene,
                game,
                watching_game,
                binder_thread: None,
                textures,
                texture_thread,
                hook_stop,
                mic_state: Arc::new(Mutex::new(json!({ "state": "off" }))),
                mic_tx: None,
                mic_thread: None,
                mic_enabled: false,
                mic_device: cfg.mic_device.clone(),
                mic_noise: cfg.mic_noise,
                mic_recording: false,
                replay_signals,
                replay_rx,
                output_size: cfg.output_size,
                cursor: cfg.cursor,
                video_choices,
                video_index: 0,
                fallbacks: vec![],
                encoder_copy: None,
                frames: None,
            });
        }

        let mut track_masks = vec![MIX_TRACK];
        let mut binder_thread = None;
        let mut game_audio = None;
        if cfg.desktop_audio {
            // Tests name the window; otherwise the game the app named is followed
            // from the start, without waiting for a hook that may never come.
            let window = cfg.game_audio.as_deref().or(named_window(&cfg.capture)).unwrap_or_default();
            let source = Source::new("wasapi_process_output_capture", "game-audio", &follow_settings(window))?;
            if !window.is_empty() {
                followed(window, &game);
            }
            binder_thread = Some(spawn_audio_binder(SharedSource::of(&source), game.clone()));
            if !window.is_empty() || expects_game(&cfg.capture) {
                source.set_output_channel(GAME_AUDIO_CHANNEL);
            }
            game_audio = Some(source);
            track_masks.push(GAME_TRACK);
        }
        let mic_state = Arc::new(Mutex::new(json!({ "state": if cfg.mic { "starting" } else { "off" } })));
        let (mut mic_tx, mut mic_thread) = (None, None);
        if cfg.mic {
            // The microphone opens only while the recorder records (A20); its thread
            // follows OBS's lines about it from then on.
            let (tx, rx) = channel();
            watch_audio_events(Some(tx.clone()));
            mic_thread = Some(spawn_microphone(cfg.mic_enabled, cfg.mic_device.clone(), cfg.mic_noise, rx, mic_state.clone()));
            mic_tx = Some(tx);
            track_masks.push(MIC_TRACK);
        }

        let mut encoders = vec![];
        let out_settings = Data::new()
            .str("directory", &cfg.clips_dir.display().to_string())
            .str("format", "Laurel %CCYY-%MM-%DD %hh-%mm-%ss")
            .str("extension", "mp4")
            // OBS keeps the buffer starting on a keyframe and drops a whole keyframe
            // interval once it grows past max_time_sec, so a clip asked for N
            // seconds would last between N - 1 and N; one interval more keeps every
            // clip at least as long as asked (spec record.replay-buffer).
            .int("max_time_sec", cfg.buffer_secs + KEYINT_SECS)
            // Size cap with headroom over bitrate * duration (video plus audio).
            .int("max_size_mb", (cfg.bitrate_kbps + 640) * (cfg.buffer_secs + KEYINT_SECS) * 2 / 8 / 1000 + 64);
        for (track, mask) in track_masks.iter().enumerate() {
            let mixer = mask.trailing_zeros() as usize;
            let aenc = Encoder::audio("ffmpeg_aac", &format!("audio-track-{}", track + 1), &Data::new().int("bitrate", 160), mixer)?;
            encoders.push(aenc);
        }
        let output = Output::new("replay_buffer", "replay-buffer", &out_settings)?;
        for (track, encoder) in encoders.iter().enumerate() {
            output.set_audio_encoder(encoder, track);
        }
        output.connect("saved", on_replay_saved, replay_signals.cast());
        output.connect("stop", on_replay_stopped, replay_signals.cast());
        output.add_packet_callback(on_replay_packet, replay_signals.cast());
        let session = SessionOutput::new(&encoders)?;
        let frames = Some(frames::start(watched(&output, &session), cfg.fps));

        let mut rec = Recorder {
            output: Some(output),
            replay_wanted: false,
            gap: None,
            session: Some(session),
            video: None,
            _encoders: encoders,
            game_audio,
            pc_audio: None,
            mix: cfg.mix,
            desktop_audio: cfg.desktop_audio,
            capture,
            target: cfg.capture.clone(),
            capture_name: "capture",
            probe: None,
            scene,
            game,
            watching_game,
            binder_thread,
            textures,
            texture_thread,
            hook_stop,
            mic_state,
            mic_tx,
            mic_thread,
            mic_enabled: cfg.mic_enabled,
            mic_device: cfg.mic_device.clone(),
            mic_noise: cfg.mic_noise,
            mic_recording: false,
            replay_signals,
            replay_rx,
            output_size: cfg.output_size,
            cursor: cfg.cursor,
            video_choices,
            video_index: 0,
            fallbacks: vec![],
            encoder_copy: None,
            frames,
        };
        rec.set_mix(cfg.mix)?;
        rec.first_video_encoder()?;
        if !cfg.start_paused {
            rec.start_output()?;
        }
        rec.follow_recording();
        Ok(rec)
    }

    /// Puts the first video encoder that can be created on the outputs.
    fn first_video_encoder(&mut self) -> Result<(), String> {
        let first = self.video_choices.first().map(|c| Encoder::video(&c.id, "video", &c.settings));
        match first {
            Some(Ok(enc)) => {
                self.set_video_encoder(enc);
                Ok(())
            }
            Some(Err(e)) => {
                self.fallbacks.push((self.video_choices[0].id.clone(), e));
                if self.next_video_encoder()? { Ok(()) } else { Err("no video encoder could be created".into()) }
            }
            None => Err("no video encoder is available".into()),
        }
    }

    /// Moves to the next video encoder that can be created; false when none is left.
    fn next_video_encoder(&mut self) -> Result<bool, String> {
        while self.video_index + 1 < self.video_choices.len() {
            self.video_index += 1;
            let id = self.video_choices[self.video_index].id.clone();
            match Encoder::video(&id, "video", &self.video_choices[self.video_index].settings) {
                Ok(enc) => {
                    self.set_video_encoder(enc);
                    log!("[laurel] video encoder now {id}");
                    return Ok(true);
                }
                Err(e) => self.fallbacks.push((id, e)),
            }
        }
        Ok(false)
    }

    /// Both outputs use the same encoder. OBS refuses it on an output that runs, and
    /// then the encoder runs too and none is being replaced.
    fn set_video_encoder(&mut self, enc: Encoder) {
        for output in self.output.iter().chain(self.session.as_ref().map(SessionOutput::output)) {
            output.set_video_encoder(&enc);
        }
        self.video = Some(enc);
    }

    /// Waits for the outputs that are ending. Their encoders stop with the last of
    /// them, and an output that starts right then may find an encoder that OBS says
    /// is ready and that is being shut down: it would record nothing. The wait has no
    /// limit of its own: if the end never comes (A25), health.rs ends the engine. A gap in
    /// the video (A41), found before or during the wait, ends them both.
    fn settle_outputs(&mut self) {
        self.settle_ending(gap::pending());
        if gap::pending() {
            self.settle_ending(true);
            obs::settle_late_frames();
            self.gap = Some(Gap { skipped: gap::outputs_ended(), found: Instant::now(), sound: SoundClock::start() });
        }
    }

    /// Settles the outputs for one to start, and keeps a gap from being found until the
    /// guard goes.
    fn settle_to_start(&mut self) -> MutexGuard<'static, ()> {
        loop {
            self.settle_outputs();
            if let Some(gap) = &self.gap {
                gap.sound.wait(SOUND_LIMIT_ASKED);
            }
            let starting = gap::hold();
            if !gap::pending() {
                return starting;
            }
        }
    }

    /// Waits for the outputs that are ending, which with `all` are both.
    fn settle_ending(&self, all: bool) {
        if let Some(output) = self.output.as_ref().filter(|_| all || !self.stays_active()) {
            output.settle();
        }
        if let Some(session) = self.session.as_ref().filter(|s| all || !s.records()) {
            session.settle();
        }
    }

    /// Goes on after a gap in the video (A41), if there was one: waits for the outputs,
    /// which end at it, and, once OBS's sound is that of now, starts the replay buffer
    /// again if it was recording, and has the app told of the session that ended, to start
    /// the next one. Until then it is called again (gap::look). The capture stays as it is.
    /// An engine that cannot record again ends for the app to start another.
    pub fn recover(&mut self) {
        if gap::pending() {
            self.settle_outputs();
        }
        let Some(gap) = &self.gap else { return };
        if !gap.sound.wait(Duration::from_millis(200)) && gap.found.elapsed() < SOUND_LIMIT {
            return;
        }
        let (skipped, took) = (gap.skipped, gap.found.elapsed());
        self.gap = None;
        gap::recovered();
        let mut again = "there is no replay buffer to start again".to_string();
        if self.replay_wanted {
            again = "the replay buffer started again".into();
            if !self.active() {
                if let Err(e) = self.start_output() {
                    again = format!("the replay buffer did not start again: {e}");
                    crate::health::encoder_failed(&e);
                }
            }
        }
        self.follow_recording();
        log!("[laurel] gap: {:.0} s of video skipped at once, as when the PC sleeps; the recording ended there, and {again} ({:.1} s for the sound)", skipped.as_secs_f64(), took.as_secs_f64());
        if let Some(session) = &self.session {
            session.tell_gap();
        }
    }

    /// Starts the encoders, with the outputs settled. A video encoder that cannot
    /// start (no such GPU, a codec the GPU lacks, frames on another GPU) gives way to
    /// the next choice (spec quality.encoding); the reasons are kept for the app. With
    /// an output running, its encoders run too, and there is nothing to start.
    fn start_encoders(&mut self) -> Result<(), String> {
        if self.stays_active() || self.session_records() {
            return Ok(());
        }
        loop {
            let _ = take_nvenc_texture_failure();
            let error = match self.output()?.initialize_encoders() {
                Ok(()) => {
                    self.note_encoder_copy();
                    return Ok(());
                }
                Err(e) => e,
            };
            let failed = self.encoder().to_string();
            log!("[laurel] video encoder {failed} could not start: {error}");
            self.fallbacks.push((failed, error.clone()));
            if !self.next_video_encoder()? {
                return Err(format!("no video encoder could start: {error}"));
            }
        }
    }

    /// Starts the replay buffer, once a stop under way has ended.
    fn start_output(&mut self) -> Result<(), String> {
        let _starting = self.settle_to_start();
        self.start_encoders()?;
        unsafe { &*self.replay_signals }.stopped.store(false, Ordering::SeqCst);
        self.output()?.start().map_err(|e| format!("the replay buffer could not start: {}", e.unwrap_or_else(|| "OBS gave no reason".into())))?;
        self.replay_wanted = true;
        self.output_started();
        Ok(())
    }

    /// An output started: the gaps from here on are of its recording.
    fn output_started(&self) {
        if let Some(frames) = &self.frames {
            frames.output_started();
        }
    }

    /// A28: an NVENC texture encoder that started may have been rerouted by OBS to
    /// the NVENC encoder that copies each frame through system memory; obs-nvenc
    /// logs why while the encoder starts, and nothing else tells.
    fn note_encoder_copy(&mut self) {
        let id = self.encoder().to_string();
        let reason = take_nvenc_texture_failure().filter(|_| id.starts_with("obs_nvenc") && id.ends_with("_tex"));
        let copy = reason.map(|reason| (format!("{}_soft", id.trim_end_matches("_tex")), reason));
        if let Some((soft, reason)) = copy.as_ref().filter(|_| copy != self.encoder_copy) {
            log!("[laurel] video encoder {id} cannot take the frames on the GPU ({reason}); OBS encodes with {soft}, copying each frame through system memory");
        }
        self.encoder_copy = copy;
    }

    /// A28: the encoder OBS uses in place of the texture encoder, and why, or null.
    pub fn encoder_copy(&self) -> Value {
        self.encoder_copy.as_ref().map_or(Value::Null, |(encoder, reason)| json!({ "encoder": encoder, "reason": reason }))
    }

    /// The video encoder in use.
    pub fn encoder(&self) -> &str {
        self.video_choices.get(self.video_index).map_or("", |c| c.id.as_str())
    }

    /// The video encoders that could not be used, with the reason.
    pub fn encoder_fallbacks(&self) -> &[(String, String)] {
        &self.fallbacks
    }

    fn game_ptr(&self) -> *mut c_void {
        Arc::as_ptr(&self.game).cast_mut().cast()
    }

    fn unwatch_game(&mut self) {
        if let (true, Some(capture)) = (self.watching_game, &self.capture) {
            capture.disconnect("hooked", on_game_hooked, self.game_ptr());
            capture.disconnect("unhooked", on_game_unhooked, self.game_ptr());
        }
        self.watching_game = false;
        *self.game.game.lock().unwrap() = None;
    }

    /// Starts or stops the replay buffer; the capture keeps running. A stop returns
    /// at once, and OBS ends the output a moment later (0.3 to 0.9 s, by the
    /// encoder), still active until then. A start meanwhile waits for that end and
    /// records again (issue #31), so the last request counts. The wait has no limit
    /// of its own: if the stop never ends (A25), health.rs ends the engine. A session
    /// is apart from this (see start_session).
    pub fn set_recording(&mut self, enabled: bool) -> Result<(), String> {
        self.output()?; // with --no-output, a stop fails too
        let result = match (enabled, self.stays_active()) {
            (true, false) => self.start_output(),
            (false, true) => {
                self.output()?.stop();
                Ok(())
            }
            _ => Ok(()),
        };
        self.replay_wanted = enabled && result.is_ok();
        self.follow_recording();
        result?;
        log!("[laurel] recording {}", if enabled { "resumed" } else { "paused" });
        Ok(())
    }

    /// Starts to record a session to `path`, a new file in a folder that is created
    /// when it is missing (spec record.full-session), whether the replay buffer runs
    /// or not. As with the replay buffer, the last request counts (issue #31): a
    /// start while a session is ending waits for its end. The same request again
    /// changes nothing, and one for another file while a session records is refused.
    pub fn start_session(&mut self, path: &Path) -> Result<(), String> {
        if !path.is_absolute() {
            return Err(format!("not a full path: {}", path.display()));
        }
        if !self.session()?.wants_start(path)? {
            return Ok(());
        }
        let _starting = self.settle_to_start();
        let file = NewFile::create(path)?;
        self.start_encoders()?;
        self.session()?.start(&file)?;
        file.keep();
        self.output_started();
        self.follow_recording();
        log!("[laurel] session recording to {}", path.display());
        Ok(())
    }

    /// Tells the session to stop. It ends a moment later, when its file is complete
    /// (session.rs tells the app then); with none recording, there is nothing to do.
    pub fn stop_session(&mut self) -> Result<(), String> {
        let session = self.session()?;
        if session.records() {
            session.stop();
            log!("[laurel] session told to stop");
        }
        self.follow_recording();
        Ok(())
    }

    /// The session being recorded or ending, for the app's `status`, or null.
    pub fn session_state(&self) -> Value {
        self.session.as_ref().map_or(Value::Null, SessionOutput::json)
    }

    fn session_records(&self) -> bool {
        self.session.as_ref().is_some_and(SessionOutput::records)
    }

    /// Tells the microphone's thread whether the recorder records a game or the
    /// screen, in the replay buffer or in a session: the microphone is open only then
    /// (A20 of the stability tests), and closes as soon as the last of them is told to
    /// stop (issue #31). A session can also end by an error, with no request to the
    /// recorder: the thread that owns it calls this then (session::when_ended).
    /// Also keeps the frame watch's description of what is recorded (A37): every
    /// change of the capture or of the encoder ends here.
    pub fn follow_recording(&mut self) {
        let now = (self.stays_active() || self.session_records()) && !matches!(self.target, Capture::None);
        if now != self.mic_recording {
            self.mic_recording = now;
            self.send_mic(AudioEvent::Recording(now));
        }
        if let Some(frames) = &self.frames {
            frames.set_description(self.recording_description());
        }
    }

    /// What the recorder records and with which encoder, as the A37 lines say it:
    /// the game's program and how it is captured, the encoder in use (OBS's copy
    /// in place of the NVENC texture encoder, A28) and its kind. A reroute of
    /// another texture encoder to its copy is not seen: OBS's caps stay the
    /// requested encoder's.
    fn recording_description(&self) -> String {
        let what = match &self.target {
            Capture::Game(Some(spec)) => format!("{} by game capture", spec_exe(spec)),
            Capture::Game(None) => "any fullscreen game by game capture".to_string(),
            Capture::Window(spec) => format!("{} by its window", spec_exe(spec)),
            Capture::Monitor { .. } | Capture::MonitorId(_) => "the screen".to_string(),
            Capture::None => "no game".to_string(),
        };
        let (encoder, texture) = match &self.encoder_copy {
            Some((copy, _)) => (copy.as_str(), false),
            None => (self.encoder(), encoder_takes_textures(self.encoder())),
        };
        format!("{what}, encoder {encoder} ({} encoder)", if texture { "texture" } else { "copy" })
    }

    fn send_mic(&self, event: AudioEvent) {
        if let Some(tx) = &self.mic_tx {
            let _ = tx.send(event);
        }
    }

    /// The game being captured, if the game capture source is hooked.
    pub fn game(&self) -> Option<GameInfo> {
        self.game.game.lock().unwrap().clone()
    }

    /// The microphone's state: `{ "state": "off" | "idle" | "starting" | "ok" |
    /// "failed" | "denied" | "missing", "code": <Windows error>, "enabled", "device" }`
    /// (A16, A20; "idle": closed while nothing is recorded, or the recording was told
    /// to stop).
    pub fn microphone(&self) -> Value {
        self.mic_state.lock().unwrap().clone()
    }

    /// Tries the microphone again now (the player allowed it in Windows' settings).
    pub fn retry_microphone(&self) -> Result<(), String> {
        let tx = self.mic_tx.as_ref().ok_or("no microphone")?;
        tx.send(AudioEvent::Retry).map_err(|_| "the microphone thread stopped".to_string())
    }

    /// The player's microphone switch and device (spec audio.mic) and noise
    /// suppression (spec audio.mic-processing): applies to the running recording,
    /// without a restart.
    pub fn set_microphone(&mut self, enabled: Option<bool>, device: Option<String>, noise: Option<MicNoise>) -> Result<(), String> {
        let tx = self.mic_tx.as_ref().ok_or("no microphone (--no-mic)")?;
        let device = device.map(|d| d.trim().to_string()).filter(|d| !d.is_empty());
        let (enabled, device) = (enabled.unwrap_or(self.mic_enabled), device.unwrap_or_else(|| self.mic_device.clone()));
        tx.send(AudioEvent::Choice { enabled, device: device.clone() }).map_err(|_| "the microphone thread stopped".to_string())?;
        self.mic_enabled = enabled;
        self.mic_device = device;
        if let Some(noise) = noise {
            tx.send(AudioEvent::Noise(noise)).map_err(|_| "the microphone thread stopped".to_string())?;
            self.mic_noise = noise;
        }
        Ok(())
    }

    /// The player's microphone switch, device and noise suppression.
    pub fn microphone_choice(&self) -> Value {
        json!({ "enabled": self.mic_enabled, "device": self.mic_device, "noise": self.mic_noise.name() })
    }

    /// The process (or test window) the game audio follows, if any.
    pub fn game_audio(&self) -> Option<String> {
        self.game.audio_bound.lock().unwrap().clone()
    }

    /// Replaces the capture source while recording continues. The game audio follows
    /// the game the app names right away: a game recorded by its window never sends
    /// the hook's "hooked" signal. Without a game, the game audio leaves its channel.
    pub fn switch_capture(&mut self, obs: &Obs, capture: &Capture) -> Result<(), String> {
        if self.promote_probe(capture) {
            return Ok(());
        }
        // A game capture that replaces another one gets another name: OBS names the
        // source in each line, and the old one's last lines can come after the new
        // one's first (A34: laurel_engine_core::hook_stop counts each line for the process of that name).
        let name = match (&self.target, capture) {
            (Capture::Game(_), Capture::Game(_)) if self.capture_name == "capture" => "capture-2",
            _ => "capture",
        };
        let next = create_capture(obs, capture, self.cursor, name)?;
        self.drop_probe();
        self.unwatch_game();
        self.textures.clear();
        if let Some(source) = &next {
            self.watching_game = connect_game_signals(source, capture, &self.game);
            if matches!(capture, Capture::Game(_)) {
                self.textures.register(name, source);
            }
        }
        self.scene.set(next.as_ref());
        self.capture = next; // drops our reference to the previous source
        self.target = capture.clone();
        self.capture_name = name;
        if let Some(audio) = &self.game_audio {
            if let Some(spec) = named_window(capture) {
                audio.update(&follow_settings(spec));
                followed(spec, &self.game);
            }
            if expects_game(capture) {
                audio.set_output_channel(GAME_AUDIO_CHANNEL);
            } else {
                clear_output_channel(GAME_AUDIO_CHANNEL);
                if self.game.audio_bound.lock().unwrap().take().is_some() {
                    log!("[laurel] game audio off: no game");
                }
            }
        }
        self.follow_recording();
        Ok(())
    }

    /// While a game is recorded by its window (the app's fallback when its hook did
    /// not start), tries a game capture of the same window on top of it, or stops
    /// trying. The game capture draws nothing until it hooks the game; then it covers
    /// the window, and switch_capture to that game makes it the capture. The app
    /// keeps the tries short: a waiting game capture logs a few lines every 2 s.
    pub fn set_probe(&mut self, enabled: bool) -> Result<bool, String> {
        if !enabled {
            self.drop_probe();
            return Ok(false);
        }
        if self.probe.is_some() {
            return Ok(true);
        }
        let Capture::Window(spec) = &self.target else {
            return Err("not recording a game by its window".into());
        };
        let spec = spec.clone();
        let source = game_capture("game-try", Some(&spec), self.cursor)?;
        connect_game_signals(&source, &Capture::Game(Some(spec.clone())), &self.game);
        self.textures.register("game-try", &source);
        self.scene.set_top(Some(&source));
        log!("[laurel] trying the game hook over the window capture");
        self.probe = Some((spec, source));
        Ok(true)
    }

    /// Whether a game capture is being tried over the window capture.
    pub fn probing(&self) -> bool {
        self.probe.is_some()
    }

    /// Makes the tried game capture the capture once it hooked the game the app now
    /// names: no second hook, and the window capture (with the border Windows 10
    /// draws around it) goes away.
    fn promote_probe(&mut self, capture: &Capture) -> bool {
        let Capture::Game(Some(spec)) = capture else { return false };
        if !self.probe.as_ref().is_some_and(|(window, _)| window == spec) || self.game().is_none() {
            return false;
        }
        let Some((_, probe)) = self.probe.take() else { return false };
        self.scene.promote_top(&probe);
        self.capture = Some(probe); // drops the window capture
        self.watching_game = true; // set_probe connected its signals
        self.target = capture.clone();
        self.capture_name = "game-try";
        log!("[laurel] the game capture took over from the window capture");
        self.follow_recording();
        true
    }

    /// Stops trying the game capture over the window capture.
    fn drop_probe(&mut self) {
        let Some((_, probe)) = self.probe.take() else { return };
        self.textures.unregister("game-try");
        probe.disconnect("hooked", on_game_hooked, self.game_ptr());
        probe.disconnect("unhooked", on_game_unhooked, self.game_ptr());
        self.scene.set_top(None);
        if !self.watching_game {
            *self.game.game.lock().unwrap() = None;
        }
        log!("[laurel] stopped trying the game hook");
    }

    /// Shows or hides the mouse cursor in the current capture and the next ones,
    /// without restarting it. Each capture kind names the setting differently;
    /// sources ignore settings they do not have.
    pub fn set_cursor(&mut self, cursor: bool) {
        self.cursor = cursor;
        for source in self.capture.iter().chain(self.probe.as_ref().map(|(_, probe)| probe)) {
            source.update(&Data::new().bool("capture_cursor", cursor).bool("cursor", cursor));
        }
        log!("[laurel] cursor {}", if cursor { "shown" } else { "hidden" });
    }

    pub fn cursor(&self) -> bool {
        self.cursor
    }

    /// Chooses what track 1 mixes, while recording continues (the next clips have
    /// it). The PC audio already holds the game, so with it the game source stays on
    /// track 2 only; the PC capture exists only while this mix is chosen.
    pub fn set_mix(&mut self, mix: AudioMix) -> Result<(), String> {
        self.output()?;
        let pc = mix == AudioMix::PcMic && self.desktop_audio;
        if pc && self.pc_audio.is_none() {
            let source = Source::new("wasapi_output_capture", "pc-audio", &Data::new().str("device_id", "default"))?;
            source.set_audio_mixers(MIX_TRACK);
            source.set_output_channel(PC_AUDIO_CHANNEL);
            self.pc_audio = Some(source);
        } else if !pc {
            if let Some(source) = self.pc_audio.take() {
                clear_output_channel(PC_AUDIO_CHANNEL);
                drop(source);
            }
        }
        if let Some(game) = &self.game_audio {
            game.set_audio_mixers(GAME_TRACK | if mix == AudioMix::PcMic { 0 } else { MIX_TRACK });
        }
        self.send_mic(AudioEvent::Mixers(MIC_TRACK | if mix == AudioMix::Game { 0 } else { MIX_TRACK }));
        self.mix = mix;
        log!("[laurel] audio mix {} (track 1)", mix.name());
        Ok(())
    }

    pub fn audio_mix(&self) -> AudioMix {
        self.mix
    }

    fn output(&self) -> Result<&Output, String> {
        self.output.as_ref().ok_or_else(|| "not recording (--no-output)".to_string())
    }

    fn session(&self) -> Result<&SessionOutput, String> {
        self.session.as_ref().ok_or_else(|| "not recording (--no-output)".to_string())
    }

    pub fn capture_size(&self) -> (u32, u32) {
        self.capture.as_ref().map_or((0, 0), Source::size)
    }

    /// Saves the replay buffer to a file and returns its path (spec record.replay-buffer).
    pub fn save_clip(&self, timeout: Duration) -> Result<PathBuf, String> {
        let output = self.output()?;
        while self.replay_rx.try_recv().is_ok() {}
        // Nor does it answer at a gap in the video (A41), before or after it is found.
        const AT_A_GAP: &str = "not recording: the recording starts again after a gap in the video, as when the PC sleeps";
        if gap::pending() || self.gap.is_some() {
            return Err(AT_A_GAP.into());
        }
        // Told to stop, the replay buffer is still active for a moment, and it ends
        // without answering a save asked for then (issue #32).
        if !self.stays_active() {
            return Err("not recording: no game is being captured".into());
        }
        output.call("save", None)?;
        let asked = Instant::now();
        let mut signal = self.replay_rx.recv_timeout(timeout);
        if let Ok(ReplaySignal::Stopped) = signal {
            // A clip already being written is completed all the same, and OBS says that it
            // is saved right after.
            let left = if output.writes_clip()? { timeout.saturating_sub(asked.elapsed()) } else { Duration::from_millis(100) };
            signal = self.replay_rx.recv_timeout(left).or(signal);
        }
        match signal {
            Ok(ReplaySignal::Saved) => {}
            Ok(ReplaySignal::Stopped) if gap::pending() => return Err(AT_A_GAP.into()),
            Ok(ReplaySignal::Stopped) => return Err("not recording: the replay buffer stopped before the clip was saved".into()),
            Err(_) => return Err("timed out waiting for the replay to be saved".into()),
        }
        let path = output.call("get_last_replay", Some("path"))?.map(PathBuf::from).ok_or_else(|| "replay saved but no path reported".to_string())?;
        // A38: the first step of a save after OBS's "Wrote replay buffer" line.
        log!("[laurel] clip: path from OBS: {}", path.display());
        Ok(path)
    }

    pub fn output_size(&self) -> (u32, u32) {
        self.output_size
    }

    /// Writes the next composited frame as PNG, scaled to `size` (spec
    /// record.screenshots; also used for clip thumbnails).
    pub fn screenshot(&self, path: &Path, size: (u32, u32), timeout: Duration) -> Result<(u32, u32), String> {
        let (width, height) = size;
        let shot = Box::new(Shot { width, height, frame: Mutex::new(None), ready: Condvar::new() });
        let param: *mut c_void = (&*shot as *const Shot).cast_mut().cast();
        let conversion = ffi::video_scale_info {
            format: ffi::VIDEO_FORMAT_RGBA,
            width,
            height,
            range: ffi::VIDEO_RANGE_FULL,
            colorspace: ffi::VIDEO_CS_709,
        };
        unsafe { ffi::obs_add_raw_video_callback(&conversion, on_raw_frame, param) };
        let frame = {
            let guard = shot.frame.lock().unwrap();
            let (mut guard, _) = shot.ready.wait_timeout_while(guard, timeout, |f| f.is_none()).unwrap();
            guard.take()
        };
        unsafe { ffi::obs_remove_raw_video_callback(on_raw_frame, param) };
        let rgba = frame.ok_or("timed out waiting for a frame")?;
        write_png(path, width, height, &rgba)?;
        Ok((width, height))
    }

    pub fn frames_dropped(&self) -> i32 {
        self.output.as_ref().map_or(0, Output::frames_dropped)
    }

    /// Whether the replay buffer runs, as OBS says it: one told to stop still does
    /// for a moment.
    pub fn active(&self) -> bool {
        self.output.as_ref().is_some_and(Output::active)
    }

    /// Whether the replay buffer runs and was not told to stop.
    fn stays_active(&self) -> bool {
        self.active() && self.replay_wanted
    }

    /// The outputs, for the health watch (A25); none with --no-output.
    pub fn watched_outputs(&self) -> Vec<WatchedOutput> {
        self.output.as_ref().zip(self.session.as_ref()).map_or(vec![], |(output, session)| watched(output, session))
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        // First, while everything it records is still there; its file is complete once
        // the field is dropped.
        if let Some(session) = self.session.as_ref().filter(|s| s.records()) {
            session.stop();
        }
        // The engine's orderly end clears no stop signal (the owner's decision of
        // 2026-11-11 leaves that open): the sources below stop without the watch.
        self.hook_stop.stop();
        self.drop_probe();
        self.unwatch_game();
        // Closing the channel ends the binder, which releases its source reference.
        *self.game.binder.lock().unwrap() = None;
        if let Some(thread) = self.binder_thread.take() {
            let _ = thread.join();
        }
        // Closing both senders ends the microphone thread and its source reference.
        watch_audio_events(None);
        self.mic_tx = None;
        if let Some(thread) = self.mic_thread.take() {
            let _ = thread.join();
        }
        // Closing the log watch ends the texture thread; the sources it held go too.
        self.textures.clear();
        watch_shared_texture_failures(None);
        if let Some(thread) = self.texture_thread.take() {
            let _ = thread.join();
        }
        if let Some(output) = &self.output {
            output.stop();
        }
        for ch in [VIDEO_CHANNEL, GAME_AUDIO_CHANNEL, PC_AUDIO_CHANNEL, MIC_CHANNEL] {
            clear_output_channel(ch);
        }
        // The outputs end here, before what their callbacks use, and with the frame watch
        // still on: a gap in the video ends them too (A41).
        self.output = None;
        self.session = None;
        if let Some(frames) = self.frames.take() {
            frames.stop();
        }
        unsafe { drop(Box::from_raw(self.replay_signals)) };
    }
}

unsafe extern "C" fn on_game_hooked(data: *mut c_void, cd: *mut ffi::calldata_t) {
    let get = |key: &str| {
        let k = cstr(key);
        let mut s = std::ptr::null();
        if ffi::calldata_get_string(cd, k.as_ptr(), &mut s) { opt_string(s).unwrap_or_default() } else { String::new() }
    };
    let game = GameInfo { title: get("title"), class: get("class"), exe: get("executable") };
    log!("[laurel] game hooked: {} ({})", game.exe, game.title);
    let watch = &*(data as *const GameWatch);
    // Store first, then notify; the binder registers first, then reads. Either way
    // the game reaches the binder (at worst twice, which is harmless).
    *watch.game.lock().unwrap() = Some(game.clone());
    if let Some(binder) = watch.binder.lock().unwrap().as_ref() {
        let _ = binder.send(game);
    }
}

unsafe extern "C" fn on_game_unhooked(data: *mut c_void, _cd: *mut ffi::calldata_t) {
    log!("[laurel] game unhooked");
    *(*(data as *const GameWatch)).game.lock().unwrap() = None;
}

/// Connects the game capture's "hooked" and "unhooked" signals; other capture
/// kinds have none. Returns whether it connected.
fn connect_game_signals(source: &Source, capture: &Capture, watch: &Arc<GameWatch>) -> bool {
    if !matches!(capture, Capture::Game(_)) {
        return false;
    }
    let data = Arc::as_ptr(watch).cast_mut().cast();
    source.connect("hooked", on_game_hooked, data);
    source.connect("unhooked", on_game_unhooked, data);
    true
}

/// Points the game audio source at each newly hooked game. Runs on its own thread
/// because the "hooked" signal comes from the graphics thread.
fn spawn_audio_binder(source: SharedSource, watch: Arc<GameWatch>) -> JoinHandle<()> {
    let (tx, rx) = channel::<GameInfo>();
    *watch.binder.lock().unwrap() = Some(tx.clone());
    // A game hooked before the binder existed is bound right away.
    if let Some(game) = watch.game.lock().unwrap().clone() {
        let _ = tx.send(game);
    }
    drop(tx);
    std::thread::spawn(move || {
        for game in rx {
            let spec = window_spec(&game);
            source.update(&follow_settings(&spec));
            followed(&spec, &watch);
        }
    })
}

struct Shot {
    width: u32,
    height: u32,
    frame: Mutex<Option<Vec<u8>>>,
    ready: Condvar,
}

unsafe extern "C" fn on_raw_frame(param: *mut c_void, frame: *mut ffi::video_data) {
    let shot = &*(param as *const Shot);
    let mut slot = shot.frame.lock().unwrap();
    if slot.is_some() {
        return;
    }
    let frame = &*frame;
    let row = shot.width as usize * 4;
    let stride = frame.linesize[0] as usize;
    let mut rgba = Vec::with_capacity(row * shot.height as usize);
    for y in 0..shot.height as usize {
        let line = std::slice::from_raw_parts(frame.data[0].add(y * stride), row);
        rgba.extend_from_slice(line);
    }
    *slot = Some(rgba);
    shot.ready.notify_all();
}

fn write_png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(rgba).map_err(|e| e.to_string())
}

pub fn format_stats(obs: &Obs, rec: &Recorder) -> String {
    let s = obs.stats();
    let (cw, ch) = rec.capture_size();
    format!(
        "capture={cw}x{ch} active_fps={:.2} avg_frame_ms={:.3} lagged={} skipped={}/{} output_dropped={} output_active={} encoder={}{} recording=\"{}\" session={}",
        s.active_fps,
        s.average_frame_time_ms,
        s.lagged_frames,
        s.skipped_frames,
        s.total_frames,
        rec.frames_dropped(),
        rec.active(),
        rec.encoder(),
        // A28: the encoder OBS uses in place of a texture encoder that could not start.
        rec.encoder_copy.as_ref().map_or(String::new(), |(copy, _)| format!(" (as {copy})")),
        // A37: what the frame watch's lines would say is recorded.
        rec.recording_description(),
        rec.session_state()
    )
}

/// The capture source for `capture`, named `name`.
fn create_capture(obs: &Obs, capture: &Capture, cursor: bool, name: &str) -> Result<Option<Source>, String> {
    let source = match capture {
        Capture::None => return Ok(None),
        Capture::Monitor { index, method } => {
            let monitors = obs.source_list_property("monitor_capture", "monitor_id");
            let (label, id) = monitors
                .get(*index)
                .ok_or_else(|| format!("monitor {index} not found ({} available)", monitors.len()))?;
            log!("[laurel] capturing monitor {index}: {label}");
            Source::new(
                "monitor_capture",
                name,
                &Data::new().str("monitor_id", id).int("method", *method).bool("capture_cursor", cursor),
            )?
        }
        Capture::MonitorId(id) => {
            // An empty id means the primary monitor.
            let monitors = obs.source_list_property("monitor_capture", "monitor_id");
            let (label, id) = monitors
                .iter()
                .find(|(label, value)| if id.is_empty() { label.contains("Primary Monitor") } else { value == id })
                .or(monitors.first().filter(|_| id.is_empty()))
                .cloned()
                .ok_or_else(|| format!("monitor {id} not found ({} available)", monitors.len()))?;
            log!("[laurel] capturing monitor {label}");
            Source::new("monitor_capture", name, &Data::new().str("monitor_id", &id).int("method", 0).bool("capture_cursor", cursor))?
        }
        // Windows Graphics Capture (method 2) also captures Direct3D windows, which
        // the BitBlt method shows black; the window is found by executable when its
        // title changes.
        Capture::Window(spec) => Source::new(
            "window_capture",
            name,
            &Data::new().str("window", spec).int("priority", MATCH_TITLE_THEN_EXE).bool("cursor", cursor).int("method", 2).bool("client_area", true),
        )?,
        Capture::Game(window) => game_capture(name, window.as_deref(), cursor)?,
    };
    Ok(Some(source))
}

/// A game capture of `window` (a libobs window spec), or of any fullscreen game.
fn game_capture(name: &str, window: Option<&str>, cursor: bool) -> Result<Source, String> {
    let settings = match window {
        Some(spec) => Data::new().str("capture_mode", "window").str("window", spec).int("priority", MATCH_TITLE_THEN_EXE),
        None => Data::new().str("capture_mode", "any_fullscreen"),
    };
    Source::new("game_capture", name, &settings.bool("capture_cursor", cursor).bool("anti_cheat_hook", true))
}
