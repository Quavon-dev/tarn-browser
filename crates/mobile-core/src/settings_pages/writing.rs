// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Notes and snippets: their lists, forms and what is done with them.

use browser_core::notes::{self, Sort};
use browser_core::snippets;
use serde_json::{Value, json};
use store::Id;

use super::rows::{act, acts, block, call, choice, field, form, opens, option, saves, says, sends, small, with};
use super::{Ctx, asks, back, forget, index, share_file, text};
use crate::clock::Change;
use crate::data::Platform;
use crate::session::{Out, Session};
use crate::shell::Shell;

pub(super) const NOTE: &str = "note";
pub(super) const SNIPPET: &str = "snippet";
pub(super) const NEW: &str = "new";
const TITLE: &str = "title";
const BODY: &str = "body";

fn not_here(why: &str) -> Vec<Value> {
    vec![block("", "", vec![says("notHere", "muted", why)])]
}

fn search<D: Platform>(c: &Ctx<D>, page: &str, label: &str) -> (String, Value) {
    let query = c.open.draft(page, "query").unwrap_or_default().to_owned();
    let field = with(field("query", label, &query, label), json!({ "live": true }));
    (query, form(page, "", "", vec![field], Vec::new()))
}

fn main(label: &str, opens: String) -> Value {
    json!({ "label": label, "opens": opens, "main": true })
}

/// A form with a name and a long text of the note or snippet `id`, as typed so far.
fn editor<D: Platform>(c: &Ctx<D>, key: &str, id: &str, note: &str, names: [&str; 2], stored: (String, String), save: Value) -> Vec<Value> {
    let typed = |name: &str, stored: String| c.open.draft(key, name).map_or(stored, str::to_owned);
    let fields = vec![field(TITLE, names[0], &typed(TITLE, stored.0), ""), with(field(BODY, names[1], &typed(BODY, stored.1), ""), json!({ "lines": true }))];
    vec![block("", note, vec![form(key, "", "", fields, vec![if id == NEW { sends("Save", save) } else { saves(key, "Save", save) }])])]
}

pub(super) fn notes<D: Platform>(c: &Ctx<D>) -> Vec<Value> {
    let Some(profile) = c.open.saved_profile() else { return not_here(notes::PRIVATE) };
    let all = c.s.core.disk.notes(profile).unwrap_or_default();
    let new = main("New Note", format!("{NOTE}:{NEW}"));
    if all.is_empty() {
        return vec![block("", notes::INTRO, vec![says("none", "muted", notes::EMPTY), acts("add", "", "", vec![new])])];
    }
    let (query, search) = search(c, "notes", "Search notes");
    let sort = Sort::load(&c.s.core.disk);
    let sorts = Sort::ALL.iter().enumerate().map(|(ix, s)| option(s.name(), *s == sort, call("sortNotes", json!({ "ix": ix })))).collect();
    let answers = crate::assistant::offered(c.s).is_some();
    let rows = notes::sorted(&all, &query, sort).into_iter().map(|row| {
        let ask = small("sparkles", format!("Ask the assistant about {}", row.title), json!({ "do": "assistant", "act": "askNote", "id": row.id }));
        let delete = small("trash", format!("Delete {}", row.title), call("deleteNote", json!({ "id": row.id })));
        let page = format!("{NOTE}:{}", row.id);
        with(opens(&page, &row.title, &row.preview, &page), json!({ "acts": answers.then_some(ask).into_iter().chain([delete]).collect::<Vec<_>>() }))
    });
    let mut rows = rows.collect::<Vec<_>>();
    if rows.is_empty() {
        rows.push(says("none", "muted", notes::NO_MATCH));
    }
    vec![
        block("", notes::INTRO, vec![search, choice("sort", "Sort by", "", sorts)]),
        block("", "", rows),
        block("", "", vec![acts("add", "", "", vec![new, act("Export Notes as Markdown", call("exportNotes", json!({})))])]),
    ]
}

pub(super) fn note_title(id: &str) -> String {
    if id == NEW { "New Note" } else { "Edit Note" }.to_owned()
}

pub(super) fn note<D: Platform>(c: &Ctx<D>, id: &str) -> Vec<Value> {
    let Some(profile) = c.open.saved_profile() else { return not_here(notes::PRIVATE) };
    let Some(draft) = note_draft(c.s, profile, id) else { return Vec::new() };
    editor(c, NOTE, id, "", ["Title", "Note"], (draft.title, draft.body), call("saveNote", json!({ "id": id })))
}

/// What the form of the note `id` starts with; none where the note is gone.
fn note_draft<D: Platform>(s: &Shell<D>, profile: Id, id: &str) -> Option<notes::Draft> {
    if id == NEW {
        return Some(notes::Draft::default());
    }
    s.core.disk.notes(profile).ok()?.iter().find(|n| n.id.to_string() == id).map(notes::Draft::of)
}

pub(super) fn snippets<D: Platform>(c: &Ctx<D>) -> Vec<Value> {
    let Some(profile) = c.open.saved_profile() else { return not_here(snippets::PRIVATE) };
    let all = c.s.core.snippets(Some((false, profile)));
    let add = acts("add", "", "", vec![main("Add Snippet", format!("{SNIPPET}:{NEW}"))]);
    let mut blocks = vec![block("", "", vec![c.switch(snippets::EXPAND, "Expand ;name in the address bar", snippets::EXPAND_NOTE)])];
    if all.is_empty() {
        blocks.push(block("Your snippets", snippets::NOTE, vec![says("none", "muted", "No snippets yet."), add]));
        return blocks;
    }
    let (query, search) = search(c, "snippets", "Search snippets");
    let rows = snippets::matching(&query, &all).into_iter().map(|s| {
        let delete = small("trash", format!("Delete ;{}", s.name), call("deleteSnippet", json!({ "id": s.id })));
        let page = format!("{SNIPPET}:{}", s.id);
        with(opens(&page, &format!(";{}", s.name), &snippets::preview(&s.body), &page), json!({ "acts": [delete] }))
    });
    let mut rows = rows.collect::<Vec<_>>();
    if rows.is_empty() {
        rows.push(says("none", "muted", snippets::NO_MATCH));
    }
    rows.push(add);
    blocks.extend([block("Your snippets", snippets::NOTE, vec![search]), block("", "", rows)]);
    blocks
}

pub(super) fn snippet_title<D: Platform>(c: &Ctx<D>, id: &str) -> String {
    c.open
        .saved_profile()
        .and_then(|profile| snippet_draft(c.s, profile, id))
        .and_then(|d| d.was)
        .map_or_else(|| "New Snippet".to_owned(), |(_, name)| format!("Edit ;{name}"))
}

pub(super) fn snippet<D: Platform>(c: &Ctx<D>, id: &str) -> Vec<Value> {
    let Some(profile) = c.open.saved_profile() else { return not_here(snippets::PRIVATE) };
    let Some(draft) = snippet_draft(c.s, profile, id) else { return Vec::new() };
    editor(c, SNIPPET, id, snippets::NAME_RULE, ["Name", "Text"], (draft.name, draft.body), call("saveSnippet", json!({ "id": id })))
}

pub(super) fn exists<D: Platform>(s: &Shell<D>, profile: Id, kind: &str, id: &str) -> bool {
    if kind == NOTE { note_draft(s, profile, id).is_some() } else { snippet_draft(s, profile, id).is_some() }
}

fn snippet_draft<D: Platform>(s: &Shell<D>, profile: Id, id: &str) -> Option<snippets::Draft> {
    if id == NEW {
        return Some(snippets::Draft::default());
    }
    let all = s.core.snippets(Some((false, profile)));
    let found = all.iter().find(|s| s.id.to_string() == id)?;
    Some(snippets::Draft { was: Some((found.id, found.name.clone())), name: found.name.clone(), body: found.body.clone() })
}

pub(super) fn question<D: Platform>(s: &Shell<D>, name: &str, args: &Value) -> Option<Value> {
    Some(match name {
        "deleteNote" => {
            let (_, profile) = s.model.profile().filter(|(private, _)| !private)?;
            let note = s.core.disk.notes(profile).ok()?.into_iter().find(|n| args["id"] == n.id)?;
            asks(format!("Delete {}?", notes::title(&note)), "The note is removed from this profile.", "Delete")
        }
        "deleteSnippet" => {
            let snippet = s.snippets().into_iter().find(|s| args["id"] == s.id)?;
            asks(format!("Delete ;{}?", snippet.name), "The snippet is removed from this profile.", "Delete")
        }
        _ => return None,
    })
}

pub(super) fn run<D: Platform>(session: &mut Session<D>, page: &str, name: &str, args: &Value) -> Option<Out> {
    if !matches!(name, "sortNotes" | "saveNote" | "deleteNote" | "exportNotes" | "saveSnippet" | "deleteSnippet") {
        return None;
    }
    let profile = session.settings.as_ref().map_or_else(|| session.shell.model.profile(), |open| open.profile).filter(|(private, _)| !private)?.1;
    if name == "exportNotes" {
        let notes = session.shell.core.disk.notes(profile).map(|all| notes::markdown(&all)).map_err(|e| e.to_string());
        return Some(share_file(session, page, notes::EXPORT_NAME, notes, "Tarn could not share the notes."));
    }
    let typed = |key: &str, name: &str| session.settings.as_ref().and_then(|open| open.draft(key, name)).map(str::to_owned);
    let (note, snippet) = ([typed(NOTE, TITLE), typed(NOTE, BODY)], [typed(SNIPPET, TITLE), typed(SNIPPET, BODY)]);
    let s = &mut session.shell;
    let failed = |e: store::Error| e.to_string();
    let form = [("saveNote", NOTE), ("saveSnippet", SNIPPET)].into_iter().find(|(act, _)| *act == name).map(|(_, key)| key);
    let done = match name {
        "sortNotes" => match Sort::ALL.get(index(args, "ix")) {
            Some(sort) if !sort.save(&s.core.disk) => Err(browser_core::prefs::not_saved(notes::SORT_KEY)),
            _ => Ok(()),
        },
        "saveNote" => {
            let mut draft = note_draft(s, profile, text(args, "id"))?;
            let [title, body] = note;
            (draft.title, draft.body) = (title.unwrap_or(draft.title), body.unwrap_or(draft.body));
            draft.save(&s.core.disk, profile).map(|_| ())
        }
        "deleteNote" => s.core.disk.delete_note(profile, args["id"].as_i64()?).map_err(failed),
        "saveSnippet" => {
            let mut draft = snippet_draft(s, profile, text(args, "id"))?;
            let [name, body] = snippet;
            (draft.name, draft.body) = (name.unwrap_or(draft.name), body.unwrap_or(draft.body));
            draft.save(&s.core.disk, profile, &s.core.snippets(Some((false, profile))))
        }
        _ => s.core.disk.delete_snippet(profile, args["id"].as_i64()?).map_err(failed),
    };
    s.snippets_changed();
    let saved = done.is_ok();
    s.settings.report(page, done, "");
    let out = Out::of(Change::Data);
    Some(match form {
        Some(key) if saved => {
            forget(session, key);
            back(out)
        }
        _ => out,
    })
}
