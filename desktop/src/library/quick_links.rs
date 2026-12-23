//! The sites under the start page's search field. Their icons are the ones Tarn already keeps, so
//! showing them asks no site for anything; a private space shows and saves none.

use browser_core::quick_links::{self as core_links, Edit, MenuCommand, MenuItem};
use rune::{Align, El, Side, Tx, col, el, row, text};
use store::Id;

use super::editor::{self, Kind};
use crate::design::{Palette, radius, space, text as type_};
use crate::icons::glyph;
use crate::menus::{self, Entry, Item};
use crate::state::State;

const TILE: f32 = 84.0;

impl State {
    pub fn add_quick_link(&mut self) {
        let profile = self.model.profile();
        if !self.core.quick_links_editable(profile) {
            return self.show_toast(core_links::READ_ONLY);
        }
        if self.core.quick_links(profile).len() >= core_links::MAX {
            return self.show_toast(core_links::FULL);
        }
        // The page being looked at is the likeliest one to add.
        let (title, url) = self.active_tab().filter(|t| crate::tools::web_link(&t.url)).map(|t| (t.title.clone(), t.url.clone())).unwrap_or_default();
        self.close_overlays();
        self.model.active = None;
        self.sync();
        self.focus_start();
        self.start.focused = false;
        self.set_switch(core_links::SHOW, true);
        self.edit(Kind::Link, None, &title, &url);
    }

    pub fn toggle_quick_links(&mut self) {
        let on = !core_links::SHOW.on(&self.core.disk);
        self.set_switch(core_links::SHOW, on);
        self.show_toast(if on { "Quick links show on the start page" } else { "Quick links are hidden" });
    }

    fn change_quick_link(&mut self, edit: Edit) {
        if let Err(why) = self.core.edit_quick_links(self.model.profile(), edit) {
            self.show_toast(why);
        }
    }
}

fn menu(s: &mut State, ix: usize, anchor: String, tx: &mut Tx) {
    let profile = s.model.profile();
    let links = s.core.quick_links(profile);
    let Some(link) = links.get(ix).cloned() else { return };
    let commands = [
        (MenuCommand::OpenInNewTab, "open"),
        (MenuCommand::Edit, "edit"),
        (MenuCommand::MoveLeft, "left"),
        (MenuCommand::MoveRight, "right"),
        (MenuCommand::Remove, "remove"),
        (MenuCommand::Hide, "hide"),
    ];
    let id = move |c: MenuCommand| commands.iter().find(|(m, _)| *m == c).map_or("", |(_, id)| *id);
    let entries = core_links::menu(ix, links.len(), s.core.quick_links_editable(profile))
        .into_iter()
        .map(|item| match item {
            MenuItem::Command(MenuCommand::Remove, title, on) => Entry::Item(Item::new("remove", title).enabled(on).destructive()),
            MenuItem::Command(c, title, on) => Entry::Item(Item::new(id(c), title).enabled(on)),
            MenuItem::Separator => Entry::Separator,
            MenuItem::Shown(_) => Entry::Item(Item::new("hide", "Hide Quick Links").icon("eye-off")),
        })
        .collect();
    menus::open(s, tx, anchor, Side::Bottom, Align::Start, 200.0, entries, move |s, picked, _| match commands.iter().find(|(_, id)| *id == picked) {
        Some((MenuCommand::OpenInNewTab, _)) => s.new_tab(&link.url),
        Some((MenuCommand::Edit, _)) => s.edit(Kind::Link, Some(ix as Id), &link.title, &link.url),
        Some((MenuCommand::Hide, _)) => s.toggle_quick_links(),
        Some((c, _)) => {
            if let Some(edit) = core_links::menu_edit(*c, ix) {
                s.change_quick_link(edit);
            }
        }
        None => {}
    });
}

fn tile(key: String, label: String, icon: El, p: &Palette) -> El {
    col()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .w(TILE)
        .py(space::S4)
        .gap(space::S3)
        .items_center()
        .radius(radius::CARD)
        .hover_fill(p.hover)
        .press_fill(p.press)
        .child(el().size(40.0, 40.0).radius(radius::CARD).fill(p.tile).center().child(icon))
        .child(text(label).font(type_::LABEL).color(p.ink_muted).truncate().max_w(TILE - space::S4))
}

/// The row of sites, or the card that edits one in its place.
pub fn view(s: &State, p: &Palette) -> Option<El> {
    if let Some(e) = s.library.editing.as_ref().filter(|e| e.kind == Kind::Link) {
        return Some(editor::card(e, p));
    }
    let profile = s.model.profile();
    if !core_links::SHOW.on(&s.core.disk) || !s.core.quick_links_editable(profile) {
        return None;
    }
    let links = s.core.quick_links(profile);
    let mut out = row().key("quick-links").role("list").label("Quick links").w(560.0).flex_wrap().center().gap(space::S2);
    for (ix, link) in links.iter().enumerate() {
        let (key, url) = (format!("quick-link-{ix}"), link.url.clone());
        let anchor = key.clone();
        out = out.child(
            tile(key, link.label(), super::view::mark_icon(s, &link.url, "globe", p), p)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    s.new_tab(&url);
                    tx.instant();
                })
                .on_secondary_press(move |s: &mut State, _, tx: &mut Tx| menu(s, ix, anchor.clone(), tx)),
        );
    }
    if links.len() < core_links::MAX {
        out = out.child(tile("quick-link-add".into(), "Add Link".into(), glyph("plus", 16.0, p.ink_faint), p).on_press(|s: &mut State, tx: &mut Tx| {
            s.add_quick_link();
            tx.animated();
        }));
    }
    Some(out)
}
