//! A25 of the stability tests: with no video frame encoded, libobs keeps every audio
//! encoder's input without limit and an output's stop never ends; the engine ran out
//! of memory hours later. The engine asks its outputs (the replay buffer and the
//! session) for their video frames at each poll of its health watch
//! (engine/src/health.rs); one that runs with no new frame for `STALL_POLLS` polls has
//! stalled, whatever the cause and whatever the others do.

/// Polls without a new video frame before an output that runs has stalled; the health
/// watch polls every 2 s, so 20 s. A healthy one gets about one frame per output frame.
const STALL_POLLS: u32 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stalled {
    /// Which of the outputs, by its place in the poll.
    pub output: usize,
    pub polls: u32,
    /// The video frames it got since it started.
    pub frames: i32,
}

#[derive(Debug, Default)]
pub struct StallWatch {
    /// For each output that runs, its frames and the polls since it got one.
    seen: Vec<Option<(i32, u32)>>,
}

impl StallWatch {
    /// One poll: for each output, always in the same order, the video frames it got
    /// since it started, or None while it does not run.
    pub fn poll(&mut self, outputs: &[Option<i32>]) -> Option<Stalled> {
        self.seen.resize(outputs.len(), None);
        for (seen, now) in self.seen.iter_mut().zip(outputs) {
            *seen = now.map(|frames| match *seen {
                Some((before, still)) if before == frames => (frames, still + 1),
                _ => (frames, 0),
            });
        }
        self.seen.iter().enumerate().find_map(|(output, seen)| {
            let (frames, polls) = (*seen)?;
            (polls >= STALL_POLLS).then_some(Stalled { output, polls, frames })
        })
    }
}
