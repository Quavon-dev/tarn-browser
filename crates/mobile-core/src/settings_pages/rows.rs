// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use serde_json::{Value, json};

pub fn call(act: &str, args: Value) -> Value {
    with(json!({ "do": "setting", "act": act }), args)
}

/// `value` with the fields of `more`.
pub fn with(mut value: Value, more: Value) -> Value {
    if let (Some(all), Value::Object(more)) = (value.as_object_mut(), more) {
        all.extend(more);
    }
    value
}

pub fn block(title: &str, note: &str, rows: Vec<Value>) -> Value {
    json!({ "title": words(title), "note": words(note), "rows": rows })
}

fn words(text: &str) -> Option<&str> {
    Some(text).filter(|t| !t.is_empty())
}

pub fn row(kind: &str, key: &str, label: &str, note: &str, more: Value) -> Value {
    with(json!({ "kind": kind, "key": key, "label": words(label), "note": words(note) }), more)
}

pub fn switch(key: &str, label: &str, note: &str, on: bool, turn: impl FnOnce(bool) -> Value) -> Value {
    row("switch", key, label, note, json!({ "on": on, "call": turn(!on) }))
}

pub fn option(label: &str, chosen: bool, call: Value) -> Value {
    json!({ "label": label, "chosen": chosen, "call": call })
}

pub fn choice(key: &str, label: &str, note: &str, options: Vec<Value>) -> Value {
    row("choice", key, label, note, json!({ "options": options }))
}

/// A choice too long to lie side by side.
pub fn menu(key: &str, label: &str, note: &str, options: Vec<Value>) -> Value {
    with(choice(key, label, note, options), json!({ "menu": true }))
}

pub fn opens(key: &str, label: &str, note: &str, page: &str) -> Value {
    row("open", key, label, note, json!({ "opens": page }))
}

pub fn runs(key: &str, label: &str, note: &str, glyph: &str, call: Value) -> Value {
    row("open", key, label, note, json!({ "call": call, "glyph": glyph }))
}

pub fn act(label: impl Into<String>, call: Value) -> Value {
    json!({ "label": label.into(), "call": call })
}

/// An act drawn as `glyph`, named by `label` for those who hear it.
pub fn small(glyph: &str, label: String, call: Value) -> Value {
    json!({ "glyph": glyph, "label": label, "call": call })
}

pub fn acts(key: &str, label: &str, note: &str, acts: Vec<Value>) -> Value {
    row("acts", key, label, note, json!({ "acts": acts }))
}

pub fn item(key: &str, label: &str, detail: &str, acts: Vec<Value>) -> Value {
    row("item", key, label, "", json!({ "detail": detail, "acts": acts }))
}

pub fn says(key: &str, tone: &str, text: &str) -> Value {
    row("text", key, text, "", json!({ "tone": tone }))
}

pub fn field(name: &str, label: &str, value: &str, hint: &str) -> Value {
    json!({ "name": name, "label": label, "value": value, "hint": hint })
}

/// What is typed into `fields` goes to the draft `key`.
pub fn form(key: &str, label: &str, note: &str, fields: Vec<Value>, acts: Vec<Value>) -> Value {
    row("form", key, label, note, json!({ "draft": key, "fields": fields, "acts": acts }))
}

/// The button that sends a form.
pub fn sends(label: &str, call: Value) -> Value {
    with(act(label, call), json!({ "main": true }))
}

/// The button that saves the form `key` of something that exists, which leaving the page does as well.
pub fn saves(key: &str, label: &str, call: Value) -> Value {
    with(sends(label, call), json!({ "saves": key }))
}

/// Picks `name` of the form `key` without saving it yet.
pub fn drafts(key: &str, name: &str, value: &str) -> Value {
    call("draft", json!({ "key": key, "name": name, "text": value }))
}
