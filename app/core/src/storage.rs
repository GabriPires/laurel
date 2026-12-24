//! Capture folder rules (specs storage.location, storage.limits): how clips, sessions
//! and screenshots are named, free names for new files, the rename that waits for a
//! file another process still holds, the two size limits that remove the oldest items
//! (one of the clips and screenshots, one of the sessions), moving the items to a new
//! capture folder, and the free-space guard that pauses recording when the drive is
//! almost full. The app gives the settings, the clock, the drive's free space and its
//! log.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use crate::library::{Library, Space};
use crate::settings::Settings;

pub const GB: u64 = 1024 * 1024 * 1024;
/// Recording resumes once free space is this much above the minimum.
pub const RESUME_MARGIN: u64 = GB;

/// Windows file-name rules: no reserved characters or names, no trailing dots or
/// spaces, a sane length.
pub fn sanitize(name: &str) -> String {
    let cleaned: String = name.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { ' ' } else { c }).collect();
    let mut cleaned = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    cleaned.truncate(cleaned.char_indices().nth(120).map_or(cleaned.len(), |(i, _)| i));
    let cleaned = cleaned.trim_end_matches(['.', ' ']).to_string();
    let reserved = ["CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9"];
    let stem = cleaned.split('.').next().unwrap_or_default().to_ascii_uppercase();
    match cleaned.as_str() {
        "" => "Laurel".into(),
        _ if reserved.contains(&stem.as_str()) => format!("{cleaned} clip"),
        _ => cleaned,
    }
}

/// `dir/<name>.<ext>`, with " (2)", " (3)"... when that name is taken.
pub fn unique(dir: &Path, name: &str, ext: &str) -> PathBuf {
    let mut path = dir.join(format!("{name}.{ext}"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{name} ({n}).{ext}"));
        n += 1;
    }
    path
}

/// Renames a clip the engine just saved, trying again for a while when another
/// process still has it open (os error 32, a sharing violation): a moment after a
/// save, something sometimes does (stability tests, finding A11). A rename that
/// needed more than one try leaves a line in `log`.
pub fn rename_when_free(from: &Path, to: &Path, log: &dyn Fn(&str)) -> std::io::Result<()> {
    const SHARING_VIOLATION: i32 = 32;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    let mut tries = 1;
    loop {
        match std::fs::rename(from, to) {
            Err(e) if e.raw_os_error() == Some(SHARING_VIOLATION) && std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(100));
                tries += 1;
            }
            Ok(()) if tries > 1 => {
                log(&format!("renamed {} on try {tries}: it was in use", from.display()));
                return Ok(());
            }
            result => return result,
        }
    }
}

/// The date and time of the save, from the engine's name for the file ("Laurel
/// <date> <time>", maybe with " (2)" after it), so the final name keeps the moment
/// the engine chose even when the save ends a second later; None for another name.
pub fn saved_at(stem: &str) -> Option<(String, String)> {
    let mut parts = stem.split(' ');
    let digits = |s: &str, dashes: &[usize]| s.char_indices().all(|(i, c)| if dashes.contains(&i) { c == '-' } else { c.is_ascii_digit() });
    if let (Some("Laurel"), Some(date), Some(time)) = (parts.next(), parts.next(), parts.next()) {
        if date.len() == 10 && digits(date, &[4, 7]) && time.len() == 8 && digits(time, &[2, 5]) {
            return Some((date.to_string(), time.to_string()));
        }
    }
    None
}

/// What the name of a copy ends with until it is whole.
pub const PART: &str = ".part";

/// The name of the copy that is to be `file`, until it is whole.
pub fn part_of(file: &Path) -> PathBuf {
    let mut part = file.as_os_str().to_owned();
    part.push(PART);
    part.into()
}

/// Moves a file, copying it when the destination is on another drive. The copy has
/// its name only when it is whole: one that was interrupted (a session takes minutes)
/// is not taken for the file.
pub fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::rename(from, to).or_else(|_| {
        let part = part_of(to);
        // On the disk before the original goes, for a power cut not to take both.
        let copied = std::fs::copy(from, &part).and_then(|_| std::fs::File::options().write(true).open(&part)?.sync_all());
        if let Err(e) = copied.and_then(|()| std::fs::rename(&part, to)) {
            let _ = std::fs::remove_file(&part);
            return Err(e);
        }
        std::fs::remove_file(from)
    })
}

/// Creates the folder if needed and proves it is writable with a probe file.
pub fn check_writable(folder: &Path) -> Result<(), String> {
    std::fs::create_dir_all(folder).map_err(|e| format!("cannot create {}: {e}", folder.display()))?;
    let probe = folder.join(".laurel-write-test");
    std::fs::write(&probe, b"laurel").map_err(|e| format!("cannot write to {}: {e}", folder.display()))?;
    let _ = std::fs::remove_file(probe);
    Ok(())
}

/// A file's name, without its extension, after the naming `pattern` (fields {game},
/// {date}, {time}).
fn named(pattern: &str, game: &str, (date, time): (String, String)) -> String {
    pattern.replace("{game}", game).replace("{date}", &date).replace("{time}", &time)
}

/// A free path in `dir` for a session of `game` that starts `now` (spec
/// library.sessions), named after the clips' pattern.
pub fn session_path(dir: &Path, pattern: &str, game: &str, now: &dyn Fn() -> (String, String)) -> PathBuf {
    unique(dir, &sanitize(&named(pattern, game, now())), "mp4")
}

/// Renames a file the engine just saved after the naming `pattern` (fields
/// {game}, {date}, {time}), with ` - <extra>` after it when given (an automatic
/// clip's achievement, autoclip.steam-achievements), and moves the engine's
/// thumbnail along. The date and time are the engine's (see saved_at), else `now`.
/// Returns the new path; on failure the file keeps its engine name.
pub fn apply_naming(saved: &str, pattern: &str, game: Option<&str>, extra: Option<&str>, thumbs_dir: &Path, now: &dyn Fn() -> (String, String), log: &dyn Fn(&str)) -> String {
    let path = PathBuf::from(crate::library::native_path(saved));
    let (Some(dir), Some(ext), Some(old_stem)) = (path.parent(), path.extension(), path.file_stem()) else {
        return saved.to_string();
    };
    let mut name = named(pattern, game.unwrap_or("Laurel"), saved_at(&old_stem.to_string_lossy()).unwrap_or_else(now));
    if let Some(extra) = extra.filter(|e| !e.trim().is_empty()) {
        name = format!("{name} - {extra}");
    }
    let ext = ext.to_string_lossy();
    // The engine already names files "Laurel <date> <time>"; the same name stays
    // as it is instead of becoming "… (2)".
    let wanted = format!("{}.{ext}", sanitize(&name));
    if path.file_name().is_some_and(|f| f.to_string_lossy().eq_ignore_ascii_case(&wanted)) {
        return path.to_string_lossy().into_owned();
    }
    let target = unique(dir, &sanitize(&name), &ext);
    if let Err(e) = rename_when_free(&path, &target, log) {
        log(&format!("could not rename {}: {e}", path.display()));
        return path.to_string_lossy().into_owned();
    }
    let old_thumb = thumbs_dir.join(format!("{}.png", old_stem.to_string_lossy()));
    if let Some(new_stem) = target.file_stem() {
        let _ = std::fs::rename(&old_thumb, thumbs_dir.join(format!("{}.png", new_stem.to_string_lossy())));
    }
    target.to_string_lossy().into_owned()
}

/// The size limits (spec storage.limits), applied one round at a time.
#[derive(Default)]
pub struct SizeLimits {
    /// What the last round had to say, in the log or not: a file that goes on failing to
    /// leave says so once, and not in every round of a session.
    last_lines: Mutex<Vec<String>>,
}

impl SizeLimits {
    /// Applies the limits that are on in the `settings`, the clips' and the sessions',
    /// with the sessions still being written (`open_sessions`, their files); returns the
    /// removed paths.
    pub fn enforce(&self, library: &Library, settings: &Settings, open_sessions: &[String], log: &dyn Fn(&str)) -> Vec<String> {
        let mut last = self.last_lines.lock().unwrap();
        let lines = RefCell::new(Vec::new());
        let log_new = |line: &str| {
            if !last.iter().any(|l| l == line) {
                log(line);
            }
            lines.borrow_mut().push(line.to_string());
        };
        let mut removed = Vec::new();
        if settings.limit_enabled {
            removed.extend(enforce_clips_limit(library, settings.limit_gb as u64 * GB, settings.recycle, &log_new));
        }
        if settings.session_limit_enabled {
            removed.extend(enforce_sessions_limit(library, settings.session_limit_gb as u64 * GB, open_sessions, &log_new));
        }
        *last = lines.into_inner();
        removed
    }
}

/// The size limit of the clips and screenshots (spec storage.limits): removes them until
/// they fit `limit` bytes, Recently deleted first, then the oldest not marked to keep;
/// returns the removed paths. A removal that fails stops it, with a line in `log`.
pub fn enforce_clips_limit(library: &Library, limit: u64, recycle: bool, log: &dyn Fn(&str)) -> Vec<String> {
    let over = |_: &String| library.total_size(Space::Clips) > limit; // measured before each one
    let mut removed = Vec::new();
    for path in library.removable(Space::Clips).into_iter().take_while(over) {
        match remove(library, &path, recycle, log) {
            Ok(true) => removed.push(path),
            Ok(false) => {}
            Err(()) => break,
        }
    }
    removed
}

/// The sessions' size limit, which removes them in the same order. It counts the ones
/// still being written (`open_sessions`, their files), so that the old ones leave while
/// the current one grows. The current one stays, even over the limit by itself, and so
/// does the last one in the library: a session leaves for good, and the current one can
/// still be discarded for being short. One that cannot be removed does not hold the next
/// ones, as the current one can grow for hours.
pub fn enforce_sessions_limit(library: &Library, limit: u64, open_sessions: &[String], log: &dyn Fn(&str)) -> Vec<String> {
    let last = library.last_session();
    let over = |_: &String| sessions_size(library, open_sessions) > limit; // before each one
    let removable = library.removable(Space::Sessions).into_iter().filter(|path| Some(path) != last.as_ref());
    removable.take_while(over).filter(|path| remove(library, path, false, log) == Ok(true)).collect()
}

/// How much of the disk the sessions take, with the ones still being written
/// (`open_sessions`). One that just ended can be in the library already, as the last
/// session.
pub fn sessions_size(library: &Library, open_sessions: &[String]) -> u64 {
    let last = library.last_session();
    let on_disk = |file: &String| std::fs::metadata(file).map_or(0, |m| m.len());
    library.total_size(Space::Sessions) + open_sessions.iter().filter(|file| Some(*file) != last.as_ref()).map(on_disk).sum::<u64>()
}

/// Removes an item for its size limit; whether it left, as one marked to keep meanwhile
/// stays. An error has a line in `log`.
fn remove(library: &Library, path: &str, recycle: bool, log: &dyn Fn(&str)) -> Result<bool, ()> {
    library.purge_over_limit(path, recycle).map_err(|e| log(&format!("storage limit: could not remove {}: {e}", Path::new(path).file_name().unwrap_or_default().to_string_lossy())))
}

/// Moves every indexed item from the old capture folder to the new one, those in
/// Recently deleted included, with the place they would be restored to; returns how
/// many moved and why the others did not.
pub fn move_items(library: &Library, from: &Path, to: &Path) -> (usize, Vec<String>) {
    let (mut moved, mut failed) = (0, Vec::new());
    let mut items = library.list(None, None).unwrap_or_default();
    items.extend(library.list_deleted().unwrap_or_default());
    for item in items {
        let Some(path) = item["path"].as_str().map(PathBuf::from) else { continue };
        let Ok(rel) = path.strip_prefix(from) else { continue };
        let target = to.join(rel);
        if let Some(dir) = target.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let original = item["originalPath"].as_str().and_then(|o| Path::new(o).strip_prefix(from).ok()).map(|rel| to.join(rel).to_string_lossy().into_owned());
        match move_file(&path, &target) {
            Ok(()) => {
                library.rename(&path.to_string_lossy(), &target.to_string_lossy(), original.as_deref());
                moved += 1;
            }
            Err(e) => failed.push(format!("{}: {e}", path.display())),
        }
    }
    (moved, failed)
}

/// The free-space guard (spec storage.limits): recording pauses below the minimum
/// free space and resumes only RESUME_MARGIN above it, so that it does not flap.
#[derive(Default)]
pub struct DiskGuard {
    paused: AtomicBool,
}

impl DiskGuard {
    /// Whether recording should pause (`Some(true)`), resume (`Some(false)`) or
    /// stay as it is (`None`), with `free` bytes free and a minimum of `min`.
    pub fn transition(&self, free: u64, min: u64) -> Option<bool> {
        let paused = self.paused.load(Ordering::SeqCst);
        if !paused && free < min {
            self.paused.store(true, Ordering::SeqCst);
            Some(true)
        } else if paused && free >= min + RESUME_MARGIN {
            self.paused.store(false, Ordering::SeqCst);
            Some(false)
        } else {
            None
        }
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::SeqCst)
    }
}
