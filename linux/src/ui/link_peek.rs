// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::assistant::commands::SUMMARIZE;
use nsh_core::desktop::WindowPosition;
use nsh_core::element::desktop::window;
use nsh_core::prelude::*;
use nsh_core::{JsonValue, Points, Size};
use serde_json::json;
use tarn_nsh_shared::question::{self, Reply};

use super::{BROWSERS, PALETTE_DIM, Ui, WINDOW_REFS, act, act_quietly};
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
const MINI: (f32, f32) = (880., 640.);

thread_local! {
    /// The page view of each window's peek or mini window, which its commands go to, with the
    /// number of the view that set it.
    static PEEK_VIEWS: Views<ElementRef> = Views::default();
    static NEXT_VIEW: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

type Views<T> = std::cell::RefCell<std::collections::HashMap<u64, (u64, T)>>;

/// Keeps `web` as the window's peek view until the owner it was shown under goes.
fn keep_view<T: 'static>(views: &'static std::thread::LocalKey<Views<T>>, window: u64, web: T) {
    let id = NEXT_VIEW.replace(NEXT_VIEW.get() + 1);
    views.with_borrow_mut(|v| v.insert(window, (id, web)));
    cleanup(move || {
        views.with_borrow_mut(|v| {
            if v.get(&window).is_some_and(|(set, _)| *set == id) {
                v.remove(&window);
            }
        })
    });
}

fn send_commands(ui: Ui) {
    let commands = BROWSERS.with_borrow_mut(|w| w.get_mut(&ui.window).map(|b| std::mem::take(&mut b.peek_outbox))).unwrap_or_default();
    let Some((_, web)) = PEEK_VIEWS.with_borrow(|v| v.get(&ui.window).copied()) else { return };
    for (name, args) in commands {
        web.command(name, args);
    }
}

fn answer(ui: Ui, reply: Reply, silence: bool) {
    act(ui, |b| b.answer_peek_prompt(reply.accept, &reply.text, silence));
    send_commands(ui);
}

/// The page's dialog, asked above the page in the peek.
fn dialog(ui: Ui, peek: ReadSignal<PeekItem>) -> AnyElement {
    let shown = computed(move || peek.with(|p| p.prompt.clone()));
    effect(move || shown.with(|prompt| ui.peek_answers.start(prompt.as_ref())));
    dynamic(move || {
        let prompt = shown.get()?;
        let silence = Some(move || answer(ui, ui.peek_answers.take(false), true));
        let card = question::card(question::prompt(&prompt, ui.peek_answers, false, move |reply| answer(ui, reply, false), silence));
        Some(view().mx(px(PAD)).mb(px(PAD)).child(tarn_nsh_shared::motion::popping_up(card)))
    })
    .into_element()
}

fn summarise(ui: Ui) {
    act(ui, |b| b.summarise_peek());
    send_commands(ui);
}

pub(super) fn close(ui: Ui) {
    act(ui, |b| b.close_link_peek());
}

pub(super) fn to_tab(ui: Ui) {
    let mini = super::read(ui, |b| b.mini_window()) == Some(true);
    act(ui, |b| {
        let from = crate::snapshot::peek_tab(b);
        if let Some((from, key)) = from.zip(b.link_peek_to_tab()) {
            crate::webview::hand_off(&from, &crate::snapshot::view_tab(key));
        }
    });
    if let Some(here) = WINDOW_REFS.with_borrow(|refs| refs.get(&ui.window).cloned()).filter(|_| mini) {
        here.show();
        here.focus();
    }
}

pub(super) fn mini_window(ui: Ui) -> impl IntoElement {
    let shown = computed(move || ui.snap.with(|s| s.mini_window.clone()));
    window()
        .id(format!("mini-window-{}", ui.window))
        .title(move || shown.with(|p| p.as_ref().map(|p| p.title.clone()).filter(|t| !t.is_empty()).unwrap_or_else(|| "Tarn".to_owned())))
        .default_size(Size { width: Points(MINI.0), height: Points(MINI.1) })
        .default_position(WindowPosition::Center)
        .open(move || shown.with(Option::is_some))
        .on_open_change(move |_| close(ui))
        .content(move || {
            let Some(first) = shown.get_untracked() else { return view() };
            let peek = signal(first);
            effect(move || {
                if let Some(p) = shown.get() {
                    peek.set(p);
                }
            });
            on_key_with("escape", KeyOptions { when: nsh_core::keymap::When::Always, ..KeyOptions::default() }, move |_| close(ui));
            on_key("mod+w", move |_| close(ui));
            on_key("mod+o", move |_| to_tab(ui));
            let peek = peek.read_only();
            let auth = peek.with_untracked(|p| !p.auth_redirect.is_null());
            let header = if auth { header(ui, peek, "Cancel", close) } else { header(ui, peek, "Open in Tarn", to_tab) };
            view().size_full().flex_col().bg(Theme::panel).child(header).child(page(ui, peek))
        })
}

/// The peeked link over the page: it fades in, and fades out when dismissed, except for a link
/// opened from a private tab, which goes at once.
pub(super) fn layer(ui: Ui) -> AnyElement {
    tarn_nsh_shared::motion::presence_sprung(move || ui.snap.with(|s| s.link_peek.clone()), |p| p.view.key.private, move |peek| card(ui, peek))
}

fn header(ui: Ui, peek: ReadSignal<PeekItem>, open: &'static str, press: fn(Ui)) -> View {
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .h(px(HEADER))
        .flex_none()
        .pl_3()
        .pr_2()
        .child(dynamic(move || peek.with(origin)))
        .child(small(move || peek.with(|p| p.title.clone())).text_color(Theme::muted()).flex_1().truncate())
        .child(dynamic(move || peek.with(|p| p.summary).then(|| tarn_nsh_shared::controls::pill(SUMMARIZE, move || summarise(ui)))))
        .child(tarn_nsh_shared::controls::pill(open, move || press(ui)))
        .child(icon_button(icons::CLOSE, "Close (Esc)", move || close(ui)))
}

fn page(ui: Ui, peek: ReadSignal<PeekItem>) -> View {
    view().flex_1().mx(px(PAD)).mb(px(PAD)).rounded(px(Theme::radius_page())).overflow_hidden().bg(Theme::page).child(fresh_view(ui, peek))
}

fn card(ui: Ui, peek: ReadSignal<PeekItem>) -> View {
    let width = move || ui.area.with(|(w, _)| (w - 2. * MARGIN).clamp(MIN_WIDTH, MAX_WIDTH));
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
        .child(header(ui, peek, "Open in Tab", to_tab))
        .child(dialog(ui, peek))
        .child(page(ui, peek));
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
    keep_view(&PEEK_VIEWS, ui.window, web);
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
        .prop("siteScripts", prop(|v| v.site_scripts.clone()))
        .prop("zaps", prop(|v| v.zaps.clone()))
        .prop("burstsOf", prop(|v| JsonValue::from(v.opener.clone())))
        .prop("sortDownloads", prop(|v| JsonValue::from(v.sort_downloads)))
        .prop("muted", prop(|v| JsonValue::from(v.muted)))
        .prop("gestures", prop(|v| JsonValue::from(v.gestures)))
        .prop("inspectable", prop(|v| JsonValue::from(v.inspectable)))
        .prop("load", prop(|v| v.load.as_ref().map_or(JsonValue::Null, |(u, s)| json!({ "url": u, "seq": s, "link": v.link }))))
        .prop("authRedirect", move || peek.with(|p| p.auth_redirect.clone()))
        .prop("active", JsonValue::from(true))
        .on_native_event(move |event: &NativeEvent| {
            if matches!(&*event.name, "snapshot" | "iconData") {
                return;
            }
            act_quietly(ui, |b| b.on_peek_event(&event.name, &event.data));
            send_commands(ui);
        })
        .element_ref(&web)
        .size_full()
}

#[cfg(test)]
mod tests {
    use nsh_core::element::create_root;

    thread_local! {
        static VIEWS: super::Views<()> = super::Views::default();
    }

    #[test]
    fn the_peeks_view_is_forgotten_once_its_peek_goes() {
        let runtime = nsh_core::element::Runtime::default();
        let _entered = runtime.enter();
        let (owner, ()) = create_root(|| super::keep_view(&VIEWS, 7, ()));
        assert!(VIEWS.with_borrow(|v| v.contains_key(&7)));
        let (newer, ()) = create_root(|| super::keep_view(&VIEWS, 7, ()));
        owner.dispose();
        assert!(VIEWS.with_borrow(|v| v.contains_key(&7)), "a closing peek leaves the newer one's view");
        newer.dispose();
        assert!(VIEWS.with_borrow(|v| v.is_empty()), "closing the peek or its window forgets its view");
    }
}
