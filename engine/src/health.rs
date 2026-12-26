//! A24 and A25 of the stability tests, and issue #59: the engine watches its own health and, when
//! it can no longer record, ends so that the app starts a new engine.
//!
//! A24: the libobs graphics device (Direct3D 11) can be lost: DXGI_ERROR_DEVICE_REMOVED
//! after a GPU driver is installed or updated, a GPU reset or removal. libobs
//! rebuilds the device only when Present on a swap chain fails, and the engine,
//! which has no display, never presents; on a friend's laptop the device stayed lost
//! for hours, and neither the game nor its window could be captured. A new engine
//! process gets a new device.
//!
//! A25: with no video frame encoded, libobs keeps every audio encoder's input without
//! limit (obs-encoder.c buffer_audio) and the replay buffer's stop waits for a packet
//! that never comes, so the output stays active; the engine ran out of memory hours
//! later. The watch ends the engine once an output that runs, the replay buffer or
//! the session, has gone 20 s without a new video frame, whatever the cause (the rule
//! is laurel_engine_core::stall). For a session it can also be the disk: OBS holds up
//! to 256 MB for a file that does not take them, and then holds the encoder. A session
//! whose output stopped is not watched while the rest of the file is written.
//!
//! Issue #59: an encoder that fails in the middle of a recording is not started again.
//! OBS stops a texture encoder on the thread that encodes, which then waits forever for
//! itself (stop_gpu_encode in obs.c), and every output that starts later waits too; any
//! encoder's failure also leaves the outputs that were not running with a stop that
//! ends their next start. The engine ends at once, and the app starts another.
//!
//! Also, after a driver install the high-performance GPU may come back after the
//! engine started on the other one (A13): while nothing is recorded, the engine
//! ends when the automatic choice of GPU (gpu.rs) is the high-performance GPU
//! and not its own, at two checks in a row (so a failed query cannot restart
//! engines one after another).
//!
//! Every 2 s the watch thread checks the device, and the outputs; OBS's own "Device
//! Removed Reason" line, the shared-texture watch (recorder.rs) and an encoder's
//! failure wake it at once.
//! On a problem it logs why, tells the app ("unhealthy"), and hands the problem to
//! the main thread, which shuts libobs down in order (releasing a game's hook) and
//! exits with the problem's code. A shutdown that hangs (the destroy of a stuck
//! output waits for its stop forever) is cut short after 10 s.

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::thread::JoinHandle;
use std::time::Duration;

use laurel_engine_core::stall::StallWatch;
use serde_json::json;
use windows::core::Interface;
use windows::Win32::Graphics::Direct3D11::ID3D11Device;

use crate::gpu;
use crate::obs::{ffi, WatchedOutput};

/// Exit codes the app names (app/src/engine.rs describe_exit).
pub const EXIT_DEVICE_LOST: i32 = 60;
pub const EXIT_STALLED: i32 = 61;
pub const EXIT_GPU_CHANGED: i32 = 62;
pub const EXIT_ENCODER_FAILED: i32 = 63;

const POLL: Duration = Duration::from_secs(2);
/// Polls between two checks of the GPU choice (30 s), while not recording.
const GPU_POLLS: u32 = 15;
/// How long the main thread gets to shut down in order after a problem.
const FORCE_EXIT_AFTER: Duration = Duration::from_secs(10);

const DXGI_ERROR_DEVICE_REMOVED: u32 = 0x887A_0005;

/// Why the engine has to end, and its exit code.
#[derive(Clone, Debug)]
pub struct Problem {
    pub code: i32,
    pub reason: String,
}

/// Test hooks (the "simulateHealth" request and the `simulate` script command):
/// they stand in for a lost device or a recording without video, which cannot be
/// caused on a working PC (a failed encoder neither: see `simulate`). `STALL_HANG` also holds the shutdown, as a stuck output's
/// destroy does, so that the forced end is tested too.
const SIM_NONE: u8 = 0;
const SIM_DEVICE: u8 = 1;
const SIM_STALL: u8 = 2;
const SIM_STALL_HANG: u8 = 3;
static SIMULATED: AtomicU8 = AtomicU8::new(SIM_NONE);

/// Why an encoder failed, once one did (see `encoder_failed`).
static ENCODER_FAILURE: Mutex<Option<String>> = Mutex::new(None);

enum Control {
    Wake,
    Stop,
}

/// The running watch's channel, for `wake`.
static WATCH: Mutex<Option<Sender<Control>>> = Mutex::new(None);

pub struct Watch {
    control: Sender<Control>,
    thread: Option<JoinHandle<()>>,
}

impl Watch {
    /// Stops the checks (before the recorder and libobs shut down); a problem
    /// already raised keeps its forced end.
    pub fn stop(mut self) {
        *WATCH.lock().unwrap() = None;
        let _ = self.control.send(Control::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Checks the device now (OBS logged a failure on a lost device).
pub fn wake() {
    if let Some(tx) = WATCH.lock().ok().as_ref().and_then(|w| w.as_ref()) {
        let _ = tx.send(Control::Wake);
    }
}

/// An encoder failed while an output ran; `message` is OBS's, empty without one.
pub fn encoder_failed(message: &str) {
    let why = if message.is_empty() { "the encoder failed".to_string() } else { format!("the encoder failed: {message}") };
    ENCODER_FAILURE.lock().unwrap().get_or_insert(why);
    wake();
}

/// Starts a test problem: "device", "stall", "stall-hang" or "encoder".
pub fn simulate(kind: &str) -> Result<(), String> {
    let value = match kind {
        "encoder" => {
            log!("[laurel] health: simulating {kind}");
            encoder_failed("simulated");
            return Ok(());
        }
        "device" => SIM_DEVICE,
        "stall" => SIM_STALL,
        "stall-hang" => SIM_STALL_HANG,
        other => return Err(format!("bad health problem {other}, expected device, stall, stall-hang or encoder")),
    };
    SIMULATED.store(value, Ordering::SeqCst);
    log!("[laurel] health: simulating {kind}");
    wake();
    Ok(())
}

/// The longest a test may hold the video thread.
const HOLD_MAX: Duration = Duration::from_secs(600);

/// Holds OBS's video thread for `held`, as a PC that sleeps does to it: OBS then counts
/// all that time at once as late frames (A41). It holds the graphics context, which the
/// video thread takes for each frame, on a thread of its own, so the requests go on being
/// answered. The watch waits for the same context in `device_lost`, so it does not count
/// the time as a recording without video (A25).
pub fn hold_video(held: Duration) -> Duration {
    let held = held.min(HOLD_MAX);
    log!("[laurel] health: holding the video thread for {} s (test)", held.as_secs());
    let thread = std::thread::Builder::new().name("laurel: held video".into()).spawn(move || unsafe {
        ffi::obs_enter_graphics();
        std::thread::sleep(held);
        ffi::obs_leave_graphics();
        log!("[laurel] health: the video thread goes on (test)");
    });
    if let Err(e) = thread {
        log!("[laurel] health: no thread to hold the video: {e}");
    }
    held
}

/// Whether the shutdown should hang (the "stall-hang" test).
pub fn hang_requested() -> bool {
    SIMULATED.load(Ordering::SeqCst) == SIM_STALL_HANG
}

fn removed_name(code: u32) -> &'static str {
    match code {
        0x887A_0005 => "DXGI_ERROR_DEVICE_REMOVED",
        0x887A_0006 => "DXGI_ERROR_DEVICE_HUNG",
        0x887A_0007 => "DXGI_ERROR_DEVICE_RESET",
        0x887A_0020 => "DXGI_ERROR_DRIVER_INTERNAL_ERROR",
        _ => "error",
    }
}

/// Why the libobs graphics device was lost, if it was: what Direct3D 11's
/// GetDeviceRemovedReason returns (S_OK while the device works).
pub fn device_lost() -> Option<String> {
    if SIMULATED.load(Ordering::SeqCst) == SIM_DEVICE {
        return Some(format!("0x{DXGI_ERROR_DEVICE_REMOVED:08X} ({}, simulated)", removed_name(DXGI_ERROR_DEVICE_REMOVED)));
    }
    let code = unsafe {
        ffi::obs_enter_graphics();
        let mut code = None;
        if ffi::gs_get_device_type() == ffi::GS_DEVICE_DIRECT3D_11 {
            let raw = ffi::gs_get_device_obj();
            if let Some(device) = ID3D11Device::from_raw_borrowed(&raw) {
                if let Err(e) = device.GetDeviceRemovedReason() {
                    code = Some(e.code().0 as u32);
                }
            }
        }
        ffi::obs_leave_graphics();
        code
    }?;
    Some(format!("0x{code:08X} ({})", removed_name(code)))
}

/// Starts the watch. `outputs` are the recorder's (none with --no-output); `adapter`
/// is the GPU the engine renders on when gpu.rs chose it (not with `--adapter`).
/// `raise` gets the problem on the watch thread; the main thread then shuts down.
pub fn start(outputs: Vec<WatchedOutput>, adapter: Option<gpu::Adapter>, raise: impl Fn(Problem) + Send + 'static) -> Watch {
    let (tx, rx) = channel();
    *WATCH.lock().unwrap() = Some(tx.clone());
    let device = match device_lost() {
        None => "ok".to_string(),
        Some(reason) => format!("lost ({reason})"),
    };
    log!("[laurel] health: graphics device {device}; checking it and the recording every {} s", POLL.as_secs());
    let thread = std::thread::Builder::new()
        .name("laurel: health".into())
        .spawn(move || watch(outputs, adapter, rx, raise))
        .map_err(|e| log!("[laurel] health: no thread for the checks: {e}"))
        .ok();
    Watch { control: tx, thread }
}

/// What the watch remembers between polls.
#[derive(Default)]
struct Seen {
    polls: u32,
    stall: StallWatch,
    /// GPU checks in a row that preferred another GPU.
    other_gpu: u32,
}

fn watch(outputs: Vec<WatchedOutput>, adapter: Option<gpu::Adapter>, control: Receiver<Control>, raise: impl Fn(Problem)) {
    let mut seen = Seen::default();
    loop {
        let timed = match control.recv_timeout(POLL) {
            Ok(Control::Stop) | Err(RecvTimeoutError::Disconnected) => return,
            Ok(Control::Wake) => false,
            Err(RecvTimeoutError::Timeout) => true,
        };
        if let Some(problem) = check(&outputs, adapter.as_ref(), timed, &mut seen) {
            end(problem, &raise);
            return;
        }
    }
}

fn check(outputs: &[WatchedOutput], adapter: Option<&gpu::Adapter>, timed: bool, seen: &mut Seen) -> Option<Problem> {
    if let Some(reason) = device_lost() {
        return Some(Problem { code: EXIT_DEVICE_LOST, reason: format!("the graphics device was lost: {reason}") });
    }
    if let Some(reason) = ENCODER_FAILURE.lock().unwrap().clone() {
        return Some(Problem { code: EXIT_ENCODER_FAILED, reason });
    }
    if !timed {
        return None;
    }
    seen.polls += 1;
    let simulated = matches!(SIMULATED.load(Ordering::SeqCst), SIM_STALL | SIM_STALL_HANG);
    // The simulated stall: every output that runs has the same count at each poll.
    let frames: Vec<Option<i32>> = outputs.iter().map(|output| output.frames().map(|frames| if simulated { 0 } else { frames })).collect();
    if let Some(stalled) = seen.stall.poll(&frames) {
        let name = outputs[stalled.output].name;
        // Either output can be the one that shows it, since they share the encoder.
        let write_error = crate::session::write_error().map_or(String::new(), |e| format!("; writing the session's file failed: {e}"));
        return Some(Problem {
            code: EXIT_STALLED,
            reason: format!(
                "the {name} got no video frame for {} s ({} frames since it started{}){write_error}",
                u64::from(stalled.polls) * POLL.as_secs(),
                stalled.frames,
                if simulated { ", simulated" } else { "" }
            ),
        });
    }
    if frames.iter().any(Option::is_some) {
        seen.other_gpu = 0;
        return None;
    }
    let current = adapter.filter(|_| seen.polls % GPU_POLLS == 0)?;
    let now = gpu::choose(None);
    let Some(chosen) = now.adapter.filter(|a| now.reason == "high performance" && !a.same_gpu(current)) else {
        seen.other_gpu = 0;
        return None;
    };
    seen.other_gpu += 1;
    (seen.other_gpu >= 2).then(|| Problem {
        code: EXIT_GPU_CHANGED,
        reason: format!("the high-performance GPU is now {}, and the engine renders on {}", chosen.name, current.name),
    })
}

/// Logs the problem, tells the app, gives the main thread FORCE_EXIT_AFTER to
/// shut down in order, and ends the process if it has not by then.
fn end(problem: Problem, raise: &impl Fn(Problem)) {
    log!("[laurel] health: {}; the engine ends with code {} to be started again", problem.reason, problem.code);
    crate::rpc::notify("unhealthy", json!({ "reason": problem.reason, "code": problem.code }));
    let code = problem.code;
    let _ = std::thread::Builder::new().name("laurel: forced end".into()).spawn(move || {
        std::thread::sleep(FORCE_EXIT_AFTER);
        log!("[laurel] health: the engine did not shut down in {} s; ending it now", FORCE_EXIT_AFTER.as_secs());
        crate::crash::terminate(code as u32);
    });
    raise(problem);
}
