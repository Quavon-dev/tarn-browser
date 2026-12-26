//! The snippets' page, and what the shell's fields and the page's menu ask of the profile's
//! snippets; a private space has none.

use browser_core::{pages, snippets};
use rune::{Color, El, Family, GrowthSpec, TextEdit, TextStyle, Tx, col, el, row, text};
use store::Id;

use super::view::{self, acts, row_tool, search};
use super::{Row, Shelf, entries, frame};
use crate::design::{Palette, space, text as type_};
use crate::icons::glyph;
use crate::menus::shared::opens_here;
use crate::settings::switch;
use crate::state::State;
use crate::tip::Tip;

pub const EXPAND: &str = "Expand ;name in the address field and the command bar";

/// The profile's snippets by name, each with its id.
pub fn snippet_items(s: &State) -> Vec<(Id, String)> {
    s.core.snippets(s.model.profile()).iter().map(|sn| (sn.id, sn.name.clone())).collect()
}

/// The text a snippet inserts.
pub fn snippet_text(s: &State, id: Id) -> Option<String> {
    s.core.snippets(s.model.profile()).iter().find(|sn| sn.id == id).map(|sn| sn.body.clone())
}

impl State {
    /// Puts a snippet in place of the `;name` just typed at the end of one of the shell's fields.
    pub fn expand_snippet(&mut self, field: fn(&mut State) -> Option<&mut TextEdit>) {
        let Some(typed) = field(self).filter(|e| e.focus == e.text.len() && e.anchor == e.focus).map(|e| e.text.to_string()) else { return };
        if let Some(text) = self.core.expand_snippet(self.model.profile(), &typed)
            && let Some(edit) = field(self)
        {
            let end = text.len();
            edit.text = text;
            edit.set_selection(end, end);
        }
    }
}

/// The widest the page gets, with its margins.
const WIDTH: f32 = 884.0;
const TITLE: TextStyle = TextStyle::new(32.0, 700.0).tracking(-0.8);
const SAYS: TextStyle = TextStyle::new(15.0, 400.0);
const NAME: TextStyle = TextStyle::new(19.0, 600.0).family(Family::Mono);
const WORDS: TextStyle = TextStyle::new(17.0, 400.0);
const LINE: f32 = 85.0;
/// A key's height, the side seen under it and the room beside its name.
const CAP: f32 = 49.0;
const CAP_SIDE: f32 = 4.0;
const CAP_PAD: f32 = 18.0;
/// How wide a character of a name is, at most.
const LETTER: f32 = 11.7;

/// A snippet's name on a key, as wide as the name.
fn cap(s: &State, name: &str, p: &Palette) -> El {
    let dark = s.drawn_dark.get();
    let shown = s.shown_theme(dark);
    let key = row().h(CAP).px(CAP_PAD).pb(2.0).radius(14.0).center_y();
    let words = text(name.to_owned()).font(NAME).truncate();
    let Some([top, bottom, side, ink]) = pages::key_cap(&shown.active.parsed.tokens, !dark, shown.plain).map(|c| c.map(Color::srgba)) else {
        return key.max_w_full().fill(p.card).border(1.0, p.line).child(words.color(p.ink));
    };
    let under = el().a11y_hidden().pin(Some(0.0), Some(CAP_SIDE), Some(0.0), Some(-CAP_SIDE)).radius(14.0).fill(side).shadow(5.0, 16.0, p.lift);
    let face = el().a11y_hidden().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).radius(14.0).gradient(top, bottom).border(0.5, p.line);
    key.max_w_full().child(under).child(face).child(words.color(ink))
}

fn snippet(s: &State, i: usize, names: f32, p: &Palette) -> El {
    let Some(Row::Entry { id, title, detail, .. }) = s.library.rows.get(i) else { return el() };
    let (id, key) = (*id, format!("entry-{id}"));
    let anchor = format!("{key}-row");
    let more_at = anchor.clone();
    let tools = [
        row_tool(format!("{key}-copy"), "copy", "Copy Text", p, move |s, tx| {
            if let Some(words) = snippet_text(s, id) {
                tx.copy(words);
            }
        }),
        row_tool(format!("{key}-edit"), "pencil", "Edit", p, move |s, tx| {
            s.open_entry(id);
            tx.instant();
        }),
        row_tool(format!("{key}-more"), "ellipsis", "Options", p, move |s, tx| entries::menu(s, id, more_at.clone(), tx)),
    ];
    let r = row()
        .key(anchor.clone())
        .role("listitem")
        .label(format!("{title}, {detail}"))
        .focusable(true)
        .hover_group()
        .w_full()
        .h(LINE - 1.0)
        .px(6.0)
        .gap(space::S5)
        .radius(14.0)
        .center_y()
        .fill(if s.library.picked == Some(i) { p.press } else { Color::TRANSPARENT })
        .hover_fill(p.hover)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            s.open_entry(id);
            tx.instant();
        })
        .child(row().w(names).child(cap(s, title, p)))
        .children((!s.narrow_page()).then(|| glyph("chevron-right", 16.0, p.ink_muted)))
        .child(text(detail.clone()).font(WORDS.lh(24.0)).color(p.ink).truncate().grow(1.0).shrink().min_w(0.0))
        .child(row().center_y().gap(space::S1).group_opacity(0.0, 1.0).children(tools));
    let r = opens_here(s, r, &anchor, move |s, at, tx| entries::menu(s, id, at, tx));
    col().w_full().h(LINE).child(r).child(el().w_full().h(1.0).fill(p.line))
}

impl State {
    /// Whether the page lists snippets or searches them, rather than being empty or closed to a
    /// private space.
    pub fn lists_snippets(&self) -> bool {
        !self.model.private() && (!matches!(&self.library.rows[..], [Row::Note(_)]) || !self.library.query.text.trim().is_empty())
    }
}

/// The snippets as keys, each beside the text it types.
pub fn page(s: &State, p: &Palette) -> El {
    let says = snippets::NOTE.split_inclusive(". ").map(|line| text(line.trim_end()).font(SAYS.lh(21.0)).color(p.ink_muted).wrap());
    let head = col().w_full().mt(34.0).items_center().child(text("Type less").font(TITLE.lh(38.0)).color(p.ink).role("heading").mb(space::S3)).children(says);
    let flip = row().h(36.0).gap(10.0).center_y().child(expand_switch(s, p)).child(text("Expand short names").font(type_::STRONG).color(p.ink));
    let find = row().w_full().flex_wrap().gap(10.0).mt(18.0).mb(26.0).center();
    let find = find.child(flip.mr(space::S5)).child(search(s, Shelf::Snippets, p)).children(acts(s, Shelf::Snippets, p));
    let mut content = vec![head, find];
    let rows = &s.library.rows;
    if let [Row::Note(note)] = &rows[..] {
        content.push(frame::empty(s, "search", note, None, p));
    } else {
        let longest = rows.iter().map(|r| if let Row::Entry { title, .. } = r { title.chars().count() } else { 0 }).max().unwrap_or(0);
        let most = if s.narrow_page() { 150.0 } else { 320.0 };
        let (names, ink) = ((longest as f32 * LETTER + 2.0 * CAP_PAD).min(most).max(if s.narrow_page() { 0.0 } else { 162.0 }), *p);
        content.push(col().key("shelf-rows").w_full().growth(GrowthSpec::default()).virtual_rows(
            rows.len(),
            LINE,
            |s: &State, i| view::row_key(s, i).into(),
            move |s: &State, i| snippet(s, i, names, &ink),
        ));
    }
    frame::page(s, Shelf::Snippets, WIDTH, content)
}

/// Whether names of snippets are expanded where they are typed.
pub fn expand_switch(s: &State, p: &Palette) -> El {
    let on = snippets::EXPAND.on(&s.core.disk);
    let flip = switch("snippet-expand".into(), on, p, move |s| {
        if !snippets::EXPAND.set(&s.core.disk, !on) {
            s.warn(browser_core::prefs::not_saved(snippets::EXPAND.key));
        }
    });
    flip.label(EXPAND).tip(snippets::EXPAND_NOTE, None)
}
