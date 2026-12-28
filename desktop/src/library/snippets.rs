// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The snippets' page, and what the shell's fields and the page's menu ask of the profile's
//! snippets; a private space has none.

use browser_core::{pages, snippets};
use rune::{Color, El, Family, GrowthSpec, TextEdit, TextStyle, Tx, col, el, row, text};
use store::Id;

use super::view::{self, row_tool};
use super::{Row, entries, frame};
use crate::design::{Palette, space};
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

const NAME: TextStyle = TextStyle::new(13.5, 600.0).family(Family::Mono);
const WORDS: TextStyle = TextStyle::new(15.0, 400.0);
const LINES: usize = 3;
/// How much of a snippet a card is given to draw its lines from.
const SHOWN: usize = 400;
const CARD: f32 = 152.0;
const GAP: f32 = 14.0;
/// The least a card needs across.
const WIDE: f32 = 250.0;
/// A key's height and the side seen under it.
const CAP: f32 = 30.0;
const CAP_SIDE: f32 = 2.0;

/// A snippet's name on a key, as wide as the name.
fn cap(s: &State, name: &str, p: &Palette) -> El {
    let dark = s.drawn_dark.get();
    let shown = s.shown_theme(dark);
    let key = row().h(CAP).px(11.0).pb(1.0).radius(9.0).center_y().max_w_full();
    let words = text(name.to_owned()).font(NAME).truncate();
    let Some([top, bottom, side, ink]) = pages::key_cap(&shown.active.parsed.tokens, !dark, shown.plain).map(|c| c.map(Color::srgba)) else {
        return key.fill(p.card).border(1.0, p.line).child(words.color(p.ink));
    };
    let under = el().a11y_hidden().pin(Some(0.0), Some(CAP_SIDE), Some(0.0), Some(-CAP_SIDE)).radius(9.0).fill(side);
    let face = el().a11y_hidden().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).radius(9.0).gradient(top, bottom).border(0.5, p.line);
    key.child(under).child(face).child(words.color(ink))
}

fn card(s: &State, i: usize, wide: f32, p: &Palette) -> Option<El> {
    let Row::Entry { id, title, detail, .. } = s.library.rows.get(i)? else { return None };
    let (id, key) = (*id, format!("entry-{id}"));
    let anchor = format!("{key}-row");
    let more_at = anchor.clone();
    let body = s.core.snippets(s.model.profile()).iter().find(|sn| sn.id == id).map(|sn| sn.body.trim().chars().take(SHOWN).collect::<String>())?;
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
    let foot = row()
        .w_full()
        .h(CAP + CAP_SIDE)
        .gap(space::S3)
        .center_y()
        .child(row().grow(1.0).shrink().min_w(0.0).child(cap(s, title, p)))
        .child(row().gap(space::S1).group_opacity(0.0, 1.0).children(tools));
    let c = s.sheet_of_page(col().size(wide, CARD).pt(18.0).pb(14.0).pl(18.0).pr(14.0), 20.0);
    let c = if s.library.picked == Some(i) { c.border(2.5, p.accent) } else { c.hover_fill(p.hover) };
    let c = c
        .key(anchor.clone())
        .role("button")
        .label(format!("{title}, {detail}"))
        .focusable(true)
        .hover_group()
        .on_press(move |s: &mut State, tx: &mut Tx| {
            s.open_entry(id);
            tx.instant();
        })
        .child(col().w_full().grow(1.0).min_h(0.0).pr(space::S2).child(text(body).font(WORDS.lh(21.0)).color(p.ink).max_lines(LINES)))
        .child(foot);
    Some(opens_here(s, c, &anchor, move |s, at, tx| entries::menu(s, id, at, tx)))
}

/// The snippets as cards: each the text it types, over the key that types it.
pub fn cards(s: &State, p: &Palette) -> El {
    let (room, count) = (s.page_width(frame::WIDTH), s.library.rows.len());
    let across = (((room + GAP) / (WIDE + GAP)) as usize).clamp(1, 3);
    let wide = (room - GAP * (across - 1) as f32) / across as f32;
    let ink = *p;
    col().key("shelf-rows").w_full().growth(GrowthSpec::default()).virtual_rows(
        count.div_ceil(across),
        CARD + GAP,
        move |s: &State, i| view::row_key(s, i * across).into(),
        move |s: &State, i| {
            let at = i * across;
            row().h(CARD + GAP).gap(GAP).children((at..(at + across).min(count)).filter_map(|ix| card(s, ix, wide, &ink)))
        },
    )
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
