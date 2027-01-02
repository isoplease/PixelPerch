//! The compositor visual tree for the island.
//!
//! ```text
//! root (ContainerVisual, window-sized)
//! └── island (ContainerVisual, rounded geometric clip)
//!     ├── backdrop (SpriteVisual: host-backdrop blur, or solid colour)
//!     ├── tint     (SpriteVisual: theme tint colour over the blur)
//!     ├── light    (rim and sheen, if `[glass]` asks; see glass.rs)
//!     ├── hl_layer (ContainerVisual, pinned to the window like content)
//!     │   └── hl   (SpriteVisual: rounded hover highlight; taskbar)
//!     ├── glow     (a breathing light, once one is asked for; see glow.rs)
//!     ├── progress (how far the song is, once one plays; see progress.rs)
//!     └── content  (SpriteVisual: D2D drawing surface)
//! └── shoulders (two corner pieces for the hanging notch; see shoulder.rs)
//! ```
//!
//! Size, offset and corner radius are animated by the compositor itself
//! (spring animations), so the app does no per-frame work.

use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::Foundation::{IReference, TimeSpan, TypedEventHandler};
use windows::UI::Color;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{
    AnimationIterationBehavior, CompositionBatchTypes, CompositionBrush, CompositionDrawingSurface, CompositionPropertySet, CompositionRoundedRectangleGeometry,
    CompositionStretch, Compositor, ContainerVisual, SpriteVisual, Vector2KeyFrameAnimation, Vector3KeyFrameAnimation,
};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Direct2D::ID2D1Factory1;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::{HSTRING, Interface, Result};

use crate::config::{Backdrop, Rgba, Theme};
use crate::events::WM_APP_ANIM_DONE;
use crate::render::device::RenderDevice;
use crate::render::glass::{self, Light, Look};
use crate::render::glow::{Glow, GlowVisual};
use crate::render::progress::{Bar, Played, ProgressVisual};
use crate::render::shoulder::{Edge, Shoulders, body_clip};
use crate::render::wash::{self, Wash};

/// Spring feel: slightly under-damped, quick.
const SPRING_DAMPING: f32 = 0.82;
const SPRING_PERIOD_100NS: i64 = 450_000; // 45 ms

pub struct IslandVisual {
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    island: ContainerVisual,
    geometry: CompositionRoundedRectangleGeometry,
    /// What the rim follows instead while the glass runs on past its ends (see
    /// `run_on`).
    rim_outline: Option<CompositionRoundedRectangleGeometry>,
    backdrop: SpriteVisual,
    tint: SpriteVisual,
    content: SpriteVisual,
    /// The glass highlight under the hovered taskbar icon.
    hl: SpriteVisual,
    hl_geo: CompositionRoundedRectangleGeometry,
    hl_on: bool,
    /// The thin scrollbar over a scrolling tab.
    bar: SpriteVisual,
    bar_geo: CompositionRoundedRectangleGeometry,
    /// Whether the island is drawn (see `set_seen`).
    seen: bool,
    surface: CompositionDrawingSurface,
    /// Equaliser bars shown on the closed island while music plays; animated
    /// by the compositor so the app does no per-frame work.
    bars: ContainerVisual,
    bar_sprites: Vec<SpriteVisual>,
    bars_on: bool,
    hwnd: isize,
    dev_compositor: windows::UI::Composition::Compositor,
    shoulders: Shoulders,
    d2d_factory: ID2D1Factory1,
    /// What is behind the glass, and the look it was made for: kept, as the
    /// tint alone changes with the music.
    behind: Option<(Look, CompositionBrush)>,
    light: Option<Light>,
    /// Colours along it in place of the theme's, and whether they run down it
    /// instead of across (see wash.rs).
    wash: Option<(Wash, bool)>,
    /// Made when it is first asked for.
    glow: Option<GlowVisual>,
    /// Likewise.
    progress: Option<ProgressVisual>,
    /// Where the glass was last put, for a light that comes later.
    place: Option<glass::Place>,
    /// `at`: where the content's corner is in the window. The content stays
    /// there while the island's offset springs.
    anchor: CompositionPropertySet,
    /// The content is drawn from the island's corner (see
    /// `content_from_island`), not the window's.
    content_from_island: bool,
    /// Where the content goes once a shrink has settled (`settle_content`):
    /// it stays put while it fades out.
    content_after: Option<Vector3>,
    /// The next shape goes with its content at once (see
    /// `snap_content_next_shape`).
    snap_content: bool,
    /// The island's size as last set.
    shape_size: Vector2,
    /// How long its animations take next to the usual ones.
    pace: f32,
}

fn color(c: Rgba) -> Color {
    Color { A: c.3, R: c.0, G: c.1, B: c.2 }
}

/// The closed island's fade when it is hidden, and back.
const SEEN_IN_MS: i64 = 80;
const SEEN_OUT_MS: i64 = 250;
/// The hover highlight's fade in and out.
const HIGHLIGHT_FADE_MS: i64 = 120;
/// A popup's entrance: it grows from this scale while fading in, and leaves
/// shrinking back to it while fading out (ms).
const POP_SCALE: f32 = 0.92;
const POP_IN_MS: i64 = 140;
const POP_OUT_MS: i64 = 120;
/// How far past the ends of glass that runs on its rim is drawn (px): further
/// than the soft halo is thick, on any screen.
const RIM_PAST: f32 = 64.0;
/// The shortest an animation can be.
const AT_ONCE: TimeSpan = TimeSpan { duration: 10_000 };
/// A sliding dock's fade.
const SLIDE_FADE_MS: i64 = 200;

/// Puts a property somewhere at once. Setting it plainly is ignored while a
/// spring still moves it, even after `StopAnimation`: it stays wherever the
/// spring had taken it. An animation that stands still takes over for sure,
/// but a spring started at once after it starts from the plain value: set
/// both.
fn at_once2(c: &Compositor, v: Vector2) -> Result<Vector2KeyFrameAnimation> {
    let a = c.CreateVector2KeyFrameAnimation()?;
    a.InsertKeyFrame(0.0, v)?;
    a.InsertKeyFrame(1.0, v)?;
    a.SetDuration(AT_ONCE)?;
    Ok(a)
}

fn at_once3(c: &Compositor, v: Vector3) -> Result<Vector3KeyFrameAnimation> {
    let a = c.CreateVector3KeyFrameAnimation()?;
    a.InsertKeyFrame(0.0, v)?;
    a.InsertKeyFrame(1.0, v)?;
    a.SetDuration(AT_ONCE)?;
    Ok(a)
}

/// A spring's period, `pace` times the usual.
fn period(pace: f32) -> TimeSpan {
    TimeSpan { duration: (SPRING_PERIOD_100NS as f32 * pace) as i64 }
}

fn spring2(c: &windows::UI::Composition::Compositor, pace: f32, v: Vector2) -> Result<windows::UI::Composition::SpringVector2NaturalMotionAnimation> {
    let a = c.CreateSpringVector2Animation()?;
    a.SetFinalValue(&IReference::from(v))?;
    a.SetDampingRatio(SPRING_DAMPING)?;
    a.SetPeriod(period(pace))?;
    Ok(a)
}

fn spring3(c: &windows::UI::Composition::Compositor, pace: f32, v: Vector3) -> Result<windows::UI::Composition::SpringVector3NaturalMotionAnimation> {
    let a = c.CreateSpringVector3Animation()?;
    a.SetFinalValue(&IReference::from(v))?;
    a.SetDampingRatio(SPRING_DAMPING)?;
    a.SetPeriod(period(pace))?;
    Ok(a)
}

fn fade(c: &windows::UI::Composition::Compositor, pace: f32, to: f32, ms: i64) -> Result<windows::UI::Composition::ScalarKeyFrameAnimation> {
    let a = c.CreateScalarKeyFrameAnimation()?;
    a.InsertKeyFrame(1.0, to)?;
    a.SetDuration(TimeSpan { duration: ((ms as f32 * pace) as i64).max(1) * 10_000 })?;
    Ok(a)
}

impl IslandVisual {
    pub fn new(dev: &RenderDevice, hwnd: HWND) -> Result<Self> {
        Self::build(dev, hwnd, true)
    }

    /// Drawn beneath what Windows itself puts on the window (live previews
    /// of other windows).
    pub fn beneath(dev: &RenderDevice, hwnd: HWND) -> Result<Self> {
        Self::build(dev, hwnd, false)
    }

    fn build(dev: &RenderDevice, hwnd: HWND, topmost: bool) -> Result<Self> {
        let c = &dev.compositor;
        let interop: ICompositorDesktopInterop = c.cast()?;
        let target = unsafe { interop.CreateDesktopWindowTarget(hwnd, topmost)? };

        let root = c.CreateContainerVisual()?;
        root.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
        target.SetRoot(&root)?;

        let island = c.CreateContainerVisual()?;
        let geometry = c.CreateRoundedRectangleGeometry()?;
        let clip = c.CreateGeometricClipWithGeometry(&geometry)?;
        island.SetClip(&clip)?;
        root.Children()?.InsertAtTop(&island)?;

        let full = Vector2 { x: 1.0, y: 1.0 };
        let backdrop = c.CreateSpriteVisual()?;
        backdrop.SetRelativeSizeAdjustment(full)?;
        let tint = c.CreateSpriteVisual()?;
        tint.SetRelativeSizeAdjustment(full)?;
        let content = c.CreateSpriteVisual()?;
        let hl_layer = c.CreateContainerVisual()?;
        let hl = c.CreateSpriteVisual()?;
        hl.SetOpacity(0.0)?;
        let hl_geo = c.CreateRoundedRectangleGeometry()?;
        hl.SetClip(&c.CreateGeometricClipWithGeometry(&hl_geo)?)?;
        // The clip follows the highlight's (animated) size.
        let follow = c.CreateExpressionAnimationWithExpression(&HSTRING::from("hl.Size"))?;
        follow.SetReferenceParameter(&HSTRING::from("hl"), &hl)?;
        hl_geo.StartAnimation(&HSTRING::from("Size"), &follow)?;
        hl_layer.Children()?.InsertAtTop(&hl)?;
        let kids = island.Children()?;
        kids.InsertAtTop(&backdrop)?;
        kids.InsertAtTop(&tint)?;
        kids.InsertAtTop(&hl_layer)?;
        kids.InsertAtTop(&content)?;
        let bars = c.CreateContainerVisual()?;
        bars.SetIsVisible(false)?;
        kids.InsertAtTop(&bars)?;
        // The scrollbar lies over the content, in the content's frame.
        let bar_layer = c.CreateContainerVisual()?;
        let bar = c.CreateSpriteVisual()?;
        bar.SetOpacity(0.0)?;
        let bar_geo = c.CreateRoundedRectangleGeometry()?;
        bar.SetClip(&c.CreateGeometricClipWithGeometry(&bar_geo)?)?;
        let follow_bar = c.CreateExpressionAnimationWithExpression(&HSTRING::from("bar.Size"))?;
        follow_bar.SetReferenceParameter(&HSTRING::from("bar"), &bar)?;
        bar_geo.StartAnimation(&HSTRING::from("Size"), &follow_bar)?;
        bar_layer.Children()?.InsertAtTop(&bar)?;
        kids.InsertAtTop(&bar_layer)?;

        let surface = dev.create_surface(1.0, 1.0)?;
        let brush = c.CreateSurfaceBrushWithSurface(&surface)?;
        brush.SetStretch(CompositionStretch::None)?;
        brush.SetHorizontalAlignmentRatio(0.0)?;
        brush.SetVerticalAlignmentRatio(0.0)?;
        content.SetBrush(&brush)?;

        // Keep the content where the island is going while the island's
        // offset animates, so the clip reveals/hides it instead of sliding it.
        let shoulders = Shoulders::new(c, &dev.d2d_factory, &root, &island)?;
        let anchor = c.CreatePropertySet()?;
        anchor.InsertVector3(&HSTRING::from("at"), Vector3::default())?;
        let pin = c.CreateExpressionAnimationWithExpression(&HSTRING::from("anchor.at - island.Offset"))?;
        pin.SetReferenceParameter(&HSTRING::from("island"), &island)?;
        pin.SetReferenceParameter(&HSTRING::from("anchor"), &anchor)?;
        content.StartAnimation(&HSTRING::from("Offset"), &pin)?;
        hl_layer.StartAnimation(&HSTRING::from("Offset"), &pin)?;
        bar_layer.StartAnimation(&HSTRING::from("Offset"), &pin)?;

        Ok(Self {
            _target: target,
            root,
            island,
            geometry,
            rim_outline: None,
            backdrop,
            tint,
            content,
            hl,
            hl_geo,
            hl_on: false,
            bar,
            bar_geo,
            seen: true,
            surface,
            bars,
            bar_sprites: Vec::new(),
            bars_on: false,
            hwnd: hwnd.0 as isize,
            dev_compositor: c.clone(),
            shoulders,
            d2d_factory: dev.d2d_factory.clone(),
            behind: None,
            light: None,
            wash: None,
            glow: None,
            progress: None,
            place: None,
            anchor,
            content_from_island: false,
            content_after: None,
            snap_content: false,
            shape_size: Vector2 { x: 0.0, y: 0.0 },
            pace: 1.0,
        })
    }

    /// Makes its animations take `pace` times as long (1 is the usual).
    /// The content is drawn from the island's own corner and goes where the
    /// island goes (the notch, whose window has room for every size). Others
    /// draw from the window's corner.
    pub fn content_from_island(&mut self) {
        self.content_from_island = true;
    }

    /// The next `set_shape` moves the content to its new place at once, even
    /// when the shape shrinks. For new content (a popup) drawn for the new
    /// size: waiting for the shrink would show it at the old place first.
    pub fn snap_content_next_shape(&mut self) {
        self.snap_content = true;
    }

    /// A shrink has settled: the content goes where the island now is.
    pub fn settle_content(&mut self) -> Result<()> {
        match self.content_after.take() {
            Some(at) => self.anchor.InsertVector3(&HSTRING::from("at"), at),
            None => Ok(()),
        }
    }

    pub fn set_pace(&mut self, pace: f32) {
        self.pace = pace.clamp(0.25, 4.0);
    }

    /// What is behind the glass, as `look` wants it.
    fn behind(&mut self, look: Look) -> Result<CompositionBrush> {
        if let Some((_, b)) = self.behind.as_ref().filter(|(l, _)| *l == look) {
            return Ok(b.clone());
        }
        let c = &self.dev_compositor;
        let b = match glass::backdrop(c, &look) {
            Ok(b) => b,
            // The effects are an extra: without them it is Windows' own blur.
            Err(e) => {
                crate::log::debug(&format!("glass effects failed: {e}"));
                c.CreateHostBackdropBrush()?.cast()?
            }
        };
        self.behind = Some((look, b.clone()));
        Ok(b)
    }

    /// The glass lies from one end of the screen to the other: its rim has no
    /// line across the ends, as if it went on past them. For glass that is
    /// `vertical` those are its top and bottom. Before the first theme.
    pub fn run_on(&mut self, vertical: bool) -> Result<()> {
        let c = &self.dev_compositor;
        let g = c.CreateRoundedRectangleGeometry()?;
        let past = if vertical { Vector2 { x: 0.0, y: RIM_PAST } } else { Vector2 { x: RIM_PAST, y: 0.0 } };
        // The same outline, only longer, so it springs along with the glass.
        for (what, expr) in [("Size", "glass.Size + 2 * past"), ("Offset", "glass.Offset - past"), ("CornerRadius", "glass.CornerRadius")] {
            let a = c.CreateExpressionAnimationWithExpression(&HSTRING::from(expr))?;
            a.SetReferenceParameter(&HSTRING::from("glass"), &self.geometry)?;
            if expr.contains("past") {
                a.SetVector2Parameter(&HSTRING::from("past"), past)?;
            }
            g.StartAnimation(&HSTRING::from(what), &a)?;
        }
        self.rim_outline = Some(g);
        Ok(())
    }

    /// Puts the light on the glass, or takes it off. Failing, there is none.
    fn set_light(&mut self, look: Option<Look>) {
        if self.light.as_ref().map(Light::look) == look.as_ref() {
            return;
        }
        self.light = None;
        let Some(look) = look else { return };
        let made = self.rim_outline.as_ref().unwrap_or(&self.geometry).cast().and_then(|outline| {
            Light::new(&self.dev_compositor, &self.d2d_factory, look, &self.island, &self.tint, &outline, &self.shoulders)
        });
        match made {
            Ok(l) => self.light = l,
            Err(e) => crate::log::debug(&format!("glass light failed: {e}")),
        }
        if let Some(p) = self.place {
            self.put_light(p);
        }
    }

    fn put_light(&mut self, p: glass::Place) {
        if let Some(Err(e)) = self.light.as_mut().map(|l| l.put(p)) {
            crate::log::debug(&format!("glass light failed: {e}"));
            self.light = None;
        }
    }

    /// The pointer is at (`x`, `y`) in the window (physical px), or gone: the
    /// rim lights up near it.
    pub fn set_pointer(&mut self, at: Option<(i32, i32)>) {
        if let Some(l) = &mut self.light {
            let _ = l.point(at.map(|(x, y)| Vector2 { x: x as f32, y: y as f32 }));
        }
    }

    /// The dock's own colours, from the next `set_theme` on; they run down the
    /// glass if that is `vertical`. Returns whether they are others than before.
    pub fn set_wash(&mut self, wash: Option<Wash>, vertical: bool) -> bool {
        let new = wash.filter(|w| !w.is_plain()).map(|w| (w, vertical));
        std::mem::replace(&mut self.wash, new) != new
    }

    /// The theme's colour as brushes: over the body, and over the shoulder at
    /// each of its ends. `glass` makes a colour what the glass needs.
    fn paint(&self, tint: Rgba, glass: impl Fn(Rgba) -> Rgba) -> Result<(CompositionBrush, [CompositionBrush; 2])> {
        let c = &self.dev_compositor;
        let plain = |k: Rgba| -> Result<CompositionBrush> { c.CreateColorBrushWithColor(color(glass(k)))?.cast() };
        let Some((w, vertical)) = self.wash else {
            let b = plain(tint)?;
            return Ok((b.clone(), [b.clone(), b]));
        };
        let stops: Vec<(f32, Rgba)> = w.stops(tint).into_iter().map(|(at, k)| (at, glass(k))).collect();
        Ok((wash::brush(c, &stops, vertical)?, [plain(w.end(tint, false))?, plain(w.end(tint, true))?]))
    }

    pub fn set_theme(&mut self, t: &Theme) -> Result<()> {
        let look = Look::of(t);
        self.set_light(look);
        let behind = match look {
            Some(l) if super::transparency_enabled() => Some(self.behind(l)?),
            _ => {
                self.behind = None;
                None
            }
        };
        match (t.backdrop, behind) {
            // Transparency effects off: Windows would paint the blur as a flat
            // colour, so show the desktop through a denser tint instead.
            (Backdrop::Glass, None) => {
                let (tint, [first, last]) = self.paint(t.tint, |k| super::glass_tint(k, t.chosen))?;
                self.backdrop.SetBrush(None::<&CompositionBrush>)?;
                self.tint.SetBrush(&tint)?;
                self.shoulders.set_brushes([(&first, None), (&last, None)])?;
            }
            (Backdrop::Glass, Some(back)) => {
                let (tint, [first, last]) = self.paint(t.tint, |k| look.map_or(k, |l| glass::body(k, &l)))?;
                self.backdrop.SetBrush(&back)?;
                self.tint.SetBrush(&tint)?;
                self.shoulders.set_brushes([(&back, Some(&first)), (&back, Some(&last))])?;
            }
            (Backdrop::Solid, _) => {
                let (back, [first, last]) = self.paint(t.tint, |k| k)?;
                self.backdrop.SetBrush(&back)?;
                self.tint.SetBrush(None::<&CompositionBrush>)?;
                self.shoulders.set_brushes([(&first, None), (&last, None)])?;
            }
        }
        Ok(())
    }

    /// Shows or hides the whole island (fullscreen apps, tray "Pause").
    pub fn set_visible(&self, visible: bool) -> Result<()> {
        self.root.SetIsVisible(visible)
    }

    pub fn is_seen(&self) -> bool {
        self.seen
    }

    /// Fades the whole island out or in; its window stays, so the pointer can
    /// still call it. Without `animate`, at once.
    pub fn set_seen(&mut self, seen: bool, animate: bool) -> Result<()> {
        if seen == self.seen {
            return Ok(());
        }
        self.seen = seen;
        // Coming back is quick: a popup or the open island is on its way.
        let ms = if !animate { 1 } else if seen { SEEN_IN_MS } else { SEEN_OUT_MS };
        self.root.StartAnimation(&HSTRING::from("Opacity"), &fade(&self.dev_compositor, self.pace, if seen { 1.0 } else { 0.0 }, ms)?)
    }

    /// Sets the island's size, its offset inside the window and its corner
    /// radius (all physical pixels). An island that `hang`s from an edge has
    /// square corners on that edge (flush with the screen) and, with
    /// `shoulder` > 0, curved shoulders at both ends of the body there.
    /// With `animate`, the compositor springs to the new values and
    /// `WM_APP_ANIM_DONE` is posted when it settles.
    pub fn set_shape(&mut self, size: Vector2, offset: Vector2, radius: f32, hang: Option<Edge>, shoulder: f32, animate: bool) -> Result<()> {
        let r = Vector2 { x: radius, y: radius };
        let off3 = Vector3 { x: offset.x, y: offset.y, z: 0.0 };
        let (geo_off, geo_size) = body_clip(hang, size, radius, shoulder);
        let sh = if hang.is_some() { shoulder } else { 0.0 };
        self.shoulders.set_size(hang.unwrap_or(Edge::Top), sh)?;
        let snap = std::mem::take(&mut self.snap_content);
        if self.content_from_island {
            let shrinks = animate && !snap && size.x * size.y < self.shape_size.x * self.shape_size.y;
            if shrinks {
                self.content_after = Some(off3);
            } else {
                self.content_after = None;
                self.anchor.InsertVector3(&HSTRING::from("at"), off3)?;
            }
        }
        self.shape_size = size;
        let scale = unsafe { GetDpiForWindow(HWND(self.hwnd as *mut _)) }.max(96) as f32 / 96.0;
        let place = glass::Place { size, at: offset, hang, shoulder: sh, scale };
        self.place = Some(place);
        self.put_light(place);
        let c = &self.dev_compositor;
        if !animate {
            self.island.SetSize(size)?;
            self.island.SetOffset(off3)?;
            self.geometry.SetSize(geo_size)?;
            self.geometry.SetOffset(geo_off)?;
            self.geometry.SetCornerRadius(r)?;
            self.island.StartAnimation(&HSTRING::from("Size"), &at_once2(c, size)?)?;
            self.island.StartAnimation(&HSTRING::from("Offset"), &at_once3(c, off3)?)?;
            self.geometry.StartAnimation(&HSTRING::from("Size"), &at_once2(c, geo_size)?)?;
            self.geometry.StartAnimation(&HSTRING::from("Offset"), &at_once2(c, geo_off)?)?;
            return self.geometry.StartAnimation(&HSTRING::from("CornerRadius"), &at_once2(c, r)?);
        }

        let batch = c.CreateScopedBatch(CompositionBatchTypes::Animation)?;
        self.island.StartAnimation(&HSTRING::from("Size"), &spring2(c, self.pace, size)?)?;
        self.island.StartAnimation(&HSTRING::from("Offset"), &spring3(c, self.pace, off3)?)?;
        self.geometry.StartAnimation(&HSTRING::from("Size"), &spring2(c, self.pace, geo_size)?)?;
        self.geometry.StartAnimation(&HSTRING::from("Offset"), &spring2(c, self.pace, geo_off)?)?;
        self.geometry.StartAnimation(&HSTRING::from("CornerRadius"), &spring2(c, self.pace, r)?)?;
        batch.End()?;

        let hwnd = self.hwnd;
        batch.Completed(&TypedEventHandler::new(move |_, _| {
            unsafe {
                let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_APP_ANIM_DONE, WPARAM(0), LPARAM(0));
            }
            Ok(())
        }))?;
        Ok(())
    }

    /// Moves the hover highlight to `r` (physical px, window coordinates),
    /// gliding there with the island's spring if it is already showing;
    /// `None` fades it out.
    pub fn set_highlight(&mut self, r: Option<crate::layout::RectF>, radius: f32, col: Rgba) -> Result<()> {
        self.highlight(r, radius, col, true)
    }

    /// As `set_highlight`, but it jumps to its new place at once instead of
    /// gliding: a menu's row keeps up with a pointer run down its lines.
    pub fn set_highlight_now(&mut self, r: Option<crate::layout::RectF>, radius: f32, col: Rgba) -> Result<()> {
        self.highlight(r, radius, col, false)
    }

    /// The highlight under the pointer in the open island: it appears where
    /// the pointer is and never travels. Without `animate` (Windows' own
    /// animation switch is off) it also appears and goes at once.
    pub fn set_hover(&mut self, r: Option<crate::layout::RectF>, radius: f32, col: Rgba, animate: bool) -> Result<()> {
        self.highlight_fading(r, radius, col, false, if animate { HIGHLIGHT_FADE_MS } else { 1 })
    }

    /// Puts the scrollbar's thumb at `r` (physical px, from the content's
    /// corner), or hides it. With `wake` it shows at once and fades out again
    /// a moment later; without, it keeps what it is doing. The compositor
    /// does the fading, so the app has no timer for it.
    pub fn set_scrollbar(&self, r: Option<crate::layout::RectF>, radius: f32, col: Rgba, wake: bool, animate: bool) -> Result<()> {
        let c = &self.dev_compositor;
        let opacity = HSTRING::from("Opacity");
        let Some(r) = r else {
            return self.bar.StartAnimation(&opacity, &fade(c, self.pace, 0.0, if animate { HIGHLIGHT_FADE_MS } else { 1 })?);
        };
        let off = Vector3 { x: r.x, y: r.y, z: 0.0 };
        let size = Vector2 { x: r.w, y: r.h };
        self.bar.SetBrush(&c.CreateColorBrushWithColor(color(col))?)?;
        self.bar_geo.SetCornerRadius(Vector2 { x: radius, y: radius })?;
        self.bar.SetOffset(off)?;
        self.bar.SetSize(size)?;
        self.bar.StartAnimation(&HSTRING::from("Offset"), &at_once3(c, off)?)?;
        self.bar.StartAnimation(&HSTRING::from("Size"), &at_once2(c, size)?)?;
        if wake {
            // Fully there for a while, then gone.
            let ms = if animate { 1300 } else { 600 };
            let a = c.CreateScalarKeyFrameAnimation()?;
            a.InsertKeyFrame(0.0, 1.0)?;
            a.InsertKeyFrame(if animate { 0.7 } else { 0.999 }, 1.0)?;
            a.InsertKeyFrame(1.0, 0.0)?;
            a.SetDuration(TimeSpan { duration: ms * 10_000 })?;
            self.bar.StartAnimation(&opacity, &a)?;
        }
        Ok(())
    }

    fn highlight(&mut self, r: Option<crate::layout::RectF>, radius: f32, col: Rgba, glide: bool) -> Result<()> {
        self.highlight_fading(r, radius, col, glide, HIGHLIGHT_FADE_MS)
    }

    fn highlight_fading(&mut self, r: Option<crate::layout::RectF>, radius: f32, col: Rgba, glide: bool, fade_ms: i64) -> Result<()> {
        let c = &self.dev_compositor;
        let Some(r) = r else {
            if self.hl_on {
                self.hl_on = false;
                self.hl.StartAnimation(&HSTRING::from("Opacity"), &fade(c, self.pace, 0.0, fade_ms)?)?;
            }
            return Ok(());
        };
        self.hl.SetBrush(&c.CreateColorBrushWithColor(color(col))?)?;
        self.hl_geo.SetCornerRadius(Vector2 { x: radius, y: radius })?;
        let off = Vector3 { x: r.x, y: r.y, z: 0.0 };
        let size = Vector2 { x: r.w, y: r.h };
        if self.hl_on && glide {
            self.hl.StartAnimation(&HSTRING::from("Offset"), &spring3(c, self.pace, off)?)?;
            self.hl.StartAnimation(&HSTRING::from("Size"), &spring2(c, self.pace, size)?)?;
        } else {
            self.hl.SetOffset(off)?;
            self.hl.SetSize(size)?;
            self.hl.StartAnimation(&HSTRING::from("Offset"), &at_once3(c, off)?)?;
            self.hl.StartAnimation(&HSTRING::from("Size"), &at_once2(c, size)?)?;
            if !self.hl_on {
                self.hl.StartAnimation(&HSTRING::from("Opacity"), &fade(c, self.pace, 1.0, fade_ms)?)?;
            }
            self.hl_on = true;
        }
        Ok(())
    }

    /// A soft light under the content, or none (it fades out). See glow.rs.
    pub fn set_glow(&mut self, glow: Option<Glow>) -> Result<()> {
        let c = &self.dev_compositor;
        if self.glow.is_none() && glow.is_some() {
            let v = GlowVisual::new(c)?;
            // In the content's frame, as the highlight is.
            let pin = c.CreateExpressionAnimationWithExpression(&HSTRING::from("anchor.at - island.Offset"))?;
            pin.SetReferenceParameter(&HSTRING::from("island"), &self.island)?;
            pin.SetReferenceParameter(&HSTRING::from("anchor"), &self.anchor)?;
            v.layer.StartAnimation(&HSTRING::from("Offset"), &pin)?;
            self.island.Children()?.InsertBelow(&v.layer, &self.content)?;
            self.glow = Some(v);
        }
        self.glow.as_mut().map_or(Ok(()), |v| v.set(c, glow))
    }

    /// Springs the whole visual to `by` px from its place, fading to
    /// `opacity`. With `notify`, `WM_APP_ANIM_DONE` is posted when it
    /// settles.
    pub fn slide(&self, by: Vector2, opacity: f32, notify: bool) -> Result<()> {
        let c = &self.dev_compositor;
        let to = Vector3 { x: by.x, y: by.y, z: 0.0 };
        let batch = c.CreateScopedBatch(CompositionBatchTypes::Animation)?;
        self.root.StartAnimation(&HSTRING::from("Offset"), &spring3(c, self.pace, to)?)?;
        self.root.StartAnimation(&HSTRING::from("Opacity"), &fade(c, self.pace, opacity, SLIDE_FADE_MS)?)?;
        batch.End()?;
        if notify {
            let hwnd = self.hwnd;
            batch.Completed(&TypedEventHandler::new(move |_, _| {
                unsafe {
                    let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_APP_ANIM_DONE, WPARAM(0), LPARAM(0));
                }
                Ok(())
            }))?;
        }
        Ok(())
    }

    /// Springs the whole visual in from `origin` (px, from the window's
    /// corner), growing and fading in; with `open` false, shrinks it back
    /// toward `origin` and fades it out.
    pub fn pop(&self, origin: Vector2, open: bool) -> Result<()> {
        let c = &self.dev_compositor;
        self.root.SetCenterPoint(Vector3 { x: origin.x, y: origin.y, z: 0.0 })?;
        let small = Vector3 { x: POP_SCALE, y: POP_SCALE, z: 1.0 };
        if open {
            self.root.SetOpacity(0.0)?;
            self.root.SetScale(small)?;
            self.root.StartAnimation(&HSTRING::from("Scale"), &spring3(c, self.pace, Vector3 { x: 1.0, y: 1.0, z: 1.0 })?)?;
            self.root.StartAnimation(&HSTRING::from("Opacity"), &fade(c, self.pace, 1.0, POP_IN_MS)?)
        } else {
            self.root.StartAnimation(&HSTRING::from("Scale"), &spring3(c, self.pace, small)?)?;
            self.root.StartAnimation(&HSTRING::from("Opacity"), &fade(c, self.pace, 0.0, POP_OUT_MS)?)
        }
    }

    /// What `pop` did is over: whole again, and seen or not as `set_seen` has it.
    pub fn end_pop(&self) -> Result<()> {
        let c = &self.dev_compositor;
        let whole = Vector3 { x: 1.0, y: 1.0, z: 1.0 };
        self.root.SetScale(whole)?;
        self.root.StartAnimation(&HSTRING::from("Scale"), &at_once3(c, whole)?)?;
        self.root.StartAnimation(&HSTRING::from("Opacity"), &fade(c, self.pace, if self.seen { 1.0 } else { 0.0 }, SEEN_IN_MS)?)
    }

    /// Sets the content layer's opacity at once (stops any running fade).
    pub fn set_content_opacity(&self, v: f32) -> Result<()> {
        self.content.StopAnimation(&HSTRING::from("Opacity"))?;
        self.content.SetOpacity(v)
    }

    /// Fades the content layer to `to` over `duration_ms`, after `delay_ms`.
    pub fn fade_content(&self, to: f32, duration_ms: i64, delay_ms: i64) -> Result<()> {
        let a = self.dev_compositor.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(1.0, to)?;
        a.SetDuration(TimeSpan { duration: duration_ms * 10_000 })?;
        a.SetDelayTime(TimeSpan { duration: delay_ms * 10_000 })?;
        self.content.StartAnimation(&HSTRING::from("Opacity"), &a)
    }

    /// Shows animated equaliser bars at `(x, y)` (physical px, island-relative),
    /// `h` tall, in `color`; `None` hides and stops them, and the song's
    /// progress with them.
    pub fn set_bars(&mut self, place: Option<(f32, f32, f32, f32, Rgba)>) -> Result<()> {
        const DURATIONS_MS: [i64; 4] = [820, 640, 960, 720];
        let Some((x, y, h, scale, col)) = place else {
            if self.bars_on {
                for b in &self.bar_sprites {
                    b.StopAnimation(&HSTRING::from("Scale.Y"))?;
                }
                self.bars.SetIsVisible(false)?;
                self.bars_on = false;
            }
            return self.progress.as_mut().map_or(Ok(()), ProgressVisual::hide);
        };
        let c = &self.dev_compositor;
        while self.bar_sprites.len() < DURATIONS_MS.len() {
            let b = c.CreateSpriteVisual()?;
            self.bars.Children()?.InsertAtTop(&b)?;
            self.bar_sprites.push(b);
        }
        let (w, gap) = (3.0 * scale, 2.5 * scale);
        self.bars.SetOffset(Vector3 { x, y, z: 0.0 })?;
        for (i, b) in self.bar_sprites.iter().enumerate() {
            b.SetBrush(&c.CreateColorBrushWithColor(color(col))?)?;
            b.SetSize(Vector2 { x: w, y: h })?;
            b.SetOffset(Vector3 { x: i as f32 * (w + gap), y: 0.0, z: 0.0 })?;
            b.SetCenterPoint(Vector3 { x: w / 2.0, y: h / 2.0, z: 0.0 })?;
            if !self.bars_on {
                let a = c.CreateScalarKeyFrameAnimation()?;
                a.InsertKeyFrame(0.0, 0.3)?;
                a.InsertKeyFrame(0.5, 1.0)?;
                a.InsertKeyFrame(1.0, 0.3)?;
                a.SetDuration(TimeSpan { duration: DURATIONS_MS[i] * 10_000 })?;
                a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
                b.StartAnimation(&HSTRING::from("Scale.Y"), &a)?;
            }
        }
        self.bars.SetIsVisible(true)?;
        self.bars_on = true;
        Ok(())
    }

    /// Shows how far a song is under the content, going on by itself from
    /// `now` (tick ms), or hides it. See progress.rs.
    pub fn set_progress(&mut self, to: Option<(Bar, Played)>, now: u64) -> Result<()> {
        let c = &self.dev_compositor;
        let Some((bar, played)) = to else {
            return self.progress.as_mut().map_or(Ok(()), ProgressVisual::hide);
        };
        if self.progress.is_none() {
            let v = ProgressVisual::new(c)?;
            self.island.Children()?.InsertBelow(&v.layer, &self.content)?;
            self.progress = Some(v);
        }
        self.progress.as_mut().map_or(Ok(()), |v| v.show(c, bar, played, now))
    }

    /// Resizes the content drawing surface (physical pixels) and the visual showing it.
    pub fn resize_content(&mut self, dev: &RenderDevice, w: f32, h: f32) -> Result<()> {
        self.surface = dev.create_surface(w, h)?;
        let brush = self.dev_compositor.CreateSurfaceBrushWithSurface(&self.surface)?;
        brush.SetStretch(CompositionStretch::None)?;
        brush.SetHorizontalAlignmentRatio(0.0)?;
        brush.SetVerticalAlignmentRatio(0.0)?;
        self.content.SetBrush(&brush)?;
        self.content.SetSize(Vector2 { x: w, y: h })
    }

    pub fn content_surface(&self) -> &CompositionDrawingSurface {
        &self.surface
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{RectF, RectI};
    use std::time::{Duration, Instant};
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::w;

    const W: i32 = 420;
    const H: i32 = 60;

    /// Lets the compositor work for `ms`.
    fn wait(ms: u64) {
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            unsafe {
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// The box around everything red in the window.
    fn red(at: RectI) -> Option<(i32, i32, i32, i32)> {
        let shot = crate::tools::capture::grab(at).unwrap();
        let mut b: Option<(i32, i32, i32, i32)> = None;
        for (k, p) in shot.px.chunks_exact(4).enumerate() {
            if p[2] > 200 && p[1] < 60 && p[0] < 60 {
                let (x, y) = (k as i32 % W, k as i32 / W);
                b = Some(b.map_or((x, y, x + 1, y + 1), |b| (b.0.min(x), b.1.min(y), b.2.max(x + 1), b.3.max(y + 1))));
            }
        }
        b
    }

    /// A small black window with nothing in it, in the corner of the screen.
    struct Stage {
        dev: RenderDevice,
        hwnd: HWND,
        at: RectI,
        _queue: windows::System::DispatcherQueueController,
    }

    impl Stage {
        fn window(at: RectI) -> HWND {
            let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP;
            unsafe { CreateWindowExW(ex, w!("Static"), w!("PixelPerch test"), WS_POPUP, at.left, at.top, W, H, None, None, None, None).unwrap() }
        }

        /// A window of bright and dark colours right behind the stage's, which
        /// may look through itself from now on.
        fn colours_behind(&self) -> (HWND, IslandVisual) {
            use crate::ui::painter::{TextCache, draw_on};
            use windows::Win32::Graphics::Dwm::{DWMWA_USE_HOSTBACKDROPBRUSH, DwmSetWindowAttribute};
            let hwnd = Self::window(self.at);
            let mut v = IslandVisual::new(&self.dev, hwnd).unwrap();
            v.set_theme(&solid(Rgba(0x30, 0x34, 0x40, 0xFF))).unwrap();
            v.set_shape(Vector2 { x: W as f32, y: H as f32 }, Vector2 { x: 0.0, y: 0.0 }, 0.0, None, 0.0, false).unwrap();
            v.resize_content(&self.dev, W as f32, H as f32).unwrap();
            let theme = Theme::default();
            draw_on(v.content_surface(), &self.dev.dwrite, &TextCache::default(), &theme, 1.0, |p| {
                for (i, c) in [Rgba(255, 255, 255, 255), Rgba(230, 60, 60, 255), Rgba(40, 160, 240, 255), Rgba(250, 200, 40, 255)].into_iter().enumerate() {
                    p.round_rect(RectF { x: 20.0 + i as f32 * 100.0, y: 10.0, w: 60.0, h: 40.0 }, 6.0, c);
                }
            })
            .unwrap();
            let on = windows::core::BOOL(1);
            unsafe {
                DwmSetWindowAttribute(self.hwnd, DWMWA_USE_HOSTBACKDROPBRUSH, (&raw const on).cast(), size_of_val(&on) as u32).unwrap();
                SetWindowPos(hwnd, Some(self.hwnd), self.at.left, self.at.top, W, H, SWP_SHOWWINDOW | SWP_NOACTIVATE).unwrap();
            }
            (hwnd, v)
        }

        fn new() -> (Stage, IslandVisual) {
            let _queue = crate::ui_thread().unwrap();
            let dev = RenderDevice::new().unwrap();
            let at = RectI { left: 40, top: 200, right: 40 + W, bottom: 200 + H };
            let hwnd = Self::window(at);
            let mut v = IslandVisual::new(&dev, hwnd).unwrap();
            v.resize_content(&dev, W as f32, H as f32).unwrap();
            unsafe {
                SetWindowPos(hwnd, Some(HWND_TOPMOST), at.left, at.top, W, H, SWP_SHOWWINDOW | SWP_NOACTIVATE).unwrap();
            }
            (Stage { dev, hwnd, at, _queue }, v)
        }
    }

    impl Drop for Stage {
        fn drop(&mut self) {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }

    /// Where the memory goes that scrolling takes. Run:
    /// cargo test live_memory_of_scrolling -- --ignored --nocapture
    #[test]
    #[ignore = "measures memory, for a minute"]
    fn live_memory_of_scrolling() {
        use crate::render::device::tests::memory;
        use crate::ui::painter::{TextCache, TextStyle, draw_on};
        println!("at first: {}", memory());
        let (stage, mut v) = Stage::new();
        println!("device: {}", memory());
        v.resize_content(&stage.dev, 1400.0, 620.0).unwrap();
        let (cache, theme) = (TextCache::default(), Theme::default());
        let draw = |from: usize, n: usize, what: u32| {
            for f in from..from + n {
                draw_on(v.content_surface(), &stage.dev.dwrite, &cache, &theme, 2.0, |p| {
                    for k in 0..14 {
                        let y = k as f32 * 22.0 - (f % 97) as f32 * 0.37;
                        let r = RectF { x: 10.0, y, w: 600.0, h: 20.0 };
                        if what & 1 != 0 {
                            p.round_rect(r, 6.0, Rgba(60, 60, 60, 255));
                        }
                        if what & 2 != 0 {
                            p.text(&format!("A line of a list, number {}", k + f / 40), r, &TextStyle { size: 12.5, ..TextStyle::default() });
                        }
                    }
                })
                .unwrap();
                wait(4);
            }
        };
        for (what, name) in [(0, "nothing"), (1, "boxes"), (2, "text"), (3, "both")] {
            for part in 0..3 {
                draw(part * 400, 400, what);
                println!("{name}, {} frames: {}", (part + 1) * 400, memory());
            }
        }
        stage.dev.rest();
        println!("rested: {}", memory());
        wait(3000);
        println!("3 s later: {}", memory());
    }

    fn solid(c: Rgba) -> Theme {
        Theme { backdrop: Backdrop::Solid, tint: c, ..Theme::default() }
    }

    const RED: Rgba = Rgba(255, 0, 0, 255);

    #[test]
    #[ignore = "shows a window and reads its pixels"]
    fn live_highlight_is_where_it_was_put() {
        let (stage, mut v) = Stage::new();
        v.set_theme(&solid(Rgba(0, 0, 0, 255))).unwrap();
        v.set_shape(Vector2 { x: W as f32, y: H as f32 }, Vector2 { x: 0.0, y: 0.0 }, 0.0, None, 0.0, false).unwrap();
        let mut show = |r: Option<(f32, f32, f32)>, ms: u64| {
            v.set_highlight(r.map(|(x, y, side)| RectF { x, y, w: side, h: side }), 8.0, RED).unwrap();
            wait(ms);
        };
        let mut wrong = Vec::new();
        // On one button, on to the next, off it for a moment, on a third.
        for (rest, gap) in [(0, 0), (0, 30), (0, 125), (130, 0), (130, 30), (130, 125), (400, 0), (400, 125)] {
            show(Some((20.0, 4.0, 48.0)), 300);
            show(Some((100.0, 4.0, 48.0)), rest);
            show(None, gap);
            show(Some((170.0, 12.0, 34.0)), 450);
            let seen = red(stage.at);
            if seen != Some((170, 12, 204, 46)) {
                wrong.push((rest, gap, seen));
            }
            show(None, 150);
        }
        assert!(wrong.is_empty(), "(rested, gap, seen): {wrong:?}");
    }

    #[test]
    #[ignore = "shows a window and reads its pixels"]
    fn live_a_washs_ends_run_into_its_middle() {
        let (stage, mut v) = Stage::new();
        let blue = Rgba(0, 0, 200, 255);
        let wash = Wash { middle: Some(blue), ends: [Some(RED), None], reach: 0.3, strength: 1.0 };
        assert!(v.set_wash(Some(wash), false) && !v.set_wash(Some(wash), false));
        let size = Vector2 { x: W as f32, y: H as f32 };
        let at = |x: i32| {
            let k = ((H / 2 * W + x) * 4) as usize;
            let px = crate::tools::capture::grab(stage.at).unwrap().px;
            (px[k + 2], px[k])
        };
        // On its own, and between shoulders, which have an end's colour each.
        for (hang, shoulder) in [(None, 0.0), (Some(Edge::Bottom), 10.0)] {
            v.set_theme(&solid(Rgba(0, 0, 0, 255))).unwrap();
            v.set_shape(size, Vector2 { x: 0.0, y: 0.0 }, 0.0, hang, shoulder, false).unwrap();
            wait(400);
            let seen = [12, W * 15 / 100, W / 2, W - 13].map(at);
            println!("{seen:?}");
            assert!(seen[0].0 > 235 && seen[0].1 < 20, "red at the start: {seen:?}");
            assert!((90..165).contains(&seen[1].0) && (60..140).contains(&seen[1].1), "half way: {seen:?}");
            assert!(seen[2..].iter().all(|s| s.0 < 8 && s.1 > 190), "blue from there on: {seen:?}");
        }
        // Taken off, it is the theme's colour again.
        v.set_wash(None, false);
        v.set_theme(&solid(RED)).unwrap();
        wait(400);
        assert_eq!(at(W / 2), (255, 0));
    }

    #[test]
    #[ignore = "shows a window and reads its pixels"]
    fn live_glow_breathes_where_it_was_put_and_goes_out() {
        let (stage, mut v) = Stage::new();
        v.set_theme(&solid(Rgba(0, 0, 0, 255))).unwrap();
        v.set_shape(Vector2 { x: W as f32, y: H as f32 }, Vector2 { x: 0.0, y: 0.0 }, 0.0, None, 0.0, false).unwrap();
        let red_at = |x: i32, y: i32| crate::tools::capture::grab(stage.at).unwrap().px[((y * W + x) * 4 + 2) as usize];
        let glow = Glow { at: RectF { x: 100.0, y: 10.0, w: 200.0, h: 40.0 }, radius: 9.0, color: RED, plain: false, strength: 0.5, breathes: true };
        v.set_glow(Some(glow)).unwrap();
        wait(700);
        let seen: Vec<u8> = (0..20).map(|_| { wait(300); red_at(200, 30) }).collect();
        let (low, high) = (*seen.iter().min().unwrap(), *seen.iter().max().unwrap());
        assert!(low > 10 && high > low + 15, "{seen:?}");
        assert_eq!(red_at(80, 30), 0, "beside it");
        // Turned up, it is stronger at once.
        v.set_glow(Some(Glow { strength: 1.0, ..glow })).unwrap();
        let up = (0..20).map(|_| { wait(300); red_at(200, 30) }).max().unwrap();
        assert!(up > high + 30, "{up} after {high}");
        // The next track's colour takes its place.
        v.set_glow(Some(Glow { color: Rgba(0, 0, 255, 255), ..glow })).unwrap();
        wait(900);
        assert!(red_at(200, 30) < low, "the old one is gone");
        v.set_glow(None).unwrap();
        wait(900);
        assert_eq!(red_at(200, 30), 0);
    }

    /// The pointer going along the dock a hundred times at each speed. Takes
    /// six minutes.
    #[test]
    #[ignore = "shows a window and reads its pixels"]
    fn live_highlight_follows_the_pointer_at_every_speed() {
        let (stage, mut v) = Stage::new();
        v.set_theme(&solid(Rgba(0, 0, 0, 255))).unwrap();
        v.set_shape(Vector2 { x: W as f32, y: H as f32 }, Vector2 { x: 0.0, y: 0.0 }, 0.0, None, 0.0, false).unwrap();
        // Xorshift: the same moves every time.
        let mut seed = 0x2545_F491u32;
        let mut pick = |n: u32| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed % n
        };
        let mut wrong = Vec::new();
        // How long it stays on a button, or between two (ms).
        let speeds = [("fast", 0, 60, 12), ("medium", 60, 190, 6), ("slow", 250, 650, 3)];
        for (speed, least, more, steps) in speeds.iter().flat_map(|s| std::iter::repeat_n(*s, 100)) {
            let mut last = None;
            for _ in 0..2 + pick(steps) {
                last = (pick(4) > 0).then(|| {
                    let (k, side) = (pick(8) as i32, if pick(2) == 0 { 34 } else { 48 });
                    (10 + k * 50, (H - side) / 2, side)
                });
                v.set_highlight(last.map(|(x, y, s)| RectF { x: x as f32, y: y as f32, w: s as f32, h: s as f32 }), 8.0, RED).unwrap();
                wait(u64::from(least + pick(more)));
            }
            wait(500);
            let seen = red(stage.at);
            if seen != last.map(|(x, y, s)| (x, y, x + s, y + s)) {
                wrong.push((speed, last, seen));
            }
        }
        assert!(wrong.is_empty(), "(speed, wanted, seen): {wrong:?}");
    }

    /// Put somewhere, then sprung on from there at once (the island opening
    /// from its slim line): it never starts from anywhere else.
    #[test]
    #[ignore = "shows a window and reads its pixels"]
    fn live_a_spring_starts_where_the_shape_was_put() {
        let (stage, mut v) = Stage::new();
        v.set_theme(&solid(RED)).unwrap();
        let mut wrong = Vec::new();
        for settled in [true, false] {
            v.set_shape(Vector2 { x: 60.0, y: 20.0 }, Vector2 { x: 300.0, y: 30.0 }, 0.0, None, 0.0, false).unwrap();
            wait(if settled { 300 } else { 0 });
            v.set_shape(Vector2 { x: 80.0, y: 10.0 }, Vector2 { x: 200.0, y: 40.0 }, 0.0, None, 0.0, false).unwrap();
            v.set_shape(Vector2 { x: 200.0, y: 50.0 }, Vector2 { x: 100.0, y: 5.0 }, 0.0, None, 0.0, true).unwrap();
            let start = Instant::now();
            while start.elapsed() < Duration::from_millis(400) {
                // It goes from 200 to 100, overshooting a little. Until the next
                // frame (60 Hz) the screen may still show what was there.
                let before = settled && start.elapsed() < Duration::from_millis(17);
                if let Some(seen) = red(stage.at).filter(|s| (s.0 < 85 || s.0 > 201) && !(before && s.0 == 300)) {
                    wrong.push((settled, start.elapsed().as_millis(), seen));
                }
                wait(4);
            }
            wait(600);
        }
        assert!(wrong.is_empty(), "(settled, ms, seen): {wrong:?}");
    }

    /// Each rim, hanging and floating, over a chequered window of ours; the
    /// pictures go to `NP_SHOTS`. Run:
    /// cargo test live_glass_has_its_rim -- --ignored --nocapture
    #[test]
    #[ignore = "shows a window and reads its pixels"]
    fn live_glass_has_its_rim() {
        use crate::config::glass::{GlassCfg, Rim};
        let (stage, mut v) = Stage::new();
        let behind = stage.colours_behind();
        let off = GlassCfg::default();
        let lit = |rim| GlassCfg { rim, pointer: false, ..off };
        // Its size, place, radius, edge and shoulders.
        let shapes = [
            ("floating", (380.0, 44.0), (20.0, 8.0), 14.0, None, 0.0),
            ("top", (380.0, 44.0), (20.0, 0.0), 14.0, Some(Edge::Top), 10.0),
            ("bottom", (380.0, 44.0), (20.0, 16.0), 14.0, Some(Edge::Bottom), 10.0),
        ];
        let looks = [
            ("none", off),
            ("sheen", lit(Rim::Sheen)),
            ("gradient", lit(Rim::Gradient)),
            ("halo", lit(Rim::Halo)),
            ("pointer", GlassCfg { pointer: true, ..lit(Rim::Sheen) }),
            ("green pointer", GlassCfg { edge_light: 0.0, pointer: true, pointer_color: Some(Rgba(0x3D, 0xDC, 0x97, 0xFF)), ..lit(Rim::Sheen) }),
            ("red sheen", GlassCfg { rim_color: Some(RED), ..lit(Rim::Sheen) }),
            ("red gradient", GlassCfg { rim_color: Some(RED), ..lit(Rim::Gradient) }),
            ("red halo", GlassCfg { rim_color: Some(RED), ..lit(Rim::Halo) }),
            ("blue halo", GlassCfg { rim_color: Some(Rgba(0x34, 0x1D, 0xCA, 0xFF)), pointer: true, ..lit(Rim::Halo) }),
        ];
        let mut wrong = Vec::new();
        let mut gaps = Vec::new();
        for (shape, size, at, radius, hang, shoulder) in shapes {
            let mut plain = Vec::new();
            for (name, glass) in looks {
                v.set_theme(&Theme { tint: Rgba(0x1C, 0x1C, 0x1E, 0x80), glass, ..Theme::default() }).unwrap();
                // Sprung there, as the real ones are.
                v.set_shape(Vector2 { x: 120.0, y: 30.0 }, Vector2 { x: 100.0, y: at.1 }, radius, hang, shoulder, false).unwrap();
                v.set_shape(Vector2 { x: size.0, y: size.1 }, Vector2 { x: at.0, y: at.1 }, radius, hang, shoulder, true).unwrap();
                v.set_pointer(glass.pointer.then_some((200, 30)));
                wait(700);
                let px = crate::tools::capture::grab(stage.at).unwrap().px;
                if let Some(dir) = std::env::var_os("NP_SHOTS") {
                    std::fs::write(std::path::Path::new(&dir).join(format!("glass-{shape}-{}-{W}x{H}.raw", name.replace(' ', "_"))), &px).unwrap();
                }
                // How much it differs from the plain glass, on average.
                if name == "none" {
                    plain = px;
                    continue;
                }
                let differs = px.iter().zip(&plain).map(|(a, b)| f64::from(a.abs_diff(*b))).sum::<f64>() / px.len() as f64;
                println!("{shape} {name}: {differs:.2}");
                if differs < 0.05 {
                    wrong.push((shape, name));
                }
                // Without a gap where a shoulder's line runs into the body's: the
                // line is as bright in every row there as a little further on.
                if hang.is_some() && matches!(name, "red sheen" | "red gradient") {
                    let (s, top) = (shoulder as i32, at.1 as i32);
                    for left in [at.0 as i32, (at.0 + size.0 - shoulder) as i32] {
                        // `from_edge`: rows away from the edge it hangs from.
                        let line = |from_edge: i32| {
                            let y = if hang == Some(Edge::Top) { top + from_edge } else { top + size.1 as i32 - 1 - from_edge };
                            let red = |x: i32| ((y * W + x) * 4 + 2) as usize;
                            (left - 3..left + s + 3).map(|x| i32::from(px[red(x)]) - i32::from(plain[red(x)])).max().unwrap()
                        };
                        let rows: Vec<i32> = (s / 2..s + 4).map(line).collect();
                        println!("  along the shoulder at {left}: {rows:?}");
                        if rows.iter().any(|&r| r * 2 < line(s + 3)) {
                            gaps.push((shape, name, left));
                        }
                    }
                }
            }
        }
        unsafe {
            let _ = DestroyWindow(behind.0);
        }
        assert!(wrong.is_empty(), "these change nothing: {wrong:?}");
        assert!(gaps.is_empty(), "the rim has a gap: {gaps:?}");
    }

    /// A dock from one end of the screen to the other: the lines along it go on
    /// to its very ends, and none goes across them.
    #[test]
    #[ignore = "shows a window and reads its pixels"]
    fn live_glass_that_runs_on_has_no_rim_at_its_ends() {
        use crate::config::glass::{GlassCfg, Rim};
        for (runs_on, vertical, rim) in [(false, false, Rim::Sheen), (true, false, Rim::Sheen), (true, false, Rim::Gradient), (true, false, Rim::Halo), (true, true, Rim::Halo)] {
            let (stage, mut v) = Stage::new();
            if runs_on {
                v.run_on(vertical).unwrap();
            }
            // Nothing shows through, so only the rim makes a difference.
            let glass = GlassCfg { rim, rim_color: Some(RED), pointer: false, ..GlassCfg::default() };
            v.set_theme(&Theme { tint: Rgba(0, 0, 0, 0xFF), glass, ..Theme::default() }).unwrap();
            // Sprung there, so the rim has to keep up.
            v.set_shape(Vector2 { x: 200.0, y: 30.0 }, Vector2 { x: 0.0, y: 0.0 }, 0.0, Some(Edge::Bottom), 0.0, false).unwrap();
            v.set_shape(Vector2 { x: W as f32, y: H as f32 }, Vector2 { x: 0.0, y: 0.0 }, 0.0, Some(Edge::Bottom), 0.0, true).unwrap();
            wait(900);
            let px = crate::tools::capture::grab(stage.at).unwrap().px;
            let red = |x: i32, y: i32| i32::from(px[((y * W + x) * 4 + 2) as usize]);
            // Along the glass and across it, `k` pixels in from the first end.
            let along = |k: i32| if vertical { red(0, k) } else { red(k, 0) };
            let across = |k: i32| if vertical { red(W / 2, k) } else { red(k, H / 2) };
            let last = if vertical { H } else { W } - 1;
            println!("{runs_on} {vertical} {rim:?}: along {} {}, across {} {} {}", along(0), along(20), across(0), across(20), across(last));
            assert!(along(0) > 40, "the line goes on to the end");
            // More than the soft light from above, which is there as well.
            let lit = [across(0), across(last)].iter().any(|r| (r - across(20)).abs() > 24);
            assert_eq!(lit, !runs_on, "a line across the end");
        }
    }

    /// Blur, vibrancy and readability, each at its ends, over colours of our
    /// own and under a theme's colour at 75%, as it is used. A PC without a
    /// real graphics card shows nothing behind a window, only black, so there
    /// `NP_OWN_BACK=1` puts the colours into the glass itself. With `NP_SHOTS`
    /// it saves what it saw.
    #[test]
    #[ignore = "shows a window and reads its pixels"]
    fn live_glass_settings_can_be_seen() {
        use crate::config::glass::{BLUR_MAX, GlassCfg};
        let (stage, mut v) = Stage::new();
        let behind = stage.colours_behind();
        let own = std::env::var_os("NP_OWN_BACK").is_some();
        v.set_shape(Vector2 { x: W as f32, y: H as f32 }, Vector2 { x: 0.0, y: 0.0 }, 0.0, None, 0.0, false).unwrap();
        let off = GlassCfg::default();
        let mut seen = |name: &str, glass: GlassCfg| {
            let theme = Theme { tint: Rgba(0x1C, 0x1C, 0x1E, 0xBF), glass, ..Theme::default() };
            v.set_theme(&theme).unwrap();
            if own {
                let look = Look::of(&theme).unwrap();
                let source = stage.dev.compositor.CreateSurfaceBrushWithSurface(behind.1.content_surface()).unwrap().cast().unwrap();
                v.backdrop.SetBrush(&glass::through(&stage.dev.compositor, &look, source).unwrap()).unwrap();
            }
            wait(400);
            let px = crate::tools::capture::grab(stage.at).unwrap().px;
            if let Some(dir) = std::env::var_os("NP_SHOTS") {
                std::fs::write(std::path::Path::new(&dir).join(format!("glass-set-{name}-{W}x{H}.raw")), &px).unwrap();
            }
            let n = (px.len() / 4) as f64;
            let light = px.chunks_exact(4).map(|p| f64::from(p[0]) + f64::from(p[1]) + f64::from(p[2])).sum::<f64>() / 3.0 / n;
            let colour = px.chunks_exact(4).map(|p| f64::from(p[..3].iter().max().unwrap() - p[..3].iter().min().unwrap())).sum::<f64>() / n;
            println!("{name}: light {light:.1}, colour {colour:.1}");
            (light, colour)
        };
        let plain = seen("plain", off);
        let milky = seen("blur", GlassCfg { blur: BLUR_MAX, ..off });
        let grey = seen("grey", GlassCfg { vibrancy: 0.0, ..off });
        let vivid = seen("vivid", GlassCfg { vibrancy: 200.0, ..off });
        let calm = seen("calm", GlassCfg { readability: 100.0, ..off });
        let mixed = seen("mixed", GlassCfg { blur: 18.0, vibrancy: 150.0, readability: 35.0, ..off });
        unsafe {
            let _ = DestroyWindow(behind.0);
        }
        assert!(milky.0 > plain.0 + 20.0, "blur makes it milky");
        assert!(grey.1 < 4.0 && vivid.1 > plain.1 * 2.0, "vibrancy goes from grey to strong colours");
        assert!((vivid.0 - plain.0).abs() < 15.0, "and leaves it as bright");
        assert!(calm.0 < plain.0 - 8.0, "readability dims it");
        assert!(mixed.1 > plain.1 * 1.4 && mixed.0 > plain.0, "together they are milky and still colourful");
    }

    /// The song's progress: where it should be, going on by itself, and never
    /// under the island. `NP_SHOTS` gets the pictures.
    /// cargo test live_progress -- --ignored --nocapture --test-threads=1
    #[test]
    #[ignore = "shows a window and reads its pixels"]
    fn live_progress_fills_the_island() {
        use crate::ui::painter::{TextCache, TextStyle, draw_on};
        let (stage, mut v) = Stage::new();
        v.set_theme(&solid(Rgba(0x1C, 0x1C, 0x1E, 0xFF))).unwrap();
        v.set_shape(Vector2 { x: 350.0, y: 34.0 }, Vector2 { x: 30.0, y: 0.0 }, 17.0, Some(Edge::Top), 12.0, false).unwrap();
        v.anchor.InsertVector3(&HSTRING::from("at"), Vector3 { x: 30.0, y: 0.0, z: 0.0 }).unwrap();
        draw_on(v.content_surface(), &stage.dev.dwrite, &TextCache::default(), &Theme::default(), 1.0, |p| {
            p.round_rect(RectF { x: 19.0, y: 6.0, w: 22.0, h: 22.0 }, 7.0, Rgba(0x60, 0x70, 0x90, 0xFF));
            let title = TextStyle { size: 12.0, weight: 600, color: Rgba(0xFF, 0xFF, 0xFF, 0xFF), ..TextStyle::default() };
            p.text("Evening over the hills", RectF { x: 50.0, y: 2.0, w: 240.0, h: 15.0 }, &title);
            let artist = TextStyle { size: 11.0, color: Rgba(0xFF, 0xFF, 0xFF, 0xA0), ..TextStyle::default() };
            p.text("The Paper Lanterns", RectF { x: 50.0, y: 17.0, w: 240.0, h: 14.0 }, &artist);
        })
        .unwrap();
        let body = RectF { x: 12.0, y: 0.0, w: 326.0, h: 34.0 };
        let now = || unsafe { windows::Win32::System::SystemInformation::GetTickCount64() };
        let mut show = |name: &str, color: Rgba, strength: f32, share: f32, left_ms: u64, ms: u64| {
            v.set_bars(Some((303.5, 10.0, 14.0, 1.0, color))).unwrap();
            v.set_progress(Some((Bar { body, scale: 1.0, color, strength }, Played { share, left_ms })), now()).unwrap();
            wait(ms);
            let px = crate::tools::capture::grab(stage.at).unwrap().px;
            if let Some(dir) = std::env::var_os("NP_SHOTS") {
                std::fs::write(std::path::Path::new(&dir).join(format!("progress-{name}-{W}x{H}.raw")), &px).unwrap();
            }
            let at = |x: i32, y: i32| px[((y * W + x) * 4 + 2) as usize];
            // The line: how far to the right it can be seen, up to the round
            // corner, past which is whatever lies behind the window.
            let end = (42..354).rev().find(|x| at(*x, 32) > 0x30).unwrap_or(42);
            println!("{name}: ends at {end}");
            (end - 42, (64..346).all(|x| at(x, 33) < 0x90))
        };
        let long = 100_000_000;
        for share in [0.1f32, 0.5, 0.9] {
            let (end, clear) = show(&format!("{}", (share * 100.0) as i32), RED, 100.0, share, long, 700);
            assert!((end as f32 - 326.0 * share).abs() <= 6.0, "{share}: {end}");
            assert!(clear, "nothing in the row for the rim");
        }
        let (end, _) = show("moving", RED, 100.0, 0.2, 2_000, 1_000);
        assert!((end - 196).abs() < 30, "half of what was left has gone by: {end}");
        let (end, _) = show("end", RED, 100.0, 0.2, 1_000, 1_500);
        assert!(end > 310, "it stops at the end: {end}");
        for (name, c) in [("wine", Rgba(0x9B, 0x2C, 0x4E, 0xFF)), ("green", Rgba(0x62, 0xD9, 0xA8, 0xFF)), ("blue", Rgba(0x34, 0x1D, 0xCA, 0xFF))] {
            show(name, c, 100.0, 0.6, long, 700);
        }
        for strength in [65.0, 30.0] {
            show(&format!("wine_at_{strength}"), Rgba(0x9B, 0x2C, 0x4E, 0xFF), strength, 0.6, long, 700);
            show(&format!("green_at_{strength}"), Rgba(0x62, 0xD9, 0xA8, 0xFF), strength, 0.6, long, 700);
        }
        v.set_bars(None).unwrap();
        wait(200);
        let px = crate::tools::capture::grab(stage.at).unwrap().px;
        assert_eq!(px[((32 * W + 100) * 4 + 2) as usize], 0x1C, "gone with the bars");
    }

    #[test]
    #[ignore = "shows a window and reads its pixels"]
    fn live_shape_is_where_it_was_put() {
        let (stage, mut v) = Stage::new();
        v.set_theme(&solid(RED)).unwrap();
        let mut shape = |x: f32, y: f32, w: f32, h: f32, animate: bool, ms: u64| {
            v.set_shape(Vector2 { x: w, y: h }, Vector2 { x, y }, 0.0, None, 0.0, animate).unwrap();
            wait(ms);
        };
        let mut wrong = Vec::new();
        for gap in [0, 30, 125, 300, 600] {
            shape(20.0, 4.0, 100.0, 40.0, false, 100);
            shape(120.0, 4.0, 140.0, 40.0, true, gap);
            shape(200.0, 14.0, 90.0, 36.0, false, 450);
            let seen = red(stage.at);
            if seen != Some((200, 14, 290, 50)) {
                wrong.push((gap, seen));
            }
            // To the very place a spring is heading for.
            shape(60.0, 8.0, 120.0, 30.0, true, gap);
            shape(60.0, 8.0, 120.0, 30.0, false, 450);
            let seen = red(stage.at);
            if seen != Some((60, 8, 180, 38)) {
                wrong.push((gap, seen));
            }
        }
        assert!(wrong.is_empty(), "(gap, seen): {wrong:?}");
    }

    /// The running app's island, opened by putting the pointer on it for a
    /// moment (it goes back after): it grows where it is, never first moving
    /// aside. Prints edges only.
    #[test]
    #[ignore = "moves the pointer onto the running app's island"]
    fn live_the_running_island_opens_where_it_is() {
        use windows::Win32::Foundation::{POINT, RECT};
        let hwnd = unsafe { FindWindowW(crate::window::overlay::CLASS_NAME, None) }.expect("PixelPerch is running");
        let mut r = RECT::default();
        unsafe { GetWindowRect(hwnd, &mut r).unwrap() };
        let at = RectI { left: r.left - 40, top: r.top, right: r.right + 40, bottom: r.top + 70 };
        // The island against the wallpaper: brighter than black.
        let edges = || {
            let shot = crate::tools::capture::grab(at).unwrap();
            let w = at.width() as usize;
            let mut cols = (0..w).filter(|x| (0..70usize).any(|y| {
                let p = &shot.px[(y * w + x) * 4..][..4];
                p[0].max(p[1]).max(p[2]) > 14
            }));
            let left = cols.next();
            (left, cols.last().or(left))
        };
        let mut was = POINT::default();
        unsafe { GetCursorPos(&mut was).unwrap() };
        let before = edges();
        let centre = ((r.left + r.right) / 2, r.top + 12);
        unsafe { SetCursorPos(centre.0, centre.1).unwrap() };
        let start = Instant::now();
        let mut seen = Vec::new();
        while start.elapsed() < Duration::from_millis(500) {
            seen.push((start.elapsed().as_millis(), edges()));
        }
        unsafe { SetCursorPos(was.x, was.y).unwrap() };
        println!("closed: {before:?}");
        let (Some(l0), Some(r0)) = before else { panic!("no island seen") };
        let mut jumped = Vec::new();
        for (ms, e) in &seen {
            if let (Some(l), Some(rt)) = e {
                if *rt + 6 < r0 || *l > l0 + 6 {
                    jumped.push((*ms, *l, *rt));
                }
            }
        }
        println!("frames: {}, last: {:?}, aside: {jumped:?}", seen.len(), seen.last());
        assert!(jumped.is_empty(), "moved aside: (ms, left, right) {jumped:?}");
    }
}
