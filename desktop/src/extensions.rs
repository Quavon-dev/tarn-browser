// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Draws the extensions that run in the shown profile: their toolbar buttons, the side panel, the
//! question about servers and their entries in a page's menu.

use std::rc::Rc;

use browser_core::command::Connection;
use browser_core::layout::side_panel_width;
use browser_core::tabs::TabKey;
use engine::osr::{Button as Press, Mods};
use engine::tarn_ext::{MenuContext, MenuKind, has_children};
use rune::{
    Align, Color, Cursor, Drag, El, Key, KeyEvent, MenuItem, Phase, PointerEvent, Shortcut, Side, SurfaceFit, TextStyle, Tx, WheelEvent, col, el, row, spacer,
    text,
};

use crate::design::{Palette, radius, size, space, text as type_};
use crate::icons::glyph;
use crate::menus::{Entry, Item};
use crate::safety::{Look, action};
use crate::state::State;
use crate::state::extensions::{ExtensionPick, Place};
use crate::tip::{self, Tip};
use crate::views::osr_mods;
use crate::web::Drawn;

const PANEL_PAGE: &str = "side-panel-page";
pub const POPUP: &str = "extension-popup";
const BADGE: TextStyle = TextStyle::new(9.0, 600.0);

/// The button that lists the extensions without room for their own.
const MORE: &str = "extension-more";
/// What the site's name keeps of the field beside the buttons.
const HOST: f32 = 48.0;

/// How many extension buttons the field has room for beside its other buttons and the site's name.
fn room(s: &State) -> usize {
    let tab = s.active_tab();
    let step = size::BUTTON + space::S1;
    let shield = tab.is_none_or(|t| t.connection != Connection::NotSecure);
    let others =
        2 + usize::from(shield) + usize::from(crate::reader::offered(s)) + usize::from(s.shown_site_muted()) + usize::from(crate::split::shown(s).is_some());
    let count = tab.filter(|t| shield && t.blocked > 0).map_or(0.0, |t| t.blocked.to_string().len() as f32 * 8.0 + space::S3);
    let zoomed = tab.and_then(|t| s.pages.get(&t.key)).is_some_and(|p| (p.zoom() - 1.0).abs() > 0.01) && !s.responsive();
    let zoom = if zoomed { 48.0 } else { 0.0 };
    let left = s.ext_here.field - 2.0 * space::S2 - HOST - others as f32 * step - count - zoom;
    (left / step).max(0.0) as usize
}

/// How many of `count` extensions show a button of their own; one place goes to the list of the rest.
fn shown(count: usize, room: usize) -> usize {
    if count <= room { count } else { room.saturating_sub(1) }
}

/// How many buttons `buttons` draws.
pub fn button_count(s: &State) -> usize {
    let count = s.extension_buttons().len();
    let own = shown(count, room(s));
    own + usize::from(own < count)
}

/// The key of the button an extension's popup points at: its own, or the one that lists it.
pub fn button_key(s: &State, id: &str) -> String {
    let all = s.extension_buttons();
    match all.iter().position(|b| b.id == id) {
        Some(at) if at >= shown(all.len(), room(s)) => MORE.to_owned(),
        _ => format!("extension-{id}"),
    }
}

fn press(s: &mut State, id: &str, classic: bool) {
    if classic { s.click_classic(id) } else { s.click_extension(id) }
}

fn frame(key: String, title: String, p: &Palette) -> El {
    let place = key.clone();
    el().key(key)
        .role("button")
        .label(title.clone())
        .tip(title, None)
        .focusable(true)
        .size(size::BUTTON, size::BUTTON)
        .radius(radius::CONTROL)
        .center()
        .hover_fill(p.hover)
        .press_fill(p.press)
        .on_layout(move |s: &mut State, r: [f32; 4]| _ = s.ext_here.places.insert(place.clone(), r))
}

/// The extensions the field has no room for, by name.
fn more(s: &mut State, tx: &mut Tx) {
    let all = s.extension_buttons();
    let own = shown(all.len(), room(s));
    let rest: Vec<_> = all.into_iter().skip(own).map(|b| (b.id, b.title, b.badge, b.classic)).collect();
    let name = |title: &str, badge: &str| if badge.is_empty() { title.to_owned() } else { format!("{title} ({badge})") };
    let entries = rest.iter().map(|(id, title, badge, _)| Entry::Item(Item::new(id.clone(), name(title, badge)))).collect();
    crate::menus::open(s, tx, MORE, Side::Bottom, Align::End, 250.0, entries, move |s, picked, _| {
        if let Some((id, .., classic)) = rest.iter().find(|(id, ..)| id == picked) {
            press(s, id, *classic);
        }
    });
}

/// One button per running extension, as many as there is room for, and one that lists the rest.
pub fn buttons(s: &State, p: &Palette) -> El {
    let mut r = row().key("extension-buttons").gap(space::S1).center_y().min_w(1.0).h(size::BUTTON);
    let all = s.extension_buttons();
    let (count, own) = (all.len(), shown(all.len(), room(s)));
    for b in all.into_iter().take(own) {
        let face = match &b.icon {
            Some(icon) => el().size(size::ICON, size::ICON).pixels_fit(icon, SurfaceFit::Fit),
            None => glyph("braces", size::ICON, p.ink_muted),
        };
        let (id, classic) = (b.id, b.classic);
        let mut button = frame(format!("extension-{id}"), b.title, p).on_press(move |s: &mut State| press(s, &id, classic)).child(face);
        if !b.badge.is_empty() {
            let fill = b.colour.map_or(p.accent, |[r, g, b, a]| Color::srgb(u32::from_be_bytes([0, r, g, b])).alpha(f32::from(a) / 255.0));
            // Black or white, whichever reads better on the extension's own colour.
            let ink = if fill.r * 0.3 + fill.g * 0.59 + fill.b * 0.11 > 0.45 { Color::BLACK } else { Color::WHITE };
            let badge: String = b.badge.chars().take(4).collect();
            let mark = row().pin(None, Some(0.0), None, Some(1.0)).h(11.0).px(space::S1).radius(3.0).center().fill(fill);
            button = button.child(mark.child(text(badge).font(BADGE).color(ink)));
        }
        if b.denied {
            button = button.child(el().pin(Some(3.0), Some(3.0), None, None).size(6.0, 6.0).radius(3.0).fill(p.danger));
        }
        r = r.child(button);
    }
    if own < count {
        r = r.child(frame(MORE.into(), "More extensions".into(), p).on_press(more).child(glyph("chevron-down", size::ICON, p.ink_muted)));
    }
    r.child(el().key("extension-anchor").pin(None, Some(0.0), Some(0.0), Some(0.0)).h(1.0).native_view(&s.ext_here.anchor))
}

/// The page with the side panel docked beside it.
pub fn beside(s: &State, p: &Palette, page: El) -> El {
    match panel(s, p) {
        Some(panel) => row()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .on_layout(|s: &mut State, r: [f32; 4]| s.ext_here.room = r[0] + r[2])
            .child(col().grow(1.0).h_full().min_w(0.0).min_h(0.0).child(page))
            .child(panel),
        None => page,
    }
}

/// The docked side panel: the extension's name, a way out and its page. A drag on its edge resizes it.
fn panel(s: &State, p: &Palette) -> Option<El> {
    let name = s.panel_name()?;
    let head =
        row().h(size::TOOLBAR).pl(space::S5).pr(space::S3).center_y().child(text(name).font(type_::STRONG).color(p.ink).truncate().grow(1.0).min_w(0.0)).child(
            crate::views::button("side-panel-close", "close", "Close side panel", p)
                .tip("Close Side Panel", tip::keys(s, crate::keys::Command::CloseSidePanel))
                .on_press(|s: &mut State| _ = s.close_panel()),
        );
    let page = el().key(PANEL_PAGE).grow(1.0).w_full().min_h(0.0);
    let page = match drawn(s, Place::Panel) {
        Some(_) => page_input(s, Place::Panel, page),
        None => page.native_view(&s.ext_here.panel_slot).on_layout(|s: &mut State, r: [f32; 4]| s.place_panel(r[2], r[3])),
    };
    let width = side_panel_width(s.ext_here.panel_width, s.ext_here.room);
    let edge = row()
        .key("side-panel-resize")
        .role("separator")
        .label("Resize side panel")
        .w(size::RESIZE_HANDLE)
        .h_full()
        .cursor(Cursor::ResizeColumn)
        .on_drag(move |s: &mut State, d: &mut Drag, tx: &mut Tx| {
            if d.phase == Phase::Down {
                d.data = width;
            }
            s.resizing = d.phase != Phase::Up;
            s.ext_here.panel_width = side_panel_width(d.data - d.dx, s.ext_here.room);
            tx.instant();
        })
        .child(el().w(1.0).h_full().fill(p.line));
    let body = col().grow(1.0).h_full().min_h(0.0).child(head).child(page);
    Some(row().key("side-panel").role("complementary").label("Extension side panel").w(width).h_full().fill(p.card).child(edge).child(body))
}

fn drawn(s: &State, place: Place) -> Option<Rc<dyn Drawn>> {
    s.drawn_page(place).map(|(_, page)| page.drawn())
}

/// The extension's page that has the keyboard.
pub fn focused(s: &State, tx: &Tx) -> Option<Rc<dyn Drawn>> {
    let place = match tx.focused()? {
        POPUP => Place::Popup,
        PANEL_PAGE => Place::Panel,
        _ => return None,
    };
    drawn(s, place)
}

/// A popup or options page the shell draws itself, under the button that opened it.
pub fn popup(s: &State, p: &Palette, height: f32) -> Option<El> {
    let (install, _) = s.drawn_page(Place::Popup)?;
    let (w, h) = s.picture(Place::Popup)?.size;
    let card = el()
        .key(POPUP)
        .role("dialog")
        .label("Extension")
        .size(w, h.min(height - 2.0 * size::TOOLBAR))
        .radius(radius::float())
        .border(1.0, p.card_edge)
        .shadow(10.0, 32.0, p.shadow)
        .anchored(button_key(s, &install), Side::Bottom, Align::Center, space::S2)
        .anchored_in("window")
        .anchored_margin(space::S4)
        .anchored_round()
        .transition(crate::menus::pop(Side::Bottom, Align::Center));
    Some(page_input(s, Place::Popup, card).child(crate::views::outside(State::close_extension_popup)))
}

/// Draws the newest picture of an extension's page on `page` and hands it the user's input.
fn page_input(s: &State, place: Place, page: El) -> El {
    let picture = s.picture(place);
    let mut page = page.focusable(true).no_focus_ring().fill(Color::WHITE).cursor(crate::views::rune_cursor(picture.map_or(Default::default(), |i| i.cursor)));
    if let Some((px, scale)) = picture.and_then(|i| i.pixels.as_ref()) {
        let (w, h) = px.size();
        page = page.child(el().absolute(0.0, 0.0).size(w as f32 / scale, h as f32 / scale).pixels_fit(px, SurfaceFit::Fill));
    }
    for menu in picture.into_iter().flat_map(|i| &i.menus) {
        page = page.child(el().absolute(menu.at.0, menu.at.1).size(menu.size.0, menu.size.1).pixels_fit(&menu.picture, SurfaceFit::Fill));
    }
    if let Some([x, y, w, h]) = drawn(s, place).and_then(|v| v.ime_caret()) {
        page = page.child(el().absolute(x, y).size(w, h).ime_cursor());
    }
    let told = picture.and_then(|i| i.told.over(if place == Place::Popup { "popup" } else { "panel" }, move |s| s.drawn_page(place)?.1.osr().cloned()));
    page = page.children(told);
    page.on_layout_tx(move |s: &mut State, r: [f32; 4], tx: &mut Tx| {
        if let Some(v) = drawn(s, place) {
            v.resize(r[2], r[3], tx.scale());
        }
    })
    .on_pointer_move_local(move |s: &mut State, e: PointerEvent, tx: &mut Tx| {
        if let Some(v) = drawn(s, place) {
            v.mouse_move(e.x, e.y, osr_mods(tx.mods()), false);
        }
    })
    .on_hover_change(move |s: &mut State, inside: bool, _: &mut Tx| {
        if let Some(v) = drawn(s, place).filter(|_| !inside) {
            v.mouse_move(-1.0, -1.0, Mods::default(), true);
        }
    })
    .on_drag(move |s: &mut State, d: &mut Drag, tx: &mut Tx| {
        let Some(v) = drawn(s, place) else { return };
        let (x, y, mods) = (d.start_x + d.dx, d.start_y + d.dy, osr_mods(tx.mods()));
        match d.phase {
            Phase::Down => {
                v.set_focus(true);
                v.mouse_button(x, y, Press::Left, false, d.clicks, mods);
            }
            Phase::Move => v.mouse_move(x, y, mods, false),
            Phase::Up => v.mouse_button(x, y, Press::Left, true, d.clicks, mods),
        }
    })
    .on_drop_files(move |s: &mut State, files, tx: &mut Tx| {
        if let Some((v, at)) = drawn(s, place).zip(tx.drop_point()) {
            v.drop_files(files, (at.x, at.y), osr_mods(tx.mods()));
        }
    })
    .on_wheel(move |s: &mut State, w: WheelEvent, _: &mut Tx| {
        if let Some(v) = drawn(s, place) {
            v.wheel(&w);
        }
        true
    })
    .on_focus_change(move |s: &mut State, focused: bool, _: &mut Tx| {
        if let Some(v) = drawn(s, place) {
            v.set_focus(focused);
        }
    })
    .on_key(move |s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
        if ev.key == Key::Escape && place == Place::Popup {
            s.close_extension_popup();
            tx.instant();
            return true;
        }
        focused(s, tx).is_some_and(|v| crate::views::give_key(&*v, ev, tx))
    })
}

const ASK_W: f32 = 440.0;

/// An extension asks to reach servers from its own pages: only a yes here or in Settings lets it.
pub fn ask(s: &State) -> Option<El> {
    let ask = s.ext.ask.as_ref()?;
    let p = &s.secure_palette();
    let words = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(space::S3)
        .child(text(ask.title.clone()).font(type_::STRONG).color(p.ink).wrap())
        .child(text(ask.detail.clone()).font(type_::BODY).color(p.ink_muted).wrap());
    let answer = |key: &str, label: &str, look, allow: bool| action(key, label, look, allow && s.servers_guarded(), p, move |s, _| s.answer_servers(allow));
    let buttons = row().gap(space::S2).child(spacer()).child(answer("servers-no", "Don\u{2019}t Allow", Look::Quiet, false));
    Some(
        col()
            .key("extension-servers")
            .role("alertdialog")
            .label(ask.title.clone())
            .focusable(true)
            .w(ASK_W)
            .padding(space::S6)
            .gap(space::S5)
            .radius(radius::float())
            .fill(p.float)
            .border(1.0, p.line)
            .shadow(10.0, 32.0, p.shadow)
            .anchored("toolbar", Side::Bottom, Align::Center, crate::views::below_buttons(s, space::S5, ASK_W))
            .anchored_round()
            .transition(crate::menus::pop(Side::Bottom, Align::Center))
            .on_escape(|s: &mut State, tx: &mut Tx| {
                s.answer_servers(false);
                tx.instant();
            })
            .child(row().gap(space::S5).items_start().child(glyph("braces", 20.0, p.accent)).child(words))
            .child(buttons.child(answer("servers-yes", "Allow", Look::Main, true))),
    )
}

/// What the installs add to a Chromium page's menu: each under its name, entries inside entries
/// listed after the one that holds them.
pub fn page_entries(s: &State, key: TabKey, ctx: &MenuContext) -> Vec<Entry> {
    let mut out = Vec::new();
    for (install, name, entries) in s.extension_menu(key, ctx) {
        out.extend([Entry::Separator, Entry::Header(name)]);
        for (i, e) in entries.iter().enumerate() {
            out.push(match e.kind {
                MenuKind::Separator => Entry::Separator,
                _ if has_children(&entries, i) => Entry::Header(e.title.clone()),
                _ => {
                    let item = Item::new(format!("ext:{install}:{}", e.id), e.title.clone()).enabled(e.enabled);
                    Entry::Item(if e.checked { item.icon("check") } else { item })
                }
            });
        }
    }
    out
}

/// Runs an entry `page_entries` listed; false for any other.
pub fn pick_entry(s: &mut State, key: TabKey, picked: &str, ctx: &MenuContext) -> bool {
    let Some((install, id)) = picked.strip_prefix("ext:").and_then(|p| p.split_once(':')) else { return false };
    s.pick_menu(key, install.to_owned(), id.to_owned(), ctx.clone());
    true
}

/// The menu bar's Extensions menu, whose keys work while a page has the keyboard. Keys Tarn uses
/// itself stay Tarn's.
pub fn menu_bar(s: &State) -> Vec<MenuItem<State>> {
    let taken = |keys: &str| s.bindings.0.iter().any(|(_, k)| k.as_deref() == Some(keys));
    s.extension_commands()
        .into_iter()
        .map(|(install, label, name, keys)| {
            let id = format!("extension-{install}-{name}");
            let item = crate::menubar::entry(&label, id, move |s, _| s.run_extension(ExtensionPick::Command(install.clone(), name.clone())));
            match keys.filter(|k| !taken(k)).and_then(|k| k.parse::<Shortcut>().ok()) {
                Some(k) => item.key_equivalent(k),
                None => item,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions_without_room_for_a_button_leave_one_place_to_their_list() {
        assert_eq!([(0, 0), (2, 2), (3, 2), (2, 1), (2, 0)].map(|(count, room)| shown(count, room)), [0, 2, 1, 0, 0]);
    }

    #[test]
    fn only_an_extension_entry_is_picked_as_one() {
        let mut s = crate::state::tests::fresh();
        let key = TabKey { private: false, id: 1 };
        assert!(!pick_entry(&mut s, key, "copy", &MenuContext::default()));
        assert!(pick_entry(&mut s, key, "ext:abc:item:1", &MenuContext::default()));
    }
}
