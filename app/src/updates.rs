//! Updates through the Tauri updater (stage 6 plan): when the setting is on, Laurel asks
//! the public repository whether a newer version exists, a little after it starts and
//! when the user asks in About. It asks the stable channel and, when the user turned the
//! test versions on, the test channel too (issue #34); which version it offers is
//! decided by laurel_app_core::updates. A version is downloaded and installed only when
//! the user asks, and its signature must match the project's public key (plugins.updater
//! in tauri.conf.json), whichever channel it came from; the installer then closes Laurel
//! and opens the new version. The installer stays in the temporary folder, and the new
//! version deletes it a little after it starts (laurel_app_core::updates).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use laurel_app_core::updates::{self, blocked_by_windows, choose, clean_updater_folders, manifests, Channel, Step, Version};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, Url};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::engine::Engine;
use crate::i18n::t;
use crate::log::log;
use crate::settings::Store;

/// How long after the start the cleanup and the automatic check wait, so they never
/// slow the start. The installer of an update opens the new Laurel as its last step,
/// still running, and Windows does not delete a program in use: by then it has ended.
const AFTER_START: Duration = Duration::from_secs(15);

/// How long a channel has to answer a check, so that one that hangs does not hold what
/// the other one answered.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(30);

/// The update the last check found, kept for the install, with its channel.
pub type Pending = Mutex<updates::Pending<(Channel, Update)>>;

/// The round of the channels now (laurel_app_core::updates::Pending).
fn round(app: &AppHandle) -> u32 {
    app.state::<Pending>().lock().unwrap().round()
}

/// The updater's part of tauri.conf.json.
fn config(app: &AppHandle) -> &Value {
    app.config().plugins.0.get("updater").unwrap_or(&Value::Null)
}

/// Whether this build can check: it carries the project's public key.
pub fn configured(app: &AppHandle) -> bool {
    config(app)["pubkey"].as_str().is_some_and(|key| !key.trim().is_empty())
}

/// Asks one channel, by the address of its manifest, for a version newer than this one.
async fn ask(app: &AppHandle, manifest: &str) -> tauri_plugin_updater::Result<Option<(Version, Update)>> {
    let updater = app.updater_builder().endpoints(vec![Url::parse(manifest)?])?.timeout(ANSWER_TIMEOUT).build()?;
    Ok(match updater.check().await? {
        Some(update) => Some((Version::parse(&update.version)?, update)),
        None => None,
    })
}

/// An update, as the windows get it when it is offered.
fn offer(app: &AppHandle, (channel, update): &(Channel, Update)) -> Value {
    json!({ "available": true, "version": update.version, "channel": channel.to_string(), "notes": update.body, "current": app.package_info().version.to_string() })
}

/// Asks the update channels the user follows; the answer says whether a newer version
/// exists. None when the user turned the test versions on or off meanwhile: the answer
/// was about the channels of before, and is dropped.
pub async fn check(app: &AppHandle) -> Result<Option<Value>, String> {
    let current = &app.package_info().version;
    if !configured(app) {
        return Err(t!("updates are not set up in this build"));
    }
    // Read before the setting, which is saved before `discard` begins a new round.
    let began = round(app);
    let test_versions = app.state::<Arc<Store>>().get().test_versions;
    let mut answers = vec![];
    for (channel, manifest) in manifests(config(app)["endpoints"][0].as_str().unwrap_or_default(), test_versions) {
        if round(app) != began {
            break;
        }
        let answer = ask(app, &manifest).await;
        if let Err(e) = &answer {
            log!("updates: the {channel} channel failed: {e}");
        }
        answers.push((channel, answer));
    }
    let pending = app.state::<Pending>();
    let mut pending = pending.lock().unwrap();
    let Some(outcome) = pending.finish(began, choose(current, answers)) else {
        log!("updates: the test versions were turned on or off during a check; its answer is dropped");
        return Ok(None);
    };
    let result = match outcome.map_err(|e| e.to_string())? {
        Some(found) => offer(app, found),
        None => json!({ "available": false, "current": current.to_string() }),
    };
    log!("updates: {result}");
    Ok(Some(result))
}

/// The user turned the test versions on or off, and the setting says so: the version
/// already found, the answer of a check under way and a download no longer count. The
/// windows hear it as "update-discarded", which says whether to check again at once;
/// otherwise the next check is the user's.
pub fn discard(app: &AppHandle, check_again: bool) {
    if !configured(app) {
        return;
    }
    app.state::<Pending>().lock().unwrap().channels_changed();
    let _ = app.emit("update-discarded", json!({ "checkAgain": check_again }));
}

/// Why an install failed.
pub struct Failure {
    error: String,
    /// Windows did not let the installer open (A40 of the stability tests).
    blocked: bool,
}

impl<T: ToString> From<T> for Failure {
    fn from(error: T) -> Failure {
        Failure { error: error.to_string(), blocked: false }
    }
}

impl Failure {
    /// The updater's error in `step`, which also goes to the log, with the system's code.
    fn of_updater(step: Step, e: &tauri_plugin_updater::Error) -> Failure {
        log!("updates: install failed: {e}");
        let code = match e {
            tauri_plugin_updater::Error::Io(e) => e.raw_os_error(),
            _ => None,
        };
        Failure { error: e.to_string(), blocked: blocked_by_windows(step, code) }
    }
}

/// Installs the update found by the last check, which closes Laurel. When that fails,
/// the error says why ("error"), whether Windows blocked the installer ("blocked") and
/// what is offered now ("offer"): the same version, to try again without another check,
/// unless the channels changed or a check ended meanwhile.
pub async fn install(app: &AppHandle) -> Result<(), Value> {
    let (began, update) = {
        let pending = app.state::<Pending>();
        let mut pending = pending.lock().unwrap();
        (pending.round(), pending.install())
    };
    let outcome = match update {
        Some((_, update)) => {
            let outcome = download_and_open(app, began, update).await;
            app.state::<Pending>().lock().unwrap().install_failed();
            outcome
        }
        None => Err("no update to install: check again".into()),
    };
    outcome.map_err(|failure| {
        let pending = app.state::<Pending>();
        let pending = pending.lock().unwrap();
        json!({ "error": failure.error, "blocked": failure.blocked, "offer": pending.offered().map(|found| offer(app, found)) })
    })
}

/// Downloads `update`, which a check of the round `began` found, checks its signature
/// and runs its installer. Progress goes to the windows as "update-progress". It only
/// comes back when something failed.
///
/// Before the installer runs, the engine is asked to quit (A21 of the stability
/// tests): the installer force-stops whatever still runs from Laurel's folder, which
/// left no word in engine.log about how the engine ended. If the installer does not
/// start, the engine runs again.
async fn download_and_open(app: &AppHandle, began: u32, update: Update) -> Result<(), Failure> {
    log!("updates: installing {}", update.version);
    let emitter = app.clone();
    let mut received = 0u64;
    let on_chunk = move |chunk: usize, total: Option<u64>| {
        received += chunk as u64;
        if round(&emitter) == began {
            let _ = emitter.emit("update-progress", json!({ "received": received, "total": total }));
        }
    };
    let downloaded = update.download(on_chunk, || log!("updates: downloaded, checking the signature")).await;
    let bytes = downloaded.map_err(|e| Failure::of_updater(Step::Download, &e))?;
    // The page locks the option during an install, but not after it reloads (a new
    // language).
    if round(app) != began {
        log!("updates: the test versions were turned on or off during the download; {} is not installed", update.version);
        return Err("the test versions were turned on or off: check again".into());
    }
    let engine = app.state::<Engine>().inner().clone();
    let stopping = app.clone();
    tauri::async_runtime::spawn_blocking(move || crate::stop_engine(&stopping)).await?;
    log!("updates: engine stopped; running the installer");
    // On success the installer starts and this process exits here.
    update.install(&bytes).map_err(|e| {
        let failure = Failure::of_updater(Step::Open, &e);
        engine.resume();
        failure
    })
}

/// Deletes what the updates already installed left in the temporary folder, and says
/// so in app.log when there was something to delete. Nothing is shown to the user.
fn clean_installed(app: &AppHandle) {
    let cleaned = match clean_updater_folders(&std::env::temp_dir(), &app.package_info().version) {
        Ok(cleaned) => cleaned,
        Err(e) => return log!("updates: the temporary folder could not be read: {e}"),
    };
    if cleaned.is_empty() {
        return;
    }
    let reasons: String = cleaned.failed.iter().map(|(folder, e)| format!("; {folder}: {e}")).collect();
    log!("updates: folders of installed updates deleted: {} ({:.1} MB); could not be deleted: {}{reasons}", cleaned.folders, cleaned.bytes as f64 / 1e6, cleaned.failed.len());
}

/// What waits for a little after the start: the cleanup, always, and the check, when
/// the setting is on; a newer version is announced to the windows as
/// "update-available".
pub fn after_start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(AFTER_START);
        clean_installed(&app);
        if !app.state::<Arc<Store>>().get().check_updates {
            log!("updates: the check is off in the settings");
            return;
        }
        if !configured(&app) {
            log!("updates: not set up in this build (no public key)");
            return;
        }
        if let Ok(Some(result)) = tauri::async_runtime::block_on(check(&app)) {
            if result["available"] == true {
                let _ = app.emit("update-available", result);
            }
        }
    });
}
