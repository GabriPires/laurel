//! A clip request (spec record.replay-buffer): what asked for it, the clip
//! cooldown that turns a repeated press into one clip (A33 of the stability tests),
//! whether it saves a clip or puts a marker in the session being recorded (spec
//! clip.bookmarks), and what an engine that stops answering it means (A38).

use std::time::{Duration, Instant};

use serde_json::Value;

use crate::games::{Catalog, UserGames, Verdict};

/// What asked for a clip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Hotkey,
    TitleBar,
    Tray,
    /// Laurel itself, for a Steam achievement (autoclip.steam-achievements).
    Automatic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Admission {
    GoAhead,
    /// Within the cooldown of the last request that went ahead, this long ago.
    Ignored { since: Duration },
}

/// The clip cooldown (decision of 2026-11-10, value in the spec's table of default
/// values): the user's clip requests within this time of the last one that went
/// ahead are ignored, so that a double press gives one result.
pub const CLIP_COOLDOWN: Duration = Duration::from_secs(1);

/// One cooldown for the user's requests from the hotkey, the title bar button and
/// the tray menu. It counts from the last request that went ahead, whether that one
/// then saved a clip, put a marker, failed or was refused. Automatic clips are outside
/// it: never held, and they do not open it.
#[derive(Debug, Default)]
pub struct ClipCooldown {
    last: Option<Instant>,
}

impl ClipCooldown {
    /// Whether a request made at `now` goes ahead; one that does opens the cooldown.
    pub fn admit(&mut self, source: Source, now: Instant) -> Admission {
        if source == Source::Automatic {
            return Admission::GoAhead;
        }
        if let Some(last) = self.last {
            let since = now.saturating_duration_since(last);
            if since < CLIP_COOLDOWN {
                return Admission::Ignored { since };
            }
        }
        self.last = Some(now);
        Admission::GoAhead
    }
}

/// Why a clip request was refused before it reached the engine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    RecordingOff,
    DiskAlmostFull,
    /// The game runs as administrator and Laurel does not, so it is not recorded.
    NeedsAdmin { game: String },
    /// No game is being recorded: none is open, or its program is not recognized.
    NoGame,
}

/// What the app knows about recording when a clip is requested.
#[derive(Clone, Debug, Default)]
pub struct Recording {
    /// Recording turned on by the user (spec record.toggle).
    pub enabled: bool,
    /// Recording paused because the capture drive is almost full.
    pub disk_paused: bool,
    /// Whether the replay buffer runs.
    pub buffer_runs: bool,
    /// Whether a game's session is recorded, instead of the replay buffer.
    pub session: bool,
    /// The game that runs as administrator while Laurel does not.
    pub needs_admin: Option<String>,
}

/// What a clip request gets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// The last seconds are saved as a clip.
    Clip,
    /// The game's session is being recorded, and there is no replay buffer to save a
    /// clip of: the request puts a marker in it (spec clip.bookmarks).
    Marker,
    Refused(Refusal),
}

/// What a clip request gets. The refusals come in this order: recording off, the disk,
/// then why no game is recorded.
pub fn answer(r: &Recording) -> Answer {
    if !r.enabled {
        Answer::Refused(Refusal::RecordingOff)
    } else if r.disk_paused {
        Answer::Refused(Refusal::DiskAlmostFull)
    } else if r.buffer_runs {
        Answer::Clip
    } else if r.session {
        Answer::Marker
    } else if let Some(game) = &r.needs_admin {
        Answer::Refused(Refusal::NeedsAdmin { game: game.clone() })
    } else {
        Answer::Refused(Refusal::NoGame)
    }
}

/// A rectangle in screen pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// The window in focus: its program, its client area (without frame and title
/// bar) and its monitor, in screen pixels.
#[derive(Clone, Copy, Debug)]
pub struct Foreground<'a> {
    pub exe_path: &'a str,
    pub client: Rect,
    pub monitor: Rect,
}

impl Rect {
    fn covers(&self, other: &Rect) -> bool {
        self.left <= other.left && self.top <= other.top && self.right >= other.right && self.bottom >= other.bottom
    }
}

/// Whether a refused clip's reason shows over the screen even with notices over
/// games off (A32, decision of 2026-11-10): only for a request from the hotkey,
/// when the window in focus fills its monitor, as a game in fullscreen or in a
/// borderless window does (its client area covers the monitor, so a maximized
/// window with a title bar does not count), and its program is not on the
/// blocklist. From the title bar button or the tray, Laurel's window shows why.
/// A game the user chose not to record gets no "add it as a game".
pub fn refusal_over_screen(source: Source, refusal: &Refusal, foreground: Option<&Foreground>, catalog: &Catalog, user: &UserGames) -> bool {
    let Some(f) = foreground.filter(|_| source == Source::Hotkey) else { return false };
    let ignored = *refusal == Refusal::NoGame && matches!(catalog.classify(f.exe_path, user), Verdict::Ignored(_));
    f.client.covers(&f.monitor) && !catalog.blocks(f.exe_path) && !ignored
}

/// How long a clip request waits for the engine.
pub const CLIP_TIMEOUT: Duration = Duration::from_secs(40);
/// How long the light request ("ping") after an expired clip request waits.
pub const PING_TIMEOUT: Duration = Duration::from_secs(5);

/// Why a request to the engine did not give a result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RequestError {
    /// No answer within the request's time; the engine may still be working on it.
    Expired,
    /// The engine answered with an error.
    Failed(String),
    /// The engine was not running, or ended meanwhile: it refused nothing, and what
    /// it was asked can be asked of the next one.
    Ended(String),
}

impl RequestError {
    /// What the log and the windows say about the request of `method`.
    pub fn text(self, method: &str) -> String {
        match self {
            RequestError::Expired => format!("the engine did not answer {method} in time"),
            RequestError::Failed(error) | RequestError::Ended(error) => error,
        }
    }
}

/// The engine as a clip request sees it.
pub trait EngineRequests {
    fn request(&self, method: &str, timeout: Duration) -> Result<Value, RequestError>;
}

/// How a clip request to the engine ended.
#[derive(Clone, Debug, PartialEq)]
pub enum ClipOutcome {
    Saved(Value),
    /// No clip. `Expired` only when the engine then answered the ping: a slow
    /// save, and the engine goes on. An engine that ended meanwhile gives the
    /// ping's failure.
    Failed(RequestError),
    /// A38 of the stability tests: the clip request expired and the engine did not
    /// answer the ping in its time either, so the thread that answers its requests
    /// is stuck and no clip can be saved until the engine is restarted.
    EngineStuck,
}

/// Sends a clip request to the engine and, when it expires, a light request
/// ("ping") that the engine answers at once when its request thread is free. The
/// engine answers its requests one at a time and in order, so the ping comes
/// after the clip request: a save that is only slow answers it once done, and a
/// stuck one never does (A38).
pub fn request_clip(engine: &impl EngineRequests) -> ClipOutcome {
    match engine.request("saveClip", CLIP_TIMEOUT) {
        Ok(saved) => ClipOutcome::Saved(saved),
        Err(RequestError::Expired) => match engine.request("ping", PING_TIMEOUT) {
            Ok(_) => ClipOutcome::Failed(RequestError::Expired),
            Err(RequestError::Expired) => ClipOutcome::EngineStuck,
            // The engine is gone; the supervisor starts a new one.
            Err(gone) => ClipOutcome::Failed(gone),
        },
        Err(e) => ClipOutcome::Failed(e),
    }
}
