// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What every page of the library shares: the floating bar with its sections, the large title with
//! what stands beside it, the surfaces its content lies on and the empty state.

use browser_core::pages::{self, Ground};
use rune::{Align, Color, El, ScrollSpec, TextStyle, Tx, col, el, row, text};

use super::Shelf;
use crate::design::{self, Palette, space, text as type_};
use crate::icons::glyph;
use crate::state::State;
use crate::tip::Tip;

/// The widest the content of a page gets, with its margins.
pub const WIDTH: f32 = 964.0;
pub const SIDE: f32 = 32.0;
/// Where the bar floats, and how much of the page's top it takes.
const BAR: f32 = 42.0;
const BAR_TOP: f32 = 10.0;
pub const TOP: f32 = BAR_TOP + BAR;
/// From this width of the page on, each section shows its name.
const NAMED: f32 = 990.0;
/// Below this width what stands beside a title goes under it.
const NARROW: f32 = 640.0;
/// How tall a title is with the line under it, and what a page's head takes with the room around it.
pub const WORDS: f32 = 56.0;
const HEAD_END: f32 = 20.0;
pub const HEAD: f32 = SIDE + WORDS + HEAD_END;
pub const TITLE: TextStyle = TextStyle::new(30.0, 700.0).tracking(-0.6);
const EMPTY: TextStyle = TextStyle::new(17.0, 600.0);
const BUTTON: f32 = 36.0;
/// Around the rows of a list, in its pane.
pub const PAD: f32 = 5.0;
/// How high the words over a part of a page are, with the room around them.
pub const LABEL: f32 = 52.0;

impl Shelf {
    /// What it lies on in place of the user's backdrop.
    pub fn ground(self) -> Option<Ground> {
        Some(match self {
            Shelf::History | Shelf::Bookmarks | Shelf::Downloads | Shelf::Snippets | Shelf::Import => return None,
            Shelf::Memory => Ground::Flat,
            Shelf::Notes => Ground::Paper,
            Shelf::Easels => Ground::Dots,
            Shelf::Snapshots => Ground::Dusk,
        })
    }

    pub fn icon(self) -> &'static str {
        match self {
            Shelf::History => "history",
            Shelf::Bookmarks => "bookmark",
            Shelf::Downloads => "circle-arrow-down",
            Shelf::Notes => "file-text",
            Shelf::Snippets => "braces",
            Shelf::Easels => "palette",
            Shelf::Snapshots => "camera",
            Shelf::Memory => "gauge",
            Shelf::Import => "file-down",
        }
    }
}

impl State {
    /// The width of the card a page lies in.
    pub fn page_room(&self) -> f32 {
        self.library.room.unwrap_or_else(|| self.card_room())
    }

    /// The same from the window's own measures.
    pub fn card_room(&self) -> f32 {
        let beside = if self.docked() { self.sidebar_width + design::size::INSET } else { 0.0 };
        self.size().map_or(WIDTH, |[w, _]| w - beside - self.beside_page())
    }

    pub fn narrow_page(&self) -> bool {
        self.page_room() < NARROW
    }

    /// How wide the content of a page is that is at most `most` wide with its margins.
    pub fn page_width(&self, most: f32) -> f32 {
        self.page_room().min(most) - 2.0 * self.page_side()
    }

    pub fn page_side(&self) -> f32 {
        if self.narrow_page() { space::S6 } else { SIDE }
    }

    /// A page's surface: a pale pane over its ground, or the theme's own with an outline.
    pub fn sheet_of_page(&self, el: El, corner: f32) -> El {
        let dark = self.drawn_dark.get();
        let shown = self.shown_theme(dark);
        let t = &shown.active.parsed.tokens;
        let [fill, edge] = pages::surface(t, !dark).map(Color::srgba);
        let el = el.radius(corner).fill(fill).border(if t.outlined() { 1.0 } else { 0.5 }, edge);
        if t.outlined() { el } else { el.shadow(2.0, 12.0, Color::srgba(0x0a19300d)) }
    }
}

/// The bar over every page of the library: its sections, the one shown marked, and the cross.
pub fn bar(s: &State, shelf: Shelf) -> El {
    let dark = s.drawn_dark.get();
    let p = s.palette(dark);
    let t = s.tokens(dark);
    let look = pages::bar(&t, !dark, s.liquid());
    let [ink, muted, accent] = [look.ink, look.muted, look.accent].map(Color::srgba);
    let line = if t.outlined() { 1.0 } else { 0.5 };
    let named = s.page_room() >= NAMED;
    let item = |key: String, label: &'static str| {
        row().key(key).role("button").label(label).focusable(true).h(BAR - 2.0 * space::S2).radius(BAR / 2.0 - space::S2).center().gap(7.0)
    };
    let sections = Shelf::ALL.map(|each| {
        let on = each == shelf;
        let words = named || on;
        let mut b = item(format!("shelf-{}", each.label()), each.label())
            .a11y_selected(on)
            .px(if words { 11.0 } else { 9.0 })
            .child(glyph(each.icon(), 15.0, if on { accent } else { muted }))
            .children(words.then(|| text(each.label()).font(type_::STRONG).color(if on { ink } else { muted })));
        if !words {
            b = b.tip(each.label(), None);
        }
        let b =
            if on { b.fill(Color::srgba(look.chosen)).border(line, Color::srgba(look.chosen_edge)).shadow(1.0, 4.0, p.lift) } else { b.hover_fill(p.hover) };
        b.on_press(move |s: &mut State, tx: &mut Tx| {
            s.show_shelf(each);
            tx.instant();
        })
    });
    let close = item("shelf-close".into(), "Close library")
        .w(BAR - 2.0 * space::S2)
        .tip("Close library", None)
        .hover_fill(p.hover)
        .child(glyph("close", 15.0, muted))
        .on_press(|s: &mut State, tx: &mut Tx| {
            s.close_shelf();
            tx.instant();
        });
    let sheet = row().key("library-bar").role("toolbar").label("Library").h(BAR).px(space::S2).gap(space::S1).center_y();
    let sheet = sheet.radius(BAR / 2.0).fill(Color::srgba(look.fill)).border(line, Color::srgba(look.edge));
    let sheet = sheet.shadow(10.0, 30.0, p.shadow.alpha(p.shadow.a * 0.7)).children(sections).child(close);
    let sheet = if s.liquid() { sheet.backdrop_blur(rune::BackdropBlur::new(22.0)) } else { sheet };
    row().pin(Some(0.0), Some(BAR_TOP), Some(0.0), None).h(BAR).center().child(sheet)
}

/// A page of the library: `content`, at most `width` wide, scrolls under the bar.
pub fn page(s: &State, shelf: Shelf, width: f32, content: Vec<El>) -> El {
    let inner = col().w_full().max_w(width).px(s.page_side()).pb(SIDE).children(content);
    let scroll =
        col().key(format!("shelf-list-{}", shelf.label())).grow(1.0).w_full().min_h(0.0).items_center().pt(TOP).scroll(ScrollSpec::default()).child(inner);
    shell(s, shelf, scroll)
}

/// A page whose `body` fills the room itself.
pub fn shell(s: &State, shelf: Shelf, body: El) -> El {
    col()
        .key("library")
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .on_layout(|s: &mut State, [_, _, w, _]: [f32; 4]| s.library.room = Some(w))
        .child(body)
        .child(bar(s, shelf))
}

/// What fills the room under the bar.
pub fn below_bar(body: El) -> El {
    col().grow(1.0).w_full().min_h(0.0).items_center().pt(TOP + space::S6).child(body)
}

/// A page's large title, a line under it, a way back above it, and what stands at the end.
pub fn head(s: &State, title: &str, sub: Option<String>, back: Option<El>, acts: Vec<El>, p: &Palette) -> El {
    let narrow = s.narrow_page();
    let words = col()
        .min_w(0.0)
        .children(back)
        .child(text(title.to_owned()).font(TITLE.lh(33.0)).color(p.ink).role("heading").truncate())
        .children(sub.map(|sub| text(sub).font(type_::BODY.lh(18.0)).color(p.ink_muted).wrap().mt(5.0)));
    let acts = row().gap(10.0).center_y().children(acts);
    let head = if narrow {
        col().gap(space::S5).child(words.w_full()).child(acts.w_full().flex_wrap())
    } else {
        row().gap(10.0).items_end().child(words.min_h(WORDS).grow(1.0).shrink()).child(acts)
    };
    head.w_full().mt(SIDE).mb(HEAD_END)
}

/// The way back above a title.
pub fn back(key: &'static str, label: String, says: &'static str, p: &Palette, act: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    row()
        .key(key)
        .role("button")
        .label(says)
        .focusable(true)
        .h(design::size::BUTTON)
        .gap(space::S3)
        .center_y()
        .on_press(act)
        .child(glyph("chevron-left", 14.0, p.accent))
        .child(text(label).font(type_::STRONG).color(p.accent).truncate().shrink().min_w(0.0))
}

/// A button beside a page's title.
pub fn button(s: &State, key: impl Into<String>, icon: Option<&'static str>, label: &str, p: &Palette, act: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    let b = row().key(key.into()).role("button").label(label.to_owned()).focusable(true).h(BUTTON).px(15.0).gap(7.0).center();
    s.sheet_of_page(b, BUTTON / 2.0)
        .hover_fill(p.hover)
        .on_press(act)
        .children(icon.map(|icon| glyph(icon, 15.0, p.ink)))
        .child(text(label.to_owned()).font(type_::STRONG).color(p.ink))
}

/// `button` with its icon alone.
pub fn round_button(s: &State, key: &'static str, icon: &'static str, label: &'static str, p: &Palette, act: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    let b = row().key(key).role("button").label(label).focusable(true).size(BUTTON, BUTTON).center();
    s.sheet_of_page(b, BUTTON / 2.0).hover_fill(p.hover).on_press(act).tip(label, None).child(glyph(icon, 15.0, p.ink))
}

/// `button` inside a row or card.
pub fn small_button(s: &State, key: String, icon: &'static str, label: &str, p: &Palette, act: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    button(s, key, Some(icon), label, p, act).h(30.0).px(space::S5).radius(15.0)
}

/// `button` for what a page is there for.
pub fn main_button(s: &State, key: &'static str, icon: Option<&'static str>, label: &str, act: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    let shown = s.shown_theme(s.drawn_dark.get());
    let t = &shown.active.parsed.tokens;
    let (fill, ink) = (Color::srgba(t.accent), Color::srgba(t.on_accent()));
    row()
        .key(key)
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .h(BUTTON)
        .radius(BUTTON / 2.0)
        .px(15.0)
        .gap(7.0)
        .center()
        .fill(fill)
        .hover_fill(Color::srgba(t.accent_hover()))
        .on_press(act)
        .children(icon.map(|icon| glyph(icon, 15.0, ink)))
        .child(text(label.to_owned()).font(type_::STRONG).color(ink))
}

/// The round field a page is searched with.
pub fn search(s: &State, field: El, p: &Palette) -> El {
    let r = row().h(BUTTON).px(13.0).gap(9.0).center_y().child(glyph("search", 15.0, p.ink_muted)).child(field.grow(1.0).min_w(0.0));
    let r = if s.narrow_page() { r.grow(1.0).min_w(160.0) } else { r.w(230.0) };
    s.sheet_of_page(r, BUTTON / 2.0)
}

/// The words over a part of a page, and a quiet one at its end.
pub fn label(words: &str, end: Option<String>, p: &Palette) -> El {
    row()
        .w_full()
        .h(LABEL)
        .pb(10.0)
        .px(space::S2)
        .items_end()
        .child(text(words.to_owned()).font(type_::HEADER).color(p.ink_muted).role("heading"))
        .children(end.map(|end| row().grow(1.0).justify_end().child(text(end).font(type_::BODY).color(p.ink_muted))))
}

/// What a page shows while it has nothing: a sign, a title and what to do.
pub fn empty(s: &State, icon: &'static str, title: &str, says: Option<&str>, p: &Palette) -> El {
    let tile = s.sheet_of_page(el().size(64.0, 64.0).center().mb(space::S5).child(glyph(icon, 27.0, p.accent)), 22.0);
    col()
        .key("page-empty")
        .w_full()
        .py(92.0)
        .gap(space::S3)
        .items_center()
        .child(tile)
        .child(text(title.to_owned()).font(EMPTY).color(p.ink).align(Align::Center).wrap())
        .children(says.map(|says| text(says.to_owned()).font(type_::BODY.lh(19.0)).color(p.ink_muted).align(Align::Center).max_w(370.0).wrap()))
}
