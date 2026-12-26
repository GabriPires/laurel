//! Laurel desktop app (PoC-U1): tray icon, main window, global hotkeys and the
//! supervision of the laurel-engine process, which it drives over JSON-RPC.
//!
//! Specs: app.startup, clip.hotkeys, game.detection, game.manual-add, overlay.in-game, alerts.sound, library.*,
//! edit.trim, share.local, storage.location, storage.limits (wiki/specs/).
//! Options: `--minimized` starts in the tray; `--selftest` runs a scripted check and
//! exits (results in app.log). Environment overrides for development: LAUREL_ENGINE
//! (engine executable, inside its OBS runtime), LAUREL_WORK_DIR,
//! LAUREL_CAPTURE (a fixed target instead of game detection), LAUREL_OVERLAY_CAPTURABLE=1 (overlay visible to capture),
//! LAUREL_FFMPEG (ffmpeg.exe), LAUREL_START_VIEW (library | clips | screenshots | settings[:<page>]).
#![windows_subsystem = "windows"]

mod detect;
mod engine;
mod games;
mod hotkeys;
mod i18n;
mod library;
mod log;
mod media;
mod overlay;
mod sessions;
mod share;
mod sound;
mod steam;
mod storage;
mod tray_icons;
mod updates;

use laurel_app_win as win;
use laurel_app_core::{mp4, settings};

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::Wry;
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Listener, Manager, RunEvent, WindowEvent};

use detect::{Detector, Mode};
use engine::{Engine, EngineConfig};
use hotkeys::{Combo, Hotkeys};
use laurel_app_core::clip::{self, Admission, Answer, ClipCooldown, ClipOutcome, Refusal, RequestError, Source as ClipSource, CLIP_TIMEOUT, PING_TIMEOUT};
use laurel_app_core::sessions::{clock, put_marker, Marker, NotMarked};
use i18n::t;
use library::{Dirs, Library};
use log::log;
use overlay::{Kind, Notifier};
use sessions::{EngineEvents, SessionRecovery};
use settings::{CustomGame, IgnoredGame, Settings, Store};
use storage::Storage;

const SHOT_TIMEOUT: Duration = Duration::from_secs(10);
/// How often the free space of the capture drive is checked.
const DISK_CHECK: Duration = Duration::from_secs(15);
/// Name of the value under the Run key (spec app.startup).
const AUTOSTART_NAME: &str = "Laurel";

/// The tray menu items, relabeled when the hotkeys or the language change, and when a
/// session starts or ends.
struct TrayItems {
    open: MenuItem<Wry>,
    toggle: CheckMenuItem<Wry>,
    clip: MenuItem<Wry>,
    shot: MenuItem<Wry>,
    quit: MenuItem<Wry>,
}

/// The hotkey actions; "toggle" (record.toggle) has no hotkey by default.
const HOTKEY_ACTIONS: [&str; 3] = ["clip", "screenshot", "toggle"];

fn hotkey_text<'a>(settings: &'a Settings, action: &str) -> &'a str {
    match action {
        "clip" => &settings.hotkey_clip,
        "screenshot" => &settings.hotkey_screenshot,
        _ => &settings.hotkey_toggle,
    }
}

fn bindings(settings: &Settings) -> Vec<(&'static str, Combo)> {
    HOTKEY_ACTIONS.into_iter().filter_map(|action| Some((action, Combo::parse(hotkey_text(settings, action))?))).collect()
}

/// The hotkey of an action as shown, with " (…)" around it, or nothing when unset.
fn hotkey_suffix(settings: &Settings, action: &str) -> String {
    Combo::parse(hotkey_text(settings, action)).map_or_else(String::new, |c| format!(" ({})", hotkeys::label(&c)))
}

fn hotkeys_json(app: &AppHandle) -> Value {
    let Some(hotkeys) = app.try_state::<Hotkeys>() else { return json!({ "available": false }) };
    let mut v = json!({ "available": true, "capturing": hotkeys.capturing() });
    let bound = hotkeys.bindings();
    for action in HOTKEY_ACTIONS {
        v[action] = bound.iter().find(|(a, _)| *a == action).map_or(Value::Null, |(_, c)| json!({ "combo": c.name(), "label": hotkeys::label(c) }));
    }
    // Idea 14: the stored hotkeys this start replaced, noted on the Shortcuts page.
    v["replaced"] = app.state::<Arc<Store>>().replaced_hotkeys().iter().map(hotkeys::replaced_text).collect();
    v
}

/// Idea 14: a stored hotkey that an update made a refused one went back to its
/// default, or to none; the player is told once, over the screen, and the settings
/// are saved so that the next start has nothing to tell. Called when the overlay
/// listens for notices ("overlay-ready"): one sent before would be lost.
fn announce_replaced_hotkeys(app: &AppHandle) {
    let store = app.state::<Arc<Store>>();
    let replaced = store.replaced_hotkeys();
    if replaced.is_empty() {
        return;
    }
    for r in replaced {
        let now = match r.now {
            hotkeys::Replacement::Default(new) => format!("now {}", new.name()),
            hotkeys::Replacement::DefaultTaken { default, by } => format!("now none, {} is used by {by}", default.name()),
            hotkeys::Replacement::NoDefault => "now none".into(),
        };
        log!("hotkeys: {} of {} is refused since this version; {now}", r.old.name(), r.action);
        app.state::<Notifier>().notify_always(Kind::Info, &t!("Shortcut changed"), &hotkeys::replaced_text(r));
    }
    if let Err(e) = store.set(store.get()) {
        log!("hotkeys: could not save the settings: {e}");
    }
}

/// What the user's clip request does now, as the tray item and its hotkey say it.
fn clip_item_text(app: &AppHandle, settings: &Settings) -> String {
    let text = if clip_answer(app) == Answer::Marker { t!("Add marker") } else { t!("Save clip") };
    format!("{text}{}", hotkey_suffix(settings, "clip"))
}

fn update_tray(app: &AppHandle) {
    if let Some(items) = app.try_state::<TrayItems>() {
        let settings = app.state::<Arc<Store>>().get();
        let _ = items.open.set_text(t!("Open Laurel"));
        let _ = items.toggle.set_text(format!("{}{}", t!("Recording"), hotkey_suffix(&settings, "toggle")));
        let _ = items.toggle.set_checked(settings.recording_enabled);
        let _ = items.clip.set_text(clip_item_text(app, &settings));
        let _ = items.shot.set_text(format!("{}{}", t!("Screenshot"), hotkey_suffix(&settings, "screenshot")));
        let _ = items.quit.set_text(t!("Quit"));
    }
}

/// Saves new hotkeys and applies them to the listener, the tray and the windows.
fn set_hotkeys(app: &AppHandle, edit: impl FnOnce(&mut Settings)) {
    let store = app.state::<Arc<Store>>();
    let mut settings = store.get();
    edit(&mut settings);
    if let Err(e) = store.set(settings.clone()) {
        log!("hotkeys: could not save the settings: {e}");
    }
    if let Some(hotkeys) = app.try_state::<Hotkeys>() {
        hotkeys.set_bindings(bindings(&settings));
    }
    update_tray(app);
    let _ = app.emit("hotkeys-changed", hotkeys_json(app));
}

/// Turns recording on or off (spec record.toggle), from the UI, the tray or the
/// hotkey; `notice` tells the player in game (for the hotkey).
fn set_recording_enabled(app: &AppHandle, enabled: bool, notice: bool) {
    let store = app.state::<Arc<Store>>();
    if let Err(e) = store.set(Settings { recording_enabled: enabled, ..store.get() }) {
        log!("recording: could not save the settings: {e}");
    }
    log!("recording turned {}", if enabled { "on" } else { "off" });
    app.state::<Arc<Detector>>().set_enabled(enabled);
    update_tray(app);
    if notice {
        let notifier = app.state::<Notifier>();
        if enabled {
            notifier.notify(Kind::Info, &t!("Recording on"), &t!("Laurel records your games again"));
        } else {
            notifier.notify(Kind::Info, &t!("Recording off"), &t!("Laurel stops recording until you turn it back on"));
        }
    }
}

/// Runs on the hotkey listener thread (hotkeys.rs); everything slow goes to other threads.
fn on_hotkey(app: &AppHandle, event: hotkeys::Event) {
    use hotkeys::Event;
    match event {
        Event::Pressed("clip") => save_clip(app, ClipSource::Hotkey),
        Event::Pressed("screenshot") => take_screenshot(app, "the hotkey"),
        Event::Pressed("toggle") => {
            let app = app.clone();
            std::thread::spawn(move || {
                let enabled = app.state::<Arc<Detector>>().enabled();
                set_recording_enabled(&app, !enabled, true);
            });
        }
        Event::Pressed(_) => {}
        Event::Captured(action, combo) => {
            log!("hotkeys: {action} set to {}", combo.name());
            set_hotkeys(app, |s| match action {
                "clip" => s.hotkey_clip = combo.name(),
                "screenshot" => s.hotkey_screenshot = combo.name(),
                _ => s.hotkey_toggle = combo.name(),
            });
        }
        Event::Rejected(action, combo, reason) => {
            log!("hotkeys: {} refused for {action}: {reason}", combo.name());
            let _ = app.emit("hotkey-rejected", json!({ "action": action, "label": hotkeys::label(&combo), "reason": reason }));
        }
        Event::Cancelled(action) => {
            let _ = app.emit("hotkey-cancelled", json!({ "action": action }));
        }
    }
}

/// laurel-engine.exe: LAUREL_ENGINE, else the bin\64bit folder of its OBS runtime
/// (tools/obs-runtime.py), bundled next to the app or in the development layout.
fn engine_exe() -> PathBuf {
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from)).unwrap_or_default();
    let engine_in = |runtime: PathBuf| runtime.join("bin").join("64bit").join("laurel-engine.exe");
    std::env::var_os("LAUREL_ENGINE").map(PathBuf::from).unwrap_or_else(|| {
        let bundled = engine_in(exe_dir.join("engine"));
        // Development layout: laurel-dev\laurel-app next to laurel-dev\laurel-engine.
        if bundled.exists() { bundled } else { engine_in(exe_dir.join("..").join("laurel-engine")) }
    })
}

fn engine_config(work_dir: PathBuf, storage: Arc<Storage>, detector: Arc<Detector>, store: Arc<Store>) -> EngineConfig {
    let exe = engine_exe();
    let (w, h) = win::primary_monitor_size();
    let options = move || {
        let Dirs { clips, shots, .. } = storage.dirs();
        let mut options = detector.engine_args();
        if !store.get().show_cursor {
            options.push("--no-cursor".into());
        }
        options.extend(["--base".into(), format!("{w}x{h}"), "--clips-dir".into(), clips.display().to_string(), "--screenshots-dir".into(), shots.display().to_string()]);
        // Video and clip length (spec quality.encoding): a lower height keeps the
        // monitor's aspect; the engine makes both sides even.
        let s = store.get();
        options.extend([
            "--encoder".into(),
            s.video_encoder.clone(),
            "--codec".into(),
            s.video_codec.clone(),
            "--rate".into(),
            s.video_rate.clone(),
            "--preset".into(),
            s.video_preset.clone(),
            "--bitrate".into(),
            s.video_bitrate.to_string(),
            "--fps".into(),
            s.video_fps.to_string(),
            "--buffer".into(),
            s.clip_secs.to_string(),
            "--mix".into(),
            s.audio_mix.clone(),
            "--mic-device".into(),
            s.mic_device.clone(),
            "--mic-noise".into(),
            s.mic_noise.clone(),
        ]);
        if !s.mic_enabled {
            options.push("--mic-off".into());
        }
        if s.video_height > 0 && s.video_height < h {
            options.extend(["--out".into(), format!("{}x{}", w * s.video_height / h, s.video_height)]);
        }
        options
    };
    EngineConfig { exe, work_dir, options: Box::new(options) }
}

/// The user's clip requests and their cooldown (A33 of the stability tests).
#[derive(Default)]
struct ClipRequests {
    cooldown: Mutex<ClipCooldown>,
    /// Requests ignored by the cooldown since start (for the self-test).
    ignored: AtomicU64,
}

fn clip_rect(r: &win::Rect) -> clip::Rect {
    clip::Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
}

/// What asked for a clip, for the log, to tell later what asked for each clip.
fn clip_source_text(source: ClipSource) -> &'static str {
    match source {
        ClipSource::Hotkey => "the hotkey",
        ClipSource::TitleBar => "the title bar button",
        ClipSource::Tray => "the tray menu",
        ClipSource::Automatic => "Laurel",
    }
}

/// Saves a clip and tells the windows and the player; used by the hotkey, the tray
/// and the UI.
fn save_clip(app: &AppHandle, source: ClipSource) {
    save_clip_for(app, source, clip_source_text(source), None);
}

/// An automatic clip (autoclip.steam-achievements): `achievement` names the file,
/// marks the library item and picks the auto-clip notice and sound; a clip that
/// cannot be saved is only logged. `what` tells the log which achievement asked.
pub fn save_achievement_clip(app: &AppHandle, what: &str, achievement: Value) {
    save_clip_for(app, ClipSource::Automatic, what, Some(achievement));
}

/// A clip request: the user's go through the clip cooldown (spec
/// record.replay-buffer), and one it ignores only leaves a line in the log.
fn save_clip_for(app: &AppHandle, source: ClipSource, what: &str, achievement: Option<Value>) {
    let asked = Instant::now();
    let requests = app.state::<ClipRequests>();
    if let Admission::Ignored { since } = requests.cooldown.lock().unwrap().admit(source, asked) {
        requests.ignored.fetch_add(1, Ordering::SeqCst);
        log!("clip request by {what} ignored: {} ms after the last one (clip cooldown)", since.as_millis());
        return;
    }
    log!("clip requested by {what}");
    let app = app.clone();
    std::thread::spawn(move || {
        let _ = request_clip_now(&app, source, achievement, asked);
    });
}

/// What is being recorded now, for a clip request or an achievement.
fn recording_now(app: &AppHandle) -> clip::Recording {
    let detector = app.state::<Arc<Detector>>();
    clip::Recording {
        enabled: detector.enabled(),
        disk_paused: app.state::<Arc<Storage>>().is_paused(),
        buffer_runs: detector.recording(),
        session: detector.records_session(),
        needs_admin: detector.needs_admin_game(),
    }
}

/// What a clip request gets now.
fn clip_answer(app: &AppHandle) -> Answer {
    clip::answer(&recording_now(app))
}

/// The rest of a clip request made at `asked`, on a thread of its own: refused, turned
/// into a marker in the session being recorded, or sent to the engine, which is
/// restarted when it is stuck (A38); the windows and the player are told. Returns what
/// the windows got.
fn request_clip_now(app: &AppHandle, source: ClipSource, achievement: Option<Value>, asked: Instant) -> Result<Value, String> {
    let engine = app.state::<Engine>();
    let notifier = app.state::<Notifier>();
    let detector = app.state::<Arc<Detector>>();
    let refusal = match clip_answer(app) {
        Answer::Clip => None,
        // The session began after the unlock, while its clip waited, and ended the
        // replay buffer that had it.
        Answer::Marker if achievement.is_some() => {
            let message = t!("The session is being recorded");
            log!("automatic clip not saved: {message}");
            return Err(message);
        }
        Answer::Marker => return add_marker(app, asked),
        Answer::Refused(refusal) => Some(refusal),
    };
    if let Some(refusal) = refusal {
        // The reason as Laurel's window and an ordinary notice give it, then
        // the notice over a fullscreen program, with what to do (A32).
        let (message, title, detail) = match &refusal {
            Refusal::RecordingOff => (t!("Recording is off"), t!("Clip not saved"), t!("Recording is off. Turn it on in Laurel to save clips.")),
            Refusal::DiskAlmostFull => (t!("Disk almost full: free up space to keep recording"), t!("Clip not saved"), t!("Disk almost full: free up space to keep recording")),
            Refusal::NeedsAdmin { game } => (t!("No game is being recorded"), t!("Can't record {game}", game = game), t!("It runs as administrator. Open Laurel and restart it as administrator.")),
            Refusal::NoGame => (t!("No game is being recorded"), t!("Clip not saved"), t!("No game is being recorded. If this is a game, add it in Settings, Games.")),
        };
        if achievement.is_some() {
            log!("automatic clip not saved: {message}");
            return Err(message);
        }
        let foreground = win::foreground_window_info();
        let foreground = foreground.as_ref().map(|(exe_path, client, monitor)| clip::Foreground { exe_path, client: clip_rect(client), monitor: clip_rect(monitor) });
        if clip::refusal_over_screen(source, &refusal, foreground.as_ref(), &detector.catalog(), &app.state::<Arc<Store>>().get().user_games()) {
            // A32: the player pressed the hotkey in a fullscreen program; with
            // notices over games off they would only hear the error sound.
            log!("clip refused with a fullscreen program in focus ({}): its reason shown over the screen", foreground.map_or("", |f| f.exe_path));
            notifier.notify_critical(&title, &detail);
        } else {
            notifier.notify(Kind::Error, &t!("Clip not saved"), &message);
        }
        report(app, "clip-saved", "saveClip", Err(message.clone()));
        return Err(message);
    }
    let outcome = clip::request_clip(engine.inner());
    let stuck = outcome == ClipOutcome::EngineStuck;
    let mut result = match outcome {
        ClipOutcome::Saved(saved) => Ok(saved),
        ClipOutcome::Failed(RequestError::Expired) => {
            log!("the clip request expired, but the engine answered a ping: a slow save, not a stuck engine");
            Err(RequestError::Expired.text("saveClip"))
        }
        ClipOutcome::Failed(e) => Err(e.text("saveClip")),
        ClipOutcome::EngineStuck => {
            let restart = engine.restart_stuck();
            let what = restart.err().map_or_else(|| "restarting it".to_string(), |why| format!("not restarted: {why}"));
            log!("engine stuck: no answer to a clip request in {} s, nor to a ping in {} s; {what}", CLIP_TIMEOUT.as_secs(), PING_TIMEOUT.as_secs());
            let message = t!("The recorder froze and was restarted; the last minutes were lost.");
            if restart.is_ok() {
                // A15: shown over the game whoever asked for the clip, since the
                // recorder lost its buffer; once per stuck engine.
                notifier.notify_critical(&t!("Clip not saved"), &message);
            }
            Err(message)
        }
    };
    match &mut result {
        Ok(saved) => {
            attach_game(app, saved);
            let secs = engine.state()["info"]["bufferSecs"].as_u64().unwrap_or_default();
            match &achievement {
                Some(a) => {
                    saved["automatic"] = json!(true);
                    notifier.notify(Kind::AutoClip, &t!("Achievement clip saved"), a["name"].as_str().unwrap_or_default());
                }
                None => {
                    let detail = match library::game_name(&saved["game"]) {
                        Some(game) => t!("Last {secs} s · {game}", secs = secs, game = game),
                        None => t!("Last {secs} s", secs = secs),
                    };
                    notifier.notify(Kind::Clip, &t!("Clip saved"), &detail);
                }
            }
            finish_saved_for(app, saved, achievement.as_ref());
        }
        Err(e) if achievement.is_some() => log!("automatic clip not saved: {e}"),
        Err(_) if stuck => {}
        Err(e) => notifier.notify(Kind::Error, &t!("Clip not saved"), e),
    }
    report(app, "clip-saved", "saveClip", result.clone());
    result
}

/// Marks an achievement in the session being recorded, at the moment it was `unlocked`
/// (autoclip.steam-achievements); one that cannot be marked is only logged.
pub fn mark_achievement(app: &AppHandle, unlocked: Instant, achievement: &Value) {
    match put_marker(&app.state::<Arc<Library>>(), app.state::<Engine>().inner(), unlocked, Some(achievement), &Instant::now) {
        Ok(marker) => {
            let name = achievement["name"].as_str().unwrap_or_default();
            app.state::<Notifier>().notify(Kind::AutoMarker, &t!("Achievement marked"), &format!("{} · {name}", clock(marker.at_ms)));
            let mut added = marker_added(&marker);
            added["automatic"] = json!(true);
            report(app, "marker-added", "addMarker", Ok(added));
        }
        Err(e) => log!("achievement not marked: {e:?}"),
    }
}

/// What the windows are told of a marker put in the session.
fn marker_added(marker: &Marker) -> Value {
    json!({ "path": marker.path, "atMs": marker.at_ms })
}

/// Puts the player's marker in the session being recorded, at the moment it was `asked`
/// for (spec clip.bookmarks), and tells them, once it is on the disk, and the windows.
fn add_marker(app: &AppHandle, asked: Instant) -> Result<Value, String> {
    let notifier = app.state::<Notifier>();
    let result = match put_marker(&app.state::<Arc<Library>>(), app.state::<Engine>().inner(), asked, None, &Instant::now) {
        Ok(marker) => {
            let game = app.state::<Arc<Detector>>().current().map_or_else(String::new, |g| format!(" · {}", g.id.name));
            notifier.notify(Kind::Marker, &t!("Marker added"), &format!("{}{game}", clock(marker.at_ms)));
            Ok(marker_added(&marker))
        }
        Err(e) => {
            log!("no marker put: {e:?}");
            let message = match e {
                NotMarked::NoSession => t!("The session has just started or ended. Try again in a moment."),
                NotMarked::Engine(_) => t!("The recorder did not answer. Try again in a moment."),
                NotMarked::Index(_) => t!("The library could not be written. Check the free space on the disk and try again."),
            };
            notifier.notify(Kind::Error, &t!("Marker not added"), &message);
            Err(message)
        }
    };
    report(app, "marker-added", "addMarker", result.clone());
    result
}

fn take_screenshot(app: &AppHandle, source: &str) {
    log!("screenshot requested by {source}");
    let app = app.clone();
    std::thread::spawn(move || {
        let notifier = app.state::<Notifier>();
        let detector = app.state::<Arc<Detector>>();
        if !detector.enabled() || (detector.mode() == Mode::Detect && detector.current().is_none()) {
            let message = if detector.enabled() { t!("No game is being captured") } else { t!("Recording is off") };
            notifier.notify(Kind::Error, &t!("Screenshot not saved"), &message);
            report(&app, "screenshot-saved", "screenshot", Err(message));
            return;
        }
        let mut result = app.state::<Engine>().request("screenshot", Value::Null, SHOT_TIMEOUT);
        match &mut result {
            Ok(saved) => {
                attach_game(&app, saved);
                notifier.notify(Kind::Screenshot, &t!("Screenshot saved"), &t!("Saved to your screenshots"));
                finish_saved(&app, saved);
            }
            Err(e) => notifier.notify(Kind::Error, &t!("Screenshot not saved"), e),
        }
        report(&app, "screenshot-saved", "screenshot", result);
    });
}

/// Puts the detected game's name (from its store library or the user's list) on a
/// clip or screenshot of that game, for file names and the library; a screen
/// recording with no game is named "Screen" (spec capture.screen).
fn attach_game(app: &AppHandle, saved: &mut Value) {
    let detector = app.state::<Arc<Detector>>();
    let Some(game) = detector.current() else {
        if detector.snapshot()["capture"] == "screen" && saved["game"].is_null() {
            saved["game"] = json!({ "name": "Screen", "key": "screen" });
        }
        return;
    };
    let hooked = saved["game"]["exe"].as_str().unwrap_or_default();
    if hooked.is_empty() || hooked.eq_ignore_ascii_case(game.exe()) {
        let mut info = saved["game"].as_object().cloned().unwrap_or_default();
        info.insert("name".into(), json!(game.id.name));
        info.insert("key".into(), json!(game.id.key));
        saved["game"] = Value::Object(info);
    }
}

/// After the engine saved a clip or screenshot: names it after the pattern, adds
/// it to the library and applies the size limits. `saved["path"]` is
/// updated to the final name.
fn finish_saved(app: &AppHandle, saved: &mut Value) {
    finish_saved_for(app, saved, None);
}

fn finish_saved_for(app: &AppHandle, saved: &mut Value, achievement: Option<&Value>) {
    let Some(path) = saved["path"].as_str().map(String::from) else { return };
    let library = app.state::<Arc<Library>>();
    let storage = app.state::<Arc<Storage>>();
    let game = library::game_name(&saved["game"]);
    let extra = achievement.and_then(|a| a["name"].as_str().filter(|n| !n.is_empty()).or(a["id"].as_str()));
    let path = storage.apply_naming_with(&path, game.as_deref(), extra, library.thumbs_dir());
    saved["path"] = Value::String(path.clone());
    let added = library.add(&path, game).and_then(|item| match achievement {
        Some(a) => library.set_achievement(&path, a),
        None => Ok(item),
    });
    match added {
        Ok(item) => {
            let _ = app.emit("library-changed", item);
        }
        Err(e) => log!("library: could not index {path}: {e}"),
    }
    storage::enforce_limits(app);
}

/// Watches the room on the disk (spec storage.limits). While a session is recorded, the
/// old ones leave as it grows over their size limit. Recording pauses when the capture
/// drive is almost full and resumes when there is room again, and the player is told both
/// times.
fn watch_disk(app: AppHandle) {
    std::thread::spawn(move || loop {
        let storage = app.state::<Arc<Storage>>();
        // First, as it can give back the room that recording would pause for.
        if !app.state::<Arc<Detector>>().open_sessions().is_empty() {
            storage::enforce_limits(&app);
            if app.get_webview_window("main").is_some_and(|w| w.is_visible().unwrap_or(false)) {
                storage::tell_state(&app); // the session's size, in Settings
            }
        }
        if let Some(pause) = storage.disk_transition() {
            let free_gb = storage.free_space().0.unwrap_or_default() as f64 / (1u64 << 30) as f64;
            app.state::<Arc<Detector>>().set_disk_paused(pause);
            let notifier = app.state::<Notifier>();
            if pause {
                log!("disk almost full ({free_gb:.1} GB free): recording paused");
                notifier.notify_critical(&t!("Recording paused"), &t!("Disk almost full ({free} GB free). Free up space to keep recording.", free = i18n::number(free_gb, 1)));
            } else {
                log!("disk space back ({free_gb:.1} GB free): recording resumed");
                notifier.notify(Kind::Info, &t!("Recording resumed"), &t!("{free} GB free on the capture drive", free = i18n::number(free_gb, 1)));
            }
            storage::tell_state(&app);
        }
        std::thread::sleep(DISK_CHECK);
    });
}

/// Brings a (re)started engine to the detector's state. With a fixed target, says
/// "Recording" when the engine becomes ready (with detection, finding the game says
/// it); "Recording stopped" when the engine stops while it was ready (but not while
/// Laurel itself is closing).
fn watch_engine_state(app: &AppHandle) {
    let handle = app.clone();
    let previous = Mutex::new(String::new());
    let previous_encoder = Mutex::new(String::new());
    app.listen("engine-state", move |event| {
        let state: Value = serde_json::from_str(event.payload()).unwrap_or_default();
        let now = state["state"].as_str().unwrap_or_default().to_string();
        let mut previous = previous.lock().unwrap();
        let notifier = handle.state::<Notifier>();
        // Spec quality.encoding: the player hears about an encoder that could not start.
        if now == "ready" {
            let info = &state["info"];
            let encoder = info["encoder"].as_str().unwrap_or_default().to_string();
            let mut previous_encoder = previous_encoder.lock().unwrap();
            let fallbacks = info["encoderFallbacks"].as_array().map_or(0, Vec::len);
            if fallbacks > 0 && (*previous != "ready" || *previous_encoder != encoder) {
                notifier.notify(Kind::Error, &t!("Video encoder changed"), &t!("Recording with {encoder}", encoder = encoder_name(info, &encoder)));
            }
            *previous_encoder = encoder;
        }
        if now == "ready" && *previous != "ready" {
            // Off the event thread: the detector waits for engine replies.
            handle.state::<EngineEvents>().ready();
            if handle.state::<Arc<Detector>>().mode() != Mode::Detect && !handle.state::<Arc<Storage>>().is_paused() {
                let secs = state["info"]["bufferSecs"].as_u64().unwrap_or_default();
                notifier.notify(Kind::Info, &t!("Recording|notice"), &t!("Laurel keeps the last {secs} s", secs = secs));
            }
        } else if *previous == "ready" && now != "ready" && state["closing"] != true && state["restart"] != true {
            notifier.notify(Kind::Error, &t!("Recording stopped"), &state["message"].as_str().map_or_else(|| t!("The engine stopped"), String::from));
        }
        // A15: the supervisor gave up on the engine; nothing records until the player
        // restarts it, so this shows over the game even with notices off.
        if now == "failed" && *previous != "failed" {
            handle.state::<EngineEvents>().failed();
            notifier.notify_critical(&t!("Laurel stopped recording"), &t!("The recording engine failed. Open Laurel to restart it."));
        }
        *previous = now;
    });
}

fn report(app: &AppHandle, event: &str, action: &str, result: Result<Value, String>) {
    match result {
        Ok(value) => {
            log!("{action}: {value}");
            let _ = app.emit(event, value);
        }
        Err(message) => {
            log!("{action} failed: {message}");
            let _ = app.emit("action-failed", json!({ "action": action, "message": message }));
        }
    }
}

/// Shows the main window when another start of Laurel asks for it.
fn listen_for_show(app: &AppHandle) {
    let app = app.clone();
    win::on_show_request(move || {
        log!("another start of Laurel: showing this one");
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || show_main(&handle));
    });
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// Ends the engine, for Laurel to close or to be updated, and waits for the session it
/// recorded to be in the library.
fn stop_engine(app: &AppHandle) {
    app.state::<Engine>().shutdown();
    app.state::<EngineEvents>().finish();
}

fn quit(app: &AppHandle) {
    log!("quit requested");
    app.state::<Arc<steam::Achievements>>().shutdown();
    stop_engine(app);
    app.exit(0);
}

#[tauri::command]
async fn engine_request(engine: tauri::State<'_, Engine>, method: String, params: Option<Value>) -> Result<Value, String> {
    let engine = engine.inner().clone();
    tauri::async_runtime::spawn_blocking(move || engine.request(&method, params.unwrap_or(Value::Null), CLIP_TIMEOUT))
        .await
        .map_err(|e| e.to_string())?
}

/// The microphone's state (A16 of the stability tests) with the mix the player
/// chose: the window warns about a denied microphone only when track 1 has it.
#[tauri::command]
fn microphone_state(app: AppHandle) -> Value {
    let mut state = app.state::<Engine>().microphone();
    let settings = app.state::<Arc<Store>>().get();
    state["mix"] = json!(settings.audio_mix);
    state["chosen"] = json!({ "enabled": settings.mic_enabled, "device": settings.mic_device, "noise": settings.mic_noise });
    state
}

/// Whether this PC keeps the overlay out of screen capture; without it only
/// critical notices show (A10 and A15 of the stability tests).
#[tauri::command]
fn overlay_status(notifier: tauri::State<'_, Notifier>) -> Value {
    json!({ "excluded": notifier.excluded() })
}

/// Opens Windows' microphone privacy page, where desktop apps get the microphone.
#[tauri::command]
fn open_microphone_privacy() -> Result<(), String> {
    share::open_url("ms-settings:privacy-microphone")
}

#[tauri::command]
fn engine_state(engine: tauri::State<'_, Engine>) -> Value {
    engine.state()
}

#[tauri::command]
fn engine_restart(engine: tauri::State<'_, Engine>) {
    engine.restart();
}

/// The command registered to start Laurel with Windows: this executable, in the tray.
fn autostart_command() -> String {
    let exe = std::env::current_exe().unwrap_or_default();
    format!("\"{}\" --minimized", exe.display())
}

/// Settings plus state that does not live in settings.json: whether Laurel starts
/// with Windows (the Run key) and the storage figures.
#[tauri::command]
fn get_settings(app: AppHandle) -> Value {
    let mut v = app.state::<Arc<Store>>().get().to_json();
    v["languageResolved"] = json!(i18n::current());
    v["systemLanguage"] = json!(i18n::system());
    v["autostart"] = Value::Bool(win::autostart_command(AUTOSTART_NAME).is_some());
    // What a session takes of the disk with these settings (spec record.full-session).
    v["sessionBytesPerHour"] = json!(app.state::<Arc<Store>>().get().session_bytes_per_hour());
    v["storage"] = storage::state(&app);
    v
}

/// The display name of an encoder id, from the engine's list.
fn encoder_name(info: &Value, id: &str) -> String {
    info["encoders"].as_array().into_iter().flatten().find(|e| e["id"] == id).and_then(|e| e["name"].as_str()).unwrap_or(id).to_string()
}

/// Saves the settings; the capture folder is changed only through `change_folder`.
#[tauri::command]
fn set_settings(app: AppHandle, settings: Value) -> Result<Value, String> {
    let store = app.state::<Arc<Store>>();
    let mut new = Settings::from_json(&settings);
    // The folder, the game lists, the hotkeys and recording on/off change only through
    // their own commands.
    let current = store.get();
    let video_changed = new.video_differs(&current);
    new.folder = current.folder;
    new.custom_games = current.custom_games;
    new.ignored_games = current.ignored_games;
    new.hotkey_clip = current.hotkey_clip;
    new.hotkey_screenshot = current.hotkey_screenshot;
    new.hotkey_toggle = current.hotkey_toggle;
    new.recording_enabled = current.recording_enabled;
    let cursor_changed = new.show_cursor != current.show_cursor;
    let language_changed = new.language != current.language;
    let fewer_days = new.deleted_days < current.deleted_days;
    let mix_changed = new.audio_mix != current.audio_mix;
    let mic_changed = (new.mic_enabled, &new.mic_device, &new.mic_noise) != (current.mic_enabled, &current.mic_device, &current.mic_noise);
    let channels_changed = new.test_versions != current.test_versions;
    let screen = detect::screen_of(&new);
    let saved = store.set(new.clone());
    if channels_changed {
        // Spec app.updates: what was found on the channels of before is not offered. A
        // file that could not be written does not undo the choice until Laurel closes.
        updates::discard(&app, new.check_updates);
    }
    saved.map_err(|e| e.to_string())?;
    log!("settings: {}", new.to_json());
    app.state::<Arc<Detector>>().set_screen(screen);
    app.state::<Arc<Detector>>().set_sessions(new.records_sessions());
    if language_changed {
        // The tray and the next notices change now; the main window reloads itself.
        i18n::set(&new.language);
        log!("language: {} ({})", new.language, i18n::current());
        update_tray(&app);
    }
    if cursor_changed {
        // Spec capture.cursor: applies to the running capture; a restarted engine gets --no-cursor.
        if let Err(e) = app.state::<Engine>().request("setCursor", json!({ "enabled": new.show_cursor }), SHOT_TIMEOUT) {
            log!("setCursor failed: {e}");
        }
    }
    if mix_changed && !video_changed {
        // Spec audio.separate-tracks: track 1 changes without a restart; a restarted engine gets --mix.
        if let Err(e) = app.state::<Engine>().request("setAudioMix", json!({ "mix": new.audio_mix }), SHOT_TIMEOUT) {
            log!("setAudioMix failed: {e}");
        }
    }
    if mic_changed && !video_changed {
        // Spec audio.mic: the switch and the device apply without a restart, and so
        // does the noise suppression (audio.mic-processing); a restarted engine gets
        // --mic-device, --mic-off and --mic-noise.
        if let Err(e) = app.state::<Engine>().request("setMicrophone", json!({ "enabled": new.mic_enabled, "device": new.mic_device, "noise": new.mic_noise }), SHOT_TIMEOUT) {
            log!("setMicrophone failed: {e}");
        }
    }
    if mix_changed || mic_changed {
        // A16: the window's microphone warning depends on whether track 1 has it.
        let _ = app.emit("microphone", Value::Null);
    }
    if video_changed {
        // Spec quality.encoding: the engine takes the video settings when it starts.
        log!("settings: video changed, restarting the engine");
        app.state::<Engine>().restart();
    }
    // Away from the window's thread: a removal can wait for FFmpeg to let go of a clip.
    let removing = app.clone();
    std::thread::spawn(move || {
        if fewer_days {
            remove_expired(&removing);
        }
        storage::enforce_limits(&removing);
    });
    Ok(get_settings(app))
}

#[tauri::command]
fn set_autostart(app: AppHandle, enabled: bool) -> Result<Value, String> {
    let command = autostart_command();
    win::set_autostart(AUTOSTART_NAME, enabled.then_some(command.as_str()))?;
    let store = app.state::<Arc<Store>>();
    let mut settings = store.get();
    settings.autostart_asked = true;
    store.set(settings).map_err(|e| e.to_string())?;
    log!("start with Windows: {enabled}");
    Ok(get_settings(app))
}

#[tauri::command]
async fn pick_folder(app: AppHandle) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let picked = tauri::async_runtime::spawn_blocking(move || app.dialog().file().set_title(t!("Choose the capture folder")).blocking_pick_folder())
        .await
        .map_err(|e| e.to_string())?;
    Ok(picked.and_then(|p| p.into_path().ok()).map(|p| p.display().to_string()))
}

#[tauri::command]
async fn pick_exe(app: AppHandle) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let picked = tauri::async_runtime::spawn_blocking(move || app.dialog().file().set_title(t!("Choose the game's program")).add_filter(t!("Programs"), &["exe"]).blocking_pick_file())
        .await
        .map_err(|e| e.to_string())?;
    Ok(picked.and_then(|p| p.into_path().ok()).map(|p| p.display().to_string()))
}

/// Starts Laurel again as administrator (UAC prompt), to record a game that runs as
/// administrator, and closes this instance once the new one is starting.
#[tauri::command]
async fn restart_as_admin(app: AppHandle) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let visible = app.get_webview_window("main").is_some_and(|w| w.is_visible().unwrap_or(false));
    let params = format!("--wait-pid {}{}", std::process::id(), if visible { "" } else { " --minimized" });
    // The UAC prompt blocks until the user answers.
    tauri::async_runtime::spawn_blocking(move || win::run_as_admin(&exe, &params)).await.map_err(|e| e.to_string())??;
    log!("restarting as administrator");
    quit(&app);
    Ok(())
}

#[tauri::command]
fn hotkeys_get(app: AppHandle) -> Value {
    hotkeys_json(&app)
}

/// Records a new hotkey for an action (spec clip.hotkeys): the next valid
/// combination is saved; hotkeys are suspended meanwhile.
#[tauri::command]
fn hotkey_capture(app: AppHandle, action: String) -> Result<Value, String> {
    let Some(action) = HOTKEY_ACTIONS.into_iter().find(|a| *a == action) else { return Err(format!("unknown action {action}")) };
    app.try_state::<Hotkeys>().ok_or("hotkeys are unavailable")?.capture(action);
    log!("hotkeys: recording a new hotkey for {action}");
    Ok(hotkeys_json(&app))
}

#[tauri::command]
fn hotkey_cancel(app: AppHandle) {
    if let Some(hotkeys) = app.try_state::<Hotkeys>() {
        hotkeys.cancel_capture();
    }
}

#[tauri::command]
fn hotkeys_reset(app: AppHandle) -> Value {
    set_hotkeys(&app, |s| {
        s.hotkey_clip = settings::DEFAULT_HOTKEY_CLIP.into();
        s.hotkey_screenshot = settings::DEFAULT_HOTKEY_SCREENSHOT.into();
        s.hotkey_toggle = String::new();
    });
    hotkeys_json(&app)
}

/// Removes the recording on/off hotkey (the only one that may be unset).
#[tauri::command]
fn hotkey_clear(app: AppHandle) -> Value {
    set_hotkeys(&app, |s| s.hotkey_toggle = String::new());
    hotkeys_json(&app)
}

#[tauri::command]
fn set_recording(app: AppHandle, enabled: bool) -> Value {
    set_recording_enabled(&app, enabled, false);
    app.state::<Arc<Detector>>().snapshot()
}

#[tauri::command]
fn game_state(detector: tauri::State<'_, Arc<Detector>>) -> Value {
    detector.snapshot()
}

/// What Laurel knows about games (specs game.detection and game.manual-add): the
/// current game, the installed games found per store, the user's own games and the
/// games the user chose not to record.
#[tauri::command]
fn games_overview(detector: tauri::State<'_, Arc<Detector>>, store: tauri::State<'_, Arc<Store>>) -> Value {
    let settings = store.get();
    let catalog = detector.catalog();
    let ignored = |key: &str| settings.ignored_games.iter().any(|g| g.key == key);
    let mut installed: Vec<Value> = catalog
        .store_games()
        .iter()
        .map(|g| json!({ "key": g.id.key, "name": g.id.name, "source": g.id.source, "dir": g.dir, "ignored": ignored(&g.id.key) }))
        .collect();
    installed.sort_by_key(|g| g["name"].as_str().unwrap_or_default().to_lowercase());
    let mut v = detector.snapshot();
    v["counts"] = catalog.counts();
    v["installed"] = Value::Array(installed);
    v["custom"] = settings.custom_games.iter().map(|g| json!({ "path": g.path, "name": g.name })).collect();
    v["ignored"] = settings.ignored_games.iter().map(|g| json!({ "key": g.key, "name": g.name })).collect();
    v
}

/// Settings → Auto-clip: the game whose achievements are watched now, and the
/// installed Steam games with whether achievement clips are left out for them.
#[tauri::command]
fn autoclip_status(achievements: tauri::State<'_, Arc<steam::Achievements>>, detector: tauri::State<'_, Arc<Detector>>, store: tauri::State<'_, Arc<Store>>) -> Value {
    let excluded = store.get().steam_excluded;
    let mut games: Vec<Value> = detector
        .catalog()
        .store_games()
        .iter()
        .filter(|g| g.id.source == "steam")
        .map(|g| json!({ "key": g.id.key, "name": g.id.name, "excluded": excluded.iter().any(|e| e.key == g.id.key) }))
        .collect();
    games.sort_by_key(|g| g["name"].as_str().unwrap_or_default().to_lowercase());
    let mut v = achievements.status();
    v["steamGames"] = Value::Array(games);
    v
}

/// Running programs with a window that are not games, to add one by hand.
#[tauri::command]
fn games_running(detector: tauri::State<'_, Arc<Detector>>) -> Vec<Value> {
    detect::running_programs(&detector)
}

fn change_games(app: &AppHandle, what: &str, edit: impl FnOnce(&mut Settings)) -> Result<Value, String> {
    let store = app.state::<Arc<Store>>();
    let mut settings = store.get();
    edit(&mut settings);
    store.set(settings).map_err(|e| e.to_string())?;
    log!("games: {what}");
    app.state::<Arc<Detector>>().wake();
    Ok(games_overview(app.state(), app.state()))
}

/// Programs that run others (Java, Python, script hosts): their version resource
/// names the runtime, not the game.
const HOST_PROGRAMS: &[&str] = &["java.exe", "javaw.exe", "python.exe", "pythonw.exe", "node.exe", "cmd.exe", "powershell.exe", "pwsh.exe", "wscript.exe", "cscript.exe", "rundll32.exe"];

/// The name a program added by hand starts with (spec game.manual-add): the one in
/// its version resource ("Spotify"), not the window title, which a music player or
/// a browser keeps changing (A27 of the stability tests); for a program that runs
/// others, or one without that name, the window title, else the file name.
fn default_game_name(path: &str, title: Option<&str>) -> String {
    let file = std::path::Path::new(path).file_name().map(|f| f.to_string_lossy().to_lowercase()).unwrap_or_default();
    let host = HOST_PROGRAMS.contains(&file.as_str());
    let described = if host { None } else { win::file_description(path) };
    described
        .or_else(|| title.map(str::trim).filter(|t| !t.is_empty()).map(String::from))
        .unwrap_or_else(|| std::path::Path::new(path).file_stem().map_or_else(|| path.to_string(), |s| s.to_string_lossy().into_owned()))
}

/// Marks a program as a game (spec game.manual-add): with the name given, else the
/// default name (the program's own, or the window title of the open program).
#[tauri::command]
fn games_add(app: AppHandle, path: String, name: Option<String>, title: Option<String>) -> Result<Value, String> {
    let name = name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| default_game_name(&path, title.as_deref()));
    change_games(&app, &format!("added {name} ({path})"), |s| {
        s.custom_games.retain(|g| g.path.to_lowercase() != path.to_lowercase());
        s.custom_games.push(CustomGame { path: path.clone(), name: name.clone() });
    })
}

/// Renames a game the player added (A27): its clips are named after it from then on.
#[tauri::command]
fn games_rename(app: AppHandle, path: String, name: String) -> Result<Value, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err(t!("The name cannot be empty"));
    }
    if !store_has_custom(&app, &path) {
        return Err(t!("This game is not in your games"));
    }
    change_games(&app, &format!("renamed {path} to {name}"), |s| {
        for game in s.custom_games.iter_mut().filter(|g| g.path.to_lowercase() == path.to_lowercase()) {
            game.name = name.clone();
        }
    })
}

fn store_has_custom(app: &AppHandle, path: &str) -> bool {
    app.state::<Arc<Store>>().get().custom_games.iter().any(|g| g.path.to_lowercase() == path.to_lowercase())
}

#[tauri::command]
fn games_remove(app: AppHandle, path: String) -> Result<Value, String> {
    change_games(&app, &format!("removed {path}"), |s| s.custom_games.retain(|g| g.path.to_lowercase() != path.to_lowercase()))
}

/// Stops or resumes recording a detected game.
#[tauri::command]
fn games_set_ignored(app: AppHandle, key: String, name: String, ignored: bool) -> Result<Value, String> {
    change_games(&app, &format!("{} {name} [{key}]", if ignored { "ignoring" } else { "recording" }), |s| {
        s.ignored_games.retain(|g| g.key != key);
        if ignored {
            s.ignored_games.push(IgnoredGame { key: key.clone(), name: name.clone() });
        }
    })
}

/// Switches the capture folder (spec storage.location): the folder must be
/// writable; existing clips, screenshots and sessions move with it when `move_items`
/// is set. The engine restarts to save into the new folder; the session it ends goes
/// there too (sessions.rs).
#[tauri::command]
async fn change_folder(app: AppHandle, folder: String, move_items: bool) -> Result<Value, String> {
    let task = app.clone();
    let summary = tauri::async_runtime::spawn_blocking(move || -> Result<Value, String> {
        let (store, storage, library) = (task.state::<Arc<Store>>(), task.state::<Arc<Storage>>(), task.state::<Arc<Library>>());
        let new = PathBuf::from(folder.trim());
        if !new.is_absolute() {
            return Err(t!("Choose a full folder path"));
        }
        storage::check_writable(&new)?;
        let old = storage.folder();
        let (moved, failed) = if move_items && old != new { storage::move_items(&library, &old, &new) } else { (0, Vec::new()) };
        let mut settings = store.get();
        settings.folder = new.display().to_string();
        store.set(settings).map_err(|e| e.to_string())?;
        let dirs = storage.dirs();
        for dir in [&dirs.clips, &dirs.shots, &dirs.sessions] {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            task.asset_protocol_scope().allow_directory(dir, true).map_err(|e| e.to_string())?;
        }
        library.set_dirs(dirs);
        let trash = library.ensure_trash()?;
        task.asset_protocol_scope().allow_directory(&trash, true).map_err(|e| e.to_string())?;
        library.scan()?;
        task.state::<Engine>().restart();
        log!("capture folder: {} -> {} ({moved} moved, {} failed)", old.display(), new.display(), failed.len());
        Ok(json!({ "moved": moved, "failed": failed }))
    })
    .await
    .map_err(|e| e.to_string())??;
    let _ = app.emit("library-changed", Value::Null);
    Ok(summary)
}

/// Runs `action` on each path off the main thread, as [`item_results`] gives them.
async fn for_each_item(paths: Vec<String>, action: impl Fn(&str) -> Result<Value, String> + Send + 'static) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || item_results(paths.into_iter().map(|path| (action(&path), path))))
        .await
        .map_err(|e| e.to_string())
}

/// An action's result on each path: the items it gave, and the paths that failed
/// with why.
fn item_results(results: impl IntoIterator<Item = (Result<Value, String>, String)>) -> Value {
    let (mut items, mut failed) = (Vec::new(), Vec::new());
    for (result, path) in results {
        match result {
            Ok(item) => items.push(item),
            Err(e) => {
                // Some errors already start with the path; the player sees the file name.
                let full = laurel_app_core::library::native_path(&path);
                let reason = e.strip_prefix(&format!("{full}: ")).unwrap_or(&e);
                log!("{full}: {reason}");
                let name = std::path::Path::new(&full).file_name().map_or(full.clone(), |n| n.to_string_lossy().into_owned());
                failed.push(format!("{name}: {reason}"));
            }
        }
    }
    json!({ "items": items, "failed": failed })
}

/// Marks items to keep, or not (spec storage.limits).
#[tauri::command]
async fn library_keep(app: AppHandle, paths: Vec<String>, kept: bool) -> Result<Value, String> {
    let library = app.state::<Arc<Library>>().inner().clone();
    let result = for_each_item(paths, move |path| library.set_kept(path, kept)).await?;
    let _ = app.emit("library-changed", Value::Null);
    Ok(result)
}

/// Puts a tag on items, or takes it off (spec library.tags).
#[tauri::command]
async fn library_tag(app: AppHandle, paths: Vec<String>, tag: String, on: bool) -> Result<Value, String> {
    let library = app.state::<Arc<Library>>().inner().clone();
    let result = for_each_item(paths, move |path| library.set_tag(path, &tag, on)).await?;
    let _ = app.emit("library-changed", Value::Null);
    Ok(result)
}

/// Creates a custom tag with the name the user typed and puts it on items, none
/// or more (spec library.tags): the tag, and the items as `library_tag` gives them.
#[tauri::command]
async fn library_tag_create(app: AppHandle, name: String, paths: Vec<String>) -> Result<Value, String> {
    let library = app.state::<Arc<Library>>().inner().clone();
    let creator = library.clone();
    let tag = tauri::async_runtime::spawn_blocking(move || library::create_tag(&creator, &name)).await.map_err(|e| e.to_string())??;
    let id = tag.id.clone();
    let mut result = for_each_item(paths, move |path| library.set_tag(path, &id, true)).await?;
    result["tag"] = json!({ "id": tag.id, "name": tag.name });
    let _ = app.emit("library-changed", Value::Null);
    Ok(result)
}

/// Renames a custom tag (spec library.tags, the Settings › Tags page): the tag as
/// `{ id, name }`. Its items keep it, so the name changes everywhere at once.
#[tauri::command]
async fn library_tag_rename(app: AppHandle, id: String, name: String) -> Result<Value, String> {
    let library = app.state::<Arc<Library>>().inner().clone();
    let tag = tauri::async_runtime::spawn_blocking(move || library::rename_tag(&library, &id, &name)).await.map_err(|e| e.to_string())??;
    let _ = app.emit("library-changed", Value::Null);
    Ok(json!({ "id": tag.id, "name": tag.name }))
}

/// Deletes a custom tag (spec library.tags, the Settings › Tags page) and takes it
/// off every item, those in Recently deleted too.
#[tauri::command]
async fn library_tag_delete(app: AppHandle, id: String) -> Result<(), String> {
    let library = app.state::<Arc<Library>>().inner().clone();
    tauri::async_runtime::spawn_blocking(move || library::delete_tag(&library, &id)).await.map_err(|e| e.to_string())??;
    let _ = app.emit("library-changed", Value::Null);
    Ok(())
}

/// How many of the items selected in the library have each tag (spec library.tags),
/// for the selection bar's picker: `{"kill": "some", "funny": "all", "mvp": "none"}`.
#[tauri::command]
async fn library_tag_states(library: tauri::State<'_, Arc<Library>>, paths: Vec<String>) -> Result<Value, String> {
    let library = library.inner().clone();
    tauri::async_runtime::spawn_blocking(move || library::tag_states(&library, &paths)).await.map_err(|e| e.to_string())?
}

/// A click on a tag in the selection bar's picker (spec library.tags), which the
/// index decides from the selected items' states at that moment: the items as
/// `library_tag` gives them, and the states the change leaves.
#[tauri::command]
async fn library_tag_click(app: AppHandle, paths: Vec<String>, tag: String) -> Result<Value, String> {
    let library = app.state::<Arc<Library>>().inner().clone();
    let result = tauri::async_runtime::spawn_blocking(move || -> Result<Value, String> {
        let items = library.click_tag(&paths, &tag)?;
        let mut result = item_results(items.into_iter().zip(paths.iter().cloned()));
        result["states"] = library::tag_states(&library, &paths)?;
        Ok(result)
    })
    .await
    .map_err(|e| e.to_string())??;
    let _ = app.emit("library-changed", Value::Null);
    Ok(result)
}

/// The picker's groups and every tag, the standard ones in the interface's language.
#[tauri::command]
fn library_tags(library: tauri::State<'_, Arc<Library>>) -> Result<Value, String> {
    library::tag_catalog(&library)
}

/// Shows a sample notice of the given kind, with its sound.
#[tauri::command]
fn preview_notice(app: AppHandle, kind: String) {
    let notifier = app.state::<Notifier>();
    match kind.as_str() {
        "screenshot" => notifier.notify(Kind::Screenshot, &t!("Screenshot saved"), &t!("Saved to your screenshots")),
        "error" => notifier.notify(Kind::Error, &t!("Clip not saved"), &t!("Disk almost full: free up space to keep recording")),
        _ => notifier.notify(Kind::Clip, &t!("Clip saved"), &t!("Last {secs} s", secs = app.state::<Arc<Store>>().get().clip_secs)),
    }
}

#[tauri::command]
async fn library_list(library: tauri::State<'_, Arc<Library>>, kind: Option<String>, game: Option<String>, deleted: Option<bool>) -> Result<Vec<Value>, String> {
    let library = library.inner().clone();
    tauri::async_runtime::spawn_blocking(move || if deleted == Some(true) { library.list_deleted() } else { library.list(kind.as_deref(), game.as_deref()) })
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn library_games(library: tauri::State<'_, Arc<Library>>, kind: Option<String>) -> Result<Vec<String>, String> {
    library.games(kind.as_deref())
}

/// Each tag in use with how many items have it, outside Recently deleted and in it
/// (spec library.tags): `{"funny": {"items": 2, "deleted": 1}}`.
#[tauri::command]
fn library_tag_counts(library: tauri::State<'_, Arc<Library>>) -> Result<Value, String> {
    library.tag_counts()
}

#[tauri::command]
async fn library_rescan(library: tauri::State<'_, Arc<Library>>) -> Result<Value, String> {
    let library = library.inner().clone();
    let (added, removed) = tauri::async_runtime::spawn_blocking(move || library.scan()).await.map_err(|e| e.to_string())??;
    Ok(json!({ "added": added, "removed": removed }))
}

#[tauri::command]
async fn library_trim(app: AppHandle, path: String, start: f64, end: f64, exact: Option<bool>) -> Result<Value, String> {
    let library = app.state::<Arc<Library>>().inner().clone();
    let exact = exact.unwrap_or(false);
    let item = tauri::async_runtime::spawn_blocking(move || library.trim(&path, start, end, exact)).await.map_err(|e| e.to_string())??;
    log!("trimmed clip: {item}");
    let _ = app.emit("library-changed", item.clone());
    Ok(item)
}

/// "Save and delete original" (spec edit.trim): after library_trim saved the copy,
/// the original goes to Recently deleted and the copy takes its place.
#[tauri::command]
async fn library_replace_with_trim(app: AppHandle, original: String, copy: String) -> Result<Value, String> {
    let library = app.state::<Arc<Library>>().inner().clone();
    let result = tauri::async_runtime::spawn_blocking(move || library.replace_with_trim(&original, &copy)).await.map_err(|e| e.to_string());
    let result = result.and_then(|r| r);
    match &result {
        Ok(r) => log!("trim took its original's place: {} (original to {})", r["item"]["path"], r["deleted"]["path"]),
        Err(e) => log!("trim could not take its original's place: {e}"),
    }
    storage::tell_library_changed(&app);
    result
}

/// What the trim needs from a clip or a session (spec edit.trim): the times of its frames
/// (`mp4::VideoFrames::runs`) and of its keyframes, and, with `pictures`, the small frames
/// of a clip's timeline; a session's come one by one (`library_still`). `opening` is the
/// number of the viewer's opening that asks, for `library_leave`.
#[tauri::command]
async fn library_trim_info(app: AppHandle, path: String, pictures: bool, opening: u64) -> Result<Value, String> {
    let library = app.state::<Arc<Library>>().inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let video = library.video_frames(&path).unwrap_or_default();
        let runs: Vec<Value> = video.runs().iter().map(|r| json!({ "start": r.start, "step": r.step, "count": r.count })).collect();
        let frames = if pictures { library.timeline(&path, 12, opening) } else { Ok(vec![]) };
        let frames = frames.unwrap_or_else(|e| {
            log!("trim timeline of {path}: {e}");
            vec![]
        });
        json!({ "keyframes": video.keyframes, "frameRuns": runs, "frames": frames })
    })
    .await
    .map_err(|e| e.to_string())
}

/// The viewer let go of what it opened up to `opening`: the frames of its timeline that
/// are not made yet wait for the next time.
#[tauri::command]
fn library_leave(library: tauri::State<'_, Arc<Library>>, opening: u64) {
    library.leave(opening);
}

/// A small picture of a session at a moment (spec library.sessions), for the trim bar and
/// the list of markers.
#[tauri::command]
async fn library_still(library: tauri::State<'_, Arc<Library>>, path: String, at: f64) -> Result<PathBuf, String> {
    let library = library.inner().clone();
    tauri::async_runtime::spawn_blocking(move || library.still(&path, at)).await.map_err(|e| e.to_string())?
}

/// Puts a marker in a session of the library, or takes one off (spec library.sessions),
/// and gives the session.
#[tauri::command]
async fn library_marker(app: AppHandle, path: String, at_ms: u64, achievement: Option<Value>, on: bool) -> Result<Value, String> {
    let library = app.state::<Arc<Library>>().inner().clone();
    let item = tauri::async_runtime::spawn_blocking(move || library.set_marker(&path, at_ms, achievement.as_ref(), on)).await.map_err(|e| e.to_string())??;
    let _ = app.emit("library-changed", Value::Null);
    Ok(item)
}

/// Deletes a clip or screenshot from the viewer: the file goes to the Recycle Bin.
#[tauri::command]
async fn library_delete(app: AppHandle, paths: Vec<String>) -> Result<Value, String> {
    let library = app.state::<Arc<Library>>().inner().clone();
    let result = for_each_item(paths, move |path| library.delete(path)).await?;
    log!("deleted to Recently deleted: {}", result["items"].as_array().map_or(0, Vec::len));
    storage::tell_library_changed(&app);
    Ok(result)
}

/// Brings items back from Recently deleted (spec library.trash).
#[tauri::command]
async fn library_restore(app: AppHandle, paths: Vec<String>) -> Result<Value, String> {
    let library = app.state::<Arc<Library>>().inner().clone();
    let result = for_each_item(paths, move |path| library.restore(path)).await?;
    log!("restored from Recently deleted: {}", result["items"].as_array().map_or(0, Vec::len));
    storage::tell_library_changed(&app);
    Ok(result)
}

/// Removes items from Recently deleted for good, or all of them without `paths`:
/// to the Recycle Bin when the storage setting says so, but the sessions.
#[tauri::command]
async fn library_purge(app: AppHandle, paths: Option<Vec<String>>) -> Result<Value, String> {
    let library = app.state::<Arc<Library>>().inner().clone();
    let recycle = app.state::<Arc<Store>>().get().recycle;
    let paths = match paths {
        Some(paths) => paths,
        None => library.list_deleted()?.iter().filter_map(|i| i["path"].as_str().map(String::from)).collect(),
    };
    let result = for_each_item(paths, move |path| library.purge(path, recycle).map(|()| json!(path))).await?;
    log!("removed for good from Recently deleted: {}", result["items"].as_array().map_or(0, Vec::len));
    storage::tell_library_changed(&app);
    Ok(result)
}

/// Removes for good the deleted items whose days are up (spec library.trash).
fn remove_expired(app: &AppHandle) {
    let settings = app.state::<Arc<Store>>().get();
    let removed = app.state::<Arc<Library>>().expire(settings.deleted_days, settings.recycle);
    if !removed.is_empty() {
        log!("recently deleted: {} item(s) past {} day(s) removed", removed.len(), settings.deleted_days);
        storage::tell_library_changed(app);
    }
}

/// The same, now and every ten minutes.
fn watch_deleted(app: AppHandle) {
    std::thread::spawn(move || loop {
        remove_expired(&app);
        std::thread::sleep(Duration::from_secs(600));
    });
}

#[tauri::command]
fn share_action(action: String, path: String) -> Result<(), String> {
    match action.as_str() {
        "copy-file" => share::copy_file(&path),
        "copy-path" => share::copy_text(&laurel_app_core::library::native_path(&path)),
        "show" => share::show_in_folder(&path),
        "open" => share::open(&path),
        other => Err(format!("unknown action {other}")),
    }
}

/// The license texts the About page shows (the GPL's appropriate legal notices):
/// Laurel's license and the third-party notices built into the app, then the notices
/// that tools/obs-runtime.py and tools/ffmpeg-build.py stage in the runtime's licenses
/// folder, next to the engine.
#[tauri::command]
fn licenses() -> Value {
    let mut docs = vec![
        json!({ "title": t!("Laurel: GNU GPL, version 2"), "text": include_str!("../../LICENSE") }),
        json!({ "title": t!("Third-party notices"), "text": include_str!("../../THIRD-PARTY-NOTICES.md") }),
    ];
    let engine = engine_exe();
    let folder = engine.parent().and_then(Path::parent).and_then(Path::parent).map(|runtime| runtime.join("licenses"));
    for (file, title) in [("OBS-RUNTIME.txt", t!("OBS Studio runtime")), ("FFMPEG.txt", "FFmpeg".into()), ("gplv3.txt", t!("GNU GPL, version 3"))] {
        if let Some(text) = folder.as_ref().and_then(|f| std::fs::read_to_string(f.join(file)).ok()) {
            docs.push(json!({ "title": title, "text": text }));
        }
    }
    Value::Array(docs)
}

/// Where Laurel's source code is published, with each release's GPL sources.
#[tauri::command]
fn open_source_page() -> Result<(), String> {
    share::open_url(laurel_app_core::updates::REPOSITORY)
}

/// Whether this build can update itself, and its version.
#[tauri::command]
fn update_info(app: AppHandle) -> Value {
    json!({ "configured": updates::configured(&app), "current": app.package_info().version.to_string() })
}

#[tauri::command]
async fn update_check(app: AppHandle) -> Result<Option<Value>, String> {
    updates::check(&app).await
}

#[tauri::command]
async fn update_install(app: AppHandle) -> Result<(), Value> {
    updates::install(&app).await
}

/// What's new: the page of the version a check found, in the default browser.
#[tauri::command]
fn open_version_page(version: String) -> Result<(), String> {
    let page = laurel_app_core::updates::version_page(&version).ok_or_else(|| format!("{version:?} is not a version"))?;
    share::open_url(&page).map_err(|e| {
        log!("updates: the page {page} did not open: {e}");
        t!("Could not open your browser. What's new is at {page}", page = page)
    })
}

/// The privacy page, in the default browser: every request to the internet, what stays
/// on the PC and what the logs show.
#[tauri::command]
fn open_privacy_page() -> Result<(), String> {
    let page = laurel_app_core::updates::privacy_page(i18n::current());
    share::open_url(&page).map_err(|e| {
        log!("about: the page {page} did not open: {e}");
        t!("Could not open your browser. The privacy page is at {page}", page = page)
    })
}

/// Opens the logs folder, for bug reports.
#[tauri::command]
fn open_logs() -> Result<(), String> {
    share::open(&log::dir().ok_or("the logs folder is not set")?.display().to_string())
}

/// Settings → Advanced → Save logs to send: one .zip in Downloads with every log
/// and an info.txt (versions, Windows, the engine, the settings, the game being
/// recorded), the Windows user name hidden; Explorer opens on it.
#[tauri::command]
async fn logs_export(app: AppHandle) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let dest = export_logs(&app, &win::downloads_folder().ok_or("no Downloads folder")?)?;
        let _ = share::show_in_folder(&dest.to_string_lossy());
        Ok(dest.to_string_lossy().into_owned())
    })
    .await
    .map_err(|e| e.to_string())?
}

fn export_logs(app: &AppHandle, dir: &std::path::Path) -> Result<PathBuf, String> {
    let (date, time) = win::date_time();
    let dest = storage::unique(dir, &format!("Laurel logs {date} {time}"), "zip");
    let windows = |name: &str| win::reg_string(win::HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", name).unwrap_or_default();
    let build = windows("CurrentBuild");
    // The engine's section is what it said when it started, with the encoder's changes
    // only: the sections after it have the microphone, the game and the settings as
    // they are now (A31 of the stability tests).
    let info = format!(
        "Laurel {}\nWindows: {} {} (build {})\nSaved: {date} {time}\nAdministrator: {}\n\nEngine (at start, except the encoder):\n{}\n\nMicrophone:\n{}\n\nGame:\n{}\n\nSteam achievements:\n{}\n\nSettings:\n{}\n",
        app.package_info().version,
        laurel_app_core::log::windows_name(&windows("ProductName"), &build),
        windows("DisplayVersion"),
        build,
        win::self_elevated(),
        serde_json::to_string_pretty(&app.state::<Engine>().state()).unwrap_or_default(),
        serde_json::to_string_pretty(&app.state::<Engine>().microphone()).unwrap_or_default(),
        serde_json::to_string_pretty(&app.state::<Arc<Detector>>().snapshot()).unwrap_or_default(),
        serde_json::to_string_pretty(&app.state::<Arc<steam::Achievements>>().status()).unwrap_or_default(),
        serde_json::to_string_pretty(&app.state::<Arc<Store>>().get().to_json()).unwrap_or_default(),
    );
    let files = log::export(&dest, &[("info.txt", info)])?;
    log!("logs saved to send: {} ({files} files)", dest.display());
    Ok(dest)
}

/// The view the main window opens in (development: LAUREL_START_VIEW).
#[tauri::command]
fn start_view() -> Option<String> {
    std::env::var("LAUREL_START_VIEW").ok()
}

#[tauri::command]
fn save_clip_now(app: AppHandle) {
    save_clip(&app, ClipSource::TitleBar);
}

#[tauri::command]
fn screenshot_now(app: AppHandle) {
    take_screenshot(&app, "the title bar button");
}

/// Player diagnostics (A30: a friend's clips looked slow motion after he moved the
/// window to his 60 Hz second monitor). The viewer reports each stretch of playback
/// (library.js); this keeps the monitor the main window was on when it began.
#[derive(Default)]
struct PlayerStretch(Mutex<Option<win::Display>>);

/// `start` notes the main window's monitor; the end of a stretch logs one line with
/// that monitor, the one the window is on now when it changed, and the viewer's
/// numbers. A few calls per playback, none per frame.
#[tauri::command]
fn player_stats(app: AppHandle, start: bool, stats: Option<Value>) {
    let display = app.get_webview_window("main").and_then(|w| w.hwnd().ok()).and_then(|h| win::window_display(h.0 as isize));
    let state = app.state::<PlayerStretch>();
    let began = std::mem::replace(&mut *state.0.lock().unwrap(), if start { display.clone() } else { None });
    if start {
        return;
    }
    if let (Some(stats), Some(began)) = (stats, began) {
        log!("{}", player_line(&stats, &began, display.as_ref()));
    }
}

/// "player: <file> <size> <fps>, <s> s on <monitor>: media seconds per wall second,
/// decoded and dropped frames, how often the page was drawn; ended: <why>".
fn player_line(s: &Value, began: &win::Display, now: Option<&win::Display>) -> String {
    let num = |key: &str| s[key].as_f64().unwrap_or(0.0);
    let wall = num("wall").max(0.001);
    let fps = s["fps"].as_f64().map_or_else(|| "? fps".to_string(), |f| format!("{} fps", (f * 100.0).round() / 100.0));
    let full = if s["full"].as_bool() == Some(true) { " in full screen" } else { "" };
    let mut line = format!(
        "player: \"{}\" {}x{} {fps}, {wall:.1} s on {began}{full}: {:.3} s of video per second, {:.1} frames decoded/s, {} dropped, page drawn {:.1} times/s",
        s["file"].as_str().unwrap_or("?"),
        num("width") as u32,
        num("height") as u32,
        num("media") / wall,
        num("decoded") / wall,
        num("dropped") as u64,
        num("frames") / wall,
    );
    let rate = num("rate");
    if rate > 0.0 && rate != 1.0 {
        line += &format!(", playback rate {rate}");
    }
    line += &format!("; ended: {}", s["ended"].as_str().unwrap_or("?"));
    if let Some(now) = now.filter(|now| *now != began) {
        line += &format!("; now on {now}");
    }
    line
}

fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", t!("Open Laurel"), true, None::<&str>)?;
    let settings = app.state::<Arc<Store>>().get();
    let toggle = CheckMenuItem::with_id(app, "toggle", format!("{}{}", t!("Recording"), hotkey_suffix(&settings, "toggle")), true, settings.recording_enabled, None::<&str>)?;
    let clip = MenuItem::with_id(app, "clip", clip_item_text(app, &settings), true, None::<&str>)?;
    let shot = MenuItem::with_id(app, "shot", format!("{}{}", t!("Screenshot"), hotkey_suffix(&settings, "screenshot")), true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "quit", t!("Quit"), true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &toggle, &clip, &shot, &PredefinedMenuItem::separator(app)?, &quit_item])?;
    let mut tray = TrayIconBuilder::with_id("main").tooltip("Laurel").menu(&menu).show_menu_on_left_click(false);
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.on_menu_event(|app, event| match event.id.as_ref() {
        "open" => show_main(app),
        "toggle" => {
            let enabled = app.state::<Arc<Detector>>().enabled();
            let app = app.clone();
            std::thread::spawn(move || set_recording_enabled(&app, !enabled, false));
        }
        "clip" => save_clip(app, ClipSource::Tray),
        "shot" => take_screenshot(app, "the tray menu"),
        "quit" => quit(app),
        _ => {}
    })
    .on_tray_icon_event(|tray, event| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
            show_main(tray.app_handle());
        }
    })
    .build(app)?;
    app.manage(TrayItems { open, toggle, clip, shot, quit: quit_item });
    Ok(())
}

/// The recorder state the tray icon shows, with its tooltip: recording (jade),
/// waiting for a game or starting (gray), recording off (yellow), or something that
/// needs the player (red: engine down, disk almost full, game needs administrator).
fn tray_state(app: &AppHandle) -> (&'static str, String) {
    let engine = app.state::<Engine>().state();
    let game = app.state::<Arc<Detector>>().snapshot();
    let name = game["game"]["name"].as_str().map_or_else(|| t!("the game"), String::from);
    match engine["state"].as_str().unwrap_or_default() {
        "failed" | "stopped" => return ("attention", t!("Laurel: the recording engine stopped")),
        "starting" if game["enabled"] != false => return ("waiting", t!("Laurel: starting")),
        _ => {}
    }
    if game["enabled"] == false {
        ("off", t!("Laurel: recording is off"))
    } else if app.state::<Arc<Storage>>().is_paused() {
        ("attention", t!("Laurel: paused, the disk is almost full"))
    } else if game["needsAdmin"] == true {
        ("attention", t!("Laurel: {name} needs administrator", name = name))
    } else if game["session"] == true {
        ("recording", t!("Laurel: recording the session of {name}", name = name))
    } else if game["recording"] == true && game["capture"] == "screen" {
        ("recording", t!("Laurel: recording the screen"))
    } else if game["recording"] == true && !game["game"].is_null() {
        ("recording", t!("Laurel: recording {name}", name = name))
    } else if game["recording"] == true && game["mode"] == "fixed" {
        ("recording", t!("Laurel: recording"))
    } else {
        ("waiting", t!("Laurel: waiting for a game"))
    }
}

/// Keeps the tray icon on the recorder state, in the set for the taskbar theme
/// (light or dark) and at the system's small icon size, and the clip item on what a
/// clip request does.
fn watch_tray(app: AppHandle) {
    std::thread::spawn(move || {
        let mut shown = None;
        let mut marking = false;
        loop {
            let marks = clip_answer(&app) == Answer::Marker;
            if marks != marking {
                update_tray(&app);
                marking = marks;
            }
            let (state, tooltip) = tray_state(&app);
            let theme = if win::taskbar_light() { "light" } else { "dark" };
            let want = win::small_icon_size();
            let size = tray_icons::SIZES.iter().copied().find(|s| *s >= want).unwrap_or(48);
            let now = (state, theme, size, tooltip.clone());
            if shown.as_ref() != Some(&now) {
                if let (Some(tray), Some(png)) = (app.tray_by_id("main"), tray_icons::png(theme, state, size)) {
                    match tauri::image::Image::from_bytes(png) {
                        Ok(icon) => {
                            let _ = tray.set_icon(Some(icon));
                            let _ = tray.set_tooltip(Some(&tooltip));
                            log!("tray: {state} ({theme} taskbar, {size} px)");
                        }
                        Err(e) => log!("tray icon {theme}-{state}-{size}: {e}"),
                    }
                }
                shown = Some(now);
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    });
}

/// A5: what Windows says about the end of the session goes to app.log; the engine
/// supervisor reads `win::session_ending`.
fn on_session(event: win::SessionEvent) {
    match event {
        win::SessionEvent::Asked(why) => log!("Windows asks to end the session ({why})"),
        win::SessionEvent::Ending => log!("Windows is ending the session"),
        win::SessionEvent::Canceled => log!("Windows did not end the session"),
    }
}

/// Scripted end-to-end check for development: clip, screenshot, engine crash and
/// restart, clip again. Writes "selftest: PASS" or "selftest: FAIL ..." to app.log.
/// The copy of settings.json made before the self-test (see setup).
struct SettingsBackup(PathBuf);

fn selftest(app: AppHandle) {
    let engine = app.state::<Engine>().inner().clone();
    let wait_ready = |what: &str| {
        let deadline = Instant::now() + Duration::from_secs(60);
        while engine.state()["state"] != "ready" {
            if Instant::now() > deadline {
                return Err(format!("engine not ready {what}"));
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        Ok(())
    };
    let clip = || -> Result<Value, String> {
        let r = engine.request("saveClip", Value::Null, CLIP_TIMEOUT)?;
        for key in ["path", "thumbnail"] {
            let path = r[key].as_str().ok_or(format!("saveClip without {key}"))?;
            if !std::path::Path::new(path).exists() {
                return Err(format!("{key} missing on disk: {path}"));
            }
        }
        log!("[selftest] clip ok: {r}");
        Ok(r)
    };
    // Notices on, sounds off while the self-test runs (it kills the engine on purpose);
    // the user's settings are restored at the end.
    let notifier = app.state::<Notifier>().inner().clone();
    let user_settings = notifier.settings();
    let _ = notifier.set_settings(Settings { overlay: true, sounds: false, ..user_settings.clone() });
    // The checks before check_sessions are of the clips, whatever the user's mode.
    app.state::<Arc<Detector>>().set_sessions(false);
    // The checks read the English texts.
    i18n::set("en");
    let run = || -> Result<(), String> {
        wait_ready("at start")?;
        check_windows_name()?;
        check_player_stats(&app)?;
        check_single_instance(&app)?;
        check_language()?;
        std::thread::sleep(Duration::from_secs(8)); // let the "Recording" notice expire
        let first = clip()?;
        check_library(&app, &first)?;
        check_storage(&app, &engine)?;
        check_overlay(&engine, &notifier)?;
        check_autoclip(&app)?;
        log!("[selftest] screenshot ok: {}", engine.request("screenshot", Value::Null, SHOT_TIMEOUT)?);
        check_video(&app, &engine, &wait_ready)?;
        check_audio(&app, &engine)?;
        check_microphone(&app, &engine)?;
        log!("[selftest] targets: {}", engine.request("listTargets", Value::Null, SHOT_TIMEOUT)?);
        log!("[selftest] status: {}", engine.request("status", Value::Null, SHOT_TIMEOUT)?);
        let log_start = engine_log_len();
        log!("[selftest] killing the engine");
        let killed = Instant::now();
        engine.kill();
        // A26: an engine that ended on its own is started again only after OBS's
        // hook in a game could see it go (HOOK_RELEASE_WAIT in engine.rs).
        let deadline = Instant::now() + Duration::from_secs(5);
        while engine.state()["state"] != "stopped" && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        while engine.state()["state"] == "stopped" && killed.elapsed() < Duration::from_secs(30) {
            std::thread::sleep(Duration::from_millis(20));
        }
        let gap = killed.elapsed();
        log!("[selftest] killed engine started again after {:.1} s", gap.as_secs_f64());
        if gap < Duration::from_secs(6) {
            return Err(format!("the engine started again {:.1} s after it was killed", gap.as_secs_f64()));
        }
        wait_ready("after the restart")?;
        check_crash_report(&engine, &wait_ready, log_start)?;
        check_session_end(&engine, &wait_ready)?;
        check_engine_quit(&engine, &wait_ready)?;
        check_health(&engine, &wait_ready)?;
        check_stuck_engine(&app, &engine, &wait_ready)?;
        std::thread::sleep(Duration::from_secs(4));
        clip()?;
        check_games(&app, &engine)?;
        check_window_only(&app, &engine)?;
        check_sessions(&app, &engine)?;
        check_hotkeys(&app)?;
        check_toggle_and_cursor(&app, &engine)
    };
    let outcome = run();
    i18n::set(&user_settings.language);
    let _ = notifier.set_settings(user_settings);
    // Back to the settings copied before the self-test, also after a check that
    // failed before putting its own changes back.
    if let Some(backup) = app.try_state::<SettingsBackup>() {
        let saved = Store::open(&backup.0).get();
        match app.state::<Arc<Store>>().set(saved) {
            Ok(()) => {
                let _ = std::fs::remove_file(&backup.0);
            }
            Err(e) => log!("selftest: settings not put back: {e}"),
        }
    }
    // After a pass, what the self-test made goes; after a failure it stays to be
    // looked at, until a self-test passes.
    let outcome = match outcome {
        Ok(()) => clean_selftest_files(&app),
        Err(e) => {
            log!("[selftest] its clips stay in {} until a self-test passes", selftest_capture_dir().display());
            Err(e)
        }
    };
    match outcome {
        Ok(()) => log!("selftest: PASS"),
        Err(e) => log!("selftest: FAIL {e}"),
    }
    quit(&app);
}

/// The self-test's capture folder, in place of the player's (see setup).
fn selftest_capture_dir() -> PathBuf {
    std::env::temp_dir().join("laurel-selftest-capture")
}

/// The self-test's library index and thumbnails, apart from the player's: scanning
/// its capture folder would otherwise drop the player's items (see setup).
fn selftest_library_dir() -> PathBuf {
    std::env::temp_dir().join("laurel-selftest-library")
}

/// What the self-test sent to the Recycle Bin: the items that came from its folders
/// in %TEMP%, all named "laurel-selftest-" (laurel-selftest-storage was an earlier
/// self-test's).
fn selftest_recycled() -> Result<Vec<win::Recycled>, String> {
    let temp = std::env::temp_dir();
    // %TEMP% may be written with short 8.3 names; the long form is checked too.
    let prefixes: Vec<String> = [Some(temp.clone()), std::fs::canonicalize(&temp).ok()]
        .into_iter()
        .flatten()
        .map(|dir| format!(r"{}\laurel-selftest-", dir.to_string_lossy().trim_start_matches(r"\\?\").trim_end_matches('\\')).to_lowercase())
        .collect();
    let ours = |item: &win::Recycled| prefixes.iter().any(|p| item.original.to_lowercase().starts_with(p));
    Ok(win::recycled(&temp)?.into_iter().filter(ours).collect())
}

/// Files and bytes in a folder, its subfolders included.
fn folder_size(dir: &Path) -> (u64, u64) {
    let mut total = (0, 0);
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        match entry.metadata() {
            Ok(m) if m.is_dir() => {
                let (files, bytes) = folder_size(&entry.path());
                total = (total.0 + files, total.1 + bytes);
            }
            Ok(m) => total = (total.0 + 1, total.1 + m.len()),
            Err(_) => {}
        }
    }
    total
}

/// Last step of a self-test that passed: what the self-test made goes for good, from
/// this run and from any earlier one that failed. Its capture folder (clips,
/// screenshots, Recently deleted) and its library's thumbnails are deleted, the
/// library's entries go with a scan, and the files it sent to the Recycle Bin are
/// taken out of it. Only the self-test's own folders are touched.
fn clean_selftest_files(app: &AppHandle) -> Result<(), String> {
    let library = app.state::<Arc<Library>>();
    let capture = selftest_capture_dir();
    let thumbs = library.thumbs_dir().to_path_buf();
    if !thumbs.starts_with(selftest_library_dir()) || app.state::<Arc<Storage>>().folder() != capture {
        return Err(format!("cleanup: the folders are not the self-test's ({}, {})", app.state::<Arc<Storage>>().folder().display(), thumbs.display()));
    }
    let (mut files, mut bytes) = (0, 0);
    for dir in [&capture, &thumbs] {
        let (f, b) = folder_size(dir);
        (files, bytes) = (files + f, bytes + b);
        match std::fs::remove_dir_all(dir) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("cleanup: {}: {e}", dir.display())),
            _ => {}
        }
    }
    let (_, entries) = library.scan()?;
    let recycled = selftest_recycled()?;
    for item in &recycled {
        bytes += std::fs::metadata(&item.data).map_or(0, |m| m.len());
        win::remove_recycled(item).map_err(|e| format!("cleanup: {e}"))?;
    }
    let left = library.list(None, None)?.len() + library.list_deleted()?.len();
    let left_recycled = selftest_recycled()?.len();
    log!(
        "[selftest] cleanup: {files} files deleted from its folders, {entries} library entries dropped, {} items taken out of the Recycle Bin, {:.1} MB in all; left: {left} library items, {left_recycled} in the Recycle Bin, capture folder {}",
        recycled.len(),
        bytes as f64 / 1e6,
        capture.exists()
    );
    if left > 0 || left_recycled > 0 || capture.exists() || thumbs.exists() {
        return Err("cleanup: the self-test's files were not all removed".into());
    }
    Ok(())
}

/// Size of engine.log now, to read what is written after.
fn engine_log_len() -> u64 {
    log_len("engine")
}

/// What engine.log got since it was `start` bytes long, with the part in
/// engine.old.log if it rotated meanwhile.
fn engine_log_since(start: u64) -> String {
    log_since("engine", start)
}

/// Size of the log `<name>.log` now.
fn log_len(name: &str) -> u64 {
    log::dir().and_then(|d| std::fs::metadata(d.join(format!("{name}.log"))).ok()).map_or(0, |m| m.len())
}

/// What `<name>.log` got since it was `start` bytes long, with the part in
/// `<name>.old.log` if it rotated meanwhile.
fn log_since(name: &str, start: u64) -> String {
    let Some(dir) = log::dir() else {
        return String::new();
    };
    let current = std::fs::read(dir.join(format!("{name}.log"))).unwrap_or_default();
    let bytes = match current.get(start as usize..) {
        Some(tail) => tail.to_vec(),
        None => {
            let old = std::fs::read(dir.join(format!("{name}.old.log"))).unwrap_or_default();
            [old.get(start as usize..).unwrap_or_default(), &current].concat()
        }
    };
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Self-test of A38: with the engine's request thread held (the "simulateHang"
/// request, as the stuck save of package 10), a clip request through the app's own
/// path expires after 40 s and the ping after 5 s more. The engine writes the
/// stack of each of its threads once, at 40 s; the app writes its line, shows the
/// notice and restarts the engine, which cannot quit in order and is killed; the
/// new engine records and saves a clip, whose save leaves its steps in engine.log.
fn check_stuck_engine(app: &AppHandle, engine: &Engine, wait_ready: &dyn Fn(&str) -> Result<(), String>) -> Result<(), String> {
    let (engine_start, app_start) = (engine_log_len(), log_len("app"));
    let holder = engine.clone();
    let hang = std::thread::spawn(move || holder.request("simulateHang", json!({ "secs": 90 }), Duration::from_secs(100)));
    std::thread::sleep(Duration::from_secs(1));
    let asked = Instant::now();
    let result = request_clip_now(app, ClipSource::Hotkey, None, Instant::now());
    let expired = asked.elapsed();
    let deadline = Instant::now() + Duration::from_secs(20);
    while engine.state()["state"] == "ready" {
        if Instant::now() > deadline {
            return Err("the stuck engine was not restarted".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let ended = asked.elapsed();
    let held = hang.join().map_err(|_| "the simulateHang thread panicked")?;
    wait_ready("after the stuck engine was restarted")?;
    let restarted = asked.elapsed();
    let engine_lines = engine_log_since(engine_start);
    let app_lines = log_since("app", app_start);
    let hang_lines: Vec<&str> = engine_lines.lines().filter(|l| l.contains("[laurel] hang:")).collect();
    let main = hang_lines.iter().find(|l| l.contains(" \"main\": ")).copied().unwrap_or_default();
    log!(
        "[selftest] stuck engine: the clip request ended after {:.1} s ({result:?}), the engine after {:.1} s, a new one ready after {:.1} s; the held request: {held:?}; {} lines of stacks; the main thread: {main}",
        expired.as_secs_f64(),
        ended.as_secs_f64(),
        restarted.as_secs_f64(),
        hang_lines.len()
    );
    if result != Err("The recorder froze and was restarted; the last minutes were lost.".into()) {
        return Err(format!("the clip request to the stuck engine gave {result:?}"));
    }
    if !(Duration::from_secs(44)..Duration::from_secs(50)).contains(&expired) {
        return Err(format!("the clip request to the stuck engine ended after {:.1} s, not 45", expired.as_secs_f64()));
    }
    // Once, when the watch, which looks every second, first saw it past 40 s.
    let headers: Vec<&str> = hang_lines.iter().filter(|l| l.contains("the stacks of the engine's threads follow")).copied().collect();
    let ran = headers
        .first()
        .and_then(|l| l.split_once("[laurel] hang: the request \"simulateHang\" has run for "))
        .and_then(|(_, rest)| rest.split_once(" s;"))
        .and_then(|(secs, _)| secs.parse::<f64>().ok());
    if headers.len() != 1 || !ran.is_some_and(|secs| (40.0..42.0).contains(&secs)) {
        return Err(format!("engine.log has not the stacks of the held request once, at 40 s: {headers:?}"));
    }
    for needed in ["[laurel] simulating a stuck request: holding the request thread for 90 s", "[laurel] hang: end of the stacks", "==== engine exited: exit code 1"] {
        if !engine_lines.contains(needed) {
            return Err(format!("engine.log has no \"{needed}\""));
        }
    }
    // The request thread, asleep in simulateHang: its stack goes through the engine.
    if main.matches("laurel-engine.exe+0x").count() < 2 {
        return Err("engine.log has no stack of the engine's main thread through laurel-engine.exe".into());
    }
    if !hang_lines.iter().any(|l| l.contains(" \"libobs: graphics thread\": ") && l.contains("obs.dll+0x")) {
        return Err("engine.log has no stack of libobs' graphics thread".into());
    }
    for needed in [
        "engine stuck: no answer to a clip request in 40 s, nor to a ping in 5 s; restarting it",
        "critical notice shown: Clip not saved",
        "engine did not exit after shutdown; killing it",
        "engine restarted: it had stopped answering",
        "the engine was killed: the next one starts after 6 s",
    ] {
        if !app_lines.contains(needed) {
            return Err(format!("app.log has no \"{needed}\""));
        }
    }
    // The new engine records and saves a clip, through the same path.
    let deadline = Instant::now() + Duration::from_secs(15);
    while !engine.request("status", Value::Null, SHOT_TIMEOUT).is_ok_and(|s| s["recording"] == true) {
        if Instant::now() > deadline {
            return Err("the replay buffer did not run after the stuck engine was restarted".into());
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    std::thread::sleep(Duration::from_secs(4));
    let before = engine_log_len();
    let saved = request_clip_now(app, ClipSource::Hotkey, None, Instant::now())?;
    let text = engine_log_since(before);
    let steps: Vec<&str> = text.lines().filter(|l| l.contains("[laurel] clip") || l.contains("thumbnail") || l.contains("[laurel] hang:")).collect();
    log!("[selftest] stuck engine: the new engine saved {}; the steps: {steps:?}", saved["path"]);
    let wanted = ["[laurel] clip: path from OBS: ", "[laurel] clip: thumbnail started", "[laurel] clip: thumbnail done in ", "[laurel] clip saved in "];
    if steps.len() != wanted.len() || steps.iter().zip(wanted).any(|(line, want)| !line.contains(want)) {
        return Err("a clip's save did not leave its steps in engine.log, in order and alone".into());
    }
    Ok(())
}

/// Self-test of A19: engine.log tells how each engine ended (the one the self-test
/// just killed, exit code 1), and an engine that crashes leaves there the exception,
/// where it happened and its stack before the supervisor restarts it. The crash is
/// a deliberate access violation (the "crash" request), which ends without a Windows
/// Error Reporting report.
/// Self-test of A21: an engine asked to quit (Laurel closing, or an update about to
/// run its installer) has told engine.log how it ended, after its own
/// "[laurel] shutdown", by the time Engine::shutdown returns; and after an update
/// whose installer did not start, the engine runs again.
fn check_engine_quit(engine: &Engine, wait_ready: &dyn Fn(&str) -> Result<(), String>) -> Result<(), String> {
    let start = engine_log_len();
    let asked = Instant::now();
    engine.shutdown();
    let took = asked.elapsed();
    let text = engine_log_since(start);
    let shutdown = text.lines().position(|l| l.contains("[laurel] shutdown"));
    let exited = text.lines().position(|l| l.ends_with("==== engine exited: exit code 0"));
    engine.resume();
    wait_ready("after the engine quit and resumed")?;
    log!("[selftest] engine quit in {} ms: shutdown line {shutdown:?}, exit line {exited:?}; resumed", took.as_millis());
    match (shutdown, exited) {
        (Some(s), Some(e)) if s < e => Ok(()),
        _ => Err("engine.log does not tell how the engine ended when Engine::shutdown returns".into()),
    }
}

/// Self-test of A24 and A25: when the health watch finds the graphics device lost
/// or the running replay buffer without video for 20 s (both faked with the
/// "simulateHealth" request), the engine shuts down in order and ends with its own
/// exit code, and the supervisor starts a new one; each new engine checks its real
/// device at start.
fn check_health(engine: &Engine, wait_ready: &dyn Fn(&str) -> Result<(), String>) -> Result<(), String> {
    let start = engine_log_len();
    let simulate = |problem: &str, secs: u64| -> Result<u128, String> {
        let asked = Instant::now();
        engine.request("simulateHealth", json!({ "problem": problem }), SHOT_TIMEOUT)?;
        let deadline = asked + Duration::from_secs(secs);
        while engine.state()["state"] == "ready" {
            if Instant::now() > deadline {
                return Err(format!("the engine did not end for the simulated {problem}"));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let ended = asked.elapsed().as_millis();
        wait_ready(&format!("after the simulated {problem}"))?;
        Ok(ended)
    };
    let lost = simulate("device", 15)?;
    // The stall check needs the replay buffer running.
    let deadline = Instant::now() + Duration::from_secs(15);
    while !engine.request("status", Value::Null, SHOT_TIMEOUT).is_ok_and(|s| s["recording"] == true) {
        if Instant::now() > deadline {
            return Err("the replay buffer did not run again after the simulated device loss".into());
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    let stalled = simulate("stall", 40)?;
    let text = engine_log_since(start);
    let lines: Vec<&str> = text.lines().filter(|l| l.contains("[laurel] health:") || l.contains("[laurel] shutdown") || l.contains("==== engine")).collect();
    log!("[selftest] health: device loss ended the engine in {lost} ms, the stall in {stalled} ms; {lines:?}");
    for needed in [
        "[laurel] health: graphics device ok",
        "[laurel] health: the graphics device was lost: 0x887A0005 (DXGI_ERROR_DEVICE_REMOVED, simulated)",
        "==== engine exited: exit code 60 (the engine's graphics device was lost)",
        "[laurel] health: the replay buffer got no video frame for 20 s",
        "==== engine exited: exit code 61 (the recording got no video)",
    ] {
        if !lines.iter().any(|l| l.contains(needed)) {
            return Err(format!("engine.log has no \"{needed}\""));
        }
    }
    // In order: each of the two engines logged its shutdown before its exit line.
    let exits: Vec<usize> = lines.iter().enumerate().filter(|(_, l)| l.contains("exit code 60") || l.contains("exit code 61")).map(|(i, _)| i).collect();
    if exits.iter().any(|&i| i == 0 || !lines[i - 1].contains("[laurel] shutdown")) {
        return Err("an engine ended for its health without shutting down in order".into());
    }
    Ok(())
}

fn check_crash_report(engine: &Engine, wait_ready: &dyn Fn(&str) -> Result<(), String>, log_start: u64) -> Result<(), String> {
    if engine.request("crash", Value::Null, SHOT_TIMEOUT).is_ok() {
        return Err("the engine answered the crash request".into());
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    while engine.state()["state"] == "ready" && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
    }
    wait_ready("after the crash")?;
    let text = engine_log_since(log_start);
    let lines: Vec<&str> = text.lines().filter(|l| l.contains("==== engine exited") || l.contains("[laurel] crash:")).collect();
    let frames = lines.iter().filter(|l| l.contains("crash: called from")).count();
    let first = lines.iter().find(|l| l.contains("unhandled exception")).copied().unwrap_or_default();
    let exits: Vec<&str> = lines.iter().filter_map(|l| l.split_once("==== engine exited: ").map(|(_, e)| e)).collect();
    log!("[selftest] crash report: {first:?}, {frames} return addresses; engines ended: {exits:?}");
    for needed in [
        "==== engine exited: exit code 1",
        "crash: unhandled exception 0xC0000005 (EXCEPTION_ACCESS_VIOLATION)",
        " at laurel-engine.exe+0x",
        ", writing 0x0000000000000008",
        "crash: called from laurel-engine.exe+0x",
        "crash: thread name: main",
        "crash: end of report",
        "==== engine exited: exit code 0xC0000005 (STATUS_ACCESS_VIOLATION)",
    ] {
        if !lines.iter().any(|l| l.contains(needed)) {
            return Err(format!("engine.log has no \"{needed}\""));
        }
    }
    Ok(())
}

/// Self-test of A5: while Windows ends the session (the WM_QUERYENDSESSION it sends
/// at a restart, sent here to the app's session window), an engine that ends is not
/// started again; once the end is stopped (WM_ENDSESSION with FALSE), it is.
fn check_session_end(engine: &Engine, wait_ready: &dyn Fn(&str) -> Result<(), String>) -> Result<(), String> {
    let before = win::session_ending();
    win::simulate_session_end(true)?;
    let asked = win::session_ending();
    engine.kill();
    let waiting = |secs: u64| {
        let deadline = Instant::now() + Duration::from_secs(secs);
        loop {
            let state = engine.state();
            if state["state"] == "stopped" && state["message"] == "Windows is ending the session" {
                return true;
            }
            if Instant::now() > deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    let stopped = waiting(5);
    std::thread::sleep(Duration::from_secs(3));
    let still = waiting(0);
    win::simulate_session_end(false)?;
    let after = win::session_ending();
    wait_ready("after the end of the session was stopped")?;
    log!("[selftest] session end: ending before {before}, asked {asked}; engine waiting {stopped}, still after 3 s {still}; end stopped {}, engine ready", !after);
    if before || !asked || !stopped || !still || after {
        return Err("the engine did not wait for the end of the session".into());
    }
    Ok(())
}

/// Self-test of the interface language: the Portuguese strings load, a count picks
/// its form, fields are filled in, and English comes back.
fn check_language() -> Result<(), String> {
    i18n::set("pt-BR");
    let saved = t!("Clip saved");
    let last = t!("Last {secs} s", secs = 30);
    let items = (i18n::tr_plural(1, "{n} item", "{n} items", &[]), i18n::tr_plural(3, "{n} item", "{n} items", &[]));
    let script = i18n::script();
    i18n::set("en");
    let english = t!("Clip saved");
    log!("[selftest] language: {saved:?}, {last:?}, {items:?}; window script {} bytes; back to English: {english:?}", script.len());
    if saved == "Clip saved" || last.contains("{secs}") || items.0 == items.1 || english != "Clip saved" || !script.contains("\"pt-BR\"") {
        return Err("the interface language did not behave".into());
    }
    Ok(())
}

/// Self-test of game detection (specs game.detection, game.manual-add): a program
/// inside the first installed game's folder on this PC is that game, and an ignored
/// game is ignored. Then, with detection on, a PowerShell window added as a game is
/// found, recording runs, a clip carries the game's name, and recording pauses
/// after the window closes. The rules of classification and detection, timings
/// included, are tests of laurel-app-core; this checks them on the real PC.
fn check_games(app: &AppHandle, engine: &Engine) -> Result<(), String> {
    use games::Verdict;
    let detector = app.state::<Arc<Detector>>().inner().clone();
    let store = app.state::<Arc<Store>>().inner().clone();
    let settings = store.get();
    {
        let catalog = detector.catalog();
        log!("[selftest] installed games: {} {}", catalog.store_games().len(), catalog.counts());
        if let Some(game) = catalog.store_games().first() {
            let inside = format!(r"{}\Game\Binaries\Win64\Game-Win64-Shipping.exe", game.dir);
            let ignoring = Settings { ignored_games: vec![IgnoredGame { key: game.id.key.clone(), name: game.id.name.clone() }], ..settings.clone() };
            let verdicts = (catalog.classify(&inside, &settings.user_games()), catalog.classify(&inside, &ignoring.user_games()));
            log!("[selftest] classify in {}: {:?}", game.id.name, verdicts);
            if verdicts != (Verdict::Game(game.id.clone()), Verdict::Ignored(game.id.clone())) {
                return Err("library classification failed".into());
            }
        } else {
            log!("[selftest] no installed games; library classification not exercised");
        }
    }

    // A27: a program added by hand is named after its version resource, not its
    // window title (a music player's is the song); a program that runs others keeps
    // the title. (How long a hooked game keeps the capture is a test of
    // laurel-app-core.)
    {
        let own = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let shell = powershell().to_string_lossy().into_owned();
        let title = "A song title";
        let described = win::file_description(&own);
        let own_name = default_game_name(&own, Some(title));
        let shell_name = default_game_name(&shell, Some(title));
        log!("[selftest] added-game names: this program's resource {described:?}, named {own_name:?}; powershell.exe named {shell_name:?}");
        if described.is_none() || own_name == title || shell_name != title {
            return Err("added-game names went wrong".into());
        }
    }

    // With a real game open, detection would pick it: the live check is skipped.
    let open = detector.games_open();
    if !open.is_empty() {
        log!("[selftest] games open ({open:?}): live detection check skipped");
        return Ok(());
    }
    let shell = powershell();
    let name = "Laurel self-test game";
    let mut custom = settings.custom_games.clone();
    custom.push(CustomGame { path: shell.to_string_lossy().into_owned(), name: name.into() });
    store.set(Settings { custom_games: custom, ..settings.clone() }).map_err(|e| e.to_string())?;
    detector.set_mode(Mode::Detect);
    let outcome = (|| -> Result<(), String> {
        let status = |key: &str| engine.request("status", Value::Null, SHOT_TIMEOUT).map(|s| s[key].clone());
        // Stopping the replay buffer completes asynchronously.
        wait_until("recording to stop without a game", &|| status("recording").is_ok_and(|r| r == false))?;
        let mut child = quiet_window(&shell, name)?;
        let found = wait_until("the game", &|| detector.current().is_some_and(|g| g.id.name == name));
        let result = found.and_then(|_| {
            wait_until("recording", &|| status("recording").is_ok_and(|r| r == true))?;
            log!("[selftest] game detected: {}", detector.snapshot());
            // A27: a game added by hand can be renamed, and the detected game follows.
            let path = shell.to_string_lossy().into_owned();
            let renamed = "Laurel renamed test game";
            games_rename(app.clone(), path.clone(), format!("  {renamed} "))?;
            wait_until("the renamed game", &|| detector.current().is_some_and(|g| g.id.name == renamed))?;
            let empty = games_rename(app.clone(), path.clone(), "   ".into());
            games_rename(app.clone(), path.clone(), name.into())?;
            wait_until("the game's name back", &|| detector.current().is_some_and(|g| g.id.name == name))?;
            log!("[selftest] renamed the game to {renamed:?} and back; an empty name: {empty:?}");
            if empty.is_ok() {
                return Err("an empty game name was accepted".into());
            }
            std::thread::sleep(Duration::from_secs(4));
            let mut saved = engine.request("saveClip", Value::Null, CLIP_TIMEOUT)?;
            attach_game(app, &mut saved);
            finish_saved(app, &mut saved);
            log!("[selftest] game clip: {saved}");
            let path = saved["path"].as_str().unwrap_or_default();
            if !path.contains(name) || !std::path::Path::new(path).exists() {
                return Err(format!("the clip is not named after the game: {path}"));
            }
            // The fallback deadline counts from the start of the capture, not from
            // when the game was found: after an engine restart it starts over.
            let log_start = engine_log_len();
            let asked = Instant::now();
            engine.restart();
            let deadline = Instant::now() + Duration::from_secs(10);
            while engine.state()["state"] == "ready" && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(25));
            }
            wait_until("the engine to restart", &|| engine.state()["state"] == "ready")?;
            let restarted = Instant::now();
            // A26: a restart for new settings stops the engine in order (its game
            // capture stops, and the hook in the game is free), not by a kill.
            let text = engine_log_since(log_start);
            let shutdown = text.lines().position(|l| l.contains("[laurel] shutdown"));
            let exited = text.lines().position(|l| l.contains("==== engine exited:"));
            let exit = exited.and_then(|i| text.lines().nth(i)).and_then(|l| l.split_once("==== engine exited: ")).map(|(_, e)| e.to_string());
            log!("[selftest] restart with the game: in order {:?}, {exit:?}, ready again after {} ms", shutdown.zip(exited).map(|(s, e)| s < e), asked.elapsed().as_millis());
            if !matches!((shutdown, exited), (Some(s), Some(e)) if s < e) || exit.as_deref() != Some("exit code 0") {
                return Err("the restart for new settings did not stop the engine in order".into());
            }
            // The PowerShell window has no swap chain, so it is never hooked; it is
            // not elevated either, so no restart as administrator may be offered,
            // and after 15 s its window is recorded instead (spec capture.game-hook).
            wait_until("the hook check", &|| detector.hook_checked())?;
            let waited = restarted.elapsed();
            log!("[selftest] hook check {:.1} s after the engine restart", waited.as_secs_f64());
            if waited < Duration::from_secs(14) {
                return Err(format!("the window fallback came {:.1} s after the capture started again", waited.as_secs_f64()));
            }
            let snapshot = detector.snapshot();
            let target = status("target")?;
            log!("[selftest] hook check: {snapshot}; engine target {target}; Laurel elevated: {}, this process elevated: {:?}", win::self_elevated(), win::process_elevated(std::process::id()));
            if snapshot["needsAdmin"] != false || win::process_elevated(std::process::id()) != Some(win::self_elevated()) {
                return Err("the elevation check went wrong".into());
            }
            if snapshot["capture"] != "window" || !target.as_str().unwrap_or_default().starts_with("window:") {
                return Err("the window capture fallback did not start".into());
            }
            // OBS logs each try of its game capture to hook the game; the
            // window-only game's check (check_window_only) counts on that line.
            let attempts = engine_log_since(log_start).lines().filter(|l| l.contains("attempting to hook")).count();
            log!("[selftest] hook attempts by OBS before the window fallback: {attempts}");
            if attempts == 0 {
                return Err("no \"attempting to hook\" line from OBS's game capture".into());
            }
            // No hook reports a game recorded by its window, and the game audio
            // still has to follow its process (spec audio.per-app).
            let follows = status("audio")?["follows"].clone();
            log!("[selftest] game audio follows {follows}");
            if !follows.as_str().is_some_and(|exe| exe.eq_ignore_ascii_case("powershell.exe")) {
                return Err(format!("the game audio does not follow the game's window: {follows}"));
            }
            // A minimized game is still open (a game in exclusive fullscreen
            // minimizes on Alt+Tab): the capture and the replay buffer stay.
            let hwnd = detector.current().map_or(0, |g| g.hwnd);
            win::minimize_no_activate(hwnd);
            std::thread::sleep(Duration::from_secs(8));
            let still = detector.current().is_some_and(|g| g.id.name == name);
            let recording = status("recording")?;
            win::restore_no_activate(hwnd);
            log!("[selftest] minimized game: still the game {still}, recording {recording}");
            if !still || recording != true {
                return Err("a minimized game counted as closed".into());
            }
            // While the game is recorded by its window, its hook is tried again: a
            // game capture goes over the window capture for a while, then comes off
            // when it does not hook (the PowerShell window never is).
            detector.retry_hook_now();
            wait_until("a hook try", &|| status("probing").is_ok_and(|p| p == true))?;
            let during = status("target")?;
            wait_until("the hook try to end", &|| status("probing").is_ok_and(|p| p == false))?;
            let snapshot = detector.snapshot();
            log!("[selftest] hook try over {during}, then {snapshot}");
            if !during.as_str().unwrap_or_default().starts_with("window:") || snapshot["capture"] != "window" {
                return Err("the hook try changed the capture".into());
            }
            // A23: when the game's window moves to another of its processes (as
            // Fortnite's from its anti-cheat bootstrapper to the game), the capture
            // follows it. The first window is minimized, so a second PowerShell
            // window becomes the game's; then the first comes back and the second
            // closes, and the capture goes back to the first.
            let first = format!("window:{name}:");
            let other = "Laurel self-test game window 2";
            let second = format!("window:{other}:");
            win::minimize_no_activate(hwnd);
            let mut child2 = quiet_window(&shell, other)?;
            let pid2 = child2.id();
            let moved = wait_until("the capture to follow the second window", &|| {
                detector.current().is_some_and(|g| g.pid == pid2) && status("target").is_ok_and(|t| t.as_str().unwrap_or_default().starts_with(&second))
            });
            let after = (detector.snapshot(), status("probing"));
            win::restore_no_activate(hwnd);
            let _ = child2.kill();
            let _ = child2.wait();
            moved?;
            log!("[selftest] game moved to pid {pid2}: {}; probing {:?}", after.0, after.1);
            if after.0["capture"] != "window" || after.1 != Ok(Value::Bool(false)) {
                return Err("the capture did not stay on the moved window".into());
            }
            wait_until("the capture to go back to the first window", &|| status("target").is_ok_and(|t| t.as_str().unwrap_or_default().starts_with(&first)))?;
            log!("[selftest] game back to its first window: {}", detector.snapshot());
            Ok(())
        });
        let _ = child.kill();
        let _ = child.wait();
        result?;
        wait_until("the game to close", &|| detector.current().is_none())?;
        wait_until("recording to pause", &|| status("recording").is_ok_and(|r| r == false))?;
        // With no game, the game audio follows nothing, so it stops trying again.
        let follows = status("audio")?["follows"].clone();
        log!("[selftest] game closed: {}; game audio follows {follows}", detector.snapshot());
        if !follows.is_null() {
            return Err(format!("the game audio still follows {follows} with no game"));
        }

        // Screen recording (spec capture.screen): with no game open, the primary
        // monitor is recorded; turned off, nothing is captured again.
        detector.set_screen(Some(detect::Screen { monitor: String::new(), switch_to_games: true }));
        wait_until("screen recording", &|| status("recording").is_ok_and(|r| r == true) && status("target").is_ok_and(|t| t.as_str().unwrap_or_default().starts_with("monitor-id:")))?;
        std::thread::sleep(Duration::from_secs(2));
        let size = status("captureSize")?;
        log!("[selftest] screen recording: {}; capture {size}", detector.snapshot());
        // A screen clip is named "Screen …" and listed under Screen.
        let mut saved = engine.request("saveClip", Value::Null, CLIP_TIMEOUT)?;
        attach_game(app, &mut saved);
        finish_saved(app, &mut saved);
        let path = saved["path"].as_str().unwrap_or_default().to_string();
        log!("[selftest] screen clip: {path}");
        if !fileish_name(&path).starts_with("Screen ") {
            detector.set_screen(None);
            return Err(format!("the screen clip is not named Screen: {path}"));
        }
        detector.set_screen(None);
        wait_until("screen recording to stop", &|| status("recording").is_ok_and(|r| r == false))?;
        if size[0].as_u64().unwrap_or_default() == 0 {
            return Err("screen recording captured nothing".into());
        }
        Ok(())
    })();
    detector.set_screen(detect::screen_of(&settings));
    store.set(settings).map_err(|e| e.to_string())?;
    detector.set_mode(Mode::Fixed("none".into()));
    outcome
}

/// Windows PowerShell, whose windows the self-test opens as games.
fn powershell() -> PathBuf {
    let root = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    root.join(r"System32\WindowsPowerShell\v1.0\powershell.exe")
}

/// A PowerShell window off every monitor that does not take the focus, so the test
/// does not disturb whoever uses the PC; it closes by itself after 2 min.
fn quiet_window(shell: &std::path::Path, title: &str) -> Result<std::process::Child, String> {
    use std::os::windows::process::CommandExt;
    let form = "Add-Type -AssemblyName System.Windows.Forms, System.Drawing; \
        Add-Type -ReferencedAssemblies System.Windows.Forms -TypeDefinition 'public class QuietForm : System.Windows.Forms.Form { protected override bool ShowWithoutActivation { get { return true; } } }'; \
        $f = New-Object QuietForm; $f.Text = 'TITLE'; $f.StartPosition = 'Manual'; \
        $f.Location = New-Object System.Drawing.Point(-6000, -6000); $f.Size = New-Object System.Drawing.Size(960, 600); \
        $t = New-Object System.Windows.Forms.Timer; $t.Interval = 120000; $t.Add_Tick({ $f.Close() }); $t.Start(); \
        [System.Windows.Forms.Application]::Run($f)"
        .replace("TITLE", title);
    std::process::Command::new(shell).args(["-NoProfile", "-Command", &form]).creation_flags(0x0800_0000).spawn().map_err(|e| e.to_string())
}

/// Runs `check` with a quiet window open, and closes it.
fn with_quiet_window(shell: &std::path::Path, title: &str, check: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    let mut window = quiet_window(shell, title)?;
    let result = check();
    let _ = window.kill();
    let _ = window.wait();
    result
}

/// Waits up to 25 s for `done`.
fn wait_until(what: &str, done: &dyn Fn() -> bool) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(25);
    while !done() {
        if Instant::now() > deadline {
            return Err(format!("timed out waiting for {what}"));
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Ok(())
}

/// Self-test of A39: a window-only game of the curated list is recorded by its
/// window from the start, with no game capture, so OBS never tries its hook, no
/// hook check after 15 s and no hook retries, while its sound follows its process.
/// Roblox cannot be opened here, so the shipped curated list gets a window-only
/// entry for powershell.exe for this check, and comes back as shipped at the end.
fn check_window_only(app: &AppHandle, engine: &Engine) -> Result<(), String> {
    let detector = app.state::<Arc<Detector>>().inner().clone();
    let store = app.state::<Arc<Store>>().inner().clone();
    let shell = powershell();
    let name = "Laurel self-test window-only game";
    let open = detector.games_open();
    if !open.is_empty() {
        log!("[selftest] games open ({open:?}): window-only game check skipped");
        return Ok(());
    }
    let mut list: Value = serde_json::from_str(games::SHIPPED).map_err(|e| e.to_string())?;
    let entries = list["games"].as_array_mut().ok_or("the shipped curated list has no games")?;
    entries.push(json!({ "exe": "powershell.exe", "name": name, "windowOnly": true }));
    detector.set_curated(games::Curated::parse(&list.to_string())?);
    let screen = detect::screen_of(&store.get());
    let outcome = (|| -> Result<(), String> {
        // Any PowerShell window open on the PC is now this game.
        let open = detector.games_open();
        if !open.is_empty() {
            log!("[selftest] PowerShell windows open ({open:?}): window-only game check skipped");
            return Ok(());
        }
        detector.set_screen(None);
        detector.set_mode(Mode::Detect);
        let status = |key: &str| engine.request("status", Value::Null, SHOT_TIMEOUT).map(|s| s[key].clone());
        wait_until("recording to stop without a game", &|| status("recording").is_ok_and(|r| r == false))?;
        let log_start = engine_log_len();
        let mut child = quiet_window(&shell, name)?;
        let result = (|| -> Result<(), String> {
            wait_until("the window-only game", &|| detector.current().is_some_and(|g| g.id.name == name))?;
            wait_until("recording", &|| status("recording").is_ok_and(|r| r == true))?;
            // The first capture the game gets is its window's.
            let target = status("target")?;
            let follows = status("audio")?["follows"].clone();
            log!("[selftest] window-only game: {}; engine target {target}; game audio follows {follows}", detector.snapshot());
            if detector.snapshot()["capture"] != "window" || !target.as_str().unwrap_or_default().starts_with("window:") {
                return Err("the window-only game was not recorded by its window from the start".into());
            }
            if !follows.as_str().is_some_and(|exe| exe.eq_ignore_ascii_case("powershell.exe")) {
                return Err(format!("the game audio does not follow the window-only game: {follows}"));
            }
            // Past the hook check and the window fallback's 15 s, and a hook retry
            // asked for now: still the window, and no hook tried.
            std::thread::sleep(Duration::from_secs(17));
            detector.retry_hook_now();
            std::thread::sleep(Duration::from_secs(3));
            let (after, retrying) = (status("target")?, status("probing")?);
            let text = engine_log_since(log_start);
            let attempts = text.lines().filter(|l| l.contains("attempting to hook")).count();
            let retries = text.lines().filter(|l| l.contains("trying the game hook over the window capture")).count();
            log!("[selftest] window-only game 20 s later: same target {}, hook retry running {retrying}, hook checked {}; engine.log: {attempts} hook attempts, {retries} hook retries", after == target, detector.hook_checked());
            if after != target || retrying != false || detector.hook_checked() || attempts > 0 || retries > 0 {
                return Err("the window-only game's hook was tried".into());
            }
            Ok(())
        })();
        let _ = child.kill();
        let _ = child.wait();
        result?;
        wait_until("the window-only game to close", &|| detector.current().is_none())?;
        wait_until("recording to pause", &|| status("recording").is_ok_and(|r| r == false))
    })();
    detector.set_mode(Mode::Fixed("none".into()));
    detector.set_curated(games::Curated::shipped());
    detector.set_screen(screen);
    outcome
}

/// Self-test of the whole sessions (spec record.full-session) with the real engine: in
/// the whole session mode, a game (a PowerShell window) is recorded to one file from its
/// capture to its close, with no replay buffer; two clip requests in a row meanwhile put
/// one marker where the session is (spec clip.bookmarks), and two achievements unlocked
/// together, without Steam, put one each where they were unlocked (spec
/// autoclip.steam-achievements); the markers keep it, although it is under a minute, and
/// the file is then in the library with them, from where a part of it is saved as a clip.
/// In another game, the disk almost full ends a session, which its marker keeps, and room
/// again starts another file; over their size limit (spec storage.limits), the two in the
/// library then leave while that one goes on, past the Recycle Bin and with no clip; and it,
/// under a minute, without a marker and ended by the change of the mode during a game, is
/// discarded, with the replay buffer back. The engine is then killed during a session: the
/// next engine records another one, and the interrupted one is recovered with its marker
/// once the game closes. The rules are tests of laurel-app-core.
fn check_sessions(app: &AppHandle, engine: &Engine) -> Result<(), String> {
    let detector = app.state::<Arc<Detector>>().inner().clone();
    let store = app.state::<Arc<Store>>().inner().clone();
    let library = app.state::<Arc<Library>>().inner().clone();
    let open = detector.games_open();
    if !open.is_empty() {
        log!("[selftest] games open ({open:?}): the sessions are not checked");
        return Ok(());
    }
    let settings = store.get();
    let (shell, name) = (powershell(), "Laurel self-test session");
    let mut custom = settings.custom_games.clone();
    custom.push(CustomGame { path: shell.to_string_lossy().into_owned(), name: name.into() });
    let achievements = app.state::<Arc<steam::Achievements>>().inner().clone();
    store.set(Settings { custom_games: custom, ..selftest_achievements(&achievements, &settings) }).map_err(|e| e.to_string())?;
    let mode = |mode: &str| {
        let mut chosen = store.get().to_json();
        chosen["recordingMode"] = json!(mode);
        set_settings(app.clone(), chosen).map(|_| ())
    };
    let status = || engine.request("status", Value::Null, SHOT_TIMEOUT);
    let recording = || status().is_ok_and(|s| s["session"]["state"] == "recording" && s["recording"] == false);
    let sessions = || library.list(Some("session"), None);
    let outcome = (|| -> Result<(), String> {
        // Those that a run that failed left in the self-test's own library.
        for left in sessions()? {
            library.purge(left["path"].as_str().unwrap_or_default(), false)?;
        }
        mode("session")?;
        detector.set_screen(None);
        detector.set_mode(Mode::Detect);
        let marked = std::cell::Cell::new(0);
        with_quiet_window(&shell, name, || {
            wait_until("the session", &recording)?;
            std::thread::sleep(Duration::from_secs(6));
            let before = status()?["session"].clone();
            let path = before["path"].as_str().unwrap_or_default();
            save_clip(app, ClipSource::TitleBar);
            save_clip(app, ClipSource::Tray);
            wait_until("the marker", &|| library.markers(path).is_ok_and(|m| !m.is_empty()))?;
            std::thread::sleep(Duration::from_millis(500));
            let markers = library.markers(path)?;
            log!("[selftest] session: {before}; {}; two clip requests meanwhile: markers at {markers:?} ms", detector.snapshot());
            let listed = sessions()?.len();
            library.scan()?;
            if detector.snapshot()["session"] != true || listed + sessions()?.len() > 0 {
                return Err("the session was not being recorded, or was already in the library".into());
            }
            let now = before["recordedMs"].as_u64().unwrap_or_default();
            if now < 5000 || markers.len() != 1 || !(now..now + 1000).contains(&markers[0]) {
                return Err("the clip requests did not put one marker where the session was".into());
            }
            marked.set(markers[0]);

            // Told a second after they were unlocked, as when the helper is held up.
            let key = detector.current().ok_or("no game during the session")?.id.key;
            let now = status()?["session"]["recordedMs"].as_u64().unwrap_or_default();
            let at_ms = steam::now_ms() - 1000;
            for (id, name) in [("LAUREL_SELFTEST_1", "Self-test trophy"), ("LAUREL_SELFTEST_2", "Second trophy"), ("LAUREL_SELFTEST_3", "Common trophy")] {
                achievements.on_unlock(480, &key, name, &json!({ "id": id, "name": name, "description": "", "atMs": at_ms }));
            }
            let markers: Vec<u64> = library.markers(path)?.into_iter().filter(|at| *at != marked.get()).collect();
            log!("[selftest] session at {now} ms: two achievements that count and one that does not, unlocked 1000 ms before: markers at {markers:?} ms");
            // Around that second before `now`, by what the engine's answers take, and well
            // before the moment they were told.
            if markers.len() != 2 || !markers.iter().all(|at| (now - 1200..now - 500).contains(at)) {
                return Err("the achievements did not put two markers where they were unlocked".into());
            }
            Ok(())
        })?;
        wait_until("the session in the library", &|| sessions().is_ok_and(|s| !s.is_empty()))?;
        let session = sessions()?.remove(0);
        log!("[selftest] session in the library: {session}");
        let path = session["path"].as_str().unwrap_or_default();
        let in_folder = Path::new(path).parent() == Some(app.state::<Arc<Storage>>().dirs().sessions.as_path());
        let thumbnail = session["thumbnail"].as_str().is_some_and(|t| Path::new(t).exists());
        if !in_folder || !fileish_name(path).starts_with(name) || session["game"] != name || session["audioTracks"] != 3 || !thumbnail || session["durationMs"].as_i64().unwrap_or_default() < 5000 {
            return Err("the session is not in the library as it should be".into());
        }
        let markers: Vec<(u64, &str)> = session["markers"].as_array().into_iter().flatten().map(|m| (m["atMs"].as_u64().unwrap_or_default(), m["achievement"]["name"].as_str().unwrap_or_default())).collect();
        let mut names: Vec<&str> = markers.iter().map(|(_, name)| *name).collect();
        names.sort_unstable();
        if names != ["", "Second trophy", "Self-test trophy"] || !markers.contains(&(marked.get(), "")) {
            return Err("the session's markers are not in its library item".into());
        }
        let part = library.trim(path, 1.0, 4.0, false)?;
        log!("[selftest] part of the session: {part}");
        if part["kind"] != "clip" || !(2500..=4500).contains(&part["durationMs"].as_i64().unwrap_or_default()) {
            return Err("the part of the session is not a clip of about 3 s".into());
        }

        with_quiet_window(&shell, name, || {
            wait_until("another session", &recording)?;
            std::thread::sleep(Duration::from_secs(2));
            let recorded = || Ok::<String, String>(status()?["session"]["path"].as_str().unwrap_or_default().to_string());
            let (storage, chosen, second) = (app.state::<Arc<Storage>>(), store.get(), recorded()?);
            save_clip(app, ClipSource::Tray);
            wait_until("a marker in the second session", &|| library.markers(&second).is_ok_and(|m| !m.is_empty()))?;
            store.set(Settings { min_free_gb: u32::MAX, ..chosen.clone() }).map_err(|e| e.to_string())?;
            wait_until("the session to end with the disk almost full", &|| storage.is_paused() && status().is_ok_and(|s| s["session"].is_null() && s["recording"] == false))?;
            wait_until("that session in the library", &|| sessions().is_ok_and(|s| s.len() == 2))?;
            store.set(chosen.clone()).map_err(|e| e.to_string())?;
            wait_until("a session in another file with room again", &recording)?;
            let third = recorded()?;
            log!("[selftest] disk almost full during a session: {second} kept, then {third} recorded");
            if third == second || third == path || storage.is_paused() {
                return Err("the disk almost full did not end the session and start another".into());
            }

            // The first leaves while the third is recorded; the second is the last one in the
            // library, which stays.
            let clips = library.list(Some("clip"), None)?.len();
            store.set(Settings { session_limit_enabled: true, session_limit_gb: 0, recycle: true, ..chosen.clone() }).map_err(|e| e.to_string())?;
            wait_until("the oldest session to leave for the size limit", &|| sessions().is_ok_and(|s| s.len() == 1))?;
            store.set(chosen).map_err(|e| e.to_string())?;
            let in_bin = selftest_recycled()?.iter().any(|i| fileish_name(&i.original).eq_ignore_ascii_case(fileish_name(path)));
            let clips_left = library.list(Some("clip"), None)?.len();
            log!("[selftest] sessions over their size limit: {path} left the library (on the disk {}, in the Recycle Bin {in_bin}), {clips_left} of {clips} clips left; {}", Path::new(path).exists(), status()?["session"]);
            if Path::new(path).exists() || in_bin || clips_left != clips || !Path::new(&second).exists() || recorded()? != third || !Path::new(&third).exists() {
                return Err("the sessions' size limit did not remove only the oldest session".into());
            }

            mode("clips")?;
            wait_until("the replay buffer in place of the session", &|| status().is_ok_and(|s| s["session"].is_null() && s["recording"] == true))?;
            wait_until("the short session to be discarded", &|| !Path::new(&third).exists())?;
            log!("[selftest] session under a minute: {third} discarded; {} in the library; {}", sessions()?.len(), detector.snapshot());
            if sessions()?.len() != 1 {
                return Err("the short session was not discarded".into());
            }
            Ok(())
        })?;

        mode("session")?;
        let interrupted = std::cell::RefCell::new(String::new());
        with_quiet_window(&shell, name, || {
            wait_until("a session to interrupt", &recording)?;
            let recorded = || Ok::<String, String>(status()?["session"]["path"].as_str().unwrap_or_default().to_string());

            // A41: the PC sleeps, and the session goes on in another file.
            let slept = recorded()?;
            engine.request("simulateSleep", json!({ "secs": 11 }), SHOT_TIMEOUT)?;
            wait_until("a session in another file after a sleep", &|| recording() && recorded().is_ok_and(|path| path != slept))?;
            wait_until("the short session from before the sleep to be discarded", &|| !Path::new(&slept).exists())?;
            log!("[selftest] video held for 11 s during a session: {slept} ended, {} recorded; {}", recorded()?, detector.snapshot());

            std::thread::sleep(Duration::from_secs(4));
            let path = recorded()?;
            save_clip(app, ClipSource::Tray);
            wait_until("a marker in the session to interrupt", &|| library.markers(&path).is_ok_and(|m| !m.is_empty()))?;
            // The next fragments, one a second, take the marker's moment to the disk.
            std::thread::sleep(Duration::from_secs(3));
            engine.kill();
            wait_until("a session in the engine that started again", &recording)?;
            let next = recorded()?;
            // Longer than Laurel takes to look for a session to recover.
            std::thread::sleep(Duration::from_secs(6));
            log!("[selftest] engine killed during a session: {path} interrupted, {next} recorded; {} in the library", sessions()?.len());
            if next == path || !recording() || sessions()?.len() != 1 {
                return Err("the engine's end did not start another session, or the interrupted one was recovered during the game".into());
            }
            interrupted.replace(path);
            Ok(())
        })?;
        wait_until("the interrupted session in the library", &|| sessions().is_ok_and(|s| s.len() == 2))?;
        let interrupted = interrupted.into_inner();
        let session = sessions()?.into_iter().find(|s| s["path"] == interrupted.as_str()).ok_or("the session that was interrupted is not the one in the library")?;
        let waiting = library.pending_sessions();
        log!("[selftest] interrupted session recovered: {session}; still waiting: {waiting:?}");
        if session["game"] != name || session["audioTracks"] != 3 || session["markers"].as_array().map_or(0, Vec::len) != 1 || session["durationMs"].as_i64().unwrap_or_default() < 5000 || !waiting.is_empty() {
            return Err("the interrupted session is not in the library as it should be".into());
        }
        wait_until("the game to close", &|| detector.current().is_none())?;
        wait_until("recording to pause", &|| status().is_ok_and(|s| s["recording"] == false))
    })();
    detector.set_mode(Mode::Fixed("none".into()));
    detector.set_sessions(false);
    detector.set_screen(detect::screen_of(&settings));
    store.set(settings).map_err(|e| e.to_string())?;
    outcome
}

/// Self-test of the hotkeys (spec clip.hotkeys), typed for real: a hotkey typed on
/// the keyboard fires through Raw Input, and a second press within the clip
/// cooldown is ignored (A33); recording a new hotkey saves it, refuses one that
/// another action uses, and can be cancelled. The rules themselves are tests of
/// laurel-app-core. The typed keys are F13 and F14, which applications do not use;
/// they go to whatever window has the focus.
fn check_hotkeys(app: &AppHandle) -> Result<(), String> {
    const VK_CONTROL: u16 = 0x11;
    const VK_F13: u16 = 0x7C;
    const VK_F14: u16 = 0x7D;
    let hotkeys = app.try_state::<Hotkeys>().ok_or("hotkeys unavailable")?;
    let store = app.state::<Arc<Store>>().inner().clone();
    let saved = store.get();
    let wait = |what: &str, done: &dyn Fn() -> bool| -> Result<(), String> {
        let deadline = Instant::now() + Duration::from_secs(3);
        while !done() {
            if Instant::now() > deadline {
                return Err(format!("timed out waiting for {what}"));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok(())
    };
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let listener = app.listen("hotkey-rejected", move |e| {
        let _ = tx.send(e.payload().to_string());
    });
    let outcome = (|| -> Result<(), String> {
        set_hotkeys(app, |s| s.hotkey_clip = "F14".into());
        // A33: two presses in a row give one clip request; the second is ignored.
        let requests = app.state::<ClipRequests>();
        let (before, ignored) = (hotkeys.presses(), requests.ignored.load(Ordering::SeqCst));
        win::send_keys(&[(VK_F14, false), (VK_F14, true), (VK_F14, false), (VK_F14, true)]);
        // The press count goes up before the clip request is made, so the wait is
        // for the second request to be ignored too.
        wait("F14 to fire twice", &|| hotkeys.presses() == before + 2 && requests.ignored.load(Ordering::SeqCst) > ignored)?;
        let ignored = requests.ignored.load(Ordering::SeqCst) - ignored;
        log!("[selftest] typed F14 twice: the clip hotkey fired twice, {ignored} request ignored by the clip cooldown");
        if ignored != 1 {
            return Err(format!("two quick clip hotkey presses left {ignored} requests ignored, not 1"));
        }

        hotkeys.capture("screenshot");
        win::send_keys(&[(VK_CONTROL, false), (VK_F13, false), (VK_F13, true), (VK_CONTROL, true)]);
        wait("Ctrl+F13 to be recorded", &|| store.get().hotkey_screenshot == "Ctrl+F13")?;
        hotkeys.capture("clip");
        win::send_keys(&[(VK_CONTROL, false), (VK_F13, false), (VK_F13, true), (VK_CONTROL, true)]);
        let rejected = rx.recv_timeout(Duration::from_secs(3)).map_err(|_| "a hotkey used by another action was not refused".to_string())?;
        hotkeys.cancel_capture();
        log!("[selftest] recorded Ctrl+F13 for screenshots; the same for clips was refused: {rejected}; capture cancelled: {}", hotkeys.capturing().is_none());
        if !rejected.contains("Already used for Screenshot") || hotkeys.capturing().is_some() || store.get().hotkey_clip != "F14" {
            return Err("recording a hotkey did not behave".into());
        }
        Ok(())
    })();
    app.unlisten(listener);
    hotkeys.cancel_capture();
    set_hotkeys(app, |s| {
        s.hotkey_clip = saved.hotkey_clip;
        s.hotkey_screenshot = saved.hotkey_screenshot;
        s.hotkey_toggle = saved.hotkey_toggle;
    });
    outcome
}

/// Self-test of recording on/off (spec record.toggle) and of the cursor option
/// (capture.cursor): a recording on/off hotkey (F16, typed) turns recording off,
/// which stops the replay buffer and drops the capture, and on again; off and on
/// without waiting for that stop, it goes on recording; the engine hides and shows
/// the cursor without restarting the capture.
fn check_toggle_and_cursor(app: &AppHandle, engine: &Engine) -> Result<(), String> {
    const VK_F16: u16 = 0x7F;
    let detector = app.state::<Arc<Detector>>().inner().clone();
    let store = app.state::<Arc<Store>>().inner().clone();
    let saved = store.get();
    let status = || engine.request("status", Value::Null, SHOT_TIMEOUT);
    let until = |what: &str, done: &dyn Fn() -> bool| -> Result<(), String> {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done() {
            if Instant::now() > deadline {
                return Err(format!("timed out waiting for {what}"));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Ok(())
    };
    let outcome = (|| -> Result<(), String> {
        set_hotkeys(app, |s| s.hotkey_toggle = "F16".into());
        win::send_keys(&[(VK_F16, false), (VK_F16, true)]);
        until("recording to turn off", &|| !detector.enabled())?;
        until("the replay buffer to stop", &|| status().is_ok_and(|s| s["recording"] == false))?;
        let off = status()?;
        let tray_off = tray_state(app);
        log!("[selftest] F16 turned recording off: target {}, recording {}, saved setting {}; tray {:?}", off["target"], off["recording"], store.get().recording_enabled, tray_off);
        if off["target"] != "none" || store.get().recording_enabled || tray_off.0 != "off" {
            return Err("turning recording off kept the capture".into());
        }
        win::send_keys(&[(VK_F16, false), (VK_F16, true)]);
        until("recording to turn on", &|| detector.enabled())?;
        until("the replay buffer to start", &|| status().is_ok_and(|s| s["recording"] == true))?;
        let tray_on = tray_state(app);
        log!("[selftest] F16 turned recording on: target {}; tray {:?}; taskbar light {}, small icon {} px", status()?["target"], tray_on, win::taskbar_light(), win::small_icon_size());
        if tray_on.0 == "off" {
            return Err(format!("the tray still shows recording off: {tray_on:?}"));
        }

        // Issue #31: turned off and on again while the replay buffer still stops, it
        // goes on recording, which the status alone does not prove: a clip is saved.
        std::thread::sleep(Duration::from_secs(2));
        set_recording_enabled(app, false, false);
        let stopping = status()?["recording"] == true;
        let asked = Instant::now();
        set_recording_enabled(app, true, false);
        let took = asked.elapsed();
        std::thread::sleep(Duration::from_secs(2));
        let again = status()?;
        let clip = engine.request("saveClip", Value::Null, CLIP_TIMEOUT)?;
        log!("[selftest] recording off and on again: the replay buffer still stopping {stopping}; back on in {} ms, recording {} with {}; clip {}", took.as_millis(), again["recording"], again["encoder"], clip["path"]);
        if !stopping {
            return Err("the replay buffer had already stopped when recording was turned on again, so that was not checked".into());
        }
        if again["recording"] != true {
            return Err("recording turned on again before the replay buffer stopped did not go on".into());
        }

        let before = status()?["totalFrames"].as_u64().unwrap_or_default();
        let hidden = engine.request("setCursor", json!({ "enabled": false }), SHOT_TIMEOUT)?;
        let shown = engine.request("setCursor", json!({ "enabled": true }), SHOT_TIMEOUT)?;
        std::thread::sleep(Duration::from_millis(300));
        let after = status()?;
        log!("[selftest] cursor: hidden {hidden}, shown {shown}; frames kept going: {before} -> {}", after["totalFrames"]);
        if hidden["cursor"] != false || shown["cursor"] != true || after["totalFrames"].as_u64().unwrap_or_default() <= before {
            return Err("the cursor switch failed".into());
        }
        Ok(())
    })();
    set_hotkeys(app, |s| s.hotkey_toggle = saved.hotkey_toggle.clone());
    if detector.enabled() != saved.recording_enabled {
        set_recording_enabled(app, saved.recording_enabled, false);
    }
    outcome
}

/// Self-test of the single instance: a second start of the program (as a probe)
/// finds this one running and asks it to show its window, which then shows.
fn check_single_instance(app: &AppHandle) -> Result<(), String> {
    let main = app.get_webview_window("main").ok_or("no main window")?;
    let _ = main.hide();
    std::thread::sleep(Duration::from_millis(300));
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let code = std::process::Command::new(exe).arg("--instance-probe").status().map_err(|e| e.to_string())?.code();
    let shown = Instant::now();
    while !main.is_visible().unwrap_or(false) && shown.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(100));
    }
    let visible = main.is_visible().unwrap_or(false);
    log!("[selftest] single instance: a second start exited with {code:?}; this window shown again: {visible}");
    if code != Some(3) || !visible {
        return Err("a second start was not stopped or did not show this window".into());
    }
    Ok(())
}

/// Self-test of the player diagnostics (A30): every monitor has a refresh rate, the
/// main window's monitor is found, and a stretch makes the expected line.
fn check_player_stats(app: &AppHandle) -> Result<(), String> {
    let displays = win::displays();
    let window = app.get_webview_window("main").and_then(|w| w.hwnd().ok()).and_then(|h| win::window_display(h.0 as isize));
    log!("[selftest] displays {displays:?}; main window on {window:?}");
    if displays.is_empty() || displays.iter().any(|d| d.hz == 0 || d.width <= 0) || !displays[0].primary {
        return Err("the monitors or their refresh rates were not read".into());
    }
    let Some(window) = window else {
        return Err("the main window's monitor was not found".into());
    };
    let stats = json!({ "file": "Test.mp4", "width": 1920, "height": 1080, "fps": 120.0, "wall": 4.0, "media": 4.0, "decoded": 480, "dropped": 2, "frames": 576, "full": false, "rate": 1.0, "ended": "paused" });
    let moved = win::Display { hz: window.hz + 1, ..window.clone() };
    let line = player_line(&stats, &window, Some(&moved));
    let want = format!("player: \"Test.mp4\" 1920x1080 120 fps, 4.0 s on {window}: 1.000 s of video per second, 120.0 frames decoded/s, 2 dropped, page drawn 144.0 times/s; ended: paused; now on {moved}");
    log!("[selftest] player line: {line}");
    if line != want {
        return Err(format!("the player line is {line:?}, not {want:?}"));
    }
    Ok(())
}

/// Self-test of info.txt's Windows name (A6), from this PC's registry; the rule
/// itself is tested in app/core/tests/log.rs.
fn check_windows_name() -> Result<(), String> {
    let windows = |name: &str| win::reg_string(win::HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", name).unwrap_or_default();
    let (product, build) = (windows("ProductName"), windows("CurrentBuild"));
    let here = laurel_app_core::log::windows_name(&product, &build);
    log!("[selftest] Windows in info.txt: {here} (registry: {product}, build {build})");
    if !here.starts_with("Windows") || build.parse::<u32>().is_err() {
        return Err("the Windows name or build could not be read".into());
    }
    Ok(())
}

/// The file name of a path written with either kind of slash.
fn fileish_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

/// Self-test of the library in the app: the saved clip, named after its game, is
/// indexed; a 0.5 to 3.0 s trim through the app's FFmpeg (the runtime's program, as
/// the app finds it) gives a clip of about that length with every audio track; and
/// the trim leaves through Recently deleted for the Windows Recycle Bin, with its
/// thumbnail. The library's rules are tests of laurel-app-core, and real trims frame
/// by frame and a clip in use are tests of laurel-app-win.
fn check_library(app: &AppHandle, saved: &Value) -> Result<(), String> {
    let library = app.state::<Arc<Library>>();
    // The clip's name is the pattern's, given the game, as a saved clip gets it.
    let path = app.state::<Arc<Storage>>().apply_naming(saved["path"].as_str().ok_or("saveClip without path")?, Some("Laurel self-test"), library.thumbs_dir());
    log!("[selftest] named: {path}");
    if !std::path::Path::new(&path).exists() {
        return Err(format!("naming failed: {path}"));
    }
    let path = path.as_str();
    let item = library.add(path, Some("Laurel self-test".into()))?;
    log!("[selftest] library item: {item}");
    let trimmed = library.trim(path, 0.5, 3.0, false)?;
    log!("[selftest] trimmed: {trimmed}");
    let duration = trimmed["durationMs"].as_i64().unwrap_or_default();
    let tracks = trimmed["audioTracks"].as_i64().unwrap_or_default();
    if !(2000..=4000).contains(&duration) || tracks != item["audioTracks"].as_i64().unwrap_or(-1) {
        return Err(format!("unexpected trim: {duration} ms, {tracks} audio tracks"));
    }
    // To the Recycle Bin, through Recently deleted (spec library.trash).
    let exists = |p: &str| std::path::Path::new(p).exists();
    let (trim_path, thumb) = (trimmed["path"].as_str().unwrap_or_default().to_string(), trimmed["thumbnail"].as_str().unwrap_or_default().to_string());
    let trashed = library.delete(&trim_path)?["path"].as_str().unwrap_or_default().to_string();
    library.purge(&trashed, true)?;
    let listed = library.list(Some("clip"), None)?.iter().chain(library.list_deleted()?.iter()).any(|i| i["path"] == trim_path.as_str() || i["path"] == trashed.as_str());
    // In the Recycle Bin, under the name it had in Recently deleted; the self-test's
    // last step takes it out.
    let name = fileish_name(&trashed).to_lowercase();
    let in_bin = selftest_recycled()?.iter().any(|i| fileish_name(&i.original).to_lowercase() == name);
    log!("[selftest] trim deleted to {trashed}, then to the Recycle Bin: still on disk {}, still listed {listed}, thumbnail left {}, in the Recycle Bin {in_bin}", exists(&trim_path) || exists(&trashed), !thumb.is_empty() && exists(&thumb));
    if !trashed.contains(r"\.deleted\") || exists(&trim_path) || exists(&trashed) || listed || (!thumb.is_empty() && exists(&thumb)) || !in_bin {
        return Err("the trim did not leave through Recently deleted for the Recycle Bin".into());
    }
    Ok(())
}

/// Self-test of the video settings (spec quality.encoding): the engine lists the
/// encoders it can use and records with one; the processor encoder at 720p, 30 fps
/// and 15 s, set in the settings, reaches the engine after a restart, with the
/// all-PC clip sound (audio.separate-tracks); then the player's settings come back.
fn check_video(app: &AppHandle, engine: &Engine, wait_ready: &dyn Fn(&str) -> Result<(), String>) -> Result<(), String> {
    let list = engine.request("listEncoders", Value::Null, SHOT_TIMEOUT)?;
    let ids: Vec<&str> = list.as_array().into_iter().flatten().filter_map(|e| e["id"].as_str()).collect();
    let info = engine.state()["info"].clone();
    log!("[selftest] encoders: {ids:?}; recording with {} (fallbacks {}, copy through memory {})", info["encoder"], info["encoderFallbacks"], info["encoderCopy"]);
    if !ids.contains(&"obs_x264") || !ids.iter().any(|id| info["encoder"] == *id) {
        return Err(format!("unexpected encoders: {ids:?}, in use {}", info["encoder"]));
    }
    // A28: the engine tells when OBS reroutes NVENC's texture encoder (null here,
    // where the encoder takes the frames on the GPU it renders on).
    if info.get("encoderCopy").is_none() {
        return Err("the engine state has no encoderCopy".into());
    }
    // A13: the engine says which GPU it renders on and why (high performance on a
    // PC with two GPUs), so log packages show it.
    let adapter = &info["adapter"];
    log!("[selftest] video adapter: {adapter}");
    if !adapter["index"].is_u64() || !adapter["name"].is_string() || !["only GPU", "high performance", "default", "asked"].iter().any(|r| adapter["reason"] == *r) {
        return Err(format!("the engine did not report its video adapter: {adapter}"));
    }
    let store = app.state::<Arc<Store>>();
    let original = store.get();
    let original_mix = original.audio_mix.clone();
    let original_mic = (original.mic_enabled, original.mic_device.clone(), original.mic_noise.clone());
    let test = Settings { video_encoder: "x264".into(), video_preset: "performance".into(), video_height: 720, video_fps: 30, clip_secs: 15, audio_mix: "pc-mic".into(), mic_enabled: false, mic_device: "laurel-selftest-mic".into(), mic_noise: "speex".into(), ..original.clone() };
    // A restart is asynchronous: the old engine may still read as ready for a moment,
    // so wait for it to go before waiting for the new one.
    let restart = |what: &str| -> Result<(), String> {
        engine.restart();
        let deadline = Instant::now() + Duration::from_secs(10);
        while engine.state()["state"] == "ready" && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(25));
        }
        wait_ready(what)
    };
    store.set(test).map_err(|e| e.to_string())?;
    let result = restart("after the video change").map(|_| engine.state()["info"].clone());
    store.set(original).map_err(|e| e.to_string())?;
    restart("after restoring the video")?;
    let changed = result?;
    let restored = engine.state()["info"].clone();
    log!(
        "[selftest] video settings: encoder {}, output {}, fps {}, buffer {} s, clip sound {}, microphone {}; restored: {}, clip sound {}, microphone {}",
        changed["encoder"], changed["output"], changed["fps"], changed["bufferSecs"], changed["audioMix"], changed["microphone"], restored["encoder"], restored["audioMix"], restored["microphone"]
    );
    if changed["encoder"] != "obs_x264" || changed["output"][1] != 720 || changed["fps"] != 30 || changed["bufferSecs"] != 15 || changed["audioMix"] != "pc-mic" {
        return Err("the video settings did not reach the engine".into());
    }
    // Spec audio.mic: a restarted engine takes the microphone switch and device, and
    // the noise suppression (audio.mic-processing).
    if changed["microphone"] != json!({ "enabled": false, "device": "laurel-selftest-mic", "noise": "speex" }) {
        return Err(format!("the microphone choice did not reach the engine: {}", changed["microphone"]));
    }
    if restored["microphone"] != json!({ "enabled": original_mic.0, "device": original_mic.1, "noise": original_mic.2 }) {
        return Err(format!("the microphone choice was not restored: {}", restored["microphone"]));
    }
    if restored["audioMix"] != original_mix.as_str() {
        return Err(format!("the clip sound was not restored: {}", restored["audioMix"]));
    }
    Ok(())
}

/// Self-test of the clip sound (spec audio.separate-tracks, D12 revised): the mix
/// changes in the running engine, without a restart; a clip saved with all PC sound
/// keeps its three tracks; a bad mix is refused; then the player's mix comes back.
fn check_audio(app: &AppHandle, engine: &Engine) -> Result<(), String> {
    let original = app.state::<Arc<Store>>().get().audio_mix;
    let set = |mix: &str| engine.request("setAudioMix", json!({ "mix": mix }), SHOT_TIMEOUT);
    let outcome = (|| -> Result<(), String> {
        let frames = engine.request("status", Value::Null, SHOT_TIMEOUT)?["totalFrames"].as_u64().unwrap_or_default();
        let pc = set("pc-mic")?;
        let status = engine.request("status", Value::Null, SHOT_TIMEOUT)?;
        std::thread::sleep(Duration::from_secs(3));
        let saved = engine.request("saveClip", Value::Null, CLIP_TIMEOUT)?;
        let path = saved["path"].as_str().ok_or("saveClip without path")?;
        let tracks = mp4::probe(std::path::Path::new(path))?.audio_tracks;
        let after = engine.request("status", Value::Null, SHOT_TIMEOUT)?["totalFrames"].as_u64().unwrap_or_default();
        let game = set("game")?;
        let bad = set("loud");
        log!(
            "[selftest] clip sound: {} (status {}), clip {path} with {tracks} audio tracks; then {}; bad mix refused: {:?}; frames {frames} -> {after}",
            pc["mix"], status["audio"]["mix"], game["mix"], bad.as_ref().err()
        );
        if pc["mix"] != "pc-mic" || status["audio"]["mix"] != "pc-mic" || tracks != 3 || game["mix"] != "game" || bad.is_ok() {
            return Err("the clip sound did not change in the engine".into());
        }
        if after <= frames {
            return Err("the engine stopped while the clip sound changed".into());
        }
        Ok(())
    })();
    let restored = set(&original);
    log!("[selftest] clip sound restored: {restored:?}");
    outcome.and(restored.map(|_| ()))
}

/// Self-test of the microphone (spec audio.mic; A16 and A20 of the stability tests):
/// closed ("idle") while nothing is recorded, as in the self-test, open while a
/// capture records (the screen here) and closed again without it; the switch and
/// the device apply without a restart; a device that is not connected is reported
/// instead of tried every 3 s; a request for another try is taken. Then the
/// player's capture and microphone come back.
fn check_microphone(app: &AppHandle, engine: &Engine) -> Result<(), String> {
    let chosen = app.state::<Arc<Store>>().get();
    let target = engine.request("status", Value::Null, SHOT_TIMEOUT)?["target"].as_str().unwrap_or("none").to_string();
    let wait_for = |states: &[&str], secs: u64| -> Result<String, String> {
        let deadline = Instant::now() + Duration::from_secs(secs);
        loop {
            let now = engine.microphone()["state"].as_str().unwrap_or_default().to_string();
            if states.contains(&now.as_str()) {
                return Ok(now);
            }
            if Instant::now() > deadline {
                return Err(format!("the microphone is {now}, expected {states:?}: {}", engine.microphone()));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    let set = |enabled: bool, device: &str| engine.request("setMicrophone", json!({ "enabled": enabled, "device": device }), SHOT_TIMEOUT);
    const OPEN: &[&str] = &["ok", "failed", "denied", "missing"];
    let outcome = (|| -> Result<(), String> {
        set(true, "default")?;
        let idle = wait_for(&["idle"], 5)?;
        let mics = engine.request("listMicrophones", Value::Null, SHOT_TIMEOUT)?;
        engine.request("setCapture", json!({ "target": "monitor:0" }), SHOT_TIMEOUT)?;
        let open = wait_for(OPEN, 10)?;
        let retried = if open == "missing" {
            open.clone()
        } else {
            engine.request("retryMicrophone", Value::Null, SHOT_TIMEOUT)?;
            std::thread::sleep(Duration::from_millis(300));
            wait_for(&["ok", "failed", "denied"], 10)?
        };
        set(false, "default")?;
        let off = wait_for(&["off"], 5)?;
        set(true, "laurel-selftest-no-such-microphone")?;
        let missing = wait_for(&["missing"], 5)?;
        set(true, "default")?;
        // The state read before the engine takes the change is the old one.
        let deadline = Instant::now() + Duration::from_secs(5);
        while engine.microphone()["device"] != "default" && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        let back = wait_for(OPEN, 10)?;
        // Noise suppression (audio.mic-processing, 2026-11-07): OBS's filter goes on
        // the open microphone with each method and comes off when switched off; a
        // clip saved with RNNoise keeps its three audio tracks.
        let noise = |method: &str| -> Result<Value, String> {
            engine.request("setMicrophone", json!({ "noise": method }), SHOT_TIMEOUT)?;
            let deadline = Instant::now() + Duration::from_secs(5);
            while engine.microphone()["noise"] != method && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(20));
            }
            Ok(engine.microphone()["noiseFilters"].clone())
        };
        let filters = [noise("rnnoise")?, noise("speex")?, noise("off")?, noise("rnnoise")?];
        std::thread::sleep(Duration::from_secs(2));
        let saved = engine.request("saveClip", Value::Null, CLIP_TIMEOUT)?;
        let clip = saved["path"].as_str().ok_or("saveClip without path")?;
        let tracks = mp4::probe(std::path::Path::new(clip))?.audio_tracks;
        noise("off")?;
        let open_now = engine.microphone()["state"] == "ok";
        engine.request("setCapture", json!({ "target": target }), SHOT_TIMEOUT)?;
        let closed = wait_for(&["idle"], 5)?;
        log!(
            "[selftest] microphone: {} listed; no recording {idle}; recording the screen {open}, after another try {retried}; switched off {off}; a device not connected {missing}; back on {back}; noise filters on the source with rnnoise, speex, off, rnnoise: {filters:?}, clip with rnnoise {tracks} audio tracks; capture {target} again {closed}",
            mics.as_array().map_or(0, Vec::len)
        );
        // Without an open microphone (none connected, or denied) there is no source
        // to filter; the choice still reaches the engine.
        let expected = if back == "ok" && open_now { [1, 1, 0, 1] } else { [filters[0].as_u64().unwrap_or(9), filters[1].as_u64().unwrap_or(9), 0, filters[3].as_u64().unwrap_or(9)] };
        if filters.iter().map(|f| f.as_u64().unwrap_or(9)).collect::<Vec<_>>() != expected || tracks != 3 {
            return Err(format!("noise suppression did not behave: filters {filters:?}, {tracks} audio tracks"));
        }
        Ok(())
    })();
    let capture = engine.request("setCapture", json!({ "target": target }), SHOT_TIMEOUT);
    let restored = engine.request("setMicrophone", json!({ "enabled": chosen.mic_enabled, "device": chosen.mic_device, "noise": chosen.mic_noise }), SHOT_TIMEOUT);
    log!("[selftest] microphone restored: {restored:?}");
    outcome.and(capture.map(|_| ())).and(restored.map(|_| ()))
}

/// Self-test of storage on this PC: a folder Windows does not let Laurel write to
/// is refused; a free-space minimum above the free space pauses recording and
/// restoring it resumes; start with Windows can be set and is restored. The size
/// limit and the folder's rules are tests of laurel-app-core.
fn check_storage(app: &AppHandle, engine: &Engine) -> Result<(), String> {
    let storage = app.state::<Arc<Storage>>();
    // An elevated Laurel may write anywhere, System32 included (the self-test also
    // runs elevated, for the hook check of A14), so only one that is not elevated
    // checks the refusal.
    if win::self_elevated() {
        log!("[selftest] Laurel elevated: unwritable folder check skipped");
    } else {
        match storage::check_writable(std::path::Path::new(r"C:\Windows\System32\laurel-selftest")) {
            Err(e) => log!("[selftest] unwritable folder refused: {e}"),
            Ok(()) => return Err("a folder in System32 was accepted".into()),
        }
    }

    // Free-space guard, through the real watcher thread.
    let store = app.state::<Arc<Store>>();
    let saved_settings = store.get();
    log!("[selftest] free space: {:?}", storage.free_space());
    store.set(Settings { min_free_gb: 1000, ..saved_settings.clone() }).map_err(|e| e.to_string())?;
    let wait = |want_paused: bool| -> Result<(bool, bool), String> {
        let deadline = Instant::now() + DISK_CHECK + Duration::from_secs(10);
        while storage.is_paused() != want_paused && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(250));
        }
        std::thread::sleep(Duration::from_millis(500));
        let status = engine.request("status", Value::Null, SHOT_TIMEOUT)?;
        Ok((storage.is_paused(), status["recording"].as_bool().unwrap_or(true)))
    };
    let paused = wait(true)?;
    store.set(saved_settings).map_err(|e| e.to_string())?;
    let resumed = wait(false)?;
    log!("[selftest] disk guard: paused (paused, recording) = {paused:?}; resumed = {resumed:?}");
    if (paused.0 && paused.1) || resumed != (false, true) {
        return Err("the free-space guard did not pause and resume".into());
    }
    if !paused.0 {
        log!("[selftest] the drive has more than 1000 GB free; the pause was not exercised");
    }

    // Start with Windows: set, read back, restore.
    let before = win::autostart_command(AUTOSTART_NAME);
    win::set_autostart(AUTOSTART_NAME, Some(&autostart_command()))?;
    let set = win::autostart_command(AUTOSTART_NAME);
    win::set_autostart(AUTOSTART_NAME, before.as_deref())?;
    let after = win::autostart_command(AUTOSTART_NAME);
    log!("[selftest] autostart set to {set:?}, restored to {after:?}");
    if set.as_deref() != Some(autostart_command().as_str()) || after != before {
        return Err("start with Windows could not be set and restored".into());
    }
    Ok(())
}

/// The self-test's achievements, of which the first two count with the settings returned:
/// LAUREL_SELFTEST_1 is ultra rare, LAUREL_SELFTEST_2 is rare, and another has no known
/// share of players.
fn selftest_achievements(achievements: &steam::Achievements, settings: &Settings) -> Settings {
    achievements.seed_percents(480, [("LAUREL_SELFTEST_1".to_string(), 2.0), ("LAUREL_SELFTEST_2".to_string(), 7.5)].into_iter().collect());
    Settings { auto_clip: true, steam_achievements: true, steam_any: false, steam_rare: true, steam_ultra: true, steam_excluded: vec![], ..settings.clone() }
}

/// Self-test of the Steam achievement auto-clips (autoclip.steam-achievements),
/// without Steam: two unlocks given to the module a moment apart, which must make one
/// clip named after the first and marked with both in the library. The rules that pick
/// which unlocks count are tests of laurel-app-core, and check_sessions has the unlocks
/// during a session.
fn check_autoclip(app: &AppHandle) -> Result<(), String> {
    let store = app.state::<Arc<Store>>();
    let before = store.get();
    let achievements = app.state::<Arc<steam::Achievements>>();
    let _ = store.set(selftest_achievements(&achievements, &before));
    achievements.set_delay(Duration::from_secs(1));
    let library = app.state::<Arc<Library>>();
    // Only a clip of this run counts: the library keeps those of a self-test that failed.
    let earlier: Vec<Value> = library.list(Some("clip"), None)?.into_iter().filter(|i| i["achievement"]["id"] == "LAUREL_SELFTEST_1").map(|i| i["path"].clone()).collect();
    let started = Instant::now();
    achievements.on_unlock(480, "steam:480", "Laurel self-test", &json!({ "id": "LAUREL_SELFTEST_1", "name": "Self-test trophy", "description": "Checks the auto-clip" }));
    std::thread::sleep(Duration::from_millis(300));
    achievements.on_unlock(480, "steam:480", "Laurel self-test", &json!({ "id": "LAUREL_SELFTEST_2", "name": "Second trophy", "description": "" }));
    let mut found = None;
    while found.is_none() && started.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(250));
        found = library.list(Some("clip"), None)?.into_iter().find(|i| i["achievement"]["id"] == "LAUREL_SELFTEST_1" && !earlier.contains(&i["path"]));
    }
    achievements.set_delay(steam::AUTO_CLIP_DELAY);
    let _ = store.set(before);
    let item = found.ok_or("no clip marked with the self-test achievement")?;
    let a = &item["achievement"];
    let path = item["path"].as_str().unwrap_or_default();
    log!("[selftest] auto-clip after {} ms: {path}; achievement {a}", started.elapsed().as_millis());
    if !path.contains("Self-test trophy") || a["tier"] != "ultra-rare" || a["percent"] != 2.0 || a["others"] != json!(["Second trophy"]) {
        return Err("the auto-clip is not named or marked as expected".into());
    }
    Ok(())
}

/// Self-test of the overlay: a notice shows without taking the focus, with the
/// overlay window styles, and hides again; a screenshot of the monitor under it is
/// taken while it is visible, for the capture-exclusion check done outside the app
/// (compare a run with LAUREL_OVERLAY_CAPTURABLE=1).
fn check_overlay(engine: &Engine, notifier: &Notifier) -> Result<(), String> {
    let hwnd = notifier.hwnd();
    if hwnd == 0 {
        return Err("overlay window not initialized".into());
    }
    let foreground = win::foreground_window();
    notifier.notify(Kind::Info, "Laurel self-test", "Checking the overlay");
    std::thread::sleep(Duration::from_millis(400));
    let ex = win::ex_style(hwnd);
    let wanted = win::WS_EX_NOACTIVATE | win::WS_EX_TOOLWINDOW | win::WS_EX_TOPMOST | win::WS_EX_TRANSPARENT | win::WS_EX_LAYERED;
    let r = win::window_rect(hwnd);
    log!(
        "[selftest] overlay visible={} focus_kept={} ex_style=0x{ex:08X} styles_ok={} display_affinity=0x{:X} rect={},{},{},{}",
        win::is_visible(hwnd),
        win::foreground_window() == foreground,
        ex & wanted == wanted && ex & win::WS_EX_APPWINDOW == 0,
        win::display_affinity(hwnd),
        r.left,
        r.top,
        r.right,
        r.bottom
    );
    if !win::is_visible(hwnd) || win::foreground_window() != foreground || ex & wanted != wanted || ex & win::WS_EX_APPWINDOW != 0 {
        return Err("overlay check failed (see the line above)".into());
    }

    // Screenshot of the monitor that holds the overlay, while the notice is visible.
    let original = engine.request("status", Value::Null, SHOT_TIMEOUT)?["target"].as_str().unwrap_or("none").to_string();
    let targets = engine.request("listTargets", Value::Null, SHOT_TIMEOUT)?;
    let monitor = targets.as_array().into_iter().flatten().find_map(|t| {
        let (target, label) = (t["target"].as_str()?, t["label"].as_str()?);
        let (size, origin) = label.split_once(" @ ")?;
        let (w, h) = size.rsplit(' ').next()?.split_once('x')?;
        let (x, y) = origin.split(' ').next()?.split_once(',')?;
        let (x, y, w, h): (i32, i32, i32, i32) = (x.parse().ok()?, y.parse().ok()?, w.parse().ok()?, h.parse().ok()?);
        (target.starts_with("monitor:") && r.left >= x && r.left < x + w && r.top >= y && r.top < y + h).then(|| (target.to_string(), x, y))
    });
    if let Some((target, x, y)) = monitor {
        engine.request("setCapture", json!({ "target": target }), SHOT_TIMEOUT)?;
        std::thread::sleep(Duration::from_millis(1500));
        let shot = engine.request("screenshot", Value::Null, SHOT_TIMEOUT)?;
        log!("[selftest] overlay screenshot: target={target} origin={x},{y} crop={},{},{},{} path={}", r.left - x, r.top - y, r.right - r.left, r.bottom - r.top, shot["path"]);
        engine.request("setCapture", json!({ "target": original }), SHOT_TIMEOUT)?;
    } else {
        log!("[selftest] no monitor target found for the overlay rect");
    }

    let shown = Instant::now();
    while win::is_visible(hwnd) && shown.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(100));
    }
    log!("[selftest] overlay hidden={} after {} ms more", !win::is_visible(hwnd), shown.elapsed().as_millis());
    if win::is_visible(hwnd) {
        return Err("overlay did not hide".into());
    }

    // A clip notice keeps the overlay up about 1.5 s: the game leaves independent
    // flip while it shows.
    notifier.notify(Kind::Clip, "Laurel self-test", "Checking the clip notice");
    let shown = Instant::now();
    std::thread::sleep(Duration::from_millis(100));
    let was_visible = win::is_visible(hwnd);
    while win::is_visible(hwnd) && shown.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(20));
    }
    let ms = shown.elapsed().as_millis();
    log!("[selftest] clip notice visible={was_visible} hidden after {ms} ms");
    if !was_visible || !(1300..=1900).contains(&ms) {
        return Err("the clip notice did not last about 1.5 s".into());
    }

    // A15: with notices over games off, an ordinary notice stays hidden and a
    // critical one (Laurel is not recording the game) shows. A10: on a PC whose
    // overlay Windows cannot keep out of capture, only critical notices show.
    let wait_hidden = || {
        let start = Instant::now();
        while win::is_visible(hwnd) && start.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    let shows = |critical: bool, what: &str| {
        if critical {
            notifier.notify_critical("Laurel self-test", what);
        } else {
            notifier.notify(Kind::Info, "Laurel self-test", what);
        }
        std::thread::sleep(Duration::from_millis(400));
        let visible = win::is_visible(hwnd);
        wait_hidden();
        visible
    };
    let settings = notifier.settings();
    let excluded = notifier.excluded();
    let _ = notifier.set_settings(Settings { overlay: false, ..settings.clone() });
    let off = (shows(false, "An ordinary notice, notices off"), shows(true, "A critical notice, notices off"));
    let _ = notifier.set_settings(settings);
    notifier.set_excluded(false);
    let unexcluded = (shows(false, "An ordinary notice, overlay in captures"), shows(true, "A critical notice, overlay in captures"));
    notifier.set_excluded(excluded);
    log!("[selftest] notices off: ordinary shown={}, critical shown={}; overlay in captures: ordinary shown={}, critical shown={}", off.0, off.1, unexcluded.0, unexcluded.1);
    if off != (false, true) || unexcluded != (false, true) {
        return Err("critical notices did not show alone (see the line above)".into());
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let minimized = args.iter().any(|a| a == "--minimized");
    let selftest_mode = args.iter().any(|a| a == "--selftest");
    // After "restart as administrator": let the previous instance close first.
    if let Some(pid) = args.iter().position(|a| a == "--wait-pid").and_then(|i| args.get(i + 1)).and_then(|p| p.parse().ok()) {
        win::wait_for_exit(pid, 15_000);
    }
    // One Laurel at a time: a second start (the Start menu while Laurel waits in the
    // tray) shows the running one's window instead of recording the game twice.
    // --instance-probe (self-test) only reports it: exit code 3 when another runs.
    let first = win::single_instance();
    if args.iter().any(|a| a == "--instance-probe") {
        std::process::exit(if first { 0 } else { 3 });
    }
    if !first {
        return;
    }

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(updates::Pending::default())
        .manage(PlayerStretch::default())
        .manage(ClipRequests::default())
        // Tauri's own Raw Input registration would replace the hotkeys' one (one
        // registration per device type and process); the app needs no device events.
        .device_event_filter(tauri::DeviceEventFilter::Always)
        // The main window's first script (index.html): the interface language and its
        // strings (i18n.rs), read on every load, so a reload shows a new language.
        // Windows serves the scheme as http://laurel.localhost/.
        .register_uri_scheme_protocol("laurel", |_ctx, request| {
            let (status, body) = if request.uri().path() == "/i18n.js" { (200, i18n::script()) } else { (404, String::new()) };
            tauri::http::Response::builder()
                .status(status)
                .header("Content-Type", "text/javascript; charset=utf-8")
                .header("Cache-Control", "no-store")
                .body(body.into_bytes())
                .unwrap_or_default()
        })
        .invoke_handler(tauri::generate_handler![
            autoclip_status,
            engine_request,
            engine_state,
            engine_restart,
            microphone_state,
            open_microphone_privacy,
            overlay_status,
            get_settings,
            set_settings,
            preview_notice,
            library_list,
            library_games,
            library_tag_counts,
            library_rescan,
            library_trim,
            library_replace_with_trim,
            library_trim_info,
            library_leave,
            library_still,
            library_marker,
            library_keep,
            library_tag,
            library_tag_click,
            library_tag_create,
            library_tag_delete,
            library_tag_rename,
            library_tag_states,
            library_tags,
            library_delete,
            library_restore,
            library_purge,
            set_autostart,
            pick_folder,
            pick_exe,
            restart_as_admin,
            hotkeys_get,
            hotkey_capture,
            hotkey_cancel,
            hotkeys_reset,
            hotkey_clear,
            set_recording,
            change_folder,
            game_state,
            games_overview,
            games_running,
            games_add,
            games_rename,
            games_remove,
            games_set_ignored,
            share_action,
            licenses,
            open_source_page,
            open_privacy_page,
            open_logs,
            logs_export,
            update_info,
            update_check,
            update_install,
            open_version_page,
            start_view,
            save_clip_now,
            screenshot_now,
            player_stats
        ])
        .setup(move |app| {
            let work_dir = match std::env::var_os("LAUREL_WORK_DIR") {
                Some(dir) => PathBuf::from(dir),
                None => app.path().app_local_data_dir()?,
            };
            log::init(&work_dir.join("logs"))?;
            log!("Laurel {} starting; work dir {}; administrator: {}", app.package_info().version, work_dir.display(), win::self_elevated());
            listen_for_show(app.handle());
            if let Err(e) = win::watch_session(on_session) {
                log!("session end not watched: {e}");
            }
            // The self-test changes settings and puts them back at its end. A copy made
            // at its start puts them back after a self-test that was stopped: one once
            // left its test game and its notice settings among the user's settings.
            let settings_path = work_dir.join("settings.json");
            let backup = work_dir.join("settings.selftest-backup.json");
            if backup.exists() {
                match std::fs::rename(&backup, &settings_path) {
                    Ok(()) => log!("settings: restored the copy made before a self-test that did not finish"),
                    Err(e) => log!("settings: could not restore the copy made before a self-test: {e}"),
                }
            }
            if selftest_mode && settings_path.exists() {
                match std::fs::copy(&settings_path, &backup) {
                    Ok(_) => {
                        app.manage(SettingsBackup(backup.clone()));
                    }
                    Err(e) => log!("settings: no copy before the self-test: {e}"),
                }
            }
            let store = Arc::new(Store::open(&settings_path));
            app.manage(store.clone());
            i18n::set(&store.get().language);
            log!("language: {} ({})", store.get().language, i18n::current());
            // Game detection, unless a fixed target is asked for. The self-test records
            // no capture at all (a fullscreen game capture would hook whatever game the
            // player has open) and turns detection on for its own check.
            let mode = match std::env::var("LAUREL_CAPTURE") {
                Ok(target) => Mode::Fixed(target),
                Err(_) if selftest_mode => Mode::Fixed("none".into()),
                Err(_) => Mode::Detect,
            };
            log!("capture mode: {mode:?}");
            let selftest_folder = selftest_mode.then(selftest_capture_dir);
            let storage = Arc::new(Storage::new(store.clone(), selftest_folder));
            let detector = Detector::new(app.handle().clone(), store.clone(), storage.clone(), mode);
            app.manage(detector.clone());
            app.manage(EngineEvents::start(app.handle().clone()));
            if let Err(e) = storage::check_writable(&storage.folder()) {
                log!("capture folder not writable: {e}");
            }
            log!("capture folder: {}", storage.folder().display());
            app.manage(storage.clone());
            app.manage(Notifier::new(app.handle().clone(), store.clone()));
            watch_engine_state(app.handle());
            let ffmpeg = media::find_ffmpeg(&engine_exe());
            log!("ffmpeg: {}", ffmpeg.as_ref().map_or("not found".into(), |p| p.display().to_string()));
            // The self-test keeps its own library index: scanning its temporary folder
            // would otherwise drop the player's items, with their games and Keep marks.
            let library_dir = if selftest_mode { selftest_library_dir() } else { work_dir.clone() };
            std::fs::create_dir_all(&library_dir)?;
            let library = Arc::new(library::open(&library_dir, storage.dirs(), ffmpeg)?);
            for dir in library.served_dirs() {
                let _ = std::fs::create_dir_all(&dir);
                app.asset_protocol_scope().allow_directory(&dir, true)?;
            }
            match library.ensure_trash() {
                Ok(trash) => app.asset_protocol_scope().allow_directory(&trash, true)?,
                Err(e) => log!("recently deleted unavailable: {e}"),
            }
            app.manage(library.clone());
            app.manage(SessionRecovery::start(app.handle().clone()));
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                match library.scan() {
                    Ok((added, removed)) => log!("library scan: {added} added, {removed} removed"),
                    Err(e) => log!("library scan failed: {e}"),
                }
                storage::tell_library_changed(&handle);
                watch_deleted(handle);
            });
            // Recording starts before the windows: building them waits for WebView2,
            // which took up to 25 s on a slower PC (stability tests, finding A9).
            // Without the overlay window yet, a notice only plays its sound.
            let achievements = steam::Achievements::new(app.handle().clone(), store.clone(), &work_dir);
            app.manage(achievements.clone());
            let cfg = engine_config(work_dir, storage, detector.clone(), store.clone());
            app.manage(Engine::start(app.handle().clone(), cfg));
            detector.start();
            achievements.start();
            watch_disk(app.handle().clone());
            let handle = app.handle().clone();
            match Hotkeys::start(bindings(&store.get()), move |event| on_hotkey(&handle, event)) {
                Ok(hotkeys) => {
                    app.manage(hotkeys);
                }
                Err(e) => log!("hotkeys unavailable: {e}"),
            }
            let handle = app.handle().clone();
            app.once("overlay-ready", move |_| announce_replaced_hotkeys(&handle));
            // The windows are created here, after every state they call into exists
            // (windows created from the config would load before setup runs).
            // The main one is born without the focus: in the tray, its page would take
            // itself for seen (card-motion.js). show_main gives it.
            let building = Instant::now();
            for label in ["overlay", "main"] {
                if let Some(config) = app.config().app.windows.iter().find(|w| w.label == label) {
                    tauri::WebviewWindowBuilder::from_config(app.handle(), config)?.build()?;
                }
            }
            log!("windows built in {} ms", building.elapsed().as_millis());
            // For the player diagnostics (A30): the WebView2 that plays the clips and the
            // monitors, with their refresh rates.
            let displays: Vec<String> = win::displays().iter().map(ToString::to_string).collect();
            log!("webview2 {}; displays: {}", tauri::webview_version().unwrap_or_else(|e| format!("unknown ({e})")), displays.join(", "));
            if let Err(e) = app.state::<Notifier>().init_window() {
                log!("overlay unavailable: {e}");
            }
            setup_tray(app.handle())?;
            watch_tray(app.handle().clone());
            if !minimized && !selftest_mode {
                show_main(app.handle());
            }
            if selftest_mode {
                let handle = app.handle().clone();
                std::thread::spawn(move || selftest(handle));
            } else {
                // The self-test makes no network request, and leaves the updater's
                // folders alone.
                updates::after_start(app.handle());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing the main window keeps Laurel in the tray (spec app.startup).
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building the Laurel app");

    app.run(|app, event| {
        if let RunEvent::Exit = event {
            stop_engine(app);
        }
    });
}
