//! The markers put in the session being recorded (spec clip.bookmarks), and what
//! becomes of a session when the engine says it ended (specs record.full-session,
//! library.sessions). The engine says it with the file complete,
//! also when an error ended the session, and what was recorded is kept either way; a
//! session too short to be of use, as of a game that was opened and closed, is not,
//! unless there is a marker in it.

use std::path::{Path, PathBuf};
use std::time::Instant;

use serde_json::Value;

use crate::clip::{EngineRequests, RequestError};
use crate::detect::REQUEST_TIMEOUT;
use crate::library::{Dirs, Library};
use crate::{mp4, storage};

/// A session shorter than this is discarded, unless it has a marker.
pub const MIN_MS: u64 = 60_000;

/// A marker put in a session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Marker {
    /// The session's file.
    pub path: String,
    /// Milliseconds from the start of its video.
    pub at_ms: u64,
}

/// How far into a session `ms` is, to the nearest second, as the player reads it
/// ("0:42", "1:02:34").
pub fn clock(ms: u64) -> String {
    let secs = (ms + 500) / 1000;
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Why a marker was not put.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotMarked {
    /// The engine records no session, or only one that started after the marker was
    /// asked for: the game's has not started yet, or just ended.
    NoSession,
    /// The engine did not say how far the session is.
    Engine(RequestError),
    /// It could not be written.
    Index(String),
}

/// A marker asked for up to this long before the session's first frame, while the
/// session was starting, goes to its start: as far off as a marker may be.
const BEFORE_START_MS: u64 = 1_000;

/// Puts a marker in the session being recorded, at the moment `asked` for (spec
/// clip.bookmarks), or at the moment `achievement` was unlocked (spec
/// autoclip.steam-achievements). It is on the disk when this returns.
pub fn put_marker(library: &Library, engine: &impl EngineRequests, asked: Instant, achievement: Option<&Value>, now: &dyn Fn() -> Instant) -> Result<Marker, NotMarked> {
    let status = engine.request("status", REQUEST_TIMEOUT).map_err(NotMarked::Engine)?;
    // The engine answers one request at a time and tells how far the session is when it
    // answers, which can be seconds after the marker was asked for.
    let since = now().saturating_duration_since(asked).as_millis() as u64;
    let session = &status["session"];
    let (Some(path), Some(recorded_ms), true) = (session["path"].as_str(), session["recordedMs"].as_u64(), session["state"] == "recording") else {
        return Err(NotMarked::NoSession);
    };
    // Asked for before this session, in another game whose session ended meanwhile.
    if since > recorded_ms + BEFORE_START_MS {
        return Err(NotMarked::NoSession);
    }
    let at_ms = library.add_marker(path, recorded_ms.saturating_sub(since), achievement).map_err(NotMarked::Index)?;
    Ok(Marker { path: path.into(), at_ms })
}

/// Whether the session in the file `path`, of `recorded_ms`, is to be discarded: it is
/// shorter than [`MIN_MS`], with no marker.
pub(crate) fn is_too_short(library: &Library, path: &str, recorded_ms: u64) -> bool {
    // When the markers cannot be read, there may be one.
    let marked = || library.markers(path).map_or(true, |markers| !markers.is_empty());
    recorded_ms < MIN_MS && !marked()
}

/// Puts the session in the file `path`, which ended after `recorded_ms`, in the
/// library, with its game (the one in the file's name when it is not known), and
/// returns its item; None when it is discarded, for being shorter than [`MIN_MS`] with no
/// marker. A file that stays out of the library, for the player to be told where it is,
/// is the error.
///
/// A session recorded to a capture folder that is not the current one goes to it: the
/// player changed the folder meanwhile.
pub fn keep_or_discard(library: &Library, path: &str, recorded_ms: u64, game: Option<&str>, log: &dyn Fn(&str)) -> Result<Option<Value>, PathBuf> {
    let file = Path::new(path);
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let secs = recorded_ms / 1000;
    if is_too_short(library, path, recorded_ms) {
        match library.purge(path, false) {
            Ok(()) => log(&format!("session: discarded {name}: {secs} s, under the minimum of {} s", MIN_MS / 1000)),
            Err(e) => log(&format!("session: could not discard {name} ({secs} s): {e}")),
        }
        return Ok(None);
    }
    let left_out = |file: &Path, why: String| {
        log(&format!("session: {name} {why}"));
        file.to_path_buf()
    };
    mp4::probe(file).map_err(|e| left_out(file, format!("cannot be read: {e}")))?;
    // Put past the video: one asked for on waking, before the engine ended the session
    // (A41), or in the last second of a session that was interrupted.
    if let Err(e) = library.end_markers_at(path, recorded_ms) {
        log(&format!("session: the markers of {name} past its end stay there: {e}"));
    }
    let path = in_the_library_folder(library, path).map_err(|(file, e)| left_out(&file, format!("is not in the library's folder: {e}")))?;
    let item = library.add(&path, game.map(String::from)).map_err(|e| left_out(Path::new(&path), format!("is not in the library: {e}")))?;
    library.settle_session(&path);
    log(&format!("session: kept {name} ({}:{:02})", secs / 60, secs % 60));
    Ok(Some(item))
}

/// The path of the session in the library's folder of sessions, where it is moved when
/// it is in another one; where its file is, and why, when it does not get there. The index
/// knows of the move before it starts and once it is made, so that Laurel can stop at any
/// moment of it (see [`crate::recovery`]).
fn in_the_library_folder(library: &Library, path: &str) -> Result<String, (PathBuf, String)> {
    let file = Path::new(path);
    let Dirs { sessions, .. } = library.dirs();
    if file.parent() == Some(&sessions) {
        return Ok(path.into());
    }
    let stays = |why: String| (file.to_path_buf(), why);
    std::fs::create_dir_all(&sessions).map_err(|e| stays(format!("{}: {e}", sessions.display())))?;
    let to = storage::unique(&sessions, &file.file_stem().unwrap_or_default().to_string_lossy(), "mp4");
    let moved = to.to_string_lossy().into_owned();
    library.session_moves(path, &moved).map_err(stays)?;
    storage::move_file(file, &to).map_err(|e| stays(e.to_string()))?;
    library.session_moved(path, &moved).map_err(|e| (to, e))?;
    Ok(moved)
}
