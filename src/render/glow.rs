//! A soft light inside a rounded box, breathing in a colour of its own (the
//! dock's media keys, the fork's own). Three wide lights lie over each other:
//! the colour asked for in the middle, and beside it two that wander through
//! the hues next to it (unless it is `plain`). The compositor does it all, so the app does no work
//! per frame; when it is off, nothing runs.

use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::Foundation::TimeSpan;
use windows::UI::Color;
use windows::UI::Composition::{AnimationIterationBehavior, CompositionRoundedRectangleGeometry, Compositor, ContainerVisual, SpriteVisual};
use windows::core::{HSTRING, Result};

use crate::config::Rgba;
use crate::layout::RectF;
use crate::render::image::{hsv_to_rgb, rgb_to_hsv};

/// One of the lights in the box.
struct Lamp {
    /// Where its middle is along the box (0 to 1).
    along: f32,
    /// How strong its middle is at its brightest and at full `strength`: the
    /// keys before it have to stay easy to see.
    alpha: f32,
    /// One breath, in and out. Each has its own, so the light never repeats
    /// itself as a lamp switched on and off would.
    breath_ms: i64,
    /// The hues it wanders through and back, in degrees from the colour.
    hues: &'static [f32],
}

/// Hues near the colour on purpose: with others further off, the owner found it
/// as distracting as RGB lighting. At half its strength it is as quiet as they
/// wanted it; the rest is there for who turns it up (`media_strength`).
const LAMPS: [Lamp; 3] = [
    Lamp { along: 0.08, alpha: 0.4, breath_ms: 6700, hues: &[-15.0, -30.0, -45.0] },
    Lamp { along: 0.92, alpha: 0.4, breath_ms: 7900, hues: &[15.0, 30.0, 45.0] },
    Lamp { along: 0.5, alpha: 0.48, breath_ms: 5200, hues: &[0.0] },
];
/// How far a light reaches, next to the box: along it, and across it. Past the
/// box on every side, so no edge of it shows.
const REACH: [f32; 2] = [0.62, 1.5];
/// How a light dies away from its middle outwards: slowly, then quickly, then
/// slowly again, as real light seen through frosted glass does.
const FALL: [(f32, f32); 5] = [(0.0, 1.0), (0.25, 0.84), (0.5, 0.5), (0.75, 0.18), (1.0, 0.0)];
/// Colourful enough that its hue can be told.
const MIN_SATURATION: f32 = 0.45;
/// Breathed out, next to its brightest.
const LOW: f32 = 0.5;
/// For those who switched Windows' animations off: it stands still at this.
const STILL: f32 = 0.7;
/// Through all its hues and back.
const WANDER_MS: i64 = 40_000;
/// Coming, going, and changing from one colour to the next.
const FADE_MS: i64 = 600;

/// Where it is and how it looks (physical px, in the content's frame).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Glow {
    pub at: RectF,
    pub radius: f32,
    pub color: Rgba,
    /// Only this colour, without the hues next to it.
    pub plain: bool,
    /// Next to the strongest it can be (0 to 1).
    pub strength: f32,
    pub breathes: bool,
}

pub struct GlowVisual {
    pub layer: ContainerVisual,
    lit: Option<(Glow, Lights)>,
    /// The last ones, fading out.
    leaving: Option<Lights>,
}

/// The lights of one colour, in their box.
struct Lights {
    room: ContainerVisual,
    clip: CompositionRoundedRectangleGeometry,
    lamps: Vec<SpriteVisual>,
    /// Around each lamp, turned down as `strength` says: the lamp's own opacity
    /// is its breath, which goes on while a slider is dragged.
    dimmers: Vec<ContainerVisual>,
}

fn span(ms: i64) -> TimeSpan {
    TimeSpan { duration: ms * 10_000 }
}

fn strong(c: Rgba, alpha: f32) -> Color {
    Color { A: (alpha * 255.0).round() as u8, R: c.0, G: c.1, B: c.2 }
}

/// `c` with its hue `by` degrees on, as bright as it was.
fn turned(c: Rgba, by: f32) -> Rgba {
    if by == 0.0 {
        return c;
    }
    let (h, s, v) = rgb_to_hsv(c.0 as f32 / 255.0, c.1 as f32 / 255.0, c.2 as f32 / 255.0);
    let (r, g, b) = hsv_to_rgb((h + by).rem_euclid(360.0), s.max(MIN_SATURATION), v);
    let to8 = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    Rgba(to8(r), to8(g), to8(b), c.3)
}

impl Lamp {
    /// The hues it wanders through when the light is one `plain` colour or not.
    fn wanders(&self, plain: bool) -> &'static [f32] {
        if plain { &[0.0] } else { self.hues }
    }
}

impl GlowVisual {
    pub fn new(c: &Compositor) -> Result<Self> {
        Ok(Self { layer: c.CreateContainerVisual()?, lit: None, leaving: None })
    }

    /// Shows it as `glow` says, or fades it out. The same again changes
    /// nothing, so that a dock that draws often doesn't disturb its breath.
    pub fn set(&mut self, c: &Compositor, glow: Option<Glow>) -> Result<()> {
        let was = self.lit.as_ref().map(|(g, _)| *g);
        if was == glow {
            return Ok(());
        }
        // Another colour is other lights: these fade out while those come.
        if was.map(|w| (w.color, w.plain, w.breathes)) != glow.map(|g| (g.color, g.plain, g.breathes)) {
            if let Some(old) = self.leaving.take() {
                self.layer.Children()?.Remove(&old.room)?;
            }
            if let Some((_, old)) = self.lit.take() {
                old.put_out(c)?;
                self.leaving = Some(old);
            }
        }
        let Some(g) = glow else { return Ok(()) };
        let lights = match self.lit.take() {
            Some((_, l)) => l,
            None => {
                let l = Lights::new(c, &g)?;
                self.layer.Children()?.InsertAtTop(&l.room)?;
                fade(c, &l.room, 1.0)?;
                l
            }
        };
        lights.put(&g)?;
        self.lit = Some((g, lights));
        Ok(())
    }
}

fn fade(c: &Compositor, what: &ContainerVisual, to: f32) -> Result<()> {
    let a = c.CreateScalarKeyFrameAnimation()?;
    a.InsertKeyFrame(1.0, to)?;
    a.SetDuration(span(FADE_MS))?;
    what.StartAnimation(&HSTRING::from("Opacity"), &a)
}

impl Lights {
    fn new(c: &Compositor, g: &Glow) -> Result<Self> {
        let room = c.CreateContainerVisual()?;
        room.SetOpacity(0.0)?;
        let clip = c.CreateRoundedRectangleGeometry()?;
        room.SetClip(&c.CreateGeometricClipWithGeometry(&clip)?)?;
        let lamps = LAMPS.iter().map(|l| lamp(c, l, g)).collect::<Result<Vec<_>>>()?;
        let mut dimmers = Vec::new();
        for l in &lamps {
            let d = c.CreateContainerVisual()?;
            d.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
            d.Children()?.InsertAtTop(l)?;
            room.Children()?.InsertAtTop(&d)?;
            dimmers.push(d);
        }
        Ok(Self { room, clip, lamps, dimmers })
    }

    fn put(&self, g: &Glow) -> Result<()> {
        let size = Vector2 { x: g.at.w, y: g.at.h };
        self.room.SetOffset(Vector3 { x: g.at.x, y: g.at.y, z: 0.0 })?;
        self.room.SetSize(size)?;
        for d in &self.dimmers {
            d.SetOpacity(g.strength)?;
        }
        self.clip.SetSize(size)?;
        self.clip.SetCornerRadius(Vector2 { x: g.radius, y: g.radius })
    }

    /// Fades out, holding its breath.
    fn put_out(&self, c: &Compositor) -> Result<()> {
        for l in &self.lamps {
            l.StopAnimation(&HSTRING::from("Opacity"))?;
        }
        fade(c, &self.room, 0.0)
    }
}

fn lamp(c: &Compositor, lamp: &Lamp, g: &Glow) -> Result<SpriteVisual> {
    // Along the dock, whichever way it stands.
    let way = |along: f32, across: f32| if g.at.h > g.at.w { Vector2 { x: across, y: along } } else { Vector2 { x: along, y: across } };
    let hues = lamp.wanders(g.plain);
    let brush = c.CreateRadialGradientBrush()?;
    brush.SetEllipseCenter(way(lamp.along, 0.5))?;
    brush.SetEllipseRadius(way(REACH[0], REACH[1]))?;
    for (at, bright) in FALL {
        let color = |by: f32| strong(turned(g.color, by), lamp.alpha * bright);
        let stop = c.CreateColorGradientStopWithOffsetAndColor(at, color(hues[0]))?;
        brush.ColorStops()?.Append(&stop)?;
        if g.breathes && hues.len() > 1 {
            // There and back, so that it never jumps.
            let steps = hues.len() - 1;
            let a = c.CreateColorKeyFrameAnimation()?;
            for (i, hue) in hues.iter().chain(hues.iter().rev().skip(1)).enumerate() {
                a.InsertKeyFrame(i as f32 / (2 * steps) as f32, color(*hue))?;
            }
            a.SetDuration(span(WANDER_MS))?;
            a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
            stop.StartAnimation(&HSTRING::from("Color"), &a)?;
        }
    }
    let v = c.CreateSpriteVisual()?;
    v.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
    v.SetBrush(&brush)?;
    if !g.breathes {
        v.SetOpacity(STILL)?;
        return Ok(v);
    }
    // Slow at both ends, as a breath is.
    let ease = c.CreateCubicBezierEasingFunction(Vector2 { x: 0.37, y: 0.0 }, Vector2 { x: 0.63, y: 1.0 })?;
    let a = c.CreateScalarKeyFrameAnimation()?;
    a.InsertKeyFrame(0.0, LOW)?;
    a.InsertKeyFrameWithEasingFunction(0.5, 1.0, &ease)?;
    a.InsertKeyFrameWithEasingFunction(1.0, LOW, &ease)?;
    a.SetDuration(span(lamp.breath_ms))?;
    a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
    v.StartAnimation(&HSTRING::from("Opacity"), &a)?;
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_light_has_one_colour_only() {
        assert!(LAMPS.iter().all(|l| l.wanders(true) == [0.0]));
        assert_eq!(LAMPS.iter().filter(|l| l.wanders(false).len() > 1).count(), 2);
    }

    #[test]
    fn the_lights_beside_a_colour_have_hues_of_their_own() {
        let red = Rgba(255, 0, 0, 255);
        assert_eq!(turned(red, 0.0), red);
        assert_eq!(turned(red, 120.0), Rgba(0, 255, 0, 255));
        assert_eq!(turned(red, -120.0), Rgba(0, 0, 255, 255));
        // A pale one gets colourful enough to tell.
        let Rgba(r, g, b, _) = turned(Rgba(255, 230, 230, 255), 120.0);
        assert!(g == 255 && r < 150 && b < 150, "{r} {g} {b}");
    }
}
