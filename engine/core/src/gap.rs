//! A41 of the stability tests: a gap in the video, as when the PC sleeps. OBS renders
//! nothing meanwhile, and once it goes on it counts all that time at once as late
//! frames and has the encoder repeat the last picture for each one of them: after
//! minutes asleep the video stood still for as long as the encoder took to make them
//! all. The engine samples OBS's counters while something records (engine/src/frames.rs)
//! and ends the recording at a gap (engine/src/gap.rs).

use std::time::Duration;

use crate::frames::FrameCounts;

/// Late frames worth this much video, all between two samples, are a gap. The shorter
/// ones, of a busy PC, end nothing (the owner's decision of 2026-12-25).
pub const GAP_SECS: u32 = 10;

/// The watch for gaps, on the samples of OBS's counters.
#[derive(Debug)]
pub struct GapWatch {
    fps: u32,
    last: Option<FrameCounts>,
}

impl GapWatch {
    /// For a video of `fps` frames a second.
    pub fn new(fps: u32) -> GapWatch {
        GapWatch { fps: fps.max(1), last: None }
    }

    /// The next sample, or None when nothing is recording; how much video the gap since
    /// the one before it is worth, when there is one. What was late before the recording
    /// started is not in it, so its first sample only begins the watch, and so does one
    /// with the counters zeroed.
    pub fn sample(&mut self, counts: Option<FrameCounts>) -> Option<Duration> {
        let last = std::mem::replace(&mut self.last, counts);
        let late = counts?.since(last?)?.lagged;
        (late >= GAP_SECS.saturating_mul(self.fps)).then(|| Duration::from_secs_f64(f64::from(late) / f64::from(self.fps)))
    }
}
