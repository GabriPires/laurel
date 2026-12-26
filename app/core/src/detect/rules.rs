//! The rules of game detection, with no input or output of their own (sans-IO):
//! which game is the current one, when it counts as closed, when another game takes
//! the capture, the target the engine should have, when the hook is checked, when
//! the game's window is recorded instead, the hook retries, the game that runs as
//! administrator, and the sessions of the games (spec record.full-session). What
//! Windows and the engine show comes in as observations, with the instant; what
//! should happen next goes out as [`Command`]s, which the orchestration
//! ([`super::Detector`]) carries out, giving the engine's answers back here.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::games::{Capture, GameId};

/// How often the app scans the windows.
pub const SCAN_EVERY: Duration = Duration::from_secs(2);
/// Smaller windows are launchers, splash screens or dialogs, not the game itself.
const MIN_WIDTH: i32 = 640;
const MIN_HEIGHT: i32 = 360;
/// Scans without the game's window before it counts as closed (a game recreates
/// its window when it changes display mode). A minimized window still counts: a
/// game in exclusive fullscreen minimizes on Alt+Tab.
const MISSING_SCANS: u32 = 3;
/// Scans another game must stay in focus before the capture moves to it.
const FOCUS_SCANS: u32 = 2;
/// The same when the current game's capture is hooked (A27 of the stability tests):
/// 30 s, so that a quick switch to another program the player added, such as a
/// music player, does not take the capture from the game being played, while a
/// game started and played next to an idle one still gets it.
const HOOKED_FOCUS_SCANS: u32 = 15;
/// A game not hooked this long after the engine started capturing it is checked
/// for elevation.
const HOOK_GRACE: Duration = Duration::from_secs(8);
/// A game that is not elevated and still not hooked this long after the engine
/// started capturing it is recorded through its window instead.
const FALLBACK_GRACE: Duration = Duration::from_secs(15);
/// While a game is recorded by its window, its hook is tried again over the window
/// capture: the first try starts RETRY_FIRST after the fallback, each lasts
/// RETRY_FOR, and the wait doubles after each, up to RETRY_MAX. A waiting game
/// capture logs a few lines every 2 s, so the tries stay short and sparse.
const RETRY_FIRST: Duration = Duration::from_secs(30);
const RETRY_FOR: Duration = Duration::from_secs(10);
const RETRY_MAX: Duration = Duration::from_secs(300);

/// A replay buffer told to stop ends a moment later, once OBS has the frames up to
/// then, and meanwhile the engine's status says it records. After a stop that
/// expired, an engine that says it still records is believed only this long after it
/// first said so (issue #29); taken for a running one, the buffer would end with no
/// request to start it again.
const STOP_GRACE: Duration = Duration::from_secs(5);

/// Scans in focus another game needs before it takes the capture from the current
/// one, which is or is not hooked.
fn focus_scans_needed(current_hooked: bool) -> u32 {
    if current_hooked { HOOKED_FOCUS_SCANS } else { FOCUS_SCANS }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Mode {
    Detect,
    Fixed(String),
}

/// The screen recording option (spec capture.screen).
#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    /// monitor_capture device id; empty for the primary monitor.
    pub monitor: String,
    /// Games take over the capture while they are open.
    pub switch_to_games: bool,
}

impl Screen {
    fn target(&self) -> String {
        format!("monitor-id:{}", self.monitor)
    }
}

/// What the settings ask to be recorded.
#[derive(Clone, Debug, PartialEq)]
pub struct Choices {
    /// Recording turned on by the user (spec record.toggle).
    pub enabled: bool,
    pub screen: Option<Screen>,
    /// Whole sessions of the games are recorded (spec record.full-session), instead
    /// of their last seconds.
    pub sessions: bool,
}

/// A top-level window a player could be looking at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppWindow {
    pub hwnd: isize,
    pub pid: u32,
    pub title: String,
    pub class: String,
    pub width: i32,
    pub height: i32,
}

/// Whether a window can be a game's, before its program is classified: Laurel's
/// own windows never are, and windows smaller than 640x360 are launchers, splash
/// screens or dialogs, not the game itself.
pub fn may_be_game(window: &AppWindow, own_pid: u32) -> bool {
    window.pid != own_pid && window.width >= MIN_WIDTH && window.height >= MIN_HEIGHT
}

/// The games' windows, given in Z order, one per game: the window in focus, else
/// the first in Z order.
pub fn one_per_game(windows: Vec<Active>, foreground: isize) -> Vec<Active> {
    let mut found: Vec<Active> = Vec::new();
    for window in windows {
        match found.iter_mut().find(|a| a.id.key == window.id.key) {
            Some(existing) if window.hwnd == foreground => *existing = window,
            Some(_) => {}
            None => found.push(window),
        }
    }
    found
}

/// A game's window: a game the scan found, or the game being recorded.
#[derive(Clone, Debug, PartialEq)]
pub struct Active {
    pub id: GameId,
    pub path: String,
    pub pid: u32,
    pub hwnd: isize,
    pub title: String,
    pub class: String,
    /// By its hook (with the window fallback) or, for a window-only game, by its
    /// window.
    pub capture: Capture,
}

impl Active {
    pub fn exe(&self) -> &str {
        self.path.rsplit('\\').next().unwrap_or(&self.path)
    }

    /// The libobs window spec `title:class:exe`, escaped as libobs does; the engine
    /// matches the executable when the title changes.
    fn spec(&self) -> String {
        let enc = |s: &str| s.replace('#', "#22").replace(':', "#3A");
        format!("{}:{}:{}", enc(&self.title), enc(&self.class), enc(self.exe()))
    }

    pub fn to_json(&self) -> Value {
        json!({ "key": self.id.key, "name": self.id.name, "source": self.id.source, "exe": self.exe(), "path": self.path, "pid": self.pid })
    }
}

/// What the detector knows of the app it runs in.
#[derive(Clone, Copy, Debug)]
pub struct Config {
    /// Whether Laurel runs as administrator.
    pub elevated: bool,
    /// Laurel's own process, whose windows are never games.
    pub own_pid: u32,
    /// LAUREL_TEST_FALLBACK=1 (tests): a game is recorded by its window from the
    /// start, as if its hook had not started, so the tries of its hook can be seen.
    pub test_fallback: bool,
}

/// What one scan of the windows saw.
#[derive(Clone, Debug)]
pub struct Scan {
    /// The games' windows, one per game (the focused window, else the first in Z
    /// order), in Z order.
    pub games: Vec<Active>,
    /// The window in focus.
    pub foreground: isize,
    /// Whether the current game's window still exists, minimized, hidden or
    /// cloaked included (not asked without a current game).
    pub current_window: bool,
}

/// What should happen next, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// A line of app.log.
    Log(String),
    /// Tell the interface: what it shows changed.
    GameState,
    /// Bring the engine to the wanted target ([`Detection::apply`]).
    Apply,
    /// Tell the player the game is recorded, with the length of the replay buffer.
    AnnounceGame { game: String },
    /// Tell the player the game's session is recorded, unless it could not start.
    AnnounceSession { game: String },
    /// The game's session could not start, or ended by an error.
    AnnounceSessionFailed { game: String },
    /// The engine died during the game's session: tell the player that another one is
    /// recorded, unless it could not start.
    AnnounceSessionInterrupted { game: String },
    /// Tell the player the screen is recorded, with the length of the replay buffer.
    AnnounceScreen,
    /// The game's hook did not start, so its window is recorded.
    AnnounceByWindow { game: String },
    /// The game runs as administrator and Laurel does not.
    AnnounceNeedsAdmin { game: String },
    /// Ask the engine whether the game, whose window moved to another of its
    /// processes, is hooked, and give the answer to [`Detection::answer_moved`].
    CheckHookAfterMove(Active),
    /// End the hook retry running over the window capture.
    EndHookRetry,
}

/// The hook check that is due ([`Detection::hook_check`]).
#[derive(Clone, Debug, PartialEq)]
pub struct HookCheck {
    pub game: Active,
    /// How long the engine has been capturing the game.
    pub capturing: Duration,
}

/// The tries of the hook of a game recorded by its window.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Retry {
    /// When the next try starts.
    next: Instant,
    /// When the current try ends, during a try.
    until: Option<Instant>,
    /// Tries already made.
    tries: u32,
}

impl Retry {
    fn after_fallback(now: Instant) -> Retry {
        Retry { next: now + RETRY_FIRST, until: None, tries: 0 }
    }
}

/// The step of the hook retries that is due ([`Detection::hook_retry`]), with the
/// tries already made.
#[derive(Clone, Debug, PartialEq)]
pub enum RetryStep {
    /// A try starts: the engine is asked for a game capture over the window
    /// capture, and then told [`Detection::hook_retry_started`].
    Start { game: Active, tries: u32 },
    /// A try runs until `until`: the engine is asked whether it has the hook, and
    /// its answer goes to [`Detection::answer_hook_retry`].
    Check { game: Active, tries: u32, until: Instant },
}

/// What the engine has: its capture target and whether it records.
#[derive(Clone, Debug, PartialEq)]
struct Applied {
    target: String,
    recording: bool,
    /// The game whose window the target names, if it names one.
    game: Option<TargetGame>,
}

/// The game, and its process, whose window a capture target names.
#[derive(Clone, Debug, PartialEq)]
struct TargetGame {
    key: String,
    pid: u32,
}

/// A game whose session failed since it was opened.
#[derive(Clone, Debug, PartialEq)]
struct FailedSession {
    key: String,
    pid: u32,
    /// Only its clips are recorded until it closes. Otherwise its engine died during the
    /// session, for the first time, and it has another one.
    clips_only: bool,
}

/// A session the engine was asked to record and whose end it has not told.
#[derive(Clone, Debug, PartialEq)]
struct Session {
    path: String,
    game: GameId,
    /// Whether it is being recorded, and not told to stop.
    recording: bool,
}

/// How a session ended, with its file complete.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionEnd<'a> {
    /// As the engine was told to.
    Complete,
    /// By an error, or without the end of its video for one.
    Failed(&'a str),
    /// At a gap in the video of 10 s or more, as when the PC sleeps (A41).
    Gap,
}

impl SessionEnd<'_> {
    /// How the engine says that a session ended, in its "session" notification.
    pub fn told(session: &Value) -> SessionEnd<'_> {
        match session["error"].as_str() {
            Some(why) => SessionEnd::Failed(why),
            None if session["reason"] == "gap" => SessionEnd::Gap,
            None => SessionEnd::Complete,
        }
    }
}

/// What [`Detection::apply`] asks of the engine: the target and recording state
/// wanted, those the engine has, and the sessions to end and to start.
#[derive(Clone, Debug, PartialEq)]
pub struct Apply {
    pub target: String,
    pub recording: bool,
    pub have_target: String,
    pub have_recording: bool,
    /// The game whose window the target names, if it names one.
    game: Option<TargetGame>,
    stop_session: bool,
    /// The game whose session starts, in a new file.
    pub start_session: Option<GameId>,
}

impl Apply {
    pub fn changes_target(&self) -> bool {
        self.target != self.have_target
    }

    pub fn changes_recording(&self) -> bool {
        self.recording != self.have_recording
    }

    /// The requests to send, in order: a session ends before the capture moves, so
    /// that its file has nothing of what comes next, and one starts before the replay
    /// buffer stops, which goes on if the session is refused.
    pub fn changes(&self) -> Vec<Change> {
        let needed = [
            (Change::StopSession, self.stop_session),
            (Change::Target, self.changes_target()),
            (Change::StartSession, self.start_session.is_some()),
            (Change::Recording, self.changes_recording()),
        ];
        needed.into_iter().filter(|(_, needed)| *needed).map(|(change, _)| change).collect()
    }
}

/// What the engine says it has.
#[derive(Clone, Debug, PartialEq)]
pub struct EngineStatus {
    pub target: String,
    /// Whether the replay buffer runs.
    pub recording: bool,
    /// The file of the session being recorded, and not told to stop.
    pub session: Option<String>,
}

/// A request of an [`Apply`]: the end of a session, the capture target, the start of
/// a session, or the replay buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    StopSession,
    Target,
    StartSession,
    Recording,
}

/// A request the engine did not answer in its time (issue #29).
struct Unanswered {
    apply: Apply,
    change: Change,
    /// When the engine first said it still records, after a stop that expired.
    still_records: Option<Instant>,
}

/// The detection's state and its rules.
pub struct Detection {
    config: Config,
    mode: Mode,
    /// Recording turned on by the user (spec record.toggle).
    enabled: bool,
    current: Option<Active>,
    missing: u32,
    focus: Option<(String, u32)>,
    disk_paused: bool,
    /// What the engine was last known to have; None is what it started with.
    applied: Option<Applied>,
    /// The request that expired: the engine carries it out later, so what it has is
    /// not known until it tells its status, and nothing that counts on `applied`
    /// acts until then.
    unanswered: Option<Unanswered>,
    /// Whether the player was told of the screen recording the engine has, which is
    /// told once, when it starts.
    screen_told: bool,
    /// Another process of the current game whose window took over, and the scans
    /// it has been the current one (see scan).
    moved: Option<(u32, u32)>,
    /// A process the capture did not follow because the game was already hooked.
    kept: Option<u32>,
    /// When the engine started capturing the applied target (see hook_check); None
    /// once it took a target until it also took the recording state.
    capture_started: Option<Instant>,
    /// The game whose hook was already checked (see hook_check).
    hook_checked: Option<String>,
    /// The game that runs as administrator while Laurel does not.
    needs_admin: Option<String>,
    /// The process of a game confirmed to run as administrator while Laurel does
    /// not (A29 of the stability tests): its capture waits, instead of OBS trying
    /// to open the process every 2 s, until Laurel runs as administrator, the game
    /// closes or its window moves to another process.
    parked: Option<u32>,
    /// The game recorded through its window because its hook did not start (a
    /// window-only game never is: see Active::capture).
    fallback: Option<String>,
    /// The tries of the fallback game's hook.
    retry: Option<Retry>,
    screen: Option<Screen>,
    /// Whole sessions of the games are recorded, instead of their last seconds.
    sessions: bool,
    /// The sessions whose end the engine has not told: the one being recorded, and
    /// those told to stop that still complete their file.
    unended: Vec<Session>,
    /// The games whose session could not start or ended by an error, until each closes.
    session_failed: Vec<FailedSession>,
    /// Whether a scan has looked for games since detection was turned on.
    scanned: bool,
}

impl Detection {
    /// In `mode`, with the settings' choices and an engine started with
    /// [`Detection::engine_args`].
    pub fn new(mode: Mode, choices: Choices, config: Config) -> Detection {
        let Choices { enabled, screen, sessions } = choices;
        let mut detection = Detection { config, mode, enabled, current: None, missing: 0, focus: None, disk_paused: false, applied: None, unanswered: None, screen_told: false, moved: None, kept: None, capture_started: None, hook_checked: None, needs_admin: None, parked: None, fallback: None, retry: None, screen, sessions, unended: Vec::new(), session_failed: Vec::new(), scanned: false };
        detection.engine_started();
        detection
    }

    pub fn mode(&self) -> &Mode {
        &self.mode
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn current(&self) -> Option<&Active> {
        self.current.as_ref()
    }

    /// The engine's start options: no capture and a paused replay buffer while
    /// detecting, until a game shows up.
    pub fn engine_args(&self) -> Vec<String> {
        match self.initial() {
            (target, true) => vec!["--capture".into(), target],
            (target, false) => vec!["--capture".into(), target, "--paused".into()],
        }
    }

    /// What the engine starts with (see engine_args).
    fn initial(&self) -> (String, bool) {
        match &self.mode {
            Mode::Fixed(target) if self.enabled => (target.clone(), true),
            _ => ("none".into(), false),
        }
    }

    /// The capture target the engine should have, and whether its replay buffer
    /// should run, which it does not during a game's session.
    pub fn wanted(&self) -> (String, bool) {
        if !self.enabled {
            return ("none".into(), false);
        }
        let paused = self.disk_paused;
        match &self.mode {
            Mode::Fixed(target) => (target.clone(), !paused),
            Mode::Detect => match (self.captured_game(), &self.screen) {
                (Some(game), _) => {
                    let by_window = game.capture == Capture::Window || self.fallback.as_deref() == Some(game.id.key.as_str());
                    (format!("{}:{}", if by_window { "window" } else { "game" }, game.spec()), !paused && self.session_game().is_none())
                }
                (None, Some(screen)) => (screen.target(), !paused),
                (None, None) => ("none".into(), false),
            },
        }
    }

    /// The current game, when it is what the engine should capture. A29: nothing can
    /// be recorded of a parked game; the screen is, when the player records it without
    /// a game.
    fn captured_game(&self) -> Option<&Active> {
        let games = self.enabled && self.mode == Mode::Detect && self.screen.as_ref().is_none_or(|screen| screen.switch_to_games);
        self.current.as_ref().filter(|game| games && self.parked != Some(game.pid))
    }

    /// The game whose session should be recorded (spec record.full-session), if any:
    /// never the screen's, nor that of a game not hooked that may run as administrator,
    /// whose image cannot be recorded.
    fn session_game(&self) -> Option<&Active> {
        self.captured_game().filter(|game| {
            let clips_only = self.session_failed.iter().any(|failed| failed.key == game.id.key && failed.clips_only) || self.needs_admin.as_ref() == Some(&game.id.key);
            self.sessions && !self.disk_paused && !clips_only
        })
    }

    /// Whether the replay buffer should be running.
    pub fn recording(&self) -> bool {
        self.wanted().1
    }

    /// Whether a game's session should be being recorded.
    pub fn records_session(&self) -> bool {
        self.session_game().is_some()
    }

    /// Whether the current game's hook was checked (see hook_check).
    pub fn hook_checked(&self) -> bool {
        self.current.as_ref().is_some_and(|g| self.hook_checked.as_deref() == Some(g.id.key.as_str()))
    }

    /// The name of the current game when it runs as administrator and Laurel does
    /// not, so that it is not recorded.
    pub fn needs_admin_game(&self) -> Option<String> {
        self.current.as_ref().filter(|g| self.needs_admin.as_deref() == Some(g.id.key.as_str())).map(|g| g.id.name.clone())
    }

    /// What the interface shows.
    pub fn snapshot(&self) -> Value {
        let (target, replay) = self.wanted();
        json!({
            "mode": if self.mode == Mode::Detect { "detect" } else { "fixed" },
            "enabled": self.enabled,
            "game": self.current.as_ref().map(Active::to_json),
            "recording": replay || self.records_session(),
            "session": self.records_session(),
            "needsAdmin": self.needs_admin.is_some(),
            "capture": capture_kind(&target),
            "screen": self.screen.is_some(),
            "elevated": self.config.elevated,
        })
    }

    pub fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
        self.current = None;
        self.missing = 0;
        self.scanned = false;
    }

    /// Turns recording on or off (spec record.toggle). Off releases the capture and
    /// the replay buffer; on starts them again for the current game, if any.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        // The hook is checked again once the capture starts again.
        self.hook_checked = None;
        self.needs_admin = None;
        self.parked = None;
        self.fallback = None;
        self.retry = None;
    }

    /// The screen recording option; whether it changed.
    pub fn set_screen(&mut self, screen: Option<Screen>) -> bool {
        let changed = self.screen != screen;
        self.screen = screen;
        changed
    }

    /// Whole sessions of the games, or their last seconds (spec record.full-session);
    /// whether it changed. A game whose session failed gets another when the player
    /// asks for them again.
    pub fn set_sessions(&mut self, sessions: bool) -> bool {
        let changed = self.sessions != sessions;
        self.sessions = sessions;
        if changed {
            self.session_failed.clear();
        }
        changed
    }

    /// The capture drive is almost full, or no longer (spec storage.limits).
    pub fn set_disk_paused(&mut self, paused: bool) {
        self.disk_paused = paused;
    }

    /// The engine has what `engine_args` gave it.
    fn engine_started(&mut self) {
        self.applied = None;
        self.unanswered = None;
        self.screen_told = capture_kind(&self.initial().0) == "screen";
    }

    /// The engine (re)started with the options of `engine_args`. An engine that ended
    /// in order told the end of its session: one whose end was not told ended with it,
    /// and the game has another session. When that one ends with its engine too, the
    /// sessions may be what brings the engine down: the game has its clips instead.
    pub fn engine_ready(&mut self, now: Instant) -> Vec<Command> {
        let interrupted = std::mem::take(&mut self.unended).into_iter().find(|session| session.recording);
        let commands = interrupted.map_or_else(|| vec![Command::Apply], |session| self.engine_died_in_session(&session.game));
        self.engine_started();
        // A26: the new engine hooks the game anew, so its hook is checked again
        // (a game hooked before a restart could stay without image); the
        // administrator notice is not shown a second time (see answer_hook_check).
        self.hook_checked = None;
        // A new engine has no hook retry running: the next one starts now.
        if let Some(retry) = self.retry.as_mut() {
            *retry = Retry { next: now, until: None, ..*retry };
        }
        commands
    }

    /// The engine failed too many times and is not started again by itself: the sessions
    /// whose end it did not tell ended with it.
    pub fn engine_failed(&mut self) {
        self.unended.clear();
    }

    /// The engine died during the session of `game`.
    fn engine_died_in_session(&mut self, game: &GameId) -> Vec<Command> {
        let line = ended_by_error(game, "the engine ended");
        if self.session_failed.iter().any(|failed| failed.key == game.key) {
            return self.clips_until_closed(game, line);
        }
        if !self.session_fails(game, false) || !self.records_session() {
            return vec![Command::Log(line), Command::Apply];
        }
        vec![Command::Log(format!("{line}; another one starts")), Command::Apply, Command::AnnounceSessionInterrupted { game: game.name.clone() }]
    }

    /// The session of `game` ended by an error.
    fn session_lost(&mut self, game: &GameId, why: &str) -> Vec<Command> {
        self.clips_until_closed(game, ended_by_error(game, why))
    }

    /// Remembers, until the game closes, that its session failed; whether it is still the
    /// current one.
    fn session_fails(&mut self, game: &GameId, clips_only: bool) -> bool {
        let Some(current) = self.current.as_ref().filter(|current| current.id.key == game.key) else { return false };
        self.session_failed.retain(|failed| failed.key != game.key);
        self.session_failed.push(FailedSession { key: game.key.clone(), pid: current.pid, clips_only });
        true
    }

    /// The game's session failed: the player is told, and its clips are recorded until
    /// it closes. When they are not (another game is the current one, or recording was
    /// turned off, meanwhile), it only leaves its line.
    fn clips_until_closed(&mut self, game: &GameId, line: String) -> Vec<Command> {
        if !self.session_fails(game, true) || !self.recording() {
            return vec![Command::Log(line), Command::Apply];
        }
        let line = format!("{line}; its clips are recorded until it closes");
        vec![Command::Log(line), Command::Apply, Command::GameState, Command::AnnounceSessionFailed { game: game.name.clone() }]
    }

    /// Starts the next try of the fallback game's hook now (self-test).
    pub fn retry_now(&mut self, now: Instant) {
        if let Some(retry) = self.retry.as_mut() {
            retry.next = now;
        }
    }

    /// One scan of the windows: which game is the current one, and what follows.
    pub fn scan(&mut self, scan: Scan, now: Instant) -> Vec<Command> {
        if self.mode != Mode::Detect {
            return Vec::new();
        }
        self.scanned = true;
        let Scan { games: found, foreground, current_window } = scan;
        let mut renamed = false;
        let mut ended = None;
        let mut held = None;
        if let Some(current) = self.current.clone() {
            match found.iter().find(|a| a.id.key == current.id.key) {
                Some(same) => {
                    self.missing = 0;
                    // The player renamed the game (A27): the app shows the new name.
                    renamed = same.id.name != current.id.name;
                    for session in self.unended.iter_mut().filter(|session| session.game.key == same.id.key) {
                        session.game.name = same.id.name.clone();
                    }
                    self.current = Some(same.clone());
                }
                // Minimized (or hidden) is not closed: the window is still there,
                // and so are the capture and the replay buffer.
                None if current_window => self.missing = 0,
                None => {
                    self.missing += 1;
                    if self.missing >= MISSING_SCANS {
                        ended = self.current.take();
                        self.missing = 0;
                        self.session_failed.retain(|failed| failed.key != current.id.key);
                    }
                }
            }
        }
        // Another game in focus takes over after a few scans, or after more of
        // them when the current game's capture is hooked (A27).
        let focused = found.iter().find(|a| a.hwnd == foreground && self.current.as_ref().is_some_and(|c| c.id.key != a.id.key)).cloned();
        let hook_confirmed = self.current.as_ref().is_some_and(|c| self.hook_checked.as_deref() == Some(c.id.key.as_str())) && self.fallback.is_none() && self.needs_admin.is_none();
        let mut started = None;
        match focused {
            Some(other) => {
                let scans = match &self.focus {
                    Some((key, n)) if *key == other.id.key => n + 1,
                    _ => 1,
                };
                self.focus = Some((other.id.key.clone(), scans));
                if scans >= focus_scans_needed(hook_confirmed) {
                    ended = self.current.replace(other.clone());
                    started = Some(other);
                    self.focus = None;
                } else if hook_confirmed && scans == FOCUS_SCANS {
                    held = self.current.as_ref().map(|c| (other.id.name.clone(), c.id.name.clone()));
                }
            }
            None => self.focus = None,
        }
        if self.current.is_none() {
            let next = found.iter().find(|a| a.hwnd == foreground).or(found.first()).cloned();
            if let Some(next) = next {
                self.current = Some(next.clone());
                started = Some(next);
            }
        }
        // A29: a parked game whose window is now another process's (a launcher
        // running as administrator, then the game itself) is checked again.
        let mut unparked = None;
        let moved_on = self.current.clone().filter(|c| self.parked.is_some_and(|pid| pid != c.pid));
        if let Some(c) = moved_on.filter(|_| started.is_none() && ended.is_none()) {
            self.parked = None;
            self.hook_checked = None;
            unparked = Some(c);
        }
        // A23: the game's window moved to another of its processes, as Fortnite's
        // from its anti-cheat bootstrapper's splash screen to the game itself,
        // and the target the engine has names the old one. A blip of focus does
        // not count: the new window must stay the game's for FOCUS_SCANS scans.
        let mut moved = None;
        let follow = match (&self.current, self.capturing()) {
            (Some(c), Some((target, pid))) if started.is_none() && ended.is_none() && pid != c.pid && self.kept != Some(c.pid) && self.wanted().0 != target => Some(c.clone()),
            _ => None,
        };
        match follow {
            Some(game) => {
                let scans = match self.moved {
                    Some((pid, n)) if pid == game.pid => n + 1,
                    _ => 1,
                };
                self.moved = Some((game.pid, scans));
                if scans >= FOCUS_SCANS {
                    self.moved = None;
                    moved = Some(game);
                }
            }
            None => self.moved = None,
        }
        // A game's session failed for as long as the game is open: one that closed
        // while another game was the current one is back in another process.
        if let Some(game) = &self.current {
            if started.is_some() {
                self.session_failed.retain(|failed| failed.key != game.id.key || failed.pid == game.pid);
            }
            for failed in self.session_failed.iter_mut().filter(|failed| failed.key == game.id.key) {
                failed.pid = game.pid;
            }
        }
        if ended.is_some() || started.is_some() {
            self.hook_checked = None;
            self.needs_admin = None;
            self.parked = None;
            self.fallback = None;
            self.retry = None;
            self.moved = None;
            self.kept = None;
        }
        if let Some(game) = started.as_ref().filter(|g| self.config.test_fallback && g.capture == Capture::Hook) {
            self.hook_checked = Some(game.id.key.clone());
            self.fallback = Some(game.id.key.clone());
            self.retry = Some(Retry::after_fallback(now));
        }

        let mut commands = Vec::new();
        if let Some((other, current)) = held {
            commands.push(Command::Log(format!("{other} in focus: {current} keeps the capture while it is hooked, unless {other} stays in focus for {} s", u64::from(HOOKED_FOCUS_SCANS) * SCAN_EVERY.as_secs())));
        }
        if let Some(game) = &ended {
            commands.push(Command::Log(format!("game closed or left: {} ({})", game.id.name, game.path)));
        }
        if let Some(game) = &started {
            commands.push(Command::Log(format!("game found: {} [{}] {} pid {} window {:?}", game.id.name, game.id.key, game.path, game.pid, game.title)));
            if game.capture == Capture::Window {
                commands.push(Command::Log(format!("capture: {} is a window-only game: recorded by its window, with no game hook", game.id.name)));
            }
        }
        if renamed && started.is_none() && ended.is_none() {
            commands.push(Command::GameState);
        }
        if started.is_some() || ended.is_some() {
            commands.extend([Command::Apply, Command::GameState]);
            match started {
                Some(game) if self.records_session() => commands.push(Command::AnnounceSession { game: game.id.name }),
                Some(game) if self.recording() => commands.push(Command::AnnounceGame { game: game.id.name }),
                _ => {}
            }
        }
        if let Some(game) = moved {
            commands.push(Command::CheckHookAfterMove(game));
        }
        if let Some(game) = unparked {
            commands.push(Command::Log(format!("capture: {} moved to {} (pid {}); its capture starts again", game.id.name, game.exe(), game.pid)));
            commands.extend([Command::Apply, Command::GameState]);
        }
        // Every scan asks the engine what it has until it answers.
        if self.engine_unknown() && !commands.contains(&Command::Apply) {
            commands.push(Command::Apply);
        }
        commands
    }

    /// The engine's answer about a game whose window moved to another of its
    /// processes (A23 of the stability tests: Fortnite shows its anti-cheat
    /// bootstrapper's splash screen first, then its own window). Before the hook,
    /// the game is captured in the new window: the game capture starts over there,
    /// with its grace, or, for a game recorded by its window, the window capture and
    /// the tries of the hook move to it. A hooked game keeps its capture, so a
    /// second window of the game does not drop the hook.
    pub fn answer_moved(&mut self, game: &Active, hooked: bool, now: Instant) -> Vec<Command> {
        if self.current.as_ref().map(|c| c.pid) != Some(game.pid) {
            return Vec::new();
        }
        if hooked {
            self.kept = Some(game.pid);
            return vec![Command::Log(format!("capture: {} moved to {} (pid {}) after its hook started; capture kept", game.id.name, game.exe(), game.pid))];
        }
        // The hook of the new process is checked again; the notice that the game
        // runs as administrator still comes once (see answer_hook_check).
        self.hook_checked = None;
        if self.fallback.is_some() {
            self.retry = Some(Retry::after_fallback(now));
        }
        let line = match game.capture {
            Capture::Hook => format!("capture: {} moved to {} (pid {}) before its hook started; the capture follows it", game.id.name, game.exe(), game.pid),
            Capture::Window => format!("capture: {} moved to {} (pid {}); its window capture follows it", game.id.name, game.exe(), game.pid),
        };
        vec![Command::Log(line), Command::Apply, Command::GameState]
    }

    /// The hook check that is due, if one is: a game captured by its hook, not
    /// checked yet, HOOK_GRACE or more after the engine started capturing it. Both
    /// deadlines count from the start of the capture, not from when the game was
    /// found: on a slow PC, starting Laurel and the engine used up the time before
    /// the hook was even tried (A8 of the stability tests).
    pub fn hook_check(&self, now: Instant) -> Option<HookCheck> {
        let hooking = self.capturing().is_some_and(|(target, _)| target.starts_with("game:"));
        match (&self.current, self.capture_started) {
            (Some(g), Some(started)) if hooking && self.hook_checked.as_deref() != Some(g.id.key.as_str()) && now.saturating_duration_since(started) >= HOOK_GRACE => {
                Some(HookCheck { game: g.clone(), capturing: now.saturating_duration_since(started) })
            }
            _ => None,
        }
    }

    /// The answer to a hook check: whether the engine has the hook and, when it
    /// does not, whether the game's process runs as administrator (None when its
    /// token cannot be read).
    ///
    /// A game that runs as administrator cannot be recorded by a Laurel that does
    /// not: the engine cannot open its process to hook it, and its keys do not reach
    /// the hotkeys, so the player is offered a restart of Laurel as administrator.
    /// An elevated Laurel asks the engine too (A14 of the stability tests): its hook
    /// can still fail, for example with the game on another GPU (A13), and then the
    /// game's window is recorded as for any other game after FALLBACK_GRACE.
    pub fn answer_hook_check(&mut self, check: &HookCheck, hooked: bool, elevated: Option<bool>, now: Instant) -> Vec<Command> {
        let HookCheck { game, capturing } = check;
        let elevated = if hooked { Some(false) } else { elevated };
        let needs_admin = !hooked && !self.config.elevated && elevated != Some(false);
        // A game this Laurel can hook (not elevated, or Laurel elevated too) gets
        // until FALLBACK_GRACE before its window is recorded instead.
        let fallback = !hooked && !needs_admin && *capturing >= FALLBACK_GRACE;
        if !hooked && !needs_admin && !fallback {
            return Vec::new();
        }
        if self.current.as_ref().map(|g| &g.id.key) != Some(&game.id.key) {
            return Vec::new();
        }
        self.hook_checked = Some(game.id.key.clone());
        // Checked again after the game moved to another process (see answer_moved): that
        // process decides, and the notice is not shown a second time.
        let notified = self.needs_admin.is_some();
        let had_session = self.records_session();
        self.needs_admin = needs_admin.then(|| game.id.key.clone());
        // A29: a process known to run as administrator cannot be opened by this
        // Laurel; OBS would try every 2 s for as long as the game runs.
        let parked = needs_admin && elevated == Some(true);
        if parked {
            self.parked = Some(game.pid);
        }
        if fallback {
            self.fallback = Some(game.id.key.clone());
            self.retry = Some(Retry::after_fallback(now));
        }
        if hooked {
            let mut commands = vec![Command::Log(format!("capture: {} hooked (checked {} s after the capture started)", game.id.name, capturing.as_secs()))];
            if notified {
                commands.extend([Command::Apply, Command::GameState]);
            }
            return commands;
        }
        let mut commands = vec![Command::Log(format!("capture: {} not hooked after {} s of capture; process elevated: {elevated:?}; Laurel elevated: {}", game.id.name, capturing.as_secs(), self.config.elevated))];
        if needs_admin {
            if parked {
                commands.push(Command::Log(format!("capture: {} runs as administrator: its capture waits until Laurel runs as administrator, the game closes or its window moves to another process", game.id.name)));
            }
            if parked || had_session {
                commands.push(Command::Apply);
            }
            commands.push(Command::GameState);
            if !notified {
                commands.push(Command::AnnounceNeedsAdmin { game: game.id.name.clone() });
            }
        } else {
            commands.extend([Command::Apply, Command::GameState, Command::AnnounceByWindow { game: game.id.name.clone() }]);
        }
        commands
    }

    /// The step of the hook retries that is due, if one is (A7 of the stability
    /// tests): while a game is recorded by its window, the engine puts a game
    /// capture of the same window over the window capture for RETRY_FOR. Once it
    /// hooks the game, the game capture takes over without a second hook, and the
    /// window capture goes, with the border Windows 10 draws around a captured
    /// window.
    pub fn hook_retry(&self, now: Instant) -> Option<RetryStep> {
        let windowed = self.capturing().is_some_and(|(target, _)| target.starts_with("window:"));
        match (&self.current, self.retry) {
            (Some(g), Some(retry)) if windowed && self.fallback.as_deref() == Some(g.id.key.as_str()) => match retry.until {
                None if now < retry.next => None,
                None => Some(RetryStep::Start { game: g.clone(), tries: retry.tries }),
                Some(until) => Some(RetryStep::Check { game: g.clone(), tries: retry.tries, until }),
            },
            _ => None,
        }
    }

    /// The engine started, at `now`, the try of `game` that follows `tries` tries
    /// ([`RetryStep::Start`]).
    pub fn hook_retry_started(&mut self, game: &Active, tries: u32, now: Instant) -> Vec<Command> {
        let line = Command::Log(format!("capture: trying the hook of {} again (try {})", game.id.name, tries + 1));
        if self.retrying(game) {
            self.retry = Some(Retry { next: now, until: Some(now + RETRY_FOR), tries });
        }
        vec![line]
    }

    /// Whether the engine has the hook at `now`, during the try of `game` that
    /// follows `tries` tries and runs until `until` ([`RetryStep::Check`]).
    pub fn answer_hook_retry(&mut self, game: &Active, tries: u32, until: Instant, hooked: bool, now: Instant) -> Vec<Command> {
        if hooked {
            let line = Command::Log(format!("capture: {} hooked on try {}; back to game capture", game.id.name, tries + 1));
            if !self.retrying(game) {
                return vec![line];
            }
            // The game capture already hooked the game: setCapture for it makes
            // that capture the one recorded (Recorder::switch_capture). The hook is
            // checked again, in case the game capture lost it meanwhile.
            self.retry = None;
            self.fallback = None;
            self.hook_checked = None;
            return vec![line, Command::Apply, Command::GameState];
        }
        if now < until {
            return Vec::new();
        }
        let wait = (RETRY_FIRST * 2u32.saturating_pow(tries + 1)).min(RETRY_MAX);
        if self.retrying(game) {
            self.retry = Some(Retry { next: now + wait, until: None, tries: tries + 1 });
        }
        vec![Command::EndHookRetry, Command::Log(format!("capture: {} still not hooked; next try in {} s", game.id.name, wait.as_secs()))]
    }

    /// Whether `game` is still the current game, recorded by its window.
    fn retrying(&self, game: &Active) -> bool {
        self.current.as_ref().map(|g| &g.id.key) == Some(&game.id.key) && self.fallback.as_deref() == Some(game.id.key.as_str())
    }

    /// The target by which the engine is known to capture the current game, and the
    /// process it names: None while the engine has another game's capture, or none.
    fn capturing(&self) -> Option<(&str, u32)> {
        let applied = self.applied.as_ref().filter(|_| !self.engine_unknown())?;
        let game = applied.game.as_ref().filter(|game| self.current.as_ref().is_some_and(|c| c.id.key == game.key))?;
        Some((&applied.target, game.pid))
    }

    /// The current game, when `target` names its window.
    fn named_by(&self, target: &str) -> Option<TargetGame> {
        let game = self.current.as_ref().filter(|_| matches!(capture_kind(target), "game" | "window"))?;
        Some(TargetGame { key: game.id.key.clone(), pid: game.pid })
    }

    /// What the engine needs to be told to reach the wanted target and recording
    /// state, if anything: the engine has what it was last known to have or, after
    /// it started, what it started with. Nothing while what it has is not known
    /// ([`Detection::engine_unknown`]). A target it took before it refused the rest is
    /// given with nothing left to send, for [`Detection::applied`] to start its hook
    /// deadlines.
    pub fn apply(&self) -> Option<Apply> {
        let (target, recording) = self.wanted();
        let (stop_session, start_session) = self.session_changes();
        let same = self.applied.as_ref().is_some_and(|have| have.target == target && have.recording == recording) && self.capture_started.is_some() && !stop_session && start_session.is_none();
        if self.engine_unknown() || same {
            return None;
        }
        let (have_target, have_recording) = self.applied.as_ref().map_or_else(|| self.initial(), |have| (have.target.clone(), have.recording));
        let game = self.named_by(&target);
        Some(Apply { target, recording, have_target, have_recording, game, stop_session, start_session })
    }

    /// Whether the session being recorded has to end, and the game whose session has
    /// to start.
    fn session_changes(&self) -> (bool, Option<GameId>) {
        let has = self.unended.iter().find(|session| session.recording);
        match (has, self.session_game()) {
            (Some(session), Some(game)) if session.game.key == game.id.key => (false, None),
            (has, game) => (has.is_some(), game.map(|game| game.id.clone())),
        }
    }

    /// The engine is about to be asked for the session of `game` in the file `path`:
    /// it can end, by an error, before the answer is known. A file that is new again is
    /// of a session that never started.
    pub fn starting_session(&mut self, path: &str, game: &GameId) {
        self.unended.retain(|session| session.path != path);
        self.unended.push(Session { path: path.into(), game: game.clone(), recording: true });
    }

    /// The engine records the session in the file `path`.
    pub fn session_started(&self, path: &str) -> Vec<Command> {
        let game = self.unended.iter().find(|session| session.path == path).map(|session| &session.game.name);
        game.map(|game| Command::Log(format!("session: recording {game} to {path}"))).into_iter().collect()
    }

    /// The engine refused the session in the file `path`, and why.
    pub fn session_refused(&mut self, path: &str, why: &str) -> Vec<Command> {
        let Some(session) = self.take_session(path) else { return Vec::new() };
        self.clips_until_closed(&session.game, format!("session: {} is not recorded: {why}", session.game.name))
    }

    /// The engine ended before it was asked for the session in the file `path`: the
    /// next one is asked for another.
    pub fn session_not_asked(&mut self, path: &str) {
        self.take_session(path);
    }

    /// The engine told that the session in the file `path` ended, with its file
    /// complete, and how: the session's game, None for a file that is not of a session,
    /// and what follows. After a gap (A41) the game, if it is still open, goes on in
    /// another file; it is no failure, so nothing counts how many times.
    pub fn session_ended(&mut self, path: &str, end: SessionEnd) -> (Option<GameId>, Vec<Command>) {
        let Some(session) = self.take_session(path) else { return (None, Vec::new()) };
        let commands = match end {
            SessionEnd::Failed(why) if session.recording => self.session_lost(&session.game, why),
            SessionEnd::Failed(why) => vec![Command::Log(format!("session: the end of the one of {} was not recorded: {why}", session.game.name))],
            SessionEnd::Gap if session.recording => {
                vec![Command::Log(format!("session: the one of {} ended at a gap in the video, as when the PC sleeps", session.game.name)), Command::Apply]
            }
            SessionEnd::Complete | SessionEnd::Gap => Vec::new(),
        };
        (Some(session.game), commands)
    }

    /// The files of the sessions whose end the engine has not told.
    pub fn open_sessions(&self) -> Vec<String> {
        self.unended.iter().map(|session| session.path.clone()).collect()
    }

    /// Whether no game is open, as far as the last scan saw, and no session is being
    /// written.
    pub fn idle(&self) -> bool {
        (self.scanned || self.mode != Mode::Detect) && self.current.is_none() && self.unended.is_empty()
    }

    fn take_session(&mut self, path: &str) -> Option<Session> {
        let at = self.unended.iter().position(|session| session.path == path)?;
        Some(self.unended.remove(at))
    }

    /// The engine took the end of the session being recorded: it tells when the file
    /// is complete.
    pub fn stopping_session(&mut self) {
        for session in &mut self.unended {
            session.recording = false;
        }
    }

    /// The engine took the target `apply` asked for, and not yet the rest: it has
    /// that target even if it then refuses to record.
    pub fn took_target(&mut self, apply: &Apply) {
        self.engine_has(Applied { target: apply.target.clone(), recording: apply.have_recording, game: apply.game.clone() });
        self.capture_started = None;
    }

    /// The engine took all that `apply` asked, at `now`: a new capture target starts
    /// the hook deadlines.
    pub fn applied(&mut self, apply: &Apply, now: Instant) -> Vec<Command> {
        if apply.changes_target() || self.capture_started.is_none() {
            self.capture_started = Some(now);
        }
        self.engine_has(Applied { target: apply.target.clone(), recording: apply.recording, game: apply.game.clone() });
        let mut commands = vec![Command::Log(format!("capture: target {}, recording {}", apply.target, apply.recording))];
        if capture_kind(&apply.target) == "screen" && !std::mem::replace(&mut self.screen_told, true) && apply.recording {
            commands.push(Command::AnnounceScreen);
        }
        commands
    }

    /// What the engine is known to have from here on.
    fn engine_has(&mut self, applied: Applied) {
        if capture_kind(&applied.target) != "screen" {
            self.screen_told = false;
        }
        self.applied = Some(applied);
    }

    /// The request of `apply` for `change` got no answer in its time (issue #29).
    /// The engine answers one request at a time and still carries this one out when
    /// it reaches it, so what it has is not known from here on.
    pub fn expired(&mut self, apply: &Apply, change: Change) {
        self.unanswered = Some(Unanswered { apply: apply.clone(), change, still_records: None });
    }

    /// Whether what the engine has is not known: its status is asked, and given to
    /// [`Detection::answer_status`], before anything else is sent.
    pub fn engine_unknown(&self) -> bool {
        self.unanswered.is_some()
    }

    /// The engine's status, at `now`: the engine answers in order, so it counts the
    /// request that expired. Gives back what the engine has and what it should have,
    /// for the difference to be sent and [`Detection::applied`] to be told, even
    /// when there is none; None while a replay buffer told to stop may still be
    /// stopping (STOP_GRACE), which leaves it unknown. The hook deadlines of a target
    /// not known before count from here (A8), and so do those of a game opened again
    /// meanwhile.
    pub fn answer_status(&mut self, status: &EngineStatus, now: Instant) -> Option<Apply> {
        let EngineStatus { target, recording, session } = status;
        let (target, recording) = (target.as_str(), *recording);
        let Some(mut unanswered) = self.unanswered.take() else {
            return self.apply(); // a new engine started meanwhile
        };
        for unended in &mut self.unended {
            unended.recording = session.as_ref() == Some(&unended.path);
        }
        if recording && unanswered.change == Change::Recording && !unanswered.apply.recording {
            let since = *unanswered.still_records.get_or_insert(now);
            if now.saturating_duration_since(since) < STOP_GRACE {
                self.unanswered = Some(unanswered);
                return None;
            }
        }
        let asked = unanswered.apply;
        // The target it has is the one it was asked for or the one it had before.
        let before = self.applied.take().filter(|had| had.target == target);
        if before.as_ref().is_none_or(|had| had.game != self.named_by(target)) {
            self.capture_started = Some(now);
        }
        let game = if asked.target == target { asked.game } else { before.and_then(|had| had.game) };
        self.engine_has(Applied { target: target.into(), recording, game: game.clone() });
        let (wanted, wants_recording) = self.wanted();
        // The same game captured the same way is kept: its title may have changed
        // meanwhile, and a second capture would drop the hook it may have by now. A
        // window that moved to another process of the game goes through A23.
        let same = self.capturing().is_some_and(|_| capture_kind(target) == capture_kind(&wanted));
        let (wanted, game) = if same { (target.into(), game) } else { (wanted.clone(), self.named_by(&wanted)) };
        let (stop_session, start_session) = self.session_changes();
        Some(Apply { target: wanted, recording: wants_recording, have_target: target.into(), have_recording: recording, game, stop_session, start_session })
    }
}

/// The log's line of a session that did not end as it was told to.
fn ended_by_error(game: &GameId, why: &str) -> String {
    format!("session: the one of {} ended by an error: {why}", game.name)
}

/// game, window, screen or none, for the UI.
fn capture_kind(target: &str) -> &'static str {
    match target.split(':').next().unwrap_or_default() {
        "game" => "game",
        "window" => "window",
        t if t.starts_with("monitor") => "screen",
        _ => "none",
    }
}
