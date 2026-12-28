//! The dock's button for the desktop's icons and its panel: a small picture of
//! each screen with the icons as they were kept there. The first button under it,
//! or a click on the picture, puts them back; the second keeps them as they are
//! now (`deskicons.rs`).

use windows::Win32::Foundation::LPARAM;

use super::bar::BarHit;
use super::buttons::{OpenFlyout, now_ms};
use super::deskicons::{self, Back, Done, Kept, Shot, Step};
use super::flyout::{self, Flyout, FlyoutKind, RowHit};
use super::{Host, point};
use crate::config::{Rgba, Theme};
use crate::i18n::{tr, trf};
use crate::layout::RectF;
use crate::log;
use crate::monitors::{self, MonitorInfo};
use crate::ui::painter::{Align, Painter, TextStyle};

const PAD: f32 = 12.0;
const GAP: f32 = 12.0;
/// One screen's part (DIP): its picture's room, two lines of text, and two buttons.
const CARD_W: f32 = 200.0;
const MAP_H: f32 = 120.0;
const LINE_H: f32 = 18.0;
const BUTTON_H: f32 = 30.0;
const CARD_H: f32 = MAP_H + 6.0 + 2.0 * LINE_H + 2.0 * (6.0 + BUTTON_H);
/// So many screens side by side; more go below.
const COLUMNS: usize = 3;
const TITLE_H: f32 = 28.0;
const STATUS_H: f32 = 32.0;
const RADIUS: f32 = 8.0;
const GLYPH_SAVE: char = '\u{E74E}';
/// Small pictures in rows, as on the dock's button.
const GLYPH_BACK: char = '\u{E8A9}';
const GLYPH_UNDO: char = '\u{E7A7}';

/// One screen in the panel.
pub struct Screen {
    key: String,
    primary: bool,
    /// Its size (px).
    size: (i32, i32),
    kept: Option<Shot>,
}

/// What the panel shows.
pub struct Panel {
    screens: Vec<Screen>,
    undo: Option<Back>,
    /// How the last step went, once there was one.
    done: Option<Done>,
}

/// Where a click counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    /// Also by its picture.
    PutBack(usize),
    Save(usize),
    Undo,
}

impl Panel {
    fn load(mut mons: Vec<MonitorInfo>) -> Panel {
        // As they stand on the desk.
        mons.sort_by_key(|m| (m.rect.left, m.rect.top));
        let mut kept = Kept::load();
        let screens = mons
            .iter()
            .map(|m| {
                let key = deskicons::screen_key(&m.id);
                Screen { kept: kept.take_shot(&key), key, primary: m.primary, size: (m.rect.width(), m.rect.height()) }
            })
            .collect();
        Panel { screens, undo: kept.undo(), done: None }
    }

    fn columns(&self) -> usize {
        self.screens.len().clamp(1, COLUMNS)
    }

    fn size(&self) -> (f32, f32) {
        let (cols, rows) = (self.columns() as f32, self.screens.len().div_ceil(COLUMNS).max(1) as f32);
        let w = 2.0 * PAD + cols * CARD_W + (cols - 1.0) * GAP;
        (w.max(flyout::MENU_TASK_W), PAD + TITLE_H + rows * (CARD_H + GAP) + STATUS_H + BUTTON_H + PAD)
    }

    fn card(&self, i: usize) -> RectF {
        let cols = self.columns();
        let all = cols as f32 * (CARD_W + GAP) - GAP;
        let x = (self.size().0 - all) / 2.0 + (i % cols) as f32 * (CARD_W + GAP);
        RectF { x, y: PAD + TITLE_H + (i / cols) as f32 * (CARD_H + GAP), w: CARD_W, h: CARD_H }
    }

    fn save_button(&self, i: usize) -> RectF {
        let c = self.card(i);
        RectF { y: c.y + c.h - BUTTON_H, h: BUTTON_H, ..c }
    }

    fn back_button(&self, i: usize) -> RectF {
        let save = self.save_button(i);
        RectF { y: save.y - 6.0 - BUTTON_H, ..save }
    }

    fn undo_button(&self) -> RectF {
        let (w, h) = self.size();
        RectF { x: PAD, y: h - PAD - BUTTON_H, w: w - 2.0 * PAD, h: BUTTON_H }
    }

    /// What can be clicked now, and where.
    fn parts(&self) -> Vec<(Part, RectF)> {
        let mut v = Vec::new();
        for (i, s) in self.screens.iter().enumerate() {
            if s.kept.is_some() {
                v.push((Part::PutBack(i), self.back_button(i)));
                v.push((Part::PutBack(i), screen_rect(self.card(i), s.size)));
            }
            v.push((Part::Save(i), self.save_button(i)));
        }
        if self.undo.is_some() {
            v.push((Part::Undo, self.undo_button()));
        }
        v
    }

    /// The number of the part under a point, and what a hover lights up.
    pub(super) fn hit(&self, x: f32, y: f32) -> Option<(usize, RectF)> {
        self.parts().iter().enumerate().find(|(_, (_, r))| r.contains(x, y)).map(|(k, (_, r))| (k, *r))
    }

    fn step(&self, k: usize) -> Option<Step> {
        let key = |i: usize| self.screens[i].key.clone();
        Some(match self.parts().get(k)?.0 {
            Part::PutBack(i) => Step::PutBack(key(i)),
            Part::Save(i) => Step::Save(key(i)),
            Part::Undo => Step::Undo,
        })
    }

    fn status(&self) -> String {
        match self.done {
            None if self.screens.iter().any(|s| s.kept.is_some()) => tr("The saved places can be put back any time").into(),
            None => tr("Arrange your icons, then save them here").into(),
            Some(Done::Saved) => tr("Their places are saved").into(),
            Some(Done::Moved(0)) => tr("The icons are back in place").into(),
            Some(Done::Moved(left)) => trf("Icons not put back: {}", &[&left]),
            Some(Done::Undone) => tr("Undone").into(),
            Some(Done::Empty) => tr("There are no icons on this screen").into(),
            Some(Done::Failed) => tr("Windows didn't allow it just now").into(),
        }
    }

    fn draw(&self, p: &mut Painter, theme: &Theme) {
        let faint = |a: u8| Rgba(theme.text.0, theme.text.1, theme.text.2, a);
        let small = TextStyle { size: 11.5, color: theme.subtext, align: Align::Center, ..TextStyle::default() };
        let line = TextStyle { size: 13.0, color: theme.text, align: Align::Center, ..TextStyle::default() };
        let (w, _) = self.size();
        let title = TextStyle { weight: 600, align: Align::Left, ..line };
        p.text(tr("Desktop icons"), RectF { x: PAD, y: PAD - 4.0, w: w - 2.0 * PAD, h: 24.0 }, &title);
        for (i, s) in self.screens.iter().enumerate() {
            let card = self.card(i);
            let r = screen_rect(card, s.size);
            p.round_rect(r, RADIUS, faint(0x14));
            p.round_rect_stroke(r, RADIUS, 1.0, if s.kept.is_some() { theme.accent } else { faint(0x40) });
            match &s.kept {
                Some(shot) => {
                    for c in icon_marks(shot, s.size, r) {
                        p.round_rect(c, 1.0, faint(0xC0));
                    }
                }
                None => p.text(tr("Nothing saved yet"), r, &small),
            }
            let name = if s.primary { tr("Main screen").to_string() } else { trf("Screen {}", &[&(i + 1)]) };
            let y = card.y + MAP_H + 6.0;
            p.text(&name, RectF { y, h: LINE_H, ..card }, &TextStyle { weight: 600, ..line });
            p.text(&format!("{} × {}", s.size.0, s.size.1), RectF { y: y + LINE_H, h: LINE_H, ..card }, &small);
            // Lit once there is something to put back, and from then on.
            let c = theme.accent;
            let (text, back) = if s.kept.is_some() { (theme.text, Rgba(c.0, c.1, c.2, 0x48)) } else { (faint(0x50), faint(0x0A)) };
            button(p, self.back_button(i), GLYPH_BACK, tr("Put icons back"), text, back);
            button(p, self.save_button(i), GLYPH_SAVE, tr("Save icon places"), theme.text, faint(0x16));
        }
        let undo = self.undo_button();
        // Named for what they do: "undo" alone was taken for putting icons back.
        let words = match self.undo {
            Some(Back::Moved) => tr("Undo putting back"),
            Some(Back::Saved) => tr("Go back to the earlier save"),
            None => {
                p.text(&self.status(), RectF { y: undo.y - STATUS_H, h: STATUS_H + BUTTON_H, ..undo }, &small);
                return;
            }
        };
        p.text(&self.status(), RectF { y: undo.y - STATUS_H, h: STATUS_H - 4.0, ..undo }, &small);
        button(p, undo, GLYPH_UNDO, words, theme.text, faint(0x16));
    }
}

/// A button with an icon before its words, both in the middle.
fn button(p: &mut Painter, r: RectF, glyph: char, words: &str, color: Rgba, back: Rgba) {
    const ICON: f32 = 14.0;
    const SPACE: f32 = 8.0;
    p.round_rect(r, RADIUS, back);
    let st = TextStyle { size: 12.0, color, ..TextStyle::default() };
    let room = r.w - 2.0 * SPACE;
    let w = (p.text_width(words, &st).ceil() + 1.0).min(room - ICON - SPACE);
    let x = r.x + (r.w - ICON - SPACE - w) / 2.0;
    p.icon(glyph, RectF { x, w: ICON, ..r }, ICON - 1.0, color);
    p.text(words, RectF { x: x + ICON + SPACE, w, ..r }, &st);
}

/// A screen `size` px large, as it fits into the picture's room of `card`.
fn screen_rect(card: RectF, size: (i32, i32)) -> RectF {
    let (sw, sh) = (size.0.max(1) as f32, size.1.max(1) as f32);
    let k = (card.w / sw).min(MAP_H / sh);
    let (w, h) = (sw * k, sh * k);
    RectF { x: card.x + (card.w - w) / 2.0, y: card.y + (MAP_H - h) / 2.0, w, h }
}

/// A small mark for each icon of `shot` on the picture `r` of a screen `size`
/// px large. What lies beyond the screen as it is now is left out.
fn icon_marks(shot: &Shot, size: (i32, i32), r: RectF) -> Vec<RectF> {
    let k = r.w / size.0.max(1) as f32;
    let (cw, ch) = (shot.cell.0 as f32 * k, shot.cell.1 as f32 * k);
    // The picture of an icon, without the name under it.
    let side = (cw.min(ch) * 0.6).max(2.0);
    shot.icons
        .iter()
        .map(|s| RectF { x: r.x + s.x as f32 * k + (cw - side) / 2.0, y: r.y + s.y as f32 * k + (ch - side) / 3.0, w: side, h: side })
        .filter(|m| m.x >= r.x && m.y >= r.y && m.x + m.w <= r.x + r.w && m.y + m.h <= r.y + r.h)
        .collect()
}

impl Host {
    /// A click on the button of dock `i`: opens the panel, or closes it.
    pub(super) fn toggle_icon_panel(&mut self, i: usize) {
        let kind = FlyoutKind::DesktopIcons;
        if self.flyout.as_ref().is_some_and(|f| f.flyout.kind == kind) {
            self.close_flyout();
            return;
        }
        let last = self.last_close.as_ref().filter(|(_, b, _)| *b == i).map(|(k, _, t)| (k, *t));
        if !flyout::should_reopen(last, &kind, now_ms()) {
            return;
        }
        let Some(anchor) = self.bars[i].part_on_screen(BarHit::DeskIcons) else { return };
        self.tip.hide();
        let panel = Panel::load(monitors::enumerate());
        match Flyout::open(&self.dev, &self.theme, kind, anchor, &self.bars[i].monitor, self.side, panel.size()) {
            Ok(f) => {
                let open = OpenFlyout::icons(f, i, anchor, panel);
                self.draw_icon_panel(&open);
                open.flyout.show();
                self.replace_flyout(open);
            }
            Err(e) => log::debug(&format!("desktop icons panel failed: {e}")),
        }
    }

    fn draw_icon_panel(&self, f: &OpenFlyout) {
        let Some(panel) = &f.icons else { return };
        if let Err(e) = f.flyout.draw(&self.dev, &self.text, &self.theme, |p| panel.draw(p, &self.theme)) {
            log::debug(&format!("desktop icons panel draw failed: {e}"));
        }
    }

    /// A click in the open panel (client px). It stays open: the next screen
    /// may follow, and it says how it went.
    pub(super) fn icon_panel_click(&mut self, lp: LPARAM) {
        let Some(f) = &self.flyout else { return };
        let (px, py) = point(lp);
        let (x, y) = f.flyout.to_dip(px, py);
        let step = f.icons.as_ref().and_then(|p| p.step(p.hit(x, y)?.0));
        if let Some(step) = step {
            deskicons::run(step, self.tx.clone());
        }
    }

    /// A step has ended: an open panel shows what is kept now.
    pub(super) fn on_desktop_icons(&mut self, done: Done) {
        let Some(mut open) = self.flyout.take() else { return };
        if open.icons.is_some() {
            let panel = Panel { done: Some(done), ..Panel::load(monitors::enumerate()) };
            // Another number of screens needs another size: the docks are made
            // again then, and the panel closes with them.
            if panel.size() == open.flyout.size {
                open.icons = Some(panel);
                self.draw_icon_panel(&open);
                // The parts are numbered anew.
                if open.hover.take().is_some_and(|h| matches!(h, RowHit::Open(_))) {
                    open.flyout.show_hover(None, &self.theme);
                }
            }
        }
        self.flyout = Some(open);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(key: &str, size: (i32, i32), kept: bool) -> Screen {
        Screen { key: key.into(), primary: key == "a", size, kept: kept.then(|| deskicons::sample(key, size)) }
    }

    #[test]
    fn a_click_on_a_screen_puts_back_only_what_was_kept_there() {
        let p = Panel { screens: vec![screen("a", (2560, 1440), true), screen("b", (1920, 1080), false)], undo: None, done: None };
        let steps: Vec<Step> = (0..9).map_while(|k| p.step(k)).collect();
        assert_eq!(steps, [Step::PutBack("a".into()), Step::PutBack("a".into()), Step::Save("a".into()), Step::Save("b".into())]);
        let b = screen_rect(p.card(1), p.screens[1].size);
        assert_eq!(p.hit(b.x + b.w / 2.0, b.y + b.h / 2.0), None, "nothing kept there");
        assert_eq!(Panel { undo: Some(Back::Moved), ..p }.step(4), Some(Step::Undo));
    }

    #[test]
    fn everything_fits_inside_the_panel_and_nothing_overlaps() {
        for n in 1..=5 {
            let p = Panel { screens: (0..n).map(|i| screen("a", if i == 1 { (1080, 1920) } else { (3440, 1440) }, true)).collect(), undo: Some(Back::Saved), done: None };
            let ((w, h), parts) = (p.size(), p.parts());
            for (k, (_, r)) in parts.iter().enumerate() {
                assert!(r.x >= PAD - 0.01 && r.y >= PAD && r.x + r.w <= w - PAD + 0.01 && r.y + r.h <= h - PAD + 0.01, "{n} screens: {r:?}");
                assert!(parts[k + 1..].iter().all(|(_, o)| r.x + r.w <= o.x || o.x + o.w <= r.x || r.y + r.h <= o.y || o.y + o.h <= r.y));
            }
        }
    }

    #[test]
    fn icons_beyond_the_screen_have_no_mark() {
        let shot = deskicons::sample("a", (2560, 1440));
        let r = RectF { x: 0.0, y: 0.0, w: 200.0, h: 112.0 };
        assert_eq!(icon_marks(&shot, (2560, 1440), r).len(), shot.icons.len());
        assert!(icon_marks(&shot, (1280, 720), r).len() < shot.icons.len());
    }

    #[test]
    #[ignore = "a picture to look at"]
    fn picture_icon_panel() {
        use crate::ui::painter::shot;
        let two = |kept| vec![screen("a", (2560, 1440), true), screen("b", (1920, 1080), kept)];
        let all = [
            ("icon-panel", Panel { screens: two(true), undo: Some(Back::Moved), done: Some(Done::Moved(0)) }),
            ("icon-panel-new", Panel { screens: two(false), undo: None, done: Some(Done::Saved) }),
            ("icon-panel-one", Panel { screens: vec![screen("a", (2560, 1440), false)], undo: None, done: None }),
        ];
        for (name, panel) in all {
            let (w, h) = panel.size();
            shot::take(name, w as u32, h as u32, |p| panel.draw(p, &Theme::default()));
        }
    }
}
