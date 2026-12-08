// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use browser_core::WebsiteData;
use browser_core::browse::{self, Browse};
use nsh_core::prelude::*;
use serde_json::{Value, json};
use shield::ShieldLevel;
use tarn_nsh_shared::assistant::{self as chat, BrowseStep};
use tarn_nsh_shared::easels::RefreshStep;
use url::Url;

use super::assistant::Host;
use super::panels::Notes;
use super::{Screen, Ui};
use crate::data::Data;
use crate::shell::BURNER_PREFIX;
use crate::theme::Theme;

const OFF_SCREEN: f32 = -20_000.;

/// The views pages load in out of sight: Browse for Me's (S40), in a temporary store of its own and
/// judged as pop-ups of the search page, and the live clips' (S35), in the profile's own store and
/// judged as pop-ups of the clip's page. Neither downloads, nor loads what `Browse::may_load`
/// refuses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Browse,
    Live,
}

/// A hidden view's run: the profile whose levels it takes, its store, the page it reads (which its
/// timeout belongs to) and the load it shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    run: u64,
    profile: store::Id,
    store: String,
    opener: String,
    page: u64,
    url: String,
    seq: u64,
    asked: Option<u64>,
    shown: String,
    title: String,
}

thread_local! {
    static STORE: RefCell<Option<Data>> = const { RefCell::new(None) };
    static SEQ: Cell<u64> = const { Cell::new(0) };
}

fn next_seq() -> u64 {
    SEQ.with(|s| {
        s.set(s.get() + 1);
        s.get()
    })
}

impl Kind {
    fn runs(self, ui: Ui) -> Signal<Option<Run>> {
        match self {
            Kind::Browse => ui.browse,
            Kind::Live => ui.live_view,
        }
    }

    fn skip(self, ui: Ui, run: u64) {
        match self {
            Kind::Browse => ui.chat.browse_skipped(Host(ui), run),
            Kind::Live => ui.live.skipped(Notes(ui), run),
        }
    }

    fn start(self, ui: Ui, run: u64, url: &Url) -> Option<Run> {
        let (profile, store, opener) = match self {
            Kind::Browse => {
                let profile = chat::Host::origin(Host(ui))?.profile;
                let data = Data::ephemeral(Rc::new(|_| {}))?;
                let store = format!("{BURNER_PREFIX}{}", crate::data::Platform::store_id(&data).strip_prefix("private:")?);
                STORE.with_borrow_mut(|s| *s = Some(data));
                (profile, store, url.to_string())
            }
            Kind::Live => {
                let profile = untracked(|| ui.read(|s| s.model.profile().filter(|(private, _)| !private)))?.1;
                let store = untracked(|| ui.read_data(|s| s.profile_props_of(false, profile)))?.profile;
                (profile, store, String::new())
            }
        };
        Some(Run { run, profile, store, opener, page: 0, url: String::new(), seq: 0, asked: None, shown: String::new(), title: String::new() })
    }
}

pub(super) fn browse(ui: Ui, step: BrowseStep) {
    match step {
        BrowseStep::Load { run, url } => load_page(ui, Kind::Browse, run, &url),
        BrowseStep::Close { run } => close(ui, Kind::Browse, run),
    }
}

pub(super) fn refresh(ui: Ui, step: RefreshStep) {
    match step {
        RefreshStep::Load { run, url } => load_page(ui, Kind::Live, run, &url),
        RefreshStep::Close { run } => close(ui, Kind::Live, run),
    }
}

fn load_page(ui: Ui, kind: Kind, run: u64, url: &Url) {
    let runs = kind.runs(ui);
    if runs.with_untracked(|b| b.as_ref().is_none_or(|b| b.run != run)) {
        let Some(started) = kind.start(ui, run, url) else { return kind.skip(ui, run) };
        runs.set(Some(started));
    }
    let page = next_seq();
    runs.update(|b| {
        if let Some(b) = b.as_mut().filter(|b| b.run == run) {
            b.page = page;
            if kind == Kind::Live {
                b.opener = url.to_string();
            }
        }
    });
    drop(set_timeout(Duration::from_millis(browse::PAGE_TIMEOUT_MS), move || {
        if runs.with_untracked(|b| b.as_ref().is_some_and(|b| b.run == run && b.page == page)) {
            kind.skip(ui, run);
        }
    }));
    load(ui, kind, run, url);
}

fn close(ui: Ui, kind: Kind, run: u64) {
    let runs = kind.runs(ui);
    if runs.with_untracked(|b| b.as_ref().is_some_and(|b| b.run == run)) {
        runs.set(None);
        if kind == Kind::Browse {
            STORE.with_borrow_mut(Option::take);
        }
    }
}

/// Loads `url` in the run's view, or skips the page when the view may not load it.
fn load(ui: Ui, kind: Kind, run: u64, url: &Url) {
    let runs = kind.runs(ui);
    let Some(profile) = runs.with_untracked(|b| b.as_ref().filter(|b| b.run == run).map(|b| b.profile)) else { return };
    if !Browse::may_load(url, |u| chat::Host::level_in(Host(ui), profile, u)) {
        return kind.skip(ui, run);
    }
    let seq = next_seq();
    runs.update(|b| {
        if let Some(b) = b.as_mut().filter(|b| b.run == run) {
            (b.url, b.seq, b.asked) = (url.to_string(), seq, None);
            b.title.clear();
        }
    });
}

fn event(ui: Ui, kind: Kind, handle: ElementRef, run: u64, e: &NativeEvent) {
    let runs = kind.runs(ui);
    let Some(current) = runs.get_untracked().filter(|b| b.run == run) else { return };
    let text = |k: &str| e.data.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
    let waiting = current.asked.is_none();
    let asked = current.asked.is_some() && e.data.get("seq").and_then(Value::as_u64) == current.asked;
    match &*e.name {
        "finished" if waiting => {
            let Ok(shown) = Url::parse(&text("url")) else { return };
            let command = match kind {
                Kind::Browse => {
                    let Some(script) = ui.chat.browse_script(Host(ui), run, &shown) else { return };
                    let links = engine::page_scripts::result_links_script(&shown).is_some_and(|links| links == script);
                    if links { "readResultLinks" } else { "readText" }
                }
                Kind::Live => "snapshotRect",
            };
            let seq = next_seq();
            runs.update(|b| {
                if let Some(b) = b.as_mut().filter(|b| b.run == run) {
                    (b.asked, b.shown, b.title) = (Some(seq), shown.to_string(), text("title"));
                }
            });
            let args = match command {
                "readText" => json!({ "seq": seq, "maxChars": browse::MAX_PAGE_CHARS }),
                "snapshotRect" => json!({ "seq": seq, "fullPage": true }),
                _ => json!({ "seq": seq }),
            };
            handle.command(command, args);
        }
        "title" => runs.update(|b| {
            if let Some(b) = b.as_mut().filter(|b| b.run == run) {
                b.title = text("title");
            }
        }),
        "resultLinks" | "pageText" if kind == Kind::Browse && asked => match Url::parse(&text("url")) {
            Ok(shown) => ui.chat.browse_answered(Host(ui), run, &shown, &current.title, &text("text")),
            Err(_) => kind.skip(ui, run),
        },
        "snapshotRect" if kind == Kind::Live && asked => match Url::parse(&current.shown) {
            Ok(shown) => ui.live.taken(Notes(ui), run, &shown, e.data.get("png").and_then(Value::as_str)),
            Err(_) => kind.skip(ui, run),
        },
        "blocked" if waiting && text("reason") == "rebuild" => match Url::parse(&text("url")).or_else(|_| Url::parse(&current.url)) {
            Ok(url) => load(ui, kind, run, &url),
            Err(_) => kind.skip(ui, run),
        },
        "failed" | "crashed" if waiting => kind.skip(ui, run),
        "blocked" if waiting && e.data.get("popup") != Some(&Value::Bool(true)) => kind.skip(ui, run),
        "prompt" => {
            if let Some(id) = e.data.get("id").and_then(Value::as_u64) {
                handle.command("answer", json!({ "id": id, "accept": false }));
            }
        }
        _ => {}
    }
}

/// The hidden views of the runs going on, laid out at the page area's size off the screen so a
/// live clip's still shows what a tab would. Leaving the easels ends their refresh.
pub(super) fn views(ui: Ui) -> impl IntoElement {
    effect(move || {
        if ui.screen.get() != Screen::Easels {
            untracked(|| ui.live.stop(Notes(ui)));
        }
    });
    let size = move || ui.area.get().size;
    view()
        .absolute()
        .top(px(0.))
        .left(px(OFF_SCREEN))
        .w(move || px(size().width.0.max(1.)))
        .h(move || px(size().height.0.max(1.)))
        .child(slot(ui, Kind::Browse))
        .child(slot(ui, Kind::Live))
}

fn slot(ui: Ui, kind: Kind) -> AnyElement {
    let run = computed(move || kind.runs(ui).with(|b| b.as_ref().map(|b| b.run)));
    dynamic(move || run.get().map(|run| untracked(|| page(ui, kind, run))))
}

fn page(ui: Ui, kind: Kind, run: u64) -> View {
    let runs = kind.runs(ui);
    let (profile, store) = runs.with_untracked(|b| b.as_ref().map(|b| (b.profile, b.store.clone()))).unwrap_or_default();
    let props = computed(move || ui.read_data(|s| s.profile_props_of(false, profile)));
    let load = computed(move || runs.with(|b| b.as_ref().filter(|b| b.run == run).map(|b| (b.url.clone(), b.seq, b.opener.clone()))));
    let handle = element_ref();
    view().absolute().inset_0().child(
        native("tarn.webview")
            .element_ref(&handle)
            .prop("tab", json!(format!("{kind:?}{run}").to_ascii_lowercase()))
            .prop("browse", json!(true))
            .prop("profile", json!(store))
            .prop("level", move || json!(props.get().map_or(ShieldLevel::Lockdown, |p| p.level).as_str()))
            .prop("levels", move || json!(props.get().map(|p| p.levels)))
            .prop("lists", move || json!(props.get().map(|p| p.lists).unwrap_or_default()))
            .prop("safeBrowsing", move || json!(props.get().is_none_or(|p| p.safe_browsing)))
            .prop("dark", move || json!(!Theme::is_light()))
            .prop("load", move || load.get().map_or(Value::Null, |(url, seq, opener)| json!({ "url": url, "seq": seq, "opener": opener })))
            .prop("active", json!(true))
            .on_native_event(move |e: &NativeEvent| event(ui, kind, handle, run, e))
            .flex_1(),
    )
}
