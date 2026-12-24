// A session in the viewer (spec library.sessions; the look was approved by the owner on
// 2026-12-21): the trim bar of library.js over a few minutes of it, with a pin per marker,
// the bar of the whole session under it, and the markers as a list on the right. A marker
// selects the seconds before it, or the ones around it when it is an achievement's (spec
// autoclip.steam-achievements; blue, with the trophy), and repeats them; a click on a bar
// goes to that moment and back to playing the whole session. A session in Recently deleted
// has only the list, to read. The rules are in trim-bar.js.

const OPENING_VIEW = 120; // seconds of the session in the trim bar when it opens
const VIEW_MINUTES = [2, 5, 10, 30];
const PIN_ROOM = 26; // pixels a pin takes on the trim bar
const STILLS_AT_ONCE = 4;
const FLAG = ICONS.marker;
const CROSS = '<path d="M6 6l12 12M18 6L6 18"/>';

// The chosen marker's atMs, and the pin menu that is open: the atMs of its first marker.
const watched = { marker: null, menu: null };

const clipSecs = () => settings?.clipSecs ?? 30;
const markersOf = (item) => (item?.kind === 'session' ? item.markers : []);
// A session whose markers can change: not one in Recently deleted.
const editable = (item) => item?.kind === 'session' && item.deletedMs == null;
const markerTime = (marker) => fmtDuration(marker.atMs);
const markerIcon = (marker, size) => svgIcon(marker.achievement ? TROPHY : FLAG, size);
// "Marker at 12:34", or "Achievement: Hi Mom! · 2.1% of players · 12:34".
const markerTitle = (marker) => (marker.achievement ? `${achievementText(marker.achievement)} · ${markerTime(marker)}` : t('Marker at {time}', { time: markerTime(marker) }));
// Where a moment is on the session's bar.
const share = (at) => `${clamp((100 * at) / (trim.total || 1), 0, 100)}%`;

// What of the viewer an item gets: a clip's or a session's.
function layOutViewer(item) {
  const session = item.kind === 'session';
  for (const id of ['trim-pins', 'trim-ticks', 'session-bar', 'trim-minutes', 'session-start', 'session-end', 'session-watch', 'player-plays', 'details-tabs']) $(id).hidden = !session;
  // A part of a session goes to the clips and never takes its place.
  for (const id of ['trim-set-start', 'trim-play', 'trim-set-end', 'trim-replace']) $(id).hidden = session;
  $('back-to-selection').hidden = true;
  $('trim-mode-hint').hidden = false;
  $('view-viewer').classList.toggle('session', session);
  $('key-hint-session').hidden = !editable(item);
  $('key-hint').hidden = editable(item);
  $('player-play').title = session ? t('Play or pause (Space)') : t('Play the selection (Space)');
  // Fast and Exact go up, beside the minutes: a session's row of buttons is longer.
  if (session) $('trim-info').prepend($('trim-mode'));
  else $('trim-row').insertBefore($('trim-mode'), $('trim-actions'));
  Object.assign(watched, { marker: null, menu: null });
  $('trim-pins').replaceChildren(); // a menu open in the item before does not close over this one
  showDetailsTab(session ? 'markers' : 'details');
}

// The tab of the panel on the right; a clip has only its details.
function showDetailsTab(tab) {
  const markers = tab === 'markers';
  $('details').classList.toggle('markers', markers);
  $('markers-panel').hidden = !markers;
  $('tab-markers').setAttribute('aria-selected', String(markers));
  $('tab-details').setAttribute('aria-selected', String(!markers));
}
// The same, in an item already open.
const goToDetailsTab = (tab) => slideActive(() => document.querySelector('#details-tabs [aria-selected="true"]'), () => showDetailsTab(tab));
$('tab-markers').onclick = () => goToDetailsTab('markers');
$('tab-details').onclick = () => goToDetailsTab('details');

// A session opens at its start, with nothing selected.
function openSession(item) {
  trim.chosen = false;
  trim.view = { start: 0, len: OPENING_VIEW };
  setTotal(item.durationMs / 1000);
  stills.path = item.path;
  showTrim();
}

// The pictures of the trim bar and of the list, by their moment in milliseconds. FFmpeg
// takes a third of a second for each one of a long session, so they come a few at a time,
// the bar's first, each shown as it comes; the ones no longer in view are not asked for.
// `asked` are the ones on their way, of the session open before too: path and moment.
const stills = { path: null, found: new Map(), waiting: [], asked: new Set(), timer: 0, letGo: [] };
const stillKey = (at) => String(Math.round(at * 1000));
const askedKey = (path, key) => `${path}\n${key}`;

function newStill(at) {
  const img = document.createElement('img');
  img.alt = '';
  img.draggable = false;
  img.dataset.still = stillKey(at);
  if (stills.found.get(img.dataset.still)) img.src = stills.found.get(img.dataset.still);
  return img;
}

function wantStills() {
  const wanted = [...document.querySelectorAll('#trim:not([hidden]) #timeline-strip [data-still], #marker-list [data-still]')].map((img) => img.dataset.still);
  stills.waiting = [...new Set(wanted)].filter((key) => !stills.found.has(key) && !stills.asked.has(askedKey(stills.path, key)));
  // Not for each view a drag goes through.
  clearTimeout(stills.timer);
  stills.timer = setTimeout(askStills, 60);
}

function askStills() {
  while (stills.path && stills.asked.size < STILLS_AT_ONCE && stills.waiting.length) askStill(stills.path, stills.waiting.shift());
}

async function askStill(path, key) {
  stills.asked.add(askedKey(path, key));
  let src = null;
  try {
    src = convertFileSrc(await invoke('library_still', { path, at: Number(key) / 1000 }));
  } catch (e) {
    if (stills.path === path) $('viewer-status').textContent = t('Timeline unavailable: {error}', { error: e });
  }
  stills.asked.delete(askedKey(path, key));
  if (stills.path === path) {
    stills.found.set(key, src);
    if (src) for (const img of document.querySelectorAll(`[data-still="${key}"]`)) img.src = src;
  }
  if (!stills.asked.size) stills.letGo.splice(0).forEach((done) => done());
  askStills();
}

function dropStills() {
  clearTimeout(stills.timer);
  stills.path = null;
  stills.waiting = [];
  stills.found.clear();
}

// Once FFmpeg has let go of the session: its file cannot go away meanwhile.
const stillsLetGo = () => new Promise((done) => { if (stills.asked.size) stills.letGo.push(done); else done(); });

// The bars, the hint and the buttons of the open session, after the selection or the view
// changed (showTrim). `early`: the fast trim starts `earlier` seconds before the start.
function showSession({ exact, early, earlier }) {
  const { view, total, chosen, start, end } = trim;
  showPictures();
  showPins();
  showTicks($('trim-ticks'), view);
  showTicks($('session-ticks'), { start: 0, len: total }, 90);
  const last = document.createElement('span');
  last.className = 'last';
  last.textContent = fmtDuration(total * 1000);
  $('session-ticks').append(last);
  $('session-view').style.left = share(view.start);
  $('session-view').style.width = share(view.len);
  $('session-selection').hidden = !chosen;
  $('session-selection').style.left = share(start);
  $('session-selection').style.width = share(end - start);

  const away = chosen && (end <= view.start || start >= view.start + view.len);
  $('back-to-selection').hidden = !away;
  $('trim-mode-hint').hidden = away; // there is no room for both
  $('trim-summary').textContent = chosen ? t('{secs} s clip', { secs: fmtNum(end - start, 2) }) : '';
  const hint = $('trim-mode-hint');
  if (!chosen && markersOf(library.current).some((marker) => marker.achievement)) hint.textContent = t('Click a marker to select the moment around it, or use Start and End anywhere.');
  else if (!chosen) hint.textContent = t('Click a marker to select the {secs} s before it, or use Start and End anywhere.', { secs: clipSecs() });
  else if (exact) hint.textContent = t('Starts exactly at the start; the video is re-encoded, so it takes longer.');
  else if (early) hint.textContent = t('No re-encoding: it starts {secs} s before the start, at the keyframe (yellow line).', { secs: fmtNum(earlier, 1) });
  else hint.textContent = t('No re-encoding: the copy is saved in about a second.');

  for (const edge of ['start', 'end']) {
    $(`session-set-${edge}`).querySelector('b').textContent = chosen ? fmtSeconds2(trim[edge]) : '';
    for (const button of document.querySelectorAll(`[data-step="${edge}"]`)) button.disabled = !chosen;
  }
  $('session-watch').disabled = !chosen;
  // A short session has no use for the longer ones.
  [...$('trim-minutes').children].forEach((button, i) => {
    button.hidden = i > 0 && VIEW_MINUTES[i - 1] * 60 >= total;
    button.setAttribute('aria-pressed', String(Math.abs(view.len - Math.min(total, VIEW_MINUTES[i] * 60)) < 1));
  });
}

// The pictures under the selection: the ones already on the bar stay, moved.
function showPictures() {
  const { view, total } = trim;
  const strip = $('timeline-strip');
  const shown = new Map([...strip.children].map((img) => [img.dataset.still, img]));
  const pictures = picturesOf(view, total).map((picture) => {
    const img = shown.get(stillKey(picture.at)) ?? newStill(picture.at);
    img.style.left = `${(100 * (picture.start - view.start)) / view.len}%`;
    img.style.width = `${(100 * picture.len) / view.len}%`;
    return img;
  });
  const same = pictures.length === strip.children.length && pictures.every((img, i) => img === strip.children[i]);
  if (same) return;
  strip.replaceChildren(...pictures);
  wantStills();
}

function showTicks(box, view, endRoom) {
  box.replaceChildren(...ticksOf(view, box.clientWidth, endRoom).map((at) => {
    const tick = document.createElement('span');
    tick.textContent = fmtDuration(at * 1000);
    tick.style.left = `${(100 * (at - view.start)) / view.len}%`;
    return tick;
  }));
}

// The markers on both bars: pins with a flag on the trim bar, one with their number for
// those too close, and a stroke each on the session's.
function showPins() {
  const markers = markersOf(library.current);
  const lane = $('trim-pins');
  const width = lane.clientWidth;
  const focused = document.activeElement?.closest?.('#trim-pins .pin')?.dataset.at;
  const pins = pinsIn(markers, trim.view, width, PIN_ROOM);
  const menuBefore = lane.querySelector('.pin-menu:not([hidden])');
  lane.replaceChildren(...pins.flatMap((pin) => {
    const [first] = pin.markers;
    const alone = pin.markers.length === 1;
    const button = document.createElement('button');
    button.className = alone ? 'pin' : 'pin many';
    // Several markers have the trophy when one of them is an achievement's.
    const shown = pin.markers.find((marker) => marker.achievement) ?? first;
    button.classList.toggle('achievement', shown.achievement != null);
    button.dataset.at = first.atMs;
    button.classList.toggle('current', pin.markers.some((marker) => marker.atMs === watched.marker));
    button.style.left = `${pin.x}px`;
    button.append(markerIcon(shown, 11));
    button.title = alone ? markerTitle(first) : t('{n} markers: click to choose one', { n: pin.markers.length });
    button.setAttribute('aria-label', button.title);
    if (alone) {
      button.onclick = () => chooseMarker(first, { fromTrimBar: true });
      return [button];
    }
    const open = watched.menu === first.atMs;
    button.append(String(pin.markers.length));
    button.setAttribute('aria-expanded', String(open));
    button.onclick = () => {
      watched.menu = open ? null : first.atMs;
      showPins();
      lane.querySelector(open ? '.pin.many' : '.pin-menu button')?.focus();
    };
    return open ? [button, pinMenu(pin, width)] : [button];
  }));
  if (focused) lane.querySelector(`.pin[data-at="${focused}"]`)?.focus();
  // The pins are drawn again with the menu open, too: it does not open again.
  const menu = lane.querySelector('.pin-menu');
  if (menuBefore && menu?.dataset.at === menuBefore.dataset.at) menu.classList.add('redrawn');
  else if (menuBefore) leave(menuBefore, lane);
  $('session-pins').replaceChildren(...markers.map((marker) => {
    const stroke = document.createElement('button');
    stroke.className = 'stroke';
    stroke.tabIndex = -1; // the list has them for the keyboard
    stroke.dataset.at = marker.atMs;
    stroke.classList.toggle('current', marker.atMs === watched.marker);
    stroke.classList.toggle('achievement', marker.achievement != null);
    stroke.style.left = share(marker.atMs / 1000);
    stroke.title = markerTitle(marker);
    stroke.setAttribute('aria-label', stroke.title);
    stroke.onclick = () => chooseMarker(marker);
    return stroke;
  }));
}

// The menu of a pin that stands for several markers.
function pinMenu(pin, width) {
  const menu = document.createElement('div');
  menu.className = 'pin-menu';
  menu.dataset.at = pin.markers[0].atMs;
  menu.style.left = `${clamp(pin.x, 90, Math.max(90, width - 90))}px`;
  menu.append(...pin.markers.map((marker) => {
    const button = document.createElement('button');
    const time = document.createElement('span');
    time.className = 'mono-value';
    time.textContent = markerTime(marker);
    button.append(markerIcon(marker, 13), time);
    if (marker.achievement) {
      const name = document.createElement('span');
      name.className = 'pin-menu-name';
      name.textContent = marker.achievement.name || marker.achievement.id;
      button.classList.add('achievement');
      button.append(name);
    }
    button.onclick = () => chooseMarker(marker, { fromTrimBar: true });
    return button;
  }));
  return menu;
}

function closePinMenu() {
  if (watched.menu == null) return;
  watched.menu = null;
  showPins();
}
document.addEventListener('pointerdown', (e) => {
  if (!e.target.closest?.('.pin-menu, .pin')) closePinMenu();
});

// The list of the markers, the count in its tab and the one in the details.
function showMarkers(item) {
  const session = item.kind === 'session';
  $('fact-markers').hidden = $('fact-markers-label').hidden = !session;
  if (!session) return;
  const markers = markersOf(item);
  const can = editable(item);
  $('markers-count').textContent = $('fact-markers').textContent = fmtNum(markers.length);
  $('marker-add').hidden = !can;
  $('markers-none').hidden = markers.length > 0;
  $('markers-none').textContent = can ? t('No markers. During a game, {key} puts one; here, the button above or the B key.', { key: $('kbd-clip').textContent || 'F8' }) : t('No markers.');
  const list = $('marker-list');
  const row = document.activeElement?.closest?.('#marker-list li');
  const focused = row && [...list.children].indexOf(row);
  list.replaceChildren(...markers.map((marker) => markerRow(marker, can)));
  // The row with the focus is gone, or drawn again: its place in the list keeps it.
  if (row) (list.children[Math.min(focused, list.children.length - 1)]?.querySelector('.marker-pick') ?? $('marker-add')).focus({ preventScroll: true });
  showCurrentMarker();
  wantStills();
  if (trim.video && !$('trim').hidden) showPins();
}

function markerRow(marker, can) {
  const row = document.createElement('li');
  row.className = 'marker-row';
  row.dataset.at = marker.atMs;
  const pick = document.createElement('button');
  pick.className = 'marker-pick';
  const text = document.createElement('span');
  text.className = 'marker-text';
  const time = document.createElement('b');
  time.textContent = markerTime(marker);
  const what = document.createElement('span');
  what.textContent = marker.achievement ? achievementText(marker.achievement) : t('Marker');
  if (marker.achievement) {
    what.className = 'marker-achievement';
    pick.title = [what.textContent, marker.achievement.description].filter(Boolean).join('\n');
  }
  text.append(time, what);
  pick.append(newStill(marker.atMs / 1000), text);
  pick.onclick = () => chooseMarker(marker);
  row.append(pick);
  if (can) {
    const remove = document.createElement('button');
    remove.className = 'marker-remove';
    remove.append(svgIcon(CROSS, 13));
    remove.title = t('Remove the marker at {time}', { time: markerTime(marker) });
    remove.setAttribute('aria-label', remove.title);
    remove.onclick = () => removeMarker(marker);
    row.append(remove);
  }
  // The row under the pointer shows where it is on the session's bar.
  const hot = (on) => $('session-pins').querySelector(`[data-at="${marker.atMs}"]`)?.classList.toggle('hot', on);
  row.onpointerenter = () => hot(true);
  row.onpointerleave = () => hot(false);
  return row;
}

function showCurrentMarker() {
  for (const row of $('marker-list').children) {
    const current = Number(row.dataset.at) === watched.marker;
    row.classList.toggle('current', current);
  }
}

function setCurrentMarker(atMs) {
  watched.marker = atMs;
  watched.menu = null;
  showCurrentMarker();
  $('marker-list').querySelector('.current')?.scrollIntoView({ block: 'nearest' });
}

// Selects the seconds before a marker, or around an achievement's, and repeats them. The
// view follows the selection, but a pin of the trim bar moves it only when the selection
// does not fit in it.
function chooseMarker(marker, { fromTrimBar = false } = {}) {
  const video = trim.video;
  if (!video) return;
  const part = markerSelection(marker, clipSecs(), trim.total);
  setCurrentMarker(marker.atMs);
  if (editable(library.current)) {
    if (fromTrimBar) bringIntoView(part);
    else trim.view = centerOn(part, trim.view.len, trim.total);
    trim.loop = true;
    setTrim(part.start, part.end);
    seek(trim.start);
  } else {
    seek(part.start); // in Recently deleted: only watched from there
  }
  video.play();
}

// Puts a marker at the frame shown, or shows the one already there.
function addMarkerHere() {
  const item = library.current;
  if (!trim.video || !editable(item)) return;
  const { path } = item;
  const at = frameAt(trim.runs, trim.video.currentTime, trim.total).start;
  const marker = { atMs: Math.round(at * 1000), achievement: null };
  changeMarkers(async () => {
    // Among the markers that the changes before this one left.
    const near = library.current?.path === path && markerNear(library.current.markers, at);
    if (near) {
      setCurrentMarker(near.atMs);
      showPins();
      toast(t('There is already a marker here.'));
      return;
    }
    await writeMarker(path, marker, true);
    toast(t('Marker added at {time}.', { time: markerTime(marker) }), t('Undo'), () => changeMarkers(() => writeMarker(path, marker, false)));
  });
}

function removeMarker(marker) {
  const { path } = library.current;
  changeMarkers(async () => {
    await writeMarker(path, marker, false);
    toast(t('Marker at {time} removed.', { time: markerTime(marker) }), t('Undo'), () => changeMarkers(() => writeMarker(path, marker, true)));
  });
}

const changeMarkers = (change) => queueItemChange(change, (e) => toast(t('The marker could not be changed: {error}', { error: e })));

// Puts a marker in the session at `path`, with its achievement when it is one's put back,
// or takes one off, and shows it when the session is still the one open.
async function writeMarker(path, marker, on) {
  const item = await invoke('library_marker', { path, atMs: marker.atMs, achievement: marker.achievement, on });
  if (library.current?.path !== path) return;
  library.current = item;
  if (on) watched.marker = marker.atMs;
  else if (watched.marker === marker.atMs) watched.marker = null;
  showMarkers(item);
  if (on) setCurrentMarker(marker.atMs);
}

// The start or the end of the selection at the frame shown, wherever the view is.
function putEdgeHere(edge) {
  if (!trim.video) return;
  const part = edgeHere(edge, trim.video.currentTime, trim.chosen ? { start: trim.start, end: trim.end } : null, clipSecs(), trim.total);
  trim.loop = false;
  bringIntoView(part);
  setTrim(part.start, part.end);
}

// The start or the end of the selection `by` seconds later, or earlier, in view.
function stepEdge(edge, by) {
  if (!trim.chosen) return;
  trim.video?.pause();
  const to = trim[edge] + by;
  bringIntoView({ start: to, end: to });
  moveEdge(edge, to);
}
// How much ‹, › and the arrows move an edge: one frame, or one second with Shift.
const stepSize = (e) => (e.shiftKey ? 1 : trim.frame);

// Centres the view on a part of the session, unless all of it is already there. Drawn by
// the next showTrim.
function bringIntoView(part) {
  if (!inView(part.start, part.end)) trim.view = centerOn(part, trim.view.len, trim.total);
}

function setView(view) {
  trim.view = view;
  watched.menu = null;
  showTrim();
}

// Moves the view while a handle is held past an end of the trim bar.
function slideView(clientX) {
  if (!inSession()) return false;
  const box = $('timeline').getBoundingClientRect();
  const way = clientX < box.left ? -1 : clientX > box.right ? 1 : 0;
  if (!way) return false;
  setView(fitView(trim.view.start + way * trim.view.len * 0.02, trim.view.len, trim.total));
  return true;
}

// On each frame drawn: the session's bar, what the player plays, and the trim bar turned
// to the next minutes when the session plays past them.
function followSession(now, paused) {
  if (!paused && !trim.loop) {
    const view = turnPage(trim.view, trim.now, now, trim.total);
    if (view !== trim.view) setView(view);
  }
  $('session-head').style.left = $('session-played').style.width = share(now);
  const say = (id, text) => { if ($(id).textContent !== text) $(id).textContent = text; };
  say('player-plays', trim.loop ? t('the selection only') : t('the whole session'));
  say('session-watch', trim.loop && !paused ? t('Pause') : t('Watch the selection'));
  say('marker-add-label', t('+ Marker at {time}', { time: fmtDuration(now * 1000) }));
}

$('marker-add').onclick = addMarkerHere;
$('session-set-start').onclick = setStartHere;
$('session-set-end').onclick = setEndHere;
for (const button of document.querySelectorAll('[data-step]')) {
  button.onclick = (e) => stepEdge(button.dataset.step, Number(button.dataset.way) * stepSize(e));
}

$('session-watch').onclick = () => {
  const video = trim.video;
  if (!video || !trim.chosen) return;
  if (trim.loop && !video.paused) {
    video.pause();
    return;
  }
  if (!trim.loop || video.currentTime >= trim.end - 0.05 || video.currentTime < trim.start) seek(trim.start);
  bringIntoView(trim);
  showTrim();
  trim.loop = true;
  video.play();
};

$('back-to-selection').onclick = () => {
  setView(centerOn(trim, trim.view.len, trim.total));
  trim.loop = false;
  seek(trim.start);
};

$('trim-minutes').append(...VIEW_MINUTES.map((minutes) => {
  const button = document.createElement('button');
  button.textContent = t('{n} min', { n: minutes });
  button.onclick = () => {
    const now = trim.video?.currentTime ?? 0;
    const around = trim.chosen && inView(trim.start, trim.end) ? trim : { start: now, end: now };
    const len = minutes * 60;
    const middle = (around.start + around.end) / 2;
    slideActive(() => $('trim-minutes').querySelector('[aria-pressed="true"]'), () => setView(fitView(middle - len / 2, len, trim.total)));
  };
  return button;
}));

// The mouse wheel over the trim bar shows more or fewer minutes.
$('timeline').addEventListener('wheel', (e) => {
  if (!inSession()) return;
  e.preventDefault();
  setView(zoomAt(trim.view, e.deltaY > 0 ? 1.25 : 0.8, timeAt(e.clientX), trim.total));
}, { passive: false });

// The bar of the whole session: a press goes to that moment, and the trim bar with it
// unless it already shows it.
const track = $('session-track');
const sessionAt = (clientX) => timeAt(clientX, track, { start: 0, len: trim.total });
function pressedAt(clientX) {
  const at = sessionAt(clientX);
  if (!inView(at)) setView(centerOn({ start: at, end: at }, trim.view.len, trim.total));
  return at;
}
track.addEventListener('pointerdown', (e) => seekFrom(e, track, pressedAt));
// The minutes the trim bar shows: dragged, they move; a plain click goes to that moment.
// Their frame is drawn wider than a few minutes of a long session are.
$('session-view').addEventListener('pointerdown', (e) => {
  e.stopPropagation();
  const { start, len } = trim.view;
  let moved = false;
  dragFrom(e, $('session-view'), (ev) => {
    moved ||= Math.abs(ev.clientX - e.clientX) > 3;
    if (moved) setView(fitView(start + sessionAt(ev.clientX) - sessionAt(e.clientX), len, trim.total));
  }, () => {
    if (moved || !trim.video) return;
    trim.loop = false;
    seek(pressedAt(e.clientX));
  });
});
for (const edge of document.querySelectorAll('.view-edge')) {
  edge.addEventListener('pointerdown', (e) => {
    e.stopPropagation();
    // By how far it was dragged: the frame's end is not where the view's is.
    const { view } = trim;
    const from = edge.dataset.edge === 'start' ? view.start : view.start + view.len;
    dragFrom(e, edge, (ev) => setView(pullEdge(view, edge.dataset.edge, from + sessionAt(ev.clientX) - sessionAt(e.clientX), trim.total)));
  });
}
// The moment under the pointer, over the session's bar.
track.addEventListener('pointermove', (e) => { track.title = fmtDuration(sessionAt(e.clientX) * 1000); });

// The pins and the times are placed by the bars' width.
new ResizeObserver(() => {
  if (trim.video && inSession() && !$('trim').hidden) showTrim();
}).observe($('timeline'));
