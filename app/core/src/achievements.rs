//! The rules of the Steam achievements (spec autoclip.steam-achievements): which
//! game's are watched, which unlocks count, and what one that counts is saved as: a clip
//! or, while the game's session is recorded, a marker in it (spec clip.bookmarks).

use crate::clip::{answer, Answer, Recording};
use crate::games::GameId;
use crate::settings::Settings;

/// Under these shares of the players, in percent, an achievement is rare or ultra rare.
const RARE: f64 = 10.0;
const ULTRA_RARE: f64 = 5.0;

/// The Steam app whose achievements should be watched now, if any: the current game's,
/// while it is recorded, as clips or as a whole session.
pub fn watched(settings: &Settings, recording: &Recording, game: Option<&GameId>) -> Option<u32> {
    let on = settings.auto_clip && settings.steam_achievements;
    if !on || !matches!(answer(recording), Answer::Clip | Answer::Marker) {
        return None;
    }
    let game = game.filter(|game| game.source == "steam" && !settings.steam_excluded.iter().any(|out| out.key == game.key))?;
    game.key.strip_prefix("steam:")?.parse().ok()
}

/// The event that makes an unlock count: ultra rare, rare or any, by the settings and
/// the share of players who have the achievement (an unknown share only matches "any").
pub fn counts_as(settings: &Settings, percent: Option<f64>) -> Option<&'static str> {
    let under = |limit: f64| percent.is_some_and(|p| p < limit);
    if settings.steam_ultra && under(ULTRA_RARE) {
        Some("ultra-rare")
    } else if settings.steam_rare && under(RARE) {
        Some("rare")
    } else if settings.steam_any {
        Some("any")
    } else {
        None
    }
}

/// What an unlock that counts is saved as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SavedAs {
    /// A clip, asked for some seconds later to show what follows.
    Clip,
    /// A marker in the session, at the moment of the unlock.
    Marker,
    /// Another game took the capture meanwhile: its session has nothing to do with the
    /// unlock, and there is no replay buffer to save a clip of.
    Nothing,
}

/// What an unlock in the game `key` is saved as, told while `current` is the game detected.
pub fn saved_as(recording: &Recording, current: Option<&GameId>, key: &str) -> SavedAs {
    match answer(recording) {
        Answer::Marker if current.is_some_and(|game| game.key == key) => SavedAs::Marker,
        Answer::Marker => SavedAs::Nothing,
        Answer::Clip | Answer::Refused(_) => SavedAs::Clip,
    }
}
