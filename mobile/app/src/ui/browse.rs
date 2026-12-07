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
use url::Url;

use super::Ui;
use super::assistant::Host;
use crate::data::Data;
use crate::shell::BURNER_PREFIX;

/// Browse for Me's hidden view (S40): the run it serves, the profile whose levels it takes, its
/// temporary store, the page it reads (which its timeout belongs to) and the load it shows, judged
/// as a pop-up of the search page.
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

pub(super) fn step(ui: Ui, step: BrowseStep) {
    match step {
        BrowseStep::Load { run, url } => {
            if ui.browse.with_untracked(|b| b.as_ref().is_none_or(|b| b.run != run)) {
                let Some(started) = start(ui, run, &url) else { return ui.chat.browse_skipped(Host(ui), run) };
                ui.browse.set(Some(started));
            }
            let page = next_seq();
            ui.browse.update(|b| {
                if let Some(b) = b.as_mut().filter(|b| b.run == run) {
                    b.page = page;
                }
            });
            drop(set_timeout(Duration::from_millis(browse::PAGE_TIMEOUT_MS), move || {
                if ui.browse.with_untracked(|b| b.as_ref().is_some_and(|b| b.run == run && b.page == page)) {
                    ui.chat.browse_skipped(Host(ui), run);
                }
            }));
            load(ui, run, &url);
        }
        BrowseStep::Close { run } => {
            if ui.browse.with_untracked(|b| b.as_ref().is_some_and(|b| b.run == run)) {
                ui.browse.set(None);
                STORE.with_borrow_mut(Option::take);
            }
        }
    }
}

fn start(ui: Ui, run: u64, search: &Url) -> Option<Run> {
    let profile = chat::Host::origin(Host(ui))?.profile;
    let data = Data::ephemeral(Rc::new(|_| {}))?;
    let store = format!("{BURNER_PREFIX}{}", crate::data::Platform::store_id(&data).strip_prefix("private:")?);
    STORE.with_borrow_mut(|s| *s = Some(data));
    Some(Run { run, profile, store, opener: search.to_string(), page: 0, url: String::new(), seq: 0, asked: None, title: String::new() })
}

/// Loads `url` in the run's view, or skips the page when the view may not load it.
fn load(ui: Ui, run: u64, url: &Url) {
    let Some(profile) = ui.browse.with_untracked(|b| b.as_ref().filter(|b| b.run == run).map(|b| b.profile)) else { return };
    if !Browse::may_load(url, |u| chat::Host::level_in(Host(ui), profile, u)) {
        return ui.chat.browse_skipped(Host(ui), run);
    }
    let seq = next_seq();
    ui.browse.update(|b| {
        if let Some(b) = b.as_mut().filter(|b| b.run == run) {
            (b.url, b.seq, b.asked) = (url.to_string(), seq, None);
            b.title.clear();
        }
    });
}

fn event(ui: Ui, handle: ElementRef, run: u64, e: &NativeEvent) {
    let Some(current) = ui.browse.get_untracked().filter(|b| b.run == run) else { return };
    let host = Host(ui);
    let text = |k: &str| e.data.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
    let waiting = current.asked.is_none();
    match &*e.name {
        "finished" if waiting => {
            let Ok(shown) = Url::parse(&text("url")) else { return };
            let Some(script) = ui.chat.browse_script(host, run, &shown) else { return };
            let seq = next_seq();
            ui.browse.update(|b| {
                if let Some(b) = b.as_mut().filter(|b| b.run == run) {
                    (b.asked, b.title) = (Some(seq), text("title"));
                }
            });
            if engine::page_scripts::result_links_script(&shown).is_some_and(|links| links == script) {
                handle.command("readResultLinks", json!({ "seq": seq }));
            } else {
                handle.command("readText", json!({ "seq": seq, "maxChars": browse::MAX_PAGE_CHARS }));
            }
        }
        "title" => ui.browse.update(|b| {
            if let Some(b) = b.as_mut().filter(|b| b.run == run) {
                b.title = text("title");
            }
        }),
        "resultLinks" | "pageText" if current.asked.is_some() && e.data.get("seq").and_then(Value::as_u64) == current.asked => match Url::parse(&text("url")) {
            Ok(shown) => ui.chat.browse_answered(host, run, &shown, &current.title, &text("text")),
            Err(_) => ui.chat.browse_skipped(host, run),
        },
        "blocked" if waiting && text("reason") == "rebuild" => match Url::parse(&text("url")).or_else(|_| Url::parse(&current.url)) {
            Ok(url) => load(ui, run, &url),
            Err(_) => ui.chat.browse_skipped(host, run),
        },
        "failed" | "crashed" if waiting => ui.chat.browse_skipped(host, run),
        "blocked" if waiting && e.data.get("popup") != Some(&Value::Bool(true)) => ui.chat.browse_skipped(host, run),
        "prompt" => {
            if let Some(id) = e.data.get("id").and_then(Value::as_u64) {
                handle.command("answer", json!({ "id": id, "accept": false }));
            }
        }
        _ => {}
    }
}

/// The hidden view of the run going on, if any.
pub(super) fn hidden(ui: Ui) -> impl IntoElement {
    let run = computed(move || ui.browse.with(|b| b.as_ref().map(|b| b.run)));
    view().hidden().child(dynamic(move || run.get().map(|run| untracked(|| page(ui, run)))))
}

fn page(ui: Ui, run: u64) -> View {
    let (profile, store) = ui.browse.with_untracked(|b| b.as_ref().map(|b| (b.profile, b.store.clone()))).unwrap_or_default();
    let props = computed(move || ui.read_data(|s| s.profile_props_of(false, profile)));
    let load = computed(move || ui.browse.with(|b| b.as_ref().filter(|b| b.run == run).map(|b| (b.url.clone(), b.seq, b.opener.clone()))));
    let handle = element_ref();
    view().child(
        native("tarn.webview")
            .element_ref(&handle)
            .prop("tab", json!(format!("browse{run}")))
            .prop("browse", json!(true))
            .prop("profile", json!(store))
            .prop("level", move || json!(props.get().map_or(ShieldLevel::Lockdown, |p| p.level).as_str()))
            .prop("levels", move || json!(props.get().map(|p| p.levels)))
            .prop("lists", move || json!(props.get().map(|p| p.lists).unwrap_or_default()))
            .prop("safeBrowsing", move || json!(props.get().is_none_or(|p| p.safe_browsing)))
            .prop("load", move || load.get().map_or(Value::Null, |(url, seq, opener)| json!({ "url": url, "seq": seq, "opener": opener })))
            .prop("active", json!(true))
            .on_native_event(move |e: &NativeEvent| event(ui, handle, run, e)),
    )
}
