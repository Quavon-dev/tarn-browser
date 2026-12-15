// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::PathBuf;

use browser_core::layout::TabPlacement;
use nsh_core::prelude::*;
use store::{Id, Store};
use tarn_nsh_shared::appearance::{Host, Layout, appearance};

use super::{Ui, read};
use crate::controls::{self, choices, label, segmented, small};
use browser_core::prefs::Switch;
use browser_core::settings::{DESIGN_NOTE, FAVORITES_NOTE, GROUPS_NOTE, PREVIEWS_NOTE, UNREAD_NOTE};
use tarn_nsh_shared::controls::note_more;

#[derive(Clone, Copy)]
struct Looks(Ui);

impl Host for Looks {
    type Transport = crate::fetch::Soup;
    fn transport() -> crate::fetch::Soup {
        crate::fetch::Soup::new()
    }
    fn catalog_dir(self) -> PathBuf {
        crate::browser::themes::catalog_dir()
    }
    fn save_dir(self) -> Option<PathBuf> {
        Some(crate::webview::session::downloads_dir())
    }
    fn with_store<R>(self, f: impl FnOnce(&Store) -> R) -> R {
        f(&super::core().disk)
    }
    fn changed(self) {
        super::themes_changed();
    }
    fn profile(self) -> Option<(Id, String)> {
        read(self.0, |b| {
            let space = b.model.current_space().filter(|s| !s.private)?;
            Some((space.space.profile_id, b.core.disk.profile(space.space.profile_id).ok()?.name))
        })
        .flatten()
    }
    fn safe(self) -> bool {
        read(self.0, |b| b.themes.safe).unwrap_or_default()
    }
    fn notice(self) -> Option<String> {
        read(self.0, |b| b.themes.active.notice.clone()).flatten()
    }
    fn system_light(self) -> bool {
        !dark()
    }
    fn set_logo(self, original: bool) {
        super::set_pref(browser_core::prefs::ORIGINAL_LOGO, original);
    }
    fn open_link(self, url: &'static str) {
        self.0.panel.set(super::Panel::None);
        super::act(self.0, |b| {
            b.new_tab(url);
        });
    }
    fn store_link_allowed(self, tab: browser_core::tabs::TabKey, store_url: &str) -> bool {
        read(self.0, |b| b.store_link_allowed(tab, store_url)) == Some(true)
    }
    fn themes_dir(self) -> PathBuf {
        crate::data::root().join("themes")
    }
    fn desktop(self) -> bool {
        true
    }
    fn accent(self) -> bool {
        true
    }
    fn motion(self) -> bool {
        true
    }
    fn backing(self) -> browser_core::theme::Backing {
        crate::browser::themes::desktop_backing()
    }
    fn layout(self) -> Option<Layout> {
        Some(layout(self.0))
    }
}

pub(super) fn store_link(ui: Ui, key: browser_core::tabs::TabKey, id: &str) {
    match tarn_nsh_shared::appearance::store_link(Looks(ui), key, id) {
        Ok(()) => super::open_settings(ui, tarn_nsh_shared::panes::Pane::Appearance),
        Err(why) => super::act(ui, |b| b.notice = Some(super::Notice::Message(why))),
    }
}

pub(super) fn pane(ui: Ui) -> AnyElement {
    appearance(Looks(ui), ui.settings_folds)
}

fn choice(title: &str, about: impl Into<String>, more: Option<&str>, control: View) -> View {
    view().flex_col().gap_2().px_3().py_2().child(label(title.to_owned())).child(about_note(about.into(), more)).child(control)
}

fn toggle(switch: Switch, name: &str, about: &str, more: Option<&str>) -> View {
    let on = switch.on(&super::core().disk);
    view()
        .flex_col()
        .pb_2()
        .child(controls::switch(on, name, move || super::set_pref(switch, !on)))
        .child(view().px_3().child(about_note(about.to_owned(), more)))
}

/// The sidebar calendar's switch for the window's profile, where the session has a calendar
/// store, outside a private space and a burner tab.
fn calendar_row(ui: Ui) -> View {
    let available = (crate::calendar::SOURCE_EDS.access)() != browser_core::calendar::Access::Unavailable;
    let profile = read(ui, |b| b.model.profile().filter(|(private, _)| !private && !b.model.burner_shown()).map(|(_, id)| id)).flatten().filter(|_| available);
    let Some(profile) = profile else { return view() };
    let saved = move || super::core().disk.calendar_on(profile).unwrap_or(false);
    let on = signal(saved());
    view()
        .flex_col()
        .pb_2()
        .child(tarn_nsh_shared::controls::switch_row(
            browser_core::calendar::LABEL,
            move || on.get(),
            move || {
                super::set_calendar(ui, !on.get_untracked());
                on.set(saved());
            },
        ))
        .child(view().px_3().child(about_note(browser_core::calendar::NOTE.to_owned(), None)))
}

fn about_note(about: String, more: Option<&str>) -> AnyElement {
    match more {
        Some(more) => note_more(about, more.to_owned()).into_element(),
        None => small(about).into_element(),
    }
}

fn layout(ui: Ui) -> Layout {
    use browser_core::prefs::{
        COMPACT_TOOLBAR, DIM_SLEEPING, FAVORITES_EVERYWHERE, HOVER_CARDS, PAGE_PREVIEWS, PULL_REQUEST_GROUP, SIDEBAR_BOOKMARKS, SIDEBAR_CARDS, SIDEBAR_CHATS,
        SIDEBAR_TOOLBAR, SMALL_TILES, TileShape, UNREAD_DOTS, WIDE_TILES,
    };
    let (auto_hide, placement) = read(ui, |b| (b.auto_hide_sidebar(), b.tab_placement)).unwrap_or_default();
    let on = move |s: Switch| read(ui, |b| b.pref(s)).unwrap_or(s.default);
    let toolbar = if on(SIDEBAR_TOOLBAR) { 0 } else { 1 + on(COMPACT_TOOLBAR) as usize };
    let previews = if !on(HOVER_CARDS) {
        2
    } else if on(PAGE_PREVIEWS) {
        0
    } else {
        1
    };
    let set = |switch| move |value: bool| super::set_pref(switch, value);
    let options = |names: &[&str]| names.iter().enumerate().map(|(ix, n)| (ix, (*n).to_owned())).collect::<Vec<_>>();
    let shortcut = super::shortcut_of(ui, crate::shortcuts::Action::ToggleSidebar).map(|k| format!(" ({k})")).unwrap_or_default();
    Layout {
        lead: vec![
            choice(
                "Design",
                DESIGN_NOTE.0,
                Some(DESIGN_NOTE.1),
                segmented("toolbar", options(&["Sidebar", "Classic", "Compact"]), toolbar, move |ix| {
                    super::set_pref(SIDEBAR_TOOLBAR, ix == 0);
                    if ix > 0 {
                        super::set_pref(COMPACT_TOOLBAR, ix == 2);
                    }
                }),
            ),
            choice(
                "Tabs",
                "In the sidebar, in a strip across the top, or behind a gestures bar under the page, the last two with the sidebar hidden.",
                None,
                segmented(
                    "tabs-on-top",
                    [(TabPlacement::Side, "Sidebar".to_owned()), (TabPlacement::Top, "Top".to_owned()), (TabPlacement::Gestures, "Gestures".to_owned())]
                        .to_vec(),
                    placement,
                    super::set_tab_placement,
                ),
            ),
            frame_row(ui),
            toggle(browser_core::prefs::BOOKMARK_BAR, "Always show bookmarks bar", "Show this profile's bookmarks and folders above the page.", None),
            toggle(browser_core::quick_links::SHOW, browser_core::quick_links::SHOW_LABEL, browser_core::quick_links::SHOW_NOTE, None),
        ],
        sidebar: vec![
            choice(
                "Pinned sites",
                TileShape::NOTE,
                None,
                segmented("tile-shape", options(&TileShape::NAMES), TileShape::new(on(SMALL_TILES), on(WIDE_TILES)).index(), |ix| {
                    TileShape::from_index(ix).switches().into_iter().for_each(|(switch, on)| super::set_pref(switch, on));
                }),
            ),
            choice(
                "Groups and folders",
                GROUPS_NOTE.0,
                Some(GROUPS_NOTE.1),
                segmented("sidebar-cards", [(true, "Cards".to_owned()), (false, "Classic".to_owned())].to_vec(), on(SIDEBAR_CARDS), set(SIDEBAR_CARDS)),
            ),
            toggle(SIDEBAR_CHATS, "Chats", "Your latest assistant chats under the pinned sites, while the profile's AI is on.", None),
            toggle(SIDEBAR_BOOKMARKS, "Bookmarks", "The profile's bookmarks and folders, folded until you open them.", None),
            toggle(FAVORITES_EVERYWHERE, "Favorites in every space", FAVORITES_NOTE, None),
            calendar_row(ui),
            toggle(UNREAD_DOTS, "Mark changed tabs", UNREAD_NOTE.0, Some(UNREAD_NOTE.1)),
            toggle(PULL_REQUEST_GROUP, "Group pull requests", "Pull and merge request tabs you open from now on gather under the pinned tabs.", None),
            toggle(DIM_SLEEPING, "Dim sleeping tabs", "Grey out the icons of tabs that sleep to save memory, with a moon beside them.", None),
            choice(
                "Tab previews",
                PREVIEWS_NOTE.0,
                Some(PREVIEWS_NOTE.1),
                segmented("tab-previews", options(&["Page", "Title", "Off"]), previews, move |ix| {
                    super::set_pref(HOVER_CARDS, ix < 2);
                    super::set_pref(PAGE_PREVIEWS, ix == 0);
                    super::peek::hide(ui);
                }),
            ),
        ],
        tail: vec![
            view().flex_col().pb_2().child(controls::switch(auto_hide, "Hide sidebar automatically", move || super::set_auto_hide_sidebar(ui))).child(
                view()
                    .px_3()
                    .child(small(format!("With the sidebar hidden{shortcut}, it slides in over the page while the pointer rests at the window's left edge."))),
            ),
        ],
    }
}

fn frame_row(ui: Ui) -> View {
    use browser_core::frame::{self, Preset};
    let margin = frame::margin(&super::core().disk);
    let set = move |m: u8| match frame::set_margin(&super::core().disk, m) {
        Ok(()) => super::themes_changed(),
        Err(e) => super::act(ui, |b| b.show_toast_as(browser_core::toast::Tone::Warning, e, None)),
    };
    let presets = Preset::ALL.iter().map(|p| (p.margin(), p.label().to_owned())).collect();
    let row = choice("Frame", Preset::of(margin).note(), None, segmented("frame", presets, Preset::of(margin).margin(), set));
    if margin == 0 {
        return row;
    }
    let steps = frame::STEPS.map(|m| (m, format!("{m} pt"))).to_vec();
    row.child(small("Thickness")).child(choices("Thickness", steps, frame::snap(margin), set))
}
