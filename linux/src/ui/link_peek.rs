// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use nsh_core::JsonValue;
use nsh_core::prelude::*;
use serde_json::json;

use super::{BROWSERS, PALETTE_DIM, Ui, act, act_quietly};
use crate::controls::{icon_button, small};
use crate::icons;
use crate::snapshot::{PeekItem, ViewItem};
use crate::theme::{SYSTEM_FONT, Secure, Theme};
use crate::webview;

const MAX_WIDTH: f32 = 1100.;
const MIN_WIDTH: f32 = 320.;
const MARGIN: f32 = 80.;
const HEADER: f32 = 44.;
const PAD: f32 = 8.;

pub(super) fn close(ui: Ui) {
    act(ui, |b| b.close_link_peek());
}

/// The peeked link over the page: it fades in, and fades out when dismissed, except for a link
/// opened from a private tab, which goes at once.
pub(super) fn layer(ui: Ui) -> AnyElement {
    tarn_nsh_shared::motion::presence(move || ui.snap.with(|s| s.link_peek.clone()), |p| p.view.key.private, move |peek| card(ui, peek))
}

fn card(ui: Ui, peek: ReadSignal<PeekItem>) -> View {
    let width = move || ui.area.with(|(w, _)| (w - 2. * MARGIN).clamp(MIN_WIDTH, MAX_WIDTH));
    let header = view()
        .flex_row()
        .items_center()
        .gap_2()
        .h(px(HEADER))
        .flex_none()
        .pl_3()
        .pr_2()
        .child(dynamic(move || peek.with(origin)))
        .child(small(move || peek.with(|p| p.title.clone())).text_color(Theme::muted()).flex_1().truncate())
        .child(tarn_nsh_shared::controls::pill("Open in Tab", move || act(ui, |b| b.link_peek_to_tab())))
        .child(icon_button(icons::CLOSE, "Close (Esc)", move || close(ui)));
    let dim = nsh_base::button().accessibility_label("Close").on_press(move || close(ui)).absolute().inset_0().bg(rgba(PALETTE_DIM));
    let card = view()
        .absolute()
        .top(px(PAD))
        .bottom(px(MARGIN / 2.))
        .left(move || px(ui.area.with(|(w, _)| (w - width()) / 2.)))
        .w(move || px(width()))
        .flex_col()
        .rounded(px(Theme::radius_panel()))
        .bg(Theme::panel)
        .border_1()
        .border_color(Theme::surface_edge)
        .shadow(Theme::elevation(18., 48.))
        .child(header)
        .child(view().flex_1().mx(px(PAD)).mb(px(PAD)).rounded(px(Theme::radius_page())).overflow_hidden().bg(Theme::page).child(fresh_view(ui, peek)));
    // While it fades out after closing it takes no input, so a click reaches the page below.
    let live = move || if ui.snap.with(|s| s.link_peek.is_some()) { PointerEvents::Auto } else { PointerEvents::None };
    view().absolute().inset_0().pointer_events(live).child(dim).child(card)
}

fn origin(peek: &PeekItem) -> View {
    let text = if peek.insecure { format!("Not Secure — {}", peek.host) } else { peek.host.clone() };
    view()
        .flex_none()
        .px_2()
        .py(px(2.))
        .rounded(px(Theme::radius_small()))
        .bg(Secure::chip())
        .child(small(text).font_family(SYSTEM_FONT).font_weight(FontWeight::MEDIUM).text_color(if peek.insecure { Secure::warning() } else { Secure::text() }))
}

/// The peek's page in a view of its own for each link peeked: the open peek's page would judge a
/// new link's redirects (S10), so a reopened or replaced peek never reuses it.
fn fresh_view(ui: Ui, peek: ReadSignal<PeekItem>) -> AnyElement {
    let seq = computed(move || peek.with(|p| p.view.load.as_ref().map(|(_, seq)| *seq)));
    dynamic(move || {
        seq.with(|_| ());
        untracked(|| web_view(ui, peek))
    })
}

fn web_view(ui: Ui, peek: ReadSignal<PeekItem>) -> impl IntoElement {
    let web = element_ref();
    let prop = move |f: fn(&ViewItem) -> JsonValue| move || peek.with(|p| f(&p.view));
    native(webview::NAME)
        .prop("tab", move || peek.with(|p| JsonValue::from(p.tab.clone())))
        .prop("profile", prop(|v| JsonValue::from(v.profile.clone())))
        .prop("level", prop(|v| JsonValue::from(v.level.clone())))
        .prop("levels", prop(|v| v.levels.clone()))
        .prop("lists", prop(|v| JsonValue::from(v.lists.clone())))
        .prop("youtube", prop(|v| JsonValue::from(v.youtube)))
        .prop("filtered", prop(|v| JsonValue::from(v.filtered)))
        .prop("blocking", prop(|v| v.blocking.clone()))
        .prop("styles", prop(|v| v.styles.clone()))
        .prop("themeStyles", prop(|v| v.theme_styles.clone()))
        .prop("zaps", prop(|v| v.zaps.clone()))
        .prop("burstsOf", prop(|v| JsonValue::from(v.opener.clone())))
        .prop("sortDownloads", prop(|v| JsonValue::from(v.sort_downloads)))
        .prop("muted", prop(|v| JsonValue::from(v.muted)))
        .prop("inspectable", prop(|v| JsonValue::from(v.inspectable)))
        .prop("load", prop(|v| v.load.as_ref().map_or(JsonValue::Null, |(u, s)| json!({ "url": u, "seq": s, "link": v.link }))))
        .prop("active", JsonValue::from(true))
        .on_native_event(move |event: &NativeEvent| {
            if matches!(&*event.name, "snapshot" | "iconData") {
                return;
            }
            act_quietly(ui, |b| b.on_peek_event(&event.name, &event.data));
            let commands = BROWSERS.with_borrow_mut(|w| w.get_mut(&ui.window).map(|b| std::mem::take(&mut b.peek_outbox))).unwrap_or_default();
            for (name, args) in commands {
                web.command(name, args);
            }
        })
        .element_ref(&web)
        .size_full()
}
