//! How far a song or video is, on the closed island (the fork's own): a light
//! behind the title that fills the island from the left, over a finer line at
//! its bottom. It stays inside the glass, above the rim. The compositor moves
//! it to the end by itself, so the app does no work per frame and needs no
//! timer: it only hears of it when the player says something new.

use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::Foundation::TimeSpan;
use windows::UI::Color;
use windows::UI::Composition::{CompositionLinearGradientBrush, Compositor, ContainerVisual, SpriteVisual};
use windows::core::{HSTRING, Result};

use crate::config::{Rgba, Theme, glass::Rim};
use crate::layout::RectF;

/// The light behind the title: where the song began, and where it is now.
/// Faint, as the text before it has to stay easy to read.
const WASH: (f32, f32) = (0.07, 0.26);
/// The line at the bottom, likewise.
const LINE: (f32, f32) = (0.3, 0.85);
/// How softly each ends where the song is (DIP).
const WASH_END: f32 = 14.0;
const LINE_END: f32 = 5.0;
const LINE_H: f32 = 1.5;
/// Kept free under the line for the glass's rim (DIP).
const RIM_ROOM: f32 = 1.0;
/// Players report the time a little early or late; less than this is no jump.
const JITTER_MS: u64 = 1_500;
/// The same as a share of the song.
const JITTER_SHARE: f32 = 0.01;
const FADE_MS: i64 = 400;
/// The longest an animation is asked to take: a day.
const LONGEST_MS: u64 = 86_400_000;

/// How far something is, and how long it still plays.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Played {
    /// 0 to 1.
    pub share: f32,
    pub left_ms: u64,
}

impl Played {
    /// `None` without a length, as live streams are.
    pub fn new(position_ms: u64, duration_ms: u64, rate: f64) -> Option<Self> {
        if duration_ms == 0 {
            return None;
        }
        let pos = position_ms.min(duration_ms);
        let rate = if rate.is_finite() && rate > 0.0 { rate } else { 1.0 };
        Some(Self { share: (pos as f64 / duration_ms as f64) as f32, left_ms: ((duration_ms - pos) as f64 / rate) as u64 })
    }

    /// Where it is `ms` later.
    fn after(self, ms: u64) -> Self {
        if ms >= self.left_ms {
            return Self { share: 1.0, left_ms: 0 };
        }
        let part = (ms as f64 / self.left_ms as f64) as f32;
        Self { share: self.share + (1.0 - self.share) * part, left_ms: self.left_ms - ms }
    }

    /// Whether `other` is the same song going on, give or take what players
    /// are off by.
    fn agrees(self, other: Self) -> bool {
        self.left_ms.abs_diff(other.left_ms) <= JITTER_MS && (self.share - other.share).abs() <= JITTER_SHARE
    }
}

/// Where it is and how it looks (physical px, from the island's corner).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Bar {
    /// The island without its shoulders.
    pub body: RectF,
    pub scale: f32,
    pub color: Rgba,
}

/// The colour chosen for the glass's rim, while there is one; else the accent.
pub fn colour(theme: &Theme) -> Rgba {
    theme.glass.rim_color.filter(|_| theme.glass.rim != Rim::None).unwrap_or(theme.accent)
}

/// The line's top and height: whole pixels, and never under the rim.
fn line(body_h: f32, scale: f32) -> (f32, f32) {
    let h = (LINE_H * scale).round().max(1.0);
    ((body_h - (RIM_ROOM * scale).round().max(1.0) - h).max(0.0), h)
}

pub struct ProgressVisual {
    pub layer: ContainerVisual,
    /// As wide as the island, and moved in from its left as the song plays.
    slider: ContainerVisual,
    wash: SpriteVisual,
    line: SpriteVisual,
    /// What is shown, and since when (tick ms).
    shown: Option<(Bar, Played, u64)>,
}

impl ProgressVisual {
    pub fn new(c: &Compositor) -> Result<Self> {
        let layer = c.CreateContainerVisual()?;
        layer.SetIsVisible(false)?;
        let slider = c.CreateContainerVisual()?;
        let (wash, line) = (c.CreateSpriteVisual()?, c.CreateSpriteVisual()?);
        slider.Children()?.InsertAtTop(&wash)?;
        slider.Children()?.InsertAtTop(&line)?;
        layer.Children()?.InsertAtTop(&slider)?;
        Ok(Self { layer, slider, wash, line, shown: None })
    }

    pub fn hide(&mut self) -> Result<()> {
        if self.shown.take().is_some() {
            self.slider.StopAnimation(&HSTRING::from("Offset.X"))?;
            self.layer.SetIsVisible(false)?;
        }
        Ok(())
    }

    /// Shows `at`, going on to the end by itself. What it shows already is
    /// left alone, so it doesn't twitch whenever the player reports the time.
    pub fn show(&mut self, c: &Compositor, bar: Bar, at: Played, now: u64) -> Result<()> {
        let was = self.shown;
        if was.map(|w| w.0) != Some(bar) {
            self.look(c, bar)?;
        } else if was.is_some_and(|(_, p, since)| p.after(now.saturating_sub(since)).agrees(at)) {
            return Ok(());
        }
        self.run(c, bar.body.w, at)?;
        if was.is_none() {
            let a = c.CreateScalarKeyFrameAnimation()?;
            a.InsertKeyFrame(0.0, 0.0)?;
            a.InsertKeyFrame(1.0, 1.0)?;
            a.SetDuration(TimeSpan { duration: FADE_MS * 10_000 })?;
            self.layer.StartAnimation(&HSTRING::from("Opacity"), &a)?;
            self.layer.SetIsVisible(true)?;
        }
        self.shown = Some((bar, at, now));
        Ok(())
    }

    fn look(&self, c: &Compositor, b: Bar) -> Result<()> {
        self.layer.SetOffset(Vector3 { x: b.body.x, y: b.body.y, z: 0.0 })?;
        self.wash.SetSize(Vector2 { x: b.body.w, y: b.body.h })?;
        self.wash.SetBrush(&light(c, b, WASH, WASH_END)?)?;
        let (y, h) = line(b.body.h, b.scale);
        self.line.SetOffset(Vector3 { x: 0.0, y, z: 0.0 })?;
        self.line.SetSize(Vector2 { x: b.body.w, y: h })?;
        self.line.SetBrush(&light(c, b, LINE, LINE_END)?)
    }

    /// From where the song is to the island's other end, in the time left.
    fn run(&self, c: &Compositor, w: f32, at: Played) -> Result<()> {
        // Without an easing of its own a key frame would start and end slowly.
        let even = c.CreateLinearEasingFunction()?;
        let a = c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(0.0, w * (at.share - 1.0))?;
        a.InsertKeyFrameWithEasingFunction(1.0, 0.0, &even)?;
        a.SetDuration(TimeSpan { duration: at.left_ms.clamp(1, LONGEST_MS) as i64 * 10_000 })?;
        self.slider.StartAnimation(&HSTRING::from("Offset.X"), &a)
    }
}

/// Brighter from the first of `strength` to the second, then gone within `end` DIP.
fn light(c: &Compositor, b: Bar, strength: (f32, f32), end: f32) -> Result<CompositionLinearGradientBrush> {
    let brush = c.CreateLinearGradientBrush()?;
    let ends = 1.0 - (end * b.scale / b.body.w.max(1.0)).clamp(0.0, 1.0);
    for (at, alpha) in [(0.0, strength.0), (ends, strength.1), (1.0, 0.0)] {
        let color = Color { A: (alpha * 255.0).round() as u8, R: b.color.0, G: b.color.1, B: b.color.2 };
        brush.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(at, color)?)?;
    }
    Ok(brush)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::parse;

    #[test]
    fn what_has_no_length_has_no_progress() {
        assert_eq!(Played::new(5_000, 0, 1.0), None);
        assert_eq!(Played::new(50_000, 200_000, 1.0), Some(Played { share: 0.25, left_ms: 150_000 }));
        assert_eq!(Played::new(50_000, 200_000, 2.0).unwrap().left_ms, 75_000, "twice as fast, half as long");
        assert_eq!(Played::new(300_000, 200_000, 1.0), Some(Played { share: 1.0, left_ms: 0 }));
    }

    #[test]
    fn a_late_report_is_no_jump_but_a_seek_or_another_song_is() {
        let start = Played::new(50_000, 200_000, 1.0).unwrap();
        let on = start.after(30_000);
        assert!(on.agrees(Played::new(80_000, 200_000, 1.0).unwrap()));
        assert!(on.agrees(Played::new(79_000, 200_000, 1.0).unwrap()), "a second late");
        assert!(!on.agrees(Played::new(110_000, 200_000, 1.0).unwrap()), "a seek");
        assert!(!on.agrees(Played::new(0, 120_000, 1.0).unwrap()), "as much left, but another song");
        assert!(!on.agrees(Played::new(80_000, 200_000, 2.0).unwrap()), "faster now");
        assert_eq!(start.after(999_999), Played { share: 1.0, left_ms: 0 });
    }

    #[test]
    fn the_line_stays_above_the_islands_bottom_at_every_scale() {
        for scale in [1.0, 1.25, 1.5, 2.0, 3.0] {
            let bottom = (34.0f32 * scale).round();
            let (y, h) = line(bottom, scale);
            assert!(h >= 1.0 && y + h <= bottom - 1.0, "{scale}: {y} {h}");
            assert_eq!((y.fract(), h.fract()), (0.0, 0.0), "whole pixels");
        }
    }

    #[test]
    fn it_has_the_rims_colour_or_the_accent() {
        let of = |glass: &str| {
            let c = parse(&format!("[glass]\n{glass}")).unwrap();
            (colour(c.active_theme()), c.active_theme().accent)
        };
        assert_eq!(of("rim = \"halo\"\nrim_color = \"#AA2040\"").0, Rgba(0xAA, 0x20, 0x40, 0xFF));
        for none in ["rim = \"halo\"", "rim_color = \"#AA2040\""] {
            let (got, accent) = of(none);
            assert_eq!(got, accent, "{none}: no coloured rim to see");
        }
    }
}
