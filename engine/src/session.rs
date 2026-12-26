//! The recording of a whole session to one MP4 file (spec record.full-session), with
//! OBS's MP4 output (`mp4_output`, in the obs-outputs plugin) and the encoders of the
//! replay buffer. The file is fragmented while it is written, so an engine that ends
//! in the middle leaves the video up to the last second or two; when the session
//! ends, the output turns it into an ordinary MP4 (its "soft remux").
//!
//! OBS tells what happens in pieces, from the encoder's thread and from the file
//! writer's: this module passes them to laurel_engine_core::session, measures how long
//! the session has recorded, and tells the app when the file is complete ("session").

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use laurel_engine_core::obs_lines::{SessionLine, SESSION_OUTPUT};
use laurel_engine_core::session::{End, Phase, SessionWatch, StartRequest};
use serde_json::{json, Value};

use crate::gap;
use crate::obs::{ffi, note_stop_signal, uptime_ns, Data, Encoder, Output, WatchedOutput};

/// What OBS's threads share with the recorder.
#[derive(Default)]
struct Shared {
    watch: Mutex<SessionWatch>,
    /// When the first and the last video frame in the file were rendered, on OBS's
    /// clock (os_gettime_ns); 0 before the first one.
    first_frame: AtomicU64,
    last_frame: AtomicU64,
    /// The app's notification about a session that ended at a gap (A41), until the
    /// recorder can start the next one, which the app asks for as soon as it is told.
    held: Mutex<Option<Value>>,
}

/// The session's output being followed, for the lines OBS logs about its file.
static FOLLOWED: Mutex<Option<Arc<Shared>>> = Mutex::new(None);

type EndHandler = Box<dyn Fn() + Send>;
/// Called, on one of OBS's threads, after a session ended (see `when_ended`).
static ENDED: Mutex<Option<EndHandler>> = Mutex::new(None);

/// Has `handler` called each time a session ends, once its file is complete, so that
/// the thread that owns the recorder can settle what follows the recording.
pub fn when_ended(handler: impl Fn() + Send + 'static) {
    *ENDED.lock().unwrap() = Some(Box::new(handler));
}

impl Shared {
    /// Milliseconds of video in the file: up to now while it records, and up to its
    /// last frame when it is ending.
    fn recorded_ms(&self, phase: Phase) -> u64 {
        let first = self.first_frame.load(Ordering::Relaxed);
        let last = match phase {
            _ if first == 0 => 0,
            Phase::Recording => uptime_ns(),
            Phase::Stopping => self.last_frame.load(Ordering::Relaxed),
        };
        last.saturating_sub(first) / 1_000_000
    }
}

/// The output that records sessions, one at a time, all through the engine's life.
pub struct SessionOutput {
    /// None only while it is dropped.
    output: Option<Output>,
    shared: Arc<Shared>,
}

impl SessionOutput {
    /// The output with its audio encoders, one per track, and without the video one.
    pub fn new(audio_encoders: &[Encoder]) -> Result<SessionOutput, String> {
        let output = Output::new("mp4_output", SESSION_OUTPUT, &Data::new())?;
        for (track, encoder) in audio_encoders.iter().enumerate() {
            output.set_audio_encoder(encoder, track);
        }
        let shared = Arc::new(Shared::default());
        let param = Arc::as_ptr(&shared).cast_mut().cast();
        output.connect("stop", on_stopped, param);
        output.add_packet_callback(on_packet, param);
        *FOLLOWED.lock().unwrap() = Some(shared.clone());
        Ok(SessionOutput { output: Some(output), shared })
    }

    pub fn output(&self) -> &Output {
        self.output.as_ref().expect("the output goes only when the session is dropped")
    }

    /// The output for the threads that watch it. While it only completes its file, it
    /// has no frames to wait for (A25).
    pub fn watched(&self) -> WatchedOutput {
        let shared = self.shared.clone();
        self.output().watched("session", move || shared.watch.lock().unwrap().completes_its_file())
    }

    /// Whether a session is being recorded and was not told to stop, nor stopped by
    /// OBS.
    pub fn records(&self) -> bool {
        matches!(self.shared.watch.lock().unwrap().current(), Some((_, Phase::Recording)))
    }

    /// Whether a request to record to `path` has something to start; an error when
    /// another session is being recorded.
    pub fn wants_start(&self, path: &Path) -> Result<bool, String> {
        match self.shared.watch.lock().unwrap().start_request(&path.display().to_string()) {
            StartRequest::Start => Ok(true),
            StartRequest::AlreadyRecording => Ok(false),
            StartRequest::Refused(why) => Err(why),
        }
    }

    /// Waits until a session that is ending has ended, with its file complete. When an
    /// encoder fails, OBS stops the output on another thread than the one that
    /// completes the file, so the output's end alone does not tell.
    pub fn settle(&self) {
        while self.shared.watch.lock().unwrap().current().is_some() {
            std::thread::sleep(crate::obs::SETTLE_POLL);
        }
        self.output().settle();
    }

    /// Starts to record to the file, which exists and is empty (see NewFile).
    pub fn start(&self, file: &NewFile) -> Result<(), String> {
        let path = file.path.display().to_string();
        self.output().update(&Data::new().str("path", &path));
        self.shared.first_frame.store(0, Ordering::Relaxed);
        self.shared.last_frame.store(0, Ordering::Relaxed);
        self.shared.watch.lock().unwrap().starting(&path);
        self.output().start().map_err(|message| {
            let why = self.shared.watch.lock().unwrap().not_started(&message.unwrap_or_default());
            format!("{path}: {why}")
        })
    }

    /// Tells the session to stop: it ends a moment later, when its file is complete.
    pub fn stop(&self) {
        self.shared.watch.lock().unwrap().told_to_stop();
        self.output().stop();
    }

    /// Tells the app of the session that ended at a gap (A41), if one did.
    pub fn tell_gap(&self) {
        if let Some(told) = self.shared.held.lock().unwrap().take() {
            crate::rpc::notify("session", told);
        }
    }

    /// The session for the app's `status`: `{ "path", "state": "recording" |
    /// "stopping", "recordedMs" }`, or null.
    pub fn json(&self) -> Value {
        let watch = self.shared.watch.lock().unwrap();
        watch.current().map_or(Value::Null, |(path, phase)| {
            let state = if phase == Phase::Recording { "recording" } else { "stopping" };
            json!({ "path": path, "state": state, "recordedMs": self.shared.recorded_ms(phase) })
        })
    }
}

impl Drop for SessionOutput {
    fn drop(&mut self) {
        // The end of the session comes first, so that the app is told of it, and the
        // output before what its callbacks point to.
        self.settle();
        self.tell_gap();
        self.output = None;
        *FOLLOWED.lock().unwrap() = None;
    }
}

/// The file of a session about to start. It must not exist, since OBS would write over
/// it, and creating it here gives Windows' reason when it cannot be written, which OBS
/// does not. Unless kept, it goes away again.
pub struct NewFile {
    path: PathBuf,
    kept: bool,
}

impl NewFile {
    pub fn create(path: &Path) -> Result<NewFile, String> {
        let error = |e: std::io::Error| format!("{}: {e}", path.display());
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(error)?;
        }
        std::fs::File::create_new(path).map_err(error)?;
        Ok(NewFile { path: path.to_path_buf(), kept: false })
    }

    pub fn keep(mut self) {
        self.kept = true;
    }
}

impl Drop for NewFile {
    fn drop(&mut self) {
        if !self.kept {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// Each packet, right before the output gets it, on the encoder's thread. Only video
/// packets have times. At a gap (A41) the output ends here, without this packet.
unsafe extern "C" fn on_packet(output: *mut ffi::obs_output_t, _packet: *mut c_void, time: *mut ffi::encoder_packet_time, param: *mut c_void) {
    let shared = &*(param as *const Shared);
    if gap::pending() && shared.watch.lock().unwrap().end_at_gap() {
        gap::end(output);
        return;
    }
    let Some(time) = time.as_ref() else { return };
    let _ = shared.first_frame.compare_exchange(0, time.cts, Ordering::Relaxed, Ordering::Relaxed);
    // B-frames come after the frame they are shown before.
    shared.last_frame.fetch_max(time.cts, Ordering::Relaxed);
}

/// The output's "stop" signal: OBS stops it, asked or not.
unsafe extern "C" fn on_stopped(param: *mut c_void, cd: *mut ffi::calldata_t) {
    let (code, message) = note_stop_signal(cd);
    let shared = &*(param as *const Shared);
    shared.watch.lock().unwrap().output_stopped(code, &message);
}

/// Why a write of the file of the session being recorded failed, if one did.
pub fn write_error() -> Option<String> {
    let shared = FOLLOWED.lock().unwrap().clone()?;
    let watch = shared.watch.lock().unwrap();
    watch.write_error().map(str::to_string)
}

/// A line OBS logged about the session's file, on the thread that logged it.
pub fn on_line(line: &SessionLine) {
    let Some(shared) = FOLLOWED.lock().unwrap().clone() else { return };
    let mut watch = shared.watch.lock().unwrap();
    let Some(ended) = watch.line(line) else { return };
    let recorded = shared.recorded_ms(Phase::Stopping);
    let secs = recorded as f64 / 1000.0;
    let (error, reason) = match &ended.end {
        End::Complete => (None, None),
        End::Failed(why) => (Some(why), None),
        End::Gap => (None, Some("gap")),
    };
    let told = json!({ "state": "ended", "path": ended.path, "recordedMs": recorded, "error": error, "reason": reason });
    if ended.end == End::Gap {
        // Before the watch says that the session ended, which the recorder waits for.
        *shared.held.lock().unwrap() = Some(told);
        drop(watch);
        log!("[laurel] session ended by a gap in the video: {secs:.1} s in {}", ended.path);
    } else {
        drop(watch);
        match error {
            None => log!("[laurel] session ended: {secs:.1} s in {}", ended.path),
            Some(error) => log!("[laurel] session ended by an error after {secs:.1} s: {error} ({})", ended.path),
        }
        crate::rpc::notify("session", told);
    }
    if let Some(handler) = ENDED.lock().unwrap().as_ref() {
        handler();
    }
}
