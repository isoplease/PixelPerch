//! The media keys on the dock (`[taskbar] media`, the fork's own): the track
//! before, play or pause, the next one. They stay there whether something plays
//! or not, and go to the player the Music tab shows.
//!
//! While a fullscreen app or video has the screen their dock is on, they are on
//! another screen's dock (`shows_on`): that is when they are out of reach.

use windows::Win32::UI::Input::KeyboardAndMouse::{VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK};

use crate::config::{Rgba, Theme};
use crate::events::EventSender;
use crate::i18n::tr;
use crate::layout::RectF;
use crate::music::session::MusicService;
use crate::music::{MediaSnapshot, MusicAction};
use crate::ui::painter::Painter;

const GLYPH_PREV: char = '\u{E892}';
const GLYPH_PLAY: char = '\u{E768}';
const GLYPH_PAUSE: char = '\u{E769}';
const GLYPH_NEXT: char = '\u{E893}';
const ICON: f32 = 14.0;
const PLAY_ICON: f32 = 17.0;
/// While there is no player to press for.
const IDLE_ALPHA: u8 = 0x80;

/// One of the three.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    Prev,
    Play,
    Next,
}

/// In their order along the dock.
pub const KEYS: [Key; 3] = [Key::Prev, Key::Play, Key::Next];

impl Key {
    fn action(self) -> MusicAction {
        match self {
            Key::Prev => MusicAction::Prev,
            Key::Play => MusicAction::PlayPause,
            Key::Next => MusicAction::Next,
        }
    }

    /// The same key on a keyboard.
    fn code(self) -> u16 {
        match self {
            Key::Prev => VK_MEDIA_PREV_TRACK.0,
            Key::Play => VK_MEDIA_PLAY_PAUSE.0,
            Key::Next => VK_MEDIA_NEXT_TRACK.0,
        }
    }
}

/// What the keys show of the player.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Player {
    #[default]
    None,
    Paused,
    Playing,
}

/// The player's track, as far as the dock shows it.
#[derive(Clone, PartialEq, Debug)]
struct Track {
    playing: bool,
    title: String,
    artist: String,
}

#[derive(Default)]
pub struct Media {
    /// Only while the keys are switched on.
    service: Option<MusicService>,
    track: Option<Track>,
}

impl Media {
    /// Listens for players while the keys are on.
    pub fn follow(&mut self, on: bool, tx: &EventSender) {
        if !on {
            *self = Media::default();
        } else if self.service.is_none() {
            self.service = Some(MusicService::start(tx.clone()));
        }
    }

    /// What plays now; whether the dock shows it differently. A player tells of
    /// its place in the track all the time, which changes nothing here.
    pub fn take(&mut self, now: Option<&MediaSnapshot>) -> bool {
        if self.service.is_none() {
            return false;
        }
        let before = self.player();
        self.track = now.map(|s| Track { playing: s.playing, title: s.title.clone(), artist: s.artist.clone() });
        self.player() != before
    }

    pub fn player(&self) -> Player {
        match &self.track {
            None => Player::None,
            Some(t) if t.playing => Player::Playing,
            Some(_) => Player::Paused,
        }
    }

    /// Without a player Windows knows of, the key itself is pressed: some older
    /// ones listen only to that.
    pub fn press(&self, key: Key) {
        match &self.service {
            Some(s) if self.track.is_some() => s.act(key.action()),
            _ => crate::controls::system::send_keys(&[key.code()]),
        }
    }

    pub fn tip(&self, key: Key) -> String {
        match (key, &self.track) {
            (Key::Prev, _) => tr("Previous track").into(),
            (Key::Next, _) => tr("Next track").into(),
            (Key::Play, Some(t)) if !t.title.is_empty() => words(&t.title, &t.artist),
            (Key::Play, _) => tr("Play or pause").into(),
        }
    }
}

/// "Title · Artist", or the title alone.
fn words(title: &str, artist: &str) -> String {
    if artist.is_empty() { title.into() } else { format!("{title} · {artist}") }
}

/// Where each key is in the `cell` they share, `pad` in from its ends.
pub fn keys_in(cell: RectF, vertical: bool, pad: f32) -> [(Key, RectF); 3] {
    let long = if vertical { cell.h } else { cell.w };
    let len = (long - 2.0 * pad) / KEYS.len() as f32;
    let mut at = pad;
    KEYS.map(|k| {
        let r = if vertical { RectF { y: cell.y + at, h: len, ..cell } } else { RectF { x: cell.x + at, w: len, ..cell } };
        at += len;
        (k, r)
    })
}

/// Whether dock `i` has the keys. Each dock is given as whether they belong
/// there (`home`) and whether a fullscreen app has sent it away (`gone`): once
/// all they belong to are gone, the first one left has them.
pub fn shows_on(docks: &[(bool, bool)], i: usize) -> bool {
    let Some(&(home, _)) = docks.get(i) else { return false };
    home || guest(docks) == Some(i)
}

/// The dock that has them for now without being their own.
pub fn guest(docks: &[(bool, bool)]) -> Option<usize> {
    let away = docks.iter().any(|d| d.0) && docks.iter().filter(|d| d.0).all(|d| d.1);
    away.then(|| docks.iter().position(|d| !d.1)).flatten()
}

pub fn draw(p: &mut Painter, keys: [(Key, RectF); 3], player: Player, theme: &Theme) {
    let c = theme.text;
    let color = if player == Player::None { Rgba(c.0, c.1, c.2, IDLE_ALPHA) } else { c };
    for (key, cell) in keys {
        let (glyph, size) = match key {
            Key::Prev => (GLYPH_PREV, ICON),
            Key::Play if player == Player::Playing => (GLYPH_PAUSE, PLAY_ICON),
            Key::Play => (GLYPH_PLAY, PLAY_ICON),
            Key::Next => (GLYPH_NEXT, ICON),
        };
        p.icon(glyph, cell, size, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: bool = true;
    const GONE: bool = true;

    #[test]
    fn a_fullscreen_app_over_their_dock_sends_the_keys_to_the_other_screen() {
        let on = |docks: &[(bool, bool)]| (0..docks.len()).filter(|i| shows_on(docks, *i)).collect::<Vec<_>>();
        assert_eq!(on(&[(HOME, !GONE), (!HOME, !GONE)]), [0]);
        assert_eq!(on(&[(HOME, GONE), (!HOME, !GONE)]), [0, 1], "their own isn't on screen");
        assert_eq!(on(&[(HOME, !GONE), (!HOME, GONE)]), [0], "fullscreen on the other one");
        // The other way round, when they were picked for the second screen.
        assert_eq!(on(&[(!HOME, !GONE), (HOME, GONE)]), [0, 1]);
        // Nowhere else to go.
        assert_eq!(guest(&[(HOME, GONE)]), None);
        assert_eq!(guest(&[(HOME, GONE), (!HOME, GONE)]), None);
        // On every dock already.
        assert_eq!(guest(&[(HOME, GONE), (HOME, !GONE)]), None);
        assert_eq!(on(&[(HOME, GONE), (!HOME, GONE), (!HOME, !GONE)]), [0, 2]);
    }

    #[test]
    fn the_keys_share_their_cell_evenly() {
        let cell = RectF { x: 100.0, y: 0.0, w: 96.0, h: 48.0 };
        let keys = keys_in(cell, false, 3.0);
        assert_eq!(keys.map(|(k, _)| k), KEYS);
        assert_eq!(keys.map(|(_, r)| (r.x, r.w, r.h)), [(103.0, 30.0, 48.0), (133.0, 30.0, 48.0), (163.0, 30.0, 48.0)]);
        let down = keys_in(RectF { x: 0.0, y: 100.0, w: 48.0, h: 96.0 }, true, 3.0);
        assert_eq!(down.map(|(_, r)| (r.y, r.h, r.w)), [(103.0, 30.0, 48.0), (133.0, 30.0, 48.0), (163.0, 30.0, 48.0)]);
    }

    #[test]
    fn the_tip_names_the_track_and_its_artist() {
        assert_eq!(words("Song", "Band"), "Song · Band");
        assert_eq!(words("Song", ""), "Song");
    }
}
