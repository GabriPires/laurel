// Main window shell: the title bar (recorder state, shortcuts, the recording switch,
// window buttons), the icon rail between Library and Settings, the banners, and the
// Advanced settings page (engine state, pipeline stats, activity).
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const appWindow = window.__TAURI__.window.getCurrentWindow();

const $ = (id) => document.getElementById(id);
let engineInfo = null;

const ICONS = {
  clip: '<path d="M5 12l4 4 10-10"/>',
  marker: '<path d="M6 21V4M6 5h12l-3 4 3 4H6"/>',
  shot: '<path d="M4 8h3l2-3h6l2 3h3v11H4z"/><circle cx="12" cy="13" r="3.5"/>',
  bad: '<path d="M12 9v4M12 17h.01"/><path d="M10.3 3.9L2.6 17a2 2 0 001.7 3h15.4a2 2 0 001.7-3L13.7 3.9a2 2 0 00-3.4 0z"/>',
  info: '<circle cx="12" cy="12" r="8"/><path d="M12 11v5M12 8h.01"/>',
};

// kind: clip | marker | shot | bad | info (wiki/projeto/guia-de-estilo.md: violet for saved clips)
function activity(text, kind = 'info') {
  const list = $('activity');
  list.querySelector('.empty')?.remove();
  const li = document.createElement('li');
  li.className = kind;
  const time = document.createElement('time');
  time.textContent = new Date().toLocaleTimeString(LOCALE);
  const icon = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  icon.setAttribute('viewBox', '0 0 24 24');
  icon.setAttribute('fill', 'none');
  icon.setAttribute('stroke', 'currentColor');
  icon.setAttribute('stroke-width', '1.8');
  icon.setAttribute('stroke-linecap', 'round');
  icon.setAttribute('stroke-linejoin', 'round');
  icon.setAttribute('aria-hidden', 'true');
  icon.classList.add('icon');
  icon.innerHTML = ICONS[kind];
  const span = document.createElement('span');
  span.textContent = text;
  li.append(time, icon, span);
  list.prepend(li);
  while (list.children.length > 50) list.lastChild.remove();
}

const fileName = (path) => path.split(/[\\/]/).pop();

// A short notice at the bottom of the window, with an optional action (Undo after
// a delete); it leaves after a few seconds.
let toastTimer = 0;
function toast(text, actionLabel = null, action = null) {
  clearTimeout(toastTimer);
  $('toast-text').textContent = text;
  $('toast-action').hidden = !action;
  $('toast-action').textContent = actionLabel ?? '';
  $('toast-action').onclick = () => {
    $('toast').hidden = true;
    action?.();
  };
  $('toast').hidden = false;
  toastTimer = setTimeout(() => { $('toast').hidden = true; }, 8000);
}

// Readable game name: the name Laurel found for the game, else the engine's hooked
// window title without the invisible characters some games pad it with, else the
// executable.
function gameName(game) {
  if (!game) return null;
  if (game.name) return game.name;
  const title = (game.title ?? '').replace(/[\u0000-\u001f­᠎​-‏‪-‮⁠-⁤⁦-⁩﻿]/g, '').replace(/\s+/g, ' ').trim();
  return title || (game.exe ?? '').replace(/\.exe$/i, '') || null;
}

// Views: library (home), viewer (opened from the library), settings. One fades into
// another; one that comes back while it was fading away shows from where it was.
function showView(view) {
  const from = ['library', 'viewer', 'settings'].find((name) => !$(`view-${name}`).hidden);
  if (from === view) return;
  const rail = view === 'viewer' ? 'library' : view;
  slideActive(() => document.querySelector('.rail-btn.active'), () => {
    for (const button of document.querySelectorAll('.rail-btn[data-view]')) {
      const active = button.dataset.view === rail;
      button.classList.toggle('active', active);
      if (active) button.setAttribute('aria-current', 'page'); else button.removeAttribute('aria-current');
    }
  });
  const [leaving, entering] = [$(`view-${from}`), $(`view-${view}`)];
  const left = Number(getComputedStyle(entering).opacity);
  const itemMoves = from !== 'settings' && view !== 'settings';
  document.querySelector('.content').classList.toggle('item-moves', itemMoves);
  if (!itemMoves) endFlight();
  leaving.hidden = true;
  entering.hidden = false;
  if (left > 0) {
    // The two change places: the one below is whole again, seen through the one above.
    for (const movement of entering.getAnimations()) movement.finish();
    animate(leaving, [{ opacity: 1 - left }, { opacity: 0 }], 'screen');
  }
  if (view === 'library') cardsShown();
}

for (const button of document.querySelectorAll('.rail-btn[data-view]')) {
  button.onclick = () => {
    if (button.dataset.view === 'library') window.openLibrary?.();
    else window.openSettings?.();
  };
}

// Window buttons (the title bar is Laurel's own); closing keeps Laurel in the tray.
$('win-min').onclick = () => appWindow.minimize();
$('win-max').onclick = () => appWindow.toggleMaximize();
$('win-close').onclick = () => appWindow.close();
const MAXIMIZE_ICON = '<rect x="5" y="5" width="14" height="14" rx="1"/>';
const RESTORE_ICON = '<rect x="5" y="8" width="11" height="11" rx="1"/><path d="M8 8V5h11v11h-3"/>';
async function showMaximized() {
  const maximized = await appWindow.isMaximized();
  $('win-max').querySelector('svg').innerHTML = maximized ? RESTORE_ICON : MAXIMIZE_ICON;
  $('win-max').setAttribute('aria-label', maximized ? t('Restore') : t('Maximize'));
  $('win-max').title = maximized ? t('Restore') : t('Maximize');
}
appWindow.onResized(showMaximized);
showMaximized();

// An encoder's display name, from the engine's list.
const encoderName = (info, id) => info.encoders?.find((e) => e.id === id)?.name ?? id;

let engineState = { state: 'starting' };
let pausedForDisk = false;
// Game detection (spec game.detection): the game being recorded, if any.
let gameState = { mode: 'detect', game: null, recording: false };

// The recorder state in the title bar.
function showStatus() {
  const chip = $('status-chip');
  let state = engineState.state;
  let text = { starting: t('Starting'), stopped: t('Engine stopped'), failed: t('Engine failed') }[state] ?? state;
  if (state === 'ready') {
    if (gameState.enabled === false) [state, text] = ['off', t('Recording is off')];
    else if (pausedForDisk) [state, text] = ['paused', t('Paused: disk almost full')];
    else if (gameState.needsAdmin) [state, text] = ['admin', t('{game} needs administrator', { game: gameState.game?.name ?? t('The game') })];
    else if (gameState.capture === 'screen') text = t('Recording the screen');
    else if (gameState.session) text = t('Recording the session: {game}', { game: gameState.game.name });
    else if (gameState.game) text = t('Recording {game}', { game: gameState.game.name });
    else if (gameState.mode === 'detect') [state, text] = ['waiting', t('Waiting for a game')];
    else text = t('Recording|status');
  }
  chip.className = `status ${state}`;
  chip.textContent = text;
  const live = engineState.state === 'ready' && gameState.recording;
  // A session has no last seconds to save: the button puts a marker in it (spec
  // clip.bookmarks).
  $('save-clip-text').textContent = live && gameState.session ? t('Add marker') : t('Save clip');
  $('save-clip').disabled = !live;
  $('screenshot').disabled = !live;
}

// The status chip opens the details: Settings → Advanced.
$('status-chip').onclick = () => window.openSettings?.('advanced');

function showEngineInfo() {
  if (!engineInfo) return;
  $('engine-info').textContent = `Laurel ${window.laurelVersion ?? ''} · libobs ${engineInfo.version}${gameState.elevated ? ` · ${t('administrator')}` : ''}`;
  $('about-libobs').textContent = engineInfo.version;
}

function showGame(g) {
  gameState = g;
  showStatus();
  for (const input of document.querySelectorAll('.rec-input')) input.checked = g.enabled !== false;
  $('capture-hint').hidden = !(g.enabled !== false && g.mode === 'detect' && !g.game && g.capture !== 'screen');
  const idle = g.enabled === false ? t('Recording is off') : (g.mode === 'detect' && !g.game && g.capture !== 'screen' ? t('Waiting for a game') : null);
  if (idle) {
    $('capture-state').textContent = idle;
    $('capture-state').classList.remove('live');
  }
  // A game that runs as administrator needs Laurel to run as administrator too.
  $('admin-banner').hidden = !g.needsAdmin;
  if (g.needsAdmin && g.game) $('admin-title').textContent = t('{game} runs as administrator', { game: g.game.name });
  showEngineInfo();
}

function showState(s) {
  engineState = s;
  showStatus();
  $('restart').hidden = s.state !== 'failed';
  if (s.state === 'ready') {
    engineInfo = s.info;
    const name = encoderName(s.info, s.info.encoder);
    $('engine-detail').textContent = t('{encoder} · {size} · {fps} fps · last {secs} s', { encoder: name, size: s.info.output.join('x'), fps: s.info.fps, secs: s.info.bufferSecs });
    // Spec quality.encoding: an encoder that could not start is shown with why.
    const failed = s.info.encoderFallbacks ?? [];
    $('encoder-note').textContent = failed.length
      ? t('{failed} could not start ({error}), so Laurel records with {encoder}.', { failed: encoderName(s.info, failed[0].encoder), error: failed[0].error, encoder: name })
      : t('What every clip holds.');
    $('encoder-note').classList.toggle('warn', failed.length > 0);
    $('s-buffer').textContent = `${s.info.bufferSecs} s`;
    $('s-encoder').textContent = name;
    showEngineInfo();
  } else {
    $('engine-detail').textContent = s.message ?? t('Waiting for the engine');
  }
}

// Pipeline stats on the Advanced page, while it is open.
async function refreshStats() {
  if (!engineInfo || $('view-settings').hidden || document.querySelector('.page[data-page="advanced"]').hidden) return;
  try {
    const s = await invoke('engine_request', { method: 'status' });
    // D13: Laurel captures the game on its own; the target is not a user choice.
    const live = s.captureSize[0] > 0;
    const game = gameState.game?.name ?? gameName(s.game);
    const size = s.captureSize.join('x');
    let text = gameState.enabled === false ? t('Recording is off') : t('Waiting for a game');
    if (live && gameState.capture === 'screen') text = t('Recording the screen at {size}', { size });
    else if (live && gameState.capture === 'window') text = t('Capturing {game} by its window at {size}', { game: game ?? t('the game'), size });
    else if (live) text = t('Capturing {game} at {size}', { game: game ?? t('the game'), size });
    else if (gameState.game && gameState.enabled !== false) text = t('{game} found, starting the capture', { game: gameState.game.name });
    $('capture-state').textContent = text;
    $('capture-state').classList.toggle('live', live);
    $('s-capture').textContent = live ? size : t('no image');
    $('s-fps').textContent = fmtNum(s.activeFps, 1);
    $('s-frames').textContent = fmtNum(s.totalFrames);
    $('s-dropped').textContent = `${s.skippedFrames} / ${s.laggedFrames}`;
    // D12: track 2 is the game's own audio, following the hooked game.
    $('s-audio').textContent = s.audio?.mode === 'game' ? (s.audio.follows ?? t('waiting for a game')) : (s.audio?.mode ?? '–');
  } catch {
    // The engine may be restarting; the state event explains it.
  }
}

$('save-clip').onclick = () => invoke('save_clip_now');
$('screenshot').onclick = () => invoke('screenshot_now');
// Spec record.toggle: off releases the capture and the replay buffer.
for (const input of document.querySelectorAll('.rec-input')) {
  input.onchange = async () => {
    const enabled = input.checked;
    showGame(await invoke('set_recording', { enabled }));
    activity(enabled ? t('Recording turned on') : t('Recording turned off'));
  };
}
$('admin-restart').onclick = async () => {
  $('admin-restart').disabled = true;
  try {
    await invoke('restart_as_admin');
  } catch (e) {
    activity(e === 'cancelled' ? t('Restart as administrator cancelled') : t('Could not restart as administrator: {error}', { error: e }), 'bad');
    $('admin-restart').disabled = false;
  }
};
$('restart').onclick = () => invoke('engine_restart');

// A16: Windows' privacy settings can deny the microphone to desktop apps; the
// clips then go without the player's voice. Warned about when track 1 has it.
// A try opens the microphone again ("starting") before it is denied or ok (A20).
let micDenied = false;
async function showMicrophone() {
  const m = await invoke('microphone_state');
  if (micDenied && m.state === 'ok') activity(t('Microphone allowed: clips have your voice again'));
  if (m.state !== 'starting') micDenied = m.state === 'denied';
  $('mic-banner').hidden = !(m.state === 'denied' && m.mix !== 'game');
}
listen('microphone', showMicrophone);
showMicrophone();
$('mic-privacy').onclick = () => invoke('open_microphone_privacy').catch((e) => activity(String(e), 'bad'));
$('mic-retry').onclick = async () => {
  $('mic-retry').disabled = true;
  try {
    await invoke('engine_request', { method: 'retryMicrophone' });
    activity(t('Trying the microphone again'));
  } catch (e) {
    activity(String(e), 'bad');
  }
  setTimeout(() => { $('mic-retry').disabled = false; }, 2000);
};

const ENGINE_NEWS = {
  stopped: (message) => t('Engine stopped: {message}', { message }),
  failed: (message) => t('Engine failed: {message}', { message }),
};
listen('engine-state', (e) => {
  showState(e.payload);
  const { state, message } = e.payload;
  if (state !== 'ready' && message) activity(ENGINE_NEWS[state]?.(message) ?? `${state}: ${message}`, state === 'failed' ? 'bad' : 'info');
});
// The button of what the player saved, with it or with the hotkey, glows once. An
// achievement's clip or marker is Laurel's own.
listen('clip-saved', (e) => {
  activity(t('Clip saved in {ms} ms: {file}', { ms: e.payload.saveMs, file: fileName(e.payload.path) }), 'clip');
  if (!e.payload.automatic) glow($('save-clip'), 'accent');
});
listen('marker-added', (e) => {
  activity(t('Marker added at {time}: {file}', { time: fmtDuration(e.payload.atMs), file: fileName(e.payload.path) }), 'marker');
  if (!e.payload.automatic) glow($('save-clip'), 'primary');
});
listen('screenshot-saved', (e) => {
  activity(t('Screenshot saved: {file}', { file: fileName(e.payload.path) }), 'shot');
  glow($('screenshot'), 'primary');
});
listen('action-failed', (e) => {
  const what = {
    saveClip: t('Clip not saved: {message}', e.payload),
    addMarker: t('Marker not added: {message}', e.payload),
  }[e.payload.action] ?? t('Screenshot not saved: {message}', e.payload);
  activity(what, 'bad');
});
listen('storage-state', (e) => { pausedForDisk = e.payload.pausedForDisk; showStatus(); });
listen('storage-pruned', (e) => activity(tp(e.payload.paths.length, 'Storage limit: {n} old item removed', 'Storage limit: {n} old items removed'), 'info'));
listen('game-state', (e) => {
  const before = gameState.game;
  showGame(e.payload);
  const now = e.payload.game;
  if (before && before.key !== now?.key) activity(t('{game} closed', { game: before.name }));
  if (now && now.key !== before?.key) activity(t('Recording {game}', { game: now.name }));
});

window.__TAURI__.app.getVersion().then((v) => {
  window.laurelVersion = v;
  $('about-version').textContent = v;
  showEngineInfo();
});
invoke('engine_state').then(showState);
invoke('game_state').then(showGame);
setInterval(refreshStats, 2000);

// The view the window opens in, once every script has set its view up: the one
// it reloaded from (a new language), else LAUREL_START_VIEW in development.
window.addEventListener('DOMContentLoaded', async () => {
  let view = null;
  try {
    view = sessionStorage.getItem('laurel.view');
    sessionStorage.removeItem('laurel.view');
  } catch {
    // No storage: the usual start view.
  }
  view = view ?? (await invoke('start_view')) ?? 'library';
  const [name, page] = view.split(':');
  if (name === 'settings') window.openSettings?.(page);
  else window.openLibrary?.({ clips: 'clip', sessions: 'session', screenshots: 'screenshot' }[name] ?? 'all');
});
