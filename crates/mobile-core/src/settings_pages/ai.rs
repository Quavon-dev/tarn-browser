// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The assistant of the profile shown: off until turned on, with its provider, what it sends, the
//! commands and the chats. An API key goes from its field to the device's key store and never
//! reaches a page, a call or an answer here; the pages only say whether there is one (S3).

use std::collections::BTreeMap;

use browser_core::ai_features::AiFeature;
use browser_core::assistant::commands::{self, CommandDraft, PLACEHOLDERS};
use browser_core::assistant::settings::{self, Provider};
use browser_core::assistant::{ABOUT, NOT_HERE, SENT};
use browser_core::settings_layout::{Fold, Opens, Pane};
use serde_json::{Value, json};
use store::Id;

use super::rows::{act, acts, block, call, choice, field, form, item, option, saves, says, sends, small, switch, with};
use super::{Ctx, Open, asks, back, fold_row, forget, index, text};
use crate::clock::Change;
use crate::data::Platform;
use crate::device::Device;
use crate::session::{Out, Session};
use crate::shell::Shell;

const KEY_STORE: &str = if cfg!(target_os = "ios") { "the Keychain on this device" } else { "the Android Keystore" };
const OLLAMA_GAP: &str = if cfg!(target_os = "ios") {
    "Ollama does not run on iOS."
} else {
    "Android sends assistant requests over HTTPS only, and Ollama answers over plain HTTP."
};
pub(super) const COMMAND: &str = "command";

/// Whether each API's key is in the device's key store, by its account, once looked up.
#[derive(Default)]
pub(super) struct Kept {
    keys: BTreeMap<&'static str, Result<bool, String>>,
}

/// The saved profile shown, `None` where the assistant never runs.
fn profile<D: Platform>(s: &Shell<D>) -> Option<Id> {
    let (_, id) = s.model.profile()?;
    crate::state::offered(s, Opens::Pane(Pane::Ai)).then_some(id)
}

/// The profile shown while its assistant is on.
pub(super) fn on<D: Platform>(s: &Shell<D>) -> Option<Id> {
    profile(s).filter(|id| enabled(s, *id))
}

fn enabled<D: Platform>(s: &Shell<D>, profile: Id) -> bool {
    s.core.disk.profile(profile).is_ok_and(|p| p.ai_enabled)
}

/// As `on`, for the profile the page `open` belongs to, which may no longer be the one shown.
fn on_page<D: Platform>(s: &Shell<D>, open: &Open) -> Option<Id> {
    if open.profile == s.model.profile() { on(s) } else { open.saved_profile().filter(|id| enabled(s, *id)) }
}

pub(super) fn exists<D: Platform>(s: &Shell<D>, profile: Id, id: &str) -> bool {
    s.core.disk.ai_commands(profile).is_ok_and(|all| all.iter().any(|c| c.id.to_string() == id))
}

fn not_here() -> Vec<Value> {
    vec![block("", "", vec![says("notHere", "muted", NOT_HERE)])]
}

fn apis() -> impl Iterator<Item = (Provider, &'static str)> {
    Provider::offered().filter_map(|p| Some((p, p.key_account()?)))
}

pub(super) fn page<D: Platform>(c: &Ctx<D>) -> Vec<Value> {
    let s = c.s;
    let store = &s.core.disk;
    let Some(profile) = profile(s) else { return not_here() };
    let on = on(s).is_some();
    let mut blocks = vec![block("", "", vec![switch("ai", "Use the assistant in this profile", ABOUT, on, |on| call("ai", json!({ "on": on })))])];
    if on {
        let chosen = settings::provider(store);
        let options = apis().map(|(p, _)| option(p.name(), p == chosen, call("aiProvider", json!({ "key": p.key() })))).collect();
        let provider = vec![choice("provider", "Provider", "Who answers your questions.", options)];
        blocks.push(block("", &format!("Ollama: unavailable. {OLLAMA_GAP}"), provider));
        let api = if chosen.is_api() { chosen } else { Provider::ClaudeApi };
        blocks.push(block("", api.api_about().unwrap_or_default(), key(s, api)));
        let now = settings::model(store, api);
        let models = settings::models(api).iter().enumerate();
        let models = models.map(|(ix, (_, name))| option(name, ix == now, call("aiModel", json!({ "provider": api.key(), "ix": ix })))).collect();
        blocks.push(block("", "", vec![choice("model", "Model", "", models)]));
        blocks.push(block("What is sent", "", vec![says("sent", "muted", SENT)]));
        let features = AiFeature::ALL.into_iter().filter(|feature| !feature.needs_calendar()).map(|feature| {
            let turn = |on| call("aiFeature", json!({ "key": feature.key(), "on": on }));
            switch(&format!("feature:{}", feature.key()), feature.label(), feature.detail(), store.ai_feature(profile, feature.key()), turn)
        });
        blocks.push(block("Features", "Each sends more than your question; off until you turn it on.", features.collect()));
    }
    let more = [(Fold::Commands, None), (Fold::Chats, Some(saved_chats(chats_kept(s, profile), "No saved chats", "saved chat")))];
    let more = more.into_iter().filter_map(|(fold, value)| Some(fold_row(fold, super::fold_page(s, fold)?, value)));
    blocks.push(block("More", "", more.collect()));
    blocks
}

/// The key of `api`: whether there is one, and the field the host empties into the key store.
fn key<D: Platform>(s: &Shell<D>, api: Provider) -> Vec<Value> {
    let account = api.key_account().unwrap_or_default();
    let known = s.settings.ai.keys.get(account);
    let (tone, status) = match known {
        None => ("muted", "Checking…".to_owned()),
        Some(Ok(true)) => ("info", format!("Connected · key kept in {KEY_STORE}")),
        Some(Ok(false)) => ("muted", format!("Not connected · a key you enter is kept in {KEY_STORE} only")),
        Some(Err(why)) => ("warning", format!("{KEY_STORE} is not available: {why}")),
    };
    let secret = with(field("key", "API key", "", ""), json!({ "secret": true }));
    let keeps = |label: &str, more: Value| with(act(label, call("keyChanged", json!({}))), with(json!({ "account": account }), more));
    let connect = keeps("Connect", json!({ "keeps": "key", "main": true }));
    let disconnect = keeps("Disconnect", json!({ "enabled": known != Some(&Ok(false)) }));
    vec![says("keyStatus", tone, &status), form(&format!("key:{account}"), "", "", vec![secret], vec![disconnect, connect])]
}

fn chats_kept<D: Platform>(s: &Shell<D>, profile: Id) -> usize {
    s.core.disk.chat_titles(profile).map(|t| t.len()).unwrap_or_default()
}

fn saved_chats(count: usize, none: &str, one: &str) -> String {
    match count {
        0 => none.to_owned(),
        1 => format!("1 {one}"),
        n => format!("{n} {one}s"),
    }
}

pub(super) fn chats<D: Platform>(c: &Ctx<D>) -> Vec<Value> {
    let Some(profile) = profile(c.s) else { return not_here() };
    let count = chats_kept(c.s, profile);
    let delete = with(act("Delete All Chats", call("deleteChats", json!({}))), json!({ "danger": true }));
    let row = item("chats", "Saved chats", &saved_chats(count, "None yet", "chat"), if count > 0 { vec![delete] } else { Vec::new() });
    vec![block("", "A chat is saved in this profile once it has an answer.", vec![row])]
}

pub(super) fn commands<D: Platform>(c: &Ctx<D>) -> Vec<Value> {
    let Some(profile) = on(c.s) else { return not_here() };
    let custom = c.s.core.disk.ai_commands(profile).unwrap_or_default();
    let (listed, total) = (commands::names(&custom).len(), commands::all(&custom).len());
    let shown = if total > listed {
        format!("A selection's menu lists the first {listed}; the chat's / list runs every one.")
    } else {
        "In a selection's menu, and in the chat when you type /.".to_owned()
    };
    let built_in = commands::BUILT_IN.iter().map(|(name, template)| item(&format!("builtIn:{name}"), name, template, Vec::new()));
    let mut own: Vec<Value> = custom
        .iter()
        .map(|c| {
            let edit = json!({ "glyph": "pencil", "label": format!("Edit {}", c.name), "opens": format!("command:{}", c.id) });
            let delete = small("trash", format!("Delete {}", c.name), call("deleteCommand", json!({ "id": c.id })));
            item(&format!("command:{}", c.id), &c.name, &c.template, vec![edit, delete])
        })
        .collect();
    if own.is_empty() {
        own.push(says("none", "muted", "No commands of your own yet."));
    }
    own.push(acts("add", "", "", vec![json!({ "label": "Add Command", "opens": "command:new", "main": true })]));
    vec![block("", &shown, built_in.collect()), block("Your commands", "", own)]
}

pub(super) fn command_title(id: &str) -> String {
    if id == "new" { "New Command" } else { "Edit Command" }.to_owned()
}

/// The form of the command `id`, or of a new one.
pub(super) fn command<D: Platform>(c: &Ctx<D>, id: &str) -> Vec<Value> {
    let Some(profile) = on_page(c.s, c.open) else { return not_here() };
    let stored = id.parse::<Id>().ok().and_then(|id| c.s.core.disk.ai_commands(profile).ok()?.into_iter().find(|c| c.id == id));
    if stored.is_none() && id != "new" {
        return Vec::new();
    }
    let new = stored.is_none();
    let (name, template) = stored.map(|c| (c.name, c.template)).unwrap_or_default();
    let typed = |key: &str, stored: String| c.open.draft(COMMAND, key).map_or(stored, str::to_owned);
    let fields =
        vec![field("name", "Name", &typed("name", name), ""), with(field("template", "Template", &typed("template", template), ""), json!({ "lines": true }))];
    let save = call("saveCommand", json!({ "id": id }));
    let save = if new { sends("Save", save) } else { saves(COMMAND, "Save", save) };
    vec![block("", PLACEHOLDERS, vec![form(COMMAND, "", "", fields, vec![save])])]
}

/// Looks up off the shell's thread which keys there are.
pub(super) fn opened<D: Platform>(s: &mut Shell<D>) {
    if on(s).is_none() {
        return;
    }
    s.off_thread(move || {
        let found =
            apis().map(|(_, account)| (account, ai::secrets::load_token(D::Device::secrets(), account).map(|key| key.is_some()).map_err(|e| e.to_string())));
        let found = found.collect();
        move |s: &mut Shell<D>| s.settings.ai.keys = found
    });
}

pub(super) fn question<D: Platform>(s: &Shell<D>, name: &str, args: &Value) -> Option<Value> {
    Some(match name {
        "deleteChats" => asks("Delete all chats?", "Every saved chat of this profile is removed. This cannot be undone.", "Delete All Chats"),
        "deleteCommand" => {
            let command = s.core.disk.ai_commands(on(s)?).ok()?.into_iter().find(|c| args["id"] == c.id)?;
            asks(format!("Delete {}?", command.name), "The command is removed from this profile.", "Delete")
        }
        _ => return None,
    })
}

pub(super) fn run<D: Platform>(session: &mut Session<D>, page: &str, name: &str, args: &Value) -> Option<Out> {
    let draft = |key: &str| session.settings.as_ref().and_then(|open| open.draft(COMMAND, key)).map(str::to_owned);
    let (typed_name, typed_template) = (draft("name"), draft("template"));
    let s = &mut session.shell;
    let turned = args["on"] == true;
    let out = Out::of(Change::Data);
    let failed = |e: store::Error| e.to_string();
    let done = match name {
        "ai" => {
            let profile = profile(s)?;
            let saved = s.core.disk.set_profile_ai(profile, turned).map_err(failed);
            if turned {
                opened(s);
            } else {
                s.assistant_pages.clear();
                s.peek_summary = None;
                s.forget_chat_of(profile);
            }
            saved
        }
        "aiProvider" => {
            on(s)?;
            let (provider, _) = apis().find(|(p, _)| p.key() == text(args, "key"))?;
            settings::set_provider(&s.core.disk, provider);
            Ok(())
        }
        "aiModel" => {
            on(s)?;
            let (provider, _) = apis().find(|(p, _)| p.key() == text(args, "provider"))?;
            settings::set_model(&s.core.disk, provider, index(args, "ix"));
            Ok(())
        }
        "aiFeature" => {
            let feature = AiFeature::ALL.into_iter().find(|f| f.key() == text(args, "key"))?;
            feature.set(&s.core.disk, on(s)?, turned);
            Ok(())
        }
        "keyChanged" => {
            opened(s);
            match args["failed"].as_str() {
                Some(why) => Err(why.chars().take(200).collect()),
                None => Ok(()),
            }
        }
        "saveCommand" => {
            let profile = match &session.settings {
                Some(open) => on_page(s, open),
                None => on(s),
            }?;
            let custom = s.core.disk.ai_commands(profile).unwrap_or_default();
            let was = text(args, "id").parse::<Id>().ok();
            let stored = custom.iter().find(|c| Some(c.id) == was);
            let name = typed_name.or_else(|| stored.map(|c| c.name.clone())).unwrap_or_default();
            let template = typed_template.or_else(|| stored.map(|c| c.template.clone())).unwrap_or_default();
            let saved = CommandDraft { was, name, template }.save(&s.core.disk, profile, &custom);
            if saved.is_ok() {
                forget(session, COMMAND);
                return Some(back(out));
            }
            saved
        }
        "deleteCommand" => s.core.disk.delete_ai_command(on(s)?, args["id"].as_i64()?).map_err(failed),
        "deleteChats" => {
            let profile = profile(s)?;
            s.forget_chat_of(profile);
            s.core.disk.delete_chats(profile).map_err(|e| format!("Could not delete the chats: {e}."))
        }
        _ => return None,
    };
    s.settings.report(page, done, "");
    Some(out)
}
