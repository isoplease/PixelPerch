//! The ">" button after Start on the second screen's dock (`[taskbar] fold`):
//! Search and the pinned apps that aren't open are folded away behind it, open
//! like an accordion with the pointer on it, and close once the pointer has
//! left the dock. Open apps always show.

use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

use super::Host;
use super::bar::BarHit;
use super::hide::Place;

/// The next frame of the apps opening or closing.
pub(super) const TIMER_FOLD: usize = 19;
/// Looks whether the pointer has left the dock; runs only while they are open.
pub(super) const TIMER_FOLD_AWAY: usize = 20;
const FRAME_MS: u32 = 15;
/// How far they open or close in a frame: about a fifth of a second in all.
const STEP: f32 = 0.08;
const AWAY_MS: u32 = 120;
/// Looks in a row that must find the pointer elsewhere, so slipping off the
/// dock for a moment doesn't close them.
const AWAY_LOOKS: u32 = 3;

/// How far a dock's apps are open.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fold {
    /// From 0 (folded away) to 1.
    at: f32,
    /// Opening or open, rather than closing or closed.
    open: bool,
    /// Looks in a row that found the pointer elsewhere.
    away: u32,
}

impl Fold {
    /// How much of the apps' length shows (0 to 1), starting and ending gently.
    pub fn shown(self) -> f32 {
        self.at * self.at * (3.0 - 2.0 * self.at)
    }

    pub(super) fn opened(self) -> Fold {
        Fold { open: true, away: 0, ..self }
    }

    /// After a look at whether the dock is in use: closes once it hasn't been
    /// for a while.
    pub(super) fn look(self, in_use: bool) -> Fold {
        let away = if in_use { 0 } else { self.away + 1 };
        Fold { open: self.open && away < AWAY_LOOKS, away, ..self }
    }

    /// The next frame; `None` when they are fully open or closed. A `pace` over
    /// 1 takes longer (see `BarSpeed`).
    pub(super) fn step(self, pace: f32) -> Option<Fold> {
        let to = if self.open { 1.0 } else { 0.0 };
        let by = STEP / pace.max(0.1);
        let at = if self.open { (self.at + by).min(1.0) } else { (self.at - by).max(0.0) };
        (self.at != to).then_some(Fold { at, ..self })
    }
}

/// Whether the pointer on `part` opens the apps: on their button, or among them
/// while they are `closing`. An open app beside the button doesn't open them.
fn opens(part: Option<BarHit>, closing: bool) -> bool {
    match part {
        Some(BarHit::Fold) => true,
        Some(BarHit::Search | BarHit::Task(_) | BarHit::More) => closing,
        _ => false,
    }
}

impl Host {
    /// Whether dock `i` keeps its apps folded away: the second screen's only.
    pub(super) fn folds(&self, i: usize) -> bool {
        self.cfg.fold && self.second_bar() == Some(i)
    }

    /// The pointer is on `part` of dock `i`.
    pub(super) fn unfold_at(&mut self, i: usize, part: Option<BarHit>) {
        let fold = self.bars[i].fold;
        if fold.open || !opens(part, fold.at > 0.0) || !self.folds(i) || self.bars[i].hiding.place() != Place::Out {
            return;
        }
        let b = &mut self.bars[i];
        b.fold = b.fold.opened();
        unsafe {
            SetTimer(Some(b.hwnd), TIMER_FOLD, FRAME_MS, None);
            SetTimer(Some(b.hwnd), TIMER_FOLD_AWAY, AWAY_MS, None);
        }
    }

    pub(super) fn on_fold_timer(&mut self, i: usize) {
        if let Some(f) = self.bars[i].fold.step(self.cfg.speed.pace()) {
            self.bars[i].fold = f;
            self.bars[i].draw_lens(&self.dev, &self.text, &self.theme);
            return;
        }
        unsafe {
            let _ = KillTimer(Some(self.bars[i].hwnd), TIMER_FOLD);
        }
        // theHUB, HORUS and the hide tab hear of their new places only now.
        self.redraw(i);
    }

    pub(super) fn on_fold_away_timer(&mut self, i: usize) {
        let in_use = self.in_use(i) || self.press.as_ref().is_some_and(|p| p.drags_on(i));
        let b = &mut self.bars[i];
        b.fold = b.fold.look(in_use);
        if b.fold.open {
            return;
        }
        unsafe {
            let _ = KillTimer(Some(b.hwnd), TIMER_FOLD_AWAY);
            SetTimer(Some(b.hwnd), TIMER_FOLD, FRAME_MS, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(mut f: Fold, pace: f32) -> (Fold, u32) {
        let mut n = 0;
        while let Some(next) = f.step(pace) {
            (f, n) = (next, n + 1);
        }
        (f, n)
    }

    #[test]
    fn the_apps_open_and_close_in_steps_and_then_rest() {
        let (open, n) = run(Fold::default().opened(), 1.0);
        assert_eq!((open.shown(), n), (1.0, 13));
        let (shut, n) = run(Fold { open: false, ..open }, 1.0);
        assert_eq!((shut.shown(), n), (0.0, 13));
        assert!(run(Fold::default().opened(), 1.5).1 > 13, "a calm dock takes longer");
        assert_eq!(Fold::default().step(1.0), None, "nothing runs while they are folded away");
    }

    #[test]
    fn they_close_only_once_the_pointer_has_been_away_for_a_while() {
        let open = Fold::default().opened();
        let left = open.look(false).look(false);
        assert!(left.open && left.look(true).look(false).open, "it came back");
        assert!(!left.look(false).open);
        assert!(left.look(false).opened().look(false).open, "opened again: counted anew");
    }

    #[test]
    fn their_button_opens_them_and_an_app_only_while_they_close() {
        assert!(opens(Some(BarHit::Fold), false) && opens(Some(BarHit::Task(2)), true) && opens(Some(BarHit::More), true));
        assert!(!opens(Some(BarHit::Task(2)), false) && !opens(Some(BarHit::More), false));
        assert!(!opens(Some(BarHit::Start), true) && !opens(Some(BarHit::Clock), true) && !opens(None, true));
    }
}
