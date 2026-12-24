//! What FFmpeg is reading in the library, and what for: a trim, which a delete cannot
//! interrupt (stability tests, finding A3), or the frames of a clip's timeline, which
//! stop between two groups of them when the clip is deleted or restored, or the viewer
//! leaves it (issues #91 and #97). It knows, too, who is about to move or remove each file,
//! so that they go one after the other.

use std::path::Path;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::Duration;

use super::native_path;

/// How long to wait for the group of frames being made, and for who took the file before:
/// six clips of 2560x1440 at the same time take several seconds for each group, and past
/// this FFmpeg is taken for stuck.
const GROUP_WAIT: Duration = Duration::from_secs(15);

/// The clip is being trimmed, and cannot be moved or removed.
pub struct BeingTrimmed;

#[derive(Default)]
pub struct Readings {
    state: Mutex<State>,
    /// A reading ended or is to stop, or a file taken was let go.
    changed: Condvar,
}

#[derive(Default)]
struct State {
    /// In the order they began.
    readings: Vec<Entry>,
    /// The files taken, or to be when their turn comes: the number of each one, and its
    /// key (see [`key`]).
    taken: Vec<(u64, String)>,
    /// The number of the last reading or file taken.
    last: u64,
    /// The viewer's last opening that is over.
    left: u64,
}

struct Entry {
    number: u64,
    key: String,
    purpose: Purpose,
}

enum Purpose {
    Trim,
    /// Asked for in the viewer's `opening`, and stopped by who took the file or not.
    Timeline { opening: u64, stopped: bool },
}

/// A clip or session that FFmpeg reads until this is dropped.
pub struct Reading<'a> {
    readings: &'a Readings,
    number: u64,
}

/// A file about to be moved or removed: no timeline of it begins until this is dropped, and
/// who takes it next waits for that, for [`GROUP_WAIT`] at most.
pub struct Taken<'a> {
    readings: &'a Readings,
    number: u64,
}

/// The same for a path in any case and with either slash, as Windows takes them.
fn key(path: &Path) -> String {
    native_path(&path.to_string_lossy()).to_lowercase()
}

impl State {
    fn begin(&mut self, key: String, purpose: Purpose) -> u64 {
        self.last += 1;
        self.readings.push(Entry { number: self.last, key, purpose });
        self.last
    }

    fn take(&mut self, key: String) -> u64 {
        self.last += 1;
        self.taken.push((self.last, key));
        self.last
    }

    /// Whether the file is taken, or to be, by who asked before the number `number`.
    fn is_taken_before(&self, key: &str, number: u64) -> bool {
        self.taken.iter().any(|(asked, file)| file == key && *asked < number)
    }

    fn is_trimmed(&self, key: &str) -> bool {
        self.readings.iter().any(|reading| reading.key == key && matches!(reading.purpose, Purpose::Trim))
    }

    /// Whether a timeline of the clip that began before the reading `number` goes on.
    fn has_timeline_before(&self, key: &str, number: u64) -> bool {
        self.readings.iter().any(|reading| reading.key == key && reading.number < number && matches!(reading.purpose, Purpose::Timeline { .. }))
    }

    fn is_stopped(&self, number: u64) -> bool {
        let reading = self.readings.iter().find(|reading| reading.number == number);
        reading.is_some_and(|reading| matches!(reading.purpose, Purpose::Timeline { opening, stopped } if stopped || opening <= self.left))
    }
}

impl Readings {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    /// Waits, for [`GROUP_WAIT`] at most, while `busy`.
    fn wait_while<'a>(&self, state: MutexGuard<'a, State>, busy: impl Fn(&State) -> bool) -> MutexGuard<'a, State> {
        self.changed.wait_timeout_while(state, GROUP_WAIT, |state| busy(state)).unwrap().0
    }

    /// Whether FFmpeg is reading `path`, for a trim or its timeline.
    pub fn is_open(&self, path: &Path) -> bool {
        let key = key(path);
        self.state().readings.iter().any(|reading| reading.key == key)
    }

    pub fn trim(&self, path: &Path) -> Reading<'_> {
        Reading { readings: self, number: self.state().begin(key(path), Purpose::Trim) }
    }

    /// The timeline of `path`, asked for in the viewer's `opening`. One at a time for each
    /// clip, so that the next one finds the frames of the one before: this returns when it
    /// is its turn (past [`GROUP_WAIT`], it does not wait for one that is stuck) or when it
    /// is to stop, which [`Reading::is_stopped`] tells before each group of frames.
    pub fn timeline(&self, path: &Path, opening: u64) -> Reading<'_> {
        let key = key(path);
        let mut state = self.state();
        let stopped = state.is_taken_before(&key, u64::MAX);
        let number = state.begin(key.clone(), Purpose::Timeline { opening, stopped });
        drop(self.wait_while(state, |state| !state.is_stopped(number) && state.has_timeline_before(&key, number)));
        Reading { readings: self, number }
    }

    /// Stops the timelines asked for up to the viewer's `opening`. A number, and not the
    /// clip: the viewer can be back on it, and its calls arrive in any order.
    pub fn leave(&self, opening: u64) {
        let mut state = self.state();
        state.left = state.left.max(opening);
        self.changed.notify_all();
    }

    /// Stops the timelines of `path`, which is about to be moved or removed, and waits for
    /// the frames being made, and for who took the file before: what the caller knew of it
    /// can have changed. Past [`GROUP_WAIT`], the file is left to whoever has it open. No
    /// timeline begins until the result is dropped. A trim goes on, and refuses this.
    pub fn let_go(&self, path: &Path) -> Result<Taken<'_>, BeingTrimmed> {
        let key = key(path);
        let mut state = self.state();
        if state.is_trimmed(&key) {
            return Err(BeingTrimmed);
        }
        for reading in state.readings.iter_mut().filter(|reading| reading.key == key) {
            if let Purpose::Timeline { stopped, .. } = &mut reading.purpose {
                *stopped = true;
            }
        }
        let number = state.take(key.clone());
        let taken = Taken { readings: self, number };
        self.changed.notify_all();
        let state = self.wait_while(state, |state| state.has_timeline_before(&key, u64::MAX) || state.is_taken_before(&key, number));
        // One that began during the wait.
        let trimmed = state.is_trimmed(&key);
        drop(state);
        if trimmed { Err(BeingTrimmed) } else { Ok(taken) }
    }
}

impl Reading<'_> {
    pub fn is_stopped(&self) -> bool {
        self.readings.state().is_stopped(self.number)
    }
}

impl Drop for Reading<'_> {
    fn drop(&mut self) {
        self.readings.state().readings.retain(|reading| reading.number != self.number);
        self.readings.changed.notify_all();
    }
}

impl Drop for Taken<'_> {
    fn drop(&mut self) {
        self.readings.state().taken.retain(|(number, _)| *number != self.number);
        self.readings.changed.notify_all();
    }
}
