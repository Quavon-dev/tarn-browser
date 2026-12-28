// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The screens over the page as rows ready to draw, each with the call it makes: the tab overview,
//! the page menu, find, the reader, downloads, history and bookmarks.

use std::time::Instant;

use browser_core::command::{bounded_host, display_title, host_of};
use browser_core::haptics::Event as Haptic;
use browser_core::library::{self, Counts, HistoryRange, Shelf};
use browser_core::tabs::TabKey;
use browser_core::text::{bounded_title, bounded_url};
use browser_core::toast::Tone;
use browser_core::{bookmarks, find, snippets, suggest};
use engine::reader::Block;
use serde_json::{Value, json};
use store::{Bookmark, Id, TabKind};

use crate::data::Platform;
use crate::easels;
use crate::page_tools::{self, Tool};
use crate::scripts::{Transfer, TransferState};
use crate::session::{Out, Session, haptic, say, show, tab_name};
use crate::shell::{Effect, Shell};
use crate::state::{color, icon, mode, tab_row, with};

const MAX_FOUND: usize = 50;
const TEXT_SIZES: std::ops::RangeInclusive<i64> = -2..=5;
const DOWNLOADS_SAVED: &str = if cfg!(target_os = "ios") {
    "Downloads are kept in Files \u{203A} Tarn \u{203A} Downloads and are never opened automatically."
} else {
    "Downloads are kept in Tarn's own storage on this device and are never opened automatically."
};

#[derive(Clone, Copy, PartialEq)]
enum Speech {
    Speaking,
    Paused,
}

/// The screen that is open, with what was typed in its search field.
#[derive(Default)]
pub(crate) struct Open {
    pub id: String,
    text: String,
    folder: Option<Id>,
    /// The text of pages is searched too, once typing paused.
    deep: bool,
    /// The bookmark whose name is being typed.
    rename: Option<Id>,
    /// The tab find searched, and whether it was loading.
    searched: Option<(TabKey, bool)>,
    /// Steps from the reader's usual text size.
    size: i64,
    speech: Option<Speech>,
    pub tool: Tool,
    /// The easel chosen.
    pub easel: Option<Id>,
}

fn text<'a>(call: &'a Value, name: &str) -> &'a str {
    call[name].as_str().unwrap_or_default()
}

pub(crate) fn does(act: &str, mut fields: Value) -> Value {
    (fields["do"], fields["act"]) = (json!("panelAct"), json!(act));
    fields
}

pub(crate) fn act(label: &str, glyph: &str, call: Value) -> Value {
    json!({ "label": label, "glyph": glyph, "call": call })
}

fn opens(label: &str, glyph: &str, id: &str) -> Value {
    json!({ "label": label, "glyph": glyph, "opens": id })
}

/// An act a shell gives a place of its own, by what it does rather than by its words.
fn named(id: &str, mut act: Value) -> Value {
    act["id"] = json!(id);
    act
}

fn enabled(mut act: Value, on: bool) -> Value {
    act["enabled"] = json!(on);
    act
}

pub(crate) fn danger(mut act: Value) -> Value {
    act["danger"] = json!(true);
    act
}

fn kept<const N: usize>(acts: [Option<Value>; N]) -> Vec<Value> {
    acts.into_iter().flatten().collect()
}

fn row(key: String, icon: Value, glyph: &str, label: String, detail: String, call: Value, acts: Vec<Value>) -> Value {
    json!({ "key": key, "icon": icon, "glyph": glyph, "label": label, "detail": detail, "call": call, "more": format!("More for {label}"), "acts": acts })
}

fn link(url: &str) -> Value {
    json!({ "do": "link", "url": url })
}

fn section(title: &str, rows: Vec<Value>) -> Option<Value> {
    (!rows.is_empty()).then(|| json!({ "title": title, "rows": rows }))
}

/// A list with an optional search field: all its screens are drawn alike.
fn list(open: &Open, title: String, hint: Option<&str>, note: Option<String>, acts: Vec<Value>, sections: Vec<Value>, empty: String) -> Value {
    json!({
        "id": open.id, "title": title, "note": note, "acts": acts, "search": hint.map(|hint| json!({ "hint": hint, "text": open.text })),
        "empty": sections.is_empty().then_some(empty), "sections": sections,
    })
}

fn no_results(query: &str) -> String {
    format!("No results for \u{201C}{}\u{201D}", bounded_title(query))
}

/// How many matches what was typed has, for a screen reader to say once.
pub(crate) fn results<D: Platform>(session: &mut Session<D>) -> Option<Value> {
    let open = session.panel.as_ref().filter(|open| session.reads && !open.text.trim().is_empty());
    let text = open.map(|open| {
        let part = part(session, open);
        if let Some(count) = part["count"].as_str() {
            return if part["none"] == true { "No results".to_owned() } else { count.to_owned() };
        }
        let sections = part["sections"].as_array().into_iter().flatten().filter_map(|section| section["rows"].as_array());
        let found = part["found"].as_array().into_iter().chain(sections).map(Vec::len).sum::<usize>();
        match (found, part["empty"].as_str()) {
            (0, empty) => empty.unwrap_or_default().to_owned(),
            (1, _) => "1 result".to_owned(),
            _ => format!("{found} results"),
        }
    });
    let text = text.filter(|text| !text.is_empty());
    if text == session.results {
        return None;
    }
    session.results = text;
    session.results.as_deref().map(say)
}

pub(crate) fn part<D: Platform>(session: &Session<D>, open: &Open) -> Value {
    let s = &session.shell;
    match open.id.as_str() {
        "tabs" => tabs(s, open),
        "menu" => menu(s, open),
        "find" => find_bar(s, open),
        "findTabs" => find_tabs(s, open),
        "reader" => reader(s, open),
        "downloads" => downloads(s, open),
        "history" => history(s, open),
        "bookmarks" => marks(s, open),
        "readingList" => reading_list(s, open),
        "qr" => qr(s, open),
        "source" => json!({ "id": open.id, "title": "Page Source", "host": s.active_host().map(|h| bounded_host(&h)) }),
        page_tools::MEASURE => json!({ "id": open.id, "title": "Measure", "hint": browser_core::measure::HINT_TOUCH, "leave": "Close" }),
        "insertSnippet" => insert_snippet(s, open),
        easels::ID => easels::part(s, open.easel),
        page_tools::AREA => page_tools::area(),
        page_tools::HISTORY => page_tools::history(s, &open.tool),
        _ => json!({ "id": open.id }),
    }
}

fn tabs<D: Platform>(s: &Shell<D>, open: &Open) -> Value {
    let query = open.text.trim();
    let space = || s.model.current_space().map(|c| bounded_title(&c.space.name)).unwrap_or_default();
    let found = (!query.is_empty()).then(|| {
        let keys = s.model.tabs.iter().map(|t| s.model.key(t));
        keys.filter(|k| find::matches(query, &s.tab_title(*k), &s.tab_url(*k))).filter_map(|k| tab_row(s, k)).collect::<Vec<_>>()
    });
    let closed = s.recently_closed().into_iter().map(|(serial, title, url)| {
        row(
            serial.to_string(),
            icon(s, &url),
            "globe",
            bounded_title(&title),
            host_of(&url).unwrap_or_default(),
            does("reopen", json!({ "serial": serial })),
            Vec::new(),
        )
    });
    let offered = [
        (!s.model.ephemeral_keys().is_empty(), danger(act("Close All", "close", does("closeAll", json!({}))))),
        (!s.duplicate_tabs().is_empty(), act("Close Duplicates", "copy", does("closeDuplicates", json!({})))),
        (s.can_sleep_inactive(), act("Sleep Inactive Tabs", "moon", does("sleepInactive", json!({})))),
        (browser_core::sidebar::cleanable(&s.model), act("Clean Up", "sparkles", does("cleanUp", json!({})))),
    ];
    let [group, tidy] = crate::assistant::tab_acts(s);
    json!({
        "id": open.id,
        "title": mode(s).map_or_else(space, |(name, ..)| name.to_owned()),
        "search": { "hint": "Search tabs", "text": open.text },
        "empty": found.as_ref().is_some_and(Vec::is_empty).then_some("No tabs match"),
        "found": found,
        "acts": offered.into_iter().filter(|(on, _)| *on).map(|(_, act)| act).chain(group).chain(tidy).collect::<Vec<_>>(),
        "closed": closed.collect::<Vec<_>>(),
        "library": library(s),
        "symbols": browser_core::icon::SYMBOLS,
    })
}

/// The shelves that open from the page menu and the tab overview.
fn library<D: Platform>(s: &Shell<D>) -> Vec<Value> {
    let marks = s.bookmarks();
    let counts = Counts::new(&marks, s.listed_transfers().map(|t| t.state.stage()), 0, None);
    let counted = |shelf: Shelf, mut act: Value| {
        act["count"] = json!(counts.label(shelf));
        act
    };
    let own = |act: Value| (!s.model.private()).then_some(act);
    let mut downloads = counted(Shelf::Downloads, opens("Downloads", "circle-arrow-down", "downloads"));
    if let ring @ Value::Object(_) = s.ring() {
        downloads["ring"] = ring;
    }
    kept([
        Some(counted(Shelf::ReadingList, opens("Reading List", "book-open", "readingList"))),
        Some(counted(Shelf::Bookmarks, opens("Bookmarks", "star", "bookmarks"))),
        Some(counted(Shelf::History, opens("History", "history", "history"))),
        Some(downloads),
        own(opens("Notes", "pencil", "settings:notes")),
        own(opens("Snippets", "file-text", "settings:snippets")),
        own(opens("Easels", "layout-grid", easels::ID)),
    ])
}

fn menu<D: Platform>(s: &Shell<D>, open: &Open) -> Value {
    let (url, page, private) = (s.active_url(), s.active_page(), s.model.private());
    let (shareable, tab) = (s.share_url().is_some(), s.model.active.is_some());
    let host = s.active_host().map(|h| bounded_host(&h));
    let title = page.map(|p| p.title.trim()).filter(|t| !t.is_empty()).map(bounded_title);
    let step = |label: &str, glyph: &str, call: &str, on: bool| enabled(act(label, glyph, json!({ "do": call })), on);
    let loading = page.is_some_and(|p| p.loading);
    let steps = page.filter(|p| !p.url.is_empty()).map(|p| {
        let reload = if loading { step("Stop Loading", "close", "stop", true) } else { step("Reload", "reload", "reload", true) };
        let held = |mut step: Value, on: bool| {
            step["held"] = on.then(|| json!({ "opens": page_tools::HISTORY })).into();
            step
        };
        [held(step("Back", "back", "pageBack", p.back), p.back), held(step("Forward", "forward", "forward", p.forward), p.forward), reload]
    });
    let zoom = page.map_or(1., |p| if p.zoom > 0. { p.zoom } else { 1. });
    let zooms = |label: &str, step: f64| json!({ "label": label, "call": { "do": "zoom", "step": step } });
    let when = |on: bool, act: Value| on.then_some(act);
    let muted = s.model.active.filter(|k| s.can_mute(*k)).map(|k| s.tab_muted(k));
    let clip = |label: &str, glyph: &str, name: &str| act(label, glyph, does(name, json!({})));
    let extensions = s.action_items().into_iter().map(|item| {
        let badge = (!item.state.badge_text.is_empty())
            .then(|| json!({ "text": bounded_title(&item.state.badge_text), "color": item.state.badge_color.map(|c| color(u32::from_be_bytes(c))) }));
        json!({ "label": bounded_title(&item.state.title), "glyph": "braces", "badge": badge, "call": does("extension", json!({ "id": item.install_id })) })
    });
    let kind = s.model.active_tab().map(|t| t.kind);
    let keep = |label: &str, glyph: &str, to: TabKind| {
        let (on, next) = (kind == Some(to), if kind == Some(to) { TabKind::Ephemeral } else { to });
        let name = match next {
            TabKind::Tile => "tile",
            TabKind::Pinned => "pinned",
            TabKind::Ephemeral => "tab",
        };
        let call = json!({ "do": "drop", "tab": s.model.active.map(tab_name), "kind": name });
        let mut act = enabled(act(label, glyph, call), s.model.active.is_some_and(|key| browser_core::sidebar::droppable(&s.model, key, next)));
        act["on"] = json!(on);
        act
    };
    let named_as = title.clone().or(host.clone()).unwrap_or_else(|| "New Tab".to_owned());
    json!({
        "id": open.id,
        "pin": keep(if kind == Some(TabKind::Pinned) { "Unpin" } else { "Pin" }, "pin", TabKind::Pinned),
        "favorite": keep("Favorite", if kind == Some(TabKind::Tile) { "star-fill" } else { "star" }, TabKind::Tile),
        "icon": icon(s, &url),
        "edits": format!("Edit the address of {named_as}"),
        "title": named_as,
        "host": host.filter(|h| title.as_ref().is_some_and(|t| t != h)),
        "save": when(shareable, act("Save to Reading List", "bookmark", json!({ "do": "later" }))),
        "steps": steps,
        "tiles": [
            named("share", enabled(act("Share", "share", json!({ "do": "share" })), shareable)),
            named("copyLink", enabled(act("Copy link", "copy", json!({ "do": "copyLink", "clean": true })), shareable)),
            named("reader", enabled(act("Reader", "book-open", json!({ "do": "reader" })), s.offers_reader())),
            named("find", enabled(opens("Find", "search", "find"), tab)),
        ],
        "dark": { "label": "Dark mode", "glyph": "moon", "on": s.site_dark(), "call": { "do": "siteDark", "about": s.site_about(), "on": !s.site_dark() } },
        "zoom": { "label": "Zoom", "value": format!("{}%", (zoom * 100.).round() as i64), "out": zooms("Zoom Out", -0.1), "reset": zooms("Actual Size", 0.), "in": zooms("Zoom In", 0.1) },
        "responsive": page_tools::responsive(s),
        "acts": kept([
            crate::assistant::offered(s),
            when(s.wide && s.shown_split().is_some(), act("Close Split View", "close", json!({ "do": "split", "act": "close" }))),
            when(!s.in_burner() && !D::private_process(), act("New Burner Tab", "flame", json!({ "do": "burner" }))),
            when(!s.model.closed_tabs.is_empty(), act("Reopen Closed Tab", "undo-2", json!({ "do": "reopen" }))),
            muted.map(|m| act(if m { "Unmute Site" } else { "Mute Site" }, if m { "volume-2" } else { "volume-x" }, json!({ "do": "siteMute", "about": s.site_about() }))),
            Some(if private {
                act("Close Private Space", "eye-off", json!({ "do": "private", "on": false }))
            } else {
                act("Private Space", "eye-off", json!({ "do": "private", "on": true }))
            }),
        ]),
        "extensions": extensions.collect::<Vec<_>>(),
        "library": library(s),
        "capture": kept([
            when(s.offers_capture(), clip("Take Screenshot", "camera", "screenshot")),
            when(s.offers_capture(), opens("Capture Area", "camera", page_tools::AREA)),
            when(s.offers_capture(), act("Capture Element", "camera", json!({ "do": "captureElement" }))),
            when(s.offers_capture(), clip("Capture Full Page", "camera", "fullPage")),
            when(s.offers_capture() && crate::device::SAVES_PDF, clip("Save as PDF", "file-text", "pdf")),
            when(s.offers_capture(), act("Insert Snippet\u{2026}", "file-text", json!({ "do": "insertSnippet" }))),
            when(s.offers_capture() && !private, act("Clip to Easel", "layout-grid", json!({ "do": "clipToEasel" }))),
            when(s.offers_capture(), clip("Print", "printer", "print")),
            when(s.zappable(), clip("Zap Element", "zap", "zap")),
            when(s.offers_capture() && s.measures(), opens("Measure", "arrow-left-right", page_tools::MEASURE)),
        ]),
        "more": kept([
            Some(opens("Find in Tabs", "search", "findTabs")),
            when(shareable, act("Copy Full Link", "copy", json!({ "do": "copyLink", "clean": false }))),
            when(shareable, act("Bookmark Tab\u{2026}", "star", json!({ "do": "bookmark" }))),
            when(shareable, opens("Show QR Code", "qr-code", "qr")),
            when(s.offers_capture(), act("View Page Source", "code", json!({ "do": "source" }))),
            Some(with(act("Open File\u{2026}", "folder-open", json!({ "do": "openFile" })), json!({ "pick": { "kind": "file", "types": ["*/*"], "max": Shell::<D>::MAX_FILE } }))),
            Some(opens("Spaces and Profiles", "person", "spaces")),
            when(!private, opens("Extensions", "braces", "settings:extensions")),
            Some(opens("Themes", "palette", "settings:appearance")),
            Some(opens("Settings", "gear", "settings")),
        ]),
    })
}

fn find_bar<D: Platform>(s: &Shell<D>, open: &Open) -> Value {
    let found = s.found.filter(|_| !open.text.is_empty());
    let step = |label: &str, glyph: &str, backwards: bool| act(label, glyph, does("find", json!({ "backwards": backwards })));
    json!({
        "id": open.id, "text": open.text, "hint": "Find in page",
        "count": find::count_label(found.map(|(n, _)| n), found.and_then(|(_, at)| at)),
        "none": found.is_some_and(|(n, _)| n == 0),
        "previous": step("Previous", "chevron-up", true), "next": step("Next", "chevron-down", false),
    })
}

fn find_tabs<D: Platform>(s: &Shell<D>, open: &Open) -> Value {
    let rows = s.find_tabs.rows.iter().filter(|_| s.find_tabs.query == open.text.trim()).enumerate().map(|(ix, r)| {
        let detail = r.snippet.clone().unwrap_or_else(|| "Title or address".into());
        let call = does("findIn", json!({ "tab": tab_name(r.key) }));
        row(format!("{}:{ix}", tab_name(r.key)), icon(s, &s.tab_url(r.key)), "globe", bounded_title(&r.title), detail, call, Vec::new())
    });
    let hint = "Find in this space's tabs";
    let empty = if open.text.trim().is_empty() { String::new() } else { no_results(open.text.trim()) };
    list(open, "Find in Tabs".into(), Some(hint), None, Vec::new(), section("", rows.collect()).into_iter().collect(), empty)
}

fn reader<D: Platform>(s: &Shell<D>, open: &Open) -> Value {
    let Some(reader) = &s.reader else { return json!({ "id": open.id, "article": null }) };
    let size = |label: &str, step: i64| enabled(act(label, "", does("textSize", json!({ "step": step }))), TEXT_SIZES.contains(&(open.size + step)));
    let speech = |label: &str, name: &str| act(label, "", does(name, json!({})));
    let spoken = match open.speech {
        None => vec![speech("Read Aloud", "speak")],
        Some(Speech::Speaking) => vec![speech("Pause", "pauseSpeech"), speech("Stop Reading", "stopSpeech")],
        Some(Speech::Paused) => vec![speech("Resume", "resumeSpeech"), speech("Stop Reading", "stopSpeech")],
    };
    let blocks = reader.article.blocks.iter().map(|b| match b {
        Block::Heading(t) => json!({ "heading": true, "text": t }),
        Block::Paragraph(t) => json!({ "heading": false, "text": t }),
    });
    json!({
        "id": open.id,
        "article": { "title": reader.article.title, "byline": reader.article.byline, "blocks": blocks.collect::<Vec<_>>() },
        "size": open.size, "smaller": size("Smaller Text", -1), "larger": size("Larger Text", 1),
        "speech": spoken, "save": act("Save for Later", "bookmark", json!({ "do": "later" })),
    })
}

fn transfer(t: &Transfer) -> Value {
    let button = |label: &str, glyph: &str, name: &str| act(label, glyph, json!({ "do": "transfer", "id": t.id, "act": name }));
    let cancel = || danger(button("Cancel Download", "close", "cancel"));
    let done = library::file_size(t.done);
    let (progress, acts) = match (&t.state, t.total) {
        (TransferState::Flagged(host), _) => (engine::downloads::flagged_note(&bounded_host(host)), Vec::new()),
        (TransferState::Paused, _) => (format!("Paused at {done}"), vec![button("Resume", "play", "resume"), cancel()]),
        (TransferState::Saving, total) => {
            let progress = total.map_or_else(|| done.clone(), |total| format!("{done} of {}", library::file_size(total)));
            (progress, t.pausable.then(|| button("Pause", "pause", "pause")).into_iter().chain([cancel()]).collect())
        }
    };
    let held = matches!(t.state, TransferState::Flagged(_));
    let share = t.total.filter(|total| *total > 0 && !held).map(|total| (t.done as f64 / total as f64).clamp(0., 1.));
    let glyph = if held { "triangle-alert" } else { browser_core::glyphs::file_glyph(&t.name) };
    let mut shown = row(t.id.clone(), Value::Null, glyph, bounded_title(&t.name), progress, Value::Null, acts);
    (shown["held"], shown["share"]) = (json!(held), json!(share));
    shown
}

/// The file of a finished download another app may take; one of a private space stays with its session.
fn shareable<D: Platform>(s: &Shell<D>, d: &store::Download) -> bool {
    d.state == "finished" && !d.path.is_empty() && !s.model.private()
}

fn downloads<D: Platform>(s: &Shell<D>, open: &Open) -> Value {
    let finished = s.downloads();
    let rows = finished.iter().map(|d| {
        let status = match d.state.as_str() {
            "finished" => "Saved",
            "cancelled" => "Cancelled",
            _ => "Failed",
        };
        let share = shareable(s, d).then(|| act("Share", "share", does("shareDownload", json!({ "id": d.id }))));
        let name = Some(library::download_name(d)).filter(|name| !name.is_empty()).unwrap_or_else(|| bounded_title(&d.url));
        let (glyph, site) = (browser_core::glyphs::file_glyph(&name), host_of(&d.url).unwrap_or_default());
        let mut shown = row(d.id.to_string(), Value::Null, glyph, name, site, Value::Null, share.into_iter().collect());
        (shown["status"], shown["failed"]) = (json!(status), json!(status == "Failed"));
        shown
    });
    let mut done = section("Finished", rows.collect());
    if let Some(done) = &mut done {
        done["acts"] = json!([act("Clear", "trash", does("clearDownloads", json!({})))]);
    }
    let sections = section("", s.listed_transfers().map(transfer).collect()).into_iter().chain(done).collect();
    list(open, "Downloads".into(), None, Some(DOWNLOADS_SAVED.into()), Vec::new(), sections, "No downloads yet".into())
}

fn history<D: Platform>(s: &Shell<D>, open: &Open) -> Value {
    let query = open.text.trim();
    let found = if open.deep { s.search_history(query) } else { s.filter_history(query) };
    let now = browser_core::now();
    let starts = s.day_starts(now);
    let mut days: Vec<(&str, Vec<Value>)> = Vec::new();
    for h in &found {
        let day = library::history_day(h.visited_at, starts);
        let host = host_of(&h.url).unwrap_or_else(|| bounded_url(&h.url));
        let detail = format!("{} \u{b7} {host}", library::ago(s.store(), h.visited_at, now));
        let remove = act("Remove from History", "trash", does("removeHistory", json!({ "url": h.url })));
        let shown = row(h.url.clone(), icon(s, &h.url), "globe", display_title("", &h.title, &h.url), detail, link(&h.url), vec![remove]);
        match days.last_mut() {
            Some((last, rows)) if *last == day => rows.push(shown),
            _ => days.push((day, vec![shown])),
        }
    }
    let closed = s.recently_closed().into_iter().filter(|_| query.is_empty()).map(|(serial, title, url)| {
        let host = host_of(&url).unwrap_or_default();
        row(format!("closed:{serial}"), icon(s, &url), "globe", bounded_title(&title), host, does("reopen", json!({ "serial": serial })), Vec::new())
    });
    let sections = section("Recently Closed", closed.collect()).into_iter().chain(days.into_iter().filter_map(|(day, rows)| section(day, rows))).collect();
    let ranges =
        HistoryRange::ALL.iter().enumerate().map(|(ix, range)| danger(act(range.label(), "", does("clearHistory", json!({ "range": ix, "confirmed": true })))));
    let clear = json!({
        "label": "Clear History\u{2026}", "glyph": "trash", "danger": true,
        "menu": { "title": CLEAR_HISTORY.0, "detail": CLEAR_HISTORY.1, "acts": ranges.collect::<Vec<_>>() },
    });
    let note = match found.len() {
        0 => None,
        1 => Some("1 page".to_owned()),
        n => Some(format!("{n} pages")),
    };
    let acts = (!found.is_empty() || !query.is_empty()).then_some(clear).into_iter().collect();
    list(open, "History".into(), Some("Search history"), note, acts, sections, if query.is_empty() { "No history yet".into() } else { no_results(query) })
}

const CLEAR_HISTORY: (&str, &str) = ("Clear history?", "Visits in the chosen range are removed from this profile's history.");

fn mark_row<D: Platform>(s: &Shell<D>, all: &[Bookmark], mark: &Bookmark, renaming: Option<Id>, acts: bool) -> Value {
    let url = mark.url.as_deref();
    let name = bounded_title(&bookmarks::title_or_host(&mark.title, url.unwrap_or_default()));
    let named = |act: &str, mut fields: Value| {
        fields["id"] = json!(mark.id);
        does(act, fields)
    };
    let mut offered = Vec::new();
    if acts {
        let mut targets: Vec<(Option<Id>, String)> = vec![(None, "Bookmarks".into())];
        targets.extend(bookmarks::move_targets(all, mark.id).into_iter().map(|f| (Some(f.id), bounded_title(&f.title))));
        let targets = targets
            .into_iter()
            .filter(|(id, _)| *id != mark.parent_id)
            .map(|(id, name)| act(&name, "folder-open", named("moveBookmark", json!({ "folder": id }))));
        let targets = targets.collect::<Vec<_>>();
        offered.push(
            json!({ "label": "Rename", "glyph": "pencil", "form": { "label": "Bookmark name", "value": name }, "call": named("renameBookmark", json!({})) }),
        );
        if !targets.is_empty() {
            offered.push(json!({ "label": "Move\u{2026}", "glyph": "folder-open", "menu": { "title": "Move to", "detail": null, "acts": targets } }));
        }
        for (label, glyph, up) in [("Move Up", "chevron-up", true), ("Move Down", "chevron-down", false)] {
            if bookmarks::step(all, mark.id, up).is_some() {
                offered.push(act(label, glyph, named("stepBookmark", json!({ "up": up }))));
            }
        }
        offered.push(danger(act("Delete", "trash", named("deleteBookmark", json!({})))));
    }
    let (glyph, detail, call) = match url {
        Some(url) => ("bookmark", bounded_url(url), link(url)),
        None => ("folder-open", String::new(), json!({ "do": "panel", "id": "bookmarks", "folder": mark.id })),
    };
    let mut shown = row(mark.id.to_string(), url.map_or(Value::Null, |url| icon(s, url)), glyph, name, detail, call, offered);
    shown["renaming"] = json!(acts && renaming == Some(mark.id));
    shown
}

fn marks<D: Platform>(s: &Shell<D>, open: &Open) -> Value {
    let all = s.bookmarks();
    let folder = open.folder.and_then(|id| all.iter().find(|m| m.id == id && m.url.is_none()));
    let inside = folder.map(|f| f.id);
    let rows = |marks: Vec<&Bookmark>, acts: bool| marks.into_iter().map(|m| mark_row(s, &all, m, open.rename, acts)).collect::<Vec<_>>();
    let query = open.text.trim();
    let sections = if query.is_empty() {
        let recent = if inside.is_none() { rows(bookmarks::recent(&all, bookmarks::RECENT), false) } else { Vec::new() };
        let heading = if recent.is_empty() { "" } else { "All Bookmarks" };
        section("Recent", recent).into_iter().chain(section(heading, rows(all.iter().filter(|m| m.parent_id == inside).collect(), true))).collect()
    } else {
        section("", rows(bookmarks::search(&all, query, MAX_FOUND), true)).into_iter().collect()
    };
    let acts = vec![act(bookmarks::NEW_FOLDER, "plus", does("newFolder", json!({}))), act("Bookmark All Tabs", "bookmark", does("bookmarkAll", json!({})))];
    let empty = match (query.is_empty(), inside) {
        (false, _) => no_results(query),
        (true, None) => "No bookmarks yet".into(),
        (true, Some(_)) => "This folder is empty".into(),
    };
    let title = folder.map_or_else(|| "Bookmarks".to_owned(), |f| bounded_title(&f.title));
    let mut shown = list(open, title, Some("Search bookmarks"), None, acts, sections, empty);
    shown["up"] = folder.map_or(Value::Null, |f| json!({ "do": "panel", "id": "bookmarks", "folder": f.parent_id }));
    shown
}

fn reading_list<D: Platform>(s: &Shell<D>, open: &Open) -> Value {
    let rows = s.reading_list().into_iter().map(|mark| {
        let url = mark.url.clone().unwrap_or_default();
        let remove = danger(act("Remove", "trash", does("removeRead", json!({ "id": mark.id }))));
        row(mark.id.to_string(), icon(s, &url), "bookmark", display_title("", &mark.title, &url), bounded_url(&url), link(&url), vec![remove])
    });
    let note = "Pages you saved for later, kept as bookmarks in the Reading List folder.";
    let empty = "Nothing saved yet. Pages you save for later show here.";
    list(open, bookmarks::READING_LIST.into(), None, Some(note.into()), Vec::new(), section("", rows.collect()).into_iter().collect(), empty.into())
}

fn qr<D: Platform>(s: &Shell<D>, open: &Open) -> Value {
    let code = s.qr_code();
    let rows =
        code.as_ref().map(|(code, _)| code.iter().map(|row| row.iter().map(|dark| if *dark { '1' } else { '0' }).collect::<String>()).collect::<Vec<_>>());
    json!({
        "id": open.id, "title": "QR Code", "modules": rows, "host": code.as_ref().map(|(_, host)| host), "spoken": code.as_ref().map(|(_, host)| format!("QR code for {host}")),
        "note": if code.is_some() { "Scan with another device's camera to open this page." } else { "Open a web page to show its QR code." },
    })
}

/// The snippets Insert Snippet offers for the field that has the focus on the page.
fn insert_snippet<D: Platform>(s: &Shell<D>, open: &Open) -> Value {
    let all = s.snippets();
    let query = open.text.trim();
    let rows = snippets::matching(query, &all).into_iter().map(|s| {
        let call = does("insertSnippet", json!({ "id": s.id }));
        row(s.id.to_string(), Value::Null, "file-text", format!(";{}", s.name), snippets::preview(&s.body), call, Vec::new())
    });
    let empty = if all.is_empty() { snippets::EMPTY } else { snippets::NO_MATCH };
    let hint = (!all.is_empty()).then_some("Filter snippets");
    list(open, "Insert Snippet".into(), hint, None, Vec::new(), section("", rows.collect()).into_iter().collect(), empty.into())
}

/// The question a `panelAct` needs answered before it runs.
pub(crate) fn question<D: Platform>(s: &Shell<D>, call: &Value) -> Option<(String, &'static str, &'static str)> {
    match text(call, "act") {
        "easelDelete" => easels::question(s, call),
        "clearHistory" => Some((CLEAR_HISTORY.0.into(), CLEAR_HISTORY.1, "Clear History")),
        "removeRead" => {
            let mark = s.reading_list().into_iter().find(|m| Some(m.id) == call["id"].as_i64())?;
            Some((format!("Remove \u{201C}{}\u{201D} from the Reading List?", bounded_title(&mark.title)), "The page is no longer saved for later.", "Remove"))
        }
        _ => None,
    }
}

/// Keeps find with the page in front: the tab left loses its marks, and the one shown, or loaded anew, is searched.
pub(crate) fn follow<D: Platform>(session: &mut Session<D>) -> Vec<Effect> {
    let Some(open) = session.panel.as_mut().filter(|open| open.id == "find") else { return Vec::new() };
    let s = &mut session.shell;
    let now = s.model.active.map(|key| (key, s.active_page().is_none_or(|p| p.loading)));
    let before = std::mem::replace(&mut open.searched, now);
    let (Some((left, was_loading)), Some((key, loading))) = (before, now) else { return Vec::new() };
    let mut effects = Vec::new();
    if left != key {
        s.found = None;
        effects.push(Effect::Command(left, "clearFind", Value::Null));
    }
    if (left != key || was_loading) && !loading && !open.text.is_empty() {
        effects.extend(find_in(s, &open.text, false));
    }
    effects
}

fn find_in<D: Platform>(s: &Shell<D>, query: &str, backwards: bool) -> Vec<Effect> {
    s.active_command("find", json!({ "text": query, "backwards": backwards }))
}

fn speech(act: &str) -> Value {
    json!({ "do": "speech", "act": act })
}

/// Opens a screen, or closes the one open with what it held.
fn open<D: Platform>(session: &mut Session<D>, id: Option<&str>, folder: Option<Id>) -> Out {
    if session.panel.as_ref().is_some_and(|open| Some(open.id.as_str()) == id && open.folder == folder) {
        return Out::default();
    }
    let mut out = Out::default();
    let left = session.panel.take();
    if let Some(left) = left {
        if left.speech.is_some() {
            out = out.ask(speech("stop"));
        }
        if left.id == "find" {
            session.shell.found = None;
            out.effects = session.shell.active_command("clearFind", Value::Null);
        }
        match left.id.as_str() {
            "reader" => session.shell.close_reader(),
            "source" => session.shell.source = None,
            _ => {}
        }
    }
    let s = &session.shell;
    session.panel = id.map(|id| Open {
        id: id.to_owned(),
        folder,
        searched: s.model.active.map(|key| (key, s.active_page().is_none_or(|p| p.loading))),
        ..Open::default()
    });
    out.effects.extend(page_tools::opened(session));
    easels::opened(session);
    Out { change: crate::clock::Change::Data, ..out }
}

/// Shows the bookmarks of `folder`, or the first ones.
pub(crate) fn open_marks<D: Platform>(session: &mut Session<D>, folder: Option<Id>) -> Out {
    open(session, Some("bookmarks"), folder).ask(show("bookmarks"))
}

/// Bookmarks the page of `key` or of the tab in front, or finds its bookmark, and shows it with its name being typed.
pub(crate) fn bookmark<D: Platform>(session: &mut Session<D>, key: Option<TabKey>) -> Out {
    keep_mark(session, |s| s.bookmark_tab(key))
}

/// Bookmarks the space's tabs into a new folder and shows it as `bookmark` does.
pub(crate) fn bookmark_all<D: Platform>(session: &mut Session<D>) -> Out {
    keep_mark(session, Shell::bookmark_all_tabs)
}

fn keep_mark<D: Platform>(session: &mut Session<D>, make: impl FnOnce(&mut Shell<D>) -> Option<Id>) -> Out {
    let mut made = None;
    let mut out = session.done(|s| made = make(s));
    let Some(id) = made else { return out };
    let folder = session.shell.bookmarks().into_iter().find(|m| m.id == id).and_then(|m| m.parent_id);
    let shown = open_marks(session, folder);
    name_next(session, folder, made);
    out.effects.extend(shown.effects);
    out.asks.extend(shown.asks);
    out
}

fn typed<D: Platform>(session: &mut Session<D>, value: &str) -> Out {
    let Some(open) = &mut session.panel else { return Out::default() };
    (open.text, open.deep) = (value.to_owned(), false);
    let later =
        |delay: std::time::Duration| json!({ "do": "later", "ms": delay.as_millis() as u64, "call": { "do": "panelDue", "id": open.id, "text": value } });
    match open.id.as_str() {
        "find" => {
            session.shell.found = None;
            if value.is_empty() {
                Out::screen(session.shell.active_command("clearFind", Value::Null))
            } else {
                Out::screen(Vec::new()).ask(later(find::TYPING_DELAY))
            }
        }
        "findTabs" => Out::screen(Vec::new()).ask(later(find::TYPING_DELAY)),
        "history" if suggest::searches_text(value.trim()) => Out::screen(Vec::new()).ask(later(suggest::TEXT_SEARCH_DELAY)),
        _ => Out::screen(Vec::new()),
    }
}

/// Typing paused; a call for an earlier text does nothing.
fn due<D: Platform>(session: &mut Session<D>, call: &Value) -> Out {
    let Some(open) = session.panel.as_mut().filter(|open| open.id == text(call, "id") && open.text == text(call, "text")) else { return Out::default() };
    match open.id.as_str() {
        "find" => Out::screen(find_in(&session.shell, &open.text, false)),
        "findTabs" => {
            let query = open.text.clone();
            Out::screen(session.shell.step(|s| s.find_in_tabs(&query)))
        }
        "history" => {
            open.deep = true;
            Out::screen(Vec::new())
        }
        _ => Out::default(),
    }
}

pub(crate) fn run<D: Platform>(session: &mut Session<D>, call: &Value, now: Instant) -> Out {
    match text(call, "do") {
        // The shell opens a screen it was told to show without naming the folder this one is already at.
        "panel" if call.get("folder").is_none() && session.panel.as_ref().is_some_and(|open| Some(open.id.as_str()) == call["id"].as_str()) => Out::default(),
        "panel" => open(session, call["id"].as_str(), call["folder"].as_i64()),
        "panelText" => typed(session, text(call, "text")),
        "panelDue" => due(session, call),
        "speech" => spoke(session, text(call, "state")),
        _ => run_act(session, call, now),
    }
}

/// What the device's voice reports.
fn spoke<D: Platform>(session: &mut Session<D>, state: &str) -> Out {
    let Some(open) = session.panel.as_mut().filter(|open| open.speech.is_some()) else { return Out::default() };
    open.speech = None;
    if state == "failed" {
        session.shell.toast_as(Tone::Warning, "Read Aloud needs an on-device voice for this language.".into());
    }
    Out::screen(Vec::new())
}

fn run_act<D: Platform>(session: &mut Session<D>, call: &Value, now: Instant) -> Out {
    let id = call["id"].as_i64().unwrap_or_default();
    match text(call, "act") {
        "closeAll" => session.done(|s| s.close_many(&s.model.ephemeral_keys())).ask(haptic(Haptic::TabClosed)),
        "closeDuplicates" => session.done(Shell::close_duplicates).ask(haptic(Haptic::TabClosed)),
        "sleepInactive" => session.done(Shell::sleep_inactive_tabs),
        "cleanUp" => session.done(Shell::clean_up),
        "reopen" => {
            let serial = call["serial"].as_u64().unwrap_or_default();
            session
                .done(|s| {
                    s.reopen_chosen(serial);
                })
                .ask(show("page"))
        }
        "find" => {
            let Some(open) = session.panel.as_ref().filter(|open| open.id == "find" && !open.text.is_empty()) else { return Out::default() };
            Out::screen(find_in(&session.shell, &open.text, call["backwards"] == true))
        }
        "findIn" => {
            let Some((key, open)) = session.named(call).zip(session.panel.as_ref()) else { return Out::default() };
            let query = open.text.clone();
            session.shell.step(|s| {
                s.activate(key);
                s.found = None;
                Vec::new()
            });
            session.panel = Some(Open { id: "find".into(), text: query.clone(), searched: Some((key, false)), ..Open::default() });
            Out::data(find_in(&session.shell, &query, false)).ask(show("find"))
        }
        "textSize" => {
            let Some(open) = &mut session.panel else { return Out::default() };
            let size = open.size + call["step"].as_i64().unwrap_or_default().signum();
            open.size = if TEXT_SIZES.contains(&size) { size } else { open.size };
            Out::screen(Vec::new())
        }
        name @ ("speak" | "pauseSpeech" | "resumeSpeech" | "stopSpeech") => speak(session, name),
        "clearDownloads" => session.done(Shell::clear_downloads),
        "shareDownload" => {
            let s = &session.shell;
            let path = s.downloads().into_iter().find(|d| d.id == id).filter(|d| shareable(s, d)).map(|d| d.path);
            path.map_or_else(Out::default, |path| Out::default().ask(json!({ "do": "shareFile", "path": path })))
        }
        "removeHistory" => session.done(|s| s.remove_history_url(text(call, "url"))),
        "clearHistory" => match call["range"].as_u64().and_then(|ix| HistoryRange::ALL.get(ix as usize)) {
            Some(range) => session.done(|s| s.clear_history(*range)),
            None => Out::default(),
        },
        "removeRead" if session.shell.reading_list().iter().any(|m| m.id == id) => session.done(|s| s.remove_from_reading_list(id)),
        "newFolder" => {
            let folder = session.panel.as_ref().and_then(|open| open.folder);
            let mut made = None;
            let out = session.done(|s| made = s.new_bookmark_folder(folder));
            name_next(session, folder, made);
            out
        }
        "bookmarkAll" => {
            let mut made = None;
            let out = session.done(|s| made = s.bookmark_all_tabs());
            if made.is_some() {
                name_next(session, None, made);
            }
            out
        }
        name @ ("renameBookmark" | "moveBookmark" | "stepBookmark" | "deleteBookmark") => change_mark(session, name, id, call),
        "screenshot" => session.act(Shell::take_screenshot).ask(show("page")),
        "fullPage" => session.act(Shell::capture_full_page).ask(show("page")),
        "pdf" => session.act(Shell::save_pdf).ask(show("page")),
        "print" => session.act(|s| s.print()).ask(show("page")),
        "goTo" => page_tools::go_to(session, call),
        "responsive" => session.done(Shell::cycle_responsive),
        "insertSnippet" => {
            let body = session.shell.snippets().into_iter().find(|s| s.id == id).map(|s| s.body);
            body.map_or_else(Out::default, |body| session.act(|s| s.insert_snippet(&body)).ask(show("page")))
        }
        name if name.starts_with("easel") => easels::run(session, name, call),
        "zap" => session.act(Shell::pick).ask(show("page")),
        "extension" => session.act(|s| s.click_action(text(call, "id"), now)).ask(show("page")),
        _ => Out::default(),
    }
}

/// Shows the folder of a bookmark just made, with its name ready to type.
fn name_next<D: Platform>(session: &mut Session<D>, folder: Option<Id>, made: Option<Id>) {
    if let Some(open) = session.panel.as_mut().filter(|open| open.id == "bookmarks") {
        *open = Open { id: "bookmarks".into(), folder, rename: made, ..Open::default() };
    }
}

fn change_mark<D: Platform>(session: &mut Session<D>, name: &str, id: Id, call: &Value) -> Out {
    let all = session.shell.bookmarks();
    if !all.iter().any(|m| m.id == id) {
        return Out::default();
    }
    if let Some(open) = &mut session.panel {
        open.rename = None;
    }
    match name {
        "renameBookmark" => session.done(|s| s.rename_bookmark(id, text(call, "text"))),
        "moveBookmark" => {
            let folder = call["folder"].as_i64();
            let open = folder.is_none_or(|folder| bookmarks::move_targets(&all, id).iter().any(|f| f.id == folder));
            if open { session.done(|s| s.move_bookmark(id, folder)) } else { Out::default() }
        }
        "stepBookmark" => session.done(|s| s.step_bookmark(id, call["up"] == true)),
        _ => session.done(|s| s.delete_bookmark(id)),
    }
}

fn speak<D: Platform>(session: &mut Session<D>, name: &str) -> Out {
    let Some((open, reader)) = session.panel.as_mut().filter(|open| open.id == "reader").zip(session.shell.reader.as_ref()) else { return Out::default() };
    let (next, ask) = match (name, open.speech) {
        ("speak", _) => (Some(Speech::Speaking), json!({ "do": "speech", "act": "speak", "text": reader.spoken() })),
        ("pauseSpeech", Some(Speech::Speaking)) => (Some(Speech::Paused), speech("pause")),
        ("resumeSpeech", Some(Speech::Paused)) => (Some(Speech::Speaking), speech("resume")),
        ("stopSpeech", Some(_)) => (None, speech("stop")),
        _ => return Out::default(),
    };
    open.speech = next;
    Out::screen(Vec::new()).ask(ask)
}
