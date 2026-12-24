// The rules of the trim (specs edit.trim, library.sessions) that need no page: the
// frames the selection snaps to, a session's selection, the minutes of it that its trim
// bar shows, and what is drawn on the bars. library.js and session.js draw them.
//
// Times are in seconds. A selection is { start, end }; the trim bar's view, the part of
// the video that it shows (the spec's "janela"), is { start, len }; a marker is the
// library's { atMs, achievement }, whose achievement is null when the player put it.

// The shortest part that can be saved.
const MIN_TRIM = 0.5;

const clamp = (value, low, high) => Math.max(low, Math.min(high, value));

// The frame shown at `at`: from its time to the next one's. `runs` are the video's frames
// (library_trim_info): `count` of them one `step` apart from `start`, in order.
function frameAt(runs, at, total) {
  if (!runs.length) return { start: at, end: at };
  const found = Math.max(0, runs.findLastIndex((run) => run.start <= at + 0.0005));
  const run = runs[found];
  const step = run.step || runs[0].step;
  const n = step ? clamp(Math.floor((at + 0.0005 - run.start) / step), 0, run.count - 1) : 0;
  const start = run.start + n * step;
  const last = n === run.count - 1;
  return { start, end: last && found + 1 < runs.length ? runs[found + 1].start : Math.min(total, start + step) };
}

// A selection in whole frames: from the start of the frame shown at `start` to the end of
// the one shown at `end`. An end where a frame ends is already whole: it is read a
// millisecond earlier, past what frameAt lets a moment be early by, or it would take the
// next frame each time it is read.
function onFrames(runs, start, end, total) {
  if (!runs.length) return { start, end };
  const last = frameAt(runs, end - 0.001, total).end;
  return { start: frameAt(runs, start, total).start, end: end >= total - 0.0005 ? total : last };
}

// What an achievement's marker selects: this many seconds before it and after it.
const AROUND_ACHIEVEMENT = 15;

// The part a marker selects: the clip that F8 would have saved at it, or the one that
// Laurel would have saved of its achievement.
function markerSelection(marker, clipSecs, total) {
  const at = marker.atMs / 1000;
  const [before, after] = marker.achievement ? [AROUND_ACHIEVEMENT, AROUND_ACHIEVEMENT] : [clipSecs, 0];
  const start = clamp(at - before, 0, total - MIN_TRIM);
  return { start, end: clamp(at + after, start + MIN_TRIM, total) };
}

// The selection of a session with its start or its end put at `at`: the other one stays,
// but without a selection, or past the other one, it is a new one as long as a clip.
function edgeHere(edge, at, chosen, clipSecs, total) {
  if (edge === 'start') return { start: at, end: chosen && at <= chosen.end - MIN_TRIM ? chosen.end : Math.min(total, at + clipSecs) };
  return { start: chosen && at >= chosen.start + MIN_TRIM ? chosen.start : Math.max(0, at - clipSecs), end: at };
}

// The least and the most of a session its trim bar shows.
const MIN_VIEW = 20;
const MAX_VIEW = 3600;

// The view of `len` seconds from `start`, inside the session.
function fitView(start, len, total) {
  const fit = Math.min(total, clamp(len, MIN_VIEW, MAX_VIEW));
  return { start: clamp(start, 0, total - fit), len: fit };
}

// The view of `len` seconds with a part of the session in its middle, longer when the
// part does not fit.
function centerOn(part, len, total) {
  const fit = part.end - part.start > len ? 1.2 * (part.end - part.start) : len;
  return fitView((part.start + part.end - fit) / 2, fit, total);
}

// Whether a moment is in the view, or no more than `room` past an end of it.
const inViewOf = (view, at, room = 0) => at >= view.start - room - 0.001 && at <= view.start + view.len + room + 0.001;

// The view with one end pulled to `at`, while the other stays.
function pullEdge(view, edge, at, total) {
  const end = view.start + view.len;
  const most = Math.min(MAX_VIEW, total);
  if (edge === 'end') return { start: view.start, len: clamp(at - view.start, Math.min(MIN_VIEW, total), Math.min(most, total - view.start)) };
  const start = clamp(at, Math.max(0, end - most), Math.max(0, end - MIN_VIEW));
  return { start, len: end - start };
}

// The view `times` as long, with the moment `at` where it is on the bar.
function zoomAt(view, times, at, total) {
  const len = clamp(view.len * times, MIN_VIEW, MAX_VIEW);
  return fitView(at - ((at - view.start) / view.len) * len, len, total);
}

// The view while the session plays, from the moment `before` to `now`: when it plays past
// the view's end, the next minutes, with a little of the ones before.
function turnPage(view, before, now, total) {
  const end = view.start + view.len;
  if (before < view.start || before > end || now <= end || end >= total) return view;
  return fitView(now - view.len * 0.05, view.len, total);
}

// The pins of the markers in the view, on a bar `width` pixels wide: where each one is
// and its markers, more than one when their pins would be closer than `room` pixels.
function pinsIn(markers, view, width, room) {
  const pins = [];
  for (const marker of markers) {
    const x = ((marker.atMs / 1000 - view.start) / view.len) * width;
    if (x < 0 || x > width) continue;
    const last = pins.at(-1);
    if (last && x - last.x < room) {
      last.x += (x - last.x) / (last.markers.length + 1);
      last.markers.push(marker);
    } else {
      pins.push({ x, markers: [marker] });
    }
  }
  return pins;
}

// The nearest marker within half a second of a moment, where another is not put.
function markerNear(markers, at) {
  const away = (marker) => Math.abs(marker.atMs / 1000 - at);
  return markers.filter((marker) => away(marker) < 0.5).sort((a, b) => away(a) - away(b))[0];
}

// How far apart the pictures of the bar are, and the times written under it.
const PICTURE_STEPS = [1, 2, 5, 10, 15, 30, 60, 120, 300];
const TICK_STEPS = [1, 5, 10, 15, 30, 60, 120, 300, 600, 900, 1800, 3600];

// The pictures of the bar: the part of the video each one stands for and the moment it
// shows. They are at multiples of their step from the start of the video, so that a view
// that moves keeps the ones still in it (FFmpeg takes a third of a second for each).
function picturesOf(view, total) {
  const step = PICTURE_STEPS.find((s) => view.len / s <= 12) ?? PICTURE_STEPS.at(-1);
  const end = Math.min(total, view.start + view.len);
  const pictures = [];
  for (let start = Math.floor(view.start / step) * step; start < end; start += step) {
    const len = Math.min(step, total - start);
    pictures.push({ start, len, at: start + len / 2 });
  }
  return pictures;
}

// The times written under a bar `width` pixels wide: at least 74 pixels apart, none cut at
// its left end nor in the last `endRoom` pixels.
function ticksOf(view, width, endRoom = 24) {
  const step = TICK_STEPS.find((s) => (s / view.len) * width >= 74) ?? TICK_STEPS.at(-1);
  const ticks = [];
  for (let at = Math.ceil(view.start / step) * step; at <= view.start + view.len; at += step) {
    const x = ((at - view.start) / view.len) * width;
    if (x >= 24 && x <= width - endRoom) ticks.push(at);
  }
  return ticks;
}
