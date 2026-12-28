//! Pure layout of one dock: Start and the app icons, a divider, then the
//! status items in the chosen order and the Show desktop strip.
//!
//! A dock lays out along its length: left to right on a bottom or top
//! dock, top to bottom on a left or right one. Below, "along" sizes are
//! measured that way; every cell spans the dock's full thickness, and
//! positions are relative to the dock's own corner.

use crate::config::{DEFAULT_STATUS_ORDER, STATUS_ITEMS, StatusItem, TabsAt};
use crate::layout::RectF;

/// Space before the first cell and after the last.
pub const DOCK_PAD: f32 = 6.0;
pub const BUTTON_W: f32 = 36.0;
/// The slot holding the thin line between the apps and the rest.
pub const DIVIDER: f32 = 13.0;
pub const CHEVRON_W: f32 = 26.0;
pub const TRAY_W: f32 = 30.0;
/// Battery icon and percentage, side by side (stacked on a vertical dock).
pub const BATTERY_LEN: f32 = 62.0;
pub const BATTERY_LEN_V: f32 = 40.0;
/// Time over date (the short two-line clock on a vertical dock).
pub const CLOCK_LEN: f32 = 74.0;
pub const CLOCK_LEN_V: f32 = 40.0;
/// One wireless device: its picture beside its battery's percentage (over it
/// down a side).
pub const DEVICE_LEN: f32 = 56.0;
pub const DEVICE_LEN_V: f32 = 40.0;
/// Codex's logo, or another's, and a bar for each limit (over a percentage down a side).
pub const CODEX_LEN: f32 = 132.0;
pub const CODEX_LEN_V: f32 = 44.0;
/// DeepSeek's logo beside what is left there (over it down a side).
pub const BALANCE_LEN: f32 = 84.0;
pub const BALANCE_LEN_V: f32 = 44.0;
/// The weather: its picture beside the degrees over today's high and low
/// (just the degrees, under it, down a side).
pub const WEATHER_LEN: f32 = 96.0;
pub const WEATHER_LEN_V: f32 = 44.0;
/// The media keys: the player's icon and three wide keys, inside a box of
/// their own (four equal ones down a side).
pub const MEDIA_PAD: f32 = 5.0;
pub const MEDIA_APP: f32 = 38.0;
const MEDIA_KEY: f32 = 46.0;
pub const MEDIA_LEN: f32 = MEDIA_APP + 3.0 * MEDIA_KEY + 2.0 * MEDIA_PAD;
pub const MEDIA_LEN_V: f32 = 4.0 * 34.0 + 2.0 * MEDIA_PAD;
/// Between the apps and the media keys, which no line divides.
const MEDIA_GAP: f32 = 8.0;
/// The "+" the island's tabs on the dock are dragged by, and the room on both
/// sides of them.
pub const TABS_GRIP: f32 = 24.0;
pub const TABS_GAP: f32 = 8.0;
/// The keyboard language: three letters over two (one line down a side).
pub const LANG_LEN: f32 = 48.0;
pub const LANG_LEN_V: f32 = 36.0;
/// The network's speed beside its icon (under it down a side), when it
/// always shows.
pub const SPEED_LEN: f32 = 46.0;
pub const SPEED_LEN_V: f32 = 34.0;
/// The speed on its own, with the network icon turned off.
pub const SPEED_ALONE_LEN: f32 = 52.0;
/// The strip that shows the desktop, at the very end.
pub const DESKTOP_W: f32 = 22.0;

/// Where everything on one dock goes (DIPs, from the dock's corner).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct DockParts {
    /// The dock's length.
    pub len: f32,
    pub start: RectF,
    /// The ">" button that search and the apps not open are folded behind (`fold`).
    pub fold: Option<RectF>,
    /// How much longer the dock is now than with them folded away.
    pub unfolded: f32,
    /// None when it's switched off.
    pub search: Option<RectF>,
    pub tasks: Vec<RectF>,
    /// Shown when not every app fits; lists the rest.
    pub more: Option<RectF>,
    /// The island's tabs on the dock and the "+" before them (`islandtabs`).
    pub tabs: Vec<RectF>,
    pub tabs_grip: Option<RectF>,
    pub tabs_at: TabsAt,
    pub divider: RectF,
    /// The "^" button for tray icons kept off the dock.
    pub chevron: Option<RectF>,
    pub tray: Vec<RectF>,
    /// None on a PC without a microphone, or when it's switched off.
    pub mic: Option<RectF>,
    /// The keyboard language, unless it is switched off.
    pub lang: Option<RectF>,
    /// The network: its speed on a click.
    pub net: Option<RectF>,
    /// The speaker: its level, the volume on a click (#37).
    pub sound: Option<RectF>,
    /// Quick settings, on a PC without a battery.
    pub quick: Option<RectF>,
    /// None on a PC without a battery.
    pub battery: Option<RectF>,
    /// Only when it's switched on and its place is known.
    pub weather: Option<RectF>,
    /// The desktop icons' button.
    pub desk_icons: Option<RectF>,
    /// The media keys, when they're switched on.
    pub media: Option<RectF>,
    /// Only when it's switched on and a wireless device answers.
    pub devices: Option<RectF>,
    /// Only when it's switched on and Codex has noted its limits.
    pub codex: Option<RectF>,
    /// Only when it's switched on and Claude Code told Claude's limits.
    pub claude: Option<RectF>,
    /// Only when they are switched on and their limits, or balance, known.
    pub gemini: Option<RectF>,
    pub opencode: Option<RectF>,
    pub deepseek: Option<RectF>,
    /// Only when it's switched on (the notch shows the time too).
    pub clock: Option<RectF>,
    /// Room kept for HORUS' mini bar, which draws itself over it.
    pub horus: Option<RectF>,
    /// Room kept for theHUB's mini bar, which draws itself over it.
    pub hub: Option<RectF>,
    /// The "Show desktop" strip, when it's switched on.
    pub desktop: Option<RectF>,
}

impl DockParts {
    /// The system buttons on the dock, in their order along it. The tray
    /// icons are no button of their own: they are dragged among themselves.
    /// The media keys stay where they are.
    pub fn sys_cells(&self, order: &[StatusItem]) -> Vec<(StatusItem, RectF)> {
        order.iter().filter(|s| **s != StatusItem::Media).filter_map(|s| self.sys_cell(*s).map(|r| (*s, r))).collect()
    }

    /// What shares a box when the items beside the clock have one each: a
    /// widget is alone in its own, plain icons in a row are together. The tray
    /// icons, which bring looks of their own, have none.
    pub fn bubbles(&self, vertical: bool) -> Vec<RectF> {
        let along = |r: &RectF| if vertical { (r.y, r.h) } else { (r.x, r.w) };
        let mut cells = self.sys_cells(&DEFAULT_STATUS_ORDER);
        cells.extend(self.media.map(|r| (StatusItem::Media, r)));
        cells.sort_by(|a, b| along(&a.1).0.total_cmp(&along(&b.1).0));
        let icon = |s: StatusItem| matches!(s, StatusItem::Mic | StatusItem::Network | StatusItem::Sound | StatusItem::Quick | StatusItem::Icons);
        let mut out: Vec<(bool, RectF)> = Vec::new();
        for (s, r) in cells {
            match out.last_mut() {
                // Side by side: with a tray icon between them they are apart.
                Some((true, last)) if icon(s) && (along(last).0 + along(last).1 - along(&r).0).abs() < 0.5 => {
                    if vertical { last.h += r.h } else { last.w += r.w }
                }
                _ => out.push((icon(s), r)),
            }
        }
        out.into_iter().map(|(_, r)| r).collect()
    }

    /// The island's tabs and their "+" together.
    pub fn tabs_box(&self, vertical: bool) -> Option<RectF> {
        let (first, last) = (self.tabs_grip?, self.tabs.last().copied().or(self.tabs_grip)?);
        Some(if vertical { RectF { h: last.y + last.h - first.y, ..first } } else { RectF { w: last.x + last.w - first.x, ..first } })
    }

    fn sys_cell(&self, s: StatusItem) -> Option<RectF> {
        match s {
            StatusItem::Tray => None,
            StatusItem::Media => self.media,
            StatusItem::Mic => self.mic,
            StatusItem::Language => self.lang,
            StatusItem::Network => self.net,
            StatusItem::Sound => self.sound,
            StatusItem::Quick => self.quick,
            StatusItem::Battery => self.battery,
            StatusItem::Weather => self.weather,
            StatusItem::Icons => self.desk_icons,
            StatusItem::Devices => self.devices,
            StatusItem::Codex => self.codex,
            StatusItem::Claude => self.claude,
            StatusItem::Gemini => self.gemini,
            StatusItem::OpenCode => self.opencode,
            StatusItem::DeepSeek => self.deepseek,
            StatusItem::Clock => self.clock,
        }
    }
}

/// What a dock holds besides Start.
#[derive(Clone, Copy, Debug)]
pub struct Contents<'a> {
    /// Start's button switched off: it takes no room (#40).
    pub no_start: bool,
    /// Search and the apps not in `running` behind a button: how far they show
    /// (0 to 1). What fits is worked out as if they did, so opening them moves
    /// nothing off.
    pub fold: Option<f32>,
    /// The apps among `tasks` that are open, by index: these never fold away.
    pub running: &'a [usize],
    pub search: bool,
    pub tasks: usize,
    /// The spacers among `tasks`: their index and length (DIP), in order.
    pub spacers: &'a [(usize, f32)],
    /// The island's tabs moved to this dock, and where they are.
    pub tabs: usize,
    pub tabs_at: TabsAt,
    pub tray: usize,
    pub chevron: bool,
    pub mic: bool,
    pub lang: bool,
    /// The network's icon.
    pub net: bool,
    /// The network's speed always shows: beside its icon, or alone.
    pub net_speed: bool,
    pub sound: bool,
    pub quick: bool,
    pub battery: bool,
    pub weather: bool,
    pub desk_icons: bool,
    pub media: bool,
    /// How many wireless devices show their battery.
    pub devices: usize,
    pub codex: bool,
    pub claude: bool,
    pub gemini: bool,
    pub opencode: bool,
    pub deepseek: bool,
    pub clock: bool,
    /// How much larger its text is than usual: it takes that much more room.
    pub clock_scale: f32,
    /// Room for HORUS' mini bar (DIP along the dock); 0 for none.
    pub horus: f32,
    /// Room for theHUB's mini bar (DIP along the dock); 0 for none.
    pub hub: f32,
    pub desktop: bool,
    pub status_order: [StatusItem; STATUS_ITEMS],
}

impl Contents<'_> {
    const EMPTY: Self = Self {
        no_start: false, fold: None, running: &[], search: false, tasks: 0, spacers: &[], tabs: 0, tabs_at: TabsAt::Start, tray: 0, chevron: false,
        mic: false, lang: false, net: false, net_speed: false, sound: false,
        quick: false, battery: false, weather: false, desk_icons: false, media: false, devices: 0, codex: false, claude: false, gemini: false, opencode: false, deepseek: false, clock: false, clock_scale: 1.0, horus: 0.0, hub: 0.0, desktop: false,
        status_order: DEFAULT_STATUS_ORDER,
    };
}

/// So many apps keep their buttons before the widgets do.
const APPS_FIRST: usize = 4;

impl Contents<'_> {
    /// Without the next widget to go when the dock is too short; `None` once
    /// all are gone.
    fn with_a_widget_less(self) -> Option<Self> {
        match self {
            Self { weather: true, .. } => Some(Self { weather: false, ..self }),
            Self { devices: 1.., .. } => Some(Self { devices: 0, ..self }),
            Self { deepseek: true, .. } => Some(Self { deepseek: false, ..self }),
            Self { opencode: true, .. } => Some(Self { opencode: false, ..self }),
            Self { gemini: true, .. } => Some(Self { gemini: false, ..self }),
            Self { codex: true, .. } => Some(Self { codex: false, ..self }),
            Self { claude: true, .. } => Some(Self { claude: false, ..self }),
            Self { desk_icons: true, .. } => Some(Self { desk_icons: false, ..self }),
            Self { media: true, .. } => Some(Self { media: false, ..self }),
            // The user locked it there.
            Self { horus, .. } if horus > 0.0 => Some(Self { horus: 0.0, ..self }),
            // The last to go: these are nowhere else.
            Self { tabs: 1.., .. } => Some(Self { tabs: 0, ..self }),
            _ => None,
        }
    }
}

impl Default for Contents<'_> {
    fn default() -> Self {
        Self::EMPTY
    }
}

/// Lays out a dock `thick` DIPs thick that may be at most `max_len` long,
/// with Start's and the apps' buttons `button` long.
pub fn layout_dock(thick: f32, max_len: f32, vertical: bool, contents: Contents, button: f32) -> DockParts {
    let Contents { no_start, fold, running, search, tasks, spacers, tabs, tabs_at, tray, chevron, mic, lang, net, net_speed, sound, quick, battery, weather, desk_icons, media, devices, codex, claude, gemini, opencode, deepseek, clock, clock_scale, horus, hub, desktop, status_order } = contents;
    let cell = |at: f32, size: f32| {
        if vertical { RectF { x: 0.0, y: at, w: thick, h: size } } else { RectF { x: at, y: 0.0, w: size, h: thick } }
    };
    let (battery_len, clock_len) = if vertical { (BATTERY_LEN_V, CLOCK_LEN_V) } else { (BATTERY_LEN, CLOCK_LEN) };
    let battery_len = if battery { battery_len } else { 0.0 };
    let clock_len = if clock { (clock_len * clock_scale).ceil() } else { 0.0 };
    let weather_len = match (weather, vertical) {
        (false, _) => 0.0,
        (true, false) => WEATHER_LEN,
        (true, true) => WEATHER_LEN_V,
    };
    let devices_len = devices as f32 * if vertical { DEVICE_LEN_V } else { DEVICE_LEN };
    let limits_len = if vertical { CODEX_LEN_V } else { CODEX_LEN };
    let codex_len = if codex { limits_len } else { 0.0 };
    let claude_len = if claude { limits_len } else { 0.0 };
    let gemini_len = if gemini { limits_len } else { 0.0 };
    let opencode_len = if opencode { limits_len } else { 0.0 };
    let deepseek_len = match (deepseek, vertical) {
        (false, _) => 0.0,
        (true, false) => BALANCE_LEN,
        (true, true) => BALANCE_LEN_V,
    };
    // With nothing after it, there is nothing to divide.
    let (horus_len, hub_len) = (horus.max(0.0), hub.max(0.0));
    let divided = tray > 0 || chevron || mic || lang || net || sound || quick || battery || weather || desk_icons || devices > 0 || codex || claude || gemini || opencode || deepseek || clock || horus_len > 0.0 || hub_len > 0.0 || desktop;
    // First in the order, the media keys stand before the line, not after it.
    let media_leads = media && divided && status_order[0] == StatusItem::Media;
    let divider_len = if divided || media { DIVIDER } else { 0.0 };
    let media_len = match (media, vertical) {
        (false, _) => 0.0,
        (true, false) => MEDIA_LEN,
        (true, true) => MEDIA_LEN_V,
    };
    let media_gap = if media_leads { MEDIA_GAP } else { 0.0 };
    let desktop_len = if desktop { DESKTOP_W } else { 0.0 };
    let mic_len = if mic { TRAY_W } else { 0.0 };
    let net_len = match (net, net_speed, vertical) {
        (_, false, _) => TRAY_W,
        (true, true, false) => TRAY_W + SPEED_LEN,
        (true, true, true) => TRAY_W + SPEED_LEN_V,
        (false, true, false) => SPEED_ALONE_LEN,
        (false, true, true) => SPEED_LEN_V,
    };
    let net = net || net_speed;
    let icons_len = if net { net_len } else { 0.0 } + TRAY_W * (usize::from(sound) + usize::from(quick) + usize::from(desk_icons)) as f32;
    let lang_len = match (lang, vertical) {
        (false, _) => 0.0,
        (true, false) => LANG_LEN,
        (true, true) => LANG_LEN_V,
    };
    let tail = media_gap + media_len + divider_len + if chevron { CHEVRON_W } else { 0.0 } + TRAY_W * tray as f32 + mic_len + lang_len + icons_len + battery_len + weather_len + devices_len + codex_len + claude_len + gemini_len + opencode_len + deepseek_len + clock_len + horus_len + hub_len + desktop_len;
    let search_len = if search { button } else { 0.0 };
    let start_len = if no_start { 0.0 } else { button };
    let fold_len = if fold.is_some() { CHEVRON_W } else { 0.0 };
    let tabs_len = if tabs > 0 { 2.0 * TABS_GAP + TABS_GRIP + button * tabs as f32 } else { 0.0 };
    let fixed = DOCK_PAD + start_len + fold_len + search_len + tabs_len + tail + DOCK_PAD;

    // The apps come first: on a short dock the widgets make room for them.
    let apps = tasks.saturating_sub(spacers.len());
    if fixed + button * apps.min(APPS_FIRST) as f32 > max_len
        && let Some(less) = contents.with_a_widget_less()
    {
        return layout_dock(thick, max_len, vertical, less, button);
    }

    // When the apps don't fit, keep a slot for "more".
    let free = max_len - fixed - button * apps as f32;
    let (shown, more) = if free >= 0.0 {
        (apps, false)
    } else {
        ((((max_len - fixed - button) / button).floor().max(0.0) as usize).min(apps), true)
    };
    let lens = task_lens(tasks, spacers, button, free.max(0.0), shown);

    let mut at = DOCK_PAD;
    let mut take = |size: f32| {
        let r = cell(at, size);
        at += size;
        r
    };
    let start = take(start_len);
    let fold_cell = fold.map(|_| take(fold_len));
    let open = fold.unwrap_or(1.0);
    // How long what is `len` in full is now, the rest of it folded away.
    let mut unfolded = 0.0;
    let mut part = |len: f32, stays: bool| {
        if stays || fold.is_none() {
            return len;
        }
        unfolded += len * open;
        len * open
    };
    let search = search.then(|| take(part(search_len, false)));
    // The island's tabs, with room on both sides.
    let group = |take: &mut dyn FnMut(f32) -> RectF| {
        take(TABS_GAP);
        let grip = take(TABS_GRIP);
        let cells: Vec<RectF> = (0..tabs).map(|_| take(button)).collect();
        take(TABS_GAP);
        (Some(grip), cells)
    };
    let before = (tabs > 0 && tabs_at == TabsAt::Start).then(|| group(&mut take));
    // An open app that didn't fit is in "more", which then stays too.
    let more_stays = running.iter().any(|i| *i >= lens.len());
    let task_cells = lens.into_iter().enumerate().map(|(i, len)| take(part(len, running.contains(&i)))).collect();
    let more = more.then(|| take(part(button, more_stays)));
    let after = (tabs > 0 && tabs_at != TabsAt::Start).then(|| group(&mut take));
    let (tabs_grip, tabs) = before.or(after).unwrap_or_default();
    take(media_gap);
    let leading = media_leads.then(|| take(media_len));
    let divider = take(divider_len);
    let mut parts = DockParts { start, fold: fold_cell, unfolded, search, tasks: task_cells, more, tabs, tabs_grip, tabs_at, media: leading, divider, ..DockParts::default() };
    for item in status_order {
        match item {
            StatusItem::Media if media_leads => {}
            StatusItem::Media => parts.media = media.then(|| take(media_len)),
            StatusItem::Tray => {
                parts.chevron = chevron.then(|| take(CHEVRON_W));
                parts.tray = (0..tray).map(|_| take(TRAY_W)).collect();
            }
            StatusItem::Mic => parts.mic = mic.then(|| take(mic_len)),
            StatusItem::Language => parts.lang = lang.then(|| take(lang_len)),
            StatusItem::Network => parts.net = net.then(|| take(net_len)),
            StatusItem::Sound => parts.sound = sound.then(|| take(TRAY_W)),
            StatusItem::Quick => parts.quick = quick.then(|| take(TRAY_W)),
            StatusItem::Battery => parts.battery = battery.then(|| take(battery_len)),
            StatusItem::Devices => parts.devices = (devices > 0).then(|| take(devices_len)),
            StatusItem::Codex => parts.codex = codex.then(|| take(codex_len)),
            StatusItem::Claude => parts.claude = claude.then(|| take(claude_len)),
            StatusItem::Gemini => parts.gemini = gemini.then(|| take(gemini_len)),
            StatusItem::OpenCode => parts.opencode = opencode.then(|| take(opencode_len)),
            StatusItem::DeepSeek => parts.deepseek = deepseek.then(|| take(deepseek_len)),
            StatusItem::Icons => parts.desk_icons = desk_icons.then(|| take(TRAY_W)),
            StatusItem::Weather => parts.weather = weather.then(|| take(weather_len)),
            StatusItem::Clock => parts.clock = clock.then(|| take(clock_len)),
        }
    }
    parts.horus = (horus_len > 0.0).then(|| take(horus_len));
    parts.hub = (hub_len > 0.0).then(|| take(hub_len));
    parts.desktop = desktop.then(|| take(desktop_len));
    parts.len = at + DOCK_PAD;
    parts
}

/// How long each cell among the apps is, up to the last of the `shown` apps
/// (all of them, and the spacers after it, when every app fits). Spacers share
/// the room that is `free`: on a short dock they shrink before an app has to go.
fn task_lens(tasks: usize, spacers: &[(usize, f32)], button: f32, free: f32, shown: usize) -> Vec<f32> {
    let wanted: f32 = spacers.iter().map(|(_, len)| len).sum();
    let share = if wanted > free { free / wanted } else { 1.0 };
    let all = shown + spacers.len() >= tasks;
    let mut apps = 0;
    (0..tasks)
        .map_while(|i| {
            if !all && apps == shown {
                return None;
            }
            Some(match spacers.iter().find(|(at, _)| *at == i) {
                Some((_, len)) => (len * share).floor(),
                None => {
                    apps += 1;
                    button
                }
            })
        })
        .collect()
}

/// The same dock stretched to `span` (DIP): Start and the apps
/// centred on it, and from the divider on at its far end, as Windows'
/// taskbar has them. Apps that can't be centred stop before the divider.
/// With `from_start`, Start and the apps stay at the top (or left) end instead,
/// and new apps are added after the last one, so no gap opens before them.
/// Apps that fold away open towards the end, Start staying where it is.
/// The island's tabs have a place of their own on it (`TabsAt`), and the apps
/// are centred as if these weren't there.
pub fn stretch(parts: &DockParts, span: f32, vertical: bool, from_start: bool) -> DockParts {
    let room = span - parts.len;
    if room <= 0.0 {
        return parts.clone();
    }
    let along = |r: &RectF| if vertical { (r.y, r.h) } else { (r.x, r.w) };
    let last = parts.more.or(parts.tasks.last().copied()).or(parts.search).or(parts.fold).unwrap_or(parts.start);
    let (from, _) = along(&parts.start);
    let (at, len) = along(&last);
    // What the tabs take, their gaps too, and where that starts.
    let (group, group_at) = parts.tabs_box(vertical).map_or((0.0, 0.0), |b| (along(&b).1 + 2.0 * TABS_GAP, along(&b).0 - TABS_GAP));
    // First on a dock whose apps are centred: they go before Start, at the far end.
    let leads = group > 0.0 && parts.tabs_at == TabsAt::Start && !from_start;
    let ahead = if leads { group } else { 0.0 };
    // How far Start goes, and the apps, which were laid out after the tabs.
    let head = if from_start { 0.0 } else { ((span - from - (at + len - ahead - parts.unfolded)) / 2.0).clamp(ahead, ahead + room) };
    let apps = head - ahead;
    let tabs = match parts.tabs_at {
        TabsAt::Start if leads => from - group_at,
        TabsAt::Start => 0.0,
        // Clear of the apps, and of what is at the far end.
        TabsAt::Middle => ((span - group) / 2.0).clamp(group_at + apps, group_at + room) - group_at,
        TabsAt::End => room,
    };
    let shift = |by: f32| move |r: RectF| if vertical { RectF { y: r.y + by, ..r } } else { RectF { x: r.x + by, ..r } };
    let (h, a, g, t) = (shift(head), shift(apps), shift(tabs), shift(room));
    DockParts {
        len: span,
        start: h(parts.start),
        fold: parts.fold.map(h),
        unfolded: parts.unfolded,
        search: parts.search.map(h),
        tasks: parts.tasks.iter().copied().map(a).collect(),
        more: parts.more.map(a),
        tabs: parts.tabs.iter().copied().map(g).collect(),
        tabs_grip: parts.tabs_grip.map(g),
        tabs_at: parts.tabs_at,
        divider: t(parts.divider),
        chevron: parts.chevron.map(t),
        tray: parts.tray.iter().copied().map(t).collect(),
        mic: parts.mic.map(t),
        lang: parts.lang.map(t),
        net: parts.net.map(t),
        sound: parts.sound.map(t),
        quick: parts.quick.map(t),
        battery: parts.battery.map(t),
        weather: parts.weather.map(t),
        desk_icons: parts.desk_icons.map(t),
        media: parts.media.map(t),
        devices: parts.devices.map(t),
        codex: parts.codex.map(t),
        claude: parts.claude.map(t),
        gemini: parts.gemini.map(t),
        opencode: parts.opencode.map(t),
        deepseek: parts.deepseek.map(t),
        clock: parts.clock.map(t),
        horus: parts.horus.map(t),
        hub: parts.hub.map(t),
        desktop: parts.desktop.map(t),
    }
}

impl DockParts {
    /// The same parts with every cell moved by (`dx`, `dy`): from the dock's
    /// corner to its place in a larger window.
    pub fn moved(&self, dx: f32, dy: f32) -> DockParts {
        let m = |r: RectF| RectF { x: r.x + dx, y: r.y + dy, ..r };
        DockParts {
            len: self.len,
            start: m(self.start),
            fold: self.fold.map(m),
            unfolded: self.unfolded,
            search: self.search.map(m),
            tasks: self.tasks.iter().copied().map(m).collect(),
            more: self.more.map(m),
            tabs: self.tabs.iter().copied().map(m).collect(),
            tabs_grip: self.tabs_grip.map(m),
            tabs_at: self.tabs_at,
            divider: m(self.divider),
            chevron: self.chevron.map(m),
            tray: self.tray.iter().copied().map(m).collect(),
            mic: self.mic.map(m),
            lang: self.lang.map(m),
            net: self.net.map(m),
            sound: self.sound.map(m),
            quick: self.quick.map(m),
            battery: self.battery.map(m),
            weather: self.weather.map(m),
            desk_icons: self.desk_icons.map(m),
            media: self.media.map(m),
            devices: self.devices.map(m),
            codex: self.codex.map(m),
            claude: self.claude.map(m),
            gemini: self.gemini.map(m),
            opencode: self.opencode.map(m),
            deepseek: self.deepseek.map(m),
            clock: self.clock.map(m),
            horus: self.horus.map(m),
            hub: self.hub.map(m),
            desktop: self.desktop.map(m),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::taskbar::bar::{BarHit, hit_at, hits_of};

    /// Just the battery and the clock.
    const ENDS: Contents = Contents { battery: true, clock: true, ..Contents::EMPTY };

    fn all_status_items() -> Contents<'static> {
        Contents {
            tray: 2, chevron: true, mic: true, lang: true, net: true, net_speed: true,
            sound: true, quick: true, battery: true, clock: true, desktop: true, ..Contents::default()
        }
    }

    #[test]
    fn the_islands_tabs_go_to_the_start_the_middle_or_the_end() {
        const SPAN: f32 = 2000.0;
        for vertical in [false, true] {
            let along = |r: RectF| if vertical { (r.y, r.y + r.h) } else { (r.x, r.x + r.w) };
            let apps = Contents { search: true, tasks: 5, ..ENDS };
            let laid = |tabs_at, tabs, from_start| {
                let p = layout_dock(48.0, SPAN, vertical, Contents { tabs, tabs_at, ..apps }, BUTTON_W);
                stretch(&p, SPAN, vertical, from_start)
            };
            // The apps are centred: they stay where they are without the tabs.
            let plain = laid(TabsAt::Start, 0, false);
            assert_eq!(plain.tabs_box(vertical), None);
            for at in TabsAt::ALL {
                let p = laid(at, 3, false);
                assert_eq!((p.start, &p.search, &p.tasks, p.divider), (plain.start, &plain.search, &plain.tasks, plain.divider), "{at:?}");
                let (from, to) = along(p.tabs_box(vertical).unwrap());
                assert_eq!(to - from, TABS_GRIP + 3.0 * BUTTON_W);
                match at {
                    TabsAt::Start => assert_eq!(from, DOCK_PAD + TABS_GAP),
                    // The apps have the middle: right after them.
                    TabsAt::Middle => assert_eq!(from, along(*p.tasks.last().unwrap()).1 + TABS_GAP),
                    TabsAt::End => assert_eq!(to + TABS_GAP, along(p.divider).0),
                }
            }
            // The apps start at the end: the tabs come after Start and search.
            let p = laid(TabsAt::Start, 3, true);
            assert_eq!(along(p.start).0, DOCK_PAD);
            let (from, to) = along(p.tabs_box(vertical).unwrap());
            assert_eq!((from, to), (along(p.search.unwrap()).1 + TABS_GAP, along(p.tasks[0]).0 - TABS_GAP));
            // Nothing else is in the middle then.
            let (from, to) = along(laid(TabsAt::Middle, 3, true).tabs_box(vertical).unwrap());
            assert_eq!(from + to, SPAN);
        }
    }

    #[test]
    fn the_islands_tabs_never_cover_the_apps_however_full_the_dock_is() {
        for tasks in 0..40 {
            for (tabs_at, from_start) in TabsAt::ALL.into_iter().flat_map(|at| [(at, false), (at, true)]) {
                let p = layout_dock(48.0, 1400.0, false, Contents { tabs: 4, tabs_at, tasks, search: true, ..ENDS }, BUTTON_W);
                let p = stretch(&p, 1400.0, false, from_start);
                assert_eq!(p.tabs.len(), 4);
                let mut cells = vec![p.start, p.divider, p.tabs_box(false).unwrap()];
                cells.extend(p.search.into_iter().chain(p.more).chain(p.tasks.iter().copied()));
                cells.sort_by(|a, b| a.x.total_cmp(&b.x));
                assert!(cells.windows(2).all(|w| w[0].x + w[0].w <= w[1].x + 0.01), "{tasks} {tabs_at:?} {from_start}");
                assert!(cells[0].x >= DOCK_PAD);
            }
        }
        // Too short even for a few apps: the tabs go, last of all.
        let short = Contents { tabs: 4, tasks: 6, weather: true, ..ENDS };
        let docks: Vec<_> = (300..900).map(|span| layout_dock(48.0, span as f32, false, short, BUTTON_W)).collect();
        assert!(docks.iter().all(|p| p.tabs.is_empty() == p.tabs_grip.is_none() && (!p.tabs.is_empty() || p.weather.is_none())));
        assert!(docks[0].tabs.is_empty() && docks.iter().any(|p| p.tabs.len() == 4 && p.weather.is_none()) && docks[599].tabs.len() == 4);
    }

    #[test]
    fn a_spacer_is_as_long_as_it_was_made_and_moves_what_follows() {
        for vertical in [false, true] {
            let plain = layout_dock(48.0, 900.0, vertical, Contents { tasks: 3, ..ENDS }, BUTTON_W);
            let spaced = layout_dock(48.0, 900.0, vertical, Contents { tasks: 4, spacers: &[(1, 24.0)], ..ENDS }, BUTTON_W);
            let along = |r: &RectF| if vertical { (r.y, r.h) } else { (r.x, r.w) };
            assert_eq!(spaced.tasks.len(), 4);
            assert_eq!(spaced.tasks[0], plain.tasks[0]);
            assert_eq!(along(&spaced.tasks[1]), (along(&plain.tasks[1]).0, 24.0));
            assert_eq!(along(&spaced.tasks[2]), (along(&plain.tasks[1]).0 + 24.0, BUTTON_W));
            assert_eq!(spaced.len, plain.len + 24.0);
        }
    }

    #[test]
    fn on_a_short_dock_spacers_shrink_before_apps_go() {
        let apps = Contents { tasks: 5, ..ENDS };
        let spaced = Contents { tasks: 7, spacers: &[(1, 40.0), (4, 80.0)], ..ENDS };
        let need = layout_dock(48.0, 9000.0, false, apps, BUTTON_W).len;
        let tight = layout_dock(48.0, need + 60.0, false, spaced, BUTTON_W);
        assert!(tight.more.is_none() && tight.len <= need + 60.0);
        assert_eq!((tight.tasks[1].w, tight.tasks[4].w), (20.0, 40.0));
        let none = layout_dock(48.0, need, false, spaced, BUTTON_W);
        assert!(none.more.is_none() && none.tasks.len() == 7 && none.len == need);
        // One app too many: as many show as without spacers.
        let short = |c| layout_dock(48.0, need - 1.0, false, c, BUTTON_W);
        let shown = short(spaced).tasks.iter().filter(|r| r.w > 0.0).count();
        assert_eq!(shown, short(apps).tasks.len());
        assert!(short(spaced).more.is_some() && short(spaced).len <= need - 1.0);
    }

    #[test]
    fn the_default_order_keeps_every_status_item_in_its_old_place() {
        let all = all_status_items();
        for vertical in [false, true] {
            let p = layout_dock(48.0, 900.0, vertical, all, BUTTON_W);
            let empty = Contents { status_order: crate::config::resolved_status_order(&[]), ..all };
            assert_eq!(layout_dock(48.0, 900.0, vertical, empty, BUTTON_W), p);
            let cells = [
                p.start, p.divider, p.chevron.unwrap(), p.tray[0], p.tray[1], p.mic.unwrap(),
                p.lang.unwrap(), p.net.unwrap(), p.sound.unwrap(), p.quick.unwrap(),
                p.battery.unwrap(), p.clock.unwrap(), p.desktop.unwrap(),
            ];
            if vertical {
                assert_eq!(cells.map(|r| r.y), [6.0, 42.0, 55.0, 81.0, 111.0, 141.0, 171.0, 207.0, 271.0, 301.0, 331.0, 371.0, 411.0]);
                assert_eq!(p.len, 439.0);
            } else {
                assert_eq!(cells.map(|r| r.x), [6.0, 42.0, 55.0, 81.0, 111.0, 141.0, 171.0, 219.0, 295.0, 325.0, 355.0, 417.0, 491.0]);
                assert_eq!(p.len, 519.0);
            }
        }
    }

    fn reordered_dock(vertical: bool) -> DockParts {
        use StatusItem::*;
        let status_order = [Media, Clock, Quick, Battery, Sound, Tray, Network, Language, Mic, Devices, Codex, Claude, Gemini, OpenCode, DeepSeek, Weather, Icons];
        layout_dock(48.0, 900.0, vertical, Contents { status_order, ..all_status_items() }, BUTTON_W)
    }

    fn reordered_cells(p: &DockParts) -> [(RectF, BarHit); 11] {
        [
            (p.clock.unwrap(), BarHit::Clock),
            (p.quick.unwrap(), BarHit::Quick),
            (p.battery.unwrap(), BarHit::Battery),
            (p.sound.unwrap(), BarHit::Sound),
            (p.chevron.unwrap(), BarHit::Chevron),
            (p.tray[0], BarHit::Tray(0)),
            (p.tray[1], BarHit::Tray(1)),
            (p.net.unwrap(), BarHit::Net),
            (p.lang.unwrap(), BarHit::Lang),
            (p.mic.unwrap(), BarHit::Mic),
            (p.desktop.unwrap(), BarHit::Desktop),
        ]
    }

    #[test]
    fn reordered_cells_fit_together_from_the_divider_to_the_desktop_strip() {
        for vertical in [false, true] {
            let p = reordered_dock(vertical);
            let lengths = if vertical {
                [40.0, 30.0, 40.0, 30.0, 26.0, 30.0, 30.0, 64.0, 36.0, 30.0, 22.0]
            } else {
                [74.0, 30.0, 62.0, 30.0, 26.0, 30.0, 30.0, 76.0, 48.0, 30.0, 22.0]
            };
            let mut at = if vertical { p.divider.y + p.divider.h } else { p.divider.x + p.divider.w };
            for ((r, hit), len) in reordered_cells(&p).into_iter().zip(lengths) {
                let expected = if vertical {
                    RectF { x: 0.0, y: at, w: 48.0, h: len }
                } else {
                    RectF { x: at, y: 0.0, w: len, h: 48.0 }
                };
                assert_eq!(r, expected, "{hit:?}");
                at += len;
            }
            assert_eq!(p.len, at + DOCK_PAD);
            assert_eq!(p.len, if vertical { 439.0 } else { 519.0 });
        }
    }

    #[test]
    fn stretching_moves_every_reordered_cell_with_the_divider() {
        for vertical in [false, true] {
            let fit = reordered_dock(vertical);
            let full = stretch(&fit, fit.len + 100.0, vertical, false);
            let shifted = if vertical { fit.moved(0.0, 100.0) } else { fit.moved(100.0, 0.0) };
            assert_eq!(full.len, fit.len + 100.0);
            assert_eq!(full.divider, shifted.divider);
            assert_eq!(reordered_cells(&full), reordered_cells(&shifted));
        }
    }

    #[test]
    fn clicks_follow_each_reordered_status_item_on_either_axis() {
        for vertical in [false, true] {
            let p = reordered_dock(vertical);
            let hits = hits_of(&p);
            for (r, hit) in reordered_cells(&p) {
                assert_eq!(hit_at(&hits, r.x, r.y), Some(hit));
                assert_eq!(hit_at(&hits, r.x + r.w / 2.0, r.y + r.h / 2.0), Some(hit));
            }
            let end = p.len - 0.5;
            let (x, y) = if vertical { (24.0, end) } else { (end, 24.0) };
            assert_eq!(hit_at(&hits, x, y), Some(BarHit::Desktop));
        }
    }

    #[test]
    fn icons_in_a_row_share_a_bubble_and_each_widget_has_its_own() {
        let c = Contents { tray: 2, mic: true, net: true, sound: true, weather: true, clock: true, desktop: true, ..Contents::default() };
        for vertical in [false, true] {
            let p = layout_dock(48.0, 2000.0, vertical, c, BUTTON_W);
            let len = |r: &RectF| if vertical { r.h } else { r.w };
            let b = p.bubbles(vertical);
            assert_eq!(b.iter().map(len).collect::<Vec<_>>(), [3.0 * TRAY_W, len(&p.weather.unwrap()), len(&p.clock.unwrap())]);
            // The tray dragged in between: the icons are no row any more.
            let split = Contents { status_order: crate::config::resolved_status_order(&[StatusItem::Mic, StatusItem::Tray]), ..c };
            assert_eq!(layout_dock(48.0, 2000.0, vertical, split, BUTTON_W).bubbles(vertical).len(), 4);
        }
        assert!(layout_dock(48.0, 2000.0, false, Contents { tasks: 3, ..Contents::default() }, BUTTON_W).bubbles(false).is_empty());
    }

    #[test]
    fn the_media_keys_stand_between_the_apps_and_the_line_before_the_tray() {
        let all = Contents { tasks: 3, tray: 2, chevron: true, ..ENDS };
        for vertical in [false, true] {
            let along = |r: RectF| if vertical { (r.y, r.h) } else { (r.x, r.w) };
            let without = layout_dock(48.0, 1536.0, vertical, all, BUTTON_W);
            let with = layout_dock(48.0, 1536.0, vertical, Contents { media: true, ..all }, BUTTON_W);
            let (at, len) = along(with.media.expect("the keys"));
            let (line, tray) = (along(with.divider), along(with.chevron.unwrap()));
            assert_eq!((at + len, line.0 + line.1), (line.0, tray.0));
            assert_eq!(with.len, without.len + if vertical { MEDIA_LEN_V } else { MEDIA_LEN } + MEDIA_GAP);
            assert_eq!((with.start, &with.tasks), (without.start, &without.tasks));
            // Along the whole edge they stay with the tray, not with the apps.
            let full = stretch(&with, with.len + 300.0, vertical, false);
            assert_eq!(along(full.media.unwrap()).0, at + 300.0);
            // A box of their own.
            assert!(with.bubbles(vertical).contains(&with.media.unwrap()));
            // Put elsewhere in the order, they go there.
            let status_order = crate::config::resolved_status_order(&[StatusItem::Clock, StatusItem::Media]);
            let moved = layout_dock(48.0, 1536.0, vertical, Contents { media: true, status_order, ..all }, BUTTON_W);
            let clock = along(moved.clock.unwrap());
            assert_eq!(along(moved.media.unwrap()).0, clock.0 + clock.1);
        }
        // Alone, the line parts them from the apps.
        let alone = layout_dock(48.0, 1536.0, false, Contents { tasks: 3, media: true, ..Contents::default() }, BUTTON_W);
        assert_eq!(alone.media.unwrap().x, alone.divider.x + DIVIDER);
        assert_eq!(alone.len, alone.media.unwrap().x + MEDIA_LEN + DOCK_PAD);
    }

    #[test]
    fn the_show_desktop_strip_ends_the_dock() {
        let all = Contents { tasks: 3, tray: 1, chevron: true, mic: true, ..ENDS };
        let without = layout_dock(48.0, 1536.0, false, all, BUTTON_W);
        let with = layout_dock(48.0, 1536.0, false, Contents { desktop: true, ..all }, BUTTON_W);
        let d = with.desktop.expect("the strip");
        assert_eq!(with.len, without.len + DESKTOP_W);
        assert_eq!((d.x, d.w, d.h), (with.len - DOCK_PAD - DESKTOP_W, DESKTOP_W, 48.0));
        assert_eq!(without.desktop, None);
        // On its own it still has a divider before it.
        let alone = layout_dock(48.0, 1536.0, false, Contents { desktop: true, ..Contents::default() }, BUTTON_W);
        assert_eq!(alone.divider.w, DIVIDER);
        // Down a side dock it ends the column.
        let v = layout_dock(48.0, 900.0, true, Contents { desktop: true, ..all }, BUTTON_W).desktop.unwrap();
        assert_eq!((v.w, v.h), (48.0, DESKTOP_W));
    }

    #[test]
    fn a_larger_clock_takes_more_room_and_moves_nothing_before_it() {
        for vertical in [false, true] {
            let lay = |clock_scale| layout_dock(48.0, 2000.0, vertical, Contents { tasks: 3, sound: true, clock: true, clock_scale, desktop: true, ..Contents::default() }, BUTTON_W);
            let (usual, large) = (lay(1.0), lay(1.5));
            let len = |p: &DockParts| p.clock.map(|r| if vertical { r.h } else { r.w }).unwrap();
            assert_eq!(len(&large), len(&usual) * 1.5);
            assert_eq!(large.len - usual.len, len(&large) - len(&usual));
            assert_eq!(large.sound, usual.sound);
        }
    }

    #[test]
    fn room_for_thehub_comes_after_the_clock_and_before_show_desktop() {
        let all = Contents { desktop: true, tasks: 2, ..ENDS };
        let without = layout_dock(48.0, 1536.0, false, all, BUTTON_W);
        let with = layout_dock(48.0, 1536.0, false, Contents { hub: 48.0, ..all }, BUTTON_W);
        let (clock, hub, desktop) = (with.clock.unwrap(), with.hub.expect("the room"), with.desktop.unwrap());
        assert_eq!(with.len, without.len + 48.0);
        assert_eq!((hub.x, hub.w, hub.h), (clock.x + clock.w, 48.0, 48.0));
        assert_eq!(desktop.x, hub.x + hub.w);
        assert_eq!(without.hub, None);
        // It stays at the far end of a full-width dock, and moves with it.
        let full = stretch(&with, 1536.0, false, false);
        assert_eq!(full.hub.map(|h| h.x), Some(hub.x + 1536.0 - with.len));
        assert_eq!(with.moved(10.0, 0.0).hub.map(|h| h.x), Some(hub.x + 10.0));
        // On its own it still has a divider before it.
        let alone = layout_dock(48.0, 1536.0, false, Contents { hub: 400.0, ..Contents::default() }, BUTTON_W);
        assert_eq!(alone.divider.w, DIVIDER);
    }

    #[test]
    fn room_for_horus_comes_before_thehubs_and_goes_last_on_a_short_dock() {
        let all = Contents { desktop: true, tasks: 9, weather: true, horus: 540.0, hub: 48.0, ..ENDS };
        let long = layout_dock(48.0, 1920.0, false, all, BUTTON_W);
        let (clock, horus, hub) = (long.clock.unwrap(), long.horus.expect("the room"), long.hub.unwrap());
        assert_eq!((horus.x, horus.w), (clock.x + clock.w, 540.0));
        assert_eq!(hub.x, horus.x + horus.w);
        let full = stretch(&long, 2560.0, false, false);
        assert_eq!(full.horus.map(|h| h.x), Some(horus.x + 2560.0 - long.len));
        assert_eq!(long.moved(10.0, 0.0).horus.map(|h| h.x), Some(horus.x + 10.0));
        // The apps come first here too, but the weather goes before it.
        let least = |c: Contents| layout_dock(48.0, 9000.0, false, Contents { tasks: APPS_FIRST, ..c }, BUTTON_W).len;
        let without_weather = least(Contents { weather: false, ..all });
        let shorter = layout_dock(48.0, without_weather, false, all, BUTTON_W);
        assert!(shorter.weather.is_none() && shorter.horus.is_some());
        let short = layout_dock(48.0, without_weather - 1.0, false, all, BUTTON_W);
        assert!(short.horus.is_none() && short.hub.is_some() && short.tasks.len() >= APPS_FIRST - 1);
    }

    #[test]
    fn widgets_make_room_for_the_apps_on_a_short_dock() {
        let all = Contents { tasks: 9, tray: 3, devices: 2, codex: true, claude: true, gemini: true, opencode: true, deepseek: true, weather: true, ..ENDS };
        for vertical in [false, true] {
            let full = layout_dock(48.0, 4000.0, vertical, all, BUTTON_W);
            assert!(full.weather.is_some() && full.claude.is_some() && full.more.is_none());
            // With a little less than all of it, only apps go under "more".
            let less = layout_dock(48.0, full.len - 1.0, vertical, all, BUTTON_W);
            assert!(less.weather.is_some() && less.more.is_some());
            for max in (400..1200).step_by(20) {
                let p = layout_dock(48.0, max as f32, vertical, all, BUTTON_W);
                assert!(p.len <= max as f32, "{max}: it stays on the screen");
                let widgets = [p.weather, p.devices, p.codex, p.claude, p.gemini, p.opencode, p.deepseek].iter().flatten().count();
                assert!(widgets == 0 || p.tasks.len() + 1 >= APPS_FIRST, "{max}: {} apps, {widgets} widgets", p.tasks.len());
                assert!(p.clock.is_some() && p.battery.is_some(), "{max}: the rest stays");
            }
        }
    }

    #[test]
    fn each_wireless_device_gets_room_before_codex() {
        let all = Contents { codex: true, ..ENDS };
        for (vertical, len) in [(false, DEVICE_LEN), (true, DEVICE_LEN_V)] {
            let along = |r: RectF| if vertical { (r.y, r.h) } else { (r.x, r.w) };
            let with = layout_dock(48.0, 1536.0, vertical, Contents { devices: 3, ..all }, BUTTON_W);
            let without = layout_dock(48.0, 1536.0, vertical, all, BUTTON_W);
            let (at, size) = along(with.devices.expect("devices"));
            assert_eq!((size, at + size, with.len), (3.0 * len, along(with.codex.unwrap()).0, without.len + 3.0 * len));
            assert_eq!(without.devices, None);
        }
        let alone = layout_dock(48.0, 1536.0, false, Contents { devices: 1, ..Contents::default() }, BUTTON_W);
        assert_eq!(alone.divider.w, DIVIDER);
    }

    #[test]
    fn codex_sits_before_the_weather_and_moves_with_the_docks_end() {
        let all = Contents { codex: true, weather: true, ..ENDS };
        for (vertical, len) in [(false, CODEX_LEN), (true, CODEX_LEN_V)] {
            let along = |r: RectF| if vertical { (r.y, r.h) } else { (r.x, r.w) };
            let with = layout_dock(48.0, 1536.0, vertical, all, BUTTON_W);
            let without = layout_dock(48.0, 1536.0, vertical, Contents { codex: false, ..all }, BUTTON_W);
            let (at, size) = along(with.codex.expect("codex"));
            assert_eq!((size, at + size, with.len), (len, along(with.weather.unwrap()).0, without.len + len));
            assert_eq!(without.codex, None);
        }
        let alone = layout_dock(48.0, 1536.0, false, Contents { codex: true, ..Contents::default() }, BUTTON_W);
        assert_eq!(alone.divider.w, DIVIDER);
        assert_eq!(stretch(&alone, alone.len + 100.0, false, true).codex.map(|r| r.x), alone.codex.map(|r| r.x + 100.0));
    }

    #[test]
    fn gemini_opencode_and_deepseek_follow_claude() {
        let all = Contents { claude: true, gemini: true, opencode: true, deepseek: true, ..ENDS };
        for (vertical, len, last) in [(false, CODEX_LEN, BALANCE_LEN), (true, CODEX_LEN_V, BALANCE_LEN_V)] {
            let along = |r: RectF| if vertical { (r.y, r.h) } else { (r.x, r.w) };
            let with = layout_dock(48.0, 1536.0, vertical, all, BUTTON_W);
            let without = layout_dock(48.0, 1536.0, vertical, Contents { gemini: false, opencode: false, deepseek: false, ..all }, BUTTON_W);
            let at = along(with.claude.unwrap()).0;
            let cells = [with.gemini, with.opencode, with.deepseek].map(|r| along(r.unwrap()));
            assert_eq!(cells, [(at + len, len), (at + 2.0 * len, len), (at + 3.0 * len, last)]);
            assert_eq!(with.len, without.len + 2.0 * len + last);
        }
        let alone = layout_dock(48.0, 1536.0, false, Contents { deepseek: true, ..Contents::default() }, BUTTON_W);
        assert_eq!(alone.divider.w, DIVIDER);
        assert_eq!(stretch(&alone, alone.len + 100.0, false, true).deepseek.map(|r| r.x), alone.deepseek.map(|r| r.x + 100.0));
    }

    #[test]
    fn claude_sits_after_codex_and_moves_with_the_docks_end() {
        let all = Contents { codex: true, claude: true, ..ENDS };
        for (vertical, len) in [(false, CODEX_LEN), (true, CODEX_LEN_V)] {
            let along = |r: RectF| if vertical { (r.y, r.h) } else { (r.x, r.w) };
            let with = layout_dock(48.0, 1536.0, vertical, all, BUTTON_W);
            let without = layout_dock(48.0, 1536.0, vertical, Contents { claude: false, ..all }, BUTTON_W);
            let (codex, own) = (along(with.codex.unwrap()), along(with.claude.expect("claude")));
            assert_eq!((own, with.len), ((codex.0 + codex.1, len), without.len + len));
            assert_eq!(without.claude, None);
        }
        let alone = layout_dock(48.0, 1536.0, false, Contents { claude: true, ..Contents::default() }, BUTTON_W);
        assert_eq!(alone.divider.w, DIVIDER);
        assert_eq!(stretch(&alone, alone.len + 100.0, false, true).claude.map(|r| r.x), alone.claude.map(|r| r.x + 100.0));
    }

    #[test]
    fn the_weather_sits_before_the_clock_until_it_is_dragged() {
        for (vertical, len) in [(false, WEATHER_LEN), (true, WEATHER_LEN_V)] {
            let along = |r: RectF| if vertical { (r.y, r.h) } else { (r.x, r.w) };
            let without = layout_dock(48.0, 1536.0, vertical, ENDS, BUTTON_W);
            let with = layout_dock(48.0, 1536.0, vertical, Contents { weather: true, ..ENDS }, BUTTON_W);
            let (at, size) = along(with.weather.expect("the weather"));
            assert_eq!((size, with.len), (len, without.len + len));
            assert_eq!(at + size, along(with.clock.unwrap()).0);
            assert_eq!(without.weather, None);
            let last = crate::config::resolved_status_order(&[StatusItem::Clock, StatusItem::Weather]);
            let mine = layout_dock(48.0, 1536.0, vertical, Contents { weather: true, status_order: last, ..ENDS }, BUTTON_W);
            assert_eq!(along(mine.weather.unwrap()).0, along(mine.clock.unwrap()).0 + along(mine.clock.unwrap()).1);
        }
        // On its own it still has a divider before it, and it moves with the dock's end.
        let alone = layout_dock(48.0, 1536.0, false, Contents { weather: true, ..Contents::default() }, BUTTON_W);
        assert_eq!(alone.divider.w, DIVIDER);
        assert_eq!(stretch(&alone, alone.len + 100.0, false, true).weather.map(|r| r.x), alone.weather.map(|r| r.x + 100.0));
    }

    #[test]
    fn the_keyboard_language_sits_between_the_microphone_and_the_battery() {
        let all = Contents { tasks: 3, tray: 1, chevron: true, mic: true, ..ENDS };
        let without = layout_dock(48.0, 1536.0, false, all, BUTTON_W);
        let with = layout_dock(48.0, 1536.0, false, Contents { lang: true, ..all }, BUTTON_W);
        let l = with.lang.expect("the language");
        assert_eq!(with.len, without.len + LANG_LEN);
        assert_eq!((l.x, l.w), (219.0 + TRAY_W, LANG_LEN));
        assert_eq!(with.battery.map(|b| b.x), without.battery.map(|b| b.x + LANG_LEN));
        assert_eq!(without.lang, None);
        assert_eq!(with.moved(10.0, 0.0).lang.map(|m| m.x), Some(l.x + 10.0));
        let v = layout_dock(48.0, 900.0, true, Contents { lang: true, ..all }, BUTTON_W).lang.unwrap();
        assert_eq!((v.w, v.h), (48.0, LANG_LEN_V));
    }

    #[test]
    fn a_full_width_dock_keeps_its_apps_centred_and_the_rest_at_the_end() {
        let all = Contents { tasks: 3, tray: 1, chevron: true, mic: true, lang: true, desktop: true, ..ENDS };
        let fit = layout_dock(48.0, 1536.0, false, all, BUTTON_W);
        let full = stretch(&fit, 1536.0, false, false);
        assert_eq!(full.len, 1536.0);
        // Start and the apps, centred on the dock.
        let (head_start, head_end) = (full.start.x, full.tasks[2].x + full.tasks[2].w);
        assert!(((head_start + head_end) / 2.0 - 768.0).abs() < 0.01);
        assert_eq!(full.tasks[0].x - full.start.x, fit.tasks[0].x - fit.start.x);
        // The tray and the rest, at the end, as they were laid out.
        let end = full.desktop.unwrap();
        assert_eq!(end.x + end.w, 1536.0 - DOCK_PAD);
        assert_eq!(full.clock.unwrap().x - full.divider.x, fit.clock.unwrap().x - fit.divider.x);
        // From the left, when asked: only the rest goes to the end.
        let left = stretch(&fit, 1536.0, false, true);
        assert_eq!((left.start, &left.tasks), (fit.start, &fit.tasks));
        assert_eq!((left.divider, left.desktop), (full.divider, full.desktop));
        // Down a side, the same along its length, with Start at the top.
        let fit_v = layout_dock(48.0, 900.0, true, all, BUTTON_W);
        let v = stretch(&fit_v, 900.0, true, true);
        assert_eq!(v.desktop.map(|d| d.y + d.h), Some(900.0 - DOCK_PAD));
        assert_eq!(v.start.x, 0.0);
        assert_eq!(v.start.y, DOCK_PAD);
        assert_eq!(v.tasks[2].y, fit_v.tasks[2].y);
        // Centred instead, when asked: the same block, moved to the middle.
        let c = stretch(&fit_v, 900.0, true, false);
        assert!(c.start.y > DOCK_PAD);
        assert_eq!(c.desktop.map(|d| d.y + d.h), Some(900.0 - DOCK_PAD));
    }

    #[test]
    fn folded_apps_take_no_room_and_open_after_their_button() {
        let all = Contents { search: true, tasks: 5, ..ENDS };
        for vertical in [false, true] {
            let at = |fold| layout_dock(48.0, 1536.0, vertical, Contents { fold, ..all }, BUTTON_W);
            let along = |r: RectF| if vertical { (r.y, r.h) } else { (r.x, r.w) };
            let (plain, shut, half, open) = (at(None), at(Some(0.0)), at(Some(0.5)), at(Some(1.0)));
            assert_eq!(along(shut.fold.unwrap()), (DOCK_PAD + BUTTON_W, CHEVRON_W), "right after Start");
            assert_eq!(shut.len, plain.len + CHEVRON_W - 6.0 * BUTTON_W);
            assert_eq!(open.len, plain.len + CHEVRON_W);
            assert_eq!((half.unfolded, open.unfolded), (3.0 * BUTTON_W, 6.0 * BUTTON_W));
            assert_eq!((plain.unfolded, shut.unfolded), (0.0, 0.0));
            // Nothing under the pointer where the folded apps are.
            let (x, _) = along(shut.divider);
            let (px, py) = if vertical { (24.0, x) } else { (x, 24.0) };
            assert_eq!(hit_at(&hits_of(&shut), px, py), None);
            // Along the whole edge, Start and the button stay where they are.
            let wide = |p| stretch(p, 1536.0, vertical, false);
            assert_eq!((wide(&shut).start, wide(&shut).fold), (wide(&open).start, wide(&open).fold));
            assert_eq!(wide(&shut).divider, wide(&open).divider);
        }
    }

    #[test]
    fn spacers_fold_away_and_open_with_the_apps() {
        let at = |open| layout_dock(48.0, 1536.0, false, Contents { fold: Some(open), tasks: 4, spacers: &[(1, 48.0)], ..ENDS }, BUTTON_W);
        let widths = |open| at(open).tasks.iter().map(|r| r.w).collect::<Vec<_>>();
        assert_eq!((widths(0.0), widths(0.5), widths(1.0)), (vec![0.0; 4], vec![18.0, 24.0, 18.0, 18.0], vec![36.0, 48.0, 36.0, 36.0]));
        assert_eq!(at(1.0).len - at(0.0).len, at(1.0).unfolded);
    }

    #[test]
    fn open_apps_stay_beside_the_button_and_the_others_open_in_their_places() {
        // A closed pin, two open apps with one between them.
        let c = Contents { search: true, tasks: 4, running: &[1, 3], ..ENDS };
        for vertical in [false, true] {
            let at = |open| layout_dock(48.0, 1536.0, vertical, Contents { fold: Some(open), ..c }, BUTTON_W);
            let along = |r: RectF| if vertical { (r.y, r.h) } else { (r.x, r.w) };
            let (shut, open) = (at(0.0), at(1.0));
            let button = along(shut.fold.unwrap());
            assert_eq!(along(shut.tasks[1]), (button.0 + button.1, BUTTON_W), "right after the button");
            assert_eq!(along(shut.tasks[3]), (button.0 + button.1 + BUTTON_W, BUTTON_W));
            assert_eq!([0, 2].map(|i| along(shut.tasks[i]).1), [0.0; 2]);
            assert!(open.tasks.iter().all(|r| along(*r).1 == BUTTON_W));
            assert_eq!((shut.unfolded, open.unfolded, open.len - shut.len), (0.0, 3.0 * BUTTON_W, 3.0 * BUTTON_W));
            // Along the whole edge, what shows is centred while the rest is folded away.
            let wide = |p| stretch(p, 1536.0, vertical, false);
            assert_eq!(along(wide(&shut).start), along(wide(&open).start));
            let end = along(wide(&shut).tasks[3]);
            assert!((along(wide(&shut).start).0 + end.0 + end.1 - 1536.0).abs() < 0.01);
        }
    }

    #[test]
    fn open_apps_that_do_not_fit_keep_more_beside_them() {
        let at = |running| layout_dock(48.0, 500.0, false, Contents { fold: Some(0.0), tasks: 12, running, ..ENDS }, BUTTON_W).more.unwrap().w;
        assert_eq!((at(&[0, 11]), at(&[0])), (BUTTON_W, 0.0));
    }

    #[test]
    fn opening_the_apps_sends_no_widget_away() {
        let c = Contents { tasks: 12, weather: true, claude: true, codex: true, gemini: true, ..ENDS };
        for len in [500.0, 700.0, 900.0] {
            let at = |open| layout_dock(48.0, len, false, Contents { fold: Some(open), ..c }, BUTTON_W);
            let (shut, open) = (at(0.0), at(1.0));
            assert_eq!(shut.sys_cells(&DEFAULT_STATUS_ORDER).len(), open.sys_cells(&DEFAULT_STATUS_ORDER).len(), "{len}");
            assert_eq!(shut.tasks.len(), open.tasks.len());
            assert!(open.len <= len);
        }
    }

    #[test]
    fn centred_down_a_side_the_block_stays_in_the_middle_as_apps_are_added() {
        for tasks in 1..=12 {
            let fit = layout_dock(48.0, 900.0, true, Contents { tasks, ..ENDS }, BUTTON_W);
            let full = stretch(&fit, 900.0, true, false);
            let last = full.more.or(full.tasks.last().copied()).unwrap();
            let centre = (full.start.y + last.y + last.h) / 2.0;
            assert!((centre - 450.0).abs() < 0.01, "{tasks} apps: centre at {centre}");
        }
    }

    #[test]
    fn a_dock_with_no_room_to_stretch_stays_as_it_is() {
        let fit = layout_dock(48.0, 1536.0, false, Contents { search: false, tasks: 30, ..ENDS }, BUTTON_W);
        assert_eq!(stretch(&fit, fit.len, false, true), fit);
        assert_eq!(stretch(&fit, fit.len - 50.0, false, true), fit);
        // Apps too many to centre: they stop before the tray, never on it.
        let crowded = layout_dock(48.0, 400.0, false, Contents { search: false, tasks: 7, ..ENDS }, BUTTON_W);
        let full = stretch(&crowded, crowded.len + 10.0, false, false);
        let last = full.tasks.last().unwrap();
        assert!(last.x + last.w <= full.divider.x + 0.01);
    }

    #[test]
    fn the_network_and_quick_settings_buttons_sit_before_the_battery() {
        let p = layout_dock(48.0, 1536.0, false, Contents { net: true, sound: false, net_speed: false, quick: true, ..ENDS }, BUTTON_W);
        let (net, quick, battery) = (p.net.unwrap(), p.quick.unwrap(), p.battery.unwrap());
        assert_eq!((net.w, quick.w), (TRAY_W, TRAY_W));
        assert_eq!((net.x + net.w, quick.x + quick.w), (quick.x, battery.x));
        assert_eq!(p.len, layout_dock(48.0, 1536.0, false, ENDS, BUTTON_W).len + 2.0 * TRAY_W);
        let moved = stretch(&p, p.len + 100.0, false, true);
        assert_eq!(moved.net.map(|r| r.x), Some(net.x + 100.0));
    }

    #[test]
    fn the_network_widens_for_its_speed_only_when_that_is_on() {
        let off = layout_dock(48.0, 1536.0, false, Contents { net: true, ..ENDS }, BUTTON_W);
        let on = layout_dock(48.0, 1536.0, false, Contents { net: true, net_speed: true, ..ENDS }, BUTTON_W);
        assert_eq!(off.net.unwrap().w, TRAY_W);
        assert_eq!(on.net.unwrap().w, TRAY_W + SPEED_LEN);
        assert_eq!(on.len, off.len + SPEED_LEN);
        assert_eq!(on.net.map(|n| n.x + n.w), on.battery.map(|b| b.x));
        let v = layout_dock(48.0, 900.0, true, Contents { net: true, net_speed: true, ..ENDS }, BUTTON_W).net.unwrap();
        assert_eq!((v.w, v.h), (48.0, TRAY_W + SPEED_LEN_V), "down a side, the speed goes under the icon");
        // Without the network icon the speed shows alone.
        let alone = layout_dock(48.0, 1536.0, false, Contents { net_speed: true, ..ENDS }, BUTTON_W);
        assert_eq!(alone.net.unwrap().w, SPEED_ALONE_LEN);
        assert_eq!(alone.len, off.len - TRAY_W + SPEED_ALONE_LEN);
        let v = layout_dock(48.0, 900.0, true, Contents { net_speed: true, ..ENDS }, BUTTON_W).net.unwrap();
        assert_eq!(v.h, SPEED_LEN_V);
    }

    #[test]
    fn the_sound_button_sits_right_after_the_network() {
        let p = layout_dock(48.0, 1536.0, false, Contents { net: true, sound: true, quick: true, ..ENDS }, BUTTON_W);
        let (net, sound, quick) = (p.net.unwrap(), p.sound.unwrap(), p.quick.unwrap());
        assert_eq!(sound.w, TRAY_W);
        assert_eq!((net.x + net.w, sound.x + sound.w), (sound.x, quick.x), "Wi-Fi, sound, then the rest, as Windows has them (#37)");
        let without = layout_dock(48.0, 1536.0, false, Contents { net: true, sound: false, net_speed: false, quick: true, ..ENDS }, BUTTON_W);
        assert_eq!((without.sound, without.len), (None, p.len - TRAY_W));
        let alone = layout_dock(48.0, 1536.0, false, Contents { sound: true, ..Contents::default() }, BUTTON_W);
        assert_eq!(alone.divider.w, DIVIDER, "it needs the divider before it");
        assert_eq!(stretch(&p, p.len + 100.0, false, true).sound.map(|r| r.x), Some(sound.x + 100.0));
        assert_eq!(p.moved(5.0, 0.0).sound.map(|r| r.x), Some(sound.x + 5.0));
    }

    #[test]
    fn dock_is_as_long_as_its_contents() {
        let all = Contents { tasks: 3, tray: 1, chevron: true, mic: true, ..ENDS };
        let p = layout_dock(48.0, 1536.0, false, all, BUTTON_W);
        assert_eq!(p.len, 391.0);
        assert_eq!((p.start.x, p.tasks[2].x, p.divider.x, p.clock.map(|c| c.x)), (6.0, 114.0, 150.0, Some(311.0)));
        // The microphone sits between the tray icons and the battery.
        assert_eq!(p.mic.map(|m| (m.x, m.w)), Some((219.0, TRAY_W)));
        // Without the clock it ends after the battery.
        let p = layout_dock(48.0, 1536.0, false, Contents { clock: false, ..all }, BUTTON_W);
        assert_eq!((p.len, p.clock), (317.0, None));
        let p = layout_dock(48.0, 1536.0, false, Contents { mic: false, ..all }, BUTTON_W);
        assert_eq!((p.len, p.mic), (361.0, None));
    }

    #[test]
    fn without_start_the_apps_begin_at_the_edge() {
        let with = layout_dock(48.0, 1536.0, false, Contents { tasks: 2, ..ENDS }, BUTTON_W);
        let without = layout_dock(48.0, 1536.0, false, Contents { tasks: 2, no_start: true, ..ENDS }, BUTTON_W);
        assert_eq!(without.start.w, 0.0, "no room for it (#40)");
        assert_eq!(without.tasks[0].x, DOCK_PAD);
        assert_eq!(without.len, with.len - BUTTON_W);
    }

    #[test]
    fn search_comes_right_after_start_and_the_apps_make_room() {
        let p = layout_dock(48.0, 1536.0, false, Contents { search: true, tasks: 2, ..ENDS }, BUTTON_W);
        let without = layout_dock(48.0, 1536.0, false, Contents { search: false, tasks: 2, ..ENDS }, BUTTON_W);
        assert_eq!((p.search.map(|s| s.x), p.tasks[0].x, p.len), (Some(42.0), 78.0, without.len + BUTTON_W));
        assert_eq!(p.moved(10.0, 0.0).search.map(|s| s.x), Some(52.0));
        // A full dock still ends at the side.
        let p = layout_dock(48.0, 600.0, false, Contents { search: true, tasks: 30, ..ENDS }, BUTTON_W);
        assert!(p.len <= 600.0 && p.more.is_some());
    }

    #[test]
    fn with_only_apps_there_is_no_divider() {
        let p = layout_dock(48.0, 1536.0, false, Contents { search: false, tasks: 1, ..Contents::default() }, BUTTON_W);
        assert_eq!((p.divider.w, p.len), (0.0, 84.0));
    }

    #[test]
    fn crowded_dock_stops_at_the_side_and_shows_more() {
        let p = layout_dock(48.0, 600.0, false, Contents { search: false, tasks: 30, ..ENDS }, BUTTON_W);
        assert!(p.len <= 600.0 && p.more.is_some() && p.tasks.len() < 30);
    }

    #[test]
    fn vertical_dock_runs_top_to_bottom() {
        let p = layout_dock(48.0, 864.0, true, Contents { search: false, tasks: 2, ..ENDS }, BUTTON_W);
        assert_eq!(p.start, RectF { x: 0.0, y: 6.0, w: 48.0, h: 36.0 });
        assert_eq!((p.battery.map(|b| b.h), p.clock.map(|c| c.h), p.len), (Some(40.0), Some(40.0), 213.0));
    }

    #[test]
    fn no_battery_means_no_battery_cell() {
        assert!(layout_dock(48.0, 1536.0, false, Contents::default(), BUTTON_W).battery.is_none());
    }

    #[test]
    fn moved_parts_keep_their_sizes() {
        let p = layout_dock(48.0, 1536.0, false, Contents { search: false, tasks: 1, ..ENDS }, BUTTON_W);
        let m = p.moved(10.0, 2.0);
        assert_eq!(m.start, RectF { x: 16.0, y: 2.0, w: 36.0, h: 48.0 });
        assert_eq!((m.tasks[0].x, m.len), (52.0, p.len));
        assert_eq!((m.battery.map(|b| b.x), m.clock.map(|c| c.x)), (p.battery.map(|b| b.x + 10.0), p.clock.map(|c| c.x + 10.0)));
    }

    #[test]
    fn zero_tasks_still_place_the_start_button() {
        assert_eq!(layout_dock(48.0, 1536.0, false, ENDS, BUTTON_W).start.w, 36.0);
    }

    #[test]
    fn the_system_buttons_follow_the_dragged_order() {
        use StatusItem::*;
        let all = Contents { net: true, sound: true, tray: 1, ..ENDS };
        let usual = layout_dock(48.0, 1536.0, false, all, BUTTON_W);
        let status_order = crate::config::resolved_status_order(&[Tray, Clock, Battery]);
        let mine = layout_dock(48.0, 1536.0, false, Contents { status_order, ..all }, BUTTON_W);
        assert_eq!(mine.len, usual.len);
        let along: Vec<_> = mine.sys_cells(&status_order).iter().map(|(s, _)| *s).collect();
        assert_eq!(along, [Clock, Battery, Network, Sound]);
        let (clock, battery, net) = (mine.clock.unwrap(), mine.battery.unwrap(), mine.net.unwrap());
        assert_eq!(clock.x, usual.net.unwrap().x);
        assert_eq!(battery.x, clock.x + clock.w);
        assert_eq!(net.x, battery.x + battery.w);
        // theHUB's room still comes after all of them.
        let hub = layout_dock(48.0, 1536.0, false, Contents { status_order, hub: 48.0, ..all }, BUTTON_W).hub.unwrap();
        assert_eq!(hub.x, mine.sound.unwrap().x + TRAY_W);
    }
}
