// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The card every question and warning of Tarn's is drawn on.

use gpui::{
    AnyElement, Context, Div, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement, Rgba, SharedString, Stateful, StatefulInteractiveElement,
    Styled, Window, div, px,
};
use ui::controls::{lit_secure_surface, secure_answer, segment, segmented, tab_stop, tinted_tile};
use ui::icon::Icon;
use ui::theme::{Elevation, Secure, TEXT, TEXT_SMALL, Theme};

use crate::browser::{Browser, TabKey};

pub(crate) const WIDTH: f32 = 356.;
pub(crate) const RADIUS: f32 = 22.;
const PAD: f32 = 18.;
const EDGE: f32 = 10.;

pub(crate) fn head(glyph: Icon, color: Rgba, title: impl Into<SharedString>, site: impl Into<SharedString>) -> Div {
    div().flex().items_center().gap(px(14.)).child(tinted_tile(glyph, 46., color)).child(
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(div().text_size(px(16.)).line_height(px(20.)).font_weight(FontWeight::SEMIBOLD).child(title.into()))
            .child(div().text_color(Secure::muted()).child(site.into())),
    )
}

pub(crate) fn words(text: impl Into<SharedString>) -> Div {
    div().text_color(Secure::muted()).line_height(px(TEXT * 1.45)).child(text.into())
}

/// The page's own words: long ones scroll, so the origin and the answers stay in view.
pub(crate) fn message(text: String) -> Stateful<Div> {
    div().id("prompt-message").max_h(px(220.)).overflow_y_scroll().child(words(text))
}

pub(crate) fn note(text: impl Into<SharedString>) -> Div {
    words(text).text_size(px(TEXT_SMALL)).line_height(px(TEXT_SMALL * 1.45))
}

pub(crate) fn answers(buttons: impl IntoIterator<Item = Stateful<Div>>) -> Div {
    div().flex().gap(px(8.)).children(buttons.into_iter().map(|b| b.flex_1().min_w_0()))
}

pub(crate) fn answer(id: impl Into<ElementId>, text: impl Into<SharedString>, main: bool) -> Stateful<Div> {
    secure_answer(id, text, main)
}

pub(crate) fn choice(id: &'static str, text: &'static str, on: bool) -> ui::motion::Hover<Stateful<Div>> {
    segment(id, text, on).flex_1().justify_center().h(px(28.))
}

pub(crate) fn choices(id: &'static str, segments: impl IntoIterator<Item = ui::motion::Hover<Stateful<Div>>>) -> impl IntoElement {
    segmented(id).w_full().children(segments)
}

/// A way on that the answers do not offer.
pub(crate) fn onward(id: &'static str, text: impl Into<SharedString>) -> Stateful<Div> {
    secure_answer(id, text, false).w_full()
}

/// A quiet way out under the answers.
pub(crate) fn aside(id: &'static str, text: &'static str) -> Stateful<Div> {
    tab_stop(div().id(id)).mx_auto().cursor_pointer().text_size(px(TEXT_SMALL)).text_color(Secure::muted()).hover(|s| s.text_color(Secure::text())).child(text)
}

pub(crate) fn card(rows: impl IntoIterator<Item = AnyElement>, alarms: bool) -> Div {
    let shadow = Elevation::Popover.offset_blur();
    let shape = match Theme::floats() {
        true => ui::glass::question_card(div().rounded(px(RADIUS)), RADIUS, shadow, alarms),
        false => lit_secure_surface(RADIUS, shadow),
    };
    shape
        .flex_none()
        .w(px(WIDTH))
        .max_w_full()
        .p(px(PAD))
        .flex()
        .flex_col()
        .gap(px(14.))
        .occlude()
        .text_size(px(TEXT))
        .text_color(Secure::text())
        .font_family(ui::theme::SYSTEM_FONT)
        .children(rows)
}

/// The card on glass, or without it on an `opaque` pane, whose fill would hide the system's glass.
fn sheet(opaque: bool, alarms: bool, rows: impl FnOnce() -> Vec<AnyElement>) -> AnyElement {
    let built = || ui::glass::on_sheet(true, || card(rows(), alarms)).into_any_element();
    if opaque { Theme::without_liquid(built) } else { built() }
}

/// A warning in place of its page: beside the address, or in the middle of a split's pane.
pub(crate) fn page(b: &Browser, id: &'static str, rows: impl FnOnce() -> Vec<AnyElement>) -> AnyElement {
    let split = b.shown_split().is_some();
    let content = b.address.content.get().origin;
    let (left, top) = beside_address(b);
    let page = div().id(id).flex_1().flex().flex_col().overflow_y_scroll().pb(px(EDGE)).pr(px(EDGE));
    let page = match split {
        true => page.items_center().pt(gpui::relative(0.12)),
        false => page.pl(px((left - f32::from(content.x)).max(0.))).pt(px((top - f32::from(content.y)).max(EDGE))),
    };
    page.child(sheet(split, true, rows)).into_any_element()
}

/// Where a card grows from the address, in the window.
pub(crate) fn beside_address(b: &Browser) -> (f32, f32) {
    let (anchor, content) = (b.site_popover.anchor.get(), b.address.content.get());
    let (left, top) = match b.nav_in_sidebar() && b.sidebar_chrome() {
        true => ((b.sidebar_width + 2. * crate::sidebar::inset()) * b.sidebar_shown(), f32::from(anchor.origin.y) - 4.),
        false => (f32::from(anchor.origin.x) - 4., f32::from(anchor.bottom()) + EDGE),
    };
    (left.min(f32::from(content.right()) - WIDTH).max(content.left().into()).max(EDGE), top.max(EDGE))
}

impl Browser {
    /// Whether a warning stands in place of the page in front.
    pub(crate) fn active_page_warns(&self) -> bool {
        self.model.active.and_then(|key| self.pages.get(&key)).is_some_and(|p| p.blocked.is_some() || p.cert.is_some())
    }
}

/// The kind of question the page in front waits on.
pub(crate) fn asked(b: &Browser) -> Option<&'static str> {
    let external = || b.pending_external.as_ref().filter(|p| p.tab.is_none_or(|t| b.model.active == Some(t))).map(|_| "external");
    b.active_prompt().map(|p| crate::content::kind_name(&p.kind)).or_else(external)
}

/// Whether that question draws a warning's colours.
pub(crate) fn alarms(b: &Browser) -> bool {
    b.active_prompt().is_some_and(|p| {
        let wrong = matches!(p.kind, engine::PromptKind::Credentials { failed: true, .. });
        wrong || browser_core::prompts::alarms(crate::content::kind_name(&p.kind), p.insecure)
    })
}

/// The question of the page in front, over that page.
pub(crate) fn over_page(b: &Browser, window: &Window, cx: &mut Context<Browser>) -> Option<AnyElement> {
    if !b.page_beneath() || b.covered() {
        return None;
    }
    asked(b)?;
    let (left, top) = beside_address(b);
    let captured = b.capture_overlay.as_ref().map(|o| o.key);
    let covered = |key: &TabKey| {
        let warned = b.pages.get(key).is_some_and(|p| p.blocked.is_some() || p.cert.is_some());
        warned || b.dev_pages.contains_key(key) || !b.views.contains_key(key) || captured == Some(*key)
    };
    let opaque = b.shown_split().is_some_and(|s| s.panes().iter().any(covered));
    let asked = sheet(opaque, alarms(b), || crate::content::question(b, window, cx).map(|(_, rows)| rows).unwrap_or_default());
    Some(div().absolute().left(px(left)).top(px(top)).child(asked).child(crate::split::card_area(b)).into_any_element())
}
