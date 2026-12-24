// Settings (storage.location, storage.limits, app.startup, app.animations, overlay.in-game,
// alerts.sound, capture.cursor, capture.screen, quality.encoding, record.full-session,
// audio.separate-tracks, the interface language): pages picked in the side panel,
// which a search narrows down, and the first-run "start with Windows?" banner.
// The backend saves the whole settings object, so every save sends all fields.
let settings = null;
let settingsPage = 'recording';

const pages = () => [...document.querySelectorAll('#view-settings .page')];

function showPage(page) {
  if (!pages().some((p) => p.dataset.page === page)) page = 'recording';
  settingsPage = page;
  for (const section of pages()) section.hidden = section.dataset.page !== page;
  if (page === 'about') loadLicenses();
  for (const button of document.querySelectorAll('#view-settings .side-item[data-page]')) {
    button.classList.toggle('active', button.dataset.page === page);
    if (button.dataset.page === page) button.setAttribute('aria-current', 'page'); else button.removeAttribute('aria-current');
  }
  document.querySelector('.settings-pane').scrollTop = 0;
}

// The same, with Settings already on the screen: the page fades in.
function goToPage(page) {
  const before = settingsPage;
  slideActive(() => document.querySelector('#view-settings .side-item.active'), () => showPage(page));
  if (settingsPage !== before) enterContent(pages().find((p) => !p.hidden));
}

for (const button of document.querySelectorAll('#view-settings .side-item[data-page]')) {
  button.onclick = () => goToPage(button.dataset.page);
}

// Search: keeps the pages whose text (names, descriptions, buttons) has every word.
$('settings-search').oninput = () => {
  const words = $('settings-search').value.toLowerCase().split(/\s+/).filter(Boolean);
  const found = new Set(pages().filter((p) => words.every((w) => p.textContent.toLowerCase().includes(w))).map((p) => p.dataset.page));
  for (const button of document.querySelectorAll('#view-settings .side-item[data-page]')) button.hidden = !found.has(button.dataset.page);
  for (const group of document.querySelectorAll('#view-settings .side-group')) group.hidden = !group.querySelector('.side-item:not([hidden])');
  $('settings-no-match').hidden = found.size > 0;
  if (found.size && !found.has(settingsPage)) showPage([...found][0]);
};

function namingPreview(pattern) {
  const d = new Date();
  const two = (n) => String(n).padStart(2, '0');
  const name = pattern
    .replaceAll('{game}', 'Remnant From the Ashes')
    .replaceAll('{date}', `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`)
    .replaceAll('{time}', `${two(d.getHours())}-${two(d.getMinutes())}-${two(d.getSeconds())}`);
  return `${name.replace(/[<>:"/\\|?*]/g, ' ').replace(/\s+/g, ' ').trim() || 'Laurel'}.mp4`;
}

function showStorage(storage) {
  $('opt-folder').textContent = storage.folder;
  const parts = [t('{used} used', { used: fmtSize(storage.clipsBytes + storage.sessionsBytes) })];
  if (storage.freeBytes != null) parts.push(t('{free} free on the drive', { free: fmtSize(storage.freeBytes) }));
  if (storage.pausedForDisk) parts.push(t('recording paused: disk almost full'));
  $('storage-usage').textContent = parts.join(' · ');
  const usage = (bytes, on, limit) => (on ? t('{used} used of {limit} GB', { used: fmtSize(bytes), limit: fmtNum(limit) }) : t('{used} used', { used: fmtSize(bytes) }));
  $('clips-usage').textContent = usage(storage.clipsBytes, settings.limitEnabled, settings.limitGb);
  $('sessions-usage').textContent = usage(storage.sessionsBytes, settings.sessionLimitEnabled, settings.sessionLimitGb);
  const deleted = storage.deletedCount ?? 0;
  $('deleted-usage').textContent = deleted
    ? tp(deleted, 'Deleted items wait here before they go for good. Now: {n} item, {size}.', 'Deleted items wait here before they go for good. Now: {n} items, {size}.', { size: fmtSize(storage.deletedBytes) })
    : t('Deleted items wait here before they go for good. Nothing there now.');
  $('deleted-empty').disabled = deleted === 0;
  window.showStorageBar?.(storage, settings.limitEnabled ? settings.limitGb : 0, settings.sessionLimitEnabled ? settings.sessionLimitGb : 0);
  pausedForDisk = storage.pausedForDisk;
  showStatus();
}

// Video (spec quality.encoding): the encoders and codecs this PC has come from the
// engine, and the resolutions go up to the monitor's.
const FAMILIES = { nvenc: 'NVIDIA NVENC', amf: 'AMD AMF', qsv: 'Intel Quick Sync', x264: t('Processor (x264)') };

function setSelect(select, value) {
  if (![...select.options].some((o) => o.value === String(value))) select.append(new Option(String(value), String(value)));
  select.value = String(value);
}

function fillVideo(s, info = engineInfo) {
  const encoders = info?.encoders ?? [];
  const families = [...new Set(encoders.map((e) => e.family))];
  const options = [['auto', t('Auto')], ...families.map((f) => [f, FAMILIES[f] ?? f])];
  if (s.videoEncoder !== 'auto' && encoders.length && !families.includes(s.videoEncoder)) {
    options.push([s.videoEncoder, t('{encoder} (not on this PC)', { encoder: FAMILIES[s.videoEncoder] ?? s.videoEncoder })]);
  }
  $('opt-video-encoder').replaceChildren(...options.map(([value, text]) => new Option(text, value)));
  setSelect($('opt-video-encoder'), s.videoEncoder);
  // The codecs of the chosen encoder (of any, for Auto); H.264 is always there.
  const pool = s.videoEncoder === 'auto' ? encoders : encoders.filter((e) => e.family === s.videoEncoder);
  for (const option of $('opt-video-codec').options) {
    option.disabled = option.value !== 'h264' && encoders.length > 0 && !pool.some((e) => e.codec === option.value);
  }
  $('opt-video-codec').value = s.videoCodec;
  const base = info?.base ?? [0, 0];
  const heights = [2160, 1440, 1080, 720].filter((h) => !base[1] || h < base[1]);
  $('opt-video-height').replaceChildren(new Option(base[1] ? t('Monitor ({size})', { size: `${base[0]}x${base[1]}` }) : t('Monitor'), '0'), ...heights.map((h) => new Option(`${h}p`, String(h))));
  setSelect($('opt-video-height'), s.videoHeight);
  setSelect($('opt-video-fps'), s.videoFps);
  setSelect($('opt-clip-secs'), s.clipSecs);
  $('opt-video-preset').value = s.videoPreset;
  $('opt-video-rate').value = s.videoRate;
  $('opt-video-bitrate').value = s.videoBitrate;
}

// What Laurel records of a game (spec record.full-session). The room a session takes
// shows in both modes, for the player to know it before choosing.
function showRecordingMode(mode, bytesPerHour) {
  const size = fmtSize(bytesPerHour);
  $('recording-mode-desc').textContent = mode === 'session'
    ? t('Each game is recorded whole, from start to finish, in one file: about {size} per hour with these video settings. The shortcut that saves clips puts a marker in it, and clips are cut from it in Laurel.', { size })
    : t('Laurel keeps the last seconds, and a shortcut saves them. Whole session records each game from start to end, about {size} per hour with these video settings.', { size });
}

// What the clips' main track holds (D12 revised): the one Laurel, Discord and
// most players play. All PC sound takes everything the speakers play.
const MIX_DESC = {
  game: t('What you hear when a clip plays in Laurel, Discord or any player. Only the game: your voice stays on its own track.'),
  'game-mic': t('What you hear when a clip plays in Laurel, Discord or any player: the game and your voice.'),
  'pc-mic': t('Everything your PC plays goes into clips: Discord, music, notifications and Laurel\'s own sounds, plus your voice.'),
};

// Language names in their own language.
const LANGUAGE_NAMES = { en: 'English', 'pt-BR': 'Português (Brasil)' };

function showMix(mix) {
  $('audio-mix-desc').textContent = MIX_DESC[mix] ?? MIX_DESC['game-mic'];
  $('audio-mix-desc').classList.toggle('warn', mix === 'pc-mic');
}

// Noise suppression on the microphone (spec audio.mic-processing): off by default;
// RNNoise carries a yellow note, since it uses more CPU (owner's decision of
// 2026-11-07).
const NOISE_DESC = {
  off: t('Removes background noise from your voice, such as fans, the keyboard and the room.'),
  speex: t('Speex is light on the CPU and removes steady noise, such as fans.'),
  rnnoise: t('RNNoise gives a better result, but uses more CPU while Laurel records.'),
};

function showNoise(noise) {
  $('mic-noise-desc').textContent = NOISE_DESC[noise] ?? NOISE_DESC.off;
  $('mic-noise-desc').classList.toggle('warn', noise === 'rnnoise');
}
$('opt-mic-noise').addEventListener('input', () => showNoise($('opt-mic-noise').value));

// The microphone (spec audio.mic): Windows' default communications device or one
// the engine lists; a chosen one that is not connected stays in the list. The
// engine opens it only while it records (A20 of the stability tests).
async function fillMicrophones(selected) {
  const select = $('opt-mic-device');
  let mics = [];
  try {
    mics = await invoke('engine_request', { method: 'listMicrophones' });
  } catch {
    // The engine may be restarting; keep Windows' default and the chosen one.
  }
  const option = (value, text) => {
    const o = document.createElement('option');
    o.value = value;
    o.textContent = text;
    return o;
  };
  const options = [option('default', t('Windows default')), ...mics.map((m) => option(m.id, m.name))];
  if (selected !== 'default' && !mics.some((m) => m.id === selected)) options.push(option(selected, t('Microphone not connected')));
  select.replaceChildren(...options);
  select.value = selected;
}

// What the microphone row says: the Bluetooth note, or a chosen microphone that is
// not connected while Laurel records.
async function showMicDevice() {
  const m = await invoke('microphone_state');
  const missing = m.state === 'missing' && m.chosen?.enabled;
  $('mic-device-desc').textContent = missing
    ? t('The chosen microphone is not connected: clips go without your voice until it is.')
    : t('A Bluetooth headset\'s microphone puts the headset in call mode, with lower sound, while Laurel records.');
  $('mic-device-desc').classList.toggle('warn', missing);
}
listen('microphone', showMicDevice);

// Notices over games (overlay.in-game): off by default, since the game leaves
// independent flip while one is on screen; when on, the row says so in yellow.
// Critical notices, while Laurel is not recording the game, show either way (A15).
// On a PC where Windows cannot keep the overlay out of recordings, only those show
// (A10).
let overlayExcluded = true;
invoke('overlay_status').then((s) => {
  overlayExcluded = s.excluded;
  showOverlay($('opt-overlay').checked);
});
function showOverlay(on) {
  if (!overlayExcluded) {
    $('overlay-desc').textContent = t('On this PC, Windows does not let Laurel keep notices out of recordings, so only important notices show, such as a game Laurel cannot record.');
    $('overlay-desc').classList.add('warn');
    return;
  }
  $('overlay-desc').textContent = on
    ? t('Some games may run a little unevenly while a notice is on screen. If you notice it, turn this off.')
    : t('A short notice in the corner of the game. Important notices, such as a game Laurel cannot record, show even when this is off.');
  $('overlay-desc').classList.toggle('warn', on);
}

// Options that only apply when another one is on stay visible but dimmed.
function dim(row, off) {
  row.classList.toggle('dim', off);
  for (const input of row.querySelectorAll('input, select')) input.disabled = off;
}

function fill(s) {
  settings = s;
  $('opt-autoclip').checked = s.autoClip;
  $('opt-autoclip-sound').checked = s.autoClipSound;
  $('opt-steam').checked = s.steamAchievements;
  $('opt-steam-ultra').checked = s.steamUltra;
  $('opt-steam-rare').checked = s.steamRare;
  $('opt-steam-any').checked = s.steamAny;
  dim($('opt-autoclip-sound').closest('.row-item'), !s.autoClip);
  dim($('opt-steam').closest('.row-item'), !s.autoClip);
  for (const id of ['opt-steam-ultra', 'opt-steam-rare', 'opt-steam-any']) dim($(id).closest('.row-item'), !(s.autoClip && s.steamAchievements));
  $('opt-overlay').checked = s.overlayNotices;
  showOverlay(s.overlayNotices);
  $('opt-sounds').checked = s.sounds;
  $('opt-volume').value = s.volume;
  $('opt-volume-value').textContent = s.volume;
  $('opt-naming').value = s.naming;
  $('naming-preview').textContent = namingPreview(s.naming);
  $('opt-limit').checked = s.limitEnabled;
  $('opt-limit-gb').value = s.limitGb;
  $('opt-session-limit').checked = s.sessionLimitEnabled;
  $('opt-session-limit-gb').value = s.sessionLimitGb;
  $('opt-recycle').checked = s.recycle;
  $('opt-min-free').value = s.minFreeGb;
  $('opt-deleted-days').value = String(s.deletedDays);
  $('opt-recording-mode').value = s.recordingMode;
  showRecordingMode(s.recordingMode, s.sessionBytesPerHour);
  $('opt-cursor').checked = s.showCursor;
  $('opt-screen').checked = s.screenRecording;
  $('opt-screen-switch').checked = s.screenGameSwitch;
  for (const row of document.querySelectorAll('.screen-option')) dim(row, !s.screenRecording);
  $('opt-limit-gb').disabled = !s.limitEnabled;
  $('opt-session-limit-gb').disabled = !s.sessionLimitEnabled;
  fillVideo(s);
  $('opt-audio-mix').value = s.audioMix;
  $('opt-mic').checked = s.micEnabled;
  dim($('opt-mic-device').closest('.row-item'), !s.micEnabled);
  fillMicrophones(s.micDevice);
  $('opt-mic-noise').value = s.micNoise;
  dim($('opt-mic-noise').closest('.row-item'), !s.micEnabled);
  showNoise(s.micNoise);
  showMicDevice();
  $('opt-updates').checked = s.checkUpdates;
  $('opt-test-versions').checked = s.testVersions;
  $('opt-language').querySelector('option[value="system"]').textContent = t('Windows language ({language})', { language: LANGUAGE_NAMES[s.systemLanguage] ?? s.systemLanguage });
  $('opt-language').value = s.language;
  $('opt-animations').checked = s.animations;
  setAnimations(s.animations);
  showMix(s.audioMix);
  fillMonitors(s.screenMonitor);
  $('opt-autostart').checked = s.autostart;
  $('startup-banner').hidden = s.autostartAsked;
  // Answered, it leaves with what it asked.
  if (!s.autostartAsked) showStartupBanner(s.autostart);
  showStorage(s.storage);
}

// Monitors for screen recording (spec capture.screen), from the engine; the empty
// value is the primary monitor, whichever it is.
async function fillMonitors(selected) {
  const select = $('opt-screen-monitor');
  let monitors = [];
  try {
    monitors = (await invoke('engine_request', { method: 'listTargets' })).filter((t) => t.target.startsWith('monitor:'));
  } catch {
    // The engine may be restarting; keep the primary monitor option.
  }
  const primary = document.createElement('option');
  primary.value = '';
  primary.textContent = t('Primary monitor');
  select.replaceChildren(primary, ...monitors.map((m) => {
    const option = document.createElement('option');
    option.value = m.id;
    option.textContent = m.label.replace(/^Monitor: /, '');
    return option;
  }));
  select.value = monitors.some((m) => m.id === selected) ? selected : '';
}

async function loadSettings() {
  fill(await invoke('get_settings'));
}

async function saveSettings() {
  const next = {
    ...settings,
    overlayNotices: $('opt-overlay').checked,
    autoClip: $('opt-autoclip').checked,
    autoClipSound: $('opt-autoclip-sound').checked,
    steamAchievements: $('opt-steam').checked,
    steamUltra: $('opt-steam-ultra').checked,
    steamRare: $('opt-steam-rare').checked,
    steamAny: $('opt-steam-any').checked,
    sounds: $('opt-sounds').checked,
    volume: Number($('opt-volume').value),
    naming: $('opt-naming').value,
    limitEnabled: $('opt-limit').checked,
    limitGb: Number($('opt-limit-gb').value) || settings.limitGb,
    sessionLimitEnabled: $('opt-session-limit').checked,
    sessionLimitGb: Number($('opt-session-limit-gb').value) || settings.sessionLimitGb,
    recycle: $('opt-recycle').checked,
    minFreeGb: Number($('opt-min-free').value),
    deletedDays: Number($('opt-deleted-days').value),
    recordingMode: $('opt-recording-mode').value,
    showCursor: $('opt-cursor').checked,
    screenRecording: $('opt-screen').checked,
    screenMonitor: $('opt-screen-monitor').value,
    screenGameSwitch: $('opt-screen-switch').checked,
    videoEncoder: $('opt-video-encoder').value,
    // A codec the chosen encoder lacks becomes H.264.
    videoCodec: $('opt-video-codec').selectedOptions[0]?.disabled ? 'h264' : $('opt-video-codec').value,
    videoPreset: $('opt-video-preset').value,
    videoRate: $('opt-video-rate').value,
    videoBitrate: Number($('opt-video-bitrate').value) || settings.videoBitrate,
    videoHeight: Number($('opt-video-height').value),
    videoFps: Number($('opt-video-fps').value),
    clipSecs: Number($('opt-clip-secs').value),
    audioMix: $('opt-audio-mix').value,
    micEnabled: $('opt-mic').checked,
    micDevice: $('opt-mic-device').value || 'default',
    micNoise: $('opt-mic-noise').value,
    checkUpdates: $('opt-updates').checked,
    testVersions: $('opt-test-versions').checked,
    language: $('opt-language').value,
    animations: $('opt-animations').checked,
  };
  try {
    fill(await invoke('set_settings', { settings: next }));
    // A new language: the window reloads with its strings, back on this page.
    if (settings.languageResolved && settings.languageResolved !== LANG) {
      try {
        sessionStorage.setItem('laurel.view', `settings:${settingsPage}`);
      } catch {
        // The window opens on the library instead.
      }
      location.reload();
      return;
    }
    $('settings-status').textContent = t('Saved');
    setTimeout(() => { $('settings-status').textContent = ''; }, 1500);
  } catch (e) {
    $('settings-status').textContent = t('Could not save: {error}', { error: e });
  }
}

for (const id of ['opt-autoclip', 'opt-autoclip-sound', 'opt-steam', 'opt-steam-ultra', 'opt-steam-rare', 'opt-steam-any', 'opt-overlay', 'opt-sounds', 'opt-volume', 'opt-naming', 'opt-limit', 'opt-limit-gb', 'opt-session-limit', 'opt-session-limit-gb', 'opt-recycle', 'opt-min-free', 'opt-deleted-days', 'opt-recording-mode', 'opt-cursor', 'opt-screen', 'opt-screen-monitor', 'opt-screen-switch',
  'opt-video-encoder', 'opt-video-codec', 'opt-video-preset', 'opt-video-rate', 'opt-video-bitrate', 'opt-video-height', 'opt-video-fps', 'opt-clip-secs', 'opt-audio-mix', 'opt-mic', 'opt-mic-device', 'opt-mic-noise', 'opt-updates', 'opt-test-versions', 'opt-language', 'opt-animations']) {
  $(id).addEventListener('change', saveSettings);
}
// At once, before it is saved.
$('opt-animations').addEventListener('change', () => setAnimations($('opt-animations').checked));
$('opt-volume').oninput = () => { $('opt-volume-value').textContent = $('opt-volume').value; };
$('opt-naming').oninput = () => { $('naming-preview').textContent = namingPreview($('opt-naming').value); };
$('preview-clip').onclick = () => invoke('preview_notice', { kind: 'clip' });
$('preview-error').onclick = () => invoke('preview_notice', { kind: 'error' });

// First run (app.startup): the installer turns start with Windows on, and the banner
// confirms it; without the installer it asks.
function showStartupBanner(on) {
  $('banner-title').textContent = on ? t('Laurel starts with Windows') : t('Start Laurel with Windows?');
  $('banner-text').textContent = on
    ? t('It waits in the tray, ready to record when you open a game. You can change this later in Settings, Startup.')
    : t('Laurel then waits in the tray, ready to record when you open a game.');
  $('banner-yes').textContent = on ? t('Keep it on') : t('Start with Windows');
  $('banner-no').textContent = on ? t('Turn it off') : t('Not now');
}

// Startup (app.startup): the Run key is the source of truth.
async function setAutostart(enabled) {
  try {
    fill(await invoke('set_autostart', { enabled }));
  } catch (e) {
    $('settings-status').textContent = t('Could not change startup: {error}', { error: e });
  }
}
$('opt-autostart').onchange = () => setAutostart($('opt-autostart').checked);
$('banner-yes').onclick = () => setAutostart(true);
$('banner-no').onclick = () => setAutostart(false);

// Capture folder (storage.location): pick, then ask whether existing items move.
let pendingFolder = null;

$('change-folder').onclick = async () => {
  const folder = await invoke('pick_folder');
  if (!folder || folder === settings.storage.folder) return;
  pendingFolder = folder;
  const items = (await invoke('library_list', {})).length;
  $('move-question').textContent = items
    ? tp(items, 'Move your clip or screenshot to {folder}?', 'Move your {n} clips and screenshots to {folder}?', { folder })
    : t('Use {folder} for new clips and screenshots?', { folder });
  $('move-no').hidden = items === 0;
  $('move-yes').textContent = items ? t('Move them') : t('Use this folder');
  $('move-confirm').hidden = false;
};

async function applyFolder(moveItems) {
  $('move-confirm').hidden = true;
  $('settings-status').textContent = moveItems ? t('Moving your files…') : t('Switching folders…');
  try {
    const result = await invoke('change_folder', { folder: pendingFolder, moveItems });
    $('settings-status').textContent = result.failed.length
      ? t('Moved {moved}; {failed} could not be moved', { moved: result.moved, failed: result.failed.length })
      : moveItems ? tp(result.moved, 'Moved {n} file', 'Moved {n} files') : t('Folder changed');
    activity(t('Capture folder changed to {folder}', { folder: pendingFolder }));
  } catch (e) {
    $('settings-status').textContent = `${e}`;
  }
  pendingFolder = null;
  loadSettings();
}

// Recently deleted (library.trash): emptied for good after a confirmation.
$('deleted-empty').onclick = () => {
  const n = settings.storage.deletedCount ?? 0;
  const { count, bytes } = settings.storage.deletedSessions;
  $('deleted-question').textContent = `${tp(n, 'Delete the {n} item in Recently deleted for good?', 'Delete the {n} items in Recently deleted for good?')} ${goneNote({ items: n, sessions: count, size: fmtSize(bytes) }, settings.recycle)}`;
  $('deleted-confirm').hidden = false;
  $('deleted-yes').focus();
  reveal($('deleted-confirm'));
};
$('deleted-no').onclick = () => { $('deleted-confirm').hidden = true; };
$('deleted-yes').onclick = async () => {
  $('deleted-confirm').hidden = true;
  try {
    const result = await invoke('library_purge', {});
    const n = result.items.length;
    if (result.failed.length) tellFailure(t('Could not delete: {error}', { error: result.failed.join('; ') }), n);
    $('settings-status').textContent = n || !result.failed.length ? tp(n, '{n} item deleted for good', '{n} items deleted for good') : '';
  } catch (e) {
    $('settings-status').textContent = t('Could not delete: {error}', { error: e });
  }
  loadSettings();
};

$('move-yes').onclick = () => applyFolder(true);
$('move-no').onclick = () => applyFolder(false);
$('move-cancel').onclick = () => { $('move-confirm').hidden = true; pendingFolder = null; };

// About (the GPL's legal notices): the license texts come from the app and from the
// runtime next to the engine; the font licenses ship with the interface.
const FONT_LICENSES = [['OFL-Cinzel.txt', 'Cinzel'], ['OFL-Figtree.txt', 'Figtree'], ['OFL-JetBrainsMono.txt', 'JetBrains Mono']];
let licenseDocs = null;

async function loadLicenses() {
  if (licenseDocs) return;
  licenseDocs = await invoke('licenses');
  for (const [file, font] of FONT_LICENSES) {
    try {
      licenseDocs.push({ title: t('{font} font: SIL Open Font License', { font }), text: await (await fetch(`fonts/${file}`)).text() });
    } catch {
      // The interface still lists the others.
    }
  }
  $('license-doc').replaceChildren(...licenseDocs.map((d, i) => new Option(d.title, String(i))));
  showLicense();
}

function showLicense() {
  $('license-text').textContent = licenseDocs?.[Number($('license-doc').value)]?.text ?? '';
  $('license-text').scrollTop = 0;
}

$('license-doc').onchange = showLicense;
$('about-source').onclick = () => invoke('open_source_page');
$('about-privacy').onclick = () => invoke('open_privacy_page').catch((e) => { $('about-privacy-text').textContent = String(e); });
$('open-logs').onclick = () => invoke('open_logs').catch((e) => { $('settings-status').textContent = `${e}`; });
$('save-logs').onclick = async () => {
  try {
    const path = await invoke('logs_export');
    $('settings-status').textContent = t('Saved in Downloads: {name}', { name: path.split(/[\\/]/).pop() });
  } catch (e) {
    $('settings-status').textContent = t('Could not save the logs: {error}', { error: e });
  }
};

// Updates (stage 6 plan): the check runs a little after the start when the setting is
// on, or here on demand; installing is always the user's choice.
let updateFound = null;

function showUpdate(text, found = updateFound) {
  updateFound = found;
  $('update-status').textContent = text;
  $('update-install').hidden = !found;
  $('update-whats-new').hidden = !found;
}

// What's new: the version's page on GitHub, with its notes (issue #35). Laurel makes the
// address from the version alone.
async function openVersionPage(version) {
  try {
    await invoke('open_version_page', { version });
  } catch (e) {
    showUpdate(String(e));
    $('update-text').textContent = String(e);
  }
}

// The banner names the version its Install and restart installs: the last one found. A
// check that fails leaves both as they were.
function nameInBanner(found) {
  $('update-title').textContent = t('Laurel {version} is ready', found);
  $('update-banner-whats-new').onclick = () => openVersionPage(found.version);
}

async function checkUpdate() {
  $('update-check').disabled = true;
  showUpdate(t('Checking…'), null);
  try {
    const r = await invoke('update_check');
    // The test versions were turned on or off meanwhile: 'update-discarded' says what
    // the page shows now.
    if (!r) return;
    showUpdate(r.available ? t('Laurel {version} is available (you have {current}).', r) : t('Laurel {current} is up to date.', r), r.available ? r : null);
    if (r.available) nameInBanner(r);
    else $('update-banner').hidden = true;
  } catch (e) {
    showUpdate(t('Could not check: {error}', { error: e }), null);
  }
  $('update-check').disabled = false;
}

// While an update downloads, neither another install nor another choice of channels.
function lockInstall(locked) {
  for (const id of ['update-install', 'update-now', 'opt-test-versions']) $(id).disabled = locked;
}

async function installUpdate() {
  lockInstall(true);
  showUpdate(t('Downloading Laurel {version}…', { version: updateFound?.version ?? '' }));
  try {
    await invoke('update_install');
  } catch (e) {
    // The version is still offered, to try again without another check, unless a check
    // or the test versions changed that meanwhile: the app says what is offered now.
    const text = e.blocked ? t('Windows blocked the installer. Try again in a few minutes.') : t('Could not install: {error}', e);
    showUpdate(text, e.offer);
    $('update-text').textContent = text;
  }
  lockInstall(false);
}

$('update-check').onclick = checkUpdate;
$('update-install').onclick = installUpdate;
$('update-now').onclick = installUpdate;
$('update-whats-new').onclick = () => openVersionPage(updateFound.version);
$('update-later').onclick = () => { $('update-banner').hidden = true; };
listen('update-available', (e) => {
  showUpdate(t('Laurel {version} is available (you have {current}).', e.payload), e.payload);
  nameInBanner(e.payload);
  $('update-banner').hidden = false;
});
// The test versions were turned on or off: the version found before is not offered.
listen('update-discarded', (e) => {
  $('update-banner').hidden = true;
  $('update-check').disabled = false;
  showUpdate(t('Not checked yet.'), null);
  if (e.payload.checkAgain) checkUpdate();
});
listen('update-progress', (e) => {
  const { received, total } = e.payload;
  const text = total ? t('Downloading… {percent}%', { percent: Math.round((received / total) * 100) }) : t('Downloading… {size} MB', { size: fmtNum(received / 1048576, 1) });
  $('update-status').textContent = text;
  $('update-text').textContent = text;
});
invoke('update_info').then((info) => {
  if (!info.configured) {
    $('update-status').textContent = t('Updates are not set up in this build.');
    $('update-check').disabled = true;
  }
});

window.openSettings = (page) => {
  const inSettings = !$('view-settings').hidden;
  if (!$('view-viewer').hidden) leaveViewer();
  showView('settings');
  if (page && inSettings) goToPage(page);
  else if (page) showPage(page);
  loadSettings();
};
showPage('recording');
listen('storage-state', (e) => settings && showStorage(e.payload));
listen('engine-state', (e) => {
  if (settings && e.payload.state === 'ready') {
    fillVideo(settings, e.payload.info);
    fillMicrophones($('opt-mic-device').value || settings.micDevice);
  }
});
listen('library-changed', () => { if (!$('view-settings').hidden) loadSettings(); });

loadSettings();
