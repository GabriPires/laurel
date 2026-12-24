//! Minimal MP4 reader for the library (spec library.browse): duration, video size,
//! frame rate and keyframe times (for the fast trim, spec edit.trim) from the `moov`
//! box, without decoding. Only box headers are read until `moov` is found, so large
//! clips cost a few reads. Of a session that was interrupted, which OBS leaves in
//! fragments, it finds what can be recovered ([`fragments`]).

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

#[derive(Clone, Debug, Default)]
pub struct Mp4Info {
    pub duration_ms: u64,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub audio_tracks: u32,
    /// Average bits per second of the video track, from its sample sizes.
    pub video_bitrate: u64,
}

pub fn probe(path: &Path) -> Result<Mp4Info, String> {
    read_moov(path).map(|moov| parse_moov(&moov))
}

/// Presentation times in seconds of the video frames, in order, and of the
/// keyframes among them, the first frame at 0. The trim snaps to the frames, and
/// its fast mode starts at the keyframe at or before the chosen start.
#[derive(Clone, Debug, Default)]
pub struct VideoFrames {
    pub times: Vec<f64>,
    pub keyframes: Vec<f64>,
    /// How far decode times run behind presentation times (B-frames), in seconds, as
    /// FFmpeg counts them: the first frame's composition offset in a clip, and how
    /// far the lowest offset goes below zero in a session (record.full-session), whose
    /// first frame has none.
    pub delay: f64,
}

/// Frames one `step` apart: `count` of them, the first at `start`, in seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameRun {
    pub start: f64,
    pub step: f64,
    pub count: usize,
}

/// How far a frame's time in a run can be from its own: well under the half
/// millisecond the trims allow for.
const RUN_TOLERANCE: f64 = 1e-6;

impl VideoFrames {
    /// The frames' times as runs at a steady rate, for the interface: the engine records
    /// at one rate, so the 648000 frames of a session of 3 h are one run and not a list
    /// of 10 MB.
    pub fn runs(&self) -> Vec<FrameRun> {
        let mut runs: Vec<FrameRun> = Vec::new();
        for &time in &self.times {
            match runs.last_mut() {
                Some(run) if run.count == 1 => {
                    run.step = time - run.start;
                    run.count = 2;
                }
                Some(run) if (run.start + run.count as f64 * run.step - time).abs() < RUN_TOLERANCE => run.count += 1,
                _ => runs.push(FrameRun { start: time, step: 0.0, count: 1 }),
            }
        }
        runs
    }
}

pub fn video_frames(path: &Path) -> Result<VideoFrames, String> {
    let moov = read_moov(path)?;
    for (kind, trak) in boxes(&moov) {
        let Some(mdia) = child(trak, b"mdia").filter(|_| kind == b"trak") else { continue };
        if child(mdia, b"hdlr").and_then(|h| h.get(8..12)) != Some(b"vide".as_slice()) {
            continue;
        }
        let (scale, _) = child(mdia, b"mdhd").map(timing).unwrap_or((0, 0));
        let stbl = child(mdia, b"minf").and_then(|m| child(m, b"stbl")).ok_or("no sample table")?;
        // Decode time of every sample from the time-to-sample table, for as many
        // samples as the track has.
        let samples = sample_count(stbl);
        let stts = child(stbl, b"stts").unwrap_or_default();
        let mut dts = Vec::new();
        let mut t = 0u64;
        for i in 0..entries(stts, 4, 8, 8) {
            let (count, delta) = (be32(stts, 8 + i * 8), be32(stts, 12 + i * 8));
            for _ in 0..(count as usize).min(samples - dts.len()) {
                dts.push(t);
                t += delta;
            }
        }
        // Composition offsets (B-frames), signed in version 1.
        let mut cts = vec![0i64; dts.len()];
        if let Some(ctts) = child(stbl, b"ctts") {
            let signed = ctts.first() == Some(&1);
            let mut n = 0;
            for i in 0..entries(ctts, 4, 8, 8) {
                let (count, raw) = (be32(ctts, 8 + i * 8), be32(ctts, 12 + i * 8));
                let offset = if signed { raw as u32 as i32 as i64 } else { raw as i64 };
                let run = (count as usize).min(cts.len() - n);
                cts[n..n + run].fill(offset);
                n += run;
            }
        }
        let first = cts.first().copied().unwrap_or(0);
        let time = |i: usize| (dts[i] as i64 + cts[i] - first).max(0) as f64 / scale.max(1) as f64;
        let mut times: Vec<f64> = (0..dts.len()).map(time).collect();
        // Without a sync sample table every sample is a keyframe.
        let keyframes = match child(stbl, b"stss") {
            Some(stss) => (0..entries(stss, 4, 8, 4)).map(|i| be32(stss, 8 + i * 4) as usize).filter(|n| *n >= 1 && *n <= dts.len()).map(|n| time(n - 1)).collect(),
            None => times.clone(),
        };
        times.sort_by(f64::total_cmp);
        let below = -cts.iter().copied().min().unwrap_or(0).min(0);
        return Ok(VideoFrames { times, keyframes, delay: (first.max(0) + below) as f64 / scale.max(1) as f64 });
    }
    Err("no video track".into())
}

fn read_moov(path: &Path) -> Result<Vec<u8>, String> {
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let len = file.metadata().map_err(|e| e.to_string())?.len();
    let mut pos = 0;
    while pos + 8 <= len {
        let mut found = box_head(&mut file, pos)?;
        if found.size == 0 {
            found.size = len - pos;
        }
        // A box past the end of the file: the file was cut short, or the size is
        // damaged; nothing after it can be found.
        if !found.fits(len - pos) {
            break;
        }
        if &found.kind == b"moov" {
            let moov = found.payload(&mut file)?;
            // A session (record.full-session) being recorded, or left by an engine that
            // died: its samples are in fragments after this box, until it is complete.
            if child(&moov, b"mvex").is_some() {
                return Err("the file is not complete".into());
            }
            return Ok(moov);
        }
        pos += found.size;
    }
    Err("no moov box".into())
}

/// The header of one of a file's outermost boxes.
struct BoxHead {
    kind: [u8; 4],
    /// The header's own size.
    header: u64,
    /// The size of the box, its header included, as the file says it.
    size: u64,
}

/// The header of the box at `pos`; the file is left where its payload starts.
fn box_head(file: &mut File, pos: u64) -> Result<BoxHead, String> {
    file.seek(SeekFrom::Start(pos)).map_err(|e| e.to_string())?;
    let mut head = [0u8; 16];
    file.read_exact(&mut head[..8]).map_err(|e| e.to_string())?;
    let (mut header, mut size) = (8, be32(&head, 0));
    if size == 1 {
        file.read_exact(&mut head[8..16]).map_err(|e| e.to_string())?;
        (header, size) = (16, be64(&head, 8));
    }
    Ok(BoxHead { kind: head[4..8].try_into().unwrap(), header, size })
}

impl BoxHead {
    /// Whether the box is whole in the `left` bytes of the file from its start on.
    fn fits(&self, left: u64) -> bool {
        self.size >= self.header && self.size <= left
    }

    /// The payload, right after [`box_head`] read the header.
    fn payload(&self, file: &mut File) -> Result<Vec<u8>, String> {
        let mut payload = vec![0u8; (self.size - self.header) as usize];
        file.read_exact(&mut payload).map_err(|e| e.to_string())?;
        Ok(payload)
    }
}

/// What a session (record.full-session) that was interrupted still has. OBS writes it in
/// fragments of about a second, each a `moof` box, with where its samples are, and an
/// `mdat` box, with the samples; only a session that ends has the one table of them all
/// that the rest of this reader needs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fragments {
    /// Where the last whole fragment ends, in bytes from the start of the file.
    pub end: u64,
    /// How long the video up to there is; 0 when no fragment is whole.
    pub duration_ms: u64,
    /// The video's frames up to there.
    pub frames: u64,
    pub audio_tracks: u32,
    /// There is more of the session than what can be read: fragments after bytes that are
    /// not one, whole ones that do not say how long the video is, or samples without what
    /// says where each is.
    pub damaged: bool,
}

/// The most a `moof` box can take. One of a second takes a few kilobytes; more is a
/// damaged size.
const MAX_MOOF: u64 = 16 << 20;

/// The whole fragments of the session in the file `path`, whose recording was
/// interrupted. The last one is usually cut, and after a power cut zeros can take the
/// place of the last writes: what comes after the whole ones is lost anyway.
pub fn fragments(path: &Path) -> Result<Fragments, String> {
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let len = file.metadata().map_err(|e| e.to_string())?.len();
    let mut found = Fragments::default();
    let mut video = None;
    // What the `moof` just read says of the video, until its `mdat` is found whole.
    let mut next_fragment = None;
    let mut pos = 0;
    while pos + 8 <= len {
        let next = box_head(&mut file, pos)?;
        // Not a fragment's: the one box that OBS puts all the samples in when a session
        // ends, whose table comes after it and is not there.
        found.damaged |= &next.kind == b"mdat" && next_fragment.is_none();
        if !next.fits(len - pos) {
            break;
        }
        match &next.kind {
            b"moov" => {
                let moov = next.payload(&mut file)?;
                found.audio_tracks = parse_moov(&moov).audio_tracks;
                video = VideoTrack::of(&moov);
            }
            b"moof" if next.size <= MAX_MOOF => {
                let moof = next.payload(&mut file)?;
                next_fragment = Some(video.as_ref().and_then(|v| v.in_fragment(&moof)).unwrap_or_default());
            }
            b"mdat" => {
                if let Some(FragmentVideo { end_ms, frames }) = next_fragment.take() {
                    found.end = pos + next.size;
                    found.duration_ms = found.duration_ms.max(end_ms);
                    found.frames += frames;
                }
            }
            _ => {}
        }
        pos += next.size;
    }
    // Past the start of the one at `pos`, which is usually the one that was cut.
    let no_video = found.end > 0 && found.duration_ms == 0;
    found.damaged |= no_video || has_fragment_after(&mut file, pos + 8)?;
    Ok(found)
}

/// Whether a fragment starts anywhere from `pos` on.
fn has_fragment_after(file: &mut File, pos: u64) -> Result<bool, String> {
    /// How every fragment starts, past its size: the `mfhd` box, always this long.
    const START: &[u8] = b"moof\0\0\0\x10mfhd";
    file.seek(SeekFrom::Start(pos)).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    loop {
        // The end of one piece can have the beginning of what the next one completes.
        bytes.drain(..bytes.len().saturating_sub(START.len() - 1));
        if file.by_ref().take(1 << 20).read_to_end(&mut bytes).map_err(|e| e.to_string())? == 0 {
            return Ok(false);
        }
        if bytes.windows(START.len()).any(|w| w == START) {
            return Ok(true);
        }
    }
}

/// The video track of a session in fragments.
struct VideoTrack {
    id: u64,
    timescale: u64,
}

impl VideoTrack {
    fn of(moov: &[u8]) -> Option<VideoTrack> {
        boxes(moov).filter(|(kind, _)| kind == b"trak").find_map(|(_, trak)| {
            let mdia = child(trak, b"mdia")?;
            child(mdia, b"hdlr").filter(|h| h.get(8..12) == Some(b"vide".as_slice()))?;
            let tkhd = child(trak, b"tkhd")?;
            let id = be32(tkhd, if tkhd.first() == Some(&1) { 20 } else { 12 });
            let (timescale, _) = child(mdia, b"mdhd").map(timing).filter(|(scale, _)| *scale > 0)?;
            Some(VideoTrack { id, timescale })
        })
    }

    /// The video of a fragment, which starts where its `tfdt` says; its samples are all as
    /// long as its header (`tfhd`) says.
    fn in_fragment(&self, moof: &[u8]) -> Option<FragmentVideo> {
        let traf = boxes(moof).filter(|(kind, _)| kind == b"traf").map(|(_, traf)| traf).find(|traf| child(traf, b"tfhd").is_some_and(|h| be32(h, 4) == self.id))?;
        let (tfhd, tfdt) = (child(traf, b"tfhd")?, child(traf, b"tfdt")?);
        let start = if tfdt.first() == Some(&1) { be64(tfdt, 4) } else { be32(tfdt, 4) };
        // The samples' length comes after the fields that the flags say are there.
        let flags = be32(tfhd, 0);
        let at = 8 + if flags & 0x1 != 0 { 8 } else { 0 } + if flags & 0x2 != 0 { 4 } else { 0 };
        let each = if flags & 0x8 != 0 { be32(tfhd, at) } else { 0 };
        let frames: u64 = boxes(traf).filter(|(kind, _)| kind == b"trun").map(|(_, trun)| be32(trun, 4)).sum();
        Some(FragmentVideo { end_ms: mul_div(start.saturating_add(frames.saturating_mul(each)), 1000, self.timescale), frames })
    }
}

/// The video of a fragment.
#[derive(Default)]
struct FragmentVideo {
    /// Where it ends, from the start of the session.
    end_ms: u64,
    frames: u64,
}

/// Child boxes of a box payload as (type, payload).
fn boxes(data: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    let mut pos = 0;
    std::iter::from_fn(move || {
        if pos + 8 > data.len() {
            return None;
        }
        let mut size = u32::from_be_bytes(data[pos..pos + 4].try_into().ok()?) as usize;
        let kind = &data[pos + 4..pos + 8];
        let mut header = 8;
        if size == 1 && pos + 16 <= data.len() {
            size = u64::from_be_bytes(data[pos + 8..pos + 16].try_into().ok()?) as usize;
            header = 16;
        } else if size == 0 {
            size = data.len() - pos;
        }
        if size < header || size > data.len() - pos {
            return None;
        }
        let payload = &data[pos + header..pos + size];
        pos += size;
        Some((kind, payload))
    })
}

fn child<'a>(data: &'a [u8], kind: &[u8]) -> Option<&'a [u8]> {
    boxes(data).find(|(k, _)| *k == kind).map(|(_, p)| p)
}

/// How many entries of `size` bytes, from `first`, a table says it has at
/// `count_at`, but no more than its bytes hold: a damaged count cannot make the
/// reader go past the table.
fn entries(table: &[u8], count_at: usize, first: usize, size: usize) -> usize {
    (be32(table, count_at) as usize).min(table.len().saturating_sub(first) / size)
}

/// The most samples a track is taken to have when its sample size table does not
/// list them one by one, which bounds nothing: about 19 hours at 60 frames a second.
const MAX_SAMPLES: usize = 1 << 22;

/// How many samples a track has: as many as its sample size table lists (the
/// engine's video has one size per sample), else as its tables say, up to
/// MAX_SAMPLES.
fn sample_count(stbl: &[u8]) -> usize {
    match child(stbl, b"stsz") {
        Some(stsz) if be32(stsz, 4) == 0 => entries(stsz, 8, 12, 4),
        Some(stsz) => (be32(stsz, 8) as usize).min(MAX_SAMPLES),
        None => MAX_SAMPLES,
    }
}

/// `a * b / c` without overflowing, at most u64::MAX; `c` is not 0.
fn mul_div(a: u64, b: u64, c: u64) -> u64 {
    (a as u128 * b as u128 / c as u128).min(u64::MAX as u128) as u64
}

fn be32(d: &[u8], at: usize) -> u64 {
    d.get(at..at + 4).map_or(0, |b| u32::from_be_bytes(b.try_into().unwrap()) as u64)
}

fn be64(d: &[u8], at: usize) -> u64 {
    d.get(at..at + 8).map_or(0, |b| u64::from_be_bytes(b.try_into().unwrap()))
}

/// (timescale, duration) of an `mvhd` or `mdhd` payload, version 0 or 1.
fn timing(d: &[u8]) -> (u64, u64) {
    if d.first() == Some(&1) {
        (be32(d, 20), be64(d, 24))
    } else {
        (be32(d, 12), be32(d, 16))
    }
}

fn parse_moov(moov: &[u8]) -> Mp4Info {
    let mut info = Mp4Info::default();
    if let Some(mvhd) = child(moov, b"mvhd") {
        let (scale, duration) = timing(mvhd);
        if scale > 0 {
            info.duration_ms = mul_div(duration, 1000, scale);
        }
    }
    for (kind, trak) in boxes(moov) {
        if kind != b"trak" {
            continue;
        }
        let Some(mdia) = child(trak, b"mdia") else { continue };
        let handler = child(mdia, b"hdlr").and_then(|h| h.get(8..12)).unwrap_or_default();
        if handler == b"soun" {
            info.audio_tracks += 1;
        }
        if handler != b"vide" {
            continue;
        }
        if let Some(tkhd) = child(trak, b"tkhd") {
            let at = if tkhd.first() == Some(&1) { 88 } else { 76 };
            info.width = (be32(tkhd, at) >> 16) as u32;
            info.height = (be32(tkhd, at + 4) >> 16) as u32;
        }
        // Frame rate from the most common frame duration in the time-to-sample
        // table; samples divided by duration drifts on short clips.
        let (scale, duration) = child(mdia, b"mdhd").map(timing).unwrap_or((0, 0));
        let stbl = child(mdia, b"minf").and_then(|m| child(m, b"stbl")).unwrap_or_default();
        let stts = child(stbl, b"stts").unwrap_or_default();
        let delta = (0..entries(stts, 4, 8, 8)).map(|i| (be32(stts, 8 + i * 8), be32(stts, 12 + i * 8))).max_by_key(|(count, _)| *count).map_or(0, |(_, d)| d);
        if scale > 0 && delta > 0 {
            info.fps = scale as f64 / delta as f64;
        }
        // Sample sizes: one size for every sample, or a table of them.
        if let (Some(stsz), true) = (child(stbl, b"stsz"), scale > 0 && duration > 0) {
            let size = be32(stsz, 4);
            let bytes = if size > 0 { size.saturating_mul(be32(stsz, 8)) } else { (0..entries(stsz, 8, 12, 4)).map(|i| be32(stsz, 12 + i * 4)).sum() };
            info.video_bitrate = mul_div(bytes.saturating_mul(8), scale, duration);
        }
    }
    info
}

/// Width and height from a PNG header.
pub fn png_size(path: &Path) -> Option<(u32, u32)> {
    let mut head = [0u8; 24];
    File::open(path).ok()?.read_exact(&mut head).ok()?;
    (&head[..8] == b"\x89PNG\r\n\x1a\n").then(|| (be32(&head, 16) as u32, be32(&head, 20) as u32))
}
