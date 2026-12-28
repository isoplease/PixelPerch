//! The media keys on the dock (`[taskbar] media`, the fork's own): the icon of
//! the app that plays, whose click opens its window, then the track before, play
//! or pause, the next one. They stay there whether something plays or not, and
//! go to the player the Music tab shows.
//!
//! While something plays, a soft light in the colour of its cover, and hues
//! next to it, breathes behind them (`render/glow.rs`).
//!
//! One dock has them: the main screen's, or the second one's when they were
//! picked for it. While a fullscreen app or video has that screen, they are on
//! another one's dock (`shows_on`): that is when they are out of reach.

use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK};

use super::bar::centred;
use super::layout::MEDIA_APP;
use super::tasks::{self, TaskWindow};
use super::{Host, icons, pins, winwatch};
use crate::config::{Rgba, Theme};
use crate::events::EventSender;
use crate::i18n::tr;
use crate::layout::RectF;
use crate::music::panel::app_name;
use crate::music::session::MusicService;
use crate::music::{MediaSnapshot, MusicAction};
use crate::render::image::accent_from_pixels;
use crate::ui::painter::Painter;

const GLYPH_PREV: char = '\u{E892}';
const GLYPH_PLAY: char = '\u{E768}';
const GLYPH_PAUSE: char = '\u{E769}';
const GLYPH_NEXT: char = '\u{E893}';
/// In the app's place while nothing plays: a note.
const GLYPH_MUSIC: char = '\u{E8D6}';
const ICON: f32 = 12.0;
const PLAY_ICON: f32 = 15.0;
/// The app's icon: as large as the tray's.
const APP_ICON: f32 = 16.0;
/// While there is no player to press for.
const IDLE_ALPHA: u8 = 0x80;

/// One of the parts.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    /// The app that plays.
    App,
    Prev,
    Play,
    Next,
}

/// In their order along the dock.
pub const KEYS: [Key; 4] = [Key::App, Key::Prev, Key::Play, Key::Next];

impl Key {
    /// What it asks of the player, and the same key on a keyboard.
    fn does(self) -> Option<(MusicAction, u16)> {
        match self {
            Key::App => None,
            Key::Prev => Some((MusicAction::Prev, VK_MEDIA_PREV_TRACK.0)),
            Key::Play => Some((MusicAction::PlayPause, VK_MEDIA_PLAY_PAUSE.0)),
            Key::Next => Some((MusicAction::Next, VK_MEDIA_NEXT_TRACK.0)),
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

/// What a dock draws of them.
#[derive(Clone, Default)]
pub struct Shown {
    pub player: Player,
    /// The app that plays; `None` when its icon can't be found.
    pub icon: Option<ID2D1Bitmap1>,
    /// The light behind them; none while nothing plays.
    pub glow: Option<Rgba>,
    /// It is the user's own colour: then that one alone.
    pub plain: bool,
    /// How strong it is (0 to 1).
    pub strength: f32,
}

/// The player's track, as far as the dock shows it.
#[derive(Clone, PartialEq, Debug)]
struct Track {
    /// The app's id, as it gives it to Windows.
    app: String,
    playing: bool,
    title: String,
    artist: String,
    /// The cover's colour, when it has one.
    accent: Option<Rgba>,
}

#[derive(Default)]
pub struct Media {
    /// Only while the keys are switched on.
    service: Option<MusicService>,
    track: Option<Track>,
    /// The colour of an app's icon, for tracks without a cover: read once.
    icon_color: Option<(String, Option<Rgba>)>,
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
        self.service.is_some() && self.see(now)
    }

    fn see(&mut self, now: Option<&MediaSnapshot>) -> bool {
        let looks = |m: &Self| (m.player(), m.track.as_ref().map(|t| (t.app.clone(), t.accent)));
        let before = looks(self);
        self.track = now.map(|s| Track { app: s.app_id.clone(), playing: s.playing, title: s.title.clone(), artist: s.artist.clone(), accent: s.accent });
        looks(self) != before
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
        let Some((action, code)) = key.does() else { return };
        match &self.service {
            Some(s) if self.track.is_some() => s.act(action),
            _ => crate::controls::system::send_keys(&[code]),
        }
    }

    /// The colour of the icon `key` has, from the first of `sources` that can be
    /// read; `None` when it is grey.
    fn icon_color(&mut self, key: &str, sources: &[String]) -> Option<Rgba> {
        const PX: i32 = 32;
        match &self.icon_color {
            Some((of, c)) if of == key => *c,
            _ => {
                let c = sources.iter().find_map(|s| icons::icon_pixels(s, PX).ok()).and_then(|(_, _, px)| accent_from_pixels(&px));
                self.icon_color = Some((key.into(), c));
                c
            }
        }
    }

    pub fn tip(&self, key: Key) -> String {
        match (key, &self.track) {
            (Key::App, Some(t)) => app_name(&t.app),
            (Key::App, None) => tr("Nothing playing").into(),
            (Key::Prev, _) => tr("Previous track").into(),
            (Key::Next, _) => tr("Next track").into(),
            (Key::Play, Some(t)) if !t.title.is_empty() => words(&t.title, &t.artist),
            (Key::Play, _) => tr("Play or pause").into(),
        }
    }
}

/// The window the player `app` shows its track `title` in, of `windows` (the
/// front one first). A browser has several, and names the page in front in the
/// title; else it is the app's first. `None` when it has no window.
fn window_of(windows: &[&TaskWindow], app: &str, title: &str) -> Option<isize> {
    let app = app.to_lowercase();
    let own = |w: &TaskWindow| w.aumid.as_ref().is_some_and(|a| !a.is_empty() && a.to_lowercase() == app);
    // "Spotify.exe", "Chrome", "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify".
    // A website installed as an app is only its own windows, never the browser's.
    let by_program = |w: &TaskWindow| {
        let exe = w.exe.rsplit(['\\', '/']).next().unwrap_or_default().to_lowercase();
        let stem = exe.strip_suffix(".exe").unwrap_or(&exe);
        !stem.is_empty()
            && !tasks::is_web_app(&app)
            && !w.aumid.as_deref().is_some_and(tasks::is_web_app)
            && app.split(|c: char| !c.is_alphanumeric()).any(|t| t == stem)
    };
    let its: Vec<&TaskWindow> = windows.iter().copied().filter(|w| own(w)).chain(windows.iter().copied().filter(|w| !own(w) && by_program(w))).collect();
    let title = title.trim().to_lowercase();
    let shows_it = |w: &&&TaskWindow| !title.is_empty() && w.title.to_lowercase().contains(&title);
    its.iter().find(shows_it).or(its.first()).map(|w| w.hwnd)
}

impl Host {
    /// What dock `i` draws of the media keys: the app's icon is its button's.
    pub(super) fn media_shown(&mut self, i: usize) -> Shown {
        let player = self.media.player();
        let Some(track) = &self.media.track else { return Shown::default() };
        let cover = track.accent;
        let windows: Vec<&TaskWindow> = self.tasks.handles().filter_map(|h| self.tasks.window(h)).collect();
        let group = window_of(&windows, &track.app, &track.title).and_then(|h| self.tasks.group_of(h)).map(|g| self.tasks.groups()[g].clone());
        let (key, sources) = match group {
            Some(g) => (g.key.clone(), self.icon_sources(&g)),
            None if pins::valid_app_id(&track.app) => (format!("media:{}", track.app), vec![format!("shell:AppsFolder\\{}", track.app)]),
            None => (String::new(), Vec::new()),
        };
        let px = icons::native_icon_px(APP_ICON, self.bars[i].monitor.scale);
        let strength = self.cfg.media_light();
        let glow = (player == Player::Playing && strength > 0.0).then(|| self.cfg.media_color.or(cover).or_else(|| self.media.icon_color(&key, &sources)).unwrap_or(self.theme.accent));
        let icon = if sources.is_empty() { None } else { self.icons.get(&self.dev, &key, &sources, px) };
        Shown { player, icon, glow, plain: self.cfg.media_color.is_some(), strength }
    }

    /// A click on one of the parts.
    pub(super) fn click_media(&mut self, key: Key) {
        if key != Key::App {
            return self.media.press(key);
        }
        let Some(track) = &self.media.track else { return };
        let front_first = winwatch::task_handles();
        let windows: Vec<&TaskWindow> = front_first.iter().filter_map(|h| self.tasks.window(*h)).collect();
        match window_of(&windows, &track.app, &track.title) {
            Some(h) => winwatch::activate(h),
            // Closed to the tray, say: opened again, it shows its window.
            None => crate::search::running::go_to(&track.app, &app_name(&track.app)),
        }
    }
}

/// "Title · Artist", or the title alone.
fn words(title: &str, artist: &str) -> String {
    if artist.is_empty() { title.into() } else { format!("{title} · {artist}") }
}

/// Where each part is in the `cell` they share, `pad` in from its ends.
pub fn keys_in(cell: RectF, vertical: bool, pad: f32) -> [(Key, RectF); 4] {
    let long = if vertical { cell.h } else { cell.w };
    let app = if vertical { (long - 2.0 * pad) / KEYS.len() as f32 } else { MEDIA_APP };
    let key = (long - 2.0 * pad - app) / (KEYS.len() - 1) as f32;
    let mut at = pad;
    KEYS.map(|k| {
        let len = if k == Key::App { app } else { key };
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

pub fn draw(p: &mut Painter, keys: [(Key, RectF); 4], shown: &Shown, theme: &Theme) {
    let player = shown.player;
    let c = theme.text;
    let color = if player == Player::None { Rgba(c.0, c.1, c.2, IDLE_ALPHA) } else { c };
    for (key, cell) in keys {
        let (glyph, size) = match key {
            Key::App => match &shown.icon {
                Some(icon) => {
                    p.crisp_image(icon, centred(cell, APP_ICON));
                    continue;
                }
                None => (GLYPH_MUSIC, ICON),
            },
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
        let cell = RectF { x: 100.0, y: 0.0, w: MEDIA_APP + 3.0 * 40.0 + 6.0, h: 48.0 };
        let keys = keys_in(cell, false, 3.0);
        let first = 103.0 + MEDIA_APP;
        assert_eq!(keys.map(|(k, _)| k), KEYS);
        assert_eq!(keys.map(|(_, r)| (r.x, r.w, r.h)), [(103.0, MEDIA_APP, 48.0), (first, 40.0, 48.0), (first + 40.0, 40.0, 48.0), (first + 80.0, 40.0, 48.0)]);
        let down = keys_in(RectF { x: 0.0, y: 100.0, w: 48.0, h: 126.0 }, true, 3.0);
        assert_eq!(down.map(|(_, r)| (r.y, r.h, r.w)), [(103.0, 30.0, 48.0), (133.0, 30.0, 48.0), (163.0, 30.0, 48.0), (193.0, 30.0, 48.0)]);
    }

    #[test]
    fn the_players_window_is_the_one_that_names_its_track() {
        let win = |hwnd, title: &str, aumid: Option<&str>, exe: &str| TaskWindow { hwnd, title: title.into(), aumid: aumid.map(Into::into), exe: exe.into() };
        let all = [
            win(1, "Mail - Chrome", Some("Chrome"), r"C:\Chrome\chrome.exe"),
            win(2, "Song - YouTube - Chrome", Some("Chrome.Profile2"), r"C:\Chrome\chrome.exe"),
            win(3, "YouTube", Some("Chrome._crx_yt"), r"C:\Chrome\chrome.exe"),
            win(4, "Band - Tune", None, r"C:\Spotify\Spotify.exe"),
            win(5, "Page", Some("308046B0AF4A39CB"), r"C:\Firefox\firefox.exe"),
        ];
        let all: Vec<&TaskWindow> = all.iter().collect();
        assert_eq!(window_of(&all, "Chrome", "song"), Some(2), "the other profile's window plays it");
        assert_eq!(window_of(&all, "Chrome", "In a tab behind"), Some(1));
        assert_eq!(window_of(&all, "Chrome", ""), Some(1));
        assert_eq!(window_of(&all, "Chrome._crx_yt", "Song"), Some(3));
        assert_eq!(window_of(&all, "Chrome._crx_gone", "Song"), None, "never the browser's");
        assert_eq!(window_of(&all, "Spotify.exe", "Other"), Some(4));
        assert_eq!(window_of(&all, "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", "Other"), Some(4));
        assert_eq!(window_of(&all, "308046B0AF4A39CB", "Other"), Some(5));
        assert_eq!(window_of(&all, "vlc.exe", "Song"), None);
    }

    #[test]
    fn the_next_tracks_colour_is_shown_but_not_its_place_in_time() {
        let red = Some(Rgba(255, 0, 0, 255));
        let mut m = Media { track: None, ..Media::default() };
        let one = MediaSnapshot { app_id: "a".into(), playing: true, accent: red, ..MediaSnapshot::default() };
        assert!(m.see(Some(&one)));
        assert!(!m.see(Some(&MediaSnapshot { position_ms: 5000, ..one.clone() })));
        assert!(m.see(Some(&MediaSnapshot { accent: None, ..one.clone() })));
        assert!(m.see(Some(&MediaSnapshot { playing: false, accent: None, ..one })));
        assert!(m.see(None));
    }

    #[test]
    fn the_tip_names_the_track_and_its_artist() {
        assert_eq!(words("Song", "Band"), "Song · Band");
        assert_eq!(words("Song", ""), "Song");
    }
}
