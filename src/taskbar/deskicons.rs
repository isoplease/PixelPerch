//! Where the icons on the desktop are: kept for each screen on request, and put
//! back when a screen that woke up late or in another size has pushed them
//! together. Only the dock's panel asks for it (`iconpanel.rs`), and no file is
//! moved: Explorer is told new places through its documented folder view.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::{ClientToScreen, DISPLAY_DEVICEW, EnumDisplayDevicesW, ScreenToClient};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree};
use windows::Win32::UI::Shell::Common::{ITEMIDLIST, STRRET};
use windows::Win32::UI::Shell::{FWF_AUTOARRANGE, FWF_SNAPTOGRID, IFolderView2, IShellFolder, SHGDN_FORPARSING, SHGetDesktopFolder, SVGIO_ALLVIEW, SVSI_POSITIONITEM, StrRetToStrW};
use windows::Win32::UI::WindowsAndMessaging::EDD_GET_DEVICE_INTERFACE_NAME;
use windows::core::{Interface, PWSTR, Result};

use crate::events::{AppEvent, EventSender};
use crate::layout::RectI;
use crate::{kept, log, monitors};

/// How long Explorer gets to move the icons before they are looked at again.
const SETTLE: Duration = Duration::from_millis(300);

/// One icon and where it is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spot {
    /// The file's path, or Windows' own name for This PC and the like.
    pub name: String,
    /// In a `Shot` from its screen's corner, else from the main screen's (px).
    pub x: i32,
    pub y: i32,
}

/// The icons of one screen, as the user kept them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shot {
    /// The screen's name (`screen_key`).
    screen: String,
    /// The room one icon took (px).
    pub cell: (i32, i32),
    pub icons: Vec<Spot>,
}

/// What the last step replaced.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum Undo {
    /// Where all icons were before some were put back.
    Moved(Vec<Spot>),
    /// What was kept for this screen before. `None` is no longer written: it
    /// took away the only places there were.
    Saved(String, Option<Shot>),
}

/// `data\desktop-icons.json`. It belongs to this PC and its screens, so it is
/// not in the backup.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    shots: Vec<Shot>,
    undo: Option<Undo>,
}

impl Kept {
    pub fn load() -> Kept {
        kept::load(&file())
    }

    fn shot(&self, screen: &str) -> Option<&Shot> {
        self.shots.iter().find(|s| s.screen == screen)
    }

    /// The same, taken out.
    pub fn take_shot(&mut self, screen: &str) -> Option<Shot> {
        let i = self.shots.iter().position(|s| s.screen == screen)?;
        Some(self.shots.swap_remove(i))
    }

    /// What can be taken back.
    pub fn undo(&self) -> Option<Back> {
        match self.undo {
            Some(Undo::Moved(_)) => Some(Back::Moved),
            Some(Undo::Saved(_, Some(_))) => Some(Back::Saved),
            _ => None,
        }
    }

    /// Keeps `new` in place of what was there for its screen, which can be had
    /// back. The first time there is nothing to go back to.
    fn put(&mut self, new: Shot) {
        let old = self.shot(&new.screen).cloned();
        if old.as_ref() == Some(&new) {
            return;
        }
        self.shots.retain(|s| s.screen != new.screen);
        self.undo = old.map(|o| Undo::Saved(new.screen.clone(), Some(o)));
        self.shots.push(new);
    }
}

/// What an undo would take back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Back {
    Moved,
    Saved,
}

/// What the panel can be asked for, with the screen it is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    PutBack(String),
    Save(String),
    Undo,
}

/// How a step ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Done {
    Saved,
    /// The icons were moved; so many of them couldn't be put where they belong.
    Moved(usize),
    Undone,
    /// The screen has no icons to keep.
    Empty,
    Failed,
}

/// One step at a time: they read and write the same file.
static BUSY: Mutex<()> = Mutex::new(());

fn file() -> PathBuf {
    crate::config::data_dir().join("desktop-icons.json")
}

/// A name for the screen `id` (`\\.\DISPLAY1`) that stays the same when
/// Windows numbers its screens anew: the monitor's own, with its connection.
pub fn screen_key(id: &str) -> String {
    let name = windows::core::HSTRING::from(id);
    let mut dev = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
    let found = unsafe { EnumDisplayDevicesW(&name, 0, &mut dev, EDD_GET_DEVICE_INTERFACE_NAME) }.as_bool();
    let end = dev.DeviceID.iter().position(|c| *c == 0).unwrap_or(dev.DeviceID.len());
    if found && end > 0 { String::from_utf16_lossy(&dev.DeviceID[..end]) } else { id.into() }
}

/// Runs `job` on a thread for the desktop's view. Not `net::spawn`: on one of its
/// threads COM won't ask that view for its window (0x8001010D), and the
/// main thread's kind is needed.
fn on_thread(job: impl FnOnce() + Send + 'static) {
    let spawned = std::thread::Builder::new().name("desktop icons".into()).spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        job();
    });
    if let Err(e) = spawned {
        log::debug(&format!("desktop icons thread failed: {e}"));
    }
}

/// Does `step` on a thread of its own and says how it went.
pub fn run(step: Step, tx: EventSender) {
    on_thread(move || {
        let _one = BUSY.lock();
        let done = take(&step).unwrap_or_else(|e| {
            log::debug(&format!("desktop icons: a step failed: {e}"));
            Done::Failed
        });
        tx.send(AppEvent::DesktopIcons(done));
    });
}

fn take(step: &Step) -> std::result::Result<Done, Box<dyn std::error::Error>> {
    let file = file();
    let mut k = Kept::load();
    let screens = screens();
    let screen = |key: &str| screens.iter().find(|s| s.key == key).ok_or("no such screen");
    match step {
        Step::Save(key) => {
            let desktop = Desktop::open()?;
            let shot = shot_of(&desktop.spots()?, screen(key)?, desktop.cell);
            // Kept, it would only offer to put nothing back.
            if shot.icons.is_empty() {
                return Ok(Done::Empty);
            }
            k.put(shot);
            kept::save(&file, &k)?;
            Ok(Done::Saved)
        }
        Step::PutBack(key) => {
            let homes = homes(k.shot(key).ok_or("nothing kept")?, screen(key)?);
            let desktop = Desktop::open()?;
            let now = desktop.spots()?;
            // With every icon in place there is nothing to undo, and what the
            // last step replaced stays.
            if !plan(&now, &homes, &screens, desktop.cell).is_empty() {
                k.undo = Some(Undo::Moved(now));
                // First, so the way back is there whatever happens next.
                kept::save(&file, &k)?;
            }
            Ok(Done::Moved(desktop.arrange(&homes, &screens)?))
        }
        Step::Undo => {
            let left = match k.undo.take() {
                Some(Undo::Moved(before)) => Desktop::open()?.arrange(&before, &screens)?,
                // The two change places, so no save is ever lost by it.
                Some(Undo::Saved(_, Some(before))) => {
                    k.put(before);
                    0
                }
                _ => 0,
            };
            kept::save(&file, &k)?;
            Ok(if left == 0 { Done::Undone } else { Done::Moved(left) })
        }
    }
}

/// The icons of `now` that are on `screen`, from its corner.
fn shot_of(now: &[Spot], screen: &Screen, cell: (i32, i32)) -> Shot {
    let r = screen.whole;
    let icons = now.iter().filter(|s| on(&r, (s.x, s.y), cell)).map(|s| Spot { name: s.name.clone(), x: s.x - r.left, y: s.y - r.top }).collect();
    Shot { screen: screen.key.clone(), cell, icons }
}

/// Where the icons of `shot` belong, with its screen where it is now.
fn homes(shot: &Shot, screen: &Screen) -> Vec<Spot> {
    shot.icons.iter().map(|s| Spot { name: s.name.clone(), x: s.x + screen.whole.left, y: s.y + screen.whole.top }).collect()
}

/// A screen, and the part of it that no bar covers.
struct Screen {
    key: String,
    whole: RectI,
    work: RectI,
}

fn screens() -> Vec<Screen> {
    monitors::enumerate().iter().map(|m| Screen { key: screen_key(&m.id), whole: m.rect, work: monitors::work_area(m.rect).unwrap_or(m.rect) }).collect()
}

/// Whether an icon at `at` is on `r`: its middle is.
fn on(r: &RectI, at: (i32, i32), cell: (i32, i32)) -> bool {
    let (x, y) = (at.0 + cell.0 / 2, at.1 + cell.1 / 2);
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

/// Whether two icons lie on each other. Neighbours may be a little closer
/// than a cell when they don't stand on Windows' grid.
fn clash(a: (i32, i32), b: (i32, i32), cell: (i32, i32)) -> bool {
    (a.0 - b.0).abs() * 4 < cell.0 * 3 && (a.1 - b.1).abs() * 4 < cell.1 * 3
}

/// Which icons of `now` go where so that they stand as in `kept`. Icons that
/// weren't there then stay, unless one that comes back needs the place; and so
/// does one whose screen is gone.
fn plan(now: &[Spot], kept: &[Spot], screens: &[Screen], cell: (i32, i32)) -> Vec<(usize, i32, i32)> {
    let cell = (cell.0.max(1), cell.1.max(1));
    let homes: Vec<Option<(i32, i32)>> = now
        .iter()
        .map(|s| {
            let home = kept.iter().find(|k| k.name == s.name)?;
            screens.iter().any(|m| on(&m.whole, (home.x, home.y), cell)).then_some((home.x, home.y))
        })
        .collect();
    let mut taken: Vec<(i32, i32)> = homes.iter().flatten().copied().collect();
    let back = taken.len();
    // All that stay count first, so that one that makes way goes to none of them.
    let stays = |i: usize| !taken[..back].iter().any(|t| clash(*t, (now[i].x, now[i].y), cell));
    let strangers: Vec<(usize, bool)> = (0..now.len()).filter(|i| homes[*i].is_none()).map(|i| (i, stays(i))).collect();
    taken.extend(strangers.iter().filter(|(_, stays)| *stays).map(|(i, _)| (now[*i].x, now[*i].y)));

    let mut moves: Vec<(usize, i32, i32)> = Vec::new();
    for (i, home) in homes.iter().enumerate() {
        if let Some((x, y)) = home.filter(|h| *h != (now[i].x, now[i].y)) {
            moves.push((i, x, y));
        }
    }
    for (i, _) in strangers.iter().filter(|(_, stays)| !stays) {
        if let Some((x, y)) = free_near((now[*i].x, now[*i].y), &taken, screens, cell) {
            taken.push((x, y));
            moves.push((*i, x, y));
        }
    }
    moves
}

/// The nearest free cell to `at` on its screen, counted in cells from `at`.
fn free_near(at: (i32, i32), taken: &[(i32, i32)], screens: &[Screen], cell: (i32, i32)) -> Option<(i32, i32)> {
    let work = screens.iter().find(|m| on(&m.whole, at, cell))?.work;
    let columns = (work.left - at.0) / cell.0..=(work.right - cell.0 - at.0).div_euclid(cell.0);
    let rows = (work.top - at.1) / cell.1..=(work.bottom - cell.1 - at.1).div_euclid(cell.1);
    columns
        .flat_map(|c| rows.clone().map(move |r| (c, r)))
        .map(|(c, r)| (at.0 + c * cell.0, at.1 + r * cell.1))
        .filter(|p| !taken.iter().any(|t| clash(*t, *p, cell)))
        .min_by_key(|p| i64::from(p.0 - at.0).pow(2) + i64::from(p.1 - at.1).pow(2))
}

/// An item's id as Explorer gave it, freed with it.
struct Id(*mut ITEMIDLIST);

impl Drop for Id {
    fn drop(&mut self) {
        unsafe { CoTaskMemFree(Some(self.0 as *const _)) }
    }
}

/// Explorer's view of the desktop.
struct Desktop {
    view: IFolderView2,
    hwnd: HWND,
    names: IShellFolder,
    /// The room one icon takes with its name.
    cell: (i32, i32),
}

impl Desktop {
    fn open() -> Result<Desktop> {
        unsafe {
            let shown = crate::preview::selection::desktop()?.QueryActiveShellView()?;
            let view: IFolderView2 = shown.cast()?;
            let mut cell = POINT::default();
            view.GetSpacing(&mut cell)?;
            Ok(Desktop { view, hwnd: shown.GetWindow()?, names: SHGetDesktopFolder()?, cell: (cell.x, cell.y) })
        }
    }

    fn items(&self) -> Result<Vec<(Id, Spot)>> {
        unsafe {
            let count = self.view.ItemCount(SVGIO_ALLVIEW)?;
            let mut v = Vec::with_capacity(count.max(0) as usize);
            for i in 0..count {
                // One that has just been deleted is left out.
                let Ok(id) = self.view.Item(i).map(Id) else { continue };
                let (Ok(name), Ok(mut p)) = (self.name(&id), self.view.GetItemPosition(id.0)) else { continue };
                // From the view's corner, which moves when a screen is added
                // to the left; the main screen's corner doesn't.
                let _ = ClientToScreen(self.hwnd, &mut p);
                v.push((id, Spot { name, x: p.x, y: p.y }));
            }
            Ok(v)
        }
    }

    fn spots(&self) -> Result<Vec<Spot>> {
        Ok(self.items()?.into_iter().map(|(_, s)| s).collect())
    }

    fn name(&self, id: &Id) -> Result<String> {
        unsafe {
            let mut raw = STRRET::default();
            self.names.GetDisplayNameOf(id.0, SHGDN_FORPARSING, &mut raw)?;
            let mut text = PWSTR::null();
            StrRetToStrW(&mut raw, Some(id.0), &mut text)?;
            let name = text.to_string();
            CoTaskMemFree(Some(text.0 as *const _));
            Ok(name?)
        }
    }

    /// Moves the icons to where they are in `kept`. Says how many aren't there
    /// afterwards, of those that still exist.
    fn arrange(&self, kept: &[Spot], screens: &[Screen]) -> Result<usize> {
        let (auto, grid) = (FWF_AUTOARRANGE.0 as u32, FWF_SNAPTOGRID.0 as u32);
        let mut items = self.items()?;
        let mut moves = self.plan(&items, kept, screens);
        // Explorer now and then puts one aside; the second time it has room.
        for _ in 0..2 {
            if moves.is_empty() {
                break;
            }
            unsafe {
                // On the grid an icon is pushed aside by the one still in its
                // place, so the grid is off while they move. Lined up by
                // Windows itself (auto arrange) they can't be moved at all.
                let was = self.view.GetCurrentFolderFlags()?;
                self.view.SetCurrentFolderFlags(auto | grid, 0)?;
                let moved = self.place(&items, &moves);
                if was & grid != 0 {
                    self.view.SetCurrentFolderFlags(grid, grid)?;
                }
                moved?;
            }
            std::thread::sleep(SETTLE);
            items = self.items()?;
            moves = self.plan(&items, kept, screens);
        }
        // A little off is only the grid's doing.
        let off = |(i, x, y): &&(usize, i32, i32)| !clash((items[*i].1.x, items[*i].1.y), (*x, *y), self.cell);
        // Those kept beyond the screen's edge, as it is now, count too.
        let beyond = |s: &Spot| kept.iter().any(|k| k.name == s.name && !screens.iter().any(|m| on(&m.whole, (k.x, k.y), self.cell)));
        Ok(moves.iter().filter(off).count() + items.iter().filter(|(_, s)| beyond(s)).count())
    }

    fn plan(&self, items: &[(Id, Spot)], kept: &[Spot], screens: &[Screen]) -> Vec<(usize, i32, i32)> {
        let now: Vec<Spot> = items.iter().map(|(_, s)| s.clone()).collect();
        plan(&now, kept, screens, self.cell)
    }

    fn place(&self, items: &[(Id, Spot)], moves: &[(usize, i32, i32)]) -> Result<()> {
        let ids: Vec<*const ITEMIDLIST> = moves.iter().map(|(i, ..)| items[*i].0.0 as *const _).collect();
        let points: Vec<POINT> = moves
            .iter()
            .map(|&(_, x, y)| {
                let mut p = POINT { x, y };
                unsafe {
                    let _ = ScreenToClient(self.hwnd, &mut p);
                }
                p
            })
            .collect();
        unsafe { self.view.SelectAndPositionItems(ids.len() as u32, ids.as_ptr(), Some(points.as_ptr()), SVSI_POSITIONITEM.0 as u32) }
    }
}

/// Made-up icons along the left edge and in the far corner.
#[cfg(test)]
pub fn sample(screen: &str, (w, h): (i32, i32)) -> Shot {
    let mut icons: Vec<Spot> = (0..34).map(|i| Spot { name: i.to_string(), x: i / 10 * 75, y: i % 10 * 98 }).collect();
    icons.extend((0..7).map(|i| Spot { name: format!("far {i}"), x: w - 75 * (1 + i % 3), y: h - 200 - 98 * (i / 3) }));
    Shot { screen: screen.into(), cell: (75, 98), icons }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CELL: (i32, i32) = (75, 98);

    fn spot(name: &str, x: i32, y: i32) -> Spot {
        Spot { name: name.into(), x, y }
    }

    fn screen(left: i32, w: i32, h: i32) -> Screen {
        let whole = RectI { left, top: 0, right: left + w, bottom: h };
        Screen { key: format!("at {left}"), work: RectI { bottom: h - 48, ..whole }, whole }
    }

    /// `now` after the moves.
    fn after(now: &[Spot], kept: &[Spot], screens: &[Screen]) -> Vec<Spot> {
        let mut v = now.to_vec();
        for (i, x, y) in plan(now, kept, screens, CELL) {
            (v[i].x, v[i].y) = (x, y);
        }
        v
    }

    #[test]
    fn scattered_icons_go_back_and_those_in_place_are_left_alone() {
        let kept = [spot("a", 0, 0), spot("b", 2400, 980), spot("gone", 75, 0)];
        let now = [spot("b", 1800, 882), spot("a", 0, 0)];
        assert_eq!(plan(&now, &kept, &[screen(0, 2560, 1440)], CELL), [(0, 2400, 980)]);
    }

    #[test]
    fn two_icons_can_change_places() {
        let kept = [spot("a", 0, 0), spot("b", 75, 0)];
        let now = [spot("a", 75, 0), spot("b", 0, 0)];
        assert_eq!(after(&now, &kept, &[screen(0, 2560, 1440)]), kept);
    }

    #[test]
    fn a_new_icon_stays_unless_an_old_one_needs_its_place() {
        let kept = [spot("a", 0, 0), spot("b", 0, 98)];
        let far = [spot("a", 600, 0), spot("b", 0, 98), spot("new", 300, 0)];
        assert_eq!(after(&far, &kept, &[screen(0, 2560, 1440)])[2], spot("new", 300, 0));
        // "new" is where "a" belongs, and "other" beside it.
        let now = [spot("a", 600, 0), spot("b", 0, 98), spot("new", 0, 0), spot("other", 75, 0)];
        let then = after(&now, &kept, &[screen(0, 2560, 1440)]);
        assert_eq!((&then[0], &then[3]), (&kept[0], &now[3]));
        for (i, s) in then.iter().enumerate() {
            assert!(then[i + 1..].iter().all(|o| !clash((s.x, s.y), (o.x, o.y), CELL)), "{then:?}");
            assert!(s.x >= 0 && s.y >= 0);
        }
    }

    #[test]
    fn an_icon_never_goes_to_a_screen_that_is_gone() {
        let kept = [spot("a", -500, 98), spot("b", 98, 98)];
        let now = [spot("a", 0, 0), spot("b", 0, 98)];
        assert_eq!(after(&now, &kept, &[screen(0, 2560, 1440)]), [spot("a", 0, 0), spot("b", 98, 98)]);
        assert_eq!(after(&now, &kept, &[screen(0, 2560, 1440), screen(-1920, 1920, 1080)]), kept);
    }

    #[test]
    fn on_a_full_screen_a_new_icon_stays_where_it_is() {
        let full = [Screen { key: String::new(), whole: RectI { left: 0, top: 0, right: 80, bottom: 100 }, work: RectI { left: 0, top: 0, right: 80, bottom: 100 } }];
        let now = [spot("a", 10, 0), spot("new", 0, 0)];
        assert_eq!(after(&now, &[spot("a", 0, 0)], &full)[1], now[1]);
    }

    #[test]
    fn each_screen_keeps_its_own_icons_wherever_it_is() {
        // The second screen stands to the left of the main one.
        let (main, left) = (screen(0, 2560, 1440), screen(-1920, 1920, 1080));
        let now = [spot("a", 75, 98), spot("b", -1845, 0)];
        let (one, two) = (shot_of(&now, &main, CELL), shot_of(&now, &left, CELL));
        assert_eq!((one.icons, &two.icons), (vec![spot("a", 75, 98)], &vec![spot("b", 75, 0)]));
        // Then to the right.
        assert_eq!(homes(&two, &screen(2560, 1920, 1080)), [spot("b", 2635, 0)]);
    }

    #[test]
    fn one_screens_icons_come_back_and_the_others_stay() {
        let screens = [screen(0, 2560, 1440), screen(2560, 1920, 1080)];
        let shot = shot_of(&[spot("b", 2560, 0)], &screens[1], CELL);
        // Both were pushed onto the main screen.
        let now = [spot("a", 0, 0), spot("b", 0, 98)];
        assert_eq!(after(&now, &homes(&shot, &screens[1]), &screens), [spot("a", 0, 0), spot("b", 2560, 0)]);
    }

    #[test]
    fn saving_a_scattered_desktop_by_mistake_can_be_undone() {
        let shot = |x| Shot { screen: "one".into(), cell: CELL, icons: vec![spot("a", x, 0)] };
        let mut k = Kept::default();
        k.put(shot(0));
        assert_eq!(k.undo(), None, "an undo right after the first save would only lose it");
        k.put(Shot { screen: "two".into(), ..shot(5) });
        assert_eq!(k.undo(), None);
        k.put(shot(900));
        assert_eq!((k.shots.len(), k.shot("one")), (2, Some(&shot(900))));
        assert_eq!(k.undo, Some(Undo::Saved("one".into(), Some(shot(0)))));
        // Clicking Save once more doesn't lose the good ones.
        k.put(shot(900));
        assert_eq!(k.undo, Some(Undo::Saved("one".into(), Some(shot(0)))));
    }

    /// Reads the desktop step by step, changes nothing and names no icon: says
    /// which question Explorer doesn't answer.
    #[test]
    #[ignore]
    fn live_desktop_is_read() {
        use windows::Win32::System::Com::COINIT_MULTITHREADED;
        use windows::Win32::UI::Shell::IFolderView;
        fn said<T>(what: &str, r: Result<T>) -> Option<T> {
            match &r {
                Ok(_) => println!("  {what}: ok"),
                Err(e) => println!("  {what}: FAILED {:?} {}", e.code(), e.message()),
            }
            r.ok()
        }
        let read = || unsafe {
            let browser = said("the desktop's browser", crate::preview::selection::desktop())?;
            let shown = said("its view", browser.QueryActiveShellView())?;
            let hwnd = said("the view's window", shown.GetWindow());
            let plain: IFolderView = said("IFolderView", shown.cast())?;
            let newer: Option<IFolderView2> = said("IFolderView2", shown.cast());
            let mut cell = POINT::default();
            if said("the spacing", plain.GetSpacing(&mut cell)).is_some() {
                println!("  spacing {cell:?}");
            }
            if let Some(v) = newer.as_ref().and_then(|v| said("the flags", v.GetCurrentFolderFlags())) {
                println!("  flags {v:#x}");
            }
            let names: IShellFolder = said("the desktop's folder", SHGetDesktopFolder())?;
            let count = said("how many", plain.ItemCount(SVGIO_ALLVIEW))?;
            println!("  {count} icons");
            let mut failed: Vec<(&str, i32)> = Vec::new();
            for i in 0..count {
                let id = match plain.Item(i) {
                    Ok(id) => Id(id),
                    Err(e) => {
                        failed.push(("item", e.code().0));
                        continue;
                    }
                };
                match plain.GetItemPosition(id.0) {
                    Ok(p) if i < 3 => println!("  one at {p:?}"),
                    Ok(_) => {}
                    Err(e) => failed.push(("position", e.code().0)),
                }
                let mut raw = STRRET::default();
                if let Err(e) = names.GetDisplayNameOf(id.0, SHGDN_FORPARSING, &mut raw) {
                    failed.push(("name", e.code().0));
                }
            }
            failed.sort();
            failed.chunk_by(|a, b| a == b).for_each(|c| println!("  {} of them: no {} ({:#x})", c.len(), c[0].0, c[0].1));
            println!("  has a window: {}", hwnd.is_some());
            Some(())
        };
        for (name, model) in [("as the app does", COINIT_APARTMENTTHREADED), ("on a thread of net::spawn", COINIT_MULTITHREADED)] {
            std::thread::scope(|t| {
                t.spawn(|| {
                    println!("{name}:");
                    let _ = unsafe { CoInitializeEx(None, model) };
                    let _ = read();
                    match Desktop::open().and_then(|d| Ok((d.cell, d.spots()?))) {
                        Ok((cell, all)) => {
                            let screens = screens();
                            println!("  together: {} icons, {} screens", all.len(), screens.len());
                            for s in screens {
                                println!("  screen {:?}: {} icons", s.whole, shot_of(&all, &s, cell).icons.len());
                            }
                        }
                        Err(e) => println!("  together: FAILED {:?}", e.code()),
                    }
                });
            });
        }
    }

    /// Puts two small files of its own on the desktop, saves, lets them change
    /// places, puts them back as the panel does, and takes them away again. The other icons must stay where they are.
    #[test]
    #[ignore]
    fn live_two_icons_change_places() {
        use windows::Win32::UI::Shell::{FOLDERID_Desktop, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
        struct Files([PathBuf; 2]);
        impl Drop for Files {
            fn drop(&mut self) {
                self.0.iter().for_each(|f| drop(std::fs::remove_file(f)));
            }
        }
        let (tx, rx) = std::sync::mpsc::channel();
        on_thread(move || {
            let folder = unsafe { SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None) }.expect("the desktop's folder");
            let folder = PathBuf::from(unsafe { folder.to_string() }.expect("its path"));
            let files = Files(["1", "2"].map(|n| folder.join(format!("pixelperch-test-{n}.txt"))));
            for f in &files.0 {
                assert!(!f.exists());
                std::fs::write(f, "").expect("a file");
            }
            let d = Desktop::open().expect("the desktop");
            let at = |all: &[Spot]| files.0.each_ref().map(|f| all.iter().position(|s| f.as_os_str() == s.name.as_str()));
            // Explorer shows new files a moment later.
            let was = (0..20)
                .find_map(|_| {
                    std::thread::sleep(SETTLE);
                    d.spots().ok().filter(|all| at(all).iter().all(Option::is_some))
                })
                .expect("the new icons");
            let [Some(a), Some(b)] = at(&was) else { unreachable!() };
            // Kept as the panel does it, before they move.
            let on_it = screens().into_iter().find(|s| on(&s.whole, (was[a].x, was[a].y), d.cell)).expect("its screen").key;
            assert_eq!(take(&Step::Save(on_it.clone())).expect("saving"), Done::Saved);
            let mut turned = was.clone();
            (turned[a].x, turned[a].y, turned[b].x, turned[b].y) = (was[b].x, was[b].y, was[a].x, was[a].y);
            let left = d.arrange(&turned, &screens()).expect("moving");
            let now = d.spots().expect("the icons");
            let right = |all: &[Spot]| turned.iter().filter(|t| all.contains(t)).count();
            println!("{} icons, {} where they belong, {left} left over", was.len(), right(&now));
            let moved = right(&now) == was.len() && left == 0;
            let done = take(&Step::PutBack(on_it)).expect("putting back");
            let back = d.spots().expect("the icons");
            println!("put back: {done:?}, {} where they were", was.iter().filter(|s| back.contains(s)).count());
            let well = moved && done == Done::Moved(0) && was.iter().all(|s| back.contains(s));
            let _ = std::fs::remove_file(file());
            drop(files);
            tx.send(well).unwrap();
        });
        assert_eq!(rx.recv(), Ok(true));
    }
}
