// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Instant;

use gpui::{
    AnyElement, AssetSource, Bounds, Context, Focusable, FontWeight, InteractiveElement, IntoElement, ParentElement, PathBuilder, Pixels, RenderImage, Rgba,
    SharedString, Stateful, StatefulInteractiveElement, Styled, Window, canvas, div, img, point, prelude::FluentBuilder, px, relative,
};
use ui::controls::{Depth, Type};
use ui::controls::{button, field, icon_button, list_row, secure_button, secure_ghost_button, surface, tab_stop, tooltip};
use ui::glass::GlassExt;
use ui::icon::{ICON_MEDIUM, ICON_SMALL, Icon, MARK, MARK_ORIGINAL, icon};
use ui::motion::{EXIT, FADE, SLIDE, pop_in, pop_out, progress};
use ui::motion::{hover_fill, hover_fill_with};
use ui::text::OneLine;
use ui::theme::{Elevation, Secure, TEXT, TEXT_QUERY, TEXT_SMALL, Theme, type_scale};

use browser_core::layout::HeldWidths;
use browser_core::prompts::{TAIL, Tail};
use engine::{PromptKind, WebView};

use browser_core::command::Section;

pub(crate) mod backdrop;

pub use backdrop::StartBackdrop;

use crate::browser::{Browser, CommandMode, Suggestion, Target};
use crate::prefs::Pref;
use crate::profiles::profile_dot;
use crate::sidebar::site_icon;

fn floating() -> gpui::Div {
    ui::controls::raised_secure_surface(Theme::radius_panel(), Elevation::Floating.offset_blur()).mb_2().flex_none().text_size(px(TEXT))
}

const BANNER_HEIGHT: f32 = 42.;

type Ghost = (&'static str, SharedString, Rgba);

#[derive(Default)]
pub struct Floating {
    shown: Vec<Ghost>,
    leaving: Vec<(usize, Ghost, Instant)>,
}

impl Floating {
    fn update(&mut self, present: Vec<Ghost>, animate: bool) {
        let gone = self.shown.iter().enumerate().filter(|(_, g)| !present.iter().any(|p| p.0 == g.0));
        let gone: Vec<_> = gone.map(|(ix, g)| (ix, g.clone(), Instant::now())).collect();
        self.leaving.extend(gone.into_iter().filter(|_| animate));
        self.leaving.retain(|(_, g, at)| at.elapsed() < EXIT && !present.iter().any(|p| p.0 == g.0));
        self.shown = present;
    }
}

impl Browser {
    pub fn sidebar_shown(&self) -> f32 {
        let t = self.sidebar_toggled.filter(|_| !self.pref(Pref::ReduceMotion)).map_or(1., |at| progress(at, SLIDE));
        browser_core::layout::slide_at(self.sidebar_from, if self.sidebar_open { 1. } else { 0. }, t)
    }

    /// While the sidebar slides: how far it is shown and its whole share of the page's width.
    pub(crate) fn sidebar_slide(&self) -> Option<(f32, f32)> {
        self.sidebar_toggled.filter(|at| at.elapsed() < SLIDE && !self.pref(Pref::ReduceMotion))?;
        Some((self.sidebar_shown(), self.sidebar_width + crate::sidebar::SIDEBAR_MARGIN - gutter_shift()))
    }

    pub fn dismiss_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.in_space_popover(window, cx, |b, window, cx| b.dismiss_overlay(window, cx)) {
            return;
        }
        if self.profile_editor.as_ref().is_some_and(|e| e.floating) {
            return self.close_space_card(Some(window), cx);
        }
        if self.inline_editing() {
            return self.close_command(window, cx);
        }
        let animate = !self.pref(Pref::ReduceMotion) && (self.profile_editor.is_some() || self.model.active.is_some());
        if !animate || self.overlay_exit.is_some() {
            let back = self.launcher_from.filter(|k| self.model.active.is_none() && self.model.tab(*k).is_some());
            self.close_command(window, cx);
            if let Some(key) = back {
                self.activate(key, window, cx);
            }
            return;
        }
        let at = Instant::now();
        self.overlay_exit = Some(at);
        window.focus(&self.focus_handle(cx));
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(EXIT).await;
            this.update_in(cx, |b, window, cx| {
                if b.overlay_exit == Some(at) {
                    b.close_command(window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn settle_motion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_palette(window, cx);
        self.sync_toast(window, cx);
        self.sync_link_status(window, cx);
        let fade_done = self.page_fade.as_ref().is_some_and(|(_, at)| at.elapsed() >= FADE);
        if fade_done || self.overlay_open() || self.model.active.is_none() || self.active_dev_page().is_some() {
            let active = self.active_view();
            if let Some((outgoing, _)) = self.page_fade.take().filter(|(v, _)| !active.as_ref().is_some_and(|a| Rc::ptr_eq(a, v))) {
                outgoing.set_visible(false);
            }
        }
        let running = |at: Option<Instant>, d| at.is_some_and(|at: Instant| at.elapsed() < d);
        if self.settle_slide() || self.sidebar_slide().is_some() || self.page_fade.is_some() || running(self.overlay_exit, EXIT) {
            window.request_animation_frame();
        }
    }
}

/// The width `view` keeps while the sidebar slides; `slide` as in `HeldWidths::width`.
pub(crate) fn held_width(held: &RefCell<HeldWidths>, view: &Rc<WebView>, width: f32, slide: Option<(f32, f32)>) -> f32 {
    held.borrow_mut().width(Rc::as_ptr(view) as usize, width, slide, view.clipped_by_window())
}

/// How much the page area's left gutter narrows as the sidebar shows; the sidebar's share of the
/// page's width is its own width less this.
const GUTTER_SHIFT: f32 = 2.;

pub(crate) fn page_left(b: &Browser) -> f32 {
    Theme::frame() - gutter_shift() * b.sidebar_shown()
}

fn gutter_shift() -> f32 {
    GUTTER_SHIFT.min(Theme::frame())
}

pub(crate) fn banner(text: impl Into<SharedString>) -> gpui::Div {
    floating()
        .min_h(px(BANNER_HEIGHT))
        .pl_3p5()
        .pr_2()
        .py_1()
        .flex()
        .items_center()
        .gap_2()
        .child(div().flex_1().min_w_0().line_clamp(3).text_ellipsis().child(text.into()))
}

pub fn render(b: &mut Browser, window: &mut Window, cx: &mut Context<Browser>) -> AnyElement {
    b.settle_motion(window, cx);
    b.settle_split();
    if b.split_shown.moving() {
        window.request_animation_frame();
    }
    b.settle_screen(cx);
    b.show_returned_media(window, cx);
    if b.capture_overlay.as_ref().is_some_and(|o| b.model.active != Some(o.key)) {
        b.capture_overlay = None;
    }
    let reduce = ui::motion::reduced();
    let page = b.model.active.map(|k| b.page(k)).unwrap_or_default();
    let error = page.error;
    let mut items: Vec<(Ghost, gpui::Div)> = Vec::new();
    let mut push = |id: &'static str, text: String, color: Rgba, card: gpui::Div| items.push(((id, text.into(), color), card));
    warning_banners(b, cx, &mut push);
    crate::agent::banner(b, window, cx, &mut push);
    page_banners(b, page.notice, page.offer.as_ref(), error, cx, &mut push);

    if !b.overlay_open() {
        if let Some((title, card)) = prompt_card(b, window, cx) {
            push("prompt-card", title, Theme::text(), card);
        }
        if b.find_open && b.active_dev_page().is_none() {
            push("find-bar", String::new(), Theme::text(), find_bar(b, window, cx));
        }
    }

    let panel = floating_panel(b, items, reduce, window);
    let body = page_body(b, window, page.blocked.as_ref(), reduce, cx);
    panel.child(body).into_any_element()
}

fn warning_banners(b: &Browser, cx: &mut Context<Browser>, push: &mut impl FnMut(&'static str, String, Rgba, gpui::Div)) {
    let rules_warning = engine::builtin_rules_failed()
        .then(|| "Tarn's built-in protections failed to load: local-network blocking and HTTPS upgrades are off until Tarn restarts.".to_owned());
    for (id, warning) in [("banner-storage", &b.core.storage_warning), ("banner-window", &b.warning), ("banner-rules", &rules_warning)] {
        if let Some(warning) = warning {
            push(id, warning.clone(), Theme::warning(), banner(warning.clone()).text_color(Theme::warning()));
        }
    }
    if let Some(pending) = b.pending_external.as_ref().filter(|p| p.tab.is_none_or(|t| b.model.active == Some(t))) {
        let url = ui::text::bounded_url(pending.url.as_str());
        let text = match (&pending.tab, &pending.origin) {
            (None, _) => format!("Open “{url}” in another app?"),
            (Some(_), Some(origin)) => format!("{} wants to open “{url}” in another app", ui::text::bounded_origin(origin)),
            (Some(_), None) => format!("A page wants to open “{url}” in another app"),
        };
        push(
            "banner-external",
            text.clone(),
            Secure::text(),
            banner(text)
                .child(secure_button("ext-open", "Open", true).on_click(cx.listener(|b, _, _, cx| b.resolve_external(true, cx))))
                .child(secure_button("ext-cancel", "Cancel", false).on_click(cx.listener(|b, _, _, cx| b.resolve_external(false, cx)))),
        );
    }
}

fn page_banners(
    b: &Browser,
    notice: Option<String>,
    offer: Option<&crate::blocking::Offer>,
    error: Option<String>,
    cx: &mut Context<Browser>,
    push: &mut impl FnMut(&'static str, String, Rgba, gpui::Div),
) {
    if let Some(message) = notice {
        let text = ui::text::bounded_title(&message);
        let offer = offer.map(|o| match o {
            crate::blocking::Offer::Open(_) => "Open Anyway",
            crate::blocking::Offer::NewTab(_) => "Open Once",
            crate::blocking::Offer::WebKit(_) => "Open in WebKit",
            #[cfg(feature = "chromium")]
            crate::blocking::Offer::SwitchToWebKit => "Open in WebKit",
            crate::blocking::Offer::Reload => "Turn On",
            #[cfg(feature = "translation")]
            crate::blocking::Offer::Translate(..) => "Translate",
            #[cfg(feature = "translation")]
            crate::blocking::Offer::ShowOriginal => "Show Original",
        });
        push(
            "banner-notice",
            text.clone(),
            Theme::warning(),
            banner(text)
                .text_color(Theme::warning())
                .when_some(offer, |d, label| d.child(secure_button("notice-offer", label, false).on_click(cx.listener(|b, _, w, cx| b.take_offer(w, cx)))))
                .child(secure_button("notice-dismiss", "Dismiss", false).on_click(cx.listener(|b, _, _, cx| b.dismiss_error(cx)))),
        );
    }
    if let Some(key) = b.hang.hung(Instant::now()).filter(|k| b.model.active == Some(*k) && error.is_none()) {
        let text = engine::lifecycle::HANG_NOTE;
        push(
            "banner-hang",
            text.to_owned(),
            Theme::warning(),
            banner(text)
                .text_color(Theme::warning())
                .child(secure_button("hang-wait", "Wait", false).on_click(cx.listener(|b, _, _, cx| b.wait_for_page(cx))))
                .child(secure_button("hang-reload", "Reload", true).on_click(cx.listener(move |b, _, _, cx| b.reload_hung(key, cx)))),
        );
    }
    if let Some(message) = error {
        let text = format!("This page could not be loaded: {}", ui::text::bounded_title(&message));
        push(
            "banner-error",
            text.clone(),
            Theme::danger(),
            banner(text)
                .text_color(Theme::danger())
                .child(secure_button("err-retry", "Retry", true).on_click(cx.listener(|b, _, _, cx| {
                    b.dismiss_error(cx);
                    b.reload(cx);
                })))
                .child(secure_button("err-dismiss", "Dismiss", false).on_click(cx.listener(|b, _, _, cx| b.dismiss_error(cx)))),
        );
    }
}

fn find_bar(b: &Browser, window: &mut Window, cx: &mut Context<Browser>) -> gpui::Div {
    let focused = b.find_input.focus_handle(cx).is_focused(window);
    ui::glass::control(ui::controls::glass_surface(Theme::radius_panel()), Theme::radius_panel())
        .mb_2()
        .flex_none()
        .when(Theme::liquid().is_none(), |d| d.shadow(Elevation::Floating.shadow()))
        .when(focused, |d| d.border_color(Theme::accent()))
        .text_size(px(TEXT))
        .h(px(40.))
        .pl_3()
        .pr_1()
        .flex()
        .items_center()
        .gap_2()
        .child(icon(Icon::Search, 14., Theme::muted()))
        .child(ui::motion::shake(
            div().flex_1().min_w_0().overflow_hidden().child(b.find_input.clone()),
            ("find-shake", b.find_missed),
            b.find_missed == 0 || ui::motion::reduced(),
        ))
        .child(
            div()
                .flex_none()
                .text_size(px(TEXT_SMALL))
                .text_color(if matches!(b.find_count, Some((0, _))) { Theme::danger() } else { Theme::faint() })
                .child(browser_core::find::count_label(b.find_count.map(|c| c.0), b.find_count.and_then(|c| c.1))),
        )
        .child(div().w(px(1.)).h(px(18.)).flex_none().bg(Theme::separator()))
        .child(
            icon_button("find-prev", Icon::ChevronUp, true)
                .tooltip(crate::shortcuts::tip("Previous", &crate::FindPrevious))
                .on_click(cx.listener(|b, _, _, cx| b.find(true, cx))),
        )
        .child(
            icon_button("find-next", Icon::ChevronDown, true)
                .tooltip(crate::shortcuts::tip("Next", &crate::FindNext))
                .on_click(cx.listener(|b, _, _, cx| b.find(false, cx))),
        )
        .child(
            icon_button("find-close", Icon::Close, true).tooltip(tooltip("Done", Some("Esc".into()))).on_click(cx.listener(|b, _, w, cx| b.close_find(w, cx))),
        )
}

fn floating_panel(b: &mut Browser, items: Vec<(Ghost, gpui::Div)>, reduce: bool, window: &mut Window) -> gpui::Div {
    let present: Vec<Ghost> = items.iter().map(|(g, _)| g.clone()).collect();
    if !present.iter().map(|g| g.0).eq(b.floating.shown.iter().map(|g| g.0)) {
        b.layout_changed();
    }
    b.floating.update(present, !reduce);
    if !b.floating.leaving.is_empty() {
        window.request_animation_frame();
    }
    let mut cards: Vec<AnyElement> = items.into_iter().map(|((id, ..), card)| pop_in(card, id, reduce)).collect();
    for (ix, (_, text, color), at) in &b.floating.leaving {
        let t = progress(*at, EXIT);
        let ghost = banner(text.clone()).text_color(*color).min_h(px(0.)).h(px(BANNER_HEIGHT * (1. - t))).mb(px(8. * (1. - t))).opacity(1. - t);
        cards.insert((*ix).min(cards.len()), ghost.into_any_element());
    }
    let frame = Theme::frame();
    let left = page_left(b);
    let area = div().absolute().top_0().bottom(px(frame)).left(px(left)).right(px(frame)).child(crate::address::measure(b.address.content.clone()));
    div().flex_1().min_h_0().relative().flex().flex_col().p(px(frame)).pt_0().pl(px(left)).text_color(Theme::text()).child(area).children(cards)
}

fn page_body(b: &mut Browser, window: &mut Window, blocked: Option<&crate::blocking::BlockedPage>, reduce: bool, cx: &mut Context<Browser>) -> AnyElement {
    let exit = b.overlay_exit.map(|at| progress(at, EXIT));
    let leaving = |body: AnyElement| match exit {
        Some(t) => pop_out(div().flex_1().flex().flex_col().child(body), t).into_any_element(),
        None => body,
    };

    let start = (b.command_mode.is_some() && !b.inline_editing()) || b.model.active.is_none();
    if !start || !b.suggestions.is_empty() {
        b.quick_links_hovered = false;
    }
    if let Some(editor) = crate::profiles::render_editor(b, window, cx) {
        leaving(editor)
    } else if let Some(setup) = crate::onboarding::render(b, window, cx) {
        setup
    } else if b.shortcuts_open {
        leaving(pop_in(div().flex_1().min_h_0().flex().flex_col().child(crate::shortcuts::render(&b.shortcuts_scroll, cx)), "shortcuts", reduce))
    } else if let Some(reader) = crate::reader::render(b, cx) {
        leaving(pop_in(div().flex_1().min_h_0().flex().flex_col().child(reader), "reader", reduce))
    } else if start {
        leaving(self::start(b, window, reduce, cx))
    } else if let Some(split) = crate::split::render(b, window, cx) {
        split
    } else if let Some(blocked) = blocked {
        if let Some(view) = b.active_view() {
            view.set_frame(0., 0., 0., 0.);
        }
        crate::blocking::render_blocked(blocked, cx)
    } else if let Some(cert) = b.model.active.and_then(|key| crate::blocking::render_cert_page(b, key, cx)) {
        if let Some(view) = b.active_view() {
            view.set_frame(0., 0., 0., 0.);
        }
        cert
    } else if let Some((key, json)) = b.active_dev_page() {
        if let Some(view) = b.active_view() {
            view.set_frame(0., 0., 0., 0.);
        }
        crate::devtools::render(key, json, cx)
    } else if let Some(overlay) = b.model.active.and_then(|key| crate::capture_overlay::render(b, key, cx)) {
        if let Some(view) = b.active_view() {
            view.set_frame(0., 0., 0., 0.);
        }
        page_frame().relative().child(overlay).into_any_element()
    } else {
        page_view(b, reduce, cx)
    }
}

fn page_view(b: &Browser, reduce: bool, cx: &mut Context<Browser>) -> AnyElement {
    let view = b.active_view();
    let dropping = b.page_drop.filter(|_| b.tab_drag.is_some());
    let preset = b.responsive_preset();
    let slide = b.sidebar_slide().filter(|_| preset.is_none());
    let held = b.sidebar_held.clone();
    let alpha = b.page_fade.as_ref().map_or(1., |(_, at)| progress(*at, FADE));
    let link_rect = b.link_status.page.clone();
    let page = canvas(
        move |bounds, window, _| {
            let Some(view) = view else { return };
            view.set_alpha(alpha.into());
            let (x, y) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
            let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            // The drop zone is drawn by GPUI, below the page's native view, so the page steps into the half the drop leaves it.
            if let Some(before) = dropping {
                view.set_frame((x + if before { w / 2. } else { 0. }).into(), y.into(), (w / 2.).into(), h.into());
                return;
            }
            let fit = preset.map(|preset| devkit::responsive::fit(&preset, w, h));
            let page = fit.as_ref().map_or((x, y, w, h), |fit| (x + fit.x, y + fit.y, fit.width, fit.height));
            let width = held_width(&held, &view, page.2, slide);
            view.set_frame(page.0.into(), page.1.into(), width.into(), page.3.into());
            if let Some(fit) = fit {
                // WebKit's page zoom stops at 0.3; below that the CSS viewport is narrower than the preset.
                let scale = f64::from(fit.scale).max(engine::MIN_ZOOM);
                if (view.zoom() - scale).abs() > 0.001 {
                    view.set_zoom(scale);
                }
            }
            // A refresh during prepaint is dropped; the link bubble follows the page on the next frame.
            if link_rect.replace(page) != page {
                window.on_next_frame(|window, _| window.refresh());
            }
        },
        |_, _, _, _| {},
    )
    .size_full();
    let card = page_frame()
        .relative()
        .child(page)
        .children(dropping.map(|before| drop_zone(before, reduce)))
        .on_drag_move(cx.listener(|b, e: &gpui::DragMoveEvent<crate::sidebar::DraggedTab>, _, cx| {
            let dragged = e.drag(cx).key;
            let share = f32::from(e.event.position.x - e.bounds.origin.x) / f32::from(e.bounds.size.width).max(1.);
            let over = e.bounds.contains(&e.event.position) && !crate::shared::live_elsewhere(dragged, cx);
            let side = b.splits.drop_side(b.model.active, dragged, share).filter(|_| over);
            if b.page_drop != side {
                b.page_drop = side;
                cx.notify();
            }
        }))
        .on_drop(cx.listener(|b, dragged: &crate::sidebar::DraggedTab, window, cx| {
            if let Some(before) = b.page_drop.take() {
                b.drop_beside(dragged.key, before, window, cx);
            }
        }));
    match b.page_share() {
        Some(share) => crate::split::area().child(crate::split::place(share, card)).into_any_element(),
        None => card.into_any_element(),
    }
}

/// The half of the page a dragged tab would take as a new pane.
fn drop_zone(before: bool, reduce: bool) -> AnyElement {
    let label = browser_core::split::side_label(before);
    let zone = div()
        .size_full()
        .rounded(px((Theme::radius_page() - 2.).max(0.)))
        .bg(Theme::accent_soft())
        .border_1()
        .border_color(Theme::accent())
        .flex()
        .flex_col()
        .items_center()
        .justify_end()
        .gap_1p5()
        .pb_6()
        .text_size(px(TEXT_SMALL))
        .text_color(Theme::accent_text())
        .child(icon(Icon::Columns, ICON_SMALL, Theme::accent_text()))
        .child(label);
    let half = div().absolute().top_0().bottom_0().w(relative(0.5)).p_1p5().map(|d| if before { d.left_0() } else { d.right_0() });
    half.child(pop_in(zone, label, reduce)).into_any_element()
}

fn page_frame() -> gpui::Div {
    div().flex_1().min_h_0().rounded(px(Theme::radius_page())).bg(Theme::page()).border_1().border_color(Theme::hairline()).shadow(Elevation::Page.shadow())
}

const MAX_PROMPT_MESSAGE: usize = 600;

pub(crate) fn kind_name(kind: &PromptKind) -> &'static str {
    match kind {
        PromptKind::Alert | PromptKind::Confirm | PromptKind::Text { .. } => "confirm",
        PromptKind::Camera => "camera",
        PromptKind::Microphone => "microphone",
        PromptKind::CameraAndMicrophone => "camera+microphone",
        PromptKind::Credentials { .. } => "credentials",
        PromptKind::ClientCertificate { .. } => "certificate",
        PromptKind::ExtensionAccess { .. } => "extension",
        PromptKind::MaliciousDownload { .. } => "malicious download",
        PromptKind::ResendForm => "resend form",
    }
}

fn prompt_card(b: &Browser, window: &Window, cx: &mut Context<Browser>) -> Option<(String, gpui::Div)> {
    let prompt = b.active_prompt()?;
    let origin = match &prompt.top_origin {
        Some(top) => format!("{} (embedded in {})", ui::text::bounded_origin(&prompt.origin), ui::text::bounded_origin(top)),
        None => ui::text::bounded_origin(&prompt.origin),
    };
    let mut message: String = prompt.message.chars().filter(|c| *c == '\n' || (!c.is_control() && !ui::text::is_bidi(*c))).take(MAX_PROMPT_MESSAGE).collect();
    if prompt.message.chars().count() > MAX_PROMPT_MESSAGE {
        message.push('…');
    }
    let (lead, ask) = match &prompt.kind {
        PromptKind::Alert | PromptKind::Confirm | PromptKind::Text { .. } => (origin, "says".to_owned()),
        PromptKind::Camera => (origin, "wants to use your camera".into()),
        PromptKind::Microphone => (origin, "wants to use your microphone".into()),
        PromptKind::CameraAndMicrophone => (origin, "wants to use your camera and microphone".into()),
        PromptKind::Credentials { realm } => {
            (origin, format!("asks you to sign in{}", if realm.is_empty() { String::new() } else { format!(" ({})", ui::text::bounded_title(realm)) }))
        }
        PromptKind::ClientCertificate { .. } => (origin, "asks for a certificate to identify you".into()),
        PromptKind::ExtensionAccess { extension, key } => (
            format!("The extension \u{201C}{}\u{201D}", crate::extensions::shown(extension)),
            format!("({}) wants to read and change {origin}", b.extension_badge(key)),
        ),
        PromptKind::MaliciousDownload { file } => (format!("Keep \u{201C}{}\u{201D}", ui::text::bounded_title(file)), format!("from {origin}?")),
        PromptKind::ResendForm => (origin, browser_core::prompts::RESEND_ASK.to_owned()),
    };
    let title = format!("{lead} {ask}");
    let kind = kind_name(&prompt.kind);
    let detail = if message.is_empty() { browser_core::prompts::meaning(kind).map(str::to_owned) } else { Some(message) };
    let remember_allowed = matches!(prompt.kind, PromptKind::ExtensionAccess { .. })
        || b.model.active.is_some_and(|key| {
            let page = prompt.top_origin.as_deref().unwrap_or(&prompt.origin);
            b.level_for_tab(key, page).max(b.level_for_tab(key, &prompt.origin)) == shield::ShieldLevel::Standard
        });
    let field = |input: gpui::Entity<ui::text_input::TextInput>| field(input.focus_handle(cx).is_focused(window)).w(px(320.)).py_0p5().child(input);
    let warn = matches!(
        prompt.kind,
        PromptKind::MaliciousDownload { .. } | PromptKind::ResendForm | PromptKind::Alert | PromptKind::Confirm | PromptKind::Text { .. }
    );
    let glyph = Icon::named(browser_core::glyphs::glyph(kind)).unwrap_or(Icon::Info);
    let tile = ui::controls::tinted_tile(glyph, 32., if warn { Secure::warning() } else { Secure::accent() });
    let keyed = browser_core::prompts::return_answers(kind);
    let main = move |button: Stateful<gpui::Div>| if keyed { button.child(ui::controls::key_cap_on("\u{21a9}", Theme::on_accent())) } else { button };
    let answer = |remember: bool, accept: bool| {
        cx.listener(move |b: &mut Browser, _, w, cx| {
            if accept && b.prompt_guarded() {
                return;
            }
            b.remember_permission = remember;
            b.answer_prompt(accept, false, w, cx);
        })
    };
    let silence = || {
        secure_ghost_button("prompt-silence", "Block requests from this page").on_click(cx.listener(|b, _, w, cx| {
            b.remember_permission = false;
            b.answer_prompt(false, true, w, cx);
        }))
    };
    let buttons = div().flex().flex_none().gap_2().items_center();
    let buttons = match &prompt.kind {
        k if k.is_permission() => buttons
            .child(silence())
            .child(secure_ghost_button("prompt-decline", "Deny").on_click(answer(false, false)))
            .child(secure_button("prompt-accept", "Allow Once", !remember_allowed).on_click(answer(false, true)))
            .when(remember_allowed, |d| d.child(secure_button("prompt-remember", "Always Allow", true).on_click(answer(true, true)))),
        PromptKind::Alert => buttons.child(silence()).child(main(secure_button("prompt-accept", "OK", true)).on_click(answer(false, true))),
        PromptKind::MaliciousDownload { .. } => buttons
            .child(secure_button("prompt-accept", "Keep Anyway", false).text_color(Secure::danger()).on_click(answer(false, true)))
            .child(secure_button("prompt-decline", "Cancel Download", true).on_click(answer(false, false))),
        PromptKind::ResendForm => buttons
            .child(secure_button("prompt-accept", "Send Again", false).text_color(Secure::danger()).on_click(answer(false, true)))
            .child(secure_button("prompt-decline", "Cancel", true).on_click(answer(false, false))),
        PromptKind::ClientCertificate { .. } => buttons.child(silence()).child(secure_ghost_button("prompt-decline", "Cancel").on_click(answer(false, false))),
        PromptKind::Credentials { .. } => buttons
            .child(silence())
            .child(secure_ghost_button("prompt-decline", "Cancel").on_click(answer(false, false)))
            .child(secure_button("prompt-accept", "Sign In", true).on_click(answer(false, true))),
        _ => buttons
            .child(silence())
            .child(secure_ghost_button("prompt-decline", "Cancel").on_click(answer(false, false)))
            .child(main(secure_button("prompt-accept", "OK", true)).on_click(answer(false, true))),
    };
    let certificates = match &prompt.kind {
        PromptKind::ClientCertificate { names } => Some(names.clone()),
        _ => None,
    };
    let card = floating()
        .px_3()
        .py_2p5()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(tile)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(
                            div().child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_x_1()
                                    .child(div().font_weight(FontWeight::BOLD).child(lead))
                                    .child(div().text_color(Secure::muted()).child(ask)),
                            ),
                        )
                        .when_some(detail, |d, detail| d.child(div().text_size(px(TEXT_SMALL)).text_color(Secure::muted()).child(detail))),
                )
                .child(buttons),
        )
        .when(prompt.insecure && matches!(prompt.kind, PromptKind::Credentials { .. }), |d| {
            d.child(div().text_color(Secure::warning()).child("This connection is not secure: the password would be sent unencrypted."))
        })
        .when(matches!(prompt.kind, PromptKind::Text { .. }), |d| d.child(field(b.prompt_input.clone())))
        .when(matches!(prompt.kind, PromptKind::Credentials { .. }), |d| d.child(field(b.auth_user.clone())).child(field(b.auth_pass.clone())))
        .when_some(certificates, |d, names| {
            d.children(names.iter().enumerate().map(|(i, name)| {
                secure_button(("prompt-certificate", i), ui::text::bounded_title(name), false)
                    .on_click(cx.listener(move |b: &mut Browser, _, w, cx| b.choose_certificate(i, w, cx)))
            }))
        });
    let tailed = prompt.kind.is_permission().then(|| prompt_tail(b.address.request.clone()));
    Some((title, div().relative().flex_none().mb_2().child(card.mb_0()).children(tailed)))
}

fn prompt_tail(request: Rc<Cell<Bounds<Pixels>>>) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |card, _, window, _| {
            let at = request.get();
            let f = f32::from;
            let tail = browser_core::prompts::tail(
                (f(at.center().x), f(at.top()), f(at.bottom())),
                (f(card.left()), f(card.right()), f(card.top()), f(card.bottom())),
                Theme::radius_panel(),
            );
            let (x, edge, out) = match tail {
                _ if at.size.width <= px(0.) => return,
                Some(Tail::Top(x)) => (card.left() + px(x), card.top(), -1.),
                Some(Tail::Bottom(x)) => (card.left() + px(x), card.bottom(), 1.),
                None => return,
            };
            let reach = px(TAIL);
            let (base, tip) = (edge - px(out), edge + reach * out);
            let mut fill = PathBuilder::fill();
            fill.move_to(point(x - reach, base));
            fill.line_to(point(x, tip));
            fill.line_to(point(x + reach, base));
            fill.close();
            let mut rim = PathBuilder::stroke(px(1.));
            rim.move_to(point(x - reach, edge));
            rim.line_to(point(x, tip));
            rim.line_to(point(x + reach, edge));
            if let (Ok(fill), Ok(rim)) = (fill.build(), rim.build()) {
                window.paint_path(fill, Secure::surface());
                window.paint_path(rim, Secure::ring());
            }
        },
    )
    .absolute()
    .inset_0()
}

fn suggestion_tile(b: &Browser, s: &Suggestion, selected: bool) -> gpui::Div {
    use ui::command::Input;
    let url = match &s.target {
        Target::Tab(key) | Target::Find(key, _) => b.model.tab(*key).map(|t| t.url.clone()),
        Target::Url(u) | Target::Input(Input::Navigate(u)) => Some(u.to_string()),
        Target::Input(_) | Target::Action(_) | Target::Copy(_) | Target::Snippet(_) | Target::Act(..) => None,
    };
    let glyph = match &s.target {
        Target::Input(Input::Command(_)) | Target::Action(_) | Target::Act(..) => Icon::named(browser_core::command::glyph(&s.label)).unwrap_or(Icon::Command),
        Target::Input(Input::External(_)) => Icon::AppWindow,
        Target::Copy(_) => Icon::Copy,
        Target::Snippet(_) => Icon::FileText,
        _ => Icon::Search,
    };
    let tile = div().size(px(18.)).flex().flex_none().items_center().justify_center();
    match url {
        Some(url) => tile.child(site_icon(b, &url, 16.)),
        None => tile.child(icon(glyph, 15., if selected { Theme::text() } else { Theme::faint() })),
    }
}

pub const SUGGESTION_ROW: f32 = 40.;
pub const SECTION_HEADER: f32 = 26.;
/// Rows a suggestion list shows before it scrolls.
pub const SHOWN_SUGGESTIONS: usize = 10;

fn section(target: &Target) -> Section {
    match target {
        Target::Input(ui::command::Input::Command(_)) | Target::Action(_) => Section::Commands,
        Target::Tab(_) | Target::Find(..) => Section::Tabs,
        Target::Url(_) => Section::History,
        Target::Input(_) | Target::Copy(_) | Target::Snippet(_) | Target::Act(..) => Section::Suggestions,
    }
}

pub fn sections(rows: &[Suggestion]) -> Vec<Option<Section>> {
    if rows.iter().any(|s| matches!(s.target, Target::Act(..))) {
        return vec![None; rows.len()];
    }
    browser_core::command::section_headers(&rows.iter().map(|s| s.section.unwrap_or_else(|| section(&s.target))).collect::<Vec<_>>())
}

/// The row's button that opens its actions page; shown on the highlighted row only.
pub(crate) fn more_button(ix: usize, label: &str, selected: bool) -> Stateful<gpui::Div> {
    div()
        .id(("suggestion-more", ix))
        .size(px(24.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(Theme::radius_small()))
        .cursor_pointer()
        .relative()
        .child(hover_fill(Theme::radius_small()))
        .when(!selected, |d| d.invisible())
        .tooltip(tooltip(format!("Actions for {label}"), Some("\u{2192}".into())))
        .child(icon(Icon::Ellipsis, ICON_SMALL, Theme::muted()))
}

fn suggestion_row(b: &Browser, ix: usize, s: &Suggestion) -> Stateful<gpui::Div> {
    let selected = ix == b.selected;
    let rejected = matches!(s.target, Target::Input(ui::command::Input::Rejected));
    let command = section(&s.target) == Section::Commands || matches!(s.target, Target::Act(..));
    list_row(("suggestion", ix), selected)
        .group("suggestion")
        .h(px(SUGGESTION_ROW))
        .mx_1p5()
        .px_1p5()
        .gap_3()
        .child(suggestion_tile(b, s, selected))
        .child(
            div()
                .flex_1()
                .font_weight(ui::theme::weight(type_scale::ROW))
                .text_color(if rejected { Theme::danger() } else { Theme::text() })
                .one_line(s.label.clone()),
        )
        .map(|d| match command {
            true => d.child(
                div()
                    .flex_none()
                    .text_size(px(TEXT_SMALL))
                    .text_color(if selected { Theme::muted() } else { Theme::faint() })
                    .child(ui::controls::keys(&s.detail)),
            ),
            false => d.child(div().max_w(px(260.)).text_size(px(TEXT_SMALL)).text_color(Theme::muted()).one_line(s.detail.clone())),
        })
}

/// What the keys do in a list of suggestions, said once under it (`browser_core::palette::footer_hints`).
pub(crate) fn quiet_footer(on_actions: bool) -> gpui::Div {
    key_footer(browser_core::palette::footer_hints(on_actions))
}

/// Each key beside what it does, quietly, at the foot of a list: the command bar's and the Library's.
pub(crate) fn key_footer(hints: &[(&str, &str)]) -> gpui::Div {
    let hint = |&(key, label): &(&str, &str)| div().flex().items_center().gap_1p5().child(label.to_owned()).child(ui::controls::key_cap(key.to_owned()));
    div().flex().items_center().justify_end().gap_4().text_size(px(TEXT_SMALL)).text_color(Theme::faint()).children(hints.iter().map(hint))
}

pub fn suggestion_rows(b: &Browser, more: impl Fn(usize, Stateful<gpui::Div>) -> Stateful<gpui::Div>) -> Vec<Stateful<gpui::Div>> {
    let headers = sections(&b.suggestions);
    b.suggestions
        .iter()
        .enumerate()
        .map(|(ix, s)| {
            let actions = (b.actions_page.is_none() && b.row_item(s).is_some()).then(|| more(ix, more_button(ix, &s.label, ix == b.selected)));
            div()
                .id(("suggestion-item", ix))
                .flex()
                .flex_col()
                .children(headers[ix].map(|h| crate::address::section_header(h.title())))
                .child(ui::motion::stagger_in(suggestion_row(b, ix, s).children(actions), ("suggestion-in", ix), ix, ui::motion::reduced()))
        })
        .collect()
}

pub(crate) static MARK_IMAGES: [LazyLock<Option<Arc<RenderImage>>>; 2] =
    [LazyLock::new(|| mark_image(MARK, 192)), LazyLock::new(|| mark_image(MARK_ORIGINAL, 192))];

static ORIGINAL_LOGO: AtomicBool = AtomicBool::new(false);

pub(crate) fn set_original_logo(original: bool) {
    ORIGINAL_LOGO.store(original, Ordering::Relaxed);
}

pub(crate) fn original_logo() -> bool {
    ORIGINAL_LOGO.load(Ordering::Relaxed)
}

/// The brand mark the user chose, rasterized, or its SVG when that fails.
pub(crate) fn chosen_mark() -> gpui::Img {
    let original = original_logo();
    MARK_IMAGES[usize::from(original)].clone().map_or_else(|| img(if original { MARK_ORIGINAL } else { MARK }), img)
}

pub(crate) fn mark_image(path: &str, side: u32) -> Option<Arc<RenderImage>> {
    let svg = ui::icon::Assets.load(path).ok()??;
    pixmap_image(crate::shield_card::rasterize(std::str::from_utf8(&svg).ok()?, side, false)?)
}

/// The mark as contours without its tile, set on Liquid Glass, which takes the tile's place: light
/// lines on dark glass, dark lines on light glass.
static GLASS_MARK_IMAGES: LazyLock<[Option<Arc<RenderImage>>; 2]> = LazyLock::new(|| [glass_mark(255.), glass_mark(40.)]);

fn glass_mark(ink: f32) -> Option<Arc<RenderImage>> {
    let svg = ui::icon::Assets.load(MARK).ok()??;
    let svg = std::str::from_utf8(&svg).ok()?;
    let tile = r##"<rect id="tile" width="100" height="100" fill="url(#tileG)"/>"##;
    svg.contains(tile).then_some(())?;
    let pixmap = crate::shield_card::rasterize(&svg.replace(tile, ""), 192, false)?;
    pixmap_image(contours(&pixmap, ink)?)
}

/// The shapes as contours in `ink` on a faint frost, for the mark drawn as glass. Edges along the
/// mark's own rounded outline are left out, and lines are thickened so they read at small sizes.
fn contours(src: &resvg::tiny_skia::Pixmap, ink: f32) -> Option<resvg::tiny_skia::Pixmap> {
    let (w, h) = (src.width() as usize, src.height() as usize);
    let side = w as f32;
    let radius = mark_radius(side);
    let inside = |x: usize, y: usize| {
        let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
        let (cx, cy) = (px.clamp(radius, side - radius), py.clamp(radius, side - radius));
        let corner = radius - ((px - cx).powi(2) + (py - cy).powi(2)).sqrt();
        corner.min(px).min(py).min(side - px).min(side - py)
    };
    let px = |x: usize, y: usize| {
        let p = &src.data()[(y * w + x) * 4..][..4];
        let a = f32::from(p[3]) / 255.;
        let l = if a > 0. { (0.3 * f32::from(p[0]) + 0.59 * f32::from(p[1]) + 0.11 * f32::from(p[2])) / a } else { 0. };
        (a, l)
    };
    let mut lines = vec![0f32; w * h];
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            if inside(x, y) < 3. {
                continue;
            }
            let (a, l) = px(x, y);
            let edge = [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)]
                .iter()
                .map(|&(nx, ny)| {
                    let (na, nl) = px(nx, ny);
                    ((na - a).abs() * 255.).max((nl * na - l * a).abs() * 0.9)
                })
                .fold(0., f32::max);
            lines[y * w + x] = (edge / 40.).clamp(0., 1.);
        }
    }
    let mut out = resvg::tiny_skia::Pixmap::new(src.width(), src.height())?;
    let data = out.data_mut();
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let thick = (y - 1..=y + 1).flat_map(|yy| (x - 1..=x + 1).map(move |xx| (xx, yy))).map(|(xx, yy)| lines[yy * w + xx]).fold(0., f32::max);
            let line = lines[y * w + x].max(thick * 0.75);
            let alpha = (px(x, y).0 * 0.14).max(line * 0.9);
            let (v, a) = ((alpha * ink).round() as u8, (alpha * 255.).round() as u8);
            data[(y * w + x) * 4..][..4].copy_from_slice(&[v, v, v, a]);
        }
    }
    Some(out)
}

/// The corner radius of a mark `side` units wide: its app-icon corners, 230 of 1024.
fn mark_radius(side: f32) -> f32 {
    side * 230. / 1024.
}

fn start_mark() -> gpui::AnyElement {
    const SIDE: f32 = 40.;
    match (Theme::liquid(), GLASS_MARK_IMAGES[usize::from(Theme::is_light())].clone()) {
        (Some(_), Some(mark)) if !original_logo() => {
            ui::glass::control(div().relative().size(px(SIDE)).flex_none(), mark_radius(SIDE)).child(img(mark).size_full()).into_any_element()
        }
        _ => chosen_mark().w(px(SIDE)).h(px(SIDE)).flex_none().into_any_element(),
    }
}

/// A rendered pixmap as an image GPUI can draw: straight alpha, in BGRA order.
pub(crate) fn pixmap_image(pixmap: resvg::tiny_skia::Pixmap) -> Option<Arc<RenderImage>> {
    let (width, height) = (pixmap.width(), pixmap.height());
    let mut bgra = pixmap.take();
    for p in bgra.as_chunks_mut::<4>().0 {
        if let a @ 1..=254 = p[3] {
            for c in &mut p[..3] {
                *c = (u16::from(*c) * 255 / u16::from(a)).min(255) as u8;
            }
        }
        p.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new([image::Frame::new(image::RgbaImage::from_raw(width, height, bgra)?)])))
}

/// The card is built without Liquid Glass: the platform draws its glass below the start page's
/// backdrop, which would show through the card.
fn start(b: &Browser, window: &Window, reduce: bool, cx: &mut Context<Browser>) -> AnyElement {
    let mark = start_mark();
    Theme::without_liquid(|| start_card(b, window, reduce, mark, cx))
}

fn start_card(b: &Browser, window: &Window, reduce: bool, mark: AnyElement, cx: &mut Context<Browser>) -> AnyElement {
    let typing = b.command_mode.is_some() && !b.inline_editing();
    let input: AnyElement =
        if typing { b.command.clone().into_any_element() } else { div().text_color(Theme::faint()).child("Search or enter address").into_any_element() };
    let space = b.model.current_space().map(|s| SharedString::from(ui::text::bounded_title(&s.space.name))).unwrap_or_default();
    let (level, color) = b.current_loaded().map(|rt| (rt.profile.shield_level, rt.profile.color.clone())).unwrap_or_default();
    let chip = |content: gpui::Div| {
        content
            .h(px(28.))
            .px_2p5()
            .flex()
            .items_center()
            .gap_1p5()
            .rounded(px(Theme::radius_control(28.)))
            .sunken(Theme::radius_control(28.))
            .text_size(px(TEXT_SMALL))
            .text_color(Theme::muted())
            .map(|d| ui::glass::control(d, Theme::radius_control(28.)))
    };
    let suggestions = div()
        .id("start-suggestions")
        .track_scroll(&b.suggestions_scroll)
        .max_h(px(SUGGESTION_ROW * SHOWN_SUGGESTIONS as f32 + 12.))
        .min_h_0()
        .overflow_y_scroll()
        .py_1p5()
        .border_t_1()
        .border_color(Theme::hairline())
        .children(
            suggestion_rows(b, |ix, more| {
                more.on_click(cx.listener(move |b, _, _, cx| {
                    cx.stop_propagation();
                    b.open_actions(ix, cx);
                }))
            })
            .into_iter()
            .enumerate()
            .map(|(ix, row)| row.on_click(cx.listener(move |b, _, window, cx| b.submit_command(ix, window, cx)))),
        );
    let (space_at, shield_at) = (std::rc::Rc::<std::cell::Cell<_>>::default(), std::rc::Rc::<std::cell::Cell<_>>::default());
    let card = ui::controls::glass_surface(Theme::radius_card())
        .id("start-card")
        .w_full()
        .min_h_0()
        .flex()
        .flex_col()
        .map(|d| match Theme::liquid() {
            Some(_) => ui::glass::control(d, Theme::radius_card()),
            None => ui::glass::floating(
                d.panel_fill(Theme::radius_card(), Theme::surface(), Some(Elevation::Modal.offset_blur()), Theme::surface_gradient()),
                Theme::radius_card(),
            ),
        })
        .text_size(px(TEXT))
        .when(!typing, |d| d.cursor_pointer().on_click(cx.listener(|b, _, w, cx| b.open_command(CommandMode::NewTab, w, cx))))
        .child(
            div()
                .h(px(SEARCH_ROW))
                .flex_none()
                .px_4()
                .flex()
                .items_center()
                .gap_3()
                .text_size(px(TEXT_QUERY))
                .on_key_down(cx.listener(|b, e: &gpui::KeyDownEvent, _, cx| b.suggestion_key(e, cx)))
                .child(icon(Icon::Search, ICON_MEDIUM, Theme::muted()))
                .child(ui::motion::shake(div().flex_1().overflow_hidden().child(input), ("start-shake", b.rejected), b.rejected == 0 || reduce))
                .when(b.rejected > 0 && reduce, |d| {
                    d.child(div().flex_none().text_size(px(TEXT_SMALL)).text_color(Theme::danger()).child(browser_core::palette::INVALID_ADDRESS))
                }),
        )
        .when(typing && !b.suggestions.is_empty(), |d| d.child(suggestions))
        .when(typing && !b.suggestions.is_empty(), |d| {
            d.child(quiet_footer(b.actions_page.is_some()).flex_none().h(px(34.)).px_4().border_t_1().border_color(Theme::hairline()))
        })
        .when(!typing || b.suggestions.is_empty(), |d| {
            d.child(
                div()
                    .flex_none()
                    .px_3()
                    .pb_3()
                    .when(typing && !b.suggestions.is_empty(), |d| d.pt_1())
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        tab_stop(chip(div()).id("start-space"))
                            .cursor_pointer()
                            .relative()
                            .child(hover_fill(Theme::radius_row()))
                            .tooltip(tooltip("Space Options", None))
                            .child(profile_dot(&color, 8.))
                            .child(icon(Icon::Folder, 12., Theme::muted()))
                            .child(space)
                            .child(crate::address::measure(space_at.clone()))
                            .on_click(cx.listener(move |b, _, w, cx| {
                                b.menu_at = Some(space_at.get());
                                b.space_menu(b.model.space_ix, w, cx);
                                b.keep_command_focus(typing, w, cx);
                            })),
                    )
                    .child(tab_stop(start_shield(level)).child(crate::address::measure(shield_at.clone())).on_click(cx.listener(move |b, _, w, cx| {
                        b.menu_at = Some(shield_at.get());
                        b.shield_menu(w, cx);
                        b.keep_command_focus(typing, w, cx);
                    }))),
            )
        });
    let servers = b.devtools_on().then(|| {
        let ports = b.local_servers.clone().unwrap_or_default();
        surface(Theme::radius_panel())
            .occlude()
            .w(px(680.))
            .max_w_full()
            .p_2()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .text_size(px(TEXT_SMALL))
            .text_color(Theme::muted())
            .child(icon(Icon::Code, ICON_SMALL, Theme::muted()))
            .child(match &b.local_servers {
                None => "Looking for local servers…",
                Some(p) if p.is_empty() => "No local servers on common dev ports",
                Some(_) => "Local servers",
            })
            .children(ports.into_iter().map(|port| {
                chip(div())
                    .id(("server", port as usize))
                    .cursor_pointer()
                    .relative()
                    .child(hover_fill(Theme::radius_row()))
                    .child(SharedString::from(format!("localhost:{port}")))
                    .on_click(cx.listener(move |b, _, w, cx| b.open_local_server(port, w, cx)))
            }))
            .child(button("servers-refresh", "Refresh", false).on_click(cx.listener(|b, _, _, cx| b.refresh_local_servers(cx))))
    });
    let card_at = b.start_backdrop.update(cx, |backdrop, _| {
        backdrop.reduce = reduce;
        backdrop.card.clone()
    });
    let column = div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .pt(relative(0.22))
        .px_4()
        .pb_4()
        .gap(px(22.))
        .child(mark)
        .child(pop_in(
            div()
                .relative()
                .w(px(680.))
                .max_w_full()
                .min_h_0()
                .flex()
                .flex_col()
                .child(b.search_fx.clone())
                .child(card.occlude())
                .child(crate::address::measure(card_at)),
            ("start-card", typing as usize),
            reduce,
        ))
        .children((!typing).then(|| pinned_tiles(b, cx)).flatten())
        .children(crate::quick_links::row(b, typing, cx))
        .children(servers);
    b.search_fx.update(cx, |fx, _| fx.reduce = reduce);
    div()
        .flex_1()
        .min_h_0()
        .relative()
        .when(typing && b.command_mode != Some(CommandMode::NewTab), |d| {
            d.on_mouse_down(gpui::MouseButton::Left, cx.listener(|b, _, w, cx| b.dismiss_overlay(w, cx)))
        })
        .child(b.start_backdrop.clone())
        .child(column)
        .children(crate::quick_links::card(b, window, cx))
        .into_any_element()
}

type Input = Rc<std::cell::Cell<Option<Instant>>>;

#[derive(Default)]
pub(crate) struct Watch {
    input: Input,
    pointer: Rc<std::cell::Cell<Option<gpui::Point<gpui::Pixels>>>>,
    keys: Option<gpui::Subscription>,
    start: bool,
}

impl Watch {
    pub(crate) fn start_backdrop(&self) -> StartBackdrop {
        StartBackdrop::new(Motion::new(self.input.clone()))
    }

    pub(crate) fn search_fx(&self) -> SearchFx {
        SearchFx { reduce: false, motion: Motion::new(self.input.clone()) }
    }

    pub(crate) fn element(&mut self, start: bool, views: [gpui::EntityId; 2], window: &Window, cx: &mut Context<Browser>) -> impl IntoElement + use<> {
        fn on<E: gpui::MouseEvent>(window: &mut Window, input: &Input, views: [gpui::EntityId; 2], counts: impl Fn(&E) -> bool + 'static) {
            let input = input.clone();
            window.on_mouse_event(move |event: &E, phase, _, cx| {
                if phase == gpui::DispatchPhase::Capture && counts(event) && input.replace(Some(Instant::now())).is_none() {
                    views.into_iter().for_each(|id| cx.notify(id));
                }
            });
        }
        if std::mem::replace(&mut self.start, start) != start && start {
            self.input.set(Some(Instant::now()));
        }
        if self.keys.is_none() {
            let (input, handle) = (self.input.clone(), window.window_handle());
            self.keys = Some(cx.observe_keystrokes(move |_, _, window, cx| {
                if window.window_handle() == handle && input.replace(Some(Instant::now())).is_none() {
                    views.into_iter().for_each(|id| gpui::App::notify(cx, id));
                }
            }));
        }
        let (input, pointer) = (self.input.clone(), self.pointer.clone());
        canvas(
            |_, _, _| {},
            move |_, (), window, _| {
                let pointer = pointer.clone();
                on(window, &input, views, move |e: &gpui::MouseMoveEvent| {
                    let moved =
                        pointer.get().is_some_and(|p| browser_core::effects::moved((p.x.into(), p.y.into()), (e.position.x.into(), e.position.y.into())));
                    if moved || pointer.get().is_none() {
                        pointer.set(Some(e.position));
                    }
                    moved
                });
                on(window, &input, views, |_: &gpui::MouseDownEvent| true);
                on(window, &input, views, |_: &gpui::ScrollWheelEvent| true);
            },
        )
        .absolute()
    }
}

struct Motion {
    input: Input,
    clock: browser_core::effects::Clock,
    ticking: Rc<std::cell::Cell<bool>>,
    active: bool,
}

impl Motion {
    fn new(input: Input) -> Self {
        Motion { input, clock: Default::default(), ticking: Default::default(), active: false }
    }

    fn elapsed<V: 'static>(&mut self, run: bool, frame: std::time::Duration, window: &Window, cx: &mut Context<V>) -> std::time::Duration {
        let now = Instant::now();
        let active = engine::app_active() && crate::shared::window_in_use(window);
        if active && !self.active {
            self.input.set(Some(now));
        }
        self.active = active;
        if !self.input.get().is_some_and(|at| browser_core::effects::awake(now - at)) {
            self.input.set(None);
        }
        let Some(elapsed) = self.clock.tick(now, run && active && self.input.get().is_some()) else { return self.clock.held() };
        if !self.ticking.replace(true) {
            let ticking = self.ticking.clone();
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(frame).await;
                ticking.set(false);
                this.update(cx, |_, cx| cx.notify()).ok();
            })
            .detach();
        }
        elapsed
    }
}

/// The current space's pinned tabs as tiles under the start card; one click shows the tab.
fn pinned_tiles(b: &Browser, cx: &mut Context<Browser>) -> Option<gpui::Div> {
    let pins: Vec<_> = browser_core::sidebar::start_pins(&b.model).into_iter().filter_map(|key| Some((key, b.model.tab(key)?))).collect();
    (!pins.is_empty()).then(|| {
        let tiles = pins.into_iter().map(|(key, t)| {
            let title = SharedString::from(crate::tabs::display_title(t));
            tab_stop(div().id(("start-pin", t.id as u64)))
                .relative()
                .min_w_0()
                .pt_2p5()
                .pb_2()
                .px_1()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(7.))
                .rounded(px(Theme::radius_tile()))
                .cursor_pointer()
                .occlude()
                .child(hover_fill(Theme::radius_tile()))
                .child(div().size(px(40.)).flex().items_center().justify_center().child(crate::sidebar::tab_icon(b, &t.url, 40., false)))
                .child(div().w_full().flex().justify_center().text_size(px(TEXT_SMALL)).text_color(Theme::muted()).child(div().one_line(title.clone())))
                .tooltip(tooltip(title, None))
                .on_click(cx.listener(move |b, _, w, cx| b.switch_to(key, w, cx)))
        });
        div()
            .w(px(680.))
            .max_w_full()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().mx_1().type_style(type_scale::SECTION).text_color(Theme::muted()).child("Pinned"))
            .child(div().grid().grid_cols(browser_core::sidebar::START_PINS as u16).gap(px(10.)).children(tiles))
    })
}

/// The start card's Shield level, in the fixed security palette (threat model S29).
fn start_shield(level: shield::ShieldLevel) -> Stateful<gpui::Div> {
    div()
        .id("start-shield")
        .h(px(28.))
        .px_2p5()
        .flex()
        .items_center()
        .gap_1p5()
        .rounded(px(Theme::radius_control(28.)))
        .map(|d| crate::toolbar::secure_field(d, Theme::radius_control(28.)))
        .cursor_pointer()
        .relative()
        .child(hover_fill_with(Theme::radius_control(28.), Secure::hover(), Secure::pressed()))
        .tooltip(tooltip(format!("Shield: {} — Change Level", level.label()), None))
        .font_family(ui::theme::SYSTEM_FONT)
        .text_size(px(TEXT_SMALL))
        .text_color(Secure::muted())
        .child(icon(Icon::Shield, 12., Secure::muted()))
        .child(level.label())
}

/// Height of the search row the effect frames; flames rise from its top edge.
const SEARCH_ROW: f32 = 54.;

/// The theme's search bar effect behind the start and command card (`browser_core::effects`),
/// redrawn at `effects::FPS` while its window is the active one of the active app; its own view,
/// like `StartBackdrop`, and held like it. One still frame while motion is reduced.
pub struct SearchFx {
    pub(crate) reduce: bool,
    motion: Motion,
}

impl gpui::Render for SearchFx {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use browser_core::effects::{self, Effect};
        let style = Theme::search_effect();
        let effect = style.kind;
        let animate = !self.reduce && effect.fps() > 0.;
        let elapsed = self.motion.elapsed(animate, std::time::Duration::from_secs_f32(1. / effect.fps().max(1.)), window, cx);
        let t = if animate { style.clock(elapsed) } else { effects::STILL };
        let (side, rise) = effects::reach(effect, SEARCH_ROW);
        let color = style.color(0).map_or_else(Theme::accent, gpui::rgba);
        let layer = div().absolute().top(px(-rise)).left(px(-side)).right(px(-side)).bottom(px(-side)).overflow_hidden();
        // The card sits on an opaque copy of the page colour, so the effect never shows through a
        // translucent card behind its text.
        let card = || div().absolute().top(px(rise)).left(px(side)).right(px(side)).bottom(px(side)).rounded(px(Theme::radius_card()));
        let underlay = card().bg(Rgba { a: 1., ..Theme::page() });
        if effect == Effect::None {
            return layer;
        }
        let dots = canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let w = f32::from(bounds.size.width) - 2. * side;
                let h = if effect.around_card() { f32::from(bounds.size.height) - rise - side } else { SEARCH_ROW };
                let disc = |x: f32, y: f32, radius: f32| {
                    let at = gpui::point(bounds.origin.x + px(side + x - radius), bounds.origin.y + px(rise + y - radius));
                    gpui::Bounds::new(at, gpui::size(px(radius * 2.), px(radius * 2.)))
                };
                let shaded: Vec<_> = effects::frame(&style, w, h, Theme::radius_card(), t)
                    .into_iter()
                    .enumerate()
                    .filter(|(_, p)| p.alpha > 0.01)
                    .map(|(i, p)| {
                        let c = style.color(i).map_or(color, gpui::rgba);
                        (p, effects::shade(&p, (c.r, c.g, c.b)))
                    })
                    .collect();
                for (p, (((r, g, b), a), _)) in &shaded {
                    let (core, blur) = (p.radius * effects::GLOW_CORE, p.radius * effects::GLOW_SIGMA);
                    let glow = gpui::BoxShadow {
                        color: Rgba { r: *r, g: *g, b: *b, a: *a }.into(),
                        offset: gpui::point(px(0.), px(0.)),
                        blur_radius: px(blur),
                        spread_radius: px(0.),
                    };
                    window.paint_shadows(disc(p.x, p.y, core), gpui::Corners::all(px(core)), &[glow]);
                }
                for (p, (_, glint)) in &shaded {
                    if let Some(((r, g, b), a)) = glint {
                        let radius = p.radius * effects::GLINT;
                        window.paint_quad(gpui::fill(disc(p.x, p.y, radius), Rgba { r: *r, g: *g, b: *b, a: *a }).corner_radii(px(radius)));
                    }
                }
            },
        )
        .size_full();
        layer
            .when(effect == Effect::Glow, |l| {
                l.child(card().shadow(vec![gpui::BoxShadow {
                    color: Rgba { a: 0.55 * style.pulse(t), ..color }.into(),
                    offset: gpui::point(px(0.), px(0.)),
                    blur_radius: px(effects::GLOW_BLUR),
                    spread_radius: px(effects::GLOW_SPREAD),
                }]))
            })
            .child(dots)
            .child(underlay)
    }
}

#[test]
fn the_start_page_mark_is_drawn_ready() {
    for mark in &MARK_IMAGES {
        let mark = mark.as_ref().expect("the bundled mark rasterizes");
        assert_eq!(mark.size(0), gpui::size(gpui::DevicePixels(192), gpui::DevicePixels(192)));
    }
}

#[test]
fn the_glass_mark_is_drawn_from_the_brand_mark() {
    assert!(glass_mark(255.).is_some() && glass_mark(40.).is_some(), "the mark's tile is found and left out");
}

#[test]
fn either_logo_is_drawn_as_chosen() {
    assert!(MARK_IMAGES.iter().all(|image| image.is_some()), "both marks rasterize");
    set_original_logo(true);
    assert!(original_logo());
    set_original_logo(false);
    assert!(!original_logo());
}
