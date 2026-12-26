// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use gpui::{
    AnyElement, Context, Div, ElementId, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement, SharedString, Stateful,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};
use shield::ShieldLevel;
use store::WebEngine;
use ui::controls::{CHROME_ICON, chrome_button, focus_ring, icon_button, icon_frame, spinner, tab_stop, tooltip};
use ui::icon::{ICON, Icon, icon};
use ui::motion::{CONFIRM, hover_fill, hover_fill_with, rise_in, rolling};
use ui::text::bounded_title;
use ui::theme::{SYSTEM_FONT, Secure, TEXT_LABEL, TEXT_SMALL, TOOLBAR_HEIGHT, TRAFFIC_LIGHT_INSET, Theme};
use url::Url;

use crate::address::{hover_key, hover_watch, measure};
use crate::browser::{Browser, CommandMode, PageState};
use crate::prefs::Pref;
use crate::sidebar::{SIDEBAR_MARGIN, inset};

pub fn render(b: &Browser, cx: &mut Context<Browser>) -> AnyElement {
    let folded = folded(b);
    let panel = b.top_panel();
    let lights = if b.lights_hidden() || panel { 0. } else { TRAFFIC_LIGHT_INSET + 3. * lights_shift() };
    let room = lights - (b.sidebar_width + inset()) * b.sidebar_shown();
    let start = room.max(8.);
    let strip = b.toolbar_strip();
    let (full, height) = (if panel { PANEL_BAR } else { bar_height() }, bar_shown(b));
    let bar = if folded >= 1. {
        div().justify_end().gap_2().pr_2().when(b.devtools_on(), |d| d.child(devtools(b, cx))).children(app_menu_button(b, cx))
    } else if panel {
        render_compact(b, cx).pl(px(6.)).pr(px(6.))
    } else if b.pref(Pref::CompactToolbar) || b.pref(Pref::SidebarToolbar) {
        render_compact(b, cx).pl(px(room.max(crate::content::page_left(b)))).pr(px(Theme::frame()))
    } else {
        render_classic(b, start, cx).pl_2().pr_2()
    };
    bar.h(px(height))
        // Level with the traffic lights, which macOS centres lower than the bar's middle, as the sidebar header is.
        .when(b.traffic_lights() && !panel && height > SIDEBAR_MARGIN, |d| {
            let open = if strip < full { (height - strip) / (full - strip) } else { 1. };
            d.pt(px((SIDEBAR_MARGIN + 2. * lights_shift()) * open))
        })
        .when(folded > 0. && folded < 1., |d| d.overflow_hidden().opacity(1. - folded))
        .flex_none()
        .flex()
        .items_center()
        .text_size(px(crate::sidebar::text_size()))
        .text_color(Theme::text())
        .on_mouse_down(MouseButton::Right, cx.listener(|b, _, w, cx| b.toolbar_menu(w, cx)))
        .on_scroll_wheel(cx.listener(|b, e, w, cx| b.toolbar_swipe(e, false, w, cx)))
        .relative()
        .child(measure(b.address.bar.clone()))
        .when(b.inline_editing() && !b.command_floats(cx), |d| d.child(hidden_field(b, cx)))
        .window_control_area(gpui::WindowControlArea::Drag)
        .children(ui::controls::window_controls().filter(|_| !panel).map(|controls| caption(b, controls, cx)))
        .into_any_element()
}

/// Windows' menu and window buttons, on a glass of their own while the chrome floats.
fn caption(b: &Browser, controls: Div, cx: &mut Context<Browser>) -> Div {
    if !Theme::floats() {
        return controls;
    }
    let radius = Theme::radius_control(28.);
    ui::glass::control(div().flex().flex_none().items_center().rounded(px(radius)), radius).children(menu_button(b, cx)).child(controls)
}

fn folded(b: &Browser) -> f32 {
    if b.sidebar_chrome() {
        b.sidebar_shown()
    } else if b.toolbar_hidden() {
        1.
    } else {
        0.
    }
}

/// The bar's height now, part of the way while it folds.
fn bar_shown(b: &Browser) -> f32 {
    let (folded, strip) = (folded(b), b.toolbar_strip());
    if folded >= 1. {
        strip
    } else if b.top_panel() {
        PANEL_BAR
    } else if b.pref(Pref::CompactToolbar) || b.pref(Pref::SidebarToolbar) {
        strip + (bar_height() - strip) * (1. - folded)
    } else {
        bar_height()
    }
}

/// Where the page's area begins below the bar, or below the panel with the tabs.
pub(crate) fn content_top(b: &Browser) -> f32 {
    if b.top_panel() { crate::float::panel_bottom() } else { bar_shown(b) }
}

pub(crate) const PANEL_BAR: f32 = 36.;
const PANEL_ADDRESS: f32 = 620.;

/// The unfolded bar's height.
pub(crate) fn bar_height() -> f32 {
    TOOLBAR_HEIGHT + 2. * lights_shift()
}

/// How much further in the traffic lights sit while the sidebar floats (`shared::window_buttons`).
fn lights_shift() -> f32 {
    inset() - SIDEBAR_MARGIN
}

/// The strip Windows keeps above the page for its window buttons while the sidebar holds the toolbar.
const CAPTION: f32 = 32.;

impl Browser {
    /// Whether the sidebar holds the address field (Design: Sidebar).
    pub(crate) fn sidebar_chrome(&self) -> bool {
        self.pref(Pref::SidebarToolbar) && self.tab_placement == browser_core::layout::TabPlacement::Side
    }

    /// The strip the folded toolbar leaves, which it shrinks towards so the page does not jump.
    pub(crate) fn toolbar_strip(&self) -> f32 {
        if self.devtools_on() {
            TOOLBAR_HEIGHT
        } else if cfg!(windows) {
            CAPTION
        } else {
            SIDEBAR_MARGIN
        }
    }

    /// Whether Hide Toolbar applies: the address field sits above the page and the docked sidebar
    /// holds the window's buttons and Back, Forward and Reload.
    pub(crate) fn toolbar_hides(&self) -> bool {
        self.pref(Pref::HideToolbar) && !self.sidebar_chrome() && self.nav_in_sidebar()
    }

    /// Whether the bar above the page is folded away now: not while the pointer is at the top edge,
    /// the address field is open or something the bar opened is showing.
    pub(crate) fn toolbar_hidden(&self) -> bool {
        self.toolbar_hides()
            && !self.toolbar_peek
            && !self.inline_editing()
            && self.menu_open == 0
            && self.site_popover.window.is_none()
            && self.float.is_none()
            && !self.share_menu.is_open()
    }

    /// Whether the docked sidebar's top row holds the sidebar toggle, Back, Forward and Reload, in
    /// every design: they stay put when the address field moves above the page.
    pub(crate) fn nav_in_sidebar(&self) -> bool {
        self.tab_placement == browser_core::layout::TabPlacement::Side && self.sidebar_shown() > 0.
    }

    /// Whether one floating panel holds the tabs on top and the toolbar.
    pub(crate) fn top_panel(&self) -> bool {
        Theme::floats() && self.tab_placement == browser_core::layout::TabPlacement::Top
    }

    /// Whether Back, Forward and their like stand bare on a floating panel's glass.
    fn nav_on_glass(&self) -> bool {
        Theme::floats() && (self.nav_in_sidebar() || self.top_panel())
    }

    /// Whether macOS draws its traffic lights over the window's top left: not in full screen.
    pub(crate) fn traffic_lights(&self) -> bool {
        cfg!(target_os = "macos") && !self.fullscreen
    }

    /// Full screen on macOS, where the space kept for the traffic lights would sit empty.
    pub(crate) fn lights_hidden(&self) -> bool {
        cfg!(target_os = "macos") && self.fullscreen
    }
}

/// The shortest time the reload arrow spins after Reload, so a page served from cache still shows it.
pub(crate) use ui::motion::RELOAD_SPIN as SPIN;

/// Reload, whose arrow spins while the page loads; a click then stops loading. With Reduce Motion,
/// or while Tarn is in the background, a stop button stands in for the spin.
fn reload_button(b: &Browser, page: &PageState, cx: &mut Context<Browser>) -> Stateful<Div> {
    let spinning = page.loading || b.reload_spin.is_some_and(|(key, at)| b.model.active == Some(key) && at.elapsed() < SPIN);
    if !spinning {
        let enabled = b.model.active.is_some();
        return chrome_button("reload", Icon::Reload, enabled)
            .tooltip(crate::shortcuts::tip("Reload", &crate::Reload))
            .on_click(cx.listener(|b, _, _, cx| b.reload(cx)));
    }
    // Past a finished cached reload the arrow still turns for `SPIN`; a click then reloads again.
    let stop = cx.listener(|b, _, _, cx| {
        if !b.model.active.is_some_and(|k| b.loading(k)) {
            return b.reload(cx);
        }
        b.stop_loading(cx);
    });
    let tip = if page.loading { "Stop Loading" } else { "Reload" };
    if b.still() {
        return chrome_button("reload", Icon::Close, true).tooltip(tooltip(tip, None)).on_click(stop);
    }
    icon_frame("reload", true)
        .when(Theme::floats(), |d| d.size(px(30.)))
        .child(spinner(if Theme::floats() { CHROME_ICON } else { 16. }, Theme::text()))
        .tooltip(tooltip(tip, None))
        .on_click(stop)
}

/// With the sidebar hidden nothing else says the window is private, so a quiet amber mark does.
fn private_mark(b: &Browser) -> Option<impl IntoElement> {
    let private = b.model.current_space().is_some_and(|s| s.private);
    (private && !b.sidebar_open).then(|| {
        let (glyph, tip) = if b.model.burner_shown() {
            (Icon::Flame, "Burner tab: nothing is kept after it closes")
        } else {
            (Icon::Hand, "Private space: kept in memory only")
        };
        div()
            .id("private-mark")
            .relative()
            .ml_1()
            .size(px(26.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(13.))
            .when(Theme::floats(), |d| ui::glass::over_page_layer(true, || secure_field(d, 13.)))
            .tooltip(tooltip(tip, None))
            .child(icon(glyph, 14., Theme::warning()))
    })
}

/// The sidebar toggle and history buttons, unless the docked sidebar's top row holds them.
fn navigation(b: &Browser, page: &PageState, cx: &mut Context<Browser>) -> Div {
    let here = !b.nav_in_sidebar();
    div()
        .occlude()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(if Theme::glass_on() && !b.nav_on_glass() { 6. } else { 2. }))
        .when(here, |d| d.child(sidebar_toggle(b, cx)).child(history(b, page, cx)))
        .children(private_mark(b))
}

pub(crate) fn sidebar_toggle(b: &Browser, cx: &mut Context<Browser>) -> Stateful<Div> {
    let tip = if b.sidebar_open { "Hide Sidebar" } else { "Show Sidebar" };
    let button = match Theme::glass_on() && !b.nav_on_glass() {
        true => ui::controls::round_button("toggle-sidebar", GLASS_CONTROL).child(ui::icon::icon(Icon::Sidebar, 16., Theme::muted())),
        false => chrome_button("toggle-sidebar", Icon::Sidebar, true),
    };
    button.tooltip(crate::shortcuts::tip(tip, &crate::ToggleSidebar)).on_click(cx.listener(|b, _, _, cx| b.toggle_sidebar(cx)))
}

/// Back, Forward and Reload.
pub(crate) fn history(b: &Browser, page: &PageState, cx: &mut Context<Browser>) -> Div {
    let glass = Theme::glass_on() && !b.nav_on_glass();
    let row = div().when(glass, |d| d.h(px(GLASS_CONTROL)).px(px(2.)).rounded(px(Theme::radius_control(GLASS_CONTROL))));
    if glass { ui::glass::control(row, Theme::radius_control(GLASS_CONTROL)) } else { row }
        .occlude()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(2.))
        .child(crate::page_history::button(
            b,
            chrome_button("back", Icon::Back, page.can_back).when(page.can_back, tab_stop).tooltip(crate::shortcuts::tip("Back", &crate::Back)),
            true,
            cx,
        ))
        .child(crate::page_history::button(
            b,
            chrome_button("forward", Icon::Forward, page.can_forward)
                .when(page.can_forward, tab_stop)
                .tooltip(crate::shortcuts::tip("Forward", &crate::Forward)),
            false,
            cx,
        ))
        .child(tab_stop(reload_button(b, page, cx)))
}

/// The address field as a pill in the sidebar, with the extension buttons beside it.
pub(crate) fn sidebar_address(b: &Browser, cx: &mut Context<Browser>) -> Div {
    let site = site(b);
    forget_share_anchor(b, &site);
    let (lead, text, color) =
        if site.host.is_some() { address_parts(&site, address_room(b)) } else { (None, "Search or enter address".to_owned(), hint_ink()) };
    let reader = reader_button(b, cx).map(IntoElement::into_any_element);
    let mute = mute_button(b, cx).map(IntoElement::into_any_element);
    let engine = engine_badge(b, cx).filter(|_| !narrow_warned(b, &site));
    let marked = site.url.as_ref().is_some_and(|u| b.is_bookmarked(u.as_str()));
    let crowded = site.insecure && site.host.as_ref().zip(address_room(b)).is_some_and(|(h, room)| beside_host(h, room - FIELD_BUTTONS) < NOT_SECURE_SMALL);
    let buttons = site.controls && !crowded;
    let trailing_shown = b.active_prompt().is_some_and(|p| p.kind.is_permission())
        || reader.is_some()
        || mute.is_some()
        || engine.is_some()
        || buttons && (b.address_hovered == Some("sidebar") || b.share_menu.is_open() || marked);
    // Row-reversed, so a host too wide for the pill loses its start, not its registrable domain.
    let host = div().flex_auto().min_w_0().overflow_hidden().flex();
    let host = if browser_core::command::cuts_start(&text) { host.flex_row_reverse().child(div().flex_1()) } else { host };
    let host = host.child(div().flex_none().text_color(color).when(Theme::floats(), |d| d.font_weight(FontWeight::SEMIBOLD)).child(text));
    let (pill, round, chip) = sidebar_field();
    let field = tab_stop(div().id("address"))
        .occlude()
        .flex_1()
        .min_w_0()
        .h(px(pill))
        .pl(px(if site.controls { PILL_INSET } else { 12. }))
        .pr(px(CHIP_INSET + 2.))
        .flex()
        .items_center()
        .gap(px(field_gap()))
        .rounded(px(round))
        .font_family(SYSTEM_FONT)
        .bg(Secure::chip())
        .map(|d| secure_inset(d, round))
        .whitespace_nowrap()
        .cursor_pointer()
        .relative()
        .child(hover_fill_with(round, Secure::hover(), Secure::pressed()))
        .on_click(cx.listener(|b, _, window, cx| open_address(b, window, cx)))
        .on_mouse_down(MouseButton::Right, cx.listener(|b, _, w, cx| b.address_menu(w, cx)))
        .child(measure(b.address.field.clone()))
        .child(address_hover(b, "sidebar", cx))
        .map(|d| {
            if site.controls {
                d.child(shield_button(b, &site, chip, pill - 2. * PILL_INSET, cx))
            } else {
                d.child(div().flex_none().when(Theme::floats(), |d| d.w(px(24.))).child(icon(Icon::Search, 16., Secure::muted())))
            }
        })
        .children(lead)
        .child(host)
        // One row without gaps, which gives back the field's gap before it while none of its chips shows.
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .when(!trailing_shown, |d| d.ml(px(-field_gap())))
                .children(request_indicator(b))
                .when(buttons, |d| d.child(share_button(b, "sidebar", cx)).child(bookmark_button(b, &site, "sidebar", cx)))
                .children(reader)
                .children(mute)
                .children(engine),
        );
    div()
        .flex()
        .items_center()
        .gap_1()
        .child(div().flex_1().min_w_0().relative().flex().child(measure(b.address.slot.clone())).child(field))
        .children(crate::extensions::buttons(b, cx))
}

const LABEL: f32 = 320.;
const PILL: f32 = 36.;
/// How far the shield sits from the pill's edge on every side, so their curves run parallel.
const PILL_INSET: f32 = 4.;
fn shield_glyph() -> f32 {
    if Theme::floats() { 17. } else { 14. }
}

const FIELD_GAP: f32 = 8.;

fn field_gap() -> f32 {
    if Theme::floats() { 2. } else { FIELD_GAP }
}

/// Whether "Not Secure" and the shield's words would leave a floating field no room for the host.
fn narrow_warned(b: &Browser, site: &Site) -> bool {
    site.insecure && address_room(b).is_some_and(|room| room < 190.)
}

/// The bar's bare buttons, on glass where the page lies beneath them.
fn glass_row(b: &Browser) -> Div {
    let row = div().occlude().flex().flex_none().items_center().gap(px(2.));
    if !Theme::floats() || b.top_panel() {
        return row;
    }
    let radius = Theme::radius_control(GLASS_CONTROL);
    ui::glass::control(row.h(px(GLASS_CONTROL)).px(px(2.)).rounded(px(radius)), radius)
}

fn page_actions(b: &Browser) -> Div {
    let page = b.model.active.is_some();
    let split = if b.model.active.is_some_and(|a| b.splits.contains(a)) { "Close Split View" } else { "Open Split View" };
    glass_row(b).child(
        icon_button("split-view", Icon::SplitAdd, page)
            .when(page, tab_stop)
            .tooltip(crate::shortcuts::tip(split, &crate::split::ToggleSplitView))
            .on_click(|_, w, cx| w.dispatch_action(Box::new(crate::split::ToggleSplitView), cx)),
    )
}

/// Windows has no menu bar; this button opens the same menus.
fn app_menu_button(b: &Browser, cx: &mut Context<Browser>) -> Option<Stateful<Div>> {
    menu_button(b, cx).filter(|_| !Theme::floats() || b.top_panel())
}

fn menu_button(b: &Browser, cx: &mut Context<Browser>) -> Option<Stateful<Div>> {
    cfg!(windows).then(|| {
        tab_stop(icon_button("app-menu", Icon::Ellipsis, true))
            .child(measure(b.app_menu_anchor.clone()))
            .occlude()
            .tooltip(crate::shortcuts::tip("Menu", &crate::OpenAppMenu))
            .on_click(cx.listener(|b, _, w, cx| b.open_app_menu(w, cx)))
    })
}

/// At rest both sides share the free width equally, so the address chip sits in the middle of
/// the bar; `inset` is the traffic lights' room, kept inside the left side. Open, the field takes
/// all the width between them.
fn render_classic(b: &Browser, inset: f32, cx: &mut Context<Browser>) -> Div {
    let page = b.model.active.map(|k| b.page(k)).unwrap_or_default();
    let side = || div().flex().items_center().flex_1();
    div()
        .gap_2()
        .child(side().child(div().flex_none().w(px(inset - 8.))).child(navigation(b, &page, cx)))
        .child(div().w(px(560.)).min_w_0().relative().flex().child(measure(b.address.slot.clone())).child(origin_chip(b, cx)))
        .child(
            side()
                .justify_end()
                .gap_2()
                .when(b.devtools_on(), |d| d.child(devtools(b, cx)))
                .children(crate::extensions::buttons(b, cx))
                .child(page_actions(b))
                .children(app_menu_button(b, cx)),
        )
}

pub(crate) struct Site {
    url: Option<Url>,
    pub(crate) host: Option<String>,
    pub(crate) insecure: bool,
    /// Shield and bookmark buttons, which act on a plain host.
    controls: bool,
}

fn site(b: &Browser) -> Site {
    let mut site = site_of(b.active_view().and_then(|v| v.url()).or_else(|| b.model.active_tab().and_then(|t| Url::parse(&t.url).ok())));
    site.insecure |= b.model.active.zip(site.url.as_ref()).is_some_and(|(key, url)| b.cert_excepted(key, url));
    site
}

pub(crate) fn site_of(url: Option<Url>) -> Site {
    let address = url.as_ref().map(browser_core::command::address);
    Site { insecure: address.as_ref().is_some_and(|a| a.1), host: address.map(|a| a.0), controls: url.as_ref().is_some_and(|u| u.host_str().is_some()), url }
}

pub(crate) use browser_core::command::{MAX_HOST, host_tail};

fn address_text(site: &Site) -> (String, gpui::Rgba) {
    match (&site.host, site.insecure) {
        (Some(h), true) => (format!("Not Secure — {h}"), Theme::warning()),
        (Some(h), false) => (h.clone(), Secure::text()),
        (None, _) => ("Search or enter address".to_owned(), hint_ink()),
    }
}

/// The address as `address_text`, with "Not Secure" apart: a narrow field cuts its end first, and
/// only then the host's start, never the word "Not". On floating chrome, in a field `room` wide,
/// the words show whole, smaller where the host leaves them little room.
pub(crate) fn address_parts(site: &Site, room: Option<f32>) -> (Option<Div>, String, gpui::Rgba) {
    match (&site.host, site.insecure) {
        (Some(h), true) => {
            let Some(room) = room else {
                let mut label = div().min_w(px(24.)).overflow_hidden().whitespace_nowrap().text_color(Theme::warning()).child("Not Secure —");
                label.style().flex_shrink = Some(1000.);
                return (Some(label), h.clone(), Theme::warning());
            };
            let small = beside_host(h, room) < NOT_SECURE;
            let label = div().flex_none().whitespace_nowrap().text_color(Theme::warning()).when(small, |d| d.text_size(px(TEXT_LABEL)));
            (Some(label.child("Not Secure")), h.clone(), Theme::warning())
        }
        _ => {
            let (text, color) = address_text(site);
            (None, text, color)
        }
    }
}

/// A letter's usual width in the address, and the room "Not Secure" takes in full and small.
const HOST_LETTER: f32 = 7.6;
const NOT_SECURE: f32 = 80.;
const NOT_SECURE_SMALL: f32 = 60.;
/// The room the share and bookmark buttons take in the field.
const FIELD_BUTTONS: f32 = 56.;

fn beside_host(host: &str, room: f32) -> f32 {
    room - host.chars().count() as f32 * HOST_LETTER
}

/// The room for the address in a floating field as last painted, beside its shield and margins.
fn address_room(b: &Browser) -> Option<f32> {
    Theme::floats().then_some(())?;
    let field = f32::from(b.address.field.get().size.width);
    Some(if field > 0. { field - 52. } else { f32::MAX })
}

fn site_count(b: &Browser, site: &Site) -> Option<i64> {
    Some(b.site_stopped(b.model.active?, site.url.as_ref()?)).filter(|n| *n > 0)
}

/// The shield chip, with corners of `radius`: round inside the round sidebar field.
/// `size` is the chip's height and the least width, so the shield alone is round in a round field.
fn shield_button(b: &Browser, site: &Site, radius: f32, size: f32, cx: &mut Context<Browser>) -> Stateful<Div> {
    let level = site.url.as_ref().map(|u| b.level_for(u.as_str())).unwrap_or_default();
    let overridden = site.host.as_deref().is_some_and(|h| b.has_override(h));
    let shield_color = if level == ShieldLevel::Standard { chip_ink() } else { Secure::shield_raised() };
    let open = b.site_popover.window.is_some() || b.float == Some(crate::float::Card::Site);
    let quiet = narrow_warned(b, site);
    let count = site_count(b, site);
    tab_stop(div().id("shield"))
        .h(px(size))
        .min_w(px(size))
        .px(px(if size > CHIP { (size - shield_glyph()) / 2. } else { 6. }))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap_1()
        .rounded(px(radius))
        .bg(if open || overridden && !Theme::floats() { Secure::pressed() } else { shield_rest() })
        .relative()
        .when(!open, |d| d.child(hover_fill_with(radius, Secure::hover(), Secure::pressed())))
        .cursor_pointer()
        .text_size(px(TEXT_SMALL))
        .text_color(shield_color)
        .child(measure(b.site_popover.anchor.clone()))
        .when(!open, |d| {
            let stopped = count.map(|n| format!(" · {} stopped on this site", browser_core::shield_card::thousands(n.unsigned_abs()))).unwrap_or_default();
            d.tooltip(tooltip(format!("Shield: {}{stopped} — Site Settings", level.label()), None))
        })
        .child(icon(if level == ShieldLevel::Standard { Icon::Shield } else { Icon::ShieldCheck }, shield_glyph(), shield_color))
        .when(level != ShieldLevel::Standard && !quiet, |d| d.child(div().font_weight(FontWeight::MEDIUM).child(level.label())))
        .when_some(count.filter(|_| !quiet), |d, n| {
            let id = ElementId::Name(format!("shield-count-{}", site.host.as_deref().unwrap_or_default()).into());
            d.child(rolling(id, n.unsigned_abs(), div(), |d, n| d.child(browser_core::shield_card::thousands(n))))
        })
        .on_click(cx.listener(|b, _, window, cx| {
            cx.stop_propagation();
            b.toggle_site_settings(window, cx);
        }))
}

/// A button inside the origin chip: shorter than the chip, so its hover fill keeps clear of the chip's edge.
fn chip_frame(id: &'static str, enabled: bool) -> Stateful<Div> {
    div()
        .id(id)
        .when(enabled, tab_stop)
        .h(px(CHIP))
        .px_1p5()
        .flex()
        .flex_none()
        .items_center()
        .rounded(px(chip_radius()))
        .when(enabled, |d| d.relative().child(hover_fill_with(chip_radius(), Secure::hover(), Secure::pressed())).cursor_pointer())
}

fn chip_button(id: &'static str, glyph: Icon, enabled: bool) -> Stateful<Div> {
    chip_frame(id, enabled).child(icon(glyph, 14., if enabled { Secure::muted() } else { Secure::faint() }))
}

/// Shown while the pointer is over the address field or the button has keyboard focus, or always when `pinned`.
/// Hidden, it takes no width, so a narrow field keeps its room for the host.
fn on_hover(b: &Browser, field: &'static str, button: Stateful<Div>, pinned: bool) -> Stateful<Div> {
    if pinned || b.address_hovered == Some(field) {
        return button;
    }
    button.w(px(0.)).px_0().overflow_hidden().opacity(0.).focus(|s| s.w_auto().px_1p5().opacity(1.).shadow(focus_ring()))
}

fn address_hover(b: &Browser, field: &'static str, cx: &Context<Browser>) -> impl IntoElement {
    hover_watch(b, b.address_hovered == Some(field), move |b, on| hover_key(&mut b.address_hovered, field, on), cx)
}

/// Share sits in the address field only for a page with a host; elsewhere its menu opens under the field, not where the button last was.
fn forget_share_anchor(b: &Browser, site: &Site) {
    if !site.controls {
        b.share_menu.anchor.set(Default::default());
    }
}

fn share_button(b: &Browser, field: &'static str, cx: &mut Context<Browser>) -> impl IntoElement {
    let open = b.share_menu.is_open();
    on_hover(b, field, chip_button("share", Icon::Share, true), open)
        .when(open, |d| d.bg(Secure::pressed()))
        .relative()
        .child(measure(b.share_menu.anchor.clone()))
        .tooltip(crate::shortcuts::tip("Share", &crate::qr::ShareLink))
        .on_click(cx.listener(|b, _, w, cx| {
            cx.stop_propagation();
            b.toggle_share_menu(w, cx);
        }))
}

fn bookmark_button(b: &Browser, site: &Site, field: &'static str, cx: &mut Context<Browser>) -> impl IntoElement {
    let url = site.url.as_ref().map(Url::to_string);
    let marked = url.as_deref().is_some_and(|u| b.is_bookmarked(u));
    let (glyph, tip) = if marked { (Icon::StarFill, "Remove Bookmark") } else { (Icon::Star, "Bookmark This Tab") };
    let button = if marked
        && b.bookmarked_at
            .as_ref()
            .is_some_and(|(k, at_url, at)| b.model.active == Some(*k) && b.tab_url(*k).as_deref() == Some(at_url) && at.elapsed() < CONFIRM)
    {
        let tick = rise_in(div().child(icon(Icon::Check, 14., Theme::accent())), "bookmark-confirm", 5., ui::motion::reduced());
        chip_frame("bookmark", true).child(tick)
    } else {
        chip_button("bookmark", glyph, url.is_some())
    };
    on_hover(b, field, button, marked).tooltip(tooltip(tip, (!marked).then(|| crate::shortcuts::shown(&crate::BookmarkTab, cx).into()))).on_click(cx.listener(
        move |b, _, _, cx| {
            cx.stop_propagation();
            if marked {
                b.unbookmark_tab(None, cx);
            } else {
                b.bookmark_tab(None, cx);
            }
        },
    ))
}

fn reader_button(b: &Browser, cx: &mut Context<Browser>) -> Option<impl IntoElement> {
    let key = b.model.active.filter(|k| b.pages.get(k).is_some_and(|p| p.article))?;
    let on = b.reader.as_ref().is_some_and(|r| r.key == key);
    let tip = crate::shortcuts::tip(if on { "Exit Reader" } else { "Reader" }, &crate::reader::ToggleReader);
    Some(chip_button("reader", Icon::BookOpen, true).when(on, |d| d.bg(Secure::pressed())).tooltip(tip).on_click(cx.listener(|b, _, window, cx| {
        cx.stop_propagation();
        b.toggle_reader(window, cx);
    })))
}

fn request_indicator(b: &Browser) -> Option<Div> {
    let prompt = b.active_prompt().filter(|p| p.kind.is_permission())?;
    let glyph = Icon::named(browser_core::glyphs::glyph(crate::content::kind_name(&prompt.kind))).unwrap_or(Icon::Info);
    Some(div().size(px(24.)).flex().flex_none().items_center().justify_center().relative().child(measure(b.address.request.clone())).child(icon(
        glyph,
        ICON,
        Secure::accent(),
    )))
}

fn mute_button(b: &Browser, cx: &mut Context<Browser>) -> Option<impl IntoElement> {
    let key = b.model.active.filter(|k| b.tab_muted(*k))?;
    Some(chip_button("unmute", Icon::VolumeX, true).tooltip(tooltip("Unmute Site", None)).on_click(cx.listener(move |b, _, _, cx| {
        cx.stop_propagation();
        b.toggle_site_muted(key, cx);
    })))
}

/// The active page's engine, unless it is WebKit and WebKit is the default; a click reloads the
/// page in the other engine where it can move.
fn engine_badge(b: &Browser, cx: &mut Context<Browser>) -> Option<Stateful<Div>> {
    let key = b.model.active?;
    let engine = b.tab_web_engine(key);
    if engine == WebEngine::WebKit && b.core.default_web_engine.get() == WebEngine::WebKit {
        return None;
    }
    let to = b.web_engine_switch(key);
    let color = if to.is_some() { chip_ink() } else { Secure::faint() };
    let badge = chip_frame("engine", to.is_some()).text_size(px(TEXT_SMALL)).text_color(color).child(crate::tabs::web_engine_name(engine));
    let Some(to) = to else { return Some(badge) };
    let tip = match to {
        WebEngine::Chromium => crate::shortcuts::tip("Reload in Chromium", &crate::tabs::ReloadInChromium),
        WebEngine::WebKit => crate::shortcuts::tip("Reload in WebKit", &crate::tabs::ReloadInWebKit),
    };
    Some(badge.tooltip(tip).on_click(cx.listener(move |b, _, window, cx| {
        cx.stop_propagation();
        b.switch_web_engine(key, to, window, cx);
    })))
}

const FIELD: f32 = 30.;
const CHIP_INSET: f32 = 3.;
const GLASS_CONTROL: f32 = 32.;
const CHIP: f32 = FIELD - 2. - 2. * CHIP_INSET;
/// A chip's corners, inset from the field's by the chip's margin.
fn chip_radius() -> f32 {
    Theme::radius_row() - 1. - CHIP_INSET
}

fn origin_chip(b: &Browser, cx: &mut Context<Browser>) -> impl IntoElement {
    let site = site(b);
    forget_share_anchor(b, &site);
    let (lead, text, color) = address_parts(&site, address_room(b));
    let (height, radius, chip) = origin_size();
    tab_stop(div().id("origin"))
        .occlude()
        .w_full()
        .max_w(px(560.))
        .h(px(height))
        .px(px(CHIP_INSET))
        .flex()
        .items_center()
        .gap_2()
        .rounded(px(radius))
        .bg(Secure::chip())
        .map(|d| secure_field(d, radius))
        .font_family(SYSTEM_FONT)
        .cursor_pointer()
        .relative()
        .child(hover_fill_with(radius, Secure::hover(), Secure::pressed()))
        .when(b.inline_editing(), |d| d.bg(Secure::pressed()))
        .on_click(cx.listener(|b, _, window, cx| open_address(b, window, cx)))
        .on_mouse_down(MouseButton::Right, cx.listener(|b, _, w, cx| b.address_menu(w, cx)))
        .on_scroll_wheel(cx.listener(|b, e, w, cx| b.toolbar_swipe(e, true, w, cx)))
        .child(measure(b.address.field.clone()))
        .child(address_hover(b, "origin", cx))
        // Both sides share the spare room equally, so the host stays centred in the chip.
        .child(div().flex_1().flex().items_center().map(|d| match site.controls {
            true => d.child(shield_button(b, &site, radius - CHIP_INSET, chip, cx)),
            false => d.child(div().w(px(28.)).flex().justify_center().child(icon(Icon::Search, ICON, Secure::faint()))),
        }))
        .children(lead)
        .child(tail_first(div(), text, color))
        .child(
            div()
                .flex_1()
                .min_w(px(28.))
                .flex()
                .items_center()
                .justify_end()
                .children(request_indicator(b))
                .when(site.controls, |d| d.child(share_button(b, "origin", cx)).child(bookmark_button(b, &site, "origin", cx)))
                .children(reader_button(b, cx))
                .children(mute_button(b, cx))
                .children(engine_badge(b, cx)),
        )
}

fn render_compact(b: &Browser, cx: &mut Context<Browser>) -> Div {
    let page = b.model.active.map(|k| b.page(k)).unwrap_or_default();
    let site = site(b);
    forget_share_anchor(b, &site);
    if small_label(b) {
        let side = || div().flex().items_center().flex_1();
        let slot = div()
            .w(px(if b.top_panel() { PANEL_ADDRESS } else { LABEL }))
            .min_w_0()
            .relative()
            .flex()
            .child(measure(b.address.slot.clone()))
            .child(compact_address(b, &site, None, cx));
        let tools = side().justify_end().gap_2().when(b.devtools_on(), |d| d.child(devtools(b, cx))).children(crate::extensions::buttons(b, cx));
        let tools = tools.when(b.top_panel(), |d| d.child(page_actions(b)).child(crate::sidebar::panel_tools(b, cx))).children(app_menu_button(b, cx));
        return div().gap_2().child(side().child(navigation(b, &page, cx))).child(slot).child(tools);
    }
    let title = b.model.active_tab().map(|t| bounded_title(&t.title)).filter(|t| !t.is_empty() && site.controls);
    div()
        .gap(px(2.))
        .child(navigation(b, &page, cx))
        .child(div().flex_1().min_w_0().relative().flex().child(measure(b.address.slot.clone())).child(compact_address(b, &site, title, cx)))
        .when(b.devtools_on(), |d| d.child(devtools(b, cx)))
        .children(crate::extensions::buttons(b, cx))
        .children(app_menu_button(b, cx))
}

fn pill() -> f32 {
    if Theme::glass_on() { GLASS_CONTROL } else { PILL }
}

/// The sidebar field's height, its corners and its shield's: a round field, or a flat one in the
/// floating sidebar.
fn sidebar_field() -> (f32, f32, f32) {
    let radius = Theme::radius_row();
    if Theme::floats() { (PILL, radius, (radius - PILL_INSET).max(0.)) } else { (pill(), pill() / 2., 999.) }
}

/// `secure_field` for the field on a floating panel, which is glass already.
fn secure_inset<E: Styled + ParentElement>(el: E, radius: f32) -> E {
    if !Theme::floats() {
        return secure_field(el, radius);
    }
    el.bg(if Theme::liquid().is_some() { ui::glass::address_fill(Secure::chip()) } else { Secure::chip() })
}

/// Words in the address field, which on floating glass need the strongest ink to stay readable.
fn chip_ink() -> gpui::Rgba {
    if Theme::floats() { Secure::text() } else { Secure::muted() }
}

fn hint_ink() -> gpui::Rgba {
    if Theme::floats() { Secure::text() } else { Secure::faint() }
}

fn shield_rest() -> gpui::Rgba {
    if Theme::floats() { gpui::rgba(0) } else { Secure::control() }
}

/// The address keeps to a small label while the sidebar is hidden and the bar floats.
fn small_label(b: &Browser) -> bool {
    Theme::floats() && !b.nav_in_sidebar()
}

fn origin_size() -> (f32, f32, f32) {
    if Theme::glass_on() {
        (GLASS_CONTROL, Theme::radius_control(GLASS_CONTROL), GLASS_CONTROL - 2. * CHIP_INSET)
    } else {
        (FIELD, Theme::radius_row(), FIELD - 2. * CHIP_INSET)
    }
}

fn compact_chip() -> (f32, f32) {
    if Theme::glass_on() { (GLASS_CONTROL - 2. * CHIP_INSET, Theme::radius_control(GLASS_CONTROL)) } else { (CHIP, Theme::radius_row()) }
}

pub(crate) fn secure_field<E: Styled + ParentElement>(el: E, radius: f32) -> E {
    match Theme::glass_on() {
        true => ui::glass::secure(el, radius, Secure::chip()),
        false => el.bg(Secure::chip()).child(div().absolute().inset_0().rounded(px(radius)).bg(Secure::well()).border_t_1().border_color(Secure::well_edge())),
    }
}

fn compact_address(b: &Browser, site: &Site, title: Option<String>, cx: &mut Context<Browser>) -> Stateful<Div> {
    let (lead, text, color) = address_parts(site, address_room(b));
    let panel = b.top_panel();
    let (chip, radius) = if panel { (PILL - 2. - 2. * CHIP_INSET, Theme::radius_row()) } else { compact_chip() };
    tab_stop(div().id("address"))
        .occlude()
        .flex_1()
        .min_w_0()
        .h(px(chip + 2. * CHIP_INSET))
        .when(!b.nav_in_sidebar(), |d| d.ml_1())
        .pl(px(if site.controls { CHIP_INSET } else { 8. }))
        .pr(px(CHIP_INSET))
        .flex()
        .items_center()
        .gap_2p5()
        .rounded(px(radius))
        .bg(Secure::chip())
        .map(|d| if panel { secure_inset(d, radius) } else { secure_field(d, radius) })
        .whitespace_nowrap()
        .cursor_pointer()
        .relative()
        .child(hover_fill_with(radius, Secure::hover(), Secure::pressed()))
        .on_click(cx.listener(|b, _, window, cx| open_address(b, window, cx)))
        .on_mouse_down(MouseButton::Right, cx.listener(|b, _, w, cx| b.address_menu(w, cx)))
        .on_scroll_wheel(cx.listener(|b, e, w, cx| b.toolbar_swipe(e, true, w, cx)))
        .relative()
        .child(measure(b.address.field.clone()))
        .child(address_hover(b, "compact", cx))
        .when(site.controls, |d| d.child(shield_button(b, site, radius - CHIP_INSET, chip, cx)))
        .when(panel, |d| d.child(div().flex_1()))
        .children(lead)
        .child(tail_first(div().when(Theme::floats(), |d| d.font_weight(FontWeight::SEMIBOLD)), text, color))
        .when_some(title, |d, title| {
            d.child(div().flex_none().text_color(Secure::faint()).child("—"))
                .child(div().min_w_0().max_w(px(360.)).overflow_hidden().text_ellipsis().text_size(px(TEXT_SMALL)).text_color(Secure::muted()).child(title))
        })
        .child(
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_end()
                .children(request_indicator(b))
                .when(site.controls, |d| d.child(share_button(b, "compact", cx)).child(bookmark_button(b, site, "compact", cx)))
                .children(reader_button(b, cx))
                .children(mute_button(b, cx))
                .children(engine_badge(b, cx)),
        )
}

fn open_address(b: &mut Browser, window: &mut gpui::Window, cx: &mut Context<Browser>) {
    if !b.inline_editing() {
        b.open_command(CommandMode::Current, window, cx);
    }
}

fn hidden_field(b: &Browser, cx: &mut Context<Browser>) -> impl IntoElement {
    let bar = b.address.bar.get().origin;
    let at = b.palette_field().map(|f| (f.origin.x - bar.x, f.origin.y - bar.y, f.size.width));
    div()
        .absolute()
        .map(|d| match at {
            Some((x, y, w)) => d.left(x).top(y).w(w).h(px(22.)).line_height(px(22.)),
            None => d.top_0().left_0().size_0(),
        })
        .overflow_hidden()
        .on_key_down(cx.listener(|b, e: &KeyDownEvent, _, cx| b.suggestion_key(e, cx)))
        .child(b.command.clone())
}

/// Clips the host from the left, so a host wider than its box still shows its registrable domain;
/// an IP address is clipped from the right.
pub(crate) fn tail_first(clip: Div, text: String, color: gpui::Rgba) -> Div {
    let clip = clip.min_w_0().overflow_hidden().whitespace_nowrap().flex();
    let clip = if browser_core::command::cuts_start(&text) { clip.flex_row_reverse() } else { clip.flex_row() };
    clip.child(div().flex_1()).child(div().flex_none().text_color(color).child(text)).child(div().flex_1())
}

fn devtools(b: &Browser, cx: &mut Context<Browser>) -> impl IntoElement {
    let preset = b.responsive_preset();
    let has_page = b.model.active.is_some();
    glass_row(b)
        .child(
            tab_stop(div().id("responsive"))
                .h(px(26.))
                .px_2p5()
                .flex()
                .items_center()
                .gap_1p5()
                .rounded(px(Theme::radius_control(26.)))
                .cursor_pointer()
                .text_size(px(TEXT_SMALL))
                .text_color(if preset.is_some() { Theme::accent() } else { Theme::muted() })
                .relative()
                .child(hover_fill(Theme::radius_control(26.)))
                .tooltip(tooltip("Responsive Size", None))
                .child(icon(Icon::Smartphone, 14., if preset.is_some() { Theme::accent() } else { Theme::muted() }))
                .when_some(preset, |d, p| d.child(SharedString::from(format!("{} {}×{}", p.name, p.width, p.height))))
                .on_click(cx.listener(|b, _, _, cx| b.cycle_responsive(cx))),
        )
        .child(
            icon_button("measure", Icon::Code, has_page)
                .when(has_page, tab_stop)
                .when(b.measuring(), |d| d.bg(Theme::pressed()))
                .tooltip(tooltip(if b.measuring() { "Close Measure" } else { "Measure" }, None))
                .on_click(cx.listener(|b, _, w, cx| b.toggle_measure(w, cx))),
        )
        .child(
            icon_button("clear-site-data", Icon::Trash, has_page)
                .when(has_page, tab_stop)
                .tooltip(tooltip("Clear Site Data", None))
                .on_click(cx.listener(|b, _, _, cx| b.clear_site_data(cx))),
        )
}

#[cfg(test)]
mod tests {
    use super::{address_text, host_tail, site_of};
    use url::Url;

    /// Security UI draws only from `Secure` and the colours that delegate to it (threat model
    /// S29), so a theme reaches only its fills, through `secure_fill`; layout values from `Theme`
    /// are fine.
    /// The address field and origin chip take their glass edge from `Secure`, never the theme's
    /// outline (threat model S29).
    #[test]
    fn secure_glass_takes_no_theme_edge() {
        let body = |source: &str, name: &str| {
            let source = source.replace("\r\n", "\n");
            let start = source.find(name).unwrap_or_else(|| panic!("{name} not found"));
            source[start..start + source[start..].find("\n}\n").unwrap()].to_owned()
        };
        let field = body(include_str!("toolbar.rs"), "pub(crate) fn secure_field<");
        assert!(field.contains("ui::glass::secure(") && !field.contains("glass::tinted("), "the address field takes the secure glass");
        let glass = include_str!("../../ui/src/glass.rs");
        assert!(body(glass, "pub fn secure<").contains("gpui::transparent_black())"), "the secure glass has no edge");
        assert!(body(include_str!("toolbar.rs"), "fn private_mark(").contains("over_page_layer(true"), "the private mark reads over any page");
        let card = body(glass, "fn guarded_card<");
        assert!(card.contains("Secure::lit()") && !card.contains("Theme::lit"), "a question's edge is fixed");
        for name in ["fn tinted_with_edge<", "fn clear<", "fn drawn<", "fn veiled<"] {
            let body = body(glass, name);
            for line in body.lines().filter(|l| l.contains("border_color(")) {
                assert!(!line.contains("Theme::") && !line.contains("edge()"), "{name} sets a themed border: {line}");
            }
            assert!(!body.contains("Theme::ring") && !body.contains("Theme::outlined"), "{name} reads the theme's outline");
        }
    }

    #[test]
    fn security_ui_uses_no_themable_colour() {
        let allowed = ["radius_", "liquid()", "floats()", "elevation(", "warning(", "danger(", "success(", "on_accent("];
        let sources = [
            (
                include_str!("toolbar.rs"),
                [
                    "fn address_text(",
                    "fn address_parts(",
                    "fn secure_inset<",
                    "fn shield_button(",
                    "fn origin_chip(",
                    "fn sidebar_address(",
                    "fn compact_address(",
                    "fn private_mark(",
                    "fn request_indicator(",
                ]
                .as_slice(),
            ),
            (
                include_str!("content.rs"),
                ["fn floating(", "fn banner(", "pub(crate) fn question(", "fn external_question(", "fn question_above(", "fn prompt_tail(", "fn start_shield("]
                    .as_slice(),
            ),
            (include_str!("blocking.rs"), ["pub fn render_blocked(", "fn render_https(", "pub fn render_cert_page(", "fn cert_viewer("].as_slice()),
            (
                include_str!("question.rs"),
                [
                    "fn head(",
                    "fn words(",
                    "fn message(",
                    "fn note(",
                    "fn answers(",
                    "fn answer(",
                    "fn choice(",
                    "fn choices(",
                    "fn onward(",
                    "fn aside(",
                    "fn card(",
                    "fn page(",
                    "fn over_page(",
                ]
                .as_slice(),
            ),
            (include_str!("link_peek.rs"), ["fn peek_origin("].as_slice()),
            (include_str!("split.rs"), ["fn origin_label("].as_slice()),
            (include_str!("float.rs"), ["fn site_card(", "fn tile(", "fn shield_corner("].as_slice()),
            (include_str!("toast.rs"), ["fn secure_card(", "fn pill("].as_slice()),
            (
                include_str!("../../ui/src/controls.rs"),
                [
                    "pub fn tinted_tile(",
                    "pub fn glowing_tile(",
                    "pub fn key_cap_on(",
                    "fn cap(",
                    "fn faded(",
                    "pub fn glow(",
                    "fn ring(",
                    "pub fn arc(",
                    "pub fn lit_secure_surface(",
                ]
                .as_slice(),
            ),
            (include_str!("site_settings.rs"), ["fn stopped_chip("].as_slice()),
            (include_str!("settings/appearance.rs"), ["fn badge_line("].as_slice()),
        ];
        let mut checked = 0;
        for (source, functions) in sources {
            let source = source.replace("\r\n", "\n");
            for name in functions {
                let start = source.find(name).unwrap_or_else(|| panic!("{name} not found"));
                let body = &source[start..start + source[start..].find("\n}\n").unwrap()];
                for call in body.split("Theme::").skip(1) {
                    assert!(allowed.iter().any(|a| call.starts_with(a)), "{name} calls Theme::{}", &call[..call.len().min(24)]);
                    checked += 1;
                }
                assert!(!body.contains(" surface(") && !body.contains(" button("), "{name} uses a themable control");
                assert!(!body.contains("hover_fill(") && !body.contains("state_fill("), "{name} uses a themable fill; give it Secure colours");
                checked += 1;
            }
        }
        assert!(checked > 7);
    }

    #[test]
    fn pages_without_a_plain_host_still_name_their_origin() {
        let shown = |url: &str| address_text(&site_of(Url::parse(url).ok())).0;
        assert_eq!(shown("blob:https://www.evil.test/0b1c"), "evil.test");
        assert_eq!(shown("blob:http://evil.test/0b1c"), "Not Secure — evil.test");
        assert_eq!(shown("about:blank#bank.test"), "about:blank");
        assert_eq!(shown("data:text/html,bank.test"), "data:");
        assert_eq!(address_text(&site_of(None)).0, "Search or enter address");
    }

    #[test]
    fn the_other_shells_show_the_same_address() {
        let long = format!("https://{}.attacker.example/", "a".repeat(60));
        for url in [
            "https://www.example.com/a",
            "http://localhost:8765/x",
            "https://example.com./",
            "blob:http://evil.test/0b1c",
            "about:blank",
            "about:srcdoc",
            "data:text/html,x",
            "mailto:a@b.test",
            long.as_str(),
        ] {
            assert_eq!(address_text(&site_of(Url::parse(url).ok())).0, browser_core::command::display_host(url), "{url}");
        }
    }

    #[test]
    fn long_hosts_keep_their_registrable_domain() {
        assert_eq!(host_tail("example.com", 40), "example.com");
        let spoof = "accounts.google.com.login.verify.session.attacker.example";
        let shown = host_tail(spoof, 20);
        assert_eq!(shown.chars().count(), 20);
        assert!(shown.starts_with('…') && shown.ends_with("attacker.example"));
    }
}
