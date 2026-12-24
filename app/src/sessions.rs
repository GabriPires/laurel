//! The app's side of the sessions (spec record.full-session): where their files go,
//! and what is done, in order, when the engine says that one ended, that it is ready or
//! that it failed for good. The rules are laurel_app_core::detect's (which games have a session) and
//! laurel_app_core::sessions' (what becomes of it).
//!
//! An engine that ends in order tells the end of its session before the next engine is
//! ready, and the detector takes a session whose end was not told for one the engine
//! left behind. So both go through one queue, off the thread that reads the engine's
//! answers, which the detector waits for.
//!
//! The sessions that were interrupted are recovered by another thread
//! ([`SessionRecovery`]), with laurel_app_core::recovery's rules.

use std::path::Path;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use laurel_app_core::detect::NewSessionFile;
use laurel_app_core::recovery::{recover, remove_unfinished_copies, Next, NotRecovered, Recovered, Recovery};
use laurel_app_core::sessions::keep_or_discard;
use laurel_app_core::storage::session_path;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager};

use crate::detect::Detector;
use crate::i18n::t;
use crate::library::Library;
use crate::log::log;
use crate::overlay::Notifier;
use crate::settings::Store;
use crate::storage::{self, Storage};
use crate::win;

/// How long Laurel waits, when it closes, for the last session to be in the library:
/// a second at most, unless the capture folder has just changed to another drive. A
/// session still on its way there by then stays in the old folder.
const CLOSE_WAIT: Duration = Duration::from_secs(20);

/// The files of the sessions, in the capture folder's Sessions, with the player's
/// naming pattern. The library waits for the session from here on, and drops what it has
/// of an earlier file with the name, which is gone: a new session begins with no markers.
/// With the folder out of reach (its drive is away), the file may still be there, and
/// nothing is dropped.
pub fn new_file(app: AppHandle, storage: Arc<Storage>, store: Arc<Store>) -> NewSessionFile {
    Box::new(move |game| {
        let folder = storage.dirs().sessions;
        let reached = std::fs::create_dir_all(&folder);
        if let Err(e) = &reached {
            log!("session: cannot create {}: {e}", folder.display()); // the engine will refuse the file
        }
        let path = session_path(&folder, &store.get().naming, game, &win::date_time).to_string_lossy().into_owned();
        // Managed before the detector starts to look for games (main's setup).
        if let (Ok(()), Some(library)) = (reached, app.try_state::<Arc<Library>>()) {
            if let Err(e) = library.begin_session(&path, game) {
                log!("session: {path} would not be recovered after a crash: {e}");
            }
        }
        path
    })
}

enum Event {
    Ready,
    Failed,
    /// The engine's "session" notification.
    Ended(Value),
}

/// The engine's events that change the sessions, handled one at a time.
pub struct EngineEvents {
    queue: Mutex<Sender<Event>>,
    /// Sessions told to have ended that are not yet in the library, or discarded.
    open: Arc<(Mutex<usize>, Condvar)>,
}

impl EngineEvents {
    pub fn start(app: AppHandle) -> EngineEvents {
        let (queue, events) = channel();
        let open = Arc::new((Mutex::new(0), Condvar::new()));
        let done = open.clone();
        std::thread::Builder::new()
            .name("engine-events".into())
            .spawn(move || {
                for event in events {
                    match event {
                        Event::Ready => {
                            app.state::<Arc<Detector>>().engine_ready();
                            app.state::<SessionRecovery>().look();
                        }
                        Event::Failed => {
                            app.state::<Arc<Detector>>().engine_failed();
                            app.state::<SessionRecovery>().look();
                        }
                        Event::Ended(session) => {
                            let (path, error) = (session["path"].as_str().unwrap_or_default().to_string(), session["error"].as_str());
                            let game = app.state::<Arc<Detector>>().session_ended(&path, error);
                            // Another thread: a file can take minutes to reach another drive.
                            let (app, done) = (app.clone(), done.clone());
                            let recorded_ms = session["recordedMs"].as_u64().unwrap_or_default();
                            std::thread::spawn(move || {
                                keep(&app, &path, recorded_ms, game.as_deref());
                                *done.0.lock().unwrap() -= 1;
                                done.1.notify_all();
                            });
                        }
                    }
                }
            })
            .unwrap();
        EngineEvents { queue: Mutex::new(queue), open }
    }

    /// The engine (re)started.
    pub fn ready(&self) {
        let _ = self.queue.lock().unwrap().send(Event::Ready);
    }

    /// The engine failed too many times and is not started again by itself.
    pub fn failed(&self) {
        let _ = self.queue.lock().unwrap().send(Event::Failed);
    }

    /// The engine told that a session ended, with its file complete.
    pub fn session_ended(&self, session: Value) {
        *self.open.0.lock().unwrap() += 1;
        let _ = self.queue.lock().unwrap().send(Event::Ended(session));
    }

    /// Whether no session that ended is still on its way to the library.
    fn all_settled(&self) -> bool {
        *self.open.0.lock().unwrap() == 0
    }

    /// Waits, once the engine ended, for its session to be in the library.
    pub fn finish(&self) {
        let (open, signal) = &*self.open;
        let (_open, waited) = signal.wait_timeout_while(open.lock().unwrap(), CLOSE_WAIT, |n| *n > 0).unwrap();
        if waited.timed_out() {
            log!("session: not in the library {} s after its end; it stays where it was recorded", CLOSE_WAIT.as_secs());
        }
    }
}

fn keep(app: &AppHandle, path: &str, recorded_ms: u64, game: Option<&str>) {
    match keep_or_discard(&app.state::<Arc<Library>>(), path, recorded_ms, game, &crate::log::line) {
        Ok(Some(item)) => tell_kept(app, item),
        Ok(None) => {}
        Err(file) => tell_left_out(app, &file),
    }
}

/// A session is in the library, as `item`.
fn tell_kept(app: &AppHandle, item: Value) {
    let _ = app.emit("library-changed", item);
    storage::tell_state(app);
    storage::enforce_limits(app);
}

/// Shown even with notices over games off, which would leave only a sound: it is told once,
/// and the player would not know where the session is.
fn tell_left_out(app: &AppHandle, file: &Path) {
    app.state::<Notifier>().notify_critical(&t!("The session is not in the library"), &t!("Laurel could not put it there. The file is {path}", path = file.display()));
}

/// How long after its start Laurel looks for interrupted sessions: one that was killed can
/// have left its engine still completing the file.
const AFTER_START: Duration = Duration::from_secs(10);
/// How often it looks again whether the game was closed.
const LOOK_AGAIN: Duration = Duration::from_secs(5);

/// The thread that recovers the sessions that were interrupted.
pub struct SessionRecovery(Mutex<Sender<()>>);

impl SessionRecovery {
    /// Starts with those an earlier run of Laurel left. To be called before the engine
    /// starts.
    pub fn start(app: AppHandle) -> SessionRecovery {
        let (look, asked) = channel();
        let _ = look.send(());
        std::thread::Builder::new()
            .name("session-recovery".into())
            .spawn(move || {
                remove_unfinished_copies(&app.state::<Arc<Library>>(), &crate::log::line);
                std::thread::sleep(AFTER_START);
                let mut recovery = Recovery::default();
                for () in asked {
                    recover_all(&app, &mut recovery);
                }
            })
            .unwrap();
        SessionRecovery(Mutex::new(look))
    }

    /// The engine started again, or will not: it may have died during a session.
    pub fn look(&self) {
        let _ = self.0.lock().unwrap().send(());
    }
}

/// Recovers what there is to recover, each time no game is open.
fn recover_all(app: &AppHandle, recovery: &mut Recovery) {
    let library = app.state::<Arc<Library>>();
    let idle = || app.state::<Arc<Detector>>().idle() && app.state::<EngineEvents>().all_settled();
    loop {
        let session = match recovery.next(&library, &idle) {
            Next::Nothing => return,
            Next::NotNow => {
                std::thread::sleep(LOOK_AGAIN);
                continue;
            }
            Next::Session(session) => session,
        };
        // Shown for the reason tell_left_out says.
        let not_recovered = |detail: String| app.state::<Notifier>().notify_critical(&t!("An interrupted session was not recovered"), &detail);
        match recover(&library, &session, &win::free_bytes, app.state::<Arc<Storage>>().min_free(), &crate::log::line) {
            Ok(Some(Recovered { item, damaged })) => {
                tell_kept(app, item);
                if let Some(file) = damaged {
                    app.state::<Notifier>().notify_critical(&t!("Part of an interrupted session was not recovered"), &t!("The rest of its file is damaged. Laurel kept the whole file: {path}", path = file.display()));
                }
            }
            Ok(None) | Err(NotRecovered::Later) => {}
            Err(NotRecovered::NoRoom(file)) => not_recovered(t!("There is no room for its copy, and Laurel tries again when it next starts. The file is {path}", path = file.display())),
            Err(NotRecovered::Damaged(file)) => not_recovered(t!("Part of its file is damaged: {path}", path = file.display())),
            Err(NotRecovered::Failed(file)) => not_recovered(t!("Laurel could not copy it, and tries again when it next starts. The file is {path}", path = file.display())),
            Err(NotRecovered::LeftOut(file)) => tell_left_out(app, &file),
        }
    }
}
