//! The rules of the updates (spec app.updates), without Tauri or the network.
//!
//! The update channels (issue #34 of the private repository): each channel has a
//! manifest in the same folder, which announces its newest version. Everyone follows
//! the stable one, and the user may turn the test versions on, which adds the other.
//!
//! The pages of the public repository that the app opens in the browser: a version's,
//! for What's new (issue #35), and the privacy page (issue #36).
//!
//! The folders the updater leaves in the temporary folder (issue #30): for each update,
//! tauri-plugin-updater makes `Laurel-<version>-updater-<random>` there, with the
//! installer it downloaded, `Laurel-<version>-installer.exe`, and Laurel exits as soon
//! as the installer opens, so nothing deletes the two. Once Laurel runs that version or
//! a later one, they have done their work and go.

use std::io::ErrorKind;
use std::path::Path;

pub use semver::Version;

/// The public repository: Laurel's source code, and a page for each version.
pub const REPOSITORY: &str = "https://github.com/GabriPires/laurel";

/// The file name of the test channel's manifest, which sits beside the stable one's.
/// tools/sign-release.sh reads it from this line.
const TEST_MANIFEST: &str = "latest-test.json";

/// An update channel: the line of versions Laurel follows to find a newer one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    Stable,
    Test,
}

/// The channel's name in the log.
impl std::fmt::Display for Channel {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            Channel::Stable => "stable",
            Channel::Test => "test",
        })
    }
}

/// The channels a check asks, each with the address of its manifest. `stable` is the
/// address of the stable channel's; the test channel's differs in the file name only.
pub fn manifests(stable: &str, test_versions: bool) -> Vec<(Channel, String)> {
    let mut channels = vec![(Channel::Stable, stable.to_string())];
    if test_versions {
        let folder = &stable[..stable.rfind('/').map_or(0, |slash| slash + 1)];
        channels.push((Channel::Test, format!("{folder}{TEST_MANIFEST}")));
    }
    channels
}

/// What a channel answered: the version its manifest announces, with what installs it
/// (`T`), or None when it has nothing newer; or why it could not be asked.
pub type Answer<T, E> = Result<Option<(Version, T)>, E>;

/// What to offer to Laurel `current` from the answers of the channels asked: the newest
/// version of them all, if it is newer than `current`, with its channel. The same
/// version on both comes from the stable channel.
///
/// None means that Laurel is up to date, which takes the stable channel's answer: with
/// nothing to offer and that channel failing, the result is its error. A failure of the
/// test channel changes nothing here, so whoever asked the channels logs it.
pub fn choose<T, E>(current: &Version, answers: Vec<(Channel, Answer<T, E>)>) -> Result<Option<(Channel, T)>, E> {
    let mut best: Option<(Version, Channel, T)> = None;
    let mut stable_error = None;
    for (channel, answer) in answers {
        match answer {
            Ok(Some((version, update))) => {
                let better = best.as_ref().is_none_or(|(other, ..)| version > *other || (version == *other && channel == Channel::Stable));
                if version > *current && better {
                    best = Some((version, channel, update));
                }
            }
            Ok(None) => {}
            Err(e) if channel == Channel::Stable => stable_error = Some(e),
            Err(_) => {}
        }
    }
    match (best, stable_error) {
        (Some((_, channel, update)), _) => Ok(Some((channel, update))),
        (None, Some(e)) => Err(e),
        (None, None) => Ok(None),
    }
}

/// The address of a version's page in the public repository, where its notes are
/// (issue #35). The version comes from a manifest, so it must be one and nothing more:
/// None for any other text, which could lead the address elsewhere.
pub fn version_page(version: &str) -> Option<String> {
    let version = Version::parse(version).ok()?;
    Some(format!("{REPOSITORY}/releases/tag/v{version}"))
}

/// The address of the privacy page in the public repository, PRIVACY.md, for an
/// interface in `language` (issue #36). The page is in English, then in Portuguese, and
/// pt-BR opens it at the Portuguese part. It is the page as it is now, not as it was
/// when this version came out: a correction reaches everyone.
pub fn privacy_page(language: &str) -> String {
    let part = if language == "pt-BR" { "#privacidade" } else { "" };
    format!("{REPOSITORY}/blob/main/PRIVACY.md{part}")
}

/// What the checks found, kept for the install. The user may turn the test versions on
/// or off at any moment: what was found on the channels of before is not offered, and a
/// check still asking them does not count. The rounds tell the two apart: a new one
/// begins at each change.
///
/// What was found stays through an install, so that one that fails can be tried again
/// without another check (A40 of the stability tests); one that succeeds ends Laurel.
#[derive(Debug)]
pub struct Pending<T> {
    update: Option<T>,
    installing: bool,
    round: u32,
}

impl<T> Default for Pending<T> {
    fn default() -> Pending<T> {
        Pending { update: None, installing: false, round: 0 }
    }
}

impl<T: Clone> Pending<T> {
    /// The current round. A check reads it before the setting, and whatever still has
    /// an older one is about the channels of before.
    pub fn round(&self) -> u32 {
        self.round
    }

    /// A check that began in `round` ended: keeps the update it offers. None when the
    /// channels changed meanwhile, and the outcome, an error too, is dropped. A check
    /// that failed leaves the update found before.
    pub fn finish<E>(&mut self, round: u32, outcome: Result<Option<T>, E>) -> Option<Result<Option<&T>, E>> {
        if round != self.round {
            return None;
        }
        Some(outcome.map(|update| {
            self.update = update;
            self.update.as_ref()
        }))
    }

    /// The update offered to the user now.
    pub fn offered(&self) -> Option<&T> {
        self.update.as_ref()
    }

    /// Begins an install: the update to install, or None when there is none or another
    /// install is under way. Whoever gets one calls `install_failed` if it fails.
    pub fn install(&mut self) -> Option<T> {
        if self.installing {
            return None;
        }
        let update = self.update.clone()?;
        self.installing = true;
        Some(update)
    }

    /// The install under way failed. Its update is still offered, unless the channels
    /// changed or a check ended meanwhile: then it is what they left.
    pub fn install_failed(&mut self) {
        self.installing = false;
    }

    /// The user turned the test versions on or off, and the setting already says so.
    pub fn channels_changed(&mut self) {
        self.update = None;
        self.round += 1;
    }
}

/// Where an install failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Downloading the installer and checking its signature.
    Download,
    /// Opening the installer.
    Open,
}

/// Windows' ERROR_ACCESS_DENIED, which is also what ShellExecuteW answers
/// (SE_ERR_ACCESSDENIED) for a program it may not open.
const ACCESS_DENIED: i32 = 5;

/// Whether an install failed because Windows did not let the installer open, by where
/// it failed and the system's error code, if the error has one (A40). Smart App Control
/// does that to an installer the cloud does not know yet, and a later try may work; an
/// antivirus or another policy gives the same code. Never by the error's text, which is
/// in the language of Windows.
pub fn blocked_by_windows(step: Step, os_error: Option<i32>) -> bool {
    step == Step::Open && os_error == Some(ACCESS_DENIED)
}

/// What a cleanup did.
#[derive(Debug, Default)]
pub struct Cleaned {
    /// The folders deleted.
    pub folders: usize,
    /// The size of the installers deleted.
    pub bytes: u64,
    /// The names of the folders that could not be deleted, or whose installer could
    /// not, each with the reason. The next cleanup tries them again.
    pub failed: Vec<(String, std::io::Error)>,
}

impl Cleaned {
    /// Whether there was nothing to delete, and so nothing to say in the log.
    pub fn is_empty(&self) -> bool {
        self.folders == 0 && self.bytes == 0 && self.failed.is_empty()
    }
}

/// The version in the name of a folder of the updater, when it is `current` or an
/// older one: its installer has run. None for a newer version, whose update may be
/// under way, and for any name the updater does not make.
pub fn installed_version<'a>(folder: &'a str, current: &Version) -> Option<&'a str> {
    let (version, random) = folder.strip_prefix("Laurel-")?.rsplit_once("-updater-")?;
    if random.is_empty() || !random.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    (Version::parse(version).ok()? <= *current).then_some(version)
}

/// Deletes from `temp` the updater's folders of the versions already installed, where
/// `current` is the one running. Only what the updater put there goes: the installer
/// and then the folder, if that leaves it empty. A folder that cannot be deleted does
/// not stop the others. An error means that `temp` itself could not be read.
pub fn clean_updater_folders(temp: &Path, current: &Version) -> std::io::Result<Cleaned> {
    let mut cleaned = Cleaned::default();
    for entry in std::fs::read_dir(temp)?.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let Some(version) = installed_version(name, current) else { continue };
        // A link to a folder is not the updater's either, and is not followed.
        if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        if let Err(e) = delete(&entry.path(), version, &mut cleaned) {
            cleaned.failed.push((name.to_string(), e));
        }
    }
    Ok(cleaned)
}

/// Deletes one folder of the updater, and counts what went.
fn delete(folder: &Path, version: &str, cleaned: &mut Cleaned) -> std::io::Result<()> {
    let installer = folder.join(format!("Laurel-{version}-installer.exe"));
    match std::fs::symlink_metadata(&installer) {
        Ok(file) if file.is_file() => {
            std::fs::remove_file(&installer)?;
            cleaned.bytes += file.len();
        }
        Ok(_) => {}
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    match std::fs::remove_dir(folder) {
        Ok(()) => cleaned.folders += 1,
        // Something that is not the updater's is in there: both stay.
        Err(e) if e.kind() == ErrorKind::DirectoryNotEmpty => {}
        Err(e) => return Err(e),
    }
    Ok(())
}
