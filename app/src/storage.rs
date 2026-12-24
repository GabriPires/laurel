//! Capture folder, file names and space limits (specs storage.location,
//! storage.limits): where clips, screenshots and sessions go (the user's folder, else
//! Videos\Laurel), with the rules of laurel_app_core::storage given the settings,
//! Windows' clock and free space, and the app's log.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};

use laurel_app_core::library::Space;
use laurel_app_core::storage::{self, DiskGuard, SizeLimits, GB};
pub use laurel_app_core::storage::{check_writable, move_items, unique};

use crate::detect::Detector;
use crate::library::{Dirs, Library};
use crate::log::log;
use crate::settings::Store;
use crate::win;

pub struct Storage {
    store: Arc<Store>,
    /// A fixed capture folder that ignores the settings (the self-test uses one,
    /// so it never writes into the user's folder).
    override_folder: Option<PathBuf>,
    guard: DiskGuard,
    limits: SizeLimits,
}

/// Applies the size limits (spec storage.limits), with the sessions still being written,
/// and tells the windows what left.
pub fn enforce_limits(app: &AppHandle) {
    let storage = app.state::<Arc<Storage>>();
    let open_sessions = app.state::<Arc<Detector>>().open_sessions();
    let removed = storage.limits.enforce(&app.state::<Arc<Library>>(), &storage.store.get(), &open_sessions, &crate::log::line);
    if !removed.is_empty() {
        log!("storage limit: removed {removed:?}");
        let _ = app.emit("storage-pruned", json!({ "paths": removed }));
        tell_library_changed(app);
    }
}

/// The room the library takes and the drive has, for the windows.
pub fn state(app: &AppHandle) -> Value {
    app.state::<Arc<Storage>>().state(&app.state::<Arc<Library>>(), &app.state::<Arc<Detector>>().open_sessions())
}

/// Tells the windows of [`state`].
pub fn tell_state(app: &AppHandle) {
    let _ = app.emit("storage-state", state(app));
}

/// Tells the windows that the library and the room it takes changed.
pub fn tell_library_changed(app: &AppHandle) {
    let _ = app.emit("library-changed", Value::Null);
    tell_state(app);
}

impl Storage {
    pub fn new(store: Arc<Store>, override_folder: Option<PathBuf>) -> Storage {
        Storage { store, override_folder, guard: DiskGuard::default(), limits: SizeLimits::default() }
    }

    /// The capture folder: the user's choice, else Videos\Laurel.
    pub fn folder(&self) -> PathBuf {
        if let Some(folder) = &self.override_folder {
            return folder.clone();
        }
        let folder = self.store.get().folder;
        if !folder.is_empty() {
            return PathBuf::from(folder);
        }
        win::videos_folder().unwrap_or_else(|| PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join("Videos")).join("Laurel")
    }

    /// Its folders of clips, screenshots and sessions.
    pub fn dirs(&self) -> Dirs {
        Dirs::of(&self.folder())
    }

    /// Renames a file the engine just saved after the naming pattern (fields
    /// {game}, {date}, {time}) and moves the engine's thumbnail along. Returns the
    /// new path; on failure the file keeps its engine name.
    pub fn apply_naming(&self, saved: &str, game: Option<&str>, thumbs_dir: &Path) -> String {
        self.apply_naming_with(saved, game, None, thumbs_dir)
    }

    /// Same as apply_naming, with ` - <extra>` after the pattern (an automatic clip's
    /// achievement, autoclip.steam-achievements).
    pub fn apply_naming_with(&self, saved: &str, game: Option<&str>, extra: Option<&str>, thumbs_dir: &Path) -> String {
        storage::apply_naming(saved, &self.store.get().naming, game, extra, thumbs_dir, &win::date_time, &crate::log::line)
    }

    /// Free bytes on the capture drive and the configured minimum.
    pub fn free_space(&self) -> (Option<u64>, u64) {
        let folder = self.folder();
        let probe = if folder.exists() { folder } else { folder.parent().map(Path::to_path_buf).unwrap_or(folder) };
        (win::free_bytes(&probe), self.min_free())
    }

    /// The free bytes that the player wants left on the drive.
    pub fn min_free(&self) -> u64 {
        self.store.get().min_free_gb as u64 * GB
    }

    /// Whether recording should pause (`Some(true)`), resume (`Some(false)`) or
    /// stay as it is (`None`), with hysteresis so it does not flap.
    pub fn disk_transition(&self) -> Option<bool> {
        let (Some(free), min) = self.free_space() else { return None };
        self.guard.transition(free, min)
    }

    pub fn is_paused(&self) -> bool {
        self.guard.is_paused()
    }

    fn state(&self, library: &Library, open_sessions: &[String]) -> Value {
        let (free, min) = self.free_space();
        let (clips, clips_bytes) = library.deleted_size(Space::Clips);
        let (sessions, sessions_bytes) = library.deleted_size(Space::Sessions);
        json!({
            "folder": self.folder(),
            // Of the clips and screenshots, which have a size limit, and of the sessions,
            // which have another one.
            "clipsBytes": library.total_size(Space::Clips),
            "sessionsBytes": storage::sessions_size(library, open_sessions),
            "deletedCount": clips + sessions,
            "deletedBytes": clips_bytes + sessions_bytes,
            "deletedSessions": { "count": sessions, "bytes": sessions_bytes },
            "freeBytes": free,
            "minFreeBytes": min,
            "pausedForDisk": self.is_paused(),
        })
    }
}
