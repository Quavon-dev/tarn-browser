// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The sites under the start page's search field. Their icons are the ones Tarn already keeps, so
//! showing them asks no site for anything; a private space shows and saves none.

use browser_core::quick_links::{self as core_links, Edit, MenuCommand, MenuItem};
use rune::{Align, Color, El, Side, Tx, col, el, row, text};
use store::Id;

use super::editor::{self, Kind};
use crate::design::{Palette, radius, size, space, text as type_};
use crate::icons::glyph;
use crate::menus::{self, Entry, Item};
use crate::state::State;
use crate::tip::Tip;

pub const TILE: f32 = 84.0;

impl State {
    pub fn add_quick_link(&mut self) {
        let profile = self.model.profile();
        if !self.core.quick_links_editable(profile) {
            return self.warn(core_links::READ_ONLY);
        }
        if self.core.quick_links(profile).len() >= core_links::MAX {
            return self.warn(core_links::FULL);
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
        if core_links::SHOW.on(&self.core.disk) != on {
            return;
        }
        self.show_toast(if on { "Quick links show on the start page" } else { "Quick links are hidden" });
    }

    fn change_quick_link(&mut self, edit: Edit) {
        if let Err(why) = self.core.edit_quick_links(self.model.profile(), edit) {
            self.warn(why);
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

fn tile(s: &State, key: String, label: String, name: String, icon: El, p: &Palette) -> El {
    let shade = if p.ink_muted == Color::WHITE { Color::BLACK.alpha(0.4) } else { Color::TRANSPARENT };
    // On a backdrop the icon and the name each lie on a ground of their own, so they can be read.
    let ground = |el: El| if s.has_backdrop() { el.fill(p.float) } else { el };
    let face = el().size(46.0, 46.0).radius(radius::card()).fill(p.tile).border(0.5, Color::WHITE.alpha(0.55)).center().child(icon);
    let name = text(name).font(type_::LABEL).color(p.ink_muted).text_shadow(0.0, 1.0, 3.0, shade).truncate().max_w(TILE - space::S4);
    let name = if s.has_backdrop() { name.px(space::S3) } else { name };
    col()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .w(TILE)
        .py(space::S4)
        .gap(space::S3)
        .items_center()
        .radius(radius::card())
        .hover_fill(p.hover)
        .press_fill(p.press)
        .child(ground(el().size(46.0, 46.0)).radius(radius::card()).child(face))
        .child(ground(row()).radius(radius::row()).child(name))
}

/// The card that adds or edits a site, grown from its tile.
pub fn card(s: &State, dark: bool) -> Option<El> {
    let e = s.library.editing.as_ref().filter(|e| e.kind == Kind::Link && s.on_start_page())?;
    let anchor = e.id.map_or("quick-link-add".to_owned(), |ix| format!("quick-link-{ix}"));
    let card =
        s.glass(None, el().key("link-glass").w(300.0), size::FIELD, radius::float(), dark).child(editor::card(s, e, &s.sheet_palette(size::FIELD, dark)));
    Some(card.anchored(anchor, Side::Top, Align::Center, space::S6).transition(menus::pop(Side::Top, Align::Center)))
}

/// The row of sites.
pub fn view(s: &State, p: &Palette) -> Option<El> {
    let profile = s.model.profile();
    if !core_links::SHOW.on(&s.core.disk) || !s.core.quick_links_editable(profile) {
        return None;
    }
    let links = s.core.quick_links(profile);
    let mut out = row().key("quick-links").role("list").label("Quick links").max_w(560.0).flex_wrap().center().gap(space::S2);
    for (ix, link) in links.iter().enumerate() {
        let (key, url) = (format!("quick-link-{ix}"), link.url.clone());
        let anchor = key.clone();
        out = out.child(
            tile(s, key, link.label(), link.label(), super::view::mark_icon(s, &link.url, "globe", p), p)
                .tip(browser_core::text::bounded_url(&link.url), None)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    s.new_tab(&url);
                    tx.instant();
                })
                .on_secondary_press(move |s: &mut State, _, tx: &mut Tx| menu(s, ix, anchor.clone(), tx)),
        );
    }
    let shown = if s.library.editing.as_ref().is_some_and(|e| e.kind == Kind::Link && e.id.is_none()) { 1.0 } else { 0.0 };
    let add = (links.len() < core_links::MAX).then(|| {
        let add = tile(s, "quick-link-add".into(), core_links::ADD.into(), "Add".into(), glyph("plus", 18.0, p.ink_faint), p).tip(core_links::ADD, None);
        add.group_opacity(shown, 1.0).on_press(|s: &mut State, tx: &mut Tx| {
            s.add_quick_link();
            tx.animated();
        })
    });
    // As wide as the Add tile, so the sites stay in the middle while it is out of sight.
    let balance = (!links.is_empty() && add.is_some()).then(|| el().w(TILE));
    Some(row().key("quick-links-row").hover_group().center().children(balance).children((!links.is_empty()).then_some(out)).children(add))
}
