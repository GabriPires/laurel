//! The sessions that were interrupted (spec record.full-session): their engine, Laurel or
//! the PC stopped before their end was told, or before the library had them. OBS leaves
//! such a file in fragments, which the library and the player do not take; FFmpeg copies
//! the whole ones to an ordinary MP4, without re-encoding, and the session goes to the
//! library as any other ([`keep_or_discard`]), with its game, date and markers.
//!
//! The index tells which sessions the library still waits for
//! ([`Library::pending_sessions`]). The copy is made next to the file and takes its place
//! only once it was checked, so that the file, and with it the markers, keep their path. Of
//! a file that is damaged in the middle, the part before that goes to the library, and the
//! whole file is kept next to it. A session that cannot be recovered stays as it is, for the
//! next start to try again.

use std::collections::HashSet;
use std::fs::{File, Metadata};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::library::{Library, PendingSession};
use crate::mp4::{self, Fragments};
use crate::sessions::{is_too_short, keep_or_discard};
use crate::storage::{part_of, unique, GB, PART};

/// The sessions to recover, one at a time and once each until Laurel starts again.
#[derive(Default)]
pub struct Recovery {
    tried: HashSet<String>,
}

/// What there is to recover now.
#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    Nothing,
    /// Something, once no game is open.
    NotNow,
    Session(PendingSession),
}

impl Recovery {
    /// The next session to recover. None starts to be recovered during a game, not to take
    /// the disk from its recording: `idle` tells that no game is open and that no session
    /// is being recorded, nor on its way to the library.
    pub fn next(&mut self, library: &Library, idle: &dyn Fn() -> bool) -> Next {
        let before = self.untried(library);
        if before.is_empty() {
            return Next::Nothing;
        }
        if !idle() {
            return Next::NotNow;
        }
        // Not one that the library got meanwhile, nor one that began.
        let after = self.untried(library);
        let Some(session) = before.into_iter().find(|session| after.contains(session)) else { return Next::NotNow };
        self.tried.insert(session.path.clone());
        Next::Session(session)
    }

    fn untried(&self, library: &Library) -> Vec<PendingSession> {
        library.pending_sessions().into_iter().filter(|session| !self.tried.contains(&session.path)).collect()
    }
}

/// A session that got to the library.
#[derive(Debug, PartialEq, Eq)]
pub struct Recovered {
    pub item: Value,
    /// The whole file, when it is damaged and the item is only what comes before that.
    pub damaged: Option<PathBuf>,
}

/// Why a session is not in the library. Its file is at the path given, for the player to be
/// told of it, and the next start tries again, except with a damaged one.
#[derive(Debug, PartialEq, Eq)]
pub enum NotRecovered {
    /// Nothing is wrong with it: its drive is away, or something still writes it.
    Later,
    /// There is no room for its copy.
    NoRoom(PathBuf),
    /// Part of it cannot be read, and there is nothing worth recovering before that.
    Damaged(PathBuf),
    /// Its copy could not be made, or lacks something.
    Failed(PathBuf),
    /// It is an ordinary MP4 now, or already was, and did not get to the library.
    LeftOut(PathBuf),
}

/// Puts in the library a session that waits for it, whatever stopped it; None when there is
/// nothing to put: it is discarded, as [`keep_or_discard`] does, or its file is gone. `free`
/// tells the free bytes of a folder's drive, None when they are not known, and the copy
/// leaves `keep_free` of them.
pub fn recover(library: &Library, session: &PendingSession, free: &dyn Fn(&Path) -> Option<u64>, keep_free: u64, log: &dyn Fn(&str)) -> Result<Option<Recovered>, NotRecovered> {
    let path = after_its_move(library, session, log);
    let path = path.as_str();
    let file = Path::new(path);
    let name = name_of(file);
    let found = match file.metadata() {
        Ok(found) => found,
        Err(e) if e.kind() == ErrorKind::NotFound && file.parent().is_some_and(Path::is_dir) => {
            log(&format!("session: {name} is gone"));
            let _ = std::fs::remove_file(part_of(file));
            library.settle_session(path);
            return Ok(None);
        }
        Err(_) => {
            log(&format!("session: {name} is not recovered: its folder is out of reach"));
            return Err(NotRecovered::Later);
        }
    };
    let not_recovered = |why: String| log(&format!("session: {name} was interrupted and is not recovered: {why}"));
    let failed = |why: String| {
        not_recovered(why);
        NotRecovered::Failed(file.into())
    };
    // One that cannot be read now, as with another program using it, is not one that is not
    // complete.
    File::open(file).map_err(|e| failed(e.to_string()))?;
    let mut damaged = None;
    let recorded_ms = match mp4::probe(file) {
        // Complete, but Laurel stopped before the library had it.
        Ok(info) => info.duration_ms,
        Err(_) => {
            let whole = mp4::fragments(file).map_err(failed)?;
            let secs = whole.duration_ms / 1000;
            let too_short = is_too_short(library, path, whole.duration_ms);
            let loses_more = whole.damaged && !ends_right_after(&whole, found.len());
            if loses_more && (too_short || whole.duration_ms == 0) {
                not_recovered(format!("it is damaged after {secs} s"));
                library.settle_session(path);
                return Err(NotRecovered::Damaged(file.into()));
            }
            if whole.end == 0 {
                match library.purge(path, false) {
                    Ok(()) => log(&format!("session: discarded {name}: it was interrupted before anything was recorded")),
                    Err(e) => log(&format!("session: could not discard {name}: {e}")),
                }
                return Ok(None);
            }
            if !too_short {
                let room = whole.end + keep_free;
                if let Some(free) = file.parent().and_then(free).filter(|free| *free < room) {
                    let gb = |bytes: u64| bytes as f64 / GB as f64;
                    not_recovered(format!("its copy takes {:.1} GB and there are {:.1} GB free, {} GB of them to be left free", gb(whole.end), gb(free), keep_free / GB));
                    return Err(NotRecovered::NoRoom(file.into()));
                }
                match replace_with_copy(library, file, &found, &whole, loses_more).map_err(failed)? {
                    Replaced::StillWritten => {
                        log(&format!("session: {name} is not recovered: it is still being written"));
                        return Err(NotRecovered::Later);
                    }
                    Replaced::Whole => log(&format!("session: recovered {name}, which was interrupted after {secs} s")),
                    Replaced::UpToTheDamage(kept) => {
                        log(&format!("session: recovered {name} up to {secs} s, where its file is damaged; the whole file is {}", name_of(&kept)));
                        damaged = Some(kept);
                    }
                }
                if let Err(e) = library.end_markers_at(path, whole.duration_ms) {
                    log(&format!("session: the markers of {name} past its end stay there: {e}"));
                }
            }
            whole.duration_ms
        }
    };
    let item = keep_or_discard(library, path, recorded_ms, Some(&session.game), log).map_err(NotRecovered::LeftOut)?;
    Ok(item.map(|item| Recovered { item, damaged }))
}

fn name_of(file: &Path) -> String {
    file.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// Where the session's file is, once a move to another folder that was completed is told to
/// the index: Laurel stopped right after it, or could not delete the original.
fn after_its_move(library: &Library, session: &PendingSession, log: &dyn Fn(&str)) -> String {
    let from = session.path.clone();
    let Some((to, copy)) = session.moved_to.as_ref().and_then(|to| Some((to, Path::new(to).metadata().ok()?))) else { return from };
    if let Ok(original) = Path::new(&from).metadata() {
        // A file that is not of this session has the name.
        if original.len() != copy.len() {
            return from;
        }
        if let Err(e) = std::fs::remove_file(&from) {
            log(&format!("session: {from} was copied to {to} and could not be deleted: {e}"));
        }
    }
    match library.session_moved(&from, to) {
        Ok(()) => to.clone(),
        Err(e) => {
            log(&format!("session: {from} went to {to}, which the index does not know: {e}"));
            from
        }
    }
}

/// Whether what comes after the damage of a session is no more than the last seconds of
/// it: the last writes before a power cut can reach the disk out of order. They are taken
/// for the cut end of the file.
fn ends_right_after(whole: &Fragments, len: u64) -> bool {
    const LAST_MS: u128 = 10_000;
    // At the rate of what comes before it, when there is any.
    whole.duration_ms > 0 && (len - whole.end) as u128 * whole.duration_ms as u128 <= whole.end as u128 * LAST_MS
}

/// What took the place of an interrupted session.
#[derive(PartialEq, Eq)]
enum Replaced {
    /// Nothing: it changed meanwhile, so something still writes it.
    StillWritten,
    Whole,
    /// What comes before the damage; the whole file is at this path.
    UpToTheDamage(PathBuf),
}

/// Puts a copy of its whole fragments in the place of an interrupted session, `found` before
/// it was read, with its date. With `keep_whole`, the file stays too, with another name.
fn replace_with_copy(library: &Library, file: &Path, found: &Metadata, whole: &Fragments, keep_whole: bool) -> Result<Replaced, String> {
    let copy = part_of(file);
    let made = || -> Result<Replaced, String> {
        library.rewrite(file, whole.end, &copy)?;
        check_copy(&copy, whole)?;
        let stopped = found.modified().map_err(|e| e.to_string())?;
        let written = File::options().write(true).open(&copy).map_err(|e| e.to_string())?;
        written.set_modified(stopped).and_then(|()| written.sync_all()).map_err(|e| e.to_string())?;
        drop(written);
        let now = file.metadata().map_err(|e| e.to_string())?;
        if now.len() != found.len() || now.modified().ok() != Some(stopped) {
            return Ok(Replaced::StillWritten);
        }
        let kept = if keep_whole { Some(another_name(file)?) } else { None };
        if let Err(e) = std::fs::rename(&copy, file) {
            if let Some(kept) = kept {
                let _ = if file.exists() { std::fs::remove_file(kept) } else { std::fs::rename(kept, file) };
            }
            return Err(format!("its copy cannot take its place: {e}"));
        }
        Ok(kept.map_or(Replaced::Whole, Replaced::UpToTheDamage))
    };
    let replaced = made();
    if !matches!(replaced, Ok(Replaced::Whole | Replaced::UpToTheDamage(_))) {
        let _ = std::fs::remove_file(&copy);
    }
    replaced
}

/// Gives a damaged session's file, which its copy is to take the place of, another name. It
/// keeps the first one too, for it to have one at every moment, except on a drive whose
/// format does not take two (exFAT).
fn another_name(file: &Path) -> Result<PathBuf, String> {
    let kept = unique(file.parent().unwrap_or(Path::new("")), &format!("{} (damaged)", file.file_stem().unwrap_or_default().to_string_lossy()), "mp4");
    std::fs::hard_link(file, &kept).or_else(|_| std::fs::rename(file, &kept)).map_err(|e| format!("its whole file, which is damaged, cannot have another name: {e}"))?;
    Ok(kept)
}

/// FFmpeg can stop halfway and say that it went well: the copy has every frame and
/// audio track of the whole fragments, and lasts as long.
fn check_copy(copy: &Path, whole: &Fragments) -> Result<(), String> {
    let read = |e: String| format!("its copy cannot be read: {e}");
    let info = mp4::probe(copy).map_err(read)?;
    let frames = mp4::video_frames(copy).map_err(read)?.times.len() as u64;
    if frames != whole.frames {
        return Err(format!("its copy has {frames} of the {} frames", whole.frames));
    }
    if info.audio_tracks != whole.audio_tracks {
        return Err(format!("its copy has {} of the {} audio tracks", info.audio_tracks, whole.audio_tracks));
    }
    // The two round to the millisecond apart.
    if info.duration_ms + 1 < whole.duration_ms {
        return Err(format!("its copy has {} of the {} ms", info.duration_ms, whole.duration_ms));
    }
    Ok(())
}

/// Deletes what copies of sessions that were not completed left in the library's folder:
/// Laurel was closed while one was recovered, or on its way there from another drive, and
/// its file is still where it was. To be called before any session goes to the library.
pub fn remove_unfinished_copies(library: &Library, log: &dyn Fn(&str)) {
    let Ok(entries) = std::fs::read_dir(library.dirs().sessions) else { return };
    let suffix = format!(".mp4{}", PART);
    for entry in entries.flatten().filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file())) {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.ends_with(&suffix) {
            continue;
        }
        match std::fs::remove_file(entry.path()) {
            Ok(()) => log(&format!("session: deleted {name}, a copy that was not completed")),
            Err(e) => log(&format!("session: could not delete {name}, a copy that was not completed: {e}")),
        }
    }
}
