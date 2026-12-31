//! Colours of the user's own on the dock (the fork's own): one for all of it,
//! and one at each end that softly runs into it. They take the place of the
//! theme's colour and are just as see-through, so the glass stays glass.

use windows::Foundation::Numerics::Vector2;
use windows::UI::Color;
use windows::UI::Composition::{CompositionBrush, CompositionMappingMode, Compositor};
use windows::core::{Interface, Result};

use crate::config::Rgba;

/// Steps in which an end's colour runs out. With only one, the eye sees a line
/// where it stops.
const STEPS: usize = 6;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Wash {
    /// All of the dock; `None` is the theme's colour.
    pub middle: Option<Rgba>,
    /// Its two ends, left and right or top and bottom; `None` is as the middle.
    pub ends: [Option<Rgba>; 2],
    /// How far each end's colour goes, as a share of the dock (0..=0.5).
    pub reach: f32,
    /// How much of an end's colour there is at the very end (0..=1).
    pub strength: f32,
}

impl Wash {
    /// Nothing to add to the theme's colour.
    pub fn is_plain(&self) -> bool {
        self.middle.is_none() && !self.fades()
    }

    fn fades(&self) -> bool {
        self.strength > 0.0 && self.reach > 0.0 && self.ends.iter().any(Option::is_some)
    }

    /// The colour in the middle, over a theme whose colour is `tint`.
    fn base(&self, tint: Rgba) -> Rgba {
        self.middle.map_or(tint, |c| Rgba(c.0, c.1, c.2, tint.3))
    }

    /// The colour at the first or last end.
    pub fn end(&self, tint: Rgba, last: bool) -> Rgba {
        let base = self.base(tint);
        match self.ends[usize::from(last)].filter(|_| self.reach > 0.0) {
            Some(c) => mix(base, c, self.strength),
            None => base,
        }
    }

    /// (place from 0 to 1, colour) along the dock, in order.
    pub fn stops(&self, tint: Rgba) -> Vec<(f32, Rgba)> {
        let base = self.base(tint);
        if !self.fades() {
            return vec![(0.0, base), (1.0, base)];
        }
        let side = |last: bool| -> Vec<(f32, Rgba)> {
            let end = self.end(tint, last);
            if end == base {
                return vec![(0.0, base)];
            }
            (0..=STEPS)
                .map(|i| {
                    let t = i as f32 / STEPS as f32;
                    // Slow at both ends of the way, so neither shows.
                    (t * self.reach, mix(end, base, t * t * (3.0 - 2.0 * t)))
                })
                .collect()
        };
        let mut all = side(false);
        all.extend(side(true).into_iter().rev().map(|(at, c)| (1.0 - at, c)));
        all
    }
}

/// `b` over `a` by `share`, as see-through as `a`.
fn mix(a: Rgba, b: Rgba, share: f32) -> Rgba {
    let part = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * share.clamp(0.0, 1.0)).round() as u8;
    Rgba(part(a.0, b.0), part(a.1, b.1), part(a.2, b.2), a.3)
}

/// A brush with `stops` along whatever it fills, however large that grows.
pub fn brush(c: &Compositor, stops: &[(f32, Rgba)], vertical: bool) -> Result<CompositionBrush> {
    let b = c.CreateLinearGradientBrush()?;
    b.SetMappingMode(CompositionMappingMode::Relative)?;
    b.SetStartPoint(Vector2 { x: 0.0, y: 0.0 })?;
    b.SetEndPoint(if vertical { Vector2 { x: 0.0, y: 1.0 } } else { Vector2 { x: 1.0, y: 0.0 } })?;
    let all = b.ColorStops()?;
    for &(at, k) in stops {
        all.Append(&c.CreateColorGradientStopWithOffsetAndColor(at, Color { A: k.3, R: k.0, G: k.1, B: k.2 })?)?;
    }
    b.cast()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TINT: Rgba = Rgba(0x1C, 0x1C, 0x1E, 0x80);
    const RED: Rgba = Rgba(0xFF, 0, 0, 0xFF);
    const BLUE: Rgba = Rgba(0, 0, 0xFF, 0xFF);

    fn wash(middle: Option<Rgba>, ends: [Option<Rgba>; 2]) -> Wash {
        Wash { middle, ends, reach: 0.3, strength: 1.0 }
    }

    #[test]
    fn without_colours_the_dock_is_as_its_theme() {
        let w = wash(None, [None; 2]);
        assert!(w.is_plain());
        assert_eq!(w.stops(TINT), [(0.0, TINT), (1.0, TINT)]);
        assert!(Wash { strength: 0.0, ..wash(None, [Some(RED); 2]) }.is_plain(), "turned all the way down");
        assert!(!wash(Some(BLUE), [None; 2]).is_plain());
    }

    #[test]
    fn the_ends_run_into_the_middle_and_stay_as_see_through() {
        let w = wash(Some(BLUE), [Some(RED), None]);
        let s = w.stops(TINT);
        assert_eq!((s[0], s[STEPS]), ((0.0, Rgba(0xFF, 0, 0, 0x80)), (0.3, Rgba(0, 0, 0xFF, 0x80))));
        assert_eq!(*s.last().unwrap(), (1.0, Rgba(0, 0, 0xFF, 0x80)), "no colour of its own there");
        assert!(s.iter().all(|(_, c)| c.3 == TINT.3));
        assert!(s.windows(2).all(|p| p[0].0 <= p[1].0 && p[0].1.0 >= p[1].1.0), "{s:?}");
    }

    #[test]
    fn both_ends_may_meet_in_the_middle_but_never_cross() {
        let w = Wash { reach: 0.5, ..wash(None, [Some(RED), Some(BLUE)]) };
        let s = w.stops(TINT);
        assert!(s.windows(2).all(|p| p[0].0 <= p[1].0), "{s:?}");
        assert_eq!((s[0].1, s.last().unwrap().1), (w.end(TINT, false), w.end(TINT, true)));
    }

    #[test]
    fn strength_says_how_much_of_the_end_colour_there_is() {
        let w = Wash { strength: 0.5, ..wash(Some(Rgba(0, 0, 0, 0xFF)), [Some(Rgba(200, 100, 0, 0xFF)); 2]) };
        assert_eq!(w.end(TINT, false), Rgba(100, 50, 0, 0x80));
    }
}
