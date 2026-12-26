//! A37 of the stability tests: in package 10, Minecraft on a laptop that encodes
//! with the copy encoder (A28) had stretches in which the encoder skipped 40.1% to
//! 95.4% of the frames, and engine.log showed it only in OBS's summary when the
//! recording stopped. While the replay buffer or a session records, a thread samples
//! OBS's frame counters every 2 s and writes a line for each minute in which the encoder
//! skipped more than 5% of the frames, and one for the first minute back at 5% or
//! less (the rule is laurel_engine_core::frames), with what the recorder records
//! and the encoder. A normal run of the engine writes none.
//!
//! The same thread looks for gaps in the video (A41, gap.rs), more often: until one is
//! found the encoder goes on repeating the last picture, several times faster than it
//! would show, and that still picture goes in the file.

use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use laurel_engine_core::frames::{Minute, Report, Sample, SkipWatch, SKIPPED_ABOVE_PERCENT};
use laurel_engine_core::gap::GapWatch;

use crate::gap;
use crate::obs::{self, WatchedOutput};

/// How often the watch samples the counters, for a gap.
const POLL: Duration = Duration::from_millis(250);
/// And for the skipped frames: at one of this many samples (2 s).
const SKIP_POLLS: u32 = 8;

enum Control {
    /// An output started: its recording is watched from here on.
    Started,
    Stop,
}

pub struct Watch {
    /// What the recorder records and with which encoder, for the lines.
    description: Arc<Mutex<String>>,
    control: Sender<Control>,
    thread: Option<JoinHandle<()>>,
}

/// Starts the watch on the recorder's `outputs`, with a video of `fps` frames a second:
/// it records while any of them runs. They share the encoder, whose counters OBS zeroes
/// when the first of them starts.
pub fn start(outputs: Vec<WatchedOutput>, fps: u32) -> Watch {
    let description = Arc::new(Mutex::new(String::new()));
    let (control, orders) = channel();
    let recorded = description.clone();
    let thread = std::thread::Builder::new()
        .name("laurel: frame watch".into())
        .spawn(move || {
            let (mut watch, mut gaps, mut polls) = (SkipWatch::default(), GapWatch::new(fps), 0);
            loop {
                match orders.recv_timeout(POLL) {
                    Err(RecvTimeoutError::Timeout) => polls += 1,
                    Ok(Control::Started) => {}
                    Ok(Control::Stop) | Err(RecvTimeoutError::Disconnected) => return,
                }
                let counts = outputs.iter().any(|output| output.frames().is_some()).then(obs::frame_counts);
                gap::look(gaps.sample(counts));
                if polls < SKIP_POLLS {
                    continue;
                }
                polls = 0;
                let recorded = recorded.lock().unwrap().clone();
                let sample = counts.map(|counts| Sample { counts, recorded: &recorded });
                if let Some(report) = watch.sample(Instant::now(), sample) {
                    log!("[laurel] frames: {}; recording {recorded}", report_text(&report));
                }
            }
        })
        .map_err(|e| log!("[laurel] no thread for the frame watch: {e}"))
        .ok();
    Watch { description, control, thread }
}

fn report_text(report: &Report) -> String {
    let numbers = |m: &Minute| {
        format!(
            "{} of {} frames skipped by the encoder ({:.1}%) in the last {:.0} s, {} lagged by rendering",
            m.frames.skipped,
            m.frames.total,
            m.skipped_percent(),
            m.length.as_secs_f64(),
            m.frames.lagged
        )
    };
    match report {
        Report::Skipping(minute) => numbers(minute),
        Report::Recovered(minute) => format!("back at {SKIPPED_ABOVE_PERCENT}% or less, {}", numbers(minute)),
    }
}

impl Watch {
    /// What the recorder records now and with which encoder.
    pub fn set_description(&self, description: String) {
        *self.description.lock().unwrap() = description;
    }

    /// An output started: a gap right after it counts too.
    pub fn output_started(&self) {
        let _ = self.control.send(Control::Started);
    }

    /// Ends the watch thread.
    pub fn stop(mut self) {
        let _ = self.control.send(Control::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
