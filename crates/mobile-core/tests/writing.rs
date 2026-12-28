// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Notes, snippets and easels, and the hidden view that takes live clips again.

use std::sync::Arc;
use std::time::{Duration, Instant};

use browser_core::{easel, notes, snippets};
use mobile_core::data::Memory;
use mobile_core::session::Session;
use serde_json::{Value, json};
use shield::ShieldLevel;
use store::{EaselItemKind, Id};

const PAGE: &str = "https://site.test/";

struct Test {
    _dir: tempfile::TempDir,
    session: Session<Memory>,
    profile: Id,
}

impl Test {
    /// A window on `PAGE`.
    fn new() -> Test {
        let dir = tempfile::tempdir().unwrap();
        let mut session = Session::open(dir.path(), Arc::new(|| {}));
        let profile = session.shell.profile_id().unwrap();
        session.call(&json!({ "do": "setup", "act": "close" }).to_string());
        session.all();
        let mut test = Test { _dir: dir, session, profile };
        test.load(PAGE, false);
        test
    }

    fn call(&mut self, call: Value) -> Value {
        self.session.call(&call.to_string())
    }

    fn load(&mut self, url: &str, new: bool) {
        self.call(json!({ "do": "open", "text": url, "new": new }));
        let view = self.tab();
        for name in ["committed", "finished"] {
            self.event(&view, name, json!({ "url": url, "title": "Page" }));
        }
    }

    fn tab(&self) -> String {
        let key = self.session.shell.model.active.unwrap();
        format!("{}{}", if key.private { 'p' } else { 'n' }, key.id)
    }

    fn event(&mut self, view: &str, name: &str, data: Value) -> Value {
        self.call(json!({ "do": "event", "view": view, "name": name, "data": data }))
    }

    fn part(&mut self, name: &str) -> Value {
        self.session.all()["parts"][name].clone()
    }

    fn page(&mut self, id: &str) -> Value {
        self.call(json!({ "do": "settingsPage", "id": id }));
        self.part("settingsPage")
    }

    fn panel(&mut self, id: &str) -> Value {
        self.call(json!({ "do": "panel", "id": id }));
        self.part("panel")
    }

    fn typed(&mut self, key: &str, name: &str, text: &str) {
        self.call(json!({ "do": "settingsDraft", "key": key, "name": name, "text": text }));
    }

    /// Asserts that `call` asks first and does nothing until it is confirmed; then confirms it.
    fn confirm(&mut self, mut call: Value, untouched: impl Fn(&Test) -> bool) {
        assert!(self.call(call.clone())["result"]["confirm"].is_object(), "{call}");
        assert!(untouched(self), "{call} ran without the answer");
        call["confirmed"] = json!(true);
        self.call(call);
        assert!(!untouched(self));
    }

    fn easel(&mut self) -> Id {
        let made = self.session.shell.core.disk.save_easel(self.profile, None, "Trip").unwrap();
        made.id
    }

    /// A live clip of `url` in the easel used last.
    fn live(&mut self, url: &str) -> Id {
        let png = engine::favicon::png_from_premultiplied(8, 8, vec![9; 256]).unwrap();
        let disk = &self.session.shell.core.disk;
        easel::add_clip(disk, self.profile, png, url).unwrap();
        let easel = disk.easels(self.profile).unwrap()[0].id;
        let id = disk.easel_items(self.profile, easel).unwrap().iter().map(|i| i.id).max().unwrap();
        easel::set_live(disk, self.profile, id, true).unwrap();
        id
    }

    /// The hidden view, by its name and what it loads.
    fn hidden(&mut self) -> Option<(String, String)> {
        let views = self.part("views");
        let view = views.as_array().unwrap().iter().find(|v| v["kind"] == "browse")?.clone();
        let load = view["props"].as_array().unwrap().iter().find(|p| p[0] == "load").unwrap()[1]["url"].clone();
        Some((view["view"].as_str().unwrap().to_owned(), load.as_str().unwrap().to_owned()))
    }

    fn picture(&self, id: Id) -> Vec<u8> {
        self.session.shell.core.disk.easel_image(self.profile, id).unwrap().unwrap()
    }
}

/// What the object labelled `label` in `value` does.
fn found(value: &Value, label: &str) -> Option<Value> {
    match value {
        Value::Object(fields) if fields.get("label").is_some_and(|l| l == label) => Some(value.clone()),
        Value::Object(fields) => fields.values().find_map(|v| found(v, label)),
        Value::Array(items) => items.iter().find_map(|v| found(v, label)),
        _ => None,
    }
}

fn press(value: &Value, label: &str) -> Value {
    found(value, label).unwrap_or_else(|| panic!("no {label} in {value}"))["call"].clone()
}

fn effect(answer: &Value, name: &str) -> Option<Value> {
    answer["effects"].as_array().unwrap().iter().find(|e| e["name"] == name || e["do"] == name).cloned()
}

fn shows(answer: &Value, screen: &str) -> bool {
    effect(answer, "show").is_some_and(|e| e["screen"] == screen)
}

fn picture(shade: u8) -> String {
    let png = engine::favicon::png_from_premultiplied(8, 8, [shade, shade, shade, 255].repeat(64)).unwrap();
    format!("data:image/png;base64,{}", engine::agent_scripts::base64(&png))
}

#[test]
fn a_note_is_written_found_sorted_and_deleted_only_after_the_question() {
    let mut t = Test::new();
    assert!(t.page("notes").to_string().contains(notes::EMPTY));
    let form = t.page("note:new");
    t.typed("note", "title", "Trip");
    t.typed("note", "body", "Pack the map");
    assert_eq!(t.call(press(&form, "Save"))["result"], json!({ "back": true }));
    t.session.shell.core.disk.save_note(t.profile, None, "Books", "").unwrap();
    let list = t.page("notes");
    let row = found(&list, "Trip").unwrap();
    let id = t.session.shell.core.disk.notes(t.profile).unwrap().iter().find(|n| n.title == "Trip").unwrap().id;
    assert_eq!(row["opens"], format!("note:{id}"));
    assert!(found(&list, "Ask the assistant about Trip").is_none(), "AI is off");

    t.typed("notes", "query", "map");
    let hits = t.part("settingsPage");
    assert!(found(&hits, "Trip").is_some() && found(&hits, "Books").is_none());
    let sort = found(&hits, notes::Sort::ALL[1].name()).unwrap();
    t.call(sort["call"].clone());
    assert_eq!(notes::Sort::load(&t.session.shell.core.disk), notes::Sort::ALL[1]);

    let form = t.page(&format!("note:{id}"));
    assert!(form.to_string().contains("Pack the map"));
    t.typed("note", "body", "Pack the tent");
    t.call(press(&form, "Save"));
    let kept = move |t: &Test| t.session.shell.core.disk.notes(t.profile).unwrap().iter().any(|n| n.id == id && n.body == "Pack the tent");
    assert!(kept(&t));
    let list = t.page("notes");
    t.confirm(press(&list, "Delete Trip"), kept);
}

#[test]
fn a_snippet_is_saved_under_a_usable_name_and_deleted_only_after_the_question() {
    let mut t = Test::new();
    let form = t.page("snippet:new");
    t.typed("snippet", "title", "two words");
    t.typed("snippet", "body", "Hello");
    let refused = t.call(press(&form, "Save"));
    assert_ne!(refused["result"], json!({ "back": true }));
    assert!(t.session.shell.snippets().is_empty());
    assert!(t.part("settingsPage").to_string().contains("two words"), "what was typed stays");
    t.typed("snippet", "title", "hi");
    assert_eq!(t.call(press(&form, "Save"))["result"], json!({ "back": true }));
    assert_eq!(t.session.shell.expand_snippet("say ;hi").as_deref(), Some("say Hello"), "the address field knows it at once");
    let list = t.page("snippets");
    t.confirm(press(&list, "Delete ;hi"), |t| !t.session.shell.snippets().is_empty());
}

#[test]
fn nothing_written_shows_or_changes_in_a_private_space() {
    let mut t = Test::new();
    let easel = t.easel();
    let clip = t.live(PAGE);
    let note = t.session.shell.core.disk.save_note(t.profile, None, "Secret plan", "").unwrap().id;
    t.session.shell.core.disk.save_snippet(t.profile, "secret", "x").unwrap();
    t.session.shell.snippets_changed();
    t.call(json!({ "do": "private", "on": true }));
    for (page, why) in [("notes", notes::PRIVATE), ("note:new", notes::PRIVATE), ("snippets", snippets::PRIVATE), ("snippet:new", snippets::PRIVATE)] {
        let shown = t.page(page).to_string();
        assert!(shown.contains(why) && !shown.to_lowercase().contains("secret"), "{page}: {shown}");
    }
    t.page(&format!("note:{note}"));
    for call in [
        json!({ "do": "setting", "act": "saveNote", "id": "new", "confirmed": true }),
        json!({ "do": "setting", "act": "deleteNote", "id": note, "confirmed": true }),
        json!({ "do": "setting", "act": "exportNotes" }),
    ] {
        assert_eq!(effect(&t.call(call), "shareFile"), None);
    }
    assert_eq!(t.session.shell.core.disk.notes(t.profile).unwrap().len(), 1);
    let panel = t.panel("easels");
    assert_eq!((&panel["empty"], &panel["easel"], &panel["acts"]), (&json!(easel::PRIVATE), &Value::Null, &json!([])));
    assert_eq!(t.hidden(), None, "no live clip loads from a private space");
    assert_eq!(t.session.image(&format!("clip:{clip}#0")), None);
    t.call(json!({ "do": "panelAct", "act": "easelDelete", "id": easel, "confirmed": true }));
    t.call(json!({ "do": "panelAct", "act": "easelRemove", "id": clip }));
    assert_eq!(t.session.shell.core.disk.easel_items(t.profile, easel).unwrap().len(), 1);
    let menu = t.panel("menu");
    assert!(["Notes", "Snippets", "Easels", "Clip to Easel"].iter().all(|name| found(&menu, name).is_none()));
}

#[test]
fn a_snippet_is_typed_into_the_page_it_was_asked_on_but_never_at_lockdown() {
    let mut t = Test::new();
    t.session.shell.core.disk.save_snippet(t.profile, "hi", "Hello").unwrap();
    t.session.shell.snippets_changed();
    let view = t.tab();
    assert!(shows(&t.event(&view, "insertSnippet", json!({})), "insertSnippet"));
    let panel = t.panel("insertSnippet");
    let row = panel["sections"][0]["rows"][0].clone();
    assert_eq!((&row["label"], &row["detail"]), (&json!(";hi"), &json!("Hello")));
    let typed = t.call(row["call"].clone());
    assert_eq!(effect(&typed, "insertText").unwrap()["args"]["text"], "Hello");
    assert!(shows(&typed, "page"));

    assert!(shows(&t.call(json!({ "do": "insertSnippet" })), "insertSnippet"));
    t.panel("insertSnippet");
    t.event(&view, "committed", json!({ "url": "https://other.test/", "title": "Other" }));
    assert_eq!(effect(&t.call(row["call"].clone()), "insertText"), None, "the page is another one now");

    t.load("https://third.test/", true);
    assert!(!shows(&t.event(&view, "insertSnippet", json!({})), "insertSnippet"), "only the page in front asks");
    t.session.shell.set_site_level(Some(ShieldLevel::Lockdown));
    let refused = t.call(json!({ "do": "insertSnippet" }));
    assert!(!shows(&refused, "insertSnippet"));
    assert_eq!(t.session.shell.notice.as_deref(), Some(snippets::NO_INSERT));
}

#[test]
fn an_easel_holds_notes_and_clips_where_they_are_put_and_is_deleted_only_after_the_question() {
    let mut t = Test::new();
    let blank = t.panel("easels");
    assert_eq!(blank["empty"], easel::EMPTY);
    let with = |mut call: Value, text: &str| {
        call["text"] = json!(text);
        call
    };
    let new = press(&blank, "New Easel");
    t.call(with(new.clone(), "  "));
    assert!(t.session.shell.core.disk.easels(t.profile).unwrap().is_empty());
    t.call(with(new.clone(), "Trip"));
    let panel = t.part("panel");
    assert_eq!((&panel["easel"]["title"], &panel["empty"]), (&json!("Trip"), &json!(easel::EMPTY_EASEL)));
    t.call(with(press(&panel, "Add Note"), "Pack"));
    let item = |t: &mut Test| t.part("panel")["easel"]["items"][0].clone();
    let card = item(&mut t);
    assert_eq!((&card["text"], &card["image"]), (&json!("Pack"), &Value::Null));
    assert_eq!(card["acts"][0]["spoken"], "Remove, Note: Pack", "two notes do not sound the same");
    let (x, y) = (card["frame"][0].as_f64().unwrap(), card["frame"][1].as_f64().unwrap());
    let mut far = card["move"].clone();
    (far["x"], far["y"]) = (json!(60.), json!(1e9));
    t.call(far);
    let moved = item(&mut t);
    let bottom = f64::from(store::EASEL_CANVAS.1) - moved["frame"][3].as_f64().unwrap();
    assert_eq!((moved["frame"][0].as_f64(), moved["frame"][1].as_f64()), (Some(x + 60.), Some(bottom)), "a card stays on the canvas, from {y}");
    t.call(press(&moved, "Move Left"));
    assert!(item(&mut t)["frame"][0].as_f64() < moved["frame"][0].as_f64());
    t.call(press(&card, "Remove"));
    assert!(t.part("panel")["easel"]["items"].as_array().unwrap().is_empty());

    t.call(with(new, "Work"));
    let both = t.part("panel");
    assert_eq!((both["easels"].as_array().unwrap().len(), &both["easel"]["title"]), (2, &json!("Work")));
    t.call(press(&both["easels"], "Trip"));
    let trip = t.part("panel");
    assert_eq!(trip["easel"]["title"], "Trip");
    t.confirm(press(&trip, "Delete Trip"), |t| t.session.shell.core.disk.easels(t.profile).unwrap().len() == 2);
}

#[test]
fn a_page_is_clipped_at_the_size_it_is_shown_and_opens_again_from_its_card() {
    let mut t = Test::new();
    let clip = press(&t.panel("menu"), "Clip to Easel");
    let mut call = clip;
    (call["width"], call["height"]) = (json!(400), json!(800));
    let asked = t.call(call);
    let still = effect(&asked, "snapshotRect").unwrap()["args"].clone();
    assert_eq!((&still["width"], &still["height"]), (&json!(400.), &json!(800.)));
    let view = t.tab();
    t.event(&view, "snapshotRect", json!({ "seq": still["seq"], "png": picture(90) }));
    let panel = t.panel("easels");
    let card = panel["easel"]["items"][0].clone();
    assert_eq!(card["name"], "site.test");
    assert!(t.session.image(card["image"].as_str().unwrap()).is_some());
    assert!(!t.session.shell.core.disk.easel_items(t.profile, t.session.shell.core.disk.easels(t.profile).unwrap()[0].id).unwrap()[0].live);
    let before = t.session.shell.model.active;
    assert!(shows(&t.call(press(&card, "Open Page")), "page"));
    assert_ne!(t.session.shell.model.active, before);
}

#[test]
fn live_clips_are_taken_again_one_by_one_in_a_hidden_view_of_the_profile() {
    let mut t = Test::new();
    let easel = t.easel();
    let (one, two) = (t.live("https://one.test/"), t.live("https://two.test/"));
    assert_eq!(t.hidden(), None, "nothing loads before the easels open");
    let opened = t.call(json!({ "do": "panel", "id": "easels" }));
    let later = effect(&opened, "later").expect("each page has its time");
    let (name, first) = t.hidden().unwrap();
    assert_eq!(first, "https://one.test/");
    let views = t.part("views");
    let of = |kind: &str| views.as_array().unwrap().iter().find(|v| v["kind"] == kind).unwrap()["props"].clone();
    let prop = |props: &Value, name: &str| props.as_array().unwrap().iter().find(|p| p[0] == name).map(|p| p[1].clone());
    assert_eq!(prop(&of("browse"), "profile"), prop(&of("page"), "profile"), "the profile's own store");
    assert_eq!(t.part("panel")["easel"]["items"][0]["busy"], true);

    assert_eq!(t.event("live:999", "finished", json!({ "url": first }))["effects"], json!([]), "a view of another run gets nothing");
    assert_eq!(effect(&t.event(&name, "prompt", json!({ "id": 3 })), "answer").unwrap()["args"], json!({ "id": 3, "accept": false }));
    let old = t.picture(one);
    let still = effect(&t.event(&name, "finished", json!({ "url": first, "title": "One" })), "snapshotRect").unwrap()["args"].clone();
    t.event(&name, "snapshotRect", json!({ "seq": still["seq"], "png": picture(200) }));
    let since = Instant::now();
    while t.hidden().is_some_and(|(_, url)| url == "https://one.test/") {
        assert!(since.elapsed() < Duration::from_secs(10), "the picture never came");
        t.call(json!({ "do": "wake" }));
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_ne!(t.picture(one), old);
    let shown = t.part("panel")["easel"]["items"][0]["image"].clone();
    assert_eq!(shown, format!("clip:{one}#1"), "a new picture has a new name");
    assert_eq!(t.hidden().unwrap().1, "https://two.test/");
    t.call(later["call"].clone());
    assert!(t.hidden().is_some(), "the timer of the page before leaves this one alone");

    let old = t.picture(two);
    let name = t.hidden().unwrap().0;
    t.event(&name, "failed", json!({ "url": "https://two.test/" }));
    assert_eq!((t.hidden(), t.picture(two) == old), (None, true), "a page that fails keeps its picture, and the view closes");

    let refresh = press(&t.part("panel"), easel::REFRESH);
    let again = t.call(refresh.clone());
    t.call(effect(&again, "later").unwrap()["call"].clone());
    assert_eq!(t.hidden().unwrap().1, "https://two.test/", "a page that takes too long is left out");
    t.call(json!({ "do": "panel", "id": null }));
    assert_eq!(t.hidden(), None, "leaving the easels ends it");
    t.panel("easels");
    assert!(t.hidden().is_some());
    t.call(json!({ "do": "private", "on": true }));
    assert_eq!(t.hidden(), None, "so does a private space");
    assert!(t.session.shell.core.disk.easel_items(t.profile, easel).unwrap().iter().all(|i| i.kind == EaselItemKind::Clip));
}

#[test]
fn a_live_clip_never_loads_a_lockdown_site_or_the_home_network_nor_keeps_a_picture_of_one() {
    let mut t = Test::new();
    t.easel();
    let locked = t.live("https://locked.test/");
    let home = t.live("http://192.168.1.1/");
    t.load("https://locked.test/", false);
    t.session.shell.set_site_level(Some(ShieldLevel::Lockdown));
    t.panel("easels");
    assert_eq!(t.hidden(), None);
    let site = t.live("https://moves.test/");
    let old = t.picture(site);
    t.call(json!({ "do": "panel", "id": null }));
    t.panel("easels");
    let (name, _) = t.hidden().unwrap();
    let still = effect(&t.event(&name, "finished", json!({ "url": "https://locked.test/", "title": "" })), "snapshotRect");
    if let Some(still) = still {
        t.event(&name, "snapshotRect", json!({ "seq": still["args"]["seq"], "png": picture(200) }));
    }
    let since = Instant::now();
    while t.hidden().is_some() {
        assert!(since.elapsed() < Duration::from_secs(10), "the run never ended");
        t.call(json!({ "do": "wake" }));
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(t.picture(site), old, "the page it moved to is at Lockdown");
    assert!([locked, home].iter().all(|id| t.picture(*id) == old), "neither was taken again");

    t.call(json!({ "do": "panel", "id": null }));
    t.panel("easels");
    let (name, _) = t.hidden().unwrap();
    t.event(&name, "blocked", json!({ "reason": "rebuild", "url": "http://192.168.1.1/" }));
    assert_eq!(t.hidden(), None, "a view made anew loads no such address either");
}
