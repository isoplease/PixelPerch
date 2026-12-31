//! The dock's own colours in Settings: how the dock looks with them, and
//! ready-made ones to start from. The single colours have rows of their own.

use super::widgets::{Look, Pointer, INSET, R_CARD, R_CONTROL, WHITE, faint, lit};
use crate::config::{Config, Rgba};
use crate::i18n::tr;
use crate::layout::RectF;
use crate::render::wash::Wash;
use crate::ui::painter::{Align, Painter, TextStyle};

/// Of the dock, from one end to the other.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Ready {
    pub middle: Option<Rgba>,
    pub ends: [Option<Rgba>; 2],
}

const fn ready(middle: u32, start: u32, end: u32) -> Ready {
    const fn c(v: u32) -> Option<Rgba> {
        Some(Rgba((v >> 16) as u8, (v >> 8) as u8, v as u8, 0xFF))
    }
    Ready { middle: c(middle), ends: [c(start), c(end)] }
}

/// The theme's own, then dark ones that white words can be read on.
const READY: [Ready; 12] = [
    Ready { middle: None, ends: [None; 2] },
    ready(0x0C132C, 0x4A0F2B, 0x4A0F2B),
    ready(0x101828, 0x5B21B6, 0x0E5AA7),
    ready(0x0B1A1F, 0x0F766E, 0x0F766E),
    ready(0x1A1020, 0x9D174D, 0xB45309),
    ready(0x0C0C0F, 0xB91C1C, 0xB91C1C),
    ready(0x0C0C0F, 0x0891B2, 0x6D28D9),
    ready(0x0F1610, 0x15803D, 0x4D7C0F),
    ready(0x1B1410, 0xB45309, 0xB45309),
    ready(0x111827, 0x64748B, 0x64748B),
    ready(0x140B1F, 0x7E22CE, 0xDB2777),
    ready(0x0B1533, 0x1D4ED8, 0x1D4ED8),
];

/// Under the row's words: the dock as it will look, then the ready ones.
const STRIP_TOP: f32 = 62.0;
const STRIP_H: f32 = 44.0;
const CARDS_TOP: f32 = STRIP_TOP + STRIP_H + 18.0;
/// Six fit side by side at the window's first size.
const CARD_W: f32 = 90.0;
const CARD_H: f32 = 32.0;
const GAP: f32 = 12.0;
/// Narrower than this, the dock's things would run into each other.
const BESIDE_MIN: f32 = 200.0;

fn in_row(w: f32) -> usize {
    ((w - 2.0 * INSET + GAP) / (CARD_W + GAP)).max(1.0) as usize
}

pub fn height(w: f32) -> f32 {
    CARDS_TOP + READY.len().div_ceil(in_row(w)) as f32 * (CARD_H + GAP) - GAP + 20.0
}

/// What the settings have now.
fn now(cfg: &Config) -> Ready {
    let t = &cfg.taskbar;
    Ready { middle: t.color, ends: [t.color_start, t.color_end] }
}

/// As the settings file has `r`.
pub fn keys(r: Ready) -> [(&'static str, String); 3] {
    let value = |c: Option<Rgba>| super::edit::toml_string(&c.map_or_else(String::new, super::colour::code));
    [("color", value(r.middle)), ("color_start", value(r.ends[0])), ("color_end", value(r.ends[1]))]
}

/// Whether the setting `table`.`key` is one of the dock's three colours.
pub fn is_one(table: &str, key: &str) -> bool {
    table == "taskbar" && matches!(key, "color" | "color_start" | "color_end")
}

/// The dock's colours in the settings, with those being dragged right now, a
/// colour or a slider's percent, in their place: they show before they are saved.
pub fn shown(cfg: &Config, colour: Option<(&str, Rgba)>, slider: Option<(&str, f32)>) -> Wash {
    let mut t = cfg.taskbar.clone();
    match colour {
        Some(("color", c)) => t.color = Some(c),
        Some(("color_start", c)) => t.color_start = Some(c),
        Some(("color_end", c)) => t.color_end = Some(c),
        _ => {}
    }
    match slider {
        Some(("color_reach", v)) => t.color_reach = v,
        Some(("color_strength", v)) => t.color_strength = v,
        _ => {}
    }
    t.wash()
}

/// The page behind is dark, so a see-through dock is shown a little denser.
fn tint(cfg: &Config) -> Rgba {
    let t = cfg.active_theme().tint;
    Rgba(t.0, t.1, t.2, t.3.max(0xD8))
}

/// The dock as it looks in the colours of `wash`.
fn preview(p: &mut Painter, r: RectF, cfg: &Config, wash: &Wash) {
    let theme = cfg.active_theme();
    p.colours_across(r, R_CARD, &wash.stops(tint(cfg)));
    p.round_rect_stroke(r, R_CARD, 1.0, faint(0x18));
    draw_dock(p, r, cfg, theme.text, theme.accent);
}

/// The dock again beside an open picker, as the large one may be scrolled away.
/// `r` is the row, its words `top` tall, and `taken` the picker's width.
pub fn draw_beside(p: &mut Painter, r: RectF, top: f32, taken: f32, cfg: &Config, wash: &Wash) {
    let w = r.w - taken - 3.0 * INSET;
    if w >= BESIDE_MIN {
        preview(p, RectF { x: r.x + INSET, y: r.y + top, w, h: STRIP_H }, cfg, wash);
    }
}

/// Draws the dock and the ready ones, and returns where those can be pressed.
pub fn draw(p: &mut Painter, ptr: &Pointer, r: RectF, cfg: &Config, wash: &Wash) -> Vec<(RectF, Ready)> {
    let (text, tint) = (cfg.active_theme().text, tint(cfg));
    let strip = RectF { x: r.x + INSET, y: r.y + STRIP_TOP, w: r.w - 2.0 * INSET, h: STRIP_H };
    preview(p, strip, cfg, wash);

    let (chosen, n) = (now(cfg), in_row(r.w));
    let w = (strip.w - (n - 1) as f32 * GAP) / n as f32;
    READY
        .into_iter()
        .enumerate()
        .map(|(i, one)| {
            let card = RectF { x: strip.x + (i % n) as f32 * (w + GAP), y: r.y + CARDS_TOP + (i / n) as f32 * (CARD_H + GAP), w, h: CARD_H };
            let look = ptr.look(card);
            let ring = RectF { x: card.x - 3.0, y: card.y - 3.0, w: card.w + 6.0, h: card.h + 6.0 };
            if one == chosen {
                p.round_rect_stroke(ring, R_CONTROL + 2.5, 2.0, p.theme.accent);
            } else if look != Look::Idle {
                p.round_rect_stroke(ring, R_CONTROL + 2.5, 1.5, lit(0x40, look));
            }
            p.colours_across(card, R_CONTROL, &Wash { middle: one.middle, ends: one.ends, ..*wash }.stops(tint));
            p.round_rect_stroke(card, R_CONTROL, 1.0, faint(0x18));
            if one.middle.is_none() {
                p.text(tr("Theme"), card, &TextStyle { size: 12.0, color: text, align: Align::Center, ..TextStyle::default() });
            }
            if look == Look::Pressed {
                p.round_rect(card, R_CONTROL, Rgba(0, 0, 0, 0x30));
            }
            (card, one)
        })
        .collect()
}

/// A dock drawn in few strokes, so one sees how its things stand out.
fn draw_dock(p: &mut Painter, r: RectF, cfg: &Config, text: Rgba, accent: Rgba) {
    let cy = r.y + r.h / 2.0;
    let logo = cfg.taskbar.start_color.unwrap_or(accent);
    for (dx, dy) in [(0.0, -8.0), (8.5, -8.0), (0.0, 0.5), (8.5, 0.5)] {
        p.round_rect(RectF { x: r.x + 16.0 + dx, y: cy + dy, w: 7.5, h: 7.5 }, 1.0, logo);
    }
    // With little room, only some of the apps.
    let n = (((r.w - 150.0) / 34.0) as usize).min(5);
    const APPS: [Rgba; 5] = [Rgba(0xF6, 0xC3, 0x44, 0xFF), Rgba(0x3B, 0x9E, 0xFF, 0xFF), Rgba(0x35, 0xC7, 0x6F, 0xFF), Rgba(0xE8, 0x6A, 0x4F, 0xFF), WHITE];
    let from = r.x + r.w / 2.0 - (n as f32 * 34.0 - 12.0) / 2.0;
    for (i, c) in APPS.into_iter().take(n).enumerate() {
        p.round_rect(RectF { x: from + i as f32 * 34.0, y: cy - 11.0, w: 22.0, h: 22.0 }, 5.0, c);
    }
    let time = cfg.taskbar.clock_time_color.unwrap_or(text);
    p.text("12:34", RectF { x: r.x + r.w - 76.0, y: cy - 10.0, w: 60.0, h: 20.0 }, &TextStyle { size: 13.0, color: time, align: Align::Right, ..TextStyle::default() });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::edit::set_value;

    #[test]
    fn a_ready_one_is_saved_and_known_again() {
        for one in READY {
            let text = keys(one).iter().fold(String::new(), |t, (k, v)| set_value(&t, "taskbar", k, v));
            assert_eq!(now(&crate::config::parse(&text).unwrap()), one);
        }
        assert_eq!(now(&Config::default()), READY[0], "the theme's own at first");
    }

    #[test]
    fn white_words_can_be_read_on_every_ready_one() {
        let part = |v: u8| {
            let v = f32::from(v) / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        let set = Config::default().taskbar.wash();
        for one in &READY[1..] {
            for (_, c) in (Wash { middle: one.middle, ends: one.ends, strength: 1.0, ..set }).stops(Rgba(0, 0, 0, 0xFF)) {
                let light = 0.2126 * part(c.0) + 0.7152 * part(c.1) + 0.0722 * part(c.2);
                assert!(1.05 / (light + 0.05) >= 3.0, "{one:?}: {c:?}");
            }
        }
    }

    #[test]
    fn a_dragged_colour_shows_before_it_is_saved() {
        let (cfg, c) = (Config::default(), Rgba(1, 2, 3, 0xFF));
        let with = |key| shown(&cfg, Some((key, c)), None);
        assert_eq!(with("color").middle, Some(c));
        assert_eq!((with("color_start").ends, with("color_end").ends), ([Some(c), None], [None, Some(c)]));
        assert_eq!(with("clock_color"), cfg.taskbar.wash());
        assert_eq!(shown(&cfg, None, Some(("color_reach", 20.0))).reach, 0.2);
        assert_eq!(shown(&cfg, None, Some(("color_strength", 40.0))).strength, 0.4);
    }
}
