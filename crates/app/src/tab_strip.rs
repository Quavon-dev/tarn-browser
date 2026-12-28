// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, MouseButton, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px,
};
use ui::controls::{chrome_button, icon_button, tab_stop, tooltip};
use ui::glide::spot;
use ui::icon::Icon;
use ui::motion::{TAB_IN, TAB_OUT, animate_linear, phase, spring};
use ui::text::{OneLine, bounded_title};
use ui::theme::Theme;

use crate::address::{hover_key, hover_watch};
use crate::browser::{Browser, TabKey};
use crate::sidebar::{SIDEBAR_MARGIN, active_weight, keyboard_row, tab_glyph, tab_icon, text_size, waiting_badge};
use crate::tabs::display_title;

/// The width a tab grows to.
fn tab_width() -> f32 {
    if Theme::floats() { 210. } else { 200. }
}
const MIN_TAB_WIDTH: f32 = 148.;
const GAP: f32 = 8.;

/// Tabs on top: the pinned tabs as icons, then the others, in a strip above the page.
pub fn render(b: &mut Browser, window: &mut Window, cx: &mut Context<Browser>) -> AnyElement {
    let strip = browser_core::sidebar::strip(&b.model);
    let pinned: Vec<(Option<TabKey>, AnyElement)> = strip.pinned.iter().filter_map(|k| Some((Some(*k), chip(b, *k, true, cx)?))).collect();
    // Open tabs take the odd slots; a closed tab folds shut in the even slot after the open tab
    // that came before it, so several closing at once each keep their place.
    let mut tabs: Vec<(usize, Option<TabKey>, AnyElement)> =
        strip.tabs.iter().enumerate().filter_map(|(ix, k)| Some((2 * ix + 1, Some(*k), chip(b, *k, false, cx)?))).collect();
    let group_of = |k: &TabKey| b.model.tab(*k).map(|o| (o.group_id, o.position));
    for t in b.strip_leaving() {
        let after = strip.tabs.iter().rposition(|k| group_of(k).is_some_and(|(g, p)| g == t.group_id && p < t.position));
        // First of its group: before the group's next tab, else at the end of where loose tabs go.
        let first = strip.tabs.iter().position(|k| group_of(k).is_some_and(|(g, _)| g == t.group_id));
        // A group's last tab: after the tabs of the groups listed before it, which lead the strip.
        let earlier = |g: Option<store::Id>| match (g, t.group_id) {
            (Some(g), Some(own)) => {
                let at = |id| b.model.groups.iter().position(|x| x.id == id);
                at(own).is_none_or(|own| at(g).is_some_and(|g| g < own))
            }
            (Some(_), None) => true,
            (None, _) => false,
        };
        let slot = match (after, first) {
            (Some(ix), _) => 2 * ix + 2,
            (None, Some(ix)) => 2 * ix,
            (None, None) => strip.tabs.iter().rposition(|k| group_of(k).is_some_and(|(g, _)| earlier(g))).map_or(0, |ix| 2 * ix + 2),
        };
        tabs.push((slot, None, leaving_chip(b, t)));
    }
    tabs.sort_by_key(|(slot, _, _)| *slot);
    let flat = b.top_panel();
    let separator = !flat && !strip.pinned.is_empty() && !strip.tabs.is_empty();
    let growing = b.model.active.is_some_and(|k| b.motion.entering.iter().any(|(id, at)| *id == k.id && at.elapsed() < TAB_IN));
    let width = b.strip_scroll.bounds().size.width;
    if b.strip_revealed != b.model.active || growing || b.strip_width != width {
        // GPUI applies a scroll request against the width measured in the previous frame, so a
        // reveal repeats until the strip's width has settled.
        if width > px(0.) && b.strip_width == width {
            b.strip_revealed = b.model.active;
        } else {
            b.strip_width = width;
            window.on_next_frame(|window, _| window.refresh());
        }
        let keys = pinned.iter().map(|(k, _)| *k).chain(separator.then_some(None)).chain(tabs.iter().map(|(_, k, _)| *k));
        if let Some(ix) = keys.into_iter().position(|k| k.is_some() && k == b.model.active) {
            b.strip_scroll.scroll_to_item(ix);
        }
    }
    let pinned = pinned.into_iter().map(|(_, chip)| chip);
    let tabs = tabs.into_iter().map(|(_, _, tab)| tab);
    let plus = tab_stop(if flat { chrome_button("strip-new-tab", Icon::Plus, true) } else { icon_button("strip-new-tab", Icon::Plus, true) })
        .tooltip(crate::shortcuts::tip("New Tab", &crate::NewTab))
        .on_click(cx.listener(|b, _, window, cx| b.new_tab_page(window, cx)));
    let strip = tab_track(
        "strip-glide",
        div()
            .id("tab-strip")
            .track_scroll(&b.strip_scroll)
            .map(|d| if flat { d.flex_1().min_w_0() } else { d.flex_none().px(px(SIDEBAR_MARGIN)).pb(px(SIDEBAR_MARGIN)) })
            .flex()
            .items_center()
            .gap_1()
            .overflow_x_scroll()
            .text_size(px(text_size())),
    )
    .children(pinned)
    .when(separator, |d| d.child(div().flex_none().w(px(1.)).h(px(Theme::tab_row() - 10.)).mx_1().bg(Theme::separator())))
    .children(tabs);
    match flat {
        true => div().flex_none().px(px(SIDEBAR_MARGIN)).flex().items_center().gap_1().child(strip).child(plus).into_any_element(),
        false => strip.child(plus).into_any_element(),
    }
}

pub(crate) fn pill() -> gpui::Div {
    let radius = Theme::radius_row();
    let shape = div().rounded(px(radius));
    if Theme::floats() && Theme::tokens().glass > 0 {
        return shape.bg(Theme::selected());
    }
    ui::glass::control(ui::controls::Depth::raised(shape.bg(Theme::lifted()).shadow(Theme::lifted_shadow()), radius), radius)
}

/// Tabs in a row or a list: the active tab's pill and the pointer's highlight glide from tab to tab.
pub(crate) fn tab_track<E: IntoElement + 'static>(id: &'static str, tabs: E) -> ui::glide::Track<E> {
    let radius = Theme::radius_row();
    ui::glide::track(id, tabs).pill(pill).hover(move || div().rounded(px(radius)).bg(Theme::hover()))
}

/// The height of a tab in the strip and its width without a title.
pub(crate) fn chip_size(flat: bool) -> (f32, f32) {
    if flat { (Theme::tab_row() - 2., 30.) } else { (Theme::tab_row(), Theme::tab_row() + 6.) }
}

fn chip(b: &Browser, key: TabKey, pinned: bool, cx: &mut Context<Browser>) -> Option<AnyElement> {
    let t = b.model.tab(key)?;
    let flat = b.top_panel();
    // The panel has the room to name a pinned tab.
    let bare = pinned && (!flat || t.kind == store::TabKind::Tile);
    let (height, square) = chip_size(flat);
    let active = b.model.active == Some(key);
    let title: SharedString = display_title(t).into();
    let asleep = b.sleeping(key) && !active;
    let faded = asleep && (!Theme::floats() || b.pref(crate::prefs::Pref::DimSleeping));
    let hovered = b.strip_hovered == Some(key);
    let row = keyboard_row(div().id(("strip-tab", key.id as u64)), move |b, w, cx| b.tab_menu(key, w, cx), cx)
        .h(px(height))
        .flex()
        .items_center()
        .gap(px(GAP))
        .rounded(px(Theme::radius_row()))
        .cursor_pointer()
        .relative()
        .child(spot(active, Theme::radius_row()))
        .when(!bare, |d| d.child(hover_watch(b, hovered, move |b, on| hover_key(&mut b.strip_hovered, key, on), cx)))
        .child(tab_icon(b, &t.url, tab_glyph(), faded))
        .on_click(cx.listener(move |b, _, window, cx| b.switch_to(key, window, cx)))
        .on_mouse_down(MouseButton::Right, cx.listener(move |b, _, window, cx| b.tab_menu(key, window, cx)));
    let row = if bare {
        row.flex_none()
            .w(px(square))
            .justify_center()
            .tooltip(tooltip(title, None))
            .children(waiting_badge(b, key).map(|badge| badge.absolute().top(px(2.)).right(px(2.))))
    } else {
        row.flex_1()
            .min_w(px(MIN_TAB_WIDTH))
            .max_w(px(tab_width()))
            .pl_2p5()
            .pr_1()
            .child(
                div()
                    .flex_1()
                    .text_color(if asleep { Theme::asleep() } else { Theme::text() })
                    .when(active, |d| d.font_weight(active_weight()))
                    .one_line(SharedString::from(bounded_title(&title))),
            )
            .children(waiting_badge(b, key))
            .child(
                icon_button(("strip-close", key.id as u64), Icon::Close, true)
                    .tab_stop(false)
                    .overflow_hidden()
                    // Hidden, the button and its gap give the title the whole tab.
                    .when(!active && !hovered, |d| d.w(px(0.)).ml(px(-GAP)).opacity(0.))
                    .tooltip(crate::shortcuts::tip("Close Tab", &crate::CloseTab))
                    .on_click(cx.listener(move |b, _, window, cx| {
                        cx.stop_propagation();
                        b.close_tab(key, window, cx);
                    })),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |b, _, window, cx| {
                    cx.stop_propagation();
                    b.close_tab(key, window, cx);
                }),
            )
    };
    let reduce = ui::motion::reduced();
    if !b.motion.entering.iter().any(|(id, _)| *id == key.id) {
        return Some(row.into_any_element());
    }
    // A new tab opens out from nothing beside its neighbours, then its title fades in.
    let (min, max) = if bare { (square, square) } else { (MIN_TAB_WIDTH, tab_width()) };
    Some(animate_linear(row, ("strip-in", key.id as u64), TAB_IN, reduce, move |el, p| {
        let open = spring(phase(p, 0., 0.6));
        el.min_w(px(min * open)).max_w(px(max * open)).overflow_hidden().opacity(spring(phase(p, 0.2, 1.)))
    }))
}

/// A closed tab's chip folding shut where it was.
fn leaving_chip(b: &Browser, t: &store::Tab) -> AnyElement {
    let chip = div()
        .h(px(chip_size(b.top_panel()).0))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(GAP))
        .pl_2p5()
        .overflow_hidden()
        .text_color(Theme::muted())
        .child(tab_icon(b, &t.url, tab_glyph(), false))
        .child(div().flex_1().one_line(SharedString::from(bounded_title(&display_title(t)))));
    animate_linear(chip, ("strip-out", t.id as u64), TAB_OUT, false, |el, p| {
        let (gone, close) = (spring(phase(p, 0., 0.6)), spring(phase(p, 0.3, 1.)));
        el.opacity(1. - gone).w(px(MIN_TAB_WIDTH * (1. - close)))
    })
}
