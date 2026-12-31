//! The AIs' limits together: one item beside the dock's clock, and the list
//! that opens while the pointer rests on it. The list has every AI switched on
//! in Settings, each with a switch of its own for whether the dock shows it too
//! (`[taskbar] quotas_shown`). Without any shown, the item is a small icon.
//! How each is asked is in `claude.rs`, `codex.rs`, `gemini.rs` and `keyed.rs`.

use windows::Win32::Foundation::LPARAM;
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

use super::bar::BarHit;
use super::buttons::OpenFlyout;
use super::codex::{self, Limit};
use super::flyout::{Flyout, FlyoutKind};
use super::keyed::{self, Balance, Service};
use super::layout::{BALANCE_LEN, BALANCE_LEN_V, CODEX_LEN, CODEX_LEN_V, QuotaRoom};
use super::peekbar::pointer_in;
use super::{Host, claude, point};
use crate::config::{Quota, Rgba, Theme};
use crate::i18n::{tr, trf};
use crate::layout::RectF;
use crate::log;
use crate::settings::edit::toml_array;
use crate::ui::brand::Brand;
use crate::ui::painter::{Align, Painter, TextStyle};

/// Looks whether the pointer has left the list and its item.
pub(super) const TIMER_QUOTAS: usize = 22;
const LOOK_MS: u32 = 120;
/// Looks in a row that must find it elsewhere: long enough to cross the gap
/// between the dock and the list.
const AWAY_LOOKS: u32 = 3;

/// The list (DIP).
const W: f32 = 416.0;
const PAD: f32 = 6.0;
const HEAD_H: f32 = 32.0;
/// Inside a row: its margin, logo, and where its words start.
const MARGIN: f32 = 10.0;
const LOGO: f32 = 22.0;
const TEXT_X: f32 = MARGIN + LOGO + 12.0;
const NAME_H: f32 = 20.0;
const LINE_H: f32 = 17.0;
const LINE_TEXT: f32 = 11.5;
/// The room of a row's switch, at its end.
const SWITCH_ROOM: f32 = 60.0;
const SWITCH: (f32, f32) = (36.0, 18.0);
/// A limit's line: "5h", its bar and its percentage.
const LABEL_W: f32 = 30.0;
const BAR: (f32, f32) = (56.0, 4.0);
const PERCENT_W: f32 = 38.0;

/// What an AI told.
#[derive(Clone, Debug, PartialEq)]
pub enum Reading {
    /// Empty when it told none, though it was asked.
    Limits(Vec<Limit>),
    Balance(Balance),
}

/// An AI on the dock, with what it told.
pub type Shown = (Quota, Reading);

fn brand(q: Quota) -> Brand {
    match q {
        Quota::Claude => Brand::Claude,
        Quota::Codex => Brand::ChatGpt,
        Quota::Gemini => Brand::Gemini,
        Quota::OpenCode => Brand::OpenCode,
        Quota::DeepSeek => Brand::DeepSeek,
    }
}

/// Its own page about it, which a click opens.
fn page(q: Quota) -> Option<&'static str> {
    match q {
        Quota::Claude => Some(claude::PAGE),
        Quota::Codex => Some(codex::PAGE),
        // Google has none.
        Quota::Gemini => None,
        Quota::OpenCode => Some(Service::OpenCode.page()),
        Quota::DeepSeek => Some(Service::DeepSeek.page()),
    }
}

/// The room `shown` wants on the dock.
pub fn room(shown: &[Shown]) -> QuotaRoom {
    let limits = shown.iter().filter(|(_, r)| matches!(r, Reading::Limits(_))).count();
    QuotaRoom { limits, balance: limits < shown.len() }
}

/// Where each of `shown` is in the item's `cell`. On a short dock the last
/// ones have no room.
fn cells(cell: RectF, shown: &[Shown], vertical: bool) -> Vec<(RectF, &Shown)> {
    let (mut at, end) = if vertical { (cell.y, cell.y + cell.h) } else { (cell.x, cell.x + cell.w) };
    shown
        .iter()
        .map_while(|s| {
            let len = match (&s.1, vertical) {
                (Reading::Limits(_), false) => CODEX_LEN,
                (Reading::Limits(_), true) => CODEX_LEN_V,
                (Reading::Balance(_), false) => BALANCE_LEN,
                (Reading::Balance(_), true) => BALANCE_LEN_V,
            };
            let r = if vertical { RectF { y: at, h: len, ..cell } } else { RectF { x: at, w: len, ..cell } };
            at += len;
            (at <= end + 0.5).then_some((r, s))
        })
        .collect()
}

/// The page of the AI at a point of the item, if it has one.
pub fn page_at(cell: RectF, shown: &[Shown], vertical: bool, x: f32, y: f32) -> Option<&'static str> {
    cells(cell, shown, vertical).into_iter().find(|(r, _)| r.contains(x, y)).and_then(|(_, s)| page(s.0))
}

/// The item on the dock.
pub fn draw(p: &mut Painter, cell: RectF, shown: &[Shown], theme: &Theme, vertical: bool) {
    let there = cells(cell, shown, vertical);
    if there.is_empty() {
        return icon(p, cell, theme.text);
    }
    for (r, (of, reading)) in there {
        match reading {
            Reading::Limits(l) => codex::draw(p, r, brand(*of), l, theme, vertical),
            Reading::Balance(b) => keyed::draw(p, r, b, theme, vertical),
        }
    }
}

/// Three bars, filled differently: limits, whoever's.
fn icon(p: &mut Painter, cell: RectF, c: Rgba) {
    const SIZE: (f32, f32) = (16.0, 3.0);
    const STEP: f32 = 5.0;
    let (x, y) = (cell.x + (cell.w - SIZE.0) / 2.0, cell.y + (cell.h - 2.0 * STEP - SIZE.1) / 2.0);
    for (i, used) in [0.75, 0.4, 0.6].into_iter().enumerate() {
        p.progress(RectF { x, y: y + i as f32 * STEP, w: SIZE.0, h: SIZE.1 }, used, c);
    }
}

/// One AI in the list.
#[derive(Clone, Debug, PartialEq)]
struct Row {
    of: Quota,
    /// `None` while nothing is known.
    reading: Option<Reading>,
    /// Said where there are no limits.
    why: &'static str,
    /// The dock shows it too.
    shown: bool,
}

impl Row {
    /// How many lines are under its name.
    fn lines(&self) -> usize {
        match &self.reading {
            Some(Reading::Limits(l)) if !l.is_empty() => l.len(),
            Some(Reading::Balance(_)) => 1,
            _ => lines_of(self.why),
        }
    }

    fn height(&self) -> f32 {
        2.0 * 8.0 + NAME_H + self.lines() as f32 * LINE_H
    }
}

/// About how many lines `words` take beside a row's switch.
fn lines_of(words: &str) -> usize {
    let room = W - 2.0 * PAD - TEXT_X - SWITCH_ROOM;
    let long: f32 = words.chars().map(|c| if c > '\u{2E80}' { LINE_TEXT } else { LINE_TEXT * 0.56 }).sum();
    ((long / room).ceil() as usize).clamp(1, 4)
}

/// The open list.
pub struct Panel {
    rows: Vec<Row>,
    /// Looks in a row that found the pointer elsewhere.
    away: u32,
}

/// Where a click counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Page(&'static str),
    Switch(Quota),
}

impl Panel {
    fn size(&self) -> (f32, f32) {
        (W, 2.0 * PAD + HEAD_H + self.rows.iter().map(Row::height).sum::<f32>())
    }

    fn rects(&self) -> Vec<RectF> {
        let mut y = PAD + HEAD_H;
        let next = |r: &Row| {
            y += r.height();
            RectF { x: PAD, y: y - r.height(), w: W - 2.0 * PAD, h: r.height() }
        };
        self.rows.iter().map(next).collect()
    }

    fn parts(&self) -> Vec<(Part, RectF)> {
        let of_row = |(row, r): (&Row, RectF)| {
            let page = page(row.of).map(|p| (Part::Page(p), RectF { w: r.w - SWITCH_ROOM, ..r }));
            let switch = (Part::Switch(row.of), RectF { x: r.x + r.w - SWITCH_ROOM, w: SWITCH_ROOM, ..r });
            page.into_iter().chain([switch])
        };
        self.rows.iter().zip(self.rects()).flat_map(of_row).collect()
    }

    /// The number of the part under a point, and what a hover lights up.
    pub(super) fn hit(&self, x: f32, y: f32) -> Option<(usize, RectF)> {
        self.parts().iter().enumerate().find(|(_, (_, r))| r.contains(x, y)).map(|(k, (_, r))| (k, *r))
    }

    fn draw(&self, p: &mut Painter, theme: &Theme) {
        let bold = TextStyle { size: 13.0, weight: 600, color: theme.text, align: Align::Left, ..TextStyle::default() };
        let small = TextStyle { size: LINE_TEXT, color: theme.subtext, align: Align::Left, ..TextStyle::default() };
        let head = RectF { x: PAD + MARGIN, y: PAD, w: W - 2.0 * (PAD + MARGIN), h: HEAD_H };
        p.text(tr("AI limits"), head, &bold);
        p.text(tr("Show on the dock"), head, &TextStyle { align: Align::Right, ..small });
        for (row, r) in self.rows.iter().zip(self.rects()) {
            codex::logo(p, brand(row.of), RectF { x: r.x + MARGIN, y: r.y + (r.h - LOGO) / 2.0, w: LOGO, h: LOGO });
            let x = r.x + TEXT_X;
            let w = r.w - TEXT_X - SWITCH_ROOM;
            p.text(row.of.title(), RectF { x, y: r.y + 8.0, w, h: NAME_H }, &bold);
            let under = RectF { x, y: r.y + 8.0 + NAME_H, w, h: LINE_H };
            match &row.reading {
                Some(Reading::Limits(l)) if !l.is_empty() => {
                    for (i, l) in l.iter().enumerate() {
                        limit(p, RectF { y: under.y + i as f32 * LINE_H, ..under }, l, theme, &small);
                    }
                }
                Some(Reading::Balance(b)) => p.text(&trf("{} left", &[&b.left]), under, &TextStyle { color: if b.is_empty { codex::RED } else { theme.text }, ..small }),
                _ => {
                    if let Some(words) = p.lines(row.why, w, &small) {
                        p.draw_lines(&words, x, under.y, theme.subtext);
                    }
                }
            }
            switch(p, r, row.shown, theme);
        }
    }
}

/// "5h", how full it is, and when it starts anew.
fn limit(p: &mut Painter, r: RectF, l: &Limit, theme: &Theme, small: &TextStyle) {
    p.text(&l.name(), RectF { w: LABEL_W, ..r }, small);
    let bar = RectF { x: r.x + LABEL_W, y: r.y + (r.h - BAR.1) / 2.0, w: BAR.0, h: BAR.1 };
    p.progress(bar, l.used / 100.0, codex::colour(l.used));
    let percent = RectF { x: bar.x + bar.w + 8.0, w: PERCENT_W, ..r };
    p.text(&l.percent(), percent, &TextStyle { color: theme.text, ..*small });
    if let Some(when) = l.resets.and_then(codex::when) {
        let x = percent.x + percent.w;
        p.text(&trf("resets {}", &[&when]), RectF { x, w: r.x + r.w - x, ..r }, &TextStyle { ellipsis: true, ..*small });
    }
}

/// The switch at the end of row `r`.
fn switch(p: &mut Painter, r: RectF, on: bool, theme: &Theme) {
    let t = RectF { x: r.x + r.w - MARGIN - SWITCH.0, y: r.y + (r.h - SWITCH.1) / 2.0, w: SWITCH.0, h: SWITCH.1 };
    let round = t.h / 2.0;
    let c = theme.text;
    let knob = |x: f32| (x, t.y + round, round - 4.0);
    if on {
        p.round_rect(t, round, theme.accent);
        let (x, y, r) = knob(t.x + t.w - round);
        // On a light accent a white knob would be lost.
        let light = 299 * u32::from(theme.accent.0) + 587 * u32::from(theme.accent.1) + 114 * u32::from(theme.accent.2) > 150_000;
        p.circle(x, y, r, if light { Rgba(0x14, 0x14, 0x18, 0xFF) } else { Rgba(0xFF, 0xFF, 0xFF, 0xFF) });
    } else {
        p.round_rect_stroke(t, round, 1.0, Rgba(c.0, c.1, c.2, 0x90));
        let (x, y, r) = knob(t.x + round);
        p.circle(x, y, r, Rgba(c.0, c.1, c.2, 0xB0));
    }
}

impl Host {
    /// What `q` told, once it is switched on and has.
    fn reading(&self, q: Quota) -> Option<Reading> {
        match q {
            Quota::Claude => self.claude.now().map(Reading::Limits),
            Quota::Codex => self.codex.now().map(Reading::Limits),
            Quota::Gemini => self.gemini.now().map(Reading::Limits),
            Quota::OpenCode => self.opencode.now().map(|l| Reading::Limits(codex::as_of_now(l))),
            Quota::DeepSeek => self.deepseek.now().cloned().map(Reading::Balance),
        }
    }

    /// Why nothing is known of `q`.
    fn why(&self, q: Quota) -> &'static str {
        let without_key = |of| keyed::key_number(of).is_none();
        match q {
            Quota::Claude if let Some(words) = self.claude.trouble() => words,
            Quota::OpenCode if without_key(Service::OpenCode) => tr("Paste its key in Settings first"),
            Quota::DeepSeek if without_key(Service::DeepSeek) => tr("Paste its key in Settings first"),
            _ => tr("Nothing known yet"),
        }
    }

    /// Those the dock shows itself, with what is known; `None` while no AI is
    /// switched on.
    pub(super) fn quotas_shown(&self) -> Option<Vec<Shown>> {
        let on = self.cfg.quotas();
        (!on.is_empty()).then(|| on.into_iter().filter(|q| self.cfg.quotas_shown.contains(q)).filter_map(|q| Some((q, self.reading(q)?))).collect())
    }

    fn quota_rows(&self) -> Vec<Row> {
        let row = |of| Row { of, reading: self.reading(of), why: self.why(of), shown: self.cfg.quotas_shown.contains(&of) };
        self.cfg.quotas().into_iter().map(row).collect()
    }

    /// The pointer came to the item on dock `i`. Where Claude has no limits it
    /// is asked again: the user may just have signed in.
    pub(super) fn look_at_quotas(&mut self, i: usize) {
        self.claude.looked_at();
        self.claude.ask_if_due(&self.tx);
        self.show_quotas(i);
    }

    /// Opens the list beside the item on dock `i`.
    pub(super) fn show_quotas(&mut self, i: usize) {
        let Some(anchor) = self.bars[i].part_on_screen(BarHit::Quotas) else { return };
        let panel = Panel { rows: self.quota_rows(), away: 0 };
        self.tip.hide();
        self.close_peek();
        match Flyout::open(&self.dev, &self.theme, FlyoutKind::Quotas, anchor, &self.bars[i].monitor, self.side, panel.size()) {
            Ok(f) => {
                let open = OpenFlyout::quotas(f, i, anchor, panel);
                self.draw_quotas(&open);
                open.flyout.show();
                self.replace_flyout(open);
                unsafe {
                    SetTimer(Some(self.bars[i].hwnd), TIMER_QUOTAS, LOOK_MS, None);
                }
            }
            Err(e) => log::debug(&format!("the AI limits' list failed: {e}")),
        }
    }

    fn draw_quotas(&self, f: &OpenFlyout) {
        let Some(panel) = &f.quotas else { return };
        if let Err(e) = f.flyout.draw(&self.dev, &self.text, &self.theme, |p| panel.draw(p, &self.theme)) {
            log::debug(&format!("the AI limits' list draw failed: {e}"));
        }
    }

    /// Keeps an open list in step with what is known, and with the item, which
    /// moves as AIs come onto the dock.
    pub(super) fn refresh_quotas(&mut self) {
        let Some((i, was)) = self.flyout.as_ref().and_then(|f| Some((f.bar, f.quotas.as_ref()?.size()))) else { return };
        let rows = self.quota_rows();
        let anchor = self.bars.get(i).and_then(|b| b.part_on_screen(BarHit::Quotas));
        let Some(anchor) = anchor.filter(|_| !rows.is_empty()) else { return self.close_flyout() };
        let Some(mut open) = self.flyout.take() else { return };
        open.anchor = anchor;
        if let Some(panel) = open.quotas.as_mut().filter(|p| p.rows != rows) {
            panel.rows = rows;
        } else {
            self.flyout = Some(open);
            return;
        }
        let fits = open.quotas.as_ref().is_some_and(|p| p.size() == was);
        if fits {
            self.draw_quotas(&open);
        }
        self.flyout = Some(open);
        if !fits {
            self.show_quotas(i);
        }
    }

    /// A click on the item, `x`, `y` px on dock `i`: the AI's own page, else the
    /// list. Whether an open list stays.
    pub(super) fn click_quotas(&mut self, i: usize, x: i32, y: i32) -> bool {
        if let Some(page) = self.bars[i].quota_page(x, y) {
            crate::controls::system::open(page);
            return false;
        }
        // It opened as the pointer came: the click then wants nothing else.
        if !self.flyout.as_ref().is_some_and(|f| f.quotas.is_some() && f.bar == i) {
            self.show_quotas(i);
        }
        true
    }

    /// A click in the list (client px).
    pub(super) fn quotas_click(&mut self, lp: LPARAM) {
        let Some(f) = &self.flyout else { return };
        let (px, py) = point(lp);
        let (x, y) = f.flyout.to_dip(px, py);
        let part = f.quotas.as_ref().and_then(|p| Some(p.parts()[p.hit(x, y)?.0].0));
        match part {
            Some(Part::Page(page)) => {
                crate::controls::system::open(page);
                self.close_flyout();
            }
            Some(Part::Switch(q)) => {
                self.cfg.quotas_shown = self.cfg.quotas_with(q, !self.cfg.quotas_shown.contains(&q));
                let names: Vec<String> = self.cfg.quotas_shown.iter().map(|q| q.name().to_string()).collect();
                self.save("quotas_shown", &toml_array(&names));
                self.redraw_all();
            }
            None => {}
        }
    }

    /// Closes the list once the pointer has been elsewhere for a moment.
    pub(super) fn on_quotas_timer(&mut self, i: usize) {
        if let Some(f) = self.flyout.as_mut()
            && let Some(panel) = f.quotas.as_mut()
        {
            let there = pointer_in(f.anchor) || super::tuck::rect_of(f.flyout.hwnd).is_some_and(pointer_in);
            panel.away = if there { 0 } else { panel.away + 1 };
            if panel.away < AWAY_LOOKS {
                return;
            }
            self.close_flyout();
        }
        unsafe {
            let _ = KillTimer(Some(self.bars[i].hwnd), TIMER_QUOTAS);
        }
    }
}

/// Made-up answers of all of them, for pictures and tests.
#[cfg(test)]
pub fn sample(q: Quota) -> Reading {
    match q {
        Quota::Claude => Reading::Limits(claude::sample()),
        Quota::Codex => Reading::Limits(codex::sample()),
        Quota::Gemini => Reading::Limits(super::gemini::sample()),
        Quota::OpenCode => Reading::Limits(keyed::sample_limits()),
        Quota::DeepSeek => Reading::Balance(keyed::sample_balance()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<Shown> {
        Quota::ALL.map(|q| (q, sample(q))).to_vec()
    }

    fn row(of: Quota, reading: Option<Reading>, shown: bool) -> Row {
        Row { of, reading, why: "Nothing known yet", shown }
    }

    #[test]
    fn each_ai_has_its_place_in_the_item_and_a_short_one_leaves_out_the_last() {
        for vertical in [false, true] {
            let all = all();
            let cell = |room: QuotaRoom| {
                let len = room.len(vertical);
                if vertical { RectF { x: 0.0, y: 100.0, w: 48.0, h: len } } else { RectF { x: 100.0, y: 0.0, w: len, h: 48.0 } }
            };
            let full = room(&all);
            assert_eq!(full, QuotaRoom { limits: 4, balance: true });
            assert_eq!(cells(cell(full), &all, vertical).len(), 5);
            // One after the other goes, as the dock takes the room away.
            let (mut room, mut left) = (Some(full), 5);
            while let Some(r) = room {
                let there = cells(cell(r), &all, vertical);
                assert_eq!(there.len(), left, "{vertical}");
                assert!(there.iter().zip(&all).all(|((_, a), b)| *a == b));
                room = r.less();
                left = left.saturating_sub(1);
            }
        }
    }

    #[test]
    fn a_click_opens_the_page_of_the_ai_under_the_pointer() {
        let shown = [(Quota::Claude, sample(Quota::Claude)), (Quota::Gemini, sample(Quota::Gemini)), (Quota::DeepSeek, sample(Quota::DeepSeek))];
        let cell = RectF { x: 10.0, y: 0.0, w: room(&shown).len(false), h: 48.0 };
        let at = |x| page_at(cell, &shown, false, x, 20.0);
        assert_eq!(at(12.0), Some(claude::PAGE));
        assert_eq!(at(10.0 + CODEX_LEN + 5.0), None, "Gemini has none");
        assert_eq!(at(10.0 + 2.0 * CODEX_LEN + 5.0), Some(Service::DeepSeek.page()));
        // Just the icon: a click on it opens the list.
        assert_eq!(page_at(cell, &[], false, 12.0, 20.0), None);
    }

    #[test]
    fn every_row_of_the_list_has_a_switch_and_nothing_overlaps() {
        let mut rows: Vec<Row> = all().into_iter().map(|(q, r)| row(q, Some(r), q == Quota::Claude)).collect();
        rows.push(row(Quota::Codex, None, false));
        let p = Panel { rows, away: 0 };
        let ((w, h), parts) = (p.size(), p.parts());
        assert_eq!(parts.iter().filter(|(k, _)| matches!(k, Part::Switch(_))).count(), 6);
        assert!(!parts.iter().any(|(k, r)| matches!(k, Part::Page(_)) && r.contains(p.rects()[2].x + 5.0, p.rects()[2].y + 5.0)), "Gemini has no page");
        for (k, (_, r)) in parts.iter().enumerate() {
            assert!(r.x >= PAD && r.y >= PAD + HEAD_H && r.x + r.w <= w - PAD + 0.01 && r.y + r.h <= h - PAD + 0.01);
            assert!(parts[k + 1..].iter().all(|(_, o)| r.x + r.w <= o.x + 0.01 || o.x + o.w <= r.x + 0.01 || r.y + r.h <= o.y + 0.01));
            assert_eq!(p.hit(r.x + r.w / 2.0, r.y + r.h / 2.0), Some((k, *r)));
        }
        assert_eq!(p.hit(w / 2.0, PAD + 5.0), None, "the heading");
    }

    #[test]
    fn a_long_reason_gets_more_lines() {
        assert_eq!(lines_of("Nothing known yet"), 1);
        assert!(lines_of("Claude Code isn't installed on this PC (the Claude app alone isn't enough)") >= 2);
        assert_eq!(lines_of(&"x".repeat(900)), 4);
    }

    #[test]
    #[ignore = "pictures to look at"]
    fn picture_quota_list() {
        use crate::ui::painter::shot;
        let soon = Some(1_798_207_200);
        let resets = |r: Reading| match r {
            Reading::Limits(l) => Reading::Limits(l.into_iter().map(|l| Limit { resets: soon, ..l }).collect()),
            b => b,
        };
        let full = Quota::ALL.map(|q| row(q, Some(resets(sample(q))), matches!(q, Quota::Claude | Quota::DeepSeek))).to_vec();
        let mut bare = full[..2].to_vec();
        (bare[0].reading, bare[0].why) = (Some(Reading::Limits(Vec::new())), tr("Claude Code isn't installed on this PC (the Claude app alone isn't enough)"));
        bare.push(row(Quota::OpenCode, None, false));
        bare[2].why = tr("Paste its key in Settings first");
        for (name, rows) in [("quota-list", full), ("quota-list-bare", bare)] {
            let panel = Panel { rows, away: 0 };
            let (w, h) = panel.size();
            shot::take(name, w as u32, h as u32, |p| panel.draw(p, &Theme::default()));
        }
    }
}
