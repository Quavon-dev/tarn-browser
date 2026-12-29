// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The bookmarks bar: the profile's top-level bookmarks and folders in a row above the page, off
//! until the user turns it on.

use browser_core::bookmarks::{OpenAll, SIDEBAR_SHOWN, open_all, title_or_host};
use browser_core::prefs::BOOKMARKS_BAR;
use browser_core::text::bounded_title;
use rune::{Align, El, FocusGroupAxis, HasPopup, Side, Tx, el, row, spacer, text};
use store::{Bookmark, Id};

use crate::design::{Palette, radius, size, space, text as type_};
use crate::icons::glyph;
use crate::keys::Command;
use crate::library::Shelf;
use crate::library::view::mark_icon;
use crate::menus::{self, Entry, Item, more};
use crate::state::{Layout, State};
use crate::tip::Tip;

pub const KEY: &str = "bookmarks-bar";
const MORE: &str = "bookmarks-bar-more";
/// The widest a name gets.
const NAME: f32 = 140.0;
const GAP: f32 = space::S1;

/// Whether the bar stands above the page; it comes and goes with a hidden toolbar.
pub fn shows(s: &State) -> bool {
    BOOKMARKS_BAR.on(&s.core.disk) && s.mini.is_none() && !s.toolbar_hidden() && !s.bookmarks().is_empty()
}

pub fn key(id: Id) -> String {
    format!("bar-mark-{id}")
}

fn inside(marks: &[Bookmark], folder: Option<Id>) -> impl Iterator<Item = &Bookmark> {
    marks.iter().filter(move |b| b.parent_id == folder)
}

fn name(b: &Bookmark) -> String {
    match &b.url {
        Some(url) => title_or_host(&b.title, url),
        None => bounded_title(&b.title),
    }
}

/// How many of `widths` fit in `room`, with the button for the others at the end if not all do.
fn fitting(widths: impl Iterator<Item = f32>, room: f32) -> usize {
    let (mut end, mut beside_more) = (0.0, 0);
    for (i, width) in widths.enumerate() {
        end += width;
        if end > room {
            return beside_more;
        }
        end += GAP;
        if end + size::BUTTON <= room {
            beside_more = i + 1;
        }
    }
    usize::MAX
}

/// The bar, `first` at the card's top or below another; `trail` is what the window's buttons take of it.
pub fn view(s: &State, dark: bool, first: bool, trail: f32) -> Option<El> {
    if !s.marks_bar.get() {
        return None;
    }
    let p = &s.sheet_palette(size::FIELD, dark);
    let side = if first { size::INSET } else { space::S4 };
    let marks = s.bookmarks();
    let room = s.card_room() - trail - 2.0 * (side + space::S2);
    let pad = 2.0 * space::S4 + size::FAVICON + space::S3;
    let wide = |b: &Bookmark| pad + rune::text::measure(&name(b), &[], type_::BODY, None).0.min(NAME).ceil();
    let shown = fitting(inside(&marks, None).map(wide), room);
    let mut items: Vec<El> = inside(&marks, None).take(shown).map(|b| item(s, b, p)).collect();
    if shown < usize::MAX {
        let open = menus::hangs_from(s, MORE);
        let more = crate::views::button(MORE, "ellipsis", "More bookmarks", p).has_popup(HasPopup::Menu).expanded(open);
        items.push(spacer());
        items.push(more.on_press(move |s: &mut State, tx: &mut Tx| show(s, None, shown, MORE.into(), tx)));
    }
    let sheet = row().key(KEY).role("toolbar").label("Bookmarks").focus_group().focus_group_axis(FocusGroupAxis::Horizontal);
    let sheet = sheet.h(size::FIELD).grow(1.0).min_w(0.0).px(space::S2).gap(GAP).center_y().window_drag();
    let sheet = sheet.on_secondary_press(|s: &mut State, _, tx: &mut Tx| {
        crate::sidebar::contents::hide_menu(s, KEY, "Hide Bookmarks Bar", BOOKMARKS_BAR, Some(Command::ShowBookmarks), tx);
    });
    let sheet = s.glass(Some(KEY), sheet, size::FIELD, radius::CONTROL, dark).children(items);
    let above = if trail > 0.0 { (size::HEADER - size::FIELD) / 2.0 } else { size::INSET };
    Some(
        row()
            .key("bookmarks-bar-place")
            .w_full()
            .pl(side)
            .pr(side + trail)
            .pt(if first && s.layout != Layout::TopTabs { above } else { 0.0 })
            .pb(above)
            .child(sheet),
    )
}

fn item(s: &State, b: &Bookmark, p: &Palette) -> El {
    let (id, words, key) = (b.id, name(b), key(b.id));
    let lead = match &b.url {
        Some(url) => mark_icon(s, url, "globe", p),
        None => el().size(size::FAVICON, size::FAVICON).center().child(glyph("folder", 15.0, p.ink_muted)),
    };
    let anchor = key.clone();
    let r = row()
        .role("button")
        .label(words.clone())
        .tip(words.clone(), None)
        .focusable(true)
        .h(size::BUTTON)
        .px(space::S4)
        .gap(space::S3)
        .radius(radius::CONTROL)
        .center_y()
        .hover_fill(p.hover)
        .press_fill(p.press)
        .child(lead)
        .child(text(words).font(type_::BODY).color(p.ink).max_w(NAME).truncate())
        .on_secondary_press(move |s: &mut State, _, tx: &mut Tx| more::bookmark(s, id, anchor.clone(), tx));
    let r = match b.url.clone() {
        Some(url) => {
            let aside = url.clone();
            r.on_press(move |s: &mut State, tx: &mut Tx| open(s, &url, tx)).on_middle_press(move |s: &mut State, _: &mut Tx| s.new_tab(&aside))
        }
        None => {
            let (at, open) = (key.clone(), menus::hangs_from(s, &key));
            let r = r.has_popup(HasPopup::Menu).expanded(open).on_press(move |s: &mut State, tx: &mut Tx| show(s, Some(id), 0, at.clone(), tx));
            if open { r.fill(p.hover) } else { r }
        }
    };
    r.key(key)
}

fn open(s: &mut State, url: &str, tx: &mut Tx) {
    if tx.mods().cmd {
        return s.new_tab(url);
    }
    s.close_shelf();
    s.navigate(url);
}

/// The menu of what `folder` holds after the first `skip`, a folder in it beside it.
fn show(s: &mut State, folder: Option<Id>, skip: usize, anchor: String, tx: &mut Tx) {
    let mut entries = entries(s, folder, skip, Some(&anchor));
    // The menu of a folder deeper down, in place of the one it was picked in.
    if let Some(b) = s.bookmarks().iter().find(|b| Some(b.id) == folder && anchor != key(b.id)) {
        entries.insert(0, Entry::Header(name(b)));
    }
    let align = if anchor == MORE { Align::End } else { Align::Start };
    let at = anchor.clone();
    menus::open(s, tx, anchor, Side::Bottom, align, 260.0, entries, move |s, picked, tx| pick(s, folder, picked, &at, tx));
}

/// `beside` is the bar's button the menu hangs from, for one whose folders open beside it.
fn entries(s: &State, folder: Option<Id>, skip: usize, beside: Option<&str>) -> Vec<Entry> {
    let marks = s.bookmarks();
    let mut entries: Vec<Entry> = inside(&marks, folder)
        .skip(skip)
        .take(SIDEBAR_SHOWN)
        .map(|b| {
            let item = Item::new(b.id.to_string(), name(b)).icon(if b.url.is_some() { "globe" } else { "folder" });
            Entry::Item(match beside.filter(|_| b.url.is_none()) {
                Some(at) => {
                    let (id, at) = (b.id, at.to_owned());
                    item.submenu(self::entries(s, Some(id), 0, None), move |s, picked, tx| pick(s, Some(id), picked, &at, tx))
                }
                None => item,
            })
        })
        .collect();
    let left = inside(&marks, folder).skip(skip + SIDEBAR_SHOWN).count();
    if left > 0 {
        entries.push(Entry::Item(Item::new("library", format!("{left} more in the Library")).icon("bookmark")));
    }
    if entries.is_empty() {
        entries.push(Entry::Item(Item::new("empty", "Empty").enabled(false)));
    }
    if folder.is_some_and(|id| open_all(&marks, id).urls.len() > 1) && !s.model.burner_shown() {
        entries.extend([Entry::Separator, Entry::Item(Item::new("all", "Open All in New Tabs").icon("plus"))]);
    }
    entries
}

fn pick(s: &mut State, folder: Option<Id>, picked: &str, anchor: &str, tx: &mut Tx) {
    match picked {
        "library" => {
            s.show_shelf(Shelf::Bookmarks);
            s.open_folder(folder);
        }
        "all" => ask_all(s, folder, anchor, tx),
        id => {
            let Some(b) = s.bookmarks().iter().find(|b| b.id.to_string() == id).cloned() else { return };
            match &b.url {
                Some(url) => open(s, url, tx),
                None => show(s, Some(b.id), 0, anchor.to_owned(), tx),
            }
        }
    }
}

fn ask_all(s: &mut State, folder: Option<Id>, anchor: &str, tx: &mut Tx) {
    let Some(OpenAll { urls, asks }) = folder.map(|id| open_all(&s.bookmarks(), id)) else { return };
    let Some((asks, means)) = asks else { return open_each(s, &urls) };
    let entries = vec![more::question(asks, means), Entry::Item(Item::new("open", "Open in New Tabs").icon("plus")), more::cancel()];
    menus::open(s, tx, anchor, Side::Bottom, Align::Start, 300.0, entries, move |s, picked, _| {
        if picked == "open" {
            open_each(s, &urls);
        }
    });
}

/// Each page opens from the space shown now: a site's rule moves its own page only.
fn open_each(s: &mut State, urls: &[String]) {
    let home = s.model.space_ix;
    for url in urls {
        s.switch_space(home);
        s.new_tab(url);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;

    #[test]
    fn what_does_not_fit_leaves_room_for_the_button_that_has_it() {
        let widths = |n: usize| std::iter::repeat_n(50.0, n);
        assert_eq!(fitting(widths(3), 3.0 * 50.0 + 2.0 * GAP), usize::MAX);
        assert_eq!(fitting(widths(3), 3.0 * 50.0 + 2.0 * GAP - 1.0), 2);
        assert_eq!(fitting(widths(50_000), 2.0 * (50.0 + GAP) + size::BUTTON - 1.0), 1);
        assert_eq!(fitting(widths(3), 20.0), 0);
    }

    #[test]
    fn a_folder_opens_all_its_pages_after_a_yes_where_they_are_many() {
        let mut s = fresh();
        let profile = s.model.profile().unwrap().1;
        let add = |s: &State, parent, url: Option<&str>| s.core.disk.add_bookmark(profile, parent, url, "A", 0).unwrap().id;
        let (few, many) = (add(&s, None, None), add(&s, None, None));
        for (folder, pages) in [(few, 3), (many, 16)] {
            for n in 0..pages {
                add(&s, Some(folder), Some(&format!("https://a{n}.test/")));
            }
        }
        let tx = &mut Tx::default();
        let tabs = |s: &State| s.model.ephemeral_keys().len();
        let before = tabs(&s);
        pick(&mut s, Some(few), "all", "bar-mark-1", tx);
        assert_eq!((tabs(&s), s.menu.is_some()), (before + 3, false));
        for (answer, opened) in [("cancel", 0), ("open", 16)] {
            pick(&mut s, Some(many), "all", "bar-mark-2", tx);
            assert!(s.menu.is_some() && tabs(&s) == before + 3, "it asks first");
            menus::pick(&mut s, answer, tx);
            assert_eq!(tabs(&s), before + 3 + opened, "{answer}");
        }
        assert!(s.pages.len() <= 1, "only the shown one loads: {}", s.pages.len());
    }

    #[test]
    fn a_sites_rule_moves_only_its_own_page_of_a_folder() {
        let mut s = fresh();
        let disk = &s.core.disk;
        let home = s.model.profile().unwrap().1;
        let folder = disk.add_bookmark(home, None, None, "F", 0).unwrap().id;
        for n in 0..3 {
            disk.add_bookmark(home, Some(folder), Some(&format!("https://a{n}.test/")), "A", 0).unwrap();
        }
        let other = disk.create_profile("Other", "other", false).unwrap().id;
        let there = disk.create_space(other, "Other", "").unwrap().id;
        s.model.reload_spaces(&s.core.clone());
        s.route_site("a1.test", Some(there));
        pick(&mut s, Some(folder), "all", "bar-mark-1", &mut Tx::default());
        let tabs = |id| s.core.disk.tabs(id).unwrap().into_iter().map(|t| t.url).collect::<Vec<_>>();
        assert_eq!(tabs(there), ["https://a1.test/"]);
        let here = tabs(s.model.spaces[s.model.space_ix].space.id);
        assert!(here.iter().any(|u| u == "https://a0.test/") && here.iter().any(|u| u == "https://a2.test/"), "{here:?}");
    }
}
