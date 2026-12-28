// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What is done on the page itself: going along its tab's history, capturing an area or an element
//! and showing it at another device's size.

use browser_core::capture::{AREA_HINT_TOUCH, area_args, drag_area};
use browser_core::measure::{self, Tick};
use browser_core::page_history::{self, Entry, List};
use browser_core::tabs::TabKey;
use devkit::json_view::MAX_ROWS;
use devkit::responsive::Preset;
use serde_json::{Value, json};

use crate::data::Platform;
use crate::session::{Out, Session, show, tab_name};
use crate::shell::{Effect, Shell};
use crate::state::icon;

pub(crate) const AREA: &str = "area";
pub(crate) const HISTORY: &str = "pageHistory";
pub(crate) const MEASURE: &str = "measure";
const TOOLS: [&str; 3] = [AREA, HISTORY, MEASURE];

/// The page a tool was opened on, and what its view answered of the tab's history.
#[derive(Default)]
pub(crate) struct Tool {
    on: Option<(TabKey, Option<String>)>,
    waits: [bool; 2],
    list: List,
}

fn front<D: Platform>(s: &Shell<D>) -> Option<(TabKey, Option<String>)> {
    s.model.active.map(|key| (key, s.active_page().and_then(|p| p.committed.clone())))
}

/// Ties a tool just opened to the page in front, and asks for the sides of its tab's history.
pub(crate) fn opened<D: Platform>(session: &mut Session<D>) -> Vec<Effect> {
    let s = &session.shell;
    let Some(open) = session.panel.as_mut().filter(|open| TOOLS.contains(&open.id.as_str())) else { return Vec::new() };
    open.tool.on = front(s);
    if open.id != HISTORY {
        return Vec::new();
    }
    open.tool.waits = s.active_page().map_or([false; 2], |p| [p.back, p.forward]);
    let sides = [true, false].into_iter().zip(open.tool.waits).filter(|(_, waits)| *waits);
    sides.flat_map(|(back, _)| s.active_command(page_history::READ, json!({ "back": back }))).collect()
}

/// The most of a page's markup one answer carries, in bytes.
const SOURCE_PART: usize = 1 << 16;

/// The markup from byte `from` on and where the next part starts: whole lines, unless one is longer than a part.
pub(crate) fn source_part(markup: &str, from: usize) -> Option<Value> {
    let rest = markup.get(from..)?;
    if rest.len() <= SOURCE_PART {
        return Some(json!({ "text": rest, "next": null }));
    }
    let part = &rest[..rest.floor_char_boundary(SOURCE_PART)];
    let (part, next) = part.rfind('\n').map_or((part, part.len()), |end| (&part[..end], end + 1));
    Some(json!({ "text": part, "next": from + next }))
}

/// Closes the tool with the page it was opened on.
pub(crate) fn follow<D: Platform>(session: &mut Session<D>) -> Option<Value> {
    let now = front(&session.shell);
    session.panel.take_if(|open| TOOLS.contains(&open.id.as_str()) && open.tool.on != now).map(|_| show("page"))
}

pub(crate) fn listed<D: Platform>(session: &mut Session<D>, key: TabKey, data: &Value) -> Out {
    let Some((back, items)) = page_history::parse(data) else { return Out::default() };
    let Some(open) = session.panel.as_mut().filter(|open| open.id == HISTORY && open.tool.on.as_ref().is_some_and(|(on, _)| *on == key)) else {
        return Out::default();
    };
    if !std::mem::take(&mut open.tool.waits[usize::from(!back)]) {
        return Out::default();
    }
    let side = List::one(&items, back);
    if back {
        open.tool.list.back = side.back
    } else {
        open.tool.list.forward = side.forward
    }
    Out::screen(Vec::new())
}

pub(crate) fn area() -> Value {
    json!({ "id": AREA, "title": "Capture Area", "hint": AREA_HINT_TOUCH, "leave": "Cancel" })
}

pub(crate) fn history<D: Platform>(s: &Shell<D>, tool: &Tool) -> Value {
    let tab = tool.on.as_ref().map(|(key, _)| tab_name(*key));
    let row = |entry: &Entry| {
        let mut call = entry.go_args();
        (call["do"], call["act"], call["tab"]) = (json!("panelAct"), json!("goTo"), json!(tab));
        let url = entry.url.as_str();
        json!({
            "key": entry.offset.to_string(), "icon": icon(s, url), "glyph": "globe", "label": entry.title, "detail": entry.host,
            "spoken": entry.accessibility_label(), "call": call, "acts": [],
        })
    };
    let sections = tool.list.sections().into_iter().map(|(title, entries)| json!({ "title": title, "rows": entries.iter().map(row).collect::<Vec<_>>() }));
    let none = tool.list.is_empty() && tool.waits == [false; 2];
    json!({ "id": HISTORY, "title": "Page History", "empty": none.then_some("No other pages in this tab"), "sections": sections.collect::<Vec<_>>() })
}

pub(crate) fn go_to<D: Platform>(session: &mut Session<D>, call: &Value) -> Out {
    let Some((offset, url)) = page_history::go_args(call) else { return Out::default() };
    if session.named(call).is_none_or(|key| session.shell.model.active != Some(key)) {
        return Out::default();
    }
    session.act(|s| s.active_command(page_history::GO, json!({ "offset": offset, "url": url.as_str() }))).ask(show("page"))
}

/// The visible page in CSS pixels, and how many dp of the rectangle the shell draws it in one of them takes.
fn visible<D: Platform>(s: &Shell<D>, call: &Value) -> Option<(f64, (f64, f64))> {
    let side = |name: &str| call[name].as_f64().filter(|v| v.is_finite() && *v > 0.);
    let (width, height) = (side("width")?, side("height")?);
    let page = s.active_page().filter(|_| s.offers_capture())?;
    let zoom = if page.zoom > 0. { page.zoom } else { 1. };
    let scale = zoom * s.responsive_preset().map_or(1., |p| width / f64::from(p.width));
    Some((scale, (width / scale, height / scale)))
}

pub(crate) fn capture_element<D: Platform>(session: &mut Session<D>, call: &Value) -> Out {
    let Some((_, page)) = visible(&session.shell, call) else { return Out::default() };
    session.act(|s| s.capture_element(page)).ask(show("page"))
}

pub(crate) fn clip_to_easel<D: Platform>(session: &mut Session<D>, call: &Value) -> Out {
    let Some((_, page)) = visible(&session.shell, call) else { return Out::default() };
    session.act(|s| s.clip_to_easel(page)).ask(show("page"))
}

/// Captures what a drag spans; one too short leaves the tool open for another.
pub(crate) fn capture_area<D: Platform>(session: &mut Session<D>, call: &Value) -> Out {
    let Some(((scale, page), key)) = visible(&session.shell, call).zip(session.shell.model.active) else { return Out::default() };
    let at = |name: &str| call[name].as_f64().unwrap_or_default() / scale;
    let from = (at("x"), at("y"));
    let Some(area) = drag_area(from, (from.0 + at("wide"), from.1 + at("high")), page) else { return Out::default() };
    session.act(|s| s.screenshot(key, area_args(area))).ask(show("page"))
}

/// Names a tab's document and every change of what is listed of it.
fn document_id<D: Platform>(s: &Shell<D>) -> Option<String> {
    s.model.active.map(|key| format!("{}:{}", tab_name(key), s.json_changes))
}

/// The JSON document drawn in place of the page in front; `id` is another in every tab and with every change of what `{"do":"json"}` lists.
pub(crate) fn document<D: Platform>(s: &Shell<D>) -> Value {
    s.active_json().map_or(Value::Null, |tree| {
        let views = [("Tree", false), ("Raw", true)].map(|(label, raw)| json!({ "label": label, "on": tree.raw == raw, "call": { "do": "json", "raw": raw } }));
        json!({
            "id": document_id(s), "raw": tree.raw, "title": "JSON",
            "views": views,
            "note": (!tree.raw && tree.truncated()).then(|| format!("Only the first {MAX_ROWS} rows are shown.")),
        })
    })
}

/// Opens or folds a node, or turns to the plain text and back, and answers with the lines or the text shown and the `id` of their document.
pub(crate) fn json<D: Platform>(session: &mut Session<D>, call: &Value) -> Out {
    let s = &mut session.shell;
    if let Some(raw) = call["raw"].as_bool() {
        s.set_json_raw(raw);
    }
    if let Some(path) = call["path"].as_array() {
        s.toggle_json_node(&path.iter().filter_map(|at| at.as_u64()?.try_into().ok()).collect::<Vec<usize>>());
    }
    let Some(tree) = s.active_json() else { return Out::default() };
    let rows = || {
        tree.rows.iter().map(|row| {
            json!({
                "depth": row.depth, "path": row.path, "label": row.label, "value": row.value,
                "kind": format!("{:?}", row.kind).to_ascii_lowercase(), "open": row.expandable().then_some(row.open),
            })
        })
    };
    let id = document_id(s);
    let result = if tree.raw { json!({ "id": id, "text": tree.pretty }) } else { json!({ "id": id, "rows": rows().collect::<Vec<_>>() }) };
    Out { result, ..Out::of(crate::clock::Change::Screen) }
}

/// The rulers along the visible page and the size of what a drag spans, in the page's own pixels; a `click` closes the tool.
pub(crate) fn measure<D: Platform>(s: &Shell<D>, call: &Value) -> Value {
    let Some((scale, (width, height))) = visible(s, call).filter(|_| s.measures()) else { return Value::Null };
    let at = |name: &str| call[name].as_f64().unwrap_or_default() / scale;
    let (from, to) = ((at("x"), at("y")), (at("x") + at("wide"), at("y") + at("high")));
    let ticks = |length: f64| {
        let tick = |Tick { at, label }| json!({ "at": at, "label": label });
        measure::ticks(length * scale, scale).into_iter().map(tick).collect::<Vec<_>>()
    };
    json!({
        "ruler": measure::RULER, "across": ticks(width), "down": ticks(height),
        "label": measure::label(measure::css_box(from, to, (width, height), 1.)), "click": measure::is_click(from, to),
    })
}

fn measures(preset: &Preset) -> String {
    format!("{} {}\u{d7}{}", preset.name, preset.width, preset.height)
}

/// The menu's row for the size the page is shown at.
pub(crate) fn responsive<D: Platform>(s: &Shell<D>) -> Option<Value> {
    let preset = s.responsive_preset();
    s.offers_responsive().then(|| {
        json!({
            "label": "Responsive Size", "glyph": "smartphone", "value": preset.as_ref().map_or_else(|| "Off".to_owned(), measures),
            "on": preset.is_some(), "call": { "do": "panelAct", "act": "responsive" },
        })
    })
}

pub(crate) fn size<D: Platform>(s: &Shell<D>) -> Option<Value> {
    s.responsive_preset().map(|p| json!({ "label": measures(&p), "width": p.width, "height": p.height }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_source_comes_in_parts_that_lose_nothing() {
        let markup = format!("{}\n\n{}\n<p>end", "<i>\u{1F600}</i>\n".repeat(9_000), "\u{1F600}x".repeat(40_000));
        let (mut from, mut read) = (0, String::new());
        loop {
            let part = source_part(&markup, from).unwrap();
            let text = part["text"].as_str().unwrap();
            assert!(text.len() <= SOURCE_PART);
            read.push_str(text);
            let Some(next) = part["next"].as_u64() else { break };
            read.push_str(&markup[from + text.len()..next as usize]);
            from = next as usize;
        }
        assert_eq!(read, markup);
        assert!(source_part(&markup, markup.len() + 1).is_none() && source_part("", 0).is_some());
    }
}
