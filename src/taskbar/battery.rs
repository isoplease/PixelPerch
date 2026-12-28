//! The laptop's own battery on the dock (`[taskbar] battery_look`): drawn as a
//! battery with its percentage inside. It shows by itself on a PC that has one;
//! Windows reports every change, so nothing is asked in between.

use windows::Foundation::Numerics::Vector2;

use crate::config::{Rgba, Theme};
use crate::controls::system::Power;
use crate::i18n::{tr, trf};
use crate::layout::RectF;
use crate::ui::painter::{Align, Painter, TextStyle};

/// The battery itself (DIP), without the little pole at its end.
const BODY_W: f32 = 32.0;
const BODY_H: f32 = 17.0;
const RADIUS: f32 = 5.0;
const POLE_W: f32 = 2.0;
const POLE_H: f32 = 6.0;
const POLE_GAP: f32 = 1.0;
const TEXT: f32 = 12.0;
const LINE_H: f32 = 16.0;
/// The bolt while it is plugged in, before the battery.
const BOLT: f32 = 12.0;
const BOLT_GAP: f32 = 2.0;
/// What is left of an almost empty one still shows, past the round corners.
const LEAST: f32 = 4.0;
/// From here down it is amber, then red, unless it is plugged in.
const LOW: u8 = 20;
const NEARLY_EMPTY: u8 = 10;

const AMBER: Rgba = Rgba(0xFF, 0xB0, 0x20, 0xFF);
const RED: Rgba = Rgba(0xF0, 0x4F, 0x4F, 0xFF);
/// The empty part, in the text's colour.
const TRACK_ALPHA: u8 = 0x38;
const POLE_ALPHA: u8 = 0x80;
/// The bolt's corners, in twelfths of its box.
const BOLT_SHAPE: [(f32, f32); 6] = [(7.0, 0.0), (2.0, 7.0), (5.4, 7.0), (4.6, 12.0), (10.0, 4.8), (6.4, 4.8)];

/// `green` is what the theme has for charging.
fn colour(pct: u8, plugged: bool, theme: &Theme, green: Rgba) -> Rgba {
    if plugged {
        green
    } else if pct <= NEARLY_EMPTY {
        RED
    } else if pct <= LOW {
        AMBER
    } else {
        theme.text
    }
}

/// Black or white, whichever can be read on `c`.
fn text_on(c: Rgba) -> Rgba {
    let Rgba(r, g, b, _) = c;
    let light = 0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b);
    if light > 140.0 { Rgba(0x10, 0x12, 0x16, 0xFF) } else { Rgba(0xFF, 0xFF, 0xFF, 0xFF) }
}

fn filled(pct: u8) -> f32 {
    match pct {
        0 => 0.0,
        _ => (BODY_W * f32::from(pct.min(100)) / 100.0).clamp(LEAST, BODY_W),
    }
}

/// The bolt (when plugged in) and the body, centred together; down a side the
/// bolt is over the battery.
fn spots(cell: RectF, plugged: bool, narrow: bool) -> (Option<RectF>, RectF) {
    let w = BODY_W + POLE_GAP + POLE_W;
    let (bolt_w, bolt_h) = match (plugged, narrow) {
        (false, _) => (0.0, 0.0),
        (true, false) => (BOLT + BOLT_GAP, 0.0),
        (true, true) => (0.0, BOLT + BOLT_GAP),
    };
    let x = cell.x + (cell.w - bolt_w - w) / 2.0;
    let y = cell.y + (cell.h - bolt_h - BODY_H) / 2.0;
    let body = RectF { x: x + bolt_w, y: y + bolt_h, w: BODY_W, h: BODY_H };
    let bolt = plugged.then(|| if narrow {
        RectF { x: cell.x + (cell.w - BOLT) / 2.0, y, w: BOLT, h: BOLT }
    } else {
        RectF { x, y: cell.y + (cell.h - BOLT) / 2.0, w: BOLT, h: BOLT }
    });
    (bolt, body)
}

pub fn draw(p: &mut Painter, cell: RectF, (pct, plugged): (u8, bool), theme: &Theme, green: Rgba, narrow: bool) {
    let c = colour(pct, plugged, theme, green);
    let (bolt, body) = spots(cell, plugged, narrow);
    if let Some(r) = bolt {
        p.fill_polygon(&BOLT_SHAPE.map(|(x, y)| Vector2 { x: r.x + x * r.w / 12.0, y: r.y + y * r.h / 12.0 }), c);
    }
    let Rgba(r, g, b, _) = theme.text;
    p.round_rect(body, RADIUS, Rgba(r, g, b, TRACK_ALPHA));
    let pole = RectF { x: body.x + body.w + POLE_GAP, y: body.y + (body.h - POLE_H) / 2.0, w: POLE_W, h: POLE_H };
    p.round_rect(pole, POLE_W / 2.0, if pct >= 100 { c } else { Rgba(r, g, b, POLE_ALPHA) });

    // The number changes its colour where the filling ends.
    let line = RectF { y: body.y + (body.h - LINE_H) / 2.0, h: LINE_H, ..body };
    let label = pct.to_string();
    let st = TextStyle { size: TEXT, weight: 600, color: theme.text, align: Align::Center, ellipsis: false, ..TextStyle::default() };
    let full = filled(pct);
    p.push_clip(RectF { x: body.x + full, w: body.w - full, ..body });
    p.text(&label, line, &st);
    p.pop_clip();
    p.push_clip(RectF { w: full, ..body });
    p.round_rect(body, RADIUS, c);
    p.text(&label, line, &TextStyle { color: text_on(c), ..st });
    p.pop_clip();
}

/// "84%, charging", or "62% · 3 h 20 min left" once Windows has worked it out.
pub fn tip(now: Option<Power>) -> String {
    let Some(Power { pct, plugged, charging, left }) = now else { return String::new() };
    let level = format!("{pct}%");
    match left {
        _ if plugged && pct >= 100 => tr("Fully charged").into(),
        _ if charging => trf("{}, charging", &[&level]),
        _ if plugged => trf("{}, plugged in", &[&level]),
        Some(secs) => format!("{level} \u{00B7} {}", trf("{} left", &[&crate::screentime::time_text(u64::from(secs) * 1000)])),
        None => level,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_turns_amber_then_red_but_is_green_while_plugged_in() {
        let (theme, green) = (Theme::default(), Rgba(1, 2, 3, 0xFF));
        let of = |pct, plugged| colour(pct, plugged, &theme, green);
        assert_eq!([of(100, false), of(21, false)], [theme.text; 2]);
        assert_eq!([of(20, false), of(11, false)], [AMBER; 2]);
        assert_eq!([of(10, false), of(0, false)], [RED; 2]);
        assert_eq!([of(5, true), of(100, true)], [green; 2]);
    }

    #[test]
    fn it_fills_with_the_level_and_a_little_left_still_shows() {
        assert_eq!([filled(0), filled(1), filled(50), filled(100)], [0.0, LEAST, BODY_W / 2.0, BODY_W]);
        assert_eq!(filled(200), BODY_W);
    }

    #[test]
    fn it_stays_inside_its_cell_on_every_dock() {
        use crate::taskbar::layout::{BATTERY_LEN, BATTERY_LEN_V};
        for (w, h, narrow) in [(BATTERY_LEN, 32.0, false), (BATTERY_LEN, 48.0, false), (36.0, BATTERY_LEN_V, true), (72.0, BATTERY_LEN_V, true)] {
            let cell = RectF { x: 100.0, y: 7.0, w, h };
            for plugged in [false, true] {
                let (bolt, body) = spots(cell, plugged, narrow);
                assert_eq!(bolt.is_some(), plugged);
                for r in bolt.into_iter().chain([RectF { w: BODY_W + POLE_GAP + POLE_W, ..body }]) {
                    assert!(r.x >= cell.x && r.x + r.w <= cell.x + cell.w, "{w} {plugged}");
                    assert!(r.y >= cell.y && r.y + r.h <= cell.y + cell.h, "{w} {plugged}");
                }
            }
        }
    }

    #[test]
    fn the_tip_says_how_long_it_lasts() {
        let now = Power { pct: 62, plugged: false, charging: false, left: Some(12_000) };
        assert_eq!(tip(Some(now)), "62% \u{00B7} 3 h 20 min left");
        assert_eq!(tip(Some(Power { left: None, ..now })), "62%", "Windows hasn't worked it out yet");
        assert_eq!(tip(Some(Power { plugged: true, charging: true, ..now })), "62%, charging");
        assert_eq!(tip(Some(Power { plugged: true, ..now })), "62%, plugged in", "kept at a limit");
        assert_eq!(tip(Some(Power { pct: 100, plugged: true, ..now })), "Fully charged");
        assert_eq!(tip(None), "");
    }
}
