//! User settings kept in `<work-dir>/settings.json`: in-game notices and sounds
//! (overlay.in-game, alerts.sound), storage (storage.location, storage.limits), the
//! first-run startup question (app.startup), the games the user added or ignored
//! (game.manual-add), the hotkeys (clip.hotkeys), recording on or off
//! (record.toggle), clips only or whole sessions (record.full-session, clips by
//! default), the mouse cursor (capture.cursor), screen recording
//! (capture.screen, off by default per D13), the video and the clip length
//! (quality.encoding, record.replay-buffer), and what the clips' main audio track
//! mixes (audio.separate-tracks), the microphone switch and device (audio.mic),
//! the microphone's noise suppression (audio.mic-processing, off by default),
//! whether Laurel checks for updates (stage 6 plan) and whether it offers test
//! versions too (app.updates, off by default), the interface language, whether the
//! interface moves (app.animations), how long deleted items wait in Recently deleted
//! (library.trash), and the automatic clips of Steam achievements
//! (autoclip.steam-achievements). Missing or invalid fields fall back to the defaults.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::{json, Value};

pub use crate::games::{CustomGame, IgnoredGame};
use crate::games::UserGames;
use crate::hotkeys::{self, Replaced, Stored};

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub overlay: bool,
    pub sounds: bool,
    /// 0 to 100.
    pub volume: u8,
    /// Capture folder; empty means the default, Videos\Laurel.
    pub folder: String,
    /// File name pattern with the fields {game}, {date} and {time}.
    pub naming: String,
    /// The size limit of the clips and screenshots.
    pub limit_enabled: bool,
    pub limit_gb: u32,
    /// The size limit of the sessions, which count in no other.
    pub session_limit_enabled: bool,
    pub session_limit_gb: u32,
    /// Removed files go to the Recycle Bin instead of being deleted, but the sessions.
    pub recycle: bool,
    /// Recording pauses below this much free space on the capture drive.
    pub min_free_gb: u32,
    /// Days a deleted item waits in Recently deleted (library.trash): 1, 7, 15 or 30.
    pub deleted_days: u32,
    /// Whether the user already answered "start with Windows?".
    pub autostart_asked: bool,
    pub custom_games: Vec<CustomGame>,
    pub ignored_games: Vec<IgnoredGame>,
    /// Hotkeys as text (see hotkeys.rs), checked when loaded.
    pub hotkey_clip: String,
    pub hotkey_screenshot: String,
    /// Empty when not set.
    pub hotkey_toggle: String,
    pub recording_enabled: bool,
    /// What is recorded of a game (spec record.full-session): "clips", its last
    /// seconds, or "session", all of it.
    pub recording_mode: String,
    pub show_cursor: bool,
    pub screen_recording: bool,
    /// monitor_capture device id; empty for the primary monitor.
    pub screen_monitor: String,
    pub screen_game_switch: bool,
    /// Video encoder: auto, or a family (nvenc, amf, qsv, x264).
    pub video_encoder: String,
    /// h264, hevc or av1; H.264 is the fallback.
    pub video_codec: String,
    /// cbr or vbr.
    pub video_rate: String,
    /// quality, balanced or performance, mapped to each encoder's presets.
    pub video_preset: String,
    pub video_bitrate: u32,
    /// Output height; 0 records at the monitor's size.
    pub video_height: u32,
    pub video_fps: u32,
    /// Replay buffer length in seconds.
    pub clip_secs: u32,
    /// Track 1: game, game-mic or pc-mic (D12 revised); tracks 2 and 3 stay the game
    /// and the microphone.
    pub audio_mix: String,
    /// The microphone switch and device (spec audio.mic): "default" is Windows'
    /// default communications device, else an id from the engine's listMicrophones.
    pub mic_enabled: bool,
    pub mic_device: String,
    /// Noise suppression on the microphone (spec audio.mic-processing): off, speex
    /// or rnnoise; off by default (owner's decision of 2026-11-07).
    pub mic_noise: String,
    /// Ask for a new version a little after each start.
    pub check_updates: bool,
    /// Offer the test versions too, not only the stable ones (updates.rs).
    pub test_versions: bool,
    /// system, en or pt-BR (see i18n.rs).
    pub language: String,
    /// Movement in Laurel's windows, the notices over games too (spec app.animations);
    /// without it when Windows has its own animation effects off.
    pub animations: bool,
    /// Automatic clips (autoclip.steam-achievements): the main switch, the Steam
    /// achievements group and its three events (any, under 10%, under 5% of the
    /// players), the Steam games left out, and the auto-clip sound.
    pub auto_clip: bool,
    pub steam_achievements: bool,
    pub steam_any: bool,
    pub steam_rare: bool,
    pub steam_ultra: bool,
    pub steam_excluded: Vec<IgnoredGame>,
    pub auto_clip_sound: bool,
}

pub const DEFAULT_NAMING: &str = "{game} {date} {time}";
pub const DEFAULT_HOTKEY_CLIP: &str = "F8";
pub const DEFAULT_HOTKEY_SCREENSHOT: &str = "Shift+F8";
/// The `recording_mode` that records whole sessions.
const SESSION_MODE: &str = "session";
/// The choices for `deleted_days`, decided by the owner on 2026-10-25.
pub const DELETED_DAYS: [u32; 4] = [1, 7, 15, 30];
/// The values of the language setting; "system" follows Windows (the app's i18n.rs).
pub const LANGUAGES: &[&str] = &["system", "en", "pt-BR"];

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            // Off since 0.1.0-rc.3: a notice over the game takes it out of
            // independent flip while it shows (owner's decision of 2026-10-26).
            overlay: false,
            sounds: true,
            volume: 70,
            folder: String::new(),
            naming: DEFAULT_NAMING.into(),
            limit_enabled: true,
            limit_gb: 50,
            session_limit_enabled: true,
            session_limit_gb: 50,
            recycle: true,
            min_free_gb: 2,
            deleted_days: 7,
            autostart_asked: false,
            custom_games: vec![],
            ignored_games: vec![],
            hotkey_clip: DEFAULT_HOTKEY_CLIP.into(),
            hotkey_screenshot: DEFAULT_HOTKEY_SCREENSHOT.into(),
            hotkey_toggle: String::new(),
            recording_enabled: true,
            recording_mode: "clips".into(),
            show_cursor: true,
            screen_recording: false,
            screen_monitor: String::new(),
            screen_game_switch: true,
            video_encoder: "auto".into(),
            video_codec: "h264".into(),
            video_rate: "cbr".into(),
            video_preset: "balanced".into(),
            video_bitrate: 20000,
            video_height: 0,
            video_fps: 60,
            clip_secs: 30,
            audio_mix: "game-mic".into(),
            mic_enabled: true,
            mic_device: "default".into(),
            mic_noise: "off".into(),
            check_updates: true,
            test_versions: false,
            language: "system".into(),
            animations: true,
            auto_clip: true,
            steam_achievements: true,
            steam_any: false,
            steam_rare: true,
            steam_ultra: true,
            steam_excluded: vec![],
            auto_clip_sound: true,
        }
    }
}

impl Settings {
    pub fn from_json(v: &Value) -> Settings {
        Settings::from_json_checked(v).0
    }

    /// The settings, and the stored hotkeys that are refused since an update and
    /// went back to their default or to none (idea 14), for the notice.
    pub fn from_json_checked(v: &Value) -> (Settings, Vec<Replaced>) {
        let d = Settings::default();
        let flag = |key: &str, default: bool| v[key].as_bool().unwrap_or(default);
        let number = |key: &str, default: u32, max: u64| v[key].as_u64().map_or(default, |n| n.min(max) as u32);
        let text = |key: &str, default: &str| v[key].as_str().map_or(default.to_string(), |s| s.trim().to_string());
        let choice = |key: &str, allowed: &[&str], default: &str| v[key].as_str().filter(|s| allowed.contains(s)).unwrap_or(default).to_string();
        let pairs = |key: &str, a: &str, b: &str| -> Vec<(String, String)> {
            v[key].as_array().into_iter().flatten().filter_map(|e| Some((e[a].as_str()?.to_string(), e[b].as_str()?.to_string()))).collect()
        };
        let (hotkeys, replaced) = stored_hotkeys(v, &d);
        let [hotkey_clip, hotkey_screenshot, hotkey_toggle] = hotkeys;
        let settings = Settings {
            // Stored as "overlayNotices" since 0.1.0-rc.3; the old "overlay" key is
            // ignored, so the new default reaches the earlier installs once.
            overlay: flag("overlayNotices", d.overlay),
            sounds: flag("sounds", d.sounds),
            volume: number("volume", d.volume as u32, 100) as u8,
            folder: text("folder", &d.folder),
            naming: Some(text("naming", &d.naming)).filter(|s| !s.is_empty()).unwrap_or(d.naming),
            limit_enabled: flag("limitEnabled", d.limit_enabled),
            limit_gb: number("limitGb", d.limit_gb, 100_000).max(1),
            session_limit_enabled: flag("sessionLimitEnabled", d.session_limit_enabled),
            session_limit_gb: number("sessionLimitGb", d.session_limit_gb, 100_000).max(1),
            recycle: flag("recycle", d.recycle),
            min_free_gb: number("minFreeGb", d.min_free_gb, 1000),
            deleted_days: Some(number("deletedDays", d.deleted_days, 30)).filter(|n| DELETED_DAYS.contains(n)).unwrap_or(d.deleted_days),
            autostart_asked: flag("autostartAsked", d.autostart_asked),
            custom_games: pairs("customGames", "path", "name").into_iter().map(|(path, name)| CustomGame { path, name }).collect(),
            ignored_games: pairs("ignoredGames", "key", "name").into_iter().map(|(key, name)| IgnoredGame { key, name }).collect(),
            hotkey_clip,
            hotkey_screenshot,
            hotkey_toggle,
            recording_enabled: flag("recordingEnabled", d.recording_enabled),
            recording_mode: choice("recordingMode", &["clips", SESSION_MODE], &d.recording_mode),
            show_cursor: flag("showCursor", d.show_cursor),
            screen_recording: flag("screenRecording", d.screen_recording),
            screen_monitor: text("screenMonitor", &d.screen_monitor),
            screen_game_switch: flag("screenGameSwitch", d.screen_game_switch),
            video_encoder: choice("videoEncoder", &["auto", "nvenc", "amf", "qsv", "x264"], &d.video_encoder),
            video_codec: choice("videoCodec", &["h264", "hevc", "av1"], &d.video_codec),
            video_rate: choice("videoRate", &["cbr", "vbr"], &d.video_rate),
            video_preset: choice("videoPreset", &["quality", "balanced", "performance"], &d.video_preset),
            video_bitrate: number("videoBitrate", d.video_bitrate, 200_000).max(1000),
            video_height: number("videoHeight", d.video_height, 4320),
            video_fps: number("videoFps", d.video_fps, 360).max(10),
            clip_secs: number("clipSecs", d.clip_secs, 600).max(5),
            audio_mix: choice("audioMix", &["game", "game-mic", "pc-mic"], &d.audio_mix),
            mic_enabled: flag("micEnabled", d.mic_enabled),
            mic_device: Some(text("micDevice", &d.mic_device)).filter(|s| !s.is_empty()).unwrap_or(d.mic_device),
            mic_noise: choice("micNoise", &["off", "speex", "rnnoise"], &d.mic_noise),
            check_updates: flag("checkUpdates", d.check_updates),
            test_versions: flag("testVersions", d.test_versions),
            language: choice("language", LANGUAGES, &d.language),
            animations: flag("animations", d.animations),
            auto_clip: flag("autoClip", d.auto_clip),
            steam_achievements: flag("steamAchievements", d.steam_achievements),
            steam_any: flag("steamAny", d.steam_any),
            steam_rare: flag("steamRare", d.steam_rare),
            steam_ultra: flag("steamUltra", d.steam_ultra),
            steam_excluded: pairs("steamExcluded", "key", "name").into_iter().map(|(key, name)| IgnoredGame { key, name }).collect(),
            auto_clip_sound: flag("autoClipSound", d.auto_clip_sound),
        };
        (settings, replaced)
    }

    /// The user's own game lists, for the game classification.
    pub fn user_games(&self) -> UserGames<'_> {
        UserGames { custom: &self.custom_games, ignored: &self.ignored_games }
    }

    /// Whether whole sessions of the games are recorded (spec record.full-session).
    pub fn records_sessions(&self) -> bool {
        self.recording_mode == SESSION_MODE
    }

    /// About how many bytes an hour of a session takes: its video's, which are nearly
    /// all of them.
    pub fn session_bytes_per_hour(&self) -> u64 {
        u64::from(self.video_bitrate) * 1000 / 8 * 3600
    }

    /// Whether the video or the clip length differ: the engine restarts with them.
    pub fn video_differs(&self, other: &Settings) -> bool {
        (&self.video_encoder, &self.video_codec, &self.video_rate, &self.video_preset, self.video_bitrate, self.video_height, self.video_fps, self.clip_secs)
            != (&other.video_encoder, &other.video_codec, &other.video_rate, &other.video_preset, other.video_bitrate, other.video_height, other.video_fps, other.clip_secs)
    }

    pub fn to_json(&self) -> Value {
        json!({
            "overlayNotices": self.overlay,
            "sounds": self.sounds,
            "volume": self.volume,
            "folder": self.folder,
            "naming": self.naming,
            "limitEnabled": self.limit_enabled,
            "limitGb": self.limit_gb,
            "sessionLimitEnabled": self.session_limit_enabled,
            "sessionLimitGb": self.session_limit_gb,
            "recycle": self.recycle,
            "minFreeGb": self.min_free_gb,
            "deletedDays": self.deleted_days,
            "autostartAsked": self.autostart_asked,
            "customGames": self.custom_games.iter().map(|g| json!({ "path": g.path, "name": g.name })).collect::<Vec<_>>(),
            "ignoredGames": self.ignored_games.iter().map(|g| json!({ "key": g.key, "name": g.name })).collect::<Vec<_>>(),
            "hotkeyClip": self.hotkey_clip,
            "hotkeyScreenshot": self.hotkey_screenshot,
            "hotkeyToggle": self.hotkey_toggle,
            "recordingEnabled": self.recording_enabled,
            "recordingMode": self.recording_mode,
            "showCursor": self.show_cursor,
            "screenRecording": self.screen_recording,
            "screenMonitor": self.screen_monitor,
            "screenGameSwitch": self.screen_game_switch,
            "videoEncoder": self.video_encoder,
            "videoCodec": self.video_codec,
            "videoRate": self.video_rate,
            "videoPreset": self.video_preset,
            "videoBitrate": self.video_bitrate,
            "videoHeight": self.video_height,
            "videoFps": self.video_fps,
            "clipSecs": self.clip_secs,
            "audioMix": self.audio_mix,
            "micEnabled": self.mic_enabled,
            "micDevice": self.mic_device,
            "micNoise": self.mic_noise,
            "checkUpdates": self.check_updates,
            "testVersions": self.test_versions,
            "language": self.language,
            "animations": self.animations,
            "autoClip": self.auto_clip,
            "steamAchievements": self.steam_achievements,
            "steamAny": self.steam_any,
            "steamRare": self.steam_rare,
            "steamUltra": self.steam_ultra,
            "steamExcluded": self.steam_excluded.iter().map(|g| json!({ "key": g.key, "name": g.name })).collect::<Vec<_>>(),
            "autoClipSound": self.auto_clip_sound,
        })
    }
}

/// The stored hotkeys of clip, screenshot and recording on/off, checked against
/// the rules (laurel_app_core::hotkeys::load); "" for none.
fn stored_hotkeys(v: &Value, d: &Settings) -> ([String; 3], Vec<Replaced>) {
    let stored = |action, key: &str, default| Stored { action, text: v[key].as_str(), default };
    let loaded = hotkeys::load(&[stored("clip", "hotkeyClip", &d.hotkey_clip), stored("screenshot", "hotkeyScreenshot", &d.hotkey_screenshot), stored("toggle", "hotkeyToggle", &d.hotkey_toggle)]);
    let mut texts = loaded.hotkeys.into_iter().map(|c| c.map_or_else(String::new, |c| c.name()));
    ([(); 3].map(|_| texts.next().unwrap_or_default()), loaded.replaced)
}

/// The settings file and its current content, shared by the app's parts.
pub struct Store {
    path: PathBuf,
    current: Mutex<Settings>,
    /// The stored hotkeys the file had that are refused since an update.
    replaced_hotkeys: Vec<Replaced>,
}

impl Store {
    pub fn open(path: &Path) -> Store {
        let (current, replaced_hotkeys) = std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .map(|v| Settings::from_json_checked(&v))
            .unwrap_or_default();
        Store { path: path.to_path_buf(), current: Mutex::new(current), replaced_hotkeys }
    }

    /// The stored hotkeys that are refused since an update and were replaced when
    /// the file was read; the file keeps them until the settings are saved.
    pub fn replaced_hotkeys(&self) -> &[Replaced] {
        &self.replaced_hotkeys
    }

    pub fn get(&self) -> Settings {
        self.current.lock().unwrap().clone()
    }

    pub fn set(&self, settings: Settings) -> std::io::Result<()> {
        let mut current = self.current.lock().unwrap();
        *current = settings;
        std::fs::write(&self.path, serde_json::to_string_pretty(&current.to_json()).unwrap_or_default())
    }
}
