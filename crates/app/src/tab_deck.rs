// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::gesture::{DeckKey, deck_key, opens_deck};
use gpui::{
    AnyElement, Context, Div, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, ScrollDelta, ScrollWheelEvent, SharedString,
    StatefulInteractiveElement, Styled, TouchPhase, Window, div, prelude::FluentBuilder, px,
};
use ui::controls::{icon_button, tab_stop};
use ui::icon::{ICON_MEDIUM, Icon};
use ui::text::{OneLine, bounded_title};
use ui::theme::{TEXT, TEXT_SMALL, Theme};

use crate::browser::Browser;
use crate::prefs::Pref;
use crate::sidebar::tab_icon;
use crate::tabs::display_title;

const CARD_WIDTH: f32 = 220.;
const CARD_HEIGHT: f32 = 132.;
const GAP: f32 = 12.;
const SHEET_PADDING: f32 = 8.;
const SHEET_BORDER: f32 = 1.;
const PADDING: f32 = 24.;

/// The gestures bar under the page: the tab deck, the active tab and a new tab. Swiping sideways
/// on it switches tabs as the toolbar's address does; swiping up opens the deck.
pub fn render_bar(b: &Browser, cx: &mut Context<Browser>) -> AnyElement {
    let count = order(b).len();
    let active = b.model.active_tab().map(|t| (t.url.clone(), SharedString::from(bounded_title(&display_title(t)))));
    let current = div()
        .id("gestures-active")
        .flex_1()
        .min_w_0()
        .h(px(Theme::tab_row()))
        .flex()
        .items_center()
        .justify_center()
        .gap_2()
        .px_3()
        .rounded(px(Theme::radius_row()))
        .cursor_pointer()
        .hover(|d| d.bg(Theme::hover()))
        .when_some(active, |d, (url, title)| d.child(tab_icon(b, &url, ICON_MEDIUM, false)).child(div().min_w_0().one_line(title)))
        .on_click(cx.listener(|b, _, window, cx| b.toggle_tab_deck(window, cx)));
    div()
        .id("gestures-bar")
        .flex_none()
        .flex()
        .items_center()
        .gap_1()
        .px_2()
        .py_1()
        .text_size(px(TEXT))
        .on_scroll_wheel(cx.listener(|b, e: &ScrollWheelEvent, window, cx| b.bar_swipe(e, window, cx)))
        .child(
            tab_stop(icon_button("gestures-deck", Icon::LayoutGrid, true))
                .tooltip(ui::controls::tooltip(format!("Show All Tabs ({count})"), None))
                .on_click(cx.listener(|b, _, window, cx| b.toggle_tab_deck(window, cx))),
        )
        .child(current)
        .child(
            tab_stop(icon_button("gestures-new-tab", Icon::Plus, true))
                .tooltip(crate::shortcuts::tip("New Tab", &crate::NewTab))
                .on_click(cx.listener(|b, _, window, cx| b.new_tab_page(window, cx))),
        )
        .into_any_element()
}

/// The open tabs as cards over the page, while the deck is open.
pub fn render_deck(b: &mut Browser, window: &mut Window, cx: &mut Context<Browser>) -> Option<gpui::Stateful<Div>> {
    let keys = order(b);
    let selected = b.deck?.min(keys.len().saturating_sub(1));
    b.deck = Some(selected);
    let content = f32::from(b.address.content.get().size.width);
    let width = if content > 0. { content } else { f32::from(window.viewport_size().width) };
    b.deck_columns = columns(width - 2. * (SHEET_PADDING + SHEET_BORDER));
    let cards = keys.iter().enumerate().filter_map(|(ix, key)| {
        let t = b.model.tab(*key)?;
        let key = *key;
        let host = browser_core::command::display_host(&t.url);
        let picked = ix == selected;
        Some(
            div()
                .id(("deck-card", key.id as u64))
                .w(px(CARD_WIDTH))
                .h(px(CARD_HEIGHT))
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .rounded(px(Theme::radius_card()))
                .bg(Theme::panel())
                .border_2()
                .border_color(if picked { Theme::accent() } else { Theme::separator() })
                .cursor_pointer()
                .hover(|d| d.bg(Theme::hover()))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(tab_icon(b, &t.url, ICON_MEDIUM, false))
                        .child(div().flex_1().min_w_0().font_weight(FontWeight::MEDIUM).one_line(SharedString::from(bounded_title(&display_title(t)))))
                        .child(
                            icon_button(("deck-close", key.id as u64), Icon::Close, true)
                                .tab_stop(false)
                                .tooltip(crate::shortcuts::tip("Close Tab", &crate::CloseTab))
                                .on_click(cx.listener(move |b, _, window, cx| {
                                    cx.stop_propagation();
                                    b.close_tab(key, window, cx);
                                })),
                        ),
                )
                .child(div().flex_1().flex().items_center().justify_center().child(tab_icon(b, &t.url, ICON_MEDIUM * 2.5, false)))
                .child(div().text_size(px(TEXT_SMALL)).text_color(Theme::muted()).one_line(SharedString::from(host)))
                .on_click(cx.listener(move |b, _, window, cx| b.open_from_deck(key, window, cx))),
        )
    });
    Some(
        div()
            .id("tab-deck")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(PADDING))
            .text_size(px(TEXT))
            .child(ui::controls::caption(format!("{} tabs", keys.len())).pb_2())
            .child(div().flex().flex_wrap().gap(px(GAP)).children(cards)),
    )
}

/// Every tab, those of a collapsed folder or group too, as the strip lists them with the sidebar hidden.
pub(crate) fn order(b: &Browser) -> Vec<crate::browser::TabKey> {
    let strip = browser_core::sidebar::strip(&b.model);
    strip.pinned.into_iter().chain(strip.tabs).filter(|k| b.model.tab(*k).is_some()).collect()
}

fn columns(width: f32) -> usize {
    (((width - 2. * PADDING + GAP) / (CARD_WIDTH + GAP)).floor() as usize).max(1)
}

impl Browser {
    /// The deck covers the page like the shortcuts sheet, so the web view is hidden under it.
    pub fn toggle_tab_deck(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = self.deck.is_none();
        self.close_command(window, cx);
        if !open {
            return;
        }
        let keys = order(self);
        self.deck = Some(keys.iter().position(|k| Some(*k) == self.model.active).unwrap_or(0));
        if let Some(view) = self.active_view() {
            view.set_visible(false);
        }
        if let Some(host) = &self.host {
            host.focus();
        }
        window.focus(&self.focus);
        cx.notify();
    }

    fn open_from_deck(&mut self, key: crate::browser::TabKey, window: &mut Window, cx: &mut Context<Self>) {
        self.close_command(window, cx);
        self.switch_to(key, window, cx);
    }

    pub(crate) fn deck_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(selected) = self.deck else { return };
        let m = e.keystroke.modifiers;
        if m.control || m.platform || m.alt || m.function || window.context_stack().iter().any(|c| c.contains("TextInput")) {
            return;
        }
        let keys = order(self);
        let Some(answer) = deck_key(&e.keystroke.key, e.is_held, selected, keys.len(), self.deck_columns) else { return };
        cx.stop_propagation();
        match answer {
            DeckKey::Select(ix) => self.deck = Some(ix),
            DeckKey::Open(ix) => self.open_from_deck(keys[ix], window, cx),
            DeckKey::Close(ix) => self.close_tab(keys[ix], window, cx),
        }
        cx.notify();
    }

    /// Sideways, the bar switches tabs as the address does; a swipe up, on a trackpad that reports
    /// its touch phases, opens the deck.
    fn bar_swipe(&mut self, event: &ScrollWheelEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.toolbar_swipe(event, true, window, cx);
        let ScrollDelta::Pixels(delta) = event.delta else { return };
        if !self.pref(Pref::Gestures) {
            return;
        }
        match event.touch_phase {
            TouchPhase::Started => self.deck_pull = (0., 0.),
            TouchPhase::Moved => {
                let sign = if engine::menu::natural_scrolling() { 1. } else { -1. };
                self.deck_pull = (self.deck_pull.0 + f32::from(delta.x), self.deck_pull.1 + sign * f32::from(delta.y));
            }
            TouchPhase::Ended => {
                if self.deck.is_none() && opens_deck(std::mem::take(&mut self.deck_pull)) {
                    self.toggle_tab_deck(window, cx);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_deck_fits_as_many_cards_as_the_page_holds() {
        assert_eq!(super::columns(0.), 1);
        assert_eq!(super::columns(2. * super::PADDING + super::CARD_WIDTH), 1);
        assert_eq!(super::columns(2. * super::PADDING + 3. * super::CARD_WIDTH + 2. * super::GAP), 3);
    }
}
