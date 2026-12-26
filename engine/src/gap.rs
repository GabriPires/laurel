//! A41 of the stability tests: ends the recording at a gap in the video, as when the PC
//! sleeps (the rule is laurel_engine_core::gap). The late frames wait in a queue of
//! OBS's, repeats of the last picture. A texture encoder's queue is thrown away only when
//! the encoder stops, and the replay buffer and the session share it: neither starts again
//! before both have ended. (A copy encoder's outlives it: obs::settle_late_frames.)
//!
//! An output told to stop goes on until the packet of that moment, behind the whole
//! queue, so the outputs are forced to stop. That is done inside the output's packet
//! callback, right before OBS gives it a packet: it ends at that packet, on the
//! encoder's thread, as OBS itself ends one whose encoder failed. From another thread, the
//! output could have just ended, and OBS's replay buffer would keep the stop for its next
//! start, which would end at its first packet, saying nothing.
//!
//! OBS's sound also goes through all the time asleep, one block after another. A
//! recording started before it is done has no sound for its first frame, so OBS sends it
//! nothing and keeps every block in memory: after a night asleep, gigabytes of them, and
//! an output without video, which ends the engine (A25). With no encoder to feed, the
//! sound takes seconds for a night, and the recording starts again only then.
//!
//! The frame watch (frames.rs) finds the gap, and not the thread that owns the recorder,
//! which may be waiting for an output to end. That thread recovers once both have ended
//! and the sound is back (Recorder::recover): it starts the replay buffer again, and has
//! the app told that the session ended, to start the next one.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use crate::obs::ffi;

/// The milliseconds of video skipped by the gap at which the outputs are being ended; 0
/// without one.
static SKIPPED_MS: AtomicU64 = AtomicU64::new(0);
/// The outputs ended at a gap, and the recorder waits for the sound.
static RECOVERING: AtomicBool = AtomicBool::new(false);
/// Held while an output starts, so that a gap is found before or after it.
static STARTING: Mutex<()> = Mutex::new(());

type Handler = Box<dyn Fn() + Send>;
/// Called, on the frame watch's thread, while the recorder has to recover (see
/// `when_found`).
static FOUND: Mutex<Option<Handler>> = Mutex::new(None);

/// Has `handler` called when a gap is found, and again until the recorder recovered from
/// it, for the thread that owns the recorder to have it recover.
pub fn when_found(handler: impl Fn() + Send + 'static) {
    *FOUND.lock().unwrap() = Some(Box::new(handler));
}

/// One look of the frame watch, with the video skipped by a gap it found, if any: from
/// then on, each output ends at its next packet.
pub fn look(skipped: Option<Duration>) {
    if let Some(skipped) = skipped {
        let _starting = STARTING.lock().unwrap();
        SKIPPED_MS.store((skipped.as_millis() as u64).max(1), Ordering::SeqCst);
    }
    if skipped.is_some() || RECOVERING.load(Ordering::SeqCst) {
        if let Some(handler) = FOUND.lock().unwrap().as_ref() {
            handler();
        }
    }
}

/// Keeps a gap from being found while an output starts, until the guard goes: one that
/// started with the other being ended would get an encoder that is shutting down.
pub fn hold() -> MutexGuard<'static, ()> {
    STARTING.lock().unwrap()
}

/// Whether the outputs are being ended at a gap.
pub fn pending() -> bool {
    SKIPPED_MS.load(Ordering::SeqCst) != 0
}

/// Both outputs ended: how much video the gap skipped. The recorder recovers from here on.
pub fn outputs_ended() -> Duration {
    RECOVERING.store(true, Ordering::SeqCst);
    Duration::from_millis(SKIPPED_MS.swap(0, Ordering::SeqCst))
}

/// The recorder recovered.
pub fn recovered() {
    RECOVERING.store(false, Ordering::SeqCst);
}

/// Ends the output at the packet it is about to get.
///
/// # Safety
/// Only inside a packet callback of `output`, and only if the output has not signaled
/// its stop since it started: OBS calls it for a moment longer.
pub unsafe fn end(output: *mut ffi::obs_output_t) {
    ffi::obs_output_force_stop(output);
}
