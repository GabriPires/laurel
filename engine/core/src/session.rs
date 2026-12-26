//! The recording of a session (spec record.full-session) as the engine follows it:
//! whether one is being recorded or is ending, and how it ended. OBS tells it in
//! pieces, from several threads: the output's "stop" signal gives a code without a
//! reason, the writer of the file logs the reason of a failed write, and a line of
//! the output says when the file is complete, after which it can be read. The
//! engine (engine/src/session.rs) passes each piece here as it comes.

use crate::obs_lines::SessionLine;

/// OBS_OUTPUT_SUCCESS and OBS_OUTPUT_ENCODE_ERROR (obs-defs.h).
const SUCCESS: i64 = 0;
const ENCODE_ERROR: i64 = -8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Recording,
    /// Told to stop, or stopped by OBS, with its file not complete yet.
    Stopping,
}

/// How a session ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    /// As it was told to.
    Complete,
    /// Why it ended before it was told to, or why the file lacks its end.
    Failed(String),
    /// At a gap in the video, before it was told to (A41).
    Gap,
}

/// A session that ended, with its file complete.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ended {
    pub path: String,
    pub end: End,
}

/// What a request to record a session to a file has to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartRequest {
    /// Start, once the session that is ending, if any, has ended.
    Start,
    /// Nothing: that file is being recorded.
    AlreadyRecording,
    Refused(String),
}

#[derive(Debug, Default)]
pub struct SessionWatch {
    current: Option<Current>,
}

#[derive(Debug)]
struct Current {
    path: String,
    phase: Phase,
    /// OBS stopped the output, and only the end of the file is left.
    stopped: bool,
    cannot_open: bool,
    write_error: Option<String>,
    /// Why OBS stopped the output, when nothing had told it to.
    stop_error: Option<String>,
    /// A gap in the video ended it before it was told to stop.
    gap: bool,
}

impl SessionWatch {
    /// The session being recorded or ending, if any.
    pub fn current(&self) -> Option<(&str, Phase)> {
        self.current.as_ref().map(|c| (c.path.as_str(), c.phase))
    }

    /// Whether OBS stopped the output and still writes the end of the file: no video
    /// comes any more, and none is missing (A25), however slow the disk is.
    pub fn completes_its_file(&self) -> bool {
        self.current.as_ref().is_some_and(|c| c.stopped)
    }

    /// Why a write of the session's file failed, if one did.
    pub fn write_error(&self) -> Option<&str> {
        self.current.as_ref()?.write_error.as_deref()
    }

    pub fn start_request(&self, path: &str) -> StartRequest {
        match self.current() {
            Some((current, Phase::Recording)) if current == path => StartRequest::AlreadyRecording,
            Some((current, Phase::Recording)) => StartRequest::Refused(format!("a session is being recorded to {current}")),
            _ => StartRequest::Start,
        }
    }

    /// The output is about to be started with this file: what OBS says from now on is
    /// about it.
    pub fn starting(&mut self, path: &str) {
        self.current = Some(Current { path: path.to_string(), phase: Phase::Recording, stopped: false, cannot_open: false, write_error: None, stop_error: None, gap: false });
    }

    /// The output did not start; why, with OBS's message for the output, if any.
    pub fn not_started(&mut self, message: &str) -> String {
        let cannot_open = self.current.take().is_some_and(|c| c.cannot_open);
        if cannot_open {
            "OBS cannot open the file".to_string()
        } else if !message.is_empty() {
            message.to_string()
        } else {
            "OBS did not start the recording".to_string()
        }
    }

    pub fn told_to_stop(&mut self) {
        if let Some(current) = &mut self.current {
            current.phase = Phase::Stopping;
        }
    }

    /// There is a gap in the video (A41), and the output is about to get a packet: whether
    /// the output has to be ended there. Its video ends then, whatever it was told; one
    /// that stopped still gets packets until its encoders stop, and is left alone.
    pub fn end_at_gap(&mut self) -> bool {
        let Some(current) = self.current.as_mut().filter(|c| !c.stopped) else { return false };
        if current.phase == Phase::Recording {
            current.phase = Phase::Stopping;
            current.gap = true;
        }
        true
    }

    /// The output's "stop" signal, with its code and its last message.
    pub fn output_stopped(&mut self, code: i64, message: &str) {
        let Some(current) = &mut self.current else { return };
        current.phase = Phase::Stopping;
        current.stopped = true;
        current.stop_error = match (code, message) {
            (SUCCESS, _) => None,
            (ENCODE_ERROR, "") => Some("the encoder failed".to_string()),
            (ENCODE_ERROR, message) => Some(format!("the encoder failed: {message}")),
            (code, "") => Some(format!("OBS stopped the recording (code {code})")),
            (_, message) => Some(message.to_string()),
        };
    }

    /// A line of OBS about the session's file; how the session ended, when this is
    /// the line that ends it.
    pub fn line(&mut self, line: &SessionLine) -> Option<Ended> {
        let current = self.current.as_mut()?;
        match line {
            SessionLine::CannotOpen => current.cannot_open = true,
            SessionLine::WriteFailed(reason) => current.write_error = Some(reason.clone()),
            SessionLine::Complete => {
                let ended = self.current.take()?;
                let end = match ended.write_error.or(ended.stop_error) {
                    Some(why) => End::Failed(why),
                    None if ended.gap => End::Gap,
                    None => End::Complete,
                };
                return Some(Ended { path: ended.path, end });
            }
        }
        None
    }
}
