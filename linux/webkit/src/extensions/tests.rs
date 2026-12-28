// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::{Path, PathBuf};

use browser_core::ext_package::tree_sha256;
use serde_json::{Value, json};

use super::*;

const INSTALL: &str = "fixture01";

pub fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/tarn-ext")
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        std::fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
    }
}

pub struct Fixture {
    pub dir: tempfile::TempDir,
    pub core: Rc<Core<Data>>,
    pub profile: Id,
    pub tab: u64,
    pub path: PathBuf,
}

pub fn fixture(source: &str) -> Fixture {
    fixture_with(source, |_| {})
}

pub fn fixture_with(source: &str, prepare: impl FnOnce(&Path)) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let core = Rc::new(Core::<Data>::open(dir.path(), false));
    let profile = core.disk.profiles().unwrap()[0].id;
    core.open_profile(false, profile, || Rc::new(|_| {}));
    let space = core.disk.spaces(profile).unwrap()[0].id;
    let tab = core.disk.create_tab(space, store::TabKind::Ephemeral, None, "http://127.0.0.1/page", "Page").unwrap().id as u64;
    let path = dir.path().join("extensions").join(INSTALL).join("1");
    copy(&fixture_dir(), &path);
    prepare(&path);
    let row = InstalledExtension {
        profile_id: profile,
        install_id: INSTALL.to_owned(),
        source: source.to_owned(),
        path: path.to_string_lossy().into_owned(),
        name: "Tarn Fixture".to_owned(),
        version: "1.0".to_owned(),
        sha256: tree_sha256(&path).unwrap(),
        archive_sha256: String::new(),
        permissions: "declarativeNetRequest".to_owned(),
        enabled: true,
        all_sites: false,
        owner_id: 0,
        asset: String::new(),
        release_tag: String::new(),
        tarn_runtime: true,
        api_switches: String::new(),
    };
    core.disk.put_extension(&row).unwrap();
    with(|rt| {
        *rt = State::default();
        rt.core = Some(core.clone());
    });
    load_now(&core, profile);
    Fixture { dir, core, profile, tab, path }
}

pub fn shut_down() {
    drop(with(std::mem::take));
}

pub fn reload_now(f: &Fixture) {
    load_now(&f.core, f.profile);
}

fn load_now(core: &Core<Data>, profile: Id) {
    let seed = core.disk.profile(profile).unwrap().data_store_uuid;
    let rows = core.disk.extensions(profile).unwrap().into_iter().filter(|r| r.enabled).collect();
    apply(profile, &seed, runtime::load_rows(rows, runtime::row_dir, false, &seed, &["en".to_owned()]));
}

pub struct Attached {
    pub worlds: Vec<Rc<engine::tarn_ext::WorldScripts>>,
    pub rules: Vec<(String, String)>,
}

fn attach_tab(key: &StoreKey, tab: &str, level: ShieldLevel) -> Option<Attached> {
    let store = view::store_of(key, tab, level)?;
    with(|rt| {
        let profile = rt.profile_of(&store)?;
        let worlds = rt.rt.scripts(profile);
        (!worlds.is_empty()).then(|| Attached { worlds, rules: rt.rule_ids(profile) })
    })
}

fn attach(key: &StoreKey, tab: u64, level: ShieldLevel) -> Option<Attached> {
    attach_tab(key, &tab_prop(tab), level)
}

fn persistent(f: &Fixture) -> StoreKey {
    StoreKey::Persistent(f.core.disk.profile(f.profile).unwrap().data_store_uuid)
}

fn frame(f: &Fixture, url: &str) -> Vec<usize> {
    let world = World::for_install(INSTALL).unwrap();
    let url = Url::parse(url).unwrap();
    with(|rt| rt.gate(f.profile, f.tab, &world, &FrameNav { url: &url, top: &url, main_frame: true }))
}

pub fn asks() -> Vec<Note> {
    with(|rt| std::mem::take(&mut rt.sent)).into_iter().filter(|n| matches!(n, Note::Ask { .. })).collect()
}

#[test]
fn scripts_run_only_where_granted_after_one_prompt() {
    let f = fixture("file");
    let a = attach(&persistent(&f), f.tab, ShieldLevel::Standard).expect("a persistent tab runs the profile's extensions");
    assert_eq!(a.worlds.len(), 1);
    assert_eq!(a.worlds[0].world.name(), "tarn-ext-fixture01");
    assert!(a.rules.is_empty(), "no network rules act before a grant");
    asks();
    assert!(frame(&f, "http://127.0.0.1:8080/page").is_empty(), "nothing runs before the user answers");
    assert_eq!(asks(), [Note::Ask { profile: f.profile, tab: f.tab, install: INSTALL.into(), host: "127.0.0.1".into() }]);
    assert!(frame(&f, "http://127.0.0.1/again").is_empty());
    assert!(asks().is_empty(), "the prompt shows once per session");
    assert!(frame(&f, "https://other.test/").is_empty() && asks().is_empty(), "a host the extension does not want never asks");
    assert!(answer(f.profile, INSTALL, "127.0.0.1", true, true, f.tab));
    assert_eq!(f.core.disk.extension_hosts(f.profile, INSTALL).unwrap(), [("127.0.0.1".to_owned(), true)]);
    let a = attach(&persistent(&f), f.tab, ShieldLevel::Standard).unwrap();
    assert_eq!(frame(&f, "http://127.0.0.1:8080/page"), [0]);
    assert_eq!(a.rules.len(), 1, "the granted host gets the install's rules");
    assert!(a.rules[0].0.starts_with("tarn-ext-fixture01-") && a.rules[0].1.contains("blocked"), "{:?}", a.rules);
}

#[test]
fn private_burner_and_lockdown_views_get_nothing() {
    let f = fixture("file");
    answer(f.profile, INSTALL, "127.0.0.1", true, true, f.tab);
    assert!(attach(&StoreKey::Ephemeral("s".into()), f.tab, ShieldLevel::Standard).is_none());
    assert!(attach(&StoreKey::Burner("0123456789abcdef0123456789abcdef".into()), f.tab, ShieldLevel::Standard).is_none());
    assert!(attach_tab(&persistent(&f), &format!("true-{}", f.tab), ShieldLevel::Standard).is_none());
    assert!(attach(&persistent(&f), f.tab, ShieldLevel::Lockdown).is_none(), "a Lockdown view runs no extension");
    f.core.disk.set_site_override(f.profile, "127.0.0.1", Some(ShieldLevel::Lockdown)).unwrap();
    if let Some(rt) = f.core.profiles.borrow().get(&(false, f.profile)) {
        rt.overrides.borrow_mut().insert("127.0.0.1".into(), ShieldLevel::Lockdown);
    }
    assert!(attach(&persistent(&f), f.tab, ShieldLevel::Standard).is_some());
    assert!(frame(&f, "http://127.0.0.1/page").is_empty(), "a host at Lockdown is denied even when granted");
}

#[test]
fn a_changed_tree_turns_the_install_off_and_drops_its_grants() {
    let f = fixture("file");
    answer(f.profile, INSTALL, "127.0.0.1", true, true, f.tab);
    std::fs::write(f.path.join("content.js"), "document.title = 'tampered';").unwrap();
    load_now(&f.core, f.profile);
    let row = f.core.disk.extensions(f.profile).unwrap().remove(0);
    assert!(!row.enabled);
    assert!(f.core.disk.extension_hosts(f.profile, INSTALL).unwrap().is_empty());
    assert!(attach(&persistent(&f), f.tab, ShieldLevel::Standard).is_none());
}

fn post(f: &Fixture, json: Value) {
    message(f.profile, f.tab, "tarn-ext-fixture01", &json.to_string());
}

#[test]
fn content_scripts_store_only_on_granted_pages() {
    let f = fixture("file");
    post(&f, json!({"id": 1, "call": "storage.set", "args": [{"seen": "/page"}]}));
    assert!(f.core.disk.extension_storage(f.profile, INSTALL).unwrap().is_empty(), "an ungranted page's world is not heard");
    answer(f.profile, INSTALL, "127.0.0.1", true, false, f.tab);
    post(&f, json!({"id": 2, "call": "storage.set", "args": [{"seen": "/page"}]}));
    assert_eq!(f.core.disk.extension_storage(f.profile, INSTALL).unwrap(), [("seen".to_owned(), "\"/page\"".to_owned())]);
    post(&f, json!({"id": 3, "call": "tabs.query", "args": [{}]}));
    post(&f, json!({"id": 4, "call": "storage.set", "args": [{"other": 1}], "x": "y".repeat(2 << 20)}));
    assert_eq!(f.core.disk.extension_storage(f.profile, INSTALL).unwrap().len(), 1, "too large a message is dropped");
    tab_closed(f.tab);
    assert!(attach(&persistent(&f), f.tab, ShieldLevel::Standard).is_some());
    assert!(frame(&f, "http://127.0.0.1/page").is_empty(), "a Once grant ends with its tab");
}

#[test]
fn the_toolbar_shows_the_action_and_notes_open_tabs() {
    let f = fixture("official:fixture");
    let buttons = buttons(f.profile, Some(f.tab));
    assert_eq!(buttons.len(), 1);
    assert_eq!((buttons[0].name.as_str(), buttons[0].state.title.as_str(), buttons[0].popup), ("Tarn Fixture", "Fixture", true));
    assert_eq!(asking(f.profile, INSTALL).unwrap().badge, "Official");
    with(|rt| rt.sent.clear());
    carry_out(vec![Effect::OpenTab { profile: f.profile, url: Url::parse("https://a.test/").unwrap(), active: true }]);
    assert_eq!(with(|rt| rt.sent.clone()), [Note::OpenTab { profile: f.profile, url: Url::parse("https://a.test/").unwrap(), active: true }]);
    let _ = &f.dir;
}

#[test]
fn forgetting_site_answers_ends_this_sessions_answers_too() {
    let f = fixture("file");
    assert!(answer(f.profile, INSTALL, "127.0.0.1", true, false, f.tab));
    assert_eq!(frame(&f, "http://127.0.0.1/page"), [0]);
    asks();
    forget_answers(f.profile, INSTALL).unwrap();
    assert!(frame(&f, "http://127.0.0.1/page").is_empty(), "an Allow Once of this session is forgotten too");
    assert_eq!(asks().len(), 1, "it asks again");
    answer(f.profile, INSTALL, "127.0.0.1", true, true, f.tab);
    forget_answers(f.profile, INSTALL).unwrap();
    assert!(frame(&f, "http://127.0.0.1/page").is_empty(), "a remembered Allow is forgotten at once");
    assert!(f.core.disk.extension_hosts(f.profile, INSTALL).unwrap().is_empty());
}

pub(crate) fn set_profile_level(f: &Fixture, level: ShieldLevel) {
    f.core.disk.set_profile_shield_level(f.profile, level).unwrap();
    f.core.profiles.borrow_mut().get_mut(&(false, f.profile)).unwrap().profile.shield_level = level;
}

pub(crate) fn set_site_level(f: &Fixture, host: &str, level: Option<ShieldLevel>) {
    f.core.disk.set_site_override(f.profile, host, level).unwrap();
    let profiles = f.core.profiles.borrow();
    let mut overrides = profiles.get(&(false, f.profile)).unwrap().overrides.borrow_mut();
    match level {
        Some(level) => overrides.insert(host.into(), level),
        None => overrides.remove(host),
    };
}

fn sent() -> Vec<Note> {
    with(|rt| std::mem::take(&mut rt.sent))
}

#[test]
fn no_extension_page_opens_at_a_lockdown_profile() {
    let f = fixture("official:fixture");
    set_profile_level(&f, ShieldLevel::Lockdown);
    assert_eq!(open_page(f.profile, INSTALL, PageKind::Popup), None, "no popup opens");
    carry_out(vec![Effect::StartBackground { profile: f.profile, install_id: INSTALL.into() }]);
    assert_eq!(with(|rt| rt.rt.pages().count()), 0, "no background page starts");
    set_profile_level(&f, ShieldLevel::Standard);
    assert!(with(|rt| rt.page_spec(f.profile, INSTALL, PageKind::Popup).is_some() && rt.page_spec(f.profile, INSTALL, PageKind::Background).is_some()));
}

#[test]
fn pages_already_open_close_when_the_profile_moves_into_lockdown() {
    let f = fixture("official:fixture");
    assert!(with(|rt| rt.rt.page_opened(f.profile, INSTALL, PageKind::Background, Page(81), Instant::now())).is_none());
    assert!(with(|rt| rt.rt.page_opened(f.profile, INSTALL, PageKind::Popup, Page(82), Instant::now())).is_none());
    sent();
    set_profile_level(&f, ShieldLevel::Lockdown);
    levels_changed(f.profile);
    assert_eq!(with(|rt| rt.rt.pages().count()), 0);
    let notes = sent();
    assert!(notes.contains(&Note::PageClosed(81)) && notes.contains(&Note::PageClosed(82)), "{notes:?}");
    assert!(notes.contains(&Note::Lockdown(f.profile)), "its sign-in window closes too");
}

#[test]
fn forgetting_answers_without_the_runtime_is_an_error() {
    let f = fixture("file");
    shut_down();
    assert!(forget_answers(f.profile, INSTALL).is_err(), "nothing was forgotten, so it does not report success");
}

#[test]
fn a_changed_level_works_the_rules_out_again() {
    let f = fixture("file");
    answer(f.profile, INSTALL, "127.0.0.1", true, true, f.tab);
    let rules = || attach(&persistent(&f), f.tab, ShieldLevel::Standard).map(|a| a.rules.len());
    assert_eq!(rules(), Some(1));
    set_site_level(&f, "127.0.0.1", Some(ShieldLevel::Lockdown));
    levels_changed(f.profile);
    assert_eq!(rules(), Some(0), "a host set to Lockdown takes no extension rules");
    set_site_level(&f, "127.0.0.1", None);
    levels_changed(f.profile);
    assert_eq!(rules(), Some(1));
    set_profile_level(&f, ShieldLevel::Lockdown);
    levels_changed(f.profile);
    assert_eq!(rules(), Some(0), "a Lockdown profile takes none");
    set_profile_level(&f, ShieldLevel::Standard);
    levels_changed(f.profile);
    assert_eq!(rules(), Some(1), "leaving Lockdown brings them back");
}

#[test]
fn a_page_the_runtime_closes_or_that_fails_leaves_the_ui() {
    let f = fixture("official:fixture");
    assert!(with(|rt| rt.rt.page_opened(f.profile, INSTALL, PageKind::Background, Page(78), Instant::now())).is_none());
    sent();
    on_event(Event::PageFailed { page: 78 });
    assert!(with(|rt| rt.rt.page(f.profile, INSTALL, PageKind::Background).is_none()), "a page that failed is gone");
    assert!(sent().contains(&Note::PageClosed(78)));
    assert!(with(|rt| rt.rt.page_opened(f.profile, INSTALL, PageKind::Popup, Page(77), Instant::now())).is_none());
    let mut row = f.core.disk.extensions(f.profile).unwrap().remove(0);
    row.enabled = false;
    f.core.disk.put_extension(&row).unwrap();
    reload_now(&f);
    assert!(sent().contains(&Note::PageClosed(77)), "a popup the runtime closes leaves the panel");
}

fn background_events(effects: Effects) -> Vec<Value> {
    effects
        .into_iter()
        .filter_map(|e| match e {
            Effect::Post { target: Target::Page(PageKind::Background), json, .. } => serde_json::from_str(&json).ok(),
            _ => None,
        })
        .collect()
}

#[test]
fn a_tab_event_reaches_the_background() {
    let f = fixture("file");
    assert!(with(|rt| rt.rt.page_opened(f.profile, INSTALL, PageKind::Background, Page(90), Instant::now())).is_none());
    on_event(Event::PageMessage { page: 90, json: r#"{"id":null,"call":"ready","args":[]}"#.into() });
    assert!(background_events(with(|rt| rt.tabs_changed())).is_empty(), "the first look only records the tabs");
    let space = f.core.disk.spaces(f.profile).unwrap()[0].id;
    let created = f.core.disk.create_tab(space, store::TabKind::Ephemeral, None, "http://127.0.0.1/new", "New").unwrap().id;
    let events = background_events(with(|rt| rt.tabs_changed()));
    assert_eq!(events.len(), 1);
    assert_eq!((events[0]["event"].as_str(), events[0]["args"][0]["id"].as_i64()), (Some("tabs.onCreated"), Some(created)));
    assert!(events[0]["args"][0].get("url").is_none(), "an ungranted tab shows no address");
}

#[test]
fn a_menu_item_redraws_the_tabs_menus_and_a_choice_reaches_the_background() {
    use browser_core::tarn_ext::router::PageMenu;
    use engine::tarn_ext::MenuContext;
    let f = fixture_with("file", |dir| {
        let path = dir.join("manifest.json");
        let manifest = std::fs::read_to_string(&path).unwrap().replace("\"declarativeNetRequest\"]", "\"declarativeNetRequest\", \"contextMenus\"]");
        std::fs::write(path, manifest).unwrap();
    });
    answer(f.profile, INSTALL, "127.0.0.1", true, true, f.tab);
    assert!(with(|rt| rt.rt.page_opened(f.profile, INSTALL, PageKind::Background, Page(91), Instant::now())).is_none());
    on_event(Event::PageMessage { page: 91, json: r#"{"id":null,"call":"ready","args":[]}"#.into() });
    sent();
    let create = json!({"id": 1, "call": "contextMenus.create", "args": [{"id": "look", "title": "Look up", "contexts": ["link"]}]});
    on_event(Event::PageMessage { page: 91, json: create.to_string() });
    assert!(sent().contains(&Note::Changed), "the tabs' menus are drawn again");
    let page = Url::parse("http://127.0.0.1/page").unwrap();
    let ctx = MenuContext { page: Some(page.clone()), link: Url::parse("http://127.0.0.1/next").ok(), ..MenuContext::default() };
    assert_eq!(PageMenu::from_json(&page_menu(f.profile, &page)).entries(&ctx)[0].2[0].title, "Look up");
    assert!(page_menu(f.profile, &Url::parse("http://localhost/").unwrap()).is_null(), "no menu where the extension holds no grant");
    let tab = with(|rt| rt.tabs(f.profile).into_iter().find(|t| t.id == f.tab)).unwrap();
    let events = background_events(with(|rt| rt.call(f.profile, |rt, call| rt.menu_clicked(f.profile, INSTALL, "look", &ctx, &tab, call))));
    assert_eq!((events[0]["event"].as_str(), events[0]["args"][0]["linkUrl"].as_str()), (Some("contextMenus.onClicked"), Some("http://127.0.0.1/next")));
}

#[test]
fn the_options_page_has_a_spec_and_closes_like_the_popup() {
    let f = fixture("official:fixture");
    assert!(has_options(f.profile, INSTALL));
    let spec = with(|rt| rt.page_spec(f.profile, INSTALL, PageKind::Options)).expect("an options page opens at a profile that is not at Lockdown");
    assert!(spec.url.path().ends_with("/options.html"));
    assert!(with(|rt| rt.rt.page_opened(f.profile, INSTALL, PageKind::Options, Page(83), Instant::now())).is_none());
    popup_closed(f.profile, INSTALL, 83);
    assert!(with(|rt| rt.rt.page(f.profile, INSTALL, PageKind::Options).is_none()));
    sent();
    carry_out(vec![Effect::OpenOptions { profile: f.profile, install_id: INSTALL.into() }]);
    assert_eq!(sent(), [Note::OpenOptions { profile: f.profile, install: INSTALL.into() }]);
}

#[test]
fn extension_pages_get_the_servers_granted_to_them_and_ask_in_the_servers_words() {
    let f = fixture("official:fixture");
    let spec = || with(|rt| rt.page_spec(f.profile, INSTALL, PageKind::Popup)).unwrap();
    assert!(spec().rules.is_none() && spec().cors.is_empty(), "nothing is granted until the user grants it");
    set_server(f.profile, INSTALL, "http://127.0.0.1:8080", true).unwrap();
    assert_eq!(server_grants(f.profile, INSTALL), Some((vec!["http://127.0.0.1:8080".to_owned()], false)));
    assert!(set_server(f.profile, INSTALL, "https://elsewhere.test", true).is_err(), "a server the manifest does not list is refused");
    assert!(spec().rules.is_some(), "the page has its own rules in place of the built-in list");
    assert_eq!(spec().cors, ["http://127.0.0.1/*"]);
    set_site_level(&f, "127.0.0.1", Some(ShieldLevel::Lockdown));
    assert!(spec().rules.is_none() && spec().cors.is_empty(), "a host at Lockdown is out of reach");
    sent();
    let servers = vec!["http://127.0.0.1:8080".to_owned()];
    carry_out(vec![Effect::AskServers { profile: f.profile, install_id: INSTALL.into(), name: "Tarn Fixture".into(), request: 7, servers: servers.clone() }]);
    let (title, detail) = browser_core::tarn_ext::servers::question("Tarn Fixture", &servers);
    assert_eq!(sent(), [Note::AskServers { profile: f.profile, request: 7, title, detail }]);
}

#[test]
fn every_window_reports_the_space_it_shows() {
    let f = fixture("official:fixture");
    let first = f.core.disk.tabs(f.core.disk.spaces(f.profile).unwrap()[0].id).unwrap()[0].space_id;
    let other = f.core.disk.create_space(f.profile, "Other", "").unwrap().id;
    let tab = f.core.disk.create_tab(other, store::TabKind::Ephemeral, None, "http://127.0.0.1/other", "Other").unwrap().id as u64;
    let shown = |tab| with(|rt| rt.tabs(f.profile).into_iter().find(|t| t.id == tab).map(|t| t.shown));
    activated(1, Some(f.tab), Some(first));
    assert_eq!((shown(f.tab), shown(tab)), (Some(true), Some(false)));
    activated(2, Some(tab), Some(other));
    assert_eq!((shown(f.tab), shown(tab)), (Some(true), Some(true)), "a second window's space counts too");
    activated(1, None, None);
    assert_eq!((shown(f.tab), shown(tab)), (Some(false), Some(true)), "a private space shows no persistent tab");
    window_closed(2);
    assert_eq!(shown(tab), Some(false));
}

#[test]
fn an_extension_download_goes_to_a_tab_of_the_profile_under_its_own_number() {
    let f = fixture("file");
    sent();
    let url = Url::parse("https://files.test/a.zip").unwrap();
    let download = |request| Effect::Download { profile: f.profile, request, url: url.clone(), filename: Some("a.zip".into()) };
    carry_out(vec![download(3), download(3)]);
    let asked: Vec<u64> = sent()
        .into_iter()
        .filter_map(|n| if let Note::Download { asked, url: u, name, .. } = n { (u == url && name.as_deref() == Some("a.zip")).then_some(asked) } else { None })
        .collect();
    assert!(asked.len() == 2 && asked[0] != asked[1], "each ask has its own number, as profiles' requests may share theirs: {asked:?}");
    download_failed(asked[0]);
    download_event(&json!({ "id": "1", "state": "started", "request": asked[1] }));
    download_event(&json!({ "id": "1", "state": "finished", "name": "a.zip" }));
}

#[test]
fn execute_script_waits_for_the_tabs_view_to_answer() {
    let f = fixture_with("official:fixture", |dir| {
        let manifest = std::fs::read_to_string(dir.join("manifest.json")).unwrap().replace("\"storage\",", "\"storage\", \"scripting\",");
        std::fs::write(dir.join("manifest.json"), manifest).unwrap();
    });
    assert!(answer(f.profile, INSTALL, "127.0.0.1", true, true, f.tab));
    assert!(with(|rt| rt.rt.page_opened(f.profile, INSTALL, PageKind::Background, Page(91), Instant::now())).is_none());
    let sender = Sender { install_id: INSTALL.into(), from: From::Page(PageKind::Background), origin: None };
    let send = |json: Value| with(|rt| rt.call(f.profile, |rt, call| rt.handle(f.profile, &sender, &json.to_string(), call)));
    send(json!({"id": null, "call": "ready", "args": []}));
    let args = json!([{"target": {"tabId": f.tab}, "files": ["content.js"], "injectImmediately": true}]);
    let effects = send(json!({"id": 5, "call": "scripting.executeScript", "args": args}));
    let ran = effects.into_iter().find_map(|e| if let Effect::RunScript { tab, request, run, .. } = e { Some((tab, request, run)) } else { None });
    let (tab, request, run) = ran.expect("the tab's view runs it");
    assert_eq!((tab, run.origin.as_str()), (f.tab, "http://127.0.0.1"));
    let world = World::for_install(INSTALL).unwrap();
    carry_out(vec![Effect::RunScript { profile: f.profile, install_id: INSTALL.into(), tab, run, request }]);
    let done = background_events(with(|rt| rt.rt.script_done(f.profile, &world, request, vec![(FrameId::MAIN, Some(String::new()))], Instant::now())));
    assert_eq!(
        done.first().map(|d| (d["id"].clone(), d["result"][0]["frameId"].clone())),
        Some((json!(5), json!(0))),
        "still waiting until the view answers: {done:?}"
    );
}
