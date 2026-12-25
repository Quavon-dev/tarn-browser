// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use nsh_core::keymap::When;
use nsh_core::prelude::*;

use crate::controls::{icon_button, icon_pill, pressable, site_tile, surface};
use crate::icons;
use crate::motion;
use crate::theme::{Paint, RADIUS_PANEL, RADIUS_TILE, TEXT_SMALL, TEXT_TITLE, Theme};

const CARD_WIDTH: f32 = 168.;
const ICON: f32 = 40.;
/// Cards on the strip's one row.
pub const PER_ROW: usize = 5;
const RING: f32 = 4.;
const GAP: f32 = 12.;
/// A card's width in the tab deck, ring included, and the gap between cards.
pub const DECK_CARD: f32 = CARD_WIDTH + 2. * RING;
pub const DECK_GAP: f32 = GAP;
const DECK_PADDING: f32 = 24.;

pub struct Card {
    pub icon: Option<String>,
    pub host: String,
    pub title: String,
    /// A picture of the tab's page, shown in place of its site icon.
    pub snapshot: Option<String>,
}

/// The recent-tab switcher's strip on a panel, with the selected tab's title and host spelled out
/// under it and `hint` below: Return switches to the `selected` card, a click to the card clicked
/// (`pick`), Esc cancels.
pub fn strip(
    cards: Vec<Card>,
    selected: usize,
    hint: &str,
    pick: impl Fn(usize) + Clone + 'static,
    commit: impl Fn() + 'static,
    cancel: impl Fn() + 'static,
) -> View {
    // NSH matches modifiers exactly, and Ctrl is usually still held here.
    let always = KeyOptions { when: When::Always, for_focus: true, ..KeyOptions::default() };
    let (commit, cancel) = (std::rc::Rc::new(commit), std::rc::Rc::new(cancel));
    for held in ["", "ctrl+", "ctrl+shift+"] {
        let (commit, cancel) = (commit.clone(), cancel.clone());
        on_key_with(&format!("{held}enter"), always, move |_| commit());
        on_key_with(&format!("{held}escape"), always, move |_| cancel());
    }
    let detail = cards.get(selected).map(|card| {
        view()
            .items_center()
            .gap(px(2.))
            .child(text(card.title.clone()).text_size(px(TEXT_TITLE)).font_weight(FontWeight::SEMIBOLD).text_color(Theme::text()).number_of_lines(1_u32))
            .child(text(card.host.clone()).text_size(px(TEXT_SMALL)).text_color(Theme::muted()).number_of_lines(1_u32))
    });
    let cards: Vec<AnyElement> = cards
        .into_iter()
        .enumerate()
        .map(|(ix, card)| {
            let pick = pick.clone();
            tile(card, ix == selected, move || pick(ix)).flex_1().min_w(px(0.)).max_w(px(DECK_CARD)).into_element()
        })
        .collect();
    view().absolute().inset_0().z_index(10).items_center().justify_center().p_6().test_id("tab-switcher").bg(Rgba { r: 0., g: 0., b: 0., a: 0.35 }).child(
        surface(RADIUS_PANEL)
            .w_full()
            .max_w(px((CARD_WIDTH + 2. * RING + GAP) * PER_ROW as f32 + 40.))
            .p(px(20.))
            .gap(px(14.))
            .items_center()
            .child(view().w_full().flex_row().justify_center().gap(px(GAP)).children(cards))
            .children(detail)
            .child(text(hint.to_owned()).text_size(px(TEXT_SMALL)).text_color(Theme::muted())),
    )
}

/// A tab's card: its page's picture or site icon, ringed while `on`, over its title.
fn tile(card: Card, on: bool, press: impl Fn() + 'static) -> nsh_base::ButtonElement {
    let still = view()
        .w_full()
        .aspect_ratio(16. / 10.)
        .rounded(px(RADIUS_TILE))
        .bg(Theme::panel())
        .border_1()
        .border_color(Theme::surface_edge())
        .items_center()
        .justify_center()
        .overflow_hidden()
        .opacity(if on { 1. } else { 0.72 });
    let still = match card.snapshot {
        Some(png) => still.child(image(png).w_full().h_full().object_fit(ResizeMode::Cover)),
        None => still.child(site_tile(card.icon, &card.host, ICON)),
    };
    let still = view()
        .p(px(RING))
        .rounded(px(RADIUS_TILE + RING))
        .border_2()
        .border_color(Rgba { a: if on { 1. } else { 0. }, ..Theme::accent() })
        .bg(Rgba { a: if on { 0.14 } else { 0. }, ..Theme::accent() })
        .child(still);
    let title = text(card.title.clone())
        .text_size(px(TEXT_SMALL))
        .text_color(if on { Theme::text() } else { Theme::muted() })
        .font_weight(if on { FontWeight::MEDIUM } else { FontWeight::NORMAL })
        .number_of_lines(1_u32)
        .px(px(RING + 2.));
    pressable(card.title, press).flex_col().gap_1().child(still).child(title)
}

/// The tab deck over the page: every tab as a card in rows, the `selected` one ringed, each with
/// a close button, and a New Tab pill that `focus` reaches. `columns` hears the width the rows
/// have.
pub fn deck(
    cards: Vec<Card>,
    selected: usize,
    focus: &ElementRef,
    pick: impl Fn(usize) + Clone + 'static,
    close: impl Fn(usize) + Clone + 'static,
    new_tab: impl Fn() + 'static,
    columns: impl Fn(f32) + 'static,
) -> View {
    let count = cards.len();
    let cards: Vec<AnyElement> = cards
        .into_iter()
        .enumerate()
        .map(|(ix, card)| {
            let (pick, close) = (pick.clone(), close.clone());
            let name = format!("Close {}", card.title);
            view()
                .relative()
                .w(px(DECK_CARD))
                .bind_motion(&motion::stagger_in(ix))
                .child(tile(card, ix == selected, move || pick(ix)))
                .child(icon_button(icons::icon(icons::CLOSE, 12.), name, move || close(ix)).absolute().top(px(RING + 4.)).right(px(RING + 4.)))
                .into_element()
        })
        .collect();
    let head = view()
        .flex_row()
        .items_center()
        .justify_between()
        .child(
            text(if count == 1 { "1 tab".to_owned() } else { format!("{count} tabs") })
                .text_size(px(TEXT_TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(Theme::text()),
        )
        .child(icon_pill(icons::PLUS, "New Tab", new_tab).element_ref(focus));
    view().absolute().inset_0().z_index(10).test_id("tab-deck").paint(Theme::backdrop()).bind_motion(&motion::fade_in()).child(
        scroll().flex_1().child(
            view()
                .p(px(DECK_PADDING))
                .gap(px(16.))
                .child(head)
                .child(view().flex_row().flex_wrap().gap(px(DECK_GAP)).on_layout(move |b: &Bounds<Points>| columns(b.size.width.0)).children(cards))
                .child(text("Arrows to move · Return to open · Delete to close · Esc to go back").text_size(px(TEXT_SMALL)).text_color(Theme::muted())),
        ),
    )
}
