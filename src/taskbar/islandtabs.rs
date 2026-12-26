//! The island's tabs that were moved to the dock (`[taskbar] tabs`): their
//! icons on the main screen's dock, and the "+" before them. The "+" is what
//! the group is dragged by, to the start, the middle or the end of the dock; a
//! click on it adds more. A click on a tab's icon opens the tab beside it: that
//! is the island's own window, which `App` moves there and back.

use super::bar::BarHit;
use super::buttons::{MenuCmd, MenuItem};
use super::flyout::{self, MenuOf};
use super::geometry::Side;
use super::{Deferred, Host, enter, run};
use crate::config::{Config, TabsAt};
use crate::events::AppEvent;
use crate::i18n::tr;
use crate::layout::RectI;
use crate::log;
use crate::monitors::MonitorInfo;
use crate::panels::{PanelId, panel_order, reordered};
use crate::settings::edit::{save_key, toml_array};

const GLYPH_BACK: char = '\u{E72B}';

/// What `App` tells the dock of these tabs.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Marks {
    /// The one open beside its icon now.
    pub open: Option<PanelId>,
    /// Those with something new: a count, or only that there is.
    pub news: Vec<(PanelId, Option<String>)>,
}

/// One tab's icon, as it is drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct TabCell {
    pub id: PanelId,
    pub open: bool,
    pub news: Option<Option<String>>,
}

/// The tabs on a dock, and where on it.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub cells: Vec<TabCell>,
    pub at: TabsAt,
}

/// Where a tab's icon is, for the window that opens beside it.
#[derive(Clone, Debug)]
pub struct DockSpot {
    pub monitor: MonitorInfo,
    /// The icon on screen, as thick as the dock (px).
    pub anchor: RectI,
    pub side: Side,
}

pub fn set_marks(m: Marks) {
    run(Deferred::Marks(m));
}

/// Where the icon of tab `id` is now; `None` without a dock that has it.
pub fn spot(id: PanelId) -> Option<DockSpot> {
    enter(|slot| slot.as_mut()?.tab_spot(id)).flatten()
}

/// Which place the pointer asks for, `pos` along a dock `len` long.
fn place_at(pos: f32, len: f32) -> TabsAt {
    match pos / len.max(1.0) {
        p if p < 1.0 / 3.0 => TabsAt::Start,
        p if p < 2.0 / 3.0 => TabsAt::Middle,
        _ => TabsAt::End,
    }
}

fn place_name(at: TabsAt) -> &'static str {
    match at {
        TabsAt::Start => k!("At the start"),
        TabsAt::Middle => k!("In the middle"),
        TabsAt::End => k!("At the end"),
    }
}

/// The tabs that could still be put on the dock, in the usual order.
fn others(there: &[PanelId]) -> Vec<PanelId> {
    panel_order(&Config::default().panels).into_iter().filter(|id| !there.contains(id)).collect()
}

/// A tab that takes files dropped on its icon.
pub(super) fn takes_files(id: PanelId) -> bool {
    matches!(id, PanelId::Shelf | PanelId::Tools)
}

impl Host {
    /// Whether dock `i` is the one with the island's tabs: there is one island,
    /// so there is one place for them too.
    pub(super) fn has_tabs(&self, i: usize) -> bool {
        self.main_bar() == Some(i) && !self.cfg.island_tabs().is_empty()
    }

    pub(super) fn tabs_shown(&self, i: usize) -> Option<Shown> {
        if !self.has_tabs(i) {
            return None;
        }
        let news = |id| self.marks.news.iter().find(|(t, _)| *t == id).map(|(_, n)| n.clone());
        let cells = self.cfg.island_tabs().into_iter().map(|id| TabCell { id, open: self.marks.open == Some(id), news: news(id) }).collect();
        Some(Shown { cells, at: self.cfg.tabs_at })
    }

    pub(super) fn tab_at(&self, k: usize) -> Option<PanelId> {
        self.cfg.island_tabs().get(k).copied()
    }

    pub(super) fn click_tab(&self, k: usize) {
        if let Some(id) = self.tab_at(k) {
            self.tx.send(AppEvent::DockTab { id, toggle: true });
        }
    }

    fn tab_spot(&mut self, id: PanelId) -> Option<DockSpot> {
        let i = self.main_bar()?;
        let k = self.cfg.island_tabs().iter().position(|t| *t == id)?;
        // A tucked dock comes out with it.
        self.call_out(i);
        let b = &self.bars[i];
        // On a dock too short for them there are no icons: beside its middle.
        let anchor = b.on_dock(BarHit::Tab(k)).or_else(|| b.resting())?;
        Some(DockSpot { monitor: b.monitor.clone(), anchor, side: self.side })
    }

    /// Whether a tab is open beside dock `i`, which then stays out.
    pub(super) fn tab_is_open(&self, i: usize) -> bool {
        self.marks.open.is_some() && self.has_tabs(i)
    }

    pub(super) fn tab_tip(&self, k: usize) -> String {
        match self.tab_at(k) {
            // It is there to be seen.
            Some(id) if self.marks.open != Some(id) => tr(id.title()).into(),
            _ => String::new(),
        }
    }

    /// The menu of tab `k`, or of the "+": more tabs, and where they all are.
    pub(super) fn tabs_menu(&mut self, i: usize, k: Option<usize>) {
        let there = self.cfg.island_tabs();
        let id = k.and_then(|k| there.get(k).copied());
        let mut items = Vec::new();
        match id {
            Some(id) => items.push(MenuItem::item(tr("Move back to the island").into(), Some(GLYPH_BACK), None, false, MenuCmd::Tab(id, false))),
            None => {
                let more = others(&there);
                if !more.is_empty() {
                    items.push(MenuItem::header(tr("Add to the dock").into()));
                }
                items.extend(more.into_iter().map(|id| MenuItem::item(tr(id.title()).into(), Some(id.glyph()), None, false, MenuCmd::Tab(id, true))));
            }
        }
        if !items.is_empty() {
            items.push(MenuItem::separator());
        }
        items.push(MenuItem::header(tr("Place on the dock").into()));
        items.extend(TabsAt::ALL.map(|at| MenuItem::item(tr(place_name(at)).into(), None, None, at == self.cfg.tabs_at, MenuCmd::TabsAt(at))));
        let part = k.map_or(BarHit::Tabs, BarHit::Tab);
        let anchor = self.bars[i].part_on_screen(part);
        self.toggle_menu(i, MenuOf::Tabs(id), items, anchor, flyout::MENU_W);
    }

    /// Moves a tab to the dock, or back to the island.
    pub(super) fn move_tab(&mut self, id: PanelId, on: bool) {
        self.cfg.tabs = self.cfg.tabs_with(id.config_name(), on);
        match save_key("taskbar", "tabs", &toml_array(&self.cfg.tabs)) {
            // It may be switched off on the island, where it is to be now.
            Ok(cfg) if !on && !panel_order(&cfg.panels).contains(&id) => {
                let mut panels = cfg.panels;
                panels.push(id.config_name().into());
                if let Err(e) = save_key("", "panels", &toml_array(&panels)) {
                    log::debug(&format!("taskbar: {e}"));
                }
            }
            Ok(_) => {}
            Err(e) => log::debug(&format!("taskbar: {e}")),
        }
        self.redraw_all();
    }

    pub(super) fn place_tabs(&mut self, at: TabsAt) {
        self.cfg.tabs_at = at;
        self.save_tabs_place();
        self.redraw_all();
    }

    pub(super) fn save_tabs_place(&self) {
        self.save("tabs_at", &format!("\"{}\"", self.cfg.tabs_at.name()));
    }

    pub(super) fn save_tabs(&self) {
        self.save("tabs", &toml_array(&self.cfg.tabs));
    }

    /// The "+" is dragged, `pos` px along the screen: all of them go with it.
    pub(super) fn drag_tabs_to(&mut self, i: usize, pos: i32) {
        let Some(r) = self.bars[i].resting() else { return };
        let (from, len) = if self.side.is_vertical() { (r.top, r.height()) } else { (r.left, r.width()) };
        let at = place_at((pos - from) as f32, len as f32);
        if at == self.cfg.tabs_at {
            return;
        }
        self.cfg.tabs_at = at;
        self.redraw_all();
        self.set_hover(i, Some(BarHit::Tabs));
    }

    /// One of them is dragged past another; `pos` in DIP along the dock.
    pub(super) fn drag_tab_to(&mut self, i: usize, id: PanelId, pos: f32) {
        let there = self.cfg.island_tabs();
        let Some(from) = there.iter().position(|t| *t == id) else { return };
        let Some(to) = super::drag::slot_at(&self.bars[i].parts.tabs, pos, self.side.is_vertical()) else { return };
        if from == to {
            return;
        }
        self.cfg.tabs = reordered(&self.cfg.tabs, &super::drag::moved(&there, from, to));
        self.redraw_all();
        self.set_hover(i, Some(BarHit::Tab(to)));
    }

    /// `App` says what is open or new.
    pub(super) fn take_marks(&mut self, m: Marks) {
        if m == self.marks {
            return;
        }
        let closed = self.marks.open.is_some() && m.open.is_none();
        self.marks = m;
        self.tip.hide();
        self.redraw_all();
        if closed {
            self.refresh_hiding();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plus_puts_them_where_it_is_dragged() {
        assert_eq!([-20.0, 0.0, 300.0].map(|p| place_at(p, 1000.0)), [TabsAt::Start; 3]);
        assert_eq!([340.0, 600.0].map(|p| place_at(p, 1000.0)), [TabsAt::Middle; 2]);
        assert_eq!([700.0, 1000.0, 1400.0].map(|p| place_at(p, 1000.0)), [TabsAt::End; 3]);
    }

    #[test]
    fn the_plus_offers_the_tabs_that_are_not_there_yet() {
        let all = others(&[]);
        assert_eq!(all.len(), panel_order(&Config::default().panels).len());
        let left = others(&[PanelId::Shelf, PanelId::Notes]);
        assert_eq!(left.len(), all.len() - 2);
        assert!(!left.contains(&PanelId::Shelf) && left.contains(&PanelId::Clipboard));
        assert!(others(&all).is_empty());
    }
}
