//! A soft light inside a rounded box, breathing in a colour of its own (the
//! dock's media keys, the fork's own). The compositor does the breathing, so
//! the app does no work per frame; when it is off, nothing runs.

use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::Foundation::TimeSpan;
use windows::UI::Color;
use windows::UI::Composition::{
    AnimationIterationBehavior, CompositionColorGradientStop, CompositionRoundedRectangleGeometry, Compositor, ContainerVisual, SpriteVisual,
};
use windows::core::{HSTRING, Result};

use crate::config::Rgba;
use crate::layout::RectF;

/// How strong it is in the middle and at the ends, at its brightest: the keys
/// before it have to stay easy to see.
const STRENGTH: [u8; 2] = [0x78, 0x1C];
/// Breathed out, next to its brightest.
const LOW: f32 = 0.3;
/// For those who switched Windows' animations off: it stands still at this.
const STILL: f32 = 0.65;
/// One breath, in and out.
const BREATH_MS: i64 = 3800;
/// Coming, going, and changing from one colour to the next.
const FADE_MS: i64 = 600;

/// Where it is and how it looks (physical px, in the content's frame).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Glow {
    pub at: RectF,
    pub radius: f32,
    pub color: Rgba,
    pub breathes: bool,
}

pub struct GlowVisual {
    /// Fades it in and out; the light in it breathes meanwhile.
    pub layer: ContainerVisual,
    light: SpriteVisual,
    clip: CompositionRoundedRectangleGeometry,
    stops: [CompositionColorGradientStop; 2],
    shown: Option<Glow>,
}

fn span(ms: i64) -> TimeSpan {
    TimeSpan { duration: ms * 10_000 }
}

fn strong(c: Rgba, alpha: u8) -> Color {
    Color { A: alpha, R: c.0, G: c.1, B: c.2 }
}

impl GlowVisual {
    pub fn new(c: &Compositor) -> Result<Self> {
        let layer = c.CreateContainerVisual()?;
        layer.SetOpacity(0.0)?;
        let light = c.CreateSpriteVisual()?;
        let clip = c.CreateRoundedRectangleGeometry()?;
        light.SetClip(&c.CreateGeometricClipWithGeometry(&clip)?)?;
        let brush = c.CreateRadialGradientBrush()?;
        let none = strong(Rgba(0, 0, 0, 0), 0);
        let stops = [c.CreateColorGradientStopWithOffsetAndColor(0.0, none)?, c.CreateColorGradientStopWithOffsetAndColor(1.0, none)?];
        for s in &stops {
            brush.ColorStops()?.Append(s)?;
        }
        light.SetBrush(&brush)?;
        layer.Children()?.InsertAtTop(&light)?;
        Ok(Self { layer, light, clip, stops, shown: None })
    }

    /// Shows it as `glow` says, or fades it out. The same again changes
    /// nothing, so that a dock that draws often doesn't disturb its breath.
    pub fn set(&mut self, c: &Compositor, glow: Option<Glow>) -> Result<()> {
        let was = self.shown;
        if was == glow {
            return Ok(());
        }
        self.shown = glow;
        let Some(g) = glow else {
            self.light.StopAnimation(&HSTRING::from("Opacity"))?;
            return self.fade_to(c, 0.0);
        };
        if was.is_none_or(|w| (w.at, w.radius) != (g.at, g.radius)) {
            let size = Vector2 { x: g.at.w, y: g.at.h };
            self.light.SetOffset(Vector3 { x: g.at.x, y: g.at.y, z: 0.0 })?;
            self.light.SetSize(size)?;
            self.clip.SetSize(size)?;
            self.clip.SetCornerRadius(Vector2 { x: g.radius, y: g.radius })?;
        }
        if was.is_none_or(|w| w.color != g.color) {
            // From one track's colour into the next one's.
            for (stop, alpha) in self.stops.iter().zip(STRENGTH) {
                let a = c.CreateColorKeyFrameAnimation()?;
                a.InsertKeyFrame(1.0, strong(g.color, alpha))?;
                a.SetDuration(span(if was.is_some() { FADE_MS } else { 1 }))?;
                stop.StartAnimation(&HSTRING::from("Color"), &a)?;
            }
        }
        if was.is_none_or(|w| w.breathes != g.breathes) {
            self.breathe(c, g.breathes)?;
        }
        if was.is_none() { self.fade_to(c, 1.0) } else { Ok(()) }
    }

    fn fade_to(&self, c: &Compositor, to: f32) -> Result<()> {
        let a = c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(1.0, to)?;
        a.SetDuration(span(FADE_MS))?;
        self.layer.StartAnimation(&HSTRING::from("Opacity"), &a)
    }

    fn breathe(&self, c: &Compositor, on: bool) -> Result<()> {
        let opacity = HSTRING::from("Opacity");
        if !on {
            self.light.StopAnimation(&opacity)?;
            return self.light.SetOpacity(STILL);
        }
        // Slow at both ends, as a breath is.
        let ease = c.CreateCubicBezierEasingFunction(Vector2 { x: 0.37, y: 0.0 }, Vector2 { x: 0.63, y: 1.0 })?;
        let a = c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(0.0, LOW)?;
        a.InsertKeyFrameWithEasingFunction(0.5, 1.0, &ease)?;
        a.InsertKeyFrameWithEasingFunction(1.0, LOW, &ease)?;
        a.SetDuration(span(BREATH_MS))?;
        a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
        self.light.StartAnimation(&opacity, &a)
    }
}
