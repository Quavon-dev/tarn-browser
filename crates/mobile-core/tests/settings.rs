// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The pages of Settings: every row works, says what is so afterwards, and asks before it deletes.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use mobile_core::data::Memory;
use mobile_core::session::Session;
use serde_json::{Value, json};

const PAGES: [&str; 27] = [
    "ai",
    "chats",
    "commands",
    "extensions",
    "access",
    "sync",
    "general",
    "profile",
    "profile:1",
    "spaces",
    "space:1",
    "space:new",
    "appearance",
    "effects",
    "window",
    "motion",
    "privacy",
    "blocking",
    "sites",
    "connections",
    "tabs",
    "search",
    "developer",
    "notes",
    "note:new",
    "snippets",
    "snippet:new",
];
const KINDS: [&str; 14] = ["switch", "choice", "open", "item", "acts", "text", "form", "swatches", "icons", "themes", "colors", "shield", "week", "question"];

fn open() -> (tempfile::TempDir, Session<Memory>) {
    browser_core::theme_library::set_system_glass(true);
    let dir = tempfile::tempdir().unwrap();
    let mut session = Session::open(dir.path(), Arc::new(|| {}));
    call(&mut session, &json!({ "do": "size", "width": 411.0, "height": 891.0 }));
    session.all();
    (dir, session)
}

fn call(session: &mut Session<Memory>, call: &Value) -> Value {
    session.call(&call.to_string())
}

fn show(session: &mut Session<Memory>, id: &str) -> Value {
    call(session, &json!({ "do": "settingsPage", "id": id }));
    page(session)
}

fn page(session: &mut Session<Memory>) -> Value {
    let page = session.all()["parts"]["settingsPage"].clone();
    let mut keys = BTreeSet::new();
    for row in page["blocks"].as_array().into_iter().flatten().flat_map(|b| b["rows"].as_array().unwrap()) {
        assert!(keys.insert(row["key"].as_str().unwrap()), "{} has {} twice", page["id"], row["key"]);
    }
    page
}

fn rows(page: &Value) -> Vec<Value> {
    page["blocks"].as_array().unwrap().iter().flat_map(|b| b["rows"].as_array().unwrap().clone()).collect()
}

fn row(page: &Value, key: &str) -> Value {
    rows(page).into_iter().find(|r| r["key"] == key).unwrap_or_else(|| panic!("no row {key} in {page:#}"))
}

fn act(row: &Value, label: &str) -> Value {
    let acts = row["acts"].as_array().unwrap();
    acts.iter().find(|a| a["label"] == label).unwrap_or_else(|| panic!("no act {label} in {row:#}"))["call"].clone()
}

fn confirmed(call: &Value) -> Value {
    let mut call = call.clone();
    call["confirmed"] = json!(true);
    call
}

fn setting(act: &str, args: Value) -> Value {
    let mut call = json!({ "do": "setting", "act": act });
    call.as_object_mut().unwrap().extend(args.as_object().unwrap().clone());
    call
}

fn golden(name: &str, shown: &Value) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/state").join(format!("{name}.json"));
    if std::env::var_os("TARN_WRITE_STATE").is_some() {
        std::fs::write(&path, format!("{shown:#}\n")).unwrap();
    }
    let kept: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(*shown, kept, "{}", path.display());
}

#[test]
fn the_rows_a_shell_decodes() {
    let (_dir, mut session) = open();
    for id in ["tabs", "privacy", "space:new"] {
        let shown = show(&mut session, id);
        golden(&format!("settings-{}", id.replace(':', "-")), &shown);
    }
}

#[test]
fn every_page_has_a_title_and_rows_a_shell_can_draw() {
    let (_dir, mut session) = open();
    for id in PAGES.into_iter().chain(["about", "licences", "licence:0"]) {
        let shown = show(&mut session, id);
        assert!(shown["title"].as_str().is_some_and(|t| !t.is_empty()), "{id}");
        assert!(!rows(&shown).is_empty(), "{id}");
        for row in rows(&shown) {
            assert!(KINDS.contains(&row["kind"].as_str().unwrap()), "{row:#}");
        }
    }
    assert_eq!(rows(&show(&mut session, "nonsense")), Vec::<Value>::new());
    call(&mut session, &json!({ "do": "settingsPage", "id": null }));
    assert_eq!(page(&mut session), Value::Null, "a closed page leaves the state");
}

#[test]
fn every_page_a_row_opens_exists() {
    let (_dir, mut session) = open();
    let mut waiting: Vec<String> = PAGES.map(str::to_owned).into();
    let mut seen = BTreeSet::new();
    while let Some(id) = waiting.pop() {
        if id.starts_with("licence:") || !seen.insert(id.clone()) {
            continue;
        }
        let shown = show(&mut session, &id);
        assert!(!rows(&shown).is_empty(), "{id}");
        for row in rows(&shown) {
            waiting.extend(row["opens"].as_str().map(str::to_owned));
            waiting.extend(row["acts"].as_array().into_iter().flatten().filter_map(|a| a["opens"].as_str().map(str::to_owned)));
        }
    }
}

#[test]
fn every_switch_turns_and_turns_back() {
    let (_dir, mut session) = open();
    for id in PAGES {
        for switch in rows(&show(&mut session, id)).into_iter().filter(|r| r["kind"] == "switch") {
            let key = switch["key"].as_str().unwrap();
            for _ in 0..2 {
                let before = row(&page(&mut session), key);
                let answer = call(&mut session, &before["call"]);
                assert_eq!(answer["result"], Value::Null, "{id} {key}");
                assert_ne!(row(&page(&mut session), key)["on"], before["on"], "{id} {key}");
            }
            assert_eq!(row(&page(&mut session), key)["on"], switch["on"], "{id} {key}");
        }
    }
}

#[test]
fn every_option_is_chosen_once_pressed() {
    let (_dir, mut session) = open();
    for id in PAGES.into_iter().filter(|id| !id.starts_with("space:")) {
        for choice in rows(&show(&mut session, id)).into_iter().filter(|r| ["choice", "swatches"].contains(&r["kind"].as_str().unwrap())) {
            let key = choice["key"].as_str().unwrap();
            for (ix, option) in choice["options"].as_array().unwrap().iter().enumerate() {
                let now = show(&mut session, id);
                let press = row(&now, key)["options"][ix]["call"].clone();
                call(&mut session, &confirmed(&press));
                let now = row(&page(&mut session), key);
                let chosen: Vec<usize> = now["options"].as_array().unwrap().iter().enumerate().filter(|(_, o)| o["chosen"] == true).map(|(ix, _)| ix).collect();
                assert_eq!(chosen, [ix], "{id} {key} {}", option["label"]);
            }
        }
    }
}

#[test]
fn settings_are_there_after_a_restart() {
    let (dir, mut session) = open();
    let tabs = show(&mut session, "tabs");
    call(&mut session, &row(&tabs, "archive")["options"][1]["call"]);
    let look = show(&mut session, "appearance");
    call(&mut session, &row(&look, "glass")["call"]);
    drop(session);
    let mut session = Session::<Memory>::open(dir.path(), Arc::new(|| {}));
    assert_eq!(row(&show(&mut session, "tabs"), "archive")["options"][1]["chosen"], true);
    assert_eq!(row(&show(&mut session, "appearance"), "glass")["on"], false);
}

#[test]
fn liquid_glass_is_on_until_turned_off_and_keeps_its_kind() {
    let (_dir, mut session) = open();
    let glass = |page: &Value| rows(page).into_iter().find(|r| r["label"] == "Glass");
    let first = show(&mut session, "appearance");
    assert_eq!(row(&first, "glass")["on"], true);
    call(&mut session, &glass(&first).unwrap()["options"][1]["call"]);
    let on = row(&page(&mut session), "glass");
    call(&mut session, &on["call"]);
    let off = page(&mut session);
    assert_eq!(row(&off, "glass")["on"], false);
    let order = |page: &Value| rows(page).iter().map(|r| r["key"].clone()).collect::<Vec<_>>();
    assert_eq!(order(&off), order(&first), "turning it off moves nothing");
    call(&mut session, &row(&off, "glass")["call"]);
    assert_eq!(glass(&page(&mut session)).unwrap()["options"][1]["chosen"], true);
}

#[test]
fn lockdown_and_clearing_data_run_only_once_confirmed() {
    let (_dir, mut session) = open();
    let shown = show(&mut session, "privacy");
    let levels = row(&shown, "level");
    let lockdown = levels["options"][2]["call"].clone();
    assert!(call(&mut session, &lockdown)["result"]["confirm"]["danger"] == true);
    assert_eq!(row(&page(&mut session), "level")["options"][2]["chosen"], false);
    call(&mut session, &confirmed(&lockdown));
    assert_eq!(row(&page(&mut session), "level")["options"][2]["chosen"], true);

    call(&mut session, &json!({ "do": "open", "text": "https://a.test/" }));
    let clear = row(&page(&mut session), "clear")["call"].clone();
    let asked = call(&mut session, &clear);
    assert_eq!((&asked["result"]["confirm"]["act"], &asked["effects"]), (&json!("Clear"), &json!([])));
}

#[test]
fn a_space_is_made_edited_and_deleted() {
    let (_dir, mut session) = open();
    show(&mut session, "space:new");
    call(&mut session, &json!({ "do": "settingsDraft", "key": "space", "name": "name", "text": " " }));
    assert_eq!(row(&page(&mut session), "save")["acts"][0]["enabled"], false);
    call(&mut session, &json!({ "do": "settingsDraft", "key": "space", "name": "name", "text": "Work" }));
    let icons = row(&page(&mut session), "icon");
    call(&mut session, &icons["options"][1]["call"]);
    let ready = row(&page(&mut session), "save");
    assert_eq!(ready["acts"][0]["enabled"], true);
    let before = session.shell.model.spaces.len();
    let made = call(&mut session, &ready["acts"][0]["call"]);
    assert_eq!(session.shell.model.spaces.len(), before + 1);
    assert!(made["effects"].as_array().unwrap().contains(&json!({ "do": "show", "screen": "page" })));

    let ix = session.shell.model.spaces.iter().position(|s| s.space.name == "Work").unwrap();
    let id = space_page(&mut session, "Work");
    show(&mut session, &id);
    call(&mut session, &json!({ "do": "settingsDraft", "key": "space", "name": "name", "text": "Office" }));
    let save = act(&row(&page(&mut session), "save"), "Save");
    assert_eq!(call(&mut session, &save)["result"], json!({ "back": true }));
    assert_eq!(session.shell.model.spaces[ix].space.name, "Office");

    let delete = act(&row(&show(&mut session, &id), "save"), "Delete Space…");
    assert_eq!(call(&mut session, &delete)["result"]["confirm"]["act"], "Delete");
    assert_eq!(session.shell.model.spaces.len(), before + 1, "asked first");
    assert_eq!(call(&mut session, &confirmed(&delete))["result"], json!({ "back": true }));
    assert_eq!(session.shell.model.spaces.len(), before);
}

#[test]
fn every_field_of_a_space_types_into_the_same_draft() {
    let (_dir, mut session) = open();
    for (id, picks) in [("space:1", [("color", "#")].as_slice()), ("space:new", &[("profile", "new"), ("color", "#")])] {
        show(&mut session, id);
        for (name, text) in picks {
            typed(&mut session, "space", name, text);
        }
        let shown = page(&mut session);
        let forms: Vec<Value> = rows(&shown).into_iter().filter(|r| r["kind"] == "form").collect();
        assert_eq!(forms.len(), picks.len() + 1, "{id}");
        for form in &forms {
            typed(&mut session, form["draft"].as_str().unwrap(), form["fields"][0]["name"].as_str().unwrap(), "#112233");
        }
        let kept = page(&mut session);
        for form in forms {
            assert_eq!(row(&kept, form["key"].as_str().unwrap())["fields"][0]["value"], "#112233", "{id}");
        }
    }
}

#[test]
fn a_profile_is_deleted_only_once_confirmed() {
    let (_dir, mut session) = open();
    show(&mut session, "space:new");
    for (name, text) in [("profile", "new"), ("profileName", "Work"), ("name", "Work")] {
        call(&mut session, &json!({ "do": "settingsDraft", "key": "space", "name": name, "text": text }));
    }
    let save = act(&row(&page(&mut session), "save"), "Create Space");
    call(&mut session, &save);
    let count = |session: &Session<Memory>| session.shell.profiles().len();
    let id = session.shell.profiles().iter().find(|p| p.name == "Work").unwrap().id;
    let profiles = count(&session);
    let delete = act(&row(&show(&mut session, &format!("profile:{id}")), "save"), "Delete Profile…");
    assert_eq!(call(&mut session, &delete)["result"]["confirm"]["danger"], true);
    assert_eq!(count(&session), profiles);
    call(&mut session, &confirmed(&delete));
    assert_eq!(count(&session), profiles - 1);
}

#[test]
fn a_snapshot_is_saved_restored_and_deleted() {
    let (_dir, mut session) = open();
    call(&mut session, &json!({ "do": "open", "text": "https://a.test/" }));
    show(&mut session, "spaces");
    call(&mut session, &json!({ "do": "settingsDraft", "key": "snapshot", "name": "name", "text": "Friday" }));
    let save = act(&row(&page(&mut session), "snapshot"), "Save Snapshot of This Space");
    call(&mut session, &save);
    let shown = page(&mut session);
    assert_eq!(row(&shown, "snapshot")["fields"][0]["value"], "");
    let saved = rows(&shown).into_iter().find(|r| r["label"] == "Friday").unwrap();
    let spaces = session.shell.model.spaces.len();
    call(&mut session, &act(&saved, "Restore"));
    assert_eq!(session.shell.model.spaces.len(), spaces + 1);
    let id = session.shell.model.spaces[0].space.id;
    call(&mut session, &json!({ "do": "setting", "act": "hideSpace", "id": id, "on": true }));
    let values: Vec<_> = rows(&page(&mut session)).iter().filter_map(|r| r["value"].as_str().map(str::to_owned)).collect();
    assert_eq!(values, ["Hidden", "In use"]);
    let delete = act(&saved, "Delete Snapshot");
    assert_eq!(call(&mut session, &delete)["result"]["confirm"]["act"], "Delete");
    assert_eq!(session.shell.snapshots().len(), 1);
    call(&mut session, &confirmed(&delete));
    assert_eq!(session.shell.snapshots().len(), 0);
}

#[test]
fn a_theme_is_copied_coloured_shared_and_removed() {
    let (_dir, mut session) = open();
    let shown = show(&mut session, "appearance");
    call(&mut session, &act(&row(&shown, "make"), "Edit Colours"));
    let colors = row(&page(&mut session), "colors");
    let field = &colors["fields"][0];
    let mut set = field["call"].clone();
    set["text"] = json!("not a colour");
    call(&mut session, &set);
    assert_eq!(page(&mut session)["message"]["tone"], "warning");
    set["text"] = json!("#123456");
    call(&mut session, &set);
    let shown = page(&mut session);
    assert_eq!((&shown["message"], &row(&shown, "colors")["fields"][0]["value"]), (&Value::Null, &json!("#123456")));

    let shared = call(&mut session, &act(&row(&shown, "make"), "Save as File…"));
    let file = shared["effects"].as_array().unwrap().iter().find(|e| e["do"] == "shareFile").unwrap()["path"].as_str().unwrap().to_owned();
    assert!(std::fs::read_to_string(&file).unwrap().contains("#123456"));
    std::fs::remove_file(file).unwrap();

    let cards = row(&shown, "themes")["cards"].as_array().unwrap().len();
    let remove = act(&row(&shown, "details"), "Remove…");
    assert_eq!(call(&mut session, &remove)["result"]["confirm"]["act"], "Remove");
    assert_eq!(row(&page(&mut session), "themes")["cards"].as_array().unwrap().len(), cards);
    call(&mut session, &confirmed(&remove));
    assert_eq!(row(&page(&mut session), "themes")["cards"].as_array().unwrap().len(), cards - 1);
}

#[test]
fn a_theme_file_is_read_once_checked_and_only_from_the_cache_folder() {
    let (_dir, mut session) = open();
    let load = act(&row(&show(&mut session, "appearance"), "file"), "Theme…");
    let cards = |session: &mut Session<Memory>| row(&page(session), "themes")["cards"].as_array().unwrap().len();
    let before = cards(&mut session);
    let folder = tempfile::tempdir().unwrap();
    let mut pick = |path: &Path| {
        let mut call_ = load.clone();
        call_["path"] = json!(path);
        call_["name"] = json!("mine.css");
        call(&mut session, &call_);
        (page(&mut session)["message"]["tone"].clone(), cards(&mut session))
    };
    let outside = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    assert_eq!(pick(&outside), (json!("warning"), before));
    assert!(outside.exists());
    let path = folder.path().join("mine.css");
    for bad in [vec![b'a'; browser_core::theme::MAX_THEME_BYTES + 1], vec![0xff, 0xfe]] {
        std::fs::write(&path, bad).unwrap();
        assert_eq!(pick(&path), (json!("warning"), before));
        assert!(!path.exists(), "the copy goes whether or not it was a theme");
    }
    std::fs::write(&path, "@tarn-theme { name: \"Pale\"; author: \"T\"; version: \"1\"; scheme: dark; }\n:root { --tarn-accent: #f2e200; }").unwrap();
    assert_eq!(pick(&path), (json!("info"), before + 1));
    let colors = session.all()["parts"]["theme"]["colors"].clone();
    assert_eq!(colors["onAccent"], json!(format!("#{:08x}", browser_core::theme::Tokens::LIGHT.text)), "a pale accent takes a dark mark: {colors}");
}

#[test]
fn an_installed_backdrop_is_removed_only_once_confirmed() {
    let (_dir, mut session) = open();
    let koi = include_str!("../../../fuzz/seeds/backdrop_parse/creature-koi");
    browser_core::theme_library::add_backdrop(&session.shell.core.disk, koi, 1).unwrap();
    let shown = show(&mut session, "effects");
    let mine = rows(&shown).into_iter().find(|r| r["kind"] == "item").unwrap();
    let remove = act(&mine, "Remove…");
    assert_eq!(call(&mut session, &remove)["result"]["confirm"]["act"], "Remove");
    assert!(rows(&page(&mut session)).iter().any(|r| r["kind"] == "item"));
    call(&mut session, &confirmed(&remove));
    assert!(!rows(&page(&mut session)).iter().any(|r| r["kind"] == "item"));
}

#[test]
fn a_call_no_row_makes_changes_nothing() {
    let (_dir, mut session) = open();
    show(&mut session, "privacy");
    let before = session.all()["parts"].clone();
    for (act, args) in [
        ("switch", json!({ "key": "sync.on", "on": true })),
        ("set", json!({ "key": "ai.enabled", "on": true })),
        ("tabs", json!({ "key": "nonsense", "ix": 0 })),
        ("permission", json!({ "origin": "https://a.test", "kind": "camera", "to": "allow" })),
        ("theme", json!({ "id": "stored:99" })),
        ("backdrop", json!({ "choice": "backdrop:99" })),
        ("nonsense", json!({})),
    ] {
        call(&mut session, &setting(act, args));
        assert_eq!(session.all()["parts"], before, "{act}");
    }
}

#[test]
fn a_private_space_has_no_card_to_share_and_no_snapshots() {
    let (_dir, mut session) = open();
    call(&mut session, &json!({ "do": "private", "on": true }));
    let card = row(&show(&mut session, "profile"), "card");
    assert_eq!(card["acts"].as_array().unwrap().len(), 1);
    let shared = call(&mut session, &setting("shareCard", json!({})));
    assert!(!shared["effects"].as_array().unwrap().iter().any(|e| e["do"] == "shareFile"));
    assert!(!rows(&show(&mut session, "spaces")).iter().any(|r| r["key"] == "snapshot"));
}

#[test]
fn search_finds_rows_and_leads_only_to_pages_with_rows() {
    let (_dir, mut session) = open();
    let mut find = |text: &str| call(&mut session, &json!({ "do": "settingsSearch", "text": text }))["result"].as_array().unwrap().clone();
    assert_eq!(find("  "), Vec::<Value>::new());
    let hits: Vec<Value> =
        ["theme", "glass", "lockdown", "cookies", "tabs", "sync", "ai", "extension", "licence", "a", "e", "o"].into_iter().flat_map(&mut find).collect();
    assert!(find("glass").iter().any(|h| h["opens"] == "appearance"));
    for text in ["Shield", "protection", "Lockdown"] {
        assert!(find(text).iter().any(|h| h["opens"] == "privacy" && h["row"] == "level"), "{text}");
    }
    let pages: BTreeSet<String> = hits.iter().filter_map(|h| h["opens"].as_str().map(str::to_owned)).collect();
    assert!(pages.len() > 6, "{pages:?}");
    for id in pages {
        assert!(!rows(&show(&mut session, &id)).is_empty(), "{id}");
    }
}

#[test]
fn search_finds_every_row_by_its_name() {
    let (_dir, mut session) = open();
    for id in PAGES.into_iter().filter(|id| !["general", "profile", "spaces"].contains(id) && !id.contains(':')) {
        for row in rows(&show(&mut session, id)).into_iter().filter(|r| r["kind"] == "switch" || r["kind"] == "choice") {
            let found = call(&mut session, &json!({ "do": "settingsSearch", "text": row["label"] }))["result"].clone();
            assert!(
                found.as_array().unwrap().iter().any(|h| h["label"] == row["label"] && h["opens"] == id && h["row"] == row["key"]),
                "{id} {}",
                row["label"]
            );
        }
    }
}

/// Runs what the shell's threads left to do until `ready`.
fn until(session: &mut Session<Memory>, page_id: &str, ready: impl Fn(&Value) -> bool) -> Value {
    for _ in 0..600 {
        call(session, &json!({ "do": "wake" }));
        let shown = page(session);
        assert_eq!(shown["id"], page_id);
        if ready(&shown) {
            return shown;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    panic!("{page_id} never got there: {:#}", page(session));
}

fn has(page: &Value, key: &str) -> bool {
    rows(page).iter().any(|r| r["key"] == key)
}

const PASSPHRASE: &str = "correct horse battery";

#[test]
fn sync_is_off_until_a_folder_and_a_passphrase_start_it_and_nothing_shows_the_passphrase() {
    let (dir, mut session) = open();
    let shared = tempfile::tempdir().unwrap();
    let grant = shared.path().to_string_lossy().into_owned();
    let shown = show(&mut session, "sync");
    golden("settings-sync", &shown);
    let start = act(&row(&shown, "syncOn"), "Start New");
    let typed = |again: &str| {
        let mut start = start.clone();
        (start["passphrase"], start["again"]) = (json!(PASSPHRASE), json!(again));
        start
    };
    let refused = call(&mut session, &typed(PASSPHRASE));
    assert_eq!(refused["result"]["clear"], false, "what was typed stays until it is used");
    assert_eq!(page(&mut session)["message"]["text"], "Choose a folder first.");
    let pick = call(&mut session, &act(&row(&shown, "folder"), "Choose Folder…"))["effects"][0].clone();
    assert_eq!(pick["do"], "pickFolder");
    let mut picked = pick["call"].clone();
    picked["folder"] = json!(grant);
    call(&mut session, &picked);
    assert_eq!(row(&page(&mut session), "folder")["detail"], json!(grant));
    call(&mut session, &typed("something else"));
    assert_eq!(page(&mut session)["message"]["text"], "The two passphrases differ.");
    let mut said = call(&mut session, &typed(PASSPHRASE)).to_string();
    let on = until(&mut session, "sync", |p| has(p, "synced"));
    said += &session.all().to_string();
    assert!(!said.contains(PASSPHRASE), "neither an answer nor a part carries the passphrase");
    assert_eq!((row(&on, "synced")["label"].clone(), row(&on, "synced")["detail"].clone()), (json!("Syncing Personal"), json!(grant)));
    assert_eq!(std::fs::read_dir(shared.path()).unwrap().count(), 1);
    drop(session);

    let mut session = Session::<Memory>::open(dir.path(), Arc::new(|| {}));
    show(&mut session, "sync");
    let on = until(&mut session, "sync", |p| rows(p).iter().any(|r| r["label"] == "Last synced just now"));
    call(&mut session, &act(&row(&on, "sync"), "Turn Off"));
    let off = until(&mut session, "sync", |p| !has(p, "synced"));
    assert_eq!(row(&off, "folder")["detail"], "No folder chosen");
    assert!(mobile_core::device::RELEASED.lock().unwrap().contains(&grant), "the grant went with it");
}

#[test]
fn a_picked_folder_goes_with_the_page_unless_it_syncs() {
    let (_dir, mut session) = open();
    let folder = tempfile::tempdir().unwrap();
    let grant = folder.path().to_string_lossy().into_owned();
    let released = || mobile_core::device::RELEASED.lock().unwrap().iter().filter(|g| **g == grant).count();
    show(&mut session, "sync");
    call(&mut session, &setting("syncFolder", json!({ "folder": grant })));
    assert_eq!(released(), 0);
    show(&mut session, "privacy");
    assert_eq!(released(), 1);
    call(&mut session, &setting("syncFolder", json!({ "folder": grant })));
    assert_eq!(released(), 2, "a pick that ends after the page closed is given up at once");
    assert_eq!(row(&show(&mut session, "sync"), "folder")["detail"], "No folder chosen");
}

#[test]
fn a_private_space_does_not_sync() {
    let (_dir, mut session) = open();
    call(&mut session, &json!({ "do": "private", "on": true }));
    let shown = show(&mut session, "sync");
    assert_eq!(rows(&shown).iter().map(|r| r["key"].clone()).collect::<Vec<_>>(), [json!("private")]);
    call(&mut session, &setting("syncOn", json!({ "join": false, "passphrase": PASSPHRASE, "again": PASSPHRASE })));
    assert_eq!(page(&mut session)["message"]["text"], "A private space does not sync.");
}

const PACKAGE: &str = r#"{"manifest_version":3,"name":"Helper","version":"1.0","browser_specific_settings":{"tarn":{"runtime":1}},
    "permissions":["storage"],"host_permissions":["<all_urls>"],"options_ui":{"page":"options.html"},
    "content_scripts":[{"matches":["*://*.shop.test/*"],"js":["c.js"]}]}"#;

fn package() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (name, text) in [("manifest.json", PACKAGE), ("c.js", "1"), ("options.html", "<p>Options</p>")] {
        std::fs::write(dir.path().join(name), text).unwrap();
    }
    dir
}

/// Presses `act` once the click guard is over.
fn later(session: &mut Session<Memory>, call: &Value) -> Value {
    session.call_at(call, std::time::Instant::now() + std::time::Duration::from_secs(2))
}

fn unanswered(act: &Value) -> Value {
    let mut act = act.clone();
    act.as_object_mut().unwrap().remove("confirmed");
    act
}

#[test]
fn an_extension_is_installed_only_from_its_card_and_reaches_every_server_only_once_confirmed() {
    let (_dir, mut session) = open();
    let folder = package();
    let shown = show(&mut session, "extensions");
    golden("settings-extensions", &shown);
    let pick = call(&mut session, &act(&row(&shown, "package"), "Choose Folder…"))["effects"][0].clone();
    let mut picked = pick["call"].clone();
    picked["folder"] = json!(folder.path());
    call(&mut session, &picked);
    let asked = until(&mut session, "extensions", |p| has(p, "consent"));
    let card = row(&asked, "consent");
    assert_eq!(card["title"], "Install \u{201C}Helper\u{201D} 1.0?");
    assert!(card["lines"].as_array().unwrap().iter().any(|l| l.as_str().unwrap().starts_with("Nobody reviewed")), "{card:#}");
    let install = act(&card, "Install");
    assert_eq!(later(&mut session, &unanswered(&install))["result"]["confirm"]["title"], card["title"], "the core asks for the answer itself");
    call(&mut session, &install);
    assert!(has(&page(&mut session), "consent") && has(&page(&mut session), "none"), "a press meant for what was there before installs nothing");
    let mut other = install.clone();
    other["card"] = json!(99);
    later(&mut session, &other);
    assert!(has(&page(&mut session), "none"));
    later(&mut session, &install);
    let listed = page(&mut session);
    assert!(!has(&listed, "consent"));
    assert_eq!(listed["message"]["text"], "Installed. It asks on each site before it runs there.");
    let id = rows(&listed).iter().find_map(|r| r["opens"].as_str().filter(|o| o.starts_with("extension:")).map(str::to_owned)).unwrap();

    let one = show(&mut session, &id);
    assert_eq!((one["title"].clone(), row(&one, "on")["on"].clone()), (json!("Helper"), json!(true)));
    assert!(!has(&one, "sites"), "one nobody reviewed always asks per site");
    let every = act(&row(&one, "server"), "Allow Every Server…");
    let ask = call(&mut session, &every);
    assert!(ask["result"]["confirm"]["title"].as_str().unwrap().contains("every server"));
    assert!(!has(&page(&mut session), "server:*"));
    let add = act(&row(&one, "server"), "Add Server");
    let type_in = |session: &mut Session<Memory>, text: &str| {
        call(session, &json!({ "do": "settingsDraft", "key": "server", "name": "server", "text": text }));
        call(session, &add)
    };
    for typed in ["<all_urls>", "*"] {
        assert!(type_in(&mut session, typed)["result"]["confirm"].is_object(), "typing {typed} asks the same");
        assert!(!has(&page(&mut session), "server:*"));
    }
    type_in(&mut session, "http://192.168.1.10:8080");
    let with_server = page(&mut session);
    assert!(has(&with_server, "server:http://192.168.1.10:8080"));
    assert_eq!(row(&with_server, "server")["fields"][0]["value"], "");
    call(&mut session, &confirmed(&every));
    let reach = page(&mut session);
    call(&mut session, &row(&reach, "server:*")["acts"][0]["call"]);
    assert!(!has(&page(&mut session), "server:*"));
    call(&mut session, &row(&one, "on")["call"]);
    assert_eq!(row(&page(&mut session), "on")["on"], false);

    let gone = act(&row(&one, "acts"), "Remove…");
    assert!(call(&mut session, &gone)["result"]["confirm"]["title"].as_str().unwrap().contains("Helper"));
    assert_eq!(page(&mut session)["title"], "Helper");
    assert_eq!(call(&mut session, &confirmed(&gone))["result"]["back"], true);
    assert!(has(&show(&mut session, "extensions"), "none"));
}

#[test]
fn a_refused_extension_leaves_nothing_behind() {
    let (dir, mut session) = open();
    let folder = package();
    show(&mut session, "extensions");
    call(&mut session, &setting("extensionFolder", json!({ "folder": folder.path() })));
    let asked = until(&mut session, "extensions", |p| has(p, "consent"));
    call(&mut session, &act(&row(&asked, "consent"), "Cancel"));
    assert!(has(&page(&mut session), "none") && !has(&page(&mut session), "consent"));
    let kept = std::fs::read_dir(dir.path().join("Extensions")).into_iter().flatten().flatten().filter_map(|profile| std::fs::read_dir(profile.path()).ok());
    assert_eq!(kept.flatten().count(), 0);
    let outside = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    call(&mut session, &setting("extensionFile", json!({ "path": outside, "name": "x.zip" })));
    assert_eq!(page(&mut session)["message"]["text"], "The file could not be read.");
    assert!(outside.exists());
}

#[test]
fn extensions_are_managed_only_where_they_may_run_and_downloads_ask_the_switch() {
    let (_dir, mut session) = open();
    let folder = package();
    show(&mut session, "connections");
    call(&mut session, &setting("downloads", json!({ "on": false })));
    show(&mut session, "extensions");
    call(&mut session, &json!({ "do": "settingsDraft", "key": "repository", "name": "repo", "text": "owner/repo" }));
    call(&mut session, &setting("extensionRepo", json!({})));
    assert_eq!(page(&mut session)["message"]["text"], "Theme and extension downloads are off.");
    let sites = row(&show(&mut session, "access"), "everySite");
    assert_eq!(sites["on"], true);
    call(&mut session, &sites["call"]);
    assert_eq!(row(&page(&mut session), "everySite")["on"], false);
    call(&mut session, &json!({ "do": "private", "on": true }));
    let shown = show(&mut session, "extensions");
    assert_eq!(rows(&shown).iter().map(|r| r["key"].clone()).collect::<Vec<_>>(), [json!("notHere")]);
    call(&mut session, &setting("extensionFolder", json!({ "folder": folder.path() })));
    call(&mut session, &json!({ "do": "wake" }));
    assert_eq!(rows(&page(&mut session)).len(), 1, "nothing is unpacked in a private space");
}

const KEY: &str = "sk-test-not-a-key";

fn with_ai(session: &mut Session<Memory>) -> Value {
    let off = show(session, "ai");
    call(session, &row(&off, "ai")["call"]);
    page(session)
}

#[test]
fn the_assistant_and_all_it_may_send_are_off_until_turned_on_one_by_one() {
    let (_dir, mut session) = open();
    let off = show(&mut session, "ai");
    assert_eq!(row(&off, "ai")["on"], false);
    assert!(!has(&off, "provider") && !has(&off, "commands") && has(&off, "chats"));
    call(&mut session, &setting("aiFeature", json!({ "key": "history", "on": true })));
    let on = with_ai(&mut session);
    let features: Vec<Value> = rows(&on).into_iter().filter(|r| r["key"].as_str().unwrap().starts_with("feature:")).collect();
    assert_eq!(features.len(), 4);
    assert!(features.iter().all(|f| f["on"] == false), "a feature stays off without AI and with it");
    let offered: Vec<Value> = row(&on, "provider")["options"].as_array().unwrap().iter().map(|o| o["label"].clone()).collect();
    assert_eq!(offered, [json!("Claude API"), json!("OpenAI API")]);
    call(&mut session, &setting("aiProvider", json!({ "key": "claude-cli" })));
    assert_eq!(row(&page(&mut session), "provider")["options"][0]["chosen"], true, "no program of the user's is offered on a phone");
    call(&mut session, &row(&on, "feature:history")["call"]);
    assert_eq!(row(&page(&mut session), "feature:history")["on"], true);
    call(&mut session, &json!({ "do": "private", "on": true }));
    assert_eq!(rows(&show(&mut session, "ai")).len(), 1);
    call(&mut session, &setting("ai", json!({ "on": true })));
    assert_eq!(rows(&show(&mut session, "chats")).len(), 1, "a private space has no assistant");
}

#[test]
fn a_page_says_whether_there_is_a_key_and_never_shows_it() {
    let (_dir, mut session) = open();
    let shown = with_ai(&mut session);
    let form = row(&shown, "key:anthropic-api-token");
    assert_eq!((form["fields"][0]["secret"].clone(), form["fields"][0]["value"].clone()), (json!(true), json!("")));
    let status = |p: &Value| row(p, "keyStatus")["label"].as_str().unwrap().to_owned();
    let none = until(&mut session, "ai", |p| status(p).starts_with("Not connected"));
    golden("settings-ai", &none);
    let connect = act(&form, "Connect");
    let entry = form["acts"].as_array().unwrap().iter().find(|a| a["label"] == "Connect").unwrap().clone();
    assert_eq!((entry["account"].clone(), entry["keeps"].clone()), (json!("anthropic-api-token"), json!("key")));
    mobile_core::device::KEPT.0.lock().unwrap().insert("anthropic-api-token".into(), KEY.into());
    let mut said = call(&mut session, &connect).to_string();
    until(&mut session, "ai", |p| status(p).starts_with("Connected"));
    said += &session.all().to_string();
    assert!(!said.contains(KEY));
    mobile_core::device::KEPT.0.lock().unwrap().remove("anthropic-api-token");
    let mut failed = connect.clone();
    failed["failed"] = json!("The key could not be saved on this device.");
    call(&mut session, &failed);
    assert_eq!(page(&mut session)["message"], json!({ "tone": "warning", "text": "The key could not be saved on this device." }));
}

#[test]
fn commands_are_checked_edited_and_deleted_only_once_confirmed() {
    let (_dir, mut session) = open();
    with_ai(&mut session);
    let typed = |session: &mut Session<Memory>, name: &str, text: &str| {
        call(session, &json!({ "do": "settingsDraft", "key": "command", "name": name, "text": text }));
    };
    let form = show(&mut session, "command:new");
    let save = act(&row(&form, "command"), "Save");
    typed(&mut session, "name", "summarize");
    typed(&mut session, "template", "Summarise {page}\nas a list");
    assert!(call(&mut session, &save)["result"]["back"].is_null());
    assert_eq!(page(&mut session)["message"]["text"], "A command named summarize already exists.");
    typed(&mut session, "name", "As a list");
    assert_eq!(call(&mut session, &save)["result"]["back"], true);
    let listed = show(&mut session, "commands");
    let own = rows(&listed).into_iter().find(|r| r["label"] == "As a list").unwrap();
    assert_eq!(own["detail"], "Summarise {page}\nas a list");
    let edit = show(&mut session, own["acts"][0]["opens"].as_str().unwrap());
    typed(&mut session, "name", "List");
    call(&mut session, &act(&row(&edit, "command"), "Save"));
    let listed = show(&mut session, "commands");
    let own = rows(&listed).into_iter().find(|r| r["label"] == "List").unwrap();
    assert_eq!(own["detail"], "Summarise {page}\nas a list", "what was not typed stays");
    let delete = act(&own, "Delete List");
    assert_eq!(call(&mut session, &delete)["result"]["confirm"]["title"], "Delete List?");
    assert!(rows(&page(&mut session)).contains(&own));
    call(&mut session, &confirmed(&delete));
    assert!(has(&page(&mut session), "none"));
}

#[test]
fn chats_are_deleted_only_once_confirmed() {
    let (dir, mut session) = open();
    let store = store::Store::open(dir.path()).unwrap();
    let turns = [store::ChatTurn { you: true, text: "Hi".into(), by: None, interrupted: false, command: false }];
    store.save_chat(1, None, Some("Kept"), &turns, &[]).unwrap();
    let delete = act(&row(&show(&mut session, "chats"), "chats"), "Delete All Chats");
    assert_eq!(call(&mut session, &delete)["result"]["confirm"]["title"], "Delete all chats?");
    assert_eq!(store.chat_titles(1).unwrap().len(), 1);
    call(&mut session, &confirmed(&delete));
    assert_eq!(store.chat_titles(1).unwrap().len(), 0);
}

#[test]
fn a_tablet_places_its_search_bar_in_the_sidebar_or_above_the_page() {
    let (_dir, mut session) = open();
    assert!(!has(&show(&mut session, "appearance"), "toolbar"), "a phone has one place for it");
    call(&mut session, &json!({ "do": "size", "width": 1280.0, "height": 800.0 }));
    let names = |p: &Value| row(p, "toolbar")["options"].as_array().unwrap().iter().map(|o| (o["label"].clone(), o["chosen"].clone())).collect::<Vec<_>>();
    let shown = show(&mut session, "appearance");
    let places = [("In the sidebar", true), ("Above the page", false), ("Slim bar above", false)];
    assert_eq!(names(&shown), places.map(|(name, chosen)| (json!(name), json!(chosen))));
    call(&mut session, &row(&shown, "toolbar")["options"][1]["call"]);
    assert_eq!(names(&page(&mut session))[1].1, true);
    assert!(row(&show(&mut session, "window"), "previews")["note"].as_str().unwrap().contains("stay on this tablet"));
}

#[test]
fn a_sites_settings_change_what_the_user_set_for_it_and_only_there() {
    let (_dir, mut session) = open();
    call(&mut session, &json!({ "do": "open", "text": "https://a.test/", "new": true }));
    let site = session.all()["parts"]["page"]["site"].clone();
    assert_eq!(site["settings"]["opens"], "settings:site:a.test");
    let profile = session.shell.profile_id().unwrap();
    session.shell.store().zap_element(profile, "a.test", "#ad").unwrap();
    session.shell.set_setting_on("site_scripts", true);
    let id = "site:a.test";

    let shown = show(&mut session, id);
    assert_eq!(shown["title"], "a.test");
    assert_eq!(row(&shown, "hidden")["note"], "1 element hidden on this site.");
    call(&mut session, &act(&row(&shown, "hidden"), "Show All"));
    assert_eq!((session.shell.site_zaps(), row(&page(&mut session), "hidden")["acts"].clone()), (0, json!([])));

    let draft = |key: &str, text: &str| json!({ "do": "settingsDraft", "key": key, "name": "text", "text": text });
    call(&mut session, &draft("siteCss", "body { color: red }"));
    let css = act(&row(&page(&mut session), "siteCss"), "Save CSS");
    call(&mut session, &css);
    assert_eq!(session.shell.site_css(), "body { color: red }");

    assert!(!has(&page(&mut session), "siteScriptOn"), "nothing to run yet");
    call(&mut session, &draft("siteScript", "alert(1)"));
    let script = act(&row(&page(&mut session), "siteScript"), "Save Script");
    call(&mut session, &script);
    let turn = row(&page(&mut session), "siteScriptOn")["call"].clone();
    let asked = call(&mut session, &turn);
    assert_eq!(asked["result"]["confirm"]["title"], "Turn on the script for a.test?");
    assert!(!session.shell.site_script().unwrap().enabled, "off until confirmed");
    call(&mut session, &confirmed(&turn));
    assert!(session.shell.site_script().unwrap().enabled);
    let off = row(&page(&mut session), "siteScriptOn")["call"].clone();
    call(&mut session, &off);
    assert!(!session.shell.site_script().unwrap().enabled, "off without a question");

    let spaces = row(&page(&mut session), "space")["options"].clone();
    assert_eq!((&spaces[0]["label"], &spaces[0]["chosen"]), (&json!("Any space"), &json!(true)));
    call(&mut session, &spaces[1]["call"]);
    assert_eq!(session.shell.site_rule().unwrap().space, Some(0));
    call(&mut session, &spaces[0]["call"]);
    assert_eq!(session.shell.site_rule().unwrap().space, None);

    call(&mut session, &json!({ "do": "open", "text": "https://b.test/", "new": true }));
    assert!(has(&page(&mut session), "gone"), "the page in front is another site's");
    call(&mut session, &css);
    assert_eq!(session.shell.site_css(), "", "what was typed for a.test never reaches b.test");
}

#[test]
fn a_private_space_offers_no_script_and_no_space_for_a_site() {
    let (_dir, mut session) = open();
    call(&mut session, &json!({ "do": "private", "on": true }));
    call(&mut session, &json!({ "do": "open", "text": "https://a.test/", "new": true }));
    let shown = show(&mut session, "site:a.test");
    assert!(has(&shown, "siteCss") && !has(&shown, "siteScript") && !has(&shown, "space"));
}

#[test]
fn a_shortcut_is_changed_checked_and_reset() {
    let (_dir, mut session) = open();
    let sections = session.all()["parts"]["settings"]["sections"].clone();
    assert!(sections.as_array().unwrap().iter().any(|s| s["opens"] == "shortcuts"), "on a phone as well");
    let new_tab = "shortcut:keymap.new_tab";
    let list = show(&mut session, "shortcuts");
    let row_of = |page: &Value| rows(page).into_iter().find(|r| r["label"] == "New tab").unwrap();
    let id = row_of(&list)["opens"].as_str().unwrap_or(new_tab).to_owned();
    assert_eq!((row_of(&list)["value"].clone(), row_of(&list)["acts"].clone()), (json!("Ctrl+T"), json!([])));
    assert!(!has(&list, "resetAll"));

    let save = |session: &mut Session<Memory>, keys: &str| {
        let shown = show(session, &id);
        assert_eq!(shown["title"], "New tab");
        call(session, &json!({ "do": "settingsDraft", "key": "shortcut", "name": "keys", "text": keys }));
        let answer = call(session, &act(&row(&shown, "shortcut"), "Save"));
        (answer["result"]["back"] == true, page(session)["message"]["text"].clone())
    };
    assert_eq!(save(&mut session, "ctrl+w"), (false, json!("Ctrl+W is already used by Close tab.")));
    assert!(!save(&mut session, "y").0, "a key without Ctrl is for typing");
    assert_eq!(save(&mut session, "Ctrl+Shift+Y"), (true, Value::Null));
    call(&mut session, &json!({ "do": "key", "keys": "ctrl+t" }));
    let list = show(&mut session, "shortcuts");
    assert_eq!(row_of(&list)["value"], "Ctrl+Shift+Y");
    call(&mut session, &act(&row_of(&list), "Reset New tab"));
    assert_eq!(row_of(&page(&mut session))["value"], "Ctrl+T");

    assert!(save(&mut session, "ctrl+shift+y").0);
    let all = act(&row(&show(&mut session, "shortcuts"), "resetAll"), "Reset All");
    call(&mut session, &all);
    assert_eq!(row_of(&page(&mut session))["value"], "Ctrl+T");
    assert!(!has(&page(&mut session), "resetAll"));
}

fn typed(session: &mut Session<Memory>, key: &str, name: &str, text: &str) {
    call(session, &json!({ "do": "settingsDraft", "key": key, "name": name, "text": text }));
}

fn space_name(session: &Session<Memory>, ix: usize) -> &str {
    &session.shell.model.spaces[ix].space.name
}

fn close(session: &mut Session<Memory>) {
    call(session, &json!({ "do": "settingsPage", "id": null }));
}

fn fill(session: &mut Session<Memory>, page: &str, key: &str, fields: [(&str, &str); 2]) {
    show(session, page);
    for (name, text) in fields {
        typed(session, key, name, text);
    }
}

fn space_page(session: &mut Session<Memory>, name: &str) -> String {
    let all = session.all();
    let spaces = all["parts"]["spaces"]["spaces"].as_array().unwrap();
    spaces.iter().find(|s| s["name"] == name).unwrap_or_else(|| panic!("{name}: {spaces:#?}"))["opens"].as_str().unwrap().to_owned()
}

fn switch_to(session: &mut Session<Memory>, name: &str) {
    let ix = session.shell.model.spaces.iter().position(|s| s.space.name == name).unwrap();
    call(session, &setting("space", json!({ "ix": ix })));
}

/// A second profile with a space of its own, both with the assistant on; the first is in front again.
fn two_profiles(session: &mut Session<Memory>) -> (i64, i64) {
    let first = session.shell.profile_id().unwrap();
    call(session, &setting("ai", json!({ "on": true })));
    let home = space_name(session, session.shell.model.space_ix).to_owned();
    show(session, "space:new");
    for (name, text) in [("profile", "new"), ("profileName", "Other"), ("name", "Other")] {
        typed(session, "space", name, text);
    }
    let save = act(&row(&page(session), "save"), "Create Space");
    call(session, &save);
    let second = session.shell.profile_id().unwrap();
    assert_ne!(first, second);
    call(session, &setting("ai", json!({ "on": true })));
    switch_to(session, &home);
    assert_eq!(session.shell.profile_id(), Some(first));
    close(session);
    (first, second)
}

type Form = (&'static str, &'static str, [(&'static str, &'static str); 2]);
const WRITTEN: [Form; 3] = [
    ("note:new", "note", [("title", "Milk"), ("body", "and bread")]),
    ("snippet:new", "snippet", [("title", "sig"), ("body", "Best wishes")]),
    ("command:new", "command", [("name", "Shorter"), ("template", "Shorten {page}")]),
];

fn written(session: &Session<Memory>, profile: i64) -> [usize; 3] {
    let disk = &session.shell.core.disk;
    [disk.notes(profile).unwrap().len(), disk.snippets(profile).unwrap().len(), disk.ai_commands(profile).unwrap().len()]
}

#[test]
fn leaving_a_form_of_something_that_exists_saves_it_and_cancel_throws_it_away() {
    let (_dir, mut session) = open();
    let first = space_name(&session, 0).to_owned();
    let id = space_page(&mut session, &first);
    assert_eq!(show(&mut session, &id)["cancel"], Value::Null, "nothing to throw away");

    typed(&mut session, "space", "name", "Work");
    let cancel = page(&mut session)["cancel"].clone();
    assert_eq!(call(&mut session, &cancel)["result"]["back"], true);
    show(&mut session, "spaces");
    assert_eq!(space_name(&session, 0), first);

    show(&mut session, &id);
    typed(&mut session, "space", "name", "Work");
    close(&mut session);
    assert_eq!(space_name(&session, 0), "Work", "closing Settings saves");

    show(&mut session, &id);
    typed(&mut session, "space", "name", "Home");
    show(&mut session, "spaces");
    assert_eq!(space_name(&session, 0), "Home", "going back saves");

    let edited = format!("profile:{}", session.shell.profile_id().unwrap());
    show(&mut session, &edited);
    typed(&mut session, "profile", "name", "Family");
    show(&mut session, "general");
    assert!(session.shell.profiles().iter().any(|p| p.name == "Family"));
}

#[test]
fn leaving_a_form_that_makes_something_makes_nothing_and_keeps_the_draft() {
    let (_dir, mut session) = open();
    let (first, _) = two_profiles(&mut session);
    let spaces = session.shell.model.spaces.len();
    for (page, key, fields) in WRITTEN {
        fill(&mut session, page, key, fields);
        close(&mut session);
    }
    fill(&mut session, "space:new", "space", [("name", "Garden"), ("icon", "star")]);
    close(&mut session);
    assert_eq!(written(&session, first), [0; 3]);
    assert_eq!(session.shell.model.spaces.len(), spaces);

    for (id, text) in [("note:new", "and bread"), ("snippet:new", "Best wishes"), ("command:new", "Shorten {page}"), ("space:new", "Garden")] {
        let shown = show(&mut session, id);
        assert!(shown.to_string().contains(text), "{id} keeps its draft: {shown:#}");
        let cancel = shown["cancel"].clone();
        assert_eq!(call(&mut session, &cancel)["result"]["back"], true, "{id}");
        show(&mut session, "general");
        assert!(!show(&mut session, id).to_string().contains(text), "{id} is thrown away");
    }
}

#[test]
fn a_draft_stays_with_the_profile_it_was_typed_in() {
    let (_dir, mut session) = open();
    let (first, second) = two_profiles(&mut session);
    let home = space_name(&session, session.shell.model.space_ix).to_owned();
    for (ix, (id, key, fields)) in WRITTEN.into_iter().enumerate() {
        fill(&mut session, id, key, fields);
        switch_to(&mut session, "Other");
        assert!(!page(&mut session).to_string().contains(fields[1].1), "{id} is not shown in the other profile");
        close(&mut session);
        assert!(!show(&mut session, id).to_string().contains(fields[1].1), "{id} is not kept for the other profile");
        assert_eq!((written(&session, first)[ix], written(&session, second)), (0, [0; 3]), "{id}");
        switch_to(&mut session, &home);
        assert!(show(&mut session, id).to_string().contains(fields[1].1), "{id} is there again in its own");
        let save = rows(&page(&mut session)).into_iter().find(|r| r["key"] == key).map(|r| act(&r, "Save")).unwrap();
        call(&mut session, &save);
        close(&mut session);
    }
    assert_eq!((written(&session, first), written(&session, second)), ([1; 3], [0; 3]));
}

#[test]
fn an_edit_is_saved_in_the_profile_it_was_typed_in() {
    let (_dir, mut session) = open();
    let (first, second) = two_profiles(&mut session);
    let home = space_name(&session, session.shell.model.space_ix).to_owned();
    for (id, key, fields) in WRITTEN {
        fill(&mut session, id, key, fields);
        let save = rows(&page(&mut session)).into_iter().find(|r| r["key"] == key).map(|r| act(&r, "Save")).unwrap();
        call(&mut session, &save);
        close(&mut session);
    }
    let disk = &session.shell.core.disk;
    let ids = [disk.notes(first).unwrap()[0].id, disk.snippets(first).unwrap()[0].id, disk.ai_commands(first).unwrap()[0].id];
    for ((page, id), (key, field)) in ["note", "snippet", "command"].into_iter().zip(ids).zip([("note", "body"), ("snippet", "body"), ("command", "template")])
    {
        show(&mut session, &format!("{page}:{id}"));
        typed(&mut session, key, field, "changed");
        switch_to(&mut session, "Other");
        close(&mut session);
        switch_to(&mut session, &home);
    }
    let disk = &session.shell.core.disk;
    assert_eq!(disk.notes(first).unwrap()[0].body, "changed");
    assert_eq!(disk.snippets(first).unwrap()[0].body, "changed");
    assert_eq!(disk.ai_commands(first).unwrap()[0].template, "changed");
    assert_eq!(written(&session, second), [0; 3]);
}

#[test]
fn a_private_space_neither_takes_a_draft_nor_leaves_one() {
    let (_dir, mut session) = open();
    let profile = session.shell.profile_id().unwrap();
    fill(&mut session, "note:new", "note", [("title", "Milk"), ("body", "and bread")]);
    session.shell.enter_private();
    session.call(&json!({ "do": "tick", "on": true }).to_string());
    assert!(session.shell.model.private());
    assert!(!page(&mut session).to_string().contains("and bread"));
    close(&mut session);

    call(&mut session, &json!({ "do": "open", "text": "https://a.test/" }));
    show(&mut session, "site:a.test");
    typed(&mut session, "siteCss", "text", "body { color: secret }");
    close(&mut session);
    assert!(show(&mut session, "site:a.test").to_string().contains("secret"), "kept while the space is open");
    let edited = format!("profile:{profile}");
    show(&mut session, &edited);
    typed(&mut session, "profile", "name", "Typed in private");
    close(&mut session);
    assert!(!session.shell.profiles().iter().any(|p| p.name == "Typed in private"));

    session.shell.close_private();
    session.call(&json!({ "do": "tick", "on": true }).to_string());
    session.shell.enter_private();
    call(&mut session, &json!({ "do": "open", "text": "https://a.test/" }));
    assert!(!show(&mut session, "site:a.test").to_string().contains("secret"), "gone with the space");
    session.shell.close_private();
    session.call(&json!({ "do": "tick", "on": true }).to_string());
    assert_eq!(session.shell.core.disk.notes(profile).unwrap().len(), 0);
    assert!(show(&mut session, "note:new").to_string().contains("and bread"));
    assert!(!show(&mut session, &edited).to_string().contains("Typed in private"));
}

#[test]
fn a_draft_about_a_space_stays_with_that_space() {
    let (_dir, mut session) = open();
    for name in ["B", "C"] {
        show(&mut session, "space:new");
        typed(&mut session, "space", "name", name);
        let save = act(&row(&page(&mut session), "save"), "Create Space");
        call(&mut session, &save);
        close(&mut session);
    }
    let first = session.shell.model.spaces[0].space.id;
    let id = space_page(&mut session, "B");
    fill(&mut session, &id, "space", [("name", " "), ("icon", "star")]);
    close(&mut session);
    call(&mut session, &confirmed(&setting("deleteSpace", json!({ "id": first, "profile": null }))));

    let icon = |shown: &Value| row(shown, "icon")["options"].as_array().unwrap().iter().find(|o| o["chosen"] == true).unwrap()["label"].clone();
    let name = |shown: &Value| rows(shown).iter().filter_map(|r| r["fields"].get(0)).find(|f| f["name"] == "name").unwrap()["value"].clone();
    let other = space_page(&mut session, "C");
    let shown = show(&mut session, &other);
    assert_eq!(name(&shown), "C");
    assert_ne!(icon(&shown), "Star");
    let id = space_page(&mut session, "B");
    let shown = show(&mut session, &id);
    assert_eq!((name(&shown), icon(&shown)), (json!(" "), json!("Star")));

    let gone = session.shell.model.spaces.iter().find(|s| s.space.name == "B").unwrap().space.id;
    show(&mut session, "spaces");
    call(&mut session, &confirmed(&setting("deleteSpace", json!({ "id": gone, "profile": null }))));
    assert_eq!(show(&mut session, &id)["cancel"], Value::Null, "a draft goes with the space it is about");
}

#[test]
fn a_sites_script_and_css_are_saved_only_by_their_buttons() {
    let (_dir, mut session) = open();
    call(&mut session, &json!({ "do": "open", "text": "https://a.test/", "new": true }));
    session.shell.set_setting_on("site_scripts", true);
    let drafted = |session: &mut Session<Memory>| {
        show(session, "site:a.test");
        typed(session, "siteScript", "text", "alert(1)");
        typed(session, "siteCss", "text", "body { color: red }");
    };
    let nothing = |session: &Session<Memory>| {
        assert!(session.shell.site_script().is_none());
        assert_eq!(session.shell.site_css(), "");
    };
    drafted(&mut session);
    close(&mut session);
    nothing(&session);

    show(&mut session, "site:a.test");
    call(&mut session, &json!({ "do": "open", "text": "https://b.test/", "new": true }));
    assert!(has(&page(&mut session), "gone"));
    close(&mut session);
    call(&mut session, &json!({ "do": "open", "text": "https://a.test/", "new": true }));
    let shown = show(&mut session, "site:a.test");
    assert!(shown.to_string().contains("alert(1)") && shown.to_string().contains("color: red"), "{shown:#}");
    nothing(&session);

    for (key, label) in [("siteScript", "Save Script"), ("siteCss", "Save CSS")] {
        let save = act(&row(&page(&mut session), key), label);
        call(&mut session, &save);
    }
    assert_eq!((session.shell.site_script().unwrap().js.as_str(), session.shell.site_css().as_str()), ("alert(1)", "body { color: red }"));
    typed(&mut session, "siteScript", "text", "");
    typed(&mut session, "siteCss", "text", "");
    close(&mut session);
    assert!(session.all()["parts"].to_string().contains("What you emptied was not saved"));
    assert!(session.shell.site_script().is_some(), "leaving deletes nothing");
    assert_eq!(session.shell.site_css(), "body { color: red }");
}

#[test]
fn every_edit_that_cannot_be_saved_is_there_again_as_typed() {
    let (_dir, mut session) = open();
    let profile = session.shell.profile_id().unwrap();
    let mut ids = Vec::new();
    for name in ["one", "two"] {
        fill(&mut session, "snippet:new", "snippet", [("title", name), ("body", "Short")]);
        let save = act(&row(&page(&mut session), "snippet"), "Save");
        call(&mut session, &save);
        close(&mut session);
        ids.push(session.shell.core.disk.snippets(profile).unwrap().iter().find(|s| s.name == name).unwrap().id);
    }
    for id in &ids {
        fill(&mut session, &format!("snippet:{id}"), "snippet", [("title", "not a name"), ("body", &format!("Long text {id}"))]);
        close(&mut session);
        assert!(session.all()["parts"].to_string().contains("could not be saved"));
    }
    for id in &ids {
        let page = format!("snippet:{id}");
        let again = show(&mut session, &page);
        assert!(again.to_string().contains(&format!("Long text {id}")) && again["message"]["text"].is_string(), "{again:#}");
        let cancel = again["cancel"].clone();
        call(&mut session, &cancel);
        show(&mut session, "snippets");
        assert!(!show(&mut session, &page).to_string().contains("Long text"));
    }
}

#[test]
fn a_password_or_a_search_is_not_kept() {
    let (_dir, mut session) = open();
    show(&mut session, "sync");
    typed(&mut session, "sync", "passphrase", "correct horse");
    show(&mut session, "licences");
    typed(&mut session, "licences", "query", "horse");
    close(&mut session);
    for id in ["sync", "licences"] {
        let shown = show(&mut session, id);
        assert!(shown["cancel"].is_null() && !shown.to_string().contains("horse"), "{shown:#}");
    }
}

#[test]
fn going_to_the_background_saves_what_leaving_saves_and_stays_on_the_page() {
    let (_dir, mut session) = open();
    let first = space_name(&session, 0).to_owned();
    let id = space_page(&mut session, &first);
    show(&mut session, &id);
    typed(&mut session, "space", "name", "Work");
    call(&mut session, &json!({ "do": "away" }));
    assert_eq!(space_name(&session, 0), "Work");
    let shown = page(&mut session);
    assert_eq!((shown["id"].as_str(), &shown["cancel"]), (Some(id.as_str()), &Value::Null));

    fill(&mut session, "note:new", "note", [("title", "Milk"), ("body", "and bread")]);
    call(&mut session, &json!({ "do": "away" }));
    assert_eq!(session.shell.core.disk.notes(session.shell.profile_id().unwrap()).unwrap().len(), 0);
    assert!(page(&mut session).to_string().contains("and bread"));
}

#[test]
fn an_edit_that_empties_a_thing_is_told_and_one_of_a_new_thing_is_not() {
    let (_dir, mut session) = open();
    let said = |session: &mut Session<Memory>| session.all()["parts"].to_string().contains("What you emptied was not saved");
    fill(&mut session, "note:new", "note", [("title", ""), ("body", " ")]);
    close(&mut session);
    assert!(!said(&mut session));

    let first = space_name(&session, 0).to_owned();
    let id = space_page(&mut session, &first);
    show(&mut session, &id);
    typed(&mut session, "space", "name", "");
    close(&mut session);
    assert!(said(&mut session));
    assert_eq!(space_name(&session, 0), first);
}

#[test]
fn the_last_drafts_are_kept_and_no_more() {
    let (_dir, mut session) = open();
    session.shell.set_setting_on("site_scripts", true);
    for n in 0..33 {
        call(&mut session, &json!({ "do": "open", "text": format!("https://s{n}.test/") }));
        show(&mut session, &format!("site:s{n}.test"));
        typed(&mut session, "siteCss", "text", &format!("body {{ order: {n} }}"));
        close(&mut session);
    }
    for (n, kept) in [(0, false), (1, true), (32, true)] {
        call(&mut session, &json!({ "do": "open", "text": format!("https://s{n}.test/") }));
        assert_eq!(show(&mut session, &format!("site:s{n}.test")).to_string().contains(&format!("order: {n} ")), kept, "{n}");
        close(&mut session);
    }
}

/// Installs the test's extension and answers its page.
fn installed_extension(session: &mut Session<Memory>) -> String {
    let folder = package();
    let shown = show(session, "extensions");
    let mut picked = call(session, &act(&row(&shown, "package"), "Choose Folder…"))["effects"][0]["call"].clone();
    picked["folder"] = json!(folder.path());
    call(session, &picked);
    let asked = until(session, "extensions", |p| has(p, "consent"));
    later(session, &act(&row(&asked, "consent"), "Install"));
    let listed = page(session);
    rows(&listed).iter().find_map(|r| r["opens"].as_str().filter(|o| o.starts_with("extension:")).map(str::to_owned)).unwrap()
}

#[test]
fn drafts_of_a_shortcut_a_repository_and_a_server_wait_on_their_page() {
    let (_dir, mut session) = open();
    let extension = installed_extension(&mut session);
    let shortcut = rows(&show(&mut session, "shortcuts")).iter().find_map(|r| r["opens"].as_str().map(str::to_owned)).unwrap();
    for (page, key, field, text) in [
        (shortcut.as_str(), "shortcut", "keys", "not keys"),
        ("extensions", "repository", "repo", "jo/helper"),
        (extension.as_str(), "server", "server", "nas.example"),
    ] {
        show(&mut session, page);
        typed(&mut session, key, field, text);
        close(&mut session);
        let shown = show(&mut session, page);
        assert!(shown.to_string().contains(text) && !shown["cancel"].is_null(), "{page}: {shown:#}");
        let cancel = shown["cancel"].clone();
        call(&mut session, &cancel);
        close(&mut session);
        assert!(!show(&mut session, page).to_string().contains(text), "{page}");
    }
}

#[test]
fn a_save_that_fails_in_the_background_leaves_the_page_as_typed() {
    let (_dir, mut session) = open();
    let profile = session.shell.profile_id().unwrap();
    fill(&mut session, "snippet:new", "snippet", [("title", "one"), ("body", "Short")]);
    let save = act(&row(&page(&mut session), "snippet"), "Save");
    call(&mut session, &save);
    let id = format!("snippet:{}", session.shell.core.disk.snippets(profile).unwrap()[0].id);
    fill(&mut session, &id, "snippet", [("title", "not a name"), ("body", "Long text")]);
    call(&mut session, &json!({ "do": "away" }));
    assert_eq!(session.shell.core.disk.snippets(profile).unwrap()[0].body, "Short");
    let shown = page(&mut session);
    assert_eq!(shown["id"], id.as_str());
    assert!(shown["message"]["text"].is_string() && shown.to_string().contains("Long text"), "{shown:#}");
}

#[test]
fn a_space_keeps_sign_ins_of_its_own_until_the_user_says_yes_to_deleting_them() {
    let (_dir, mut session) = open();
    show(&mut session, "space:new");
    typed(&mut session, "space", "name", "Work");
    let on = row(&page(&mut session), "separate");
    assert_eq!(on["on"], false);
    call(&mut session, &on["call"]);
    assert_eq!(row(&page(&mut session), "separate")["on"], true);
    let save = act(&row(&page(&mut session), "save"), "Create Space");
    call(&mut session, &save);
    let store = |session: &Session<Memory>| session.shell.model.spaces.iter().find(|s| s.space.name == "Work").unwrap().space.data_store_uuid.clone();
    let kept = store(&session);
    assert!(kept.is_some());

    let id = space_page(&mut session, "Work");
    let turn_off = |session: &mut Session<Memory>| {
        let shown = show(session, &id);
        call(session, &row(&shown, "separate")["call"]);
        act(&row(&page(session), "save"), "Save")
    };
    let save = turn_off(&mut session);
    let asked = call(&mut session, &save)["result"].clone();
    assert!(asked["confirm"]["detail"].as_str().unwrap().contains("Work"));
    close(&mut session);
    assert_eq!(store(&session), kept, "leaving the page deletes nothing");
    let save = turn_off(&mut session);
    let mut stale = confirmed(&save);
    stale["shares"] = json!("another");
    call(&mut session, &stale);
    assert_eq!(store(&session), kept, "only the sign-ins the question was about");
    let shown = show(&mut session, &id);
    let delete = act(&row(&shown, "save"), "Delete Space…");
    let asked = call(&mut session, &delete)["result"].clone();
    assert!(asked["confirm"]["detail"].as_str().unwrap().contains("own sign-ins"));
    let save = turn_off(&mut session);
    call(&mut session, &confirmed(&save));
    assert_eq!(store(&session), None);
    call(&mut session, &confirmed(&delete));
    assert!(session.shell.model.spaces.iter().any(|s| s.space.name == "Work"), "the space changed since it was asked");
}
