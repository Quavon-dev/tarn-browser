//! Draws the extensions that run in the shown profile: their toolbar buttons, the side panel, the
//! question about servers and their entries in a page's menu.

use browser_core::tabs::TabKey;
use engine::tarn_ext::{MenuContext, MenuKind, has_children};
use rune::{Align, Color, El, MenuItem, Shortcut, Side, SurfaceFit, TextStyle, Tx, col, el, row, spacer, text};

use crate::design::{Palette, radius, size, space, text as type_};
use crate::icons::glyph;
use crate::menus::{Entry, Item};
use crate::state::State;
use crate::state::extensions::ExtensionPick;

const PANEL_W: f32 = 340.0;
const BADGE: TextStyle = TextStyle::new(9.0, 600.0);

/// One button per running extension; the strip under them is what their popups point at.
pub fn buttons(s: &State, p: &Palette) -> El {
    let mut r = row().key("extension-buttons").gap(space::S1).center_y().min_w(1.0).h(size::BUTTON);
    for (i, b) in s.extension_buttons().into_iter().enumerate() {
        let x = f64::from(i as f32 * (size::BUTTON + space::S1) + size::BUTTON / 2.0);
        let face = match &b.icon {
            Some(icon) => el().size(size::ICON, size::ICON).pixels_fit(icon, SurfaceFit::Fit),
            None => glyph("braces", size::ICON, p.ink_muted),
        };
        let (id, classic) = (b.id, b.classic);
        let mut button = el()
            .key(format!("extension-{id}"))
            .role("button")
            .label(b.title)
            .focusable(true)
            .size(size::BUTTON, size::BUTTON)
            .radius(radius::CONTROL)
            .center()
            .hover_fill(p.hover)
            .press_fill(p.press)
            .on_press(move |s: &mut State| if classic { s.click_classic(&id) } else { s.click_extension(&id, x) })
            .child(face);
        if !b.badge.is_empty() {
            let fill = b.colour.map_or(p.accent, |[r, g, b, a]| Color::srgb(u32::from_be_bytes([0, r, g, b])).alpha(f32::from(a) / 255.0));
            // Black or white, whichever reads better on the extension's own colour.
            let ink = if fill.r * 0.3 + fill.g * 0.59 + fill.b * 0.11 > 0.45 { Color::BLACK } else { Color::WHITE };
            let badge: String = b.badge.chars().take(4).collect();
            let mark = row().pin(None, Some(0.0), None, Some(1.0)).h(11.0).px(space::S1).radius(3.0).center().fill(fill);
            button = button.child(mark.child(text(badge).font(BADGE).color(ink)));
        }
        r = r.child(button);
    }
    r.child(el().key("extension-anchor").pin(None, Some(0.0), Some(0.0), Some(0.0)).h(1.0).native_view(&s.ext_here.anchor))
}

/// The page with the side panel docked beside it.
pub fn beside(s: &State, p: &Palette, page: El) -> El {
    match panel(s, p) {
        Some(panel) => row().w_full().grow(1.0).min_h(0.0).child(col().grow(1.0).h_full().min_w(0.0).min_h(0.0).child(page)).child(panel),
        None => page,
    }
}

/// The docked side panel: the extension's name, a way out and its page.
fn panel(s: &State, p: &Palette) -> Option<El> {
    let name = s.panel_name()?;
    let head = row()
        .h(size::TOOLBAR)
        .pl(space::S5)
        .pr(space::S3)
        .center_y()
        .child(text(name).font(type_::STRONG).color(p.ink).truncate().grow(1.0).min_w(0.0))
        .child(crate::views::button("side-panel-close", "close", "Close side panel", p).on_press(|s: &mut State| _ = s.close_panel()));
    let page = el()
        .key("side-panel-page")
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .native_view(&s.ext_here.panel_slot)
        .on_layout(|s: &mut State, r: [f32; 4]| s.place_panel(r[2], r[3]));
    let edge = el().w(1.0).h_full().fill(p.line);
    let body = col().grow(1.0).h_full().min_h(0.0).child(head).child(page);
    Some(row().key("side-panel").role("complementary").label("Extension side panel").w(PANEL_W).h_full().fill(p.card).child(edge).child(body))
}

/// An extension asks to reach servers from its own pages: only a yes here or in Settings lets it.
pub fn ask(s: &State, p: &Palette) -> Option<El> {
    let ask = s.ext.ask.as_ref()?;
    let button = |key: &'static str, label: &'static str, allow: bool| {
        let b = row()
            .key(key)
            .role("button")
            .label(label)
            .focusable(true)
            .h(size::BUTTON)
            .px(space::S5)
            .radius(radius::CONTROL)
            .center()
            .opacity(if allow && s.servers_guarded() { 0.5 } else { 1.0 })
            .on_press(move |s: &mut State, tx: &mut Tx| {
                s.answer_servers(allow);
                tx.animated();
            })
            .child(text(label).font(type_::BODY).color(p.ink));
        if allow { b.fill(p.hover).hover_fill(p.press) } else { b.hover_fill(p.hover) }
    };
    Some(
        col()
            .key("extension-servers")
            .role("alertdialog")
            .label(ask.title.clone())
            .focusable(true)
            .w(440.0)
            .padding(space::S6)
            .gap(space::S5)
            .radius(radius::FLOAT)
            .fill(p.float)
            .border(1.0, p.line)
            .shadow(10.0, 32.0, p.shadow)
            .anchored("toolbar", Side::Bottom, Align::Center, space::S5)
            .anchored_round()
            .transition(crate::menus::pop(Side::Bottom, Align::Center))
            .on_escape(|s: &mut State, tx: &mut Tx| {
                s.answer_servers(false);
                tx.instant();
            })
            .child(text(ask.title.clone()).font(type_::STRONG).color(p.ink).wrap())
            .child(text(ask.detail.clone()).font(type_::BODY).color(p.ink_muted).wrap())
            .child(row().gap(space::S2).child(spacer()).child(button("servers-no", "Don\u{2019}t Allow", false)).child(button("servers-yes", "Allow", true))),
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
            let item = MenuItem::with_action(label, move |s: &mut State, _| s.run_extension(ExtensionPick::Command(install.clone(), name.clone())));
            let item = item.id(id).menu("Extensions");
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
    fn only_an_extension_entry_is_picked_as_one() {
        let mut s = crate::state::tests::fresh();
        let key = TabKey { private: false, id: 1 };
        assert!(!pick_entry(&mut s, key, "copy", &MenuContext::default()));
        assert!(pick_entry(&mut s, key, "ext:abc:item:1", &MenuContext::default()));
    }
}
