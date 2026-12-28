// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The panel as parts of the state, there only while it is open. An answer is untrusted text: it
//! is handed on as blocks of styled spans, and a link only as the call that asks first (S2).

use ai::markdown::{self, Block, Span};
use browser_core::assistant::settings::{self, Provider};
use browser_core::assistant::{FORGOTTEN, NOT_CONNECTED, Row, SENT, commands, find_chats, heading, links, will_send_line};
use browser_core::browse;
use browser_core::settings_layout::in_sections;
use browser_core::text::bounded_title;
use serde_json::{Value, json};

use super::{AiFeature, Pane, Role, Talk};
use crate::data::Platform;
use crate::session::{Session, tab_name};
use crate::shell::Shell;

fn does(act: &str, mut fields: Value) -> Value {
    (fields["do"], fields["act"]) = (json!("assistant"), json!(act));
    fields
}

fn button(label: &str, glyph: &str, call: Value) -> Value {
    json!({ "label": label, "glyph": glyph, "call": call })
}

fn act(label: &str, glyph: &str, name: &str) -> Value {
    button(label, glyph, does(name, json!({})))
}

pub(super) fn copies(row: &Row) -> bool {
    row.role == Role::Assistant && !row.streaming && !row.text.is_empty() && row.text != FORGOTTEN
}

fn spans(spans: &[Span]) -> Value {
    let span = |s: &Span| {
        let link = s.link.as_ref().map(|url| does("link", json!({ "url": url })));
        json!({ "text": s.text, "bold": s.style.bold, "italic": s.style.italic, "strike": s.style.strike, "code": s.style.code, "link": link })
    };
    spans.iter().map(span).collect()
}

fn block(block: &Block) -> Value {
    match block {
        Block::Heading { level, spans: s } => json!({ "kind": "heading", "level": level, "spans": spans(s) }),
        Block::Paragraph(s) => json!({ "kind": "text", "spans": spans(s) }),
        Block::ListItem { depth, number, spans: s } => json!({ "kind": "item", "depth": depth, "number": number, "spans": spans(s) }),
        Block::Quote(s) => json!({ "kind": "quote", "spans": spans(s) }),
        Block::Code { code, .. } => json!({ "kind": "code", "text": code }),
        Block::Rule => json!({ "kind": "rule" }),
    }
}

/// The links of an answer, each with its whole address, which a link in the text may hide.
fn linked(blocks: &[Block]) -> Vec<Value> {
    let of = |block: &Block| match block {
        Block::Heading { spans, .. } | Block::Paragraph(spans) | Block::ListItem { spans, .. } | Block::Quote(spans) => spans.clone(),
        Block::Code { .. } | Block::Rule => Vec::new(),
    };
    let link = |s: Span| s.link.map(|url| json!({ "label": links::shown(&s.text, &url), "call": does("link", json!({ "url": url })) }));
    blocks.iter().flat_map(of).filter_map(link).collect()
}

pub(super) fn row(ix: usize, row: &Row) -> Value {
    if row.role == Role::You {
        return json!({ "you": true, "text": row.text });
    }
    let blocks = if row.streaming { Vec::new() } else { markdown::parse(&row.text) };
    json!({
        "you": false,
        "blocks": blocks.iter().map(block).collect::<Vec<_>>(),
        "links": linked(&blocks),
        "by": row.by,
        "note": if row.streaming { Some("Answering…") } else { row.interrupted.then_some("Interrupted; not sent again.") },
        "streaming": row.streaming,
        "faded": row.interrupted,
        "copy": copies(row).then(|| button("Copy Answer", "copy", does("copy", json!({ "ix": ix })))),
    })
}

/// The answer that streams, drawn in the last row.
pub(crate) fn answer<D: Platform>(s: &Shell<D>) -> Value {
    let shown = s.chat.open && !s.chat.answer.is_empty();
    json!({ "blocks": if shown { markdown::parse(&s.chat.answer).iter().map(block).collect() } else { Vec::new() } })
}

/// The panel's parts; once it closed, empty ones that take its text off the shell.
pub(crate) fn parts<D: Platform>(session: &Session<D>) -> Vec<(&'static str, Value)> {
    let s = &session.shell;
    if s.chat.open {
        return vec![("assistant", panel(s)), ("chat", json!({ "rows": s.chat.rows })), ("answer", answer(s))];
    }
    if !session.sent.contains_key("assistant") {
        return Vec::new();
    }
    vec![("assistant", json!({ "open": false })), ("chat", json!({ "rows": [] })), ("answer", answer(s))]
}

fn answers_with<D: Platform>(s: &Shell<D>) -> (Provider, &'static str) {
    let chosen = settings::provider(&s.core.disk);
    let provider = if chosen.is_api() { chosen } else { Provider::ClaudeApi };
    (provider, settings::models(provider).get(settings::model(&s.core.disk, provider)).map_or("", |(_, name)| name))
}

fn panel<D: Platform>(s: &Shell<D>) -> Value {
    let close = act("Close Assistant", "close", "close");
    let (Some(view), Some(talk)) = (&s.chat.view, &s.chat.talk) else {
        return json!({ "open": true, "title": "Assistant", "close": close, "closed": s.no_chat() });
    };
    let on = |pane: Pane| s.chat.pane == Some(pane);
    let opens = |label: &str, glyph: &str, pane: Pane| {
        let mut act = button(label, glyph, does("pane", json!({ "id": pane.id() })));
        act["on"] = json!(on(pane));
        act
    };
    let when = |on: bool, act: Value| on.then_some(act);
    let titled = talk.chat().and_then(|id| s.chat_titled(id));
    let first = view.rows.iter().find(|r| r.role == Role::You).map(|r| r.text.as_str());
    let ready = view.can_cancel || view.can_send && !s.chat.question.trim().is_empty();
    let send = if view.can_cancel { act("Stop", "square", "stop") } else { act("Send", "arrow-up", "send") };
    let empty = view.rows.is_empty().then(|| {
        let pills = commands::BUILT_IN.iter().enumerate().map(|(ix, (name, _))| json!({ "label": name, "call": does("command", json!({ "ix": ix })) }));
        json!({ "text": "Ask about the page or anything. Type / for a command.", "pills": pills.collect::<Vec<_>>(), "sent": SENT })
    });
    let last = [
        when(first.is_some(), act("Retry", "reload", "retry")),
        when(first.is_some(), act("Edit Question", "pencil", "edit")),
        when(view.rows.last().is_some_and(copies) && s.model.active.is_some(), act("Insert into Page", "file-down", "insert")),
    ];
    let chip =
        |(ix, name): (usize, &String)| json!({ "label": name, "remove": button(&format!("Remove {name}"), "close", does("remove", json!({ "ix": ix }))) });
    let attach = [
        Some(act("Attach Page", "file-text", "attachPage")),
        Some(opens("Attach Tab", "app-window", Pane::Tabs)),
        Some(opens("Attach Note", "pencil", Pane::Notes)),
        when(s.history_offered(talk.profile()), act(browser_core::ai_features::ADD_HISTORY, "history", "history")),
        when(AiFeature::Browse.on(&s.core.disk, talk.profile()) && view.can_send, act(browse::BUTTON, "globe", "browse")),
    ];
    let model = answers_with(s).1;
    json!({
        "open": true,
        "title": bounded_title(&heading(titled.as_deref(), first)),
        "head": [opens("Saved Chats", "history", Pane::Chats), act("New Chat", "square-pen", "new")],
        "close": close,
        "empty": empty,
        "last": if view.can_cancel { Vec::new() } else { last.into_iter().flatten().collect() },
        "chips": view.chips.iter().enumerate().map(chip).collect::<Vec<_>>(),
        "willSend": (!view.will_send.is_empty()).then(|| will_send_line(&view.will_send, view.will_send_bytes)),
        "question": { "text": s.chat.question, "placed": s.chat.placed, "typing": s.chat.typing, "hint": "Ask anything, or type / for commands", "call": does("text", json!({})) },
        "voice": s.voice_part(std::time::Instant::now()),
        "send": send,
        "ready": ready,
        "attach": attach.into_iter().flatten().collect::<Vec<_>>(),
        "model": { "name": model, "label": format!("Model: {model}"), "on": on(Pane::Model), "call": does("pane", json!({ "id": Pane::Model.id() })) },
        "notice": view.notice.as_ref().map(|text| json!({
            "text": in_sections(text), "act": text.ends_with(NOT_CONNECTED).then(|| json!({ "label": "Open Settings", "opens": "settings:ai" })),
        })),
        "commands": if view.can_send { slash(s) } else { Value::Null },
        "pane": s.chat.pane.map(|p| pane(s, p, talk)),
    })
}

/// The commands that match a question which starts with `/`.
fn slash<D: Platform>(s: &Shell<D>) -> Value {
    let typed = &s.chat.question;
    if !typed.trim_start().starts_with('/') {
        return Value::Null;
    }
    let all = s.chat_commands();
    let found = commands::slash_menu(typed, &all);
    let none = found.is_empty() && commands::slash(typed, &all).is_none();
    let row = |ix: usize| json!({ "label": format!("/{}", all[ix].0), "detail": all[ix].1, "call": does("slash", json!({ "ix": ix })) });
    json!({ "rows": found.into_iter().map(row).collect::<Vec<_>>(), "empty": none.then_some("No command matches.") })
}

fn pane<D: Platform>(s: &Shell<D>, pane: Pane, talk: &Talk) -> Value {
    let mut empty = None;
    let mut more = json!({});
    let rows: Vec<Value> = match pane {
        Pane::Tabs => {
            empty = Some("No other tab here can be added.");
            let tabs = s.model.assistant_tabs(&s.core, |key, _| s.tab_url(key)).into_iter();
            tabs.map(|t| {
                let call = does("attachTab", json!({ "tab": tab_name(t.key) }));
                json!({ "label": t.title, "detail": (!t.awake).then_some("Asleep; open it to add it"), "call": t.awake.then_some(call) })
            })
            .collect()
        }
        Pane::Notes => {
            empty = Some(browser_core::notes::EMPTY);
            let notes = s.core.disk.notes(talk.profile()).unwrap_or_default().into_iter();
            notes.map(|n| json!({ "label": browser_core::notes::title(&n), "call": does("attachNote", json!({ "id": n.id })) })).collect()
        }
        Pane::Model => {
            let (provider, _) = answers_with(s);
            let to = |act: &str, fields: Value| crate::settings_pages::rows::call(act, fields);
            let providers = Provider::offered()
                .filter(|p| p.is_api())
                .map(|p| json!({ "label": p.name(), "chosen": p == provider, "call": to("aiProvider", json!({ "key": p.key() })) }));
            let chosen = settings::model(&s.core.disk, provider);
            let models = settings::models(provider).iter().enumerate().map(
                |(ix, (_, name))| json!({ "label": name, "chosen": ix == chosen, "call": to("aiModel", json!({ "provider": provider.key(), "ix": ix })) }),
            );
            more["choices"] = json!([providers.collect::<Vec<_>>(), models.collect::<Vec<_>>()]);
            Vec::new()
        }
        Pane::Chats => {
            let kept = s.core.disk.chat_titles(talk.profile()).unwrap_or_default();
            empty = Some(if kept.is_empty() { "No saved chats yet. A chat is saved once it has an answer." } else { "No chats match." });
            if !kept.is_empty() {
                more["search"] = json!({ "hint": "Search chats", "text": s.chat.search, "call": does("chatsText", json!({})) });
            }
            more["rename"] = json!(s.chat.rename.as_ref().map(|r| json!({
                "id": r.id, "title": "Rename Chat", "label": "Title", "text": r.title, "error": r.error, "call": does("renameChat", json!({ "id": r.id })),
            })));
            let now = browser_core::now();
            let row = |c: &store::ChatTitle| {
                json!({
                    "label": c.title, "detail": browser_core::library::ago(&s.core.disk, c.updated, now), "chosen": talk.chat() == Some(c.id),
                    "call": does("chat", json!({ "id": c.id })),
                    "acts": [
                        button(&format!("Rename {}", c.title), "pencil", does("rename", json!({ "id": c.id }))),
                        button(&format!("Delete {}", c.title), "trash", does("deleteChat", json!({ "id": c.id }))),
                    ],
                })
            };
            find_chats(&kept, &s.chat.search).into_iter().map(row).collect()
        }
    };
    more["id"] = json!(pane.id());
    more["empty"] = json!(empty.filter(|_| rows.is_empty()));
    more["rows"] = json!(rows);
    more
}

/// The menu's way into the panel, where the page in front may be asked about.
pub(crate) fn offered<D: Platform>(s: &Shell<D>) -> Option<Value> {
    let url = s.active_url();
    let page = Some(url.as_str()).filter(|u| !u.is_empty());
    s.model.assistant_offered(&s.core, page).then(|| act("Ask Assistant", "sparkles", "open"))
}

/// The tab overview's Group with Assistant and Tidy Tab Titles.
pub(crate) fn tab_acts<D: Platform>(s: &Shell<D>) -> [Option<Value>; 2] {
    let group = browser_core::sidebar::cleanable(&s.model) && s.model.assistant_offered(&s.core, None);
    [
        group.then(|| act("Group with Assistant", "sparkles", "group")),
        browser_core::sidebar::tidy_offered(&s.model, &s.core).then(|| act(AiFeature::TidyTitles.label(), "pencil", "tidy")),
    ]
}
