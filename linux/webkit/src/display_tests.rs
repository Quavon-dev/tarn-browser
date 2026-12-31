// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Duration;

use super::*;

const PAGE: &str = "<html><head><link rel=\"icon\" href=\"/i.png\" sizes=\"32x32\"></head><body><h1>Title</h1><div id=\"ad\" class=\"ad\">advert</div>\
    <p id=\"p\">The quick zebrafish swims past the reef while the tide turns slowly over the sand.</p></body></html>";

/// Runs `test` on a thread that never exits, so nothing thread-local on it is ever dropped:
/// WebKitGTK's run loop cleanup at thread exit can deadlock on a page that is still closing.
pub(crate) fn on_display_thread(test: impl FnOnce() + Send + std::panic::UnwindSafe + 'static) {
    let (done, result) = std::sync::mpsc::channel();
    let display = std::thread::Builder::new().name("display".into()).spawn(move || {
        let _ = done.send(std::panic::catch_unwind(|| {
            gtk::init().expect("a display");
            test();
        }));
        loop {
            std::thread::park();
        }
    });
    display.expect("a display thread");
    if let Err(panic) = result.recv().expect("the display thread reported") {
        std::panic::resume_unwind(panic);
    }
}

fn spin_until(done: impl Fn() -> bool, secs: u64) -> bool {
    let context = glib::MainContext::default();
    let end = Instant::now() + Duration::from_secs(secs);
    while !done() && Instant::now() < end {
        context.iteration(false);
        std::thread::sleep(Duration::from_millis(10));
    }
    done()
}

fn event(state: &State, name: &str) -> Option<JsonValue> {
    state.events.borrow().iter().rev().find(|(n, _)| n == name).map(|(_, d)| d.clone())
}

fn page_eval(web: &WebView, script: &str) -> String {
    let out = Rc::new(RefCell::new(None));
    let slot = out.clone();
    web.evaluate_javascript(script, None, None, None::<&webkit6::gio::Cancellable>, move |r| {
        *slot.borrow_mut() = Some(r.map(|v| v.to_str().to_string()).unwrap_or_else(|e| format!("error {e}")));
    });
    assert!(spin_until(|| out.borrow().is_some(), 20), "the page answered");
    out.take().unwrap_or_default()
}

fn view(level: ShieldLevel, profile: &str) -> Rc<State> {
    let state = Rc::new(State { container: Some(gtk::Box::new(gtk::Orientation::Vertical, 0)), ..State::default() });
    state.level.set(level);
    *state.profile.borrow_mut() = profile.to_owned();
    *state.styles.borrow_mut() = scripts::styles(&json!({ "page.test": "p { margin-top: 37px !important }" }));
    *state.theme_styles.borrow_mut() =
        scripts::theme_styles(&json!([["*", "p { padding-left: 11px !important }"], ["*.page.test", "p { margin-top: 5px !important }"]]));
    *state.zaps.borrow_mut() = scripts::zaps(&json!({ "page.test": ["div.ad"] }));
    let wanted = Build { key: StoreKey::parse(profile).unwrap(), level, lists: Vec::new() };
    *state.built.borrow_mut() = Some(wanted.clone());
    build(&state, &wanted, &[], None);
    state
}

fn open(state: &Rc<State>) -> WebView {
    let web = state.web().unwrap();
    web.load_html(PAGE, Some("http://page.test/"));
    assert!(spin_until(|| event(state, "finished").is_some(), 30), "the page loaded");
    web
}

fn ask(state: &Rc<State>, name: &str, args: JsonValue, answer: &str) -> JsonValue {
    state.events.borrow_mut().clear();
    assert!(scripts::command(state, name, &args));
    assert!(spin_until(|| event(state, answer).is_some(), 20), "{name} answered");
    event(state, answer).unwrap()
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn the_built_in_rules_are_prepared_on_the_gtk_thread_when_asked_from_another() {
    on_display_thread(|| {
        std::thread::spawn(filters::prepare_builtin).join().expect("asking from NSH's engine thread does not panic");
        assert!(spin_until(|| ShieldLevel::ALL.iter().all(|l| filters::prepared(*l)), 60), "every level's built-in rules are compiled");
    });
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_handed_off_page_moves_live_into_the_view_that_shows_its_new_tab() {
    on_display_thread(a_handed_off_page_moves_live_into_the_view_that_shows_its_new_tab_in_a_view);
}

fn shell_view(state: Rc<State>) -> (TarnWebView, gtk::Box) {
    let outer = gtk::Box::new(gtk::Orientation::Vertical, 0);
    outer.append(state.container());
    (TarnWebView(state, Some(outer.clone())), outer)
}

fn a_handed_off_page_moves_live_into_the_view_that_shows_its_new_tab_in_a_view() {
    let state = view(ShieldLevel::Standard, "burner:0123456789abcdef0123456789abcdef");
    *state.tab.borrow_mut() = "false-1-peek".to_owned();
    VIEWS.with_borrow_mut(|views| views.push(Rc::downgrade(&state)));
    let web = open(&state);
    page_eval(&web, "window.kept = 42; 'ok'");
    let (peek, _) = shell_view(state.clone());
    std::thread::spawn(|| hand_off("false-1-peek", "false-7")).join().expect("the shell hands off from NSH's engine thread");
    drop(peek);
    assert!(PARKED.with_borrow(|p| p.iter().any(|(_, s)| Rc::ptr_eq(s, &state))), "the page waits for the view of its new tab");
    assert!(web.is_muted(), "unheard while it waits");

    let (mut tab, outer) = shell_view(Rc::new(State { container: Some(gtk::Box::new(gtk::Orientation::Vertical, 0)), ..State::default() }));
    tab.set_prop("tab", Some(&json!("false-7")));
    assert!(Rc::ptr_eq(&tab.0, &state), "the new tab's view took the page over");
    assert!(!web.is_muted(), "heard again in its new view");
    assert_eq!(state.container().parent().as_ref(), Some(outer.upcast_ref::<gtk::Widget>()));
    assert_eq!(*state.tab.borrow(), "false-7");
    state.events.borrow_mut().clear();
    tab.set_prop("load", Some(&json!({ "url": "http://page.test/", "seq": 3 })));
    assert!(spin_until(|| event(&state, "finished").is_some(), 10), "the new view hears where the page is");
    assert_eq!(event(&state, "playing"), Some(json!({ "playing": false })), "and whether it plays or captures");
    assert!(!spin_until(|| event(&state, "started").is_some(), 2), "the page does not load again");
    assert_eq!(page_eval(&web, "String(window.kept)"), "42", "its script state lives on");

    hand_off("false-7", "false-9");
    let (mut other, _) = shell_view(Rc::new(State { container: Some(gtk::Box::new(gtk::Orientation::Vertical, 0)), ..State::default() }));
    other.set_prop("tab", Some(&json!("false-9")));
    assert!(Rc::ptr_eq(&other.0, &state), "a view still shown hands its page over too");

    hand_off("false-9", "false-11");
    let (mut last, _) = shell_view(Rc::new(State { container: Some(gtk::Box::new(gtk::Orientation::Vertical, 0)), ..State::default() }));
    last.set_prop("load", Some(&json!({ "url": "http://page.test/", "seq": 8 })));
    state.events.borrow_mut().clear();
    last.set_prop("tab", Some(&json!("false-11")));
    assert!(Rc::ptr_eq(&last.0, &state));
    assert!(!spin_until(|| event(&state, "started").is_some(), 2), "a load asked before the tab was named does not load it again either");

    tab.command("stop", &json!({}));
    drop(tab);
    drop(other);
    assert!(state.web().is_some(), "the views it left neither stop nor close the page");
    drop(last);
    assert!(state.web().is_none(), "the view that holds the page closes it");
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn contract_v3_scripts_run_in_the_tarn_world_and_styles_and_zaps_apply() {
    on_display_thread(contract_v3_scripts_run_in_the_tarn_world_and_styles_and_zaps_apply_in_a_view);
}

fn contract_v3_scripts_run_in_the_tarn_world_and_styles_and_zaps_apply_in_a_view() {
    let state = view(ShieldLevel::Standard, "burner:0123456789abcdef0123456789abcdef");
    let web = open(&state);
    assert!(spin_until(|| page_eval(&web, "getComputedStyle(document.getElementById('ad')).display") == "none", 20), "the zapped element is hidden");
    assert_eq!(page_eval(&web, "getComputedStyle(document.getElementById('p')).marginTop"), "37px", "the site's style sheet applies after the theme's");
    assert_eq!(page_eval(&web, "getComputedStyle(document.getElementById('p')).paddingLeft"), "11px", "the theme's every-site sheet applies");
    let found = ask(&state, "findText", json!({ "seq": 4, "query": "zebrafish" }), "textFound");
    assert_eq!(found["seq"], 4);
    assert_eq!(found["url"], "http://page.test/");
    assert!(found["snippets"][0].as_str().unwrap().contains("quick zebrafish swims"), "{found}");
    let text = ask(&state, "readText", json!({ "seq": 5, "maxChars": 30 }), "pageText");
    assert!(!text["text"].as_str().unwrap().is_empty() && text["text"].as_str().unwrap().encode_utf16().count() <= 30, "{text}");
    let links = ask(&state, "readIconLinks", json!({ "seq": 8 }), "iconLinks");
    assert!(links["text"].as_str().unwrap().starts_with("http://page.test/i.png\t32x32\n"), "{links}");
    let icon = ask(&state, "fetchIcon", json!({ "seq": 9, "page": "http://page.test/", "urls": ["http://page.test/i.png"] }), "iconData");
    assert_eq!((icon["seq"].clone(), icon["text"].clone()), (json!(9), json!("")), "only https icons are fetched");
    let elsewhere = ask(&state, "fetchIcon", json!({ "seq": 10, "page": "https://elsewhere.test/", "urls": ["https://elsewhere.test/i.png"] }), "iconData");
    assert_eq!(elsewhere["text"], "", "no fetch once the tab shows another origin");
    let probe = ask(&state, "readArticle", json!({ "seq": 6, "probe": true }), "article");
    assert_eq!(probe["text"], "", "a short page has no article");
    state.events.borrow_mut().clear();
    assert!(scripts::command(&state, "pick", &json!({ "seq": 7 })));
    spin_until(|| false, 1);
    assert_eq!(page_eval(&web, "typeof window.tarnPick"), "undefined", "the picker lives in the tarn world, not the page's");
    assert!(scripts::command(&state, "pickCancel", &JsonValue::Null));
    assert!(spin_until(|| event(&state, "picked").is_some(), 20), "a cancelled pick answers");
    assert_eq!(event(&state, "picked").unwrap()["selector"], "");
    state.events.borrow_mut().clear();
    assert!(scripts::command(&state, "pick", &json!({ "seq": 8, "rect": true })));
    spin_until(|| false, 1);
    assert!(scripts::command(&state, "pickCancel", &JsonValue::Null));
    assert!(spin_until(|| event(&state, "picked").is_some(), 20), "a cancelled rectangle pick answers");
    let picked = event(&state, "picked").unwrap();
    assert_eq!((picked["seq"].clone(), picked["rect"].clone(), picked.get("selector")), (json!(8), json!(""), None), "{picked}");
    eprintln!("v3 scripts, styles and zaps verified on {}", web.uri().unwrap_or_default());
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn insert_text_types_into_the_focused_field_only() {
    on_display_thread(insert_text_types_into_the_focused_field_only_in_a_view);
}

fn insert_text_types_into_the_focused_field_only_in_a_view() {
    let state = view(ShieldLevel::Standard, "burner:0123456789abcdef0123456789abcdef");
    let web = open(&state);
    let none = ask(&state, "insertText", json!({ "seq": 1, "text": "hello" }), "textInserted");
    assert_eq!(none, json!({ "seq": 1, "inserted": false }), "no field has the focus");
    page_eval(&web, "const t = document.createElement('textarea'); t.id = 'note'; document.body.append(t); t.focus(); 'ok'");
    let typed = ask(&state, "insertText", json!({ "seq": 2, "text": "Best,\nAda" }), "textInserted");
    assert_eq!(typed, json!({ "seq": 2, "inserted": true }));
    assert_eq!(page_eval(&web, "document.getElementById('note').value"), "Best,\nAda");
    let long = "a".repeat(browser_core::snippets::MAX_SNIPPET + 1);
    assert_eq!(ask(&state, "insertText", json!({ "seq": 3, "text": long }), "textInserted")["inserted"], false, "a longer text is refused");
    assert_eq!(page_eval(&web, "document.getElementById('note').value"), "Best,\nAda");
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn an_agent_script_answers_and_its_gate_stops_a_page_started_navigation() {
    on_display_thread(an_agent_script_answers_and_its_gate_stops_a_page_started_navigation_in_a_view);
}

fn an_agent_script_answers_and_its_gate_stops_a_page_started_navigation_in_a_view() {
    let state = view(ShieldLevel::Standard, "burner:0123456789abcdef0123456789abcdef");
    let web = open(&state);
    let answer = ask(&state, "agent", json!({ "seq": 3, "body": "return document.querySelector('h1').innerText;" }), "agentAnswer");
    assert_eq!(answer, json!({ "seq": 3, "url": "http://page.test/", "text": "Title" }));
    let guarded = |guard: &str| format!("if (!({guard})) return '';\nreturn document.querySelector('h1').innerText;");
    let here = ask(&state, "agent", json!({ "seq": 4, "body": guarded("location.origin === \"http://page.test\"") }), "agentAnswer");
    assert_eq!(here["text"], "Title", "a script bound to the page's origin runs");
    for (seq, guard) in [(5, "location.origin === \"http://other.test\""), (6, "location.origin === \"null\" && location.href === \"about:blank\"")] {
        let elsewhere = ask(&state, "agent", json!({ "seq": seq, "body": guarded(guard) }), "agentAnswer");
        assert_eq!(elsewhere["text"], "", "a script checked for another page answers nothing here: {guard}");
    }
    let site = browser_core::agent::site_of(&Url::parse("http://page.test/").unwrap()).unwrap();
    *state.agent_sites.borrow_mut() = Some(HashSet::from([site]));
    let click = |href: &str| format!("const a = document.createElement('a'); a.href = '{href}'; document.body.append(a); a.click(); 'ok'");
    let decided = |state: &State, url: &str| state.events.borrow().iter().any(|(n, d)| n == "decided" && d["url"] == url);
    state.events.borrow_mut().clear();
    page_eval(&web, &click("http://page.test/next"));
    assert!(spin_until(|| decided(&state, "http://page.test/next"), 20), "the allowed link reached the policy");
    assert!(event(&state, "agentHeld").is_none(), "a link to an allowed site goes through: {:?}", state.events.borrow());
    spin_until(|| event(&state, "finished").is_some() || event(&state, "failed").is_some(), 30);
    state.events.borrow_mut().clear();
    web.load_html(PAGE, Some("http://page.test/"));
    assert!(spin_until(|| event(&state, "finished").is_some(), 30), "the page loaded");
    state.events.borrow_mut().clear();
    page_eval(&web, &click("http://other.test/away"));
    assert!(spin_until(|| event(&state, "agentHeld").is_some(), 20), "a click run from outside the page is held: {:?}", state.events.borrow());
    assert_eq!(event(&state, "agentHeld").unwrap(), json!({ "url": "http://other.test/away" }));
    spin_until(|| false, 1);
    assert_eq!(web.uri().unwrap_or_default(), "http://page.test/", "the held navigation never loaded");
    assert!(event(&state, "started").is_none(), "{:?}", state.events.borrow());
    state.events.borrow_mut().clear();
    web.load_html("<html><body><script>location.href = 'http://other.test/script'</script></body></html>", Some("http://page.test/"));
    assert!(spin_until(|| decided(&state, "http://other.test/script"), 20), "the page's own navigation reached the policy");
    spin_until(|| false, 1);
    assert_eq!(web.uri().unwrap_or_default(), "http://page.test/", "the refused navigation never loaded");
    assert!(event(&state, "agentHeld").is_none(), "a navigation that may be a frame's is cancelled without asking");
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_signed_in_snapshot_shows_only_values_the_agent_set() {
    on_display_thread(a_signed_in_snapshot_shows_only_values_the_agent_set_in_a_view);
}

fn a_signed_in_snapshot_shows_only_values_the_agent_set_in_a_view() {
    use engine::agent_scripts::{Act, AgentScript};
    let state = view(ShieldLevel::Standard, "burner:0123456789abcdef0123456789abcdef");
    let web = open(&state);
    let html = "<html><body><input id=\"a\" value=\"me@x.test\"><select id=\"s\"><option value=\"one\">One</option><option value=\"two\">Two</option></select><input id=\"c\">\
        <script>const a = document.getElementById('a'), was = a.value; a.addEventListener('input', () => { a.value = was.toUpperCase(); });\
        const s = document.getElementById('s'); s.addEventListener('change', () => { s.value = 'one'; });</script></body></html>";
    state.events.borrow_mut().clear();
    web.load_html(html, Some("http://page.test/"));
    assert!(spin_until(|| event(&state, "finished").is_some(), 30), "the page loaded");
    let run = |seq: u32, script: AgentScript| {
        ask(&state, "agent", json!({ "seq": seq, "body": script.source() }), "agentAnswer")["text"].as_str().unwrap_or_default().to_owned()
    };
    let act = |target, act| AgentScript::Act { target, act, confirmed: false, submits: true, trusted: false };
    let first = run(1, AgentScript::Snapshot { signed_in: true });
    assert!(first.contains("[3] textbox") && !first.contains("me@x"), "the filled field is hidden from the start: {first}");
    assert_eq!(run(2, act(1, Act::Type { text: "agent", submit: false })), "ok");
    assert_eq!(run(3, act(2, Act::Select("two"))), "ok");
    assert_eq!(run(4, act(3, Act::Type { text: "mine", submit: false })), "ok");
    let snapshot = run(5, AgentScript::Snapshot { signed_in: true });
    assert!(!snapshot.contains("ME@X") && !snapshot.contains("me@x"), "a value a page handler restored stays hidden: {snapshot}");
    assert!(snapshot.contains("value=(hidden) options="), "a select the page set back stays hidden: {snapshot}");
    assert!(snapshot.contains("value=\"mine\""), "the agent's own value shows: {snapshot}");
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn what_one_call_leaves_is_there_for_the_next_in_a_page_with_no_script_of_tarns() {
    on_display_thread(|| {
        let state = Rc::new(State { container: Some(gtk::Box::new(gtk::Orientation::Vertical, 0)), ..State::default() });
        let key = StoreKey::parse("burner:0123456789abcdef0123456789abcdef").unwrap();
        build(&state, &Build { key, level: ShieldLevel::Standard, lists: Vec::new() }, &[], None);
        let web = open(&state);
        state.events.borrow_mut().clear();
        web.load_html("<h1>page</h1>", Some("http://page.test/"));
        assert!(spin_until(|| event(&state, "finished").is_some(), 30), "the page loaded");
        let run =
            |seq: u32, body: &str| ask(&state, "agent", json!({ "seq": seq, "body": body }), "agentAnswer")["text"].as_str().unwrap_or_default().to_owned();
        assert_eq!(run(1, "window.left = 'here'; return 'left';"), "left");
        spin_until(|| false, 1);
        assert_eq!(run(2, "return String(window.left);"), "here");
    });
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_look_waits_for_the_page_and_a_paste_fills_only_a_one_line_field() {
    on_display_thread(a_look_waits_for_the_page_and_a_paste_fills_only_a_one_line_field_in_a_view);
}

fn a_look_waits_for_the_page_and_a_paste_fills_only_a_one_line_field_in_a_view() {
    use engine::agent_scripts::{Act, AgentScript};
    let state = view(ShieldLevel::Standard, "burner:0123456789abcdef0123456789abcdef");
    let web = open(&state);
    let html = "<html><body><p id=\"t\">Hello there</p><label>Key <input id=\"k\"></label><input type=\"password\" id=\"p\"><textarea id=\"a\"></textarea>\
        <button id=\"b\" onclick=\"setTimeout(() => { this.textContent = 'Saved'; }, 50)\">Save</button></body></html>";
    state.events.borrow_mut().clear();
    web.load_html(html, Some("http://page.test/"));
    assert!(spin_until(|| event(&state, "finished").is_some(), 30), "the page loaded");
    let run = |seq: u32, body: String| ask(&state, "agent", json!({ "seq": seq, "body": body }), "agentAnswer")["text"].as_str().unwrap_or_default().to_owned();
    let look = |change, ms| AgentScript::Look { signed_in: false, change, ms }.source();
    let act = |target, act| AgentScript::Act { target, act, confirmed: false, submits: false, trusted: false }.source();
    let first = run(1, look(false, 2000));
    assert!(first.starts_with("Document: ") && first.contains("[1] textbox \"Key\"") && first.contains("button \"Save\""), "{first}");
    assert_eq!(run(2, look(true, 300)), "same", "a wait for changes on a still page says so");
    assert_eq!(run(3, act(4, Act::Click)), "ok");
    let changed = run(4, look(true, 2000));
    assert!(changed.starts_with("Document: ") && changed.contains("Saved"), "the change a click led to: {changed}");
    let wait = run(5, AgentScript::Wait { text: Some("Saved") }.source());
    assert!(wait.starts_with('1') && wait.contains("Saved"), "{wait}");
    assert_eq!(run(6, act(2, Act::Paste("pw-secret-1"))), "refused:password");
    assert!(run(7, act(3, Act::Paste("pw-secret-1"))).starts_with("error:not a one-line text field"));
    let clean = run(8, AgentScript::Sensitive { signed_in: false }.source());
    assert!(clean.starts_with("0:") && clean.contains("Saved") && clean.contains('\u{3}'), "{clean}");
    assert_eq!(run(9, act(1, Act::Paste("sk-0123456789abcdef0123"))), "ok");
    assert_eq!(run(10, "return document.getElementById('k').value;".into()), "sk-0123456789abcdef0123");
    assert!(run(11, AgentScript::Sensitive { signed_in: false }.source()).starts_with("1:"), "a pasted field counts as a secret field");
    let backspace = Act::Key { key: "Backspace", ctrl: false, alt: false, shift: false, meta: false };
    assert!(run(12, act(0, backspace)).contains("pasted secret"), "a pasted secret is not read back key by key");
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn fill_hover_and_keys_act_and_allow_all_lifts_only_the_questions() {
    on_display_thread(fill_hover_and_keys_act_and_allow_all_lifts_only_the_questions_in_a_view);
}

fn fill_hover_and_keys_act_and_allow_all_lifts_only_the_questions_in_a_view() {
    use engine::agent_scripts::{Act, AgentScript};
    let state = view(ShieldLevel::Standard, "burner:0123456789abcdef0123456789abcdef");
    let web = open(&state);
    let html = "<html><body><form id=\"f\"><input id=\"n\"><select id=\"s\"><option value=\"one\">One</option><option value=\"two\">Two</option></select>\
        <input type=\"checkbox\" id=\"c\"><input type=\"password\" id=\"p\" value=\"secret\"></form><button id=\"b\">Menu</button><input id=\"e\" value=\"abc\"><input type=\"radio\" id=\"r\" name=\"g\" checked><p id=\"out\"></p>\
        <script>const out = document.getElementById('out'); document.getElementById('b').addEventListener('mouseenter', () => { out.textContent += 'hover;'; });\
        document.getElementById('f').addEventListener('submit', e => { e.preventDefault(); out.textContent += 'submitted;'; });\
        addEventListener('keydown', e => { if (e.ctrlKey && e.key === 'k') out.textContent += 'ctrl-k;'; });</script></body></html>";
    state.events.borrow_mut().clear();
    web.load_html(html, Some("http://page.test/"));
    assert!(spin_until(|| event(&state, "finished").is_some(), 30), "the page loaded");
    let run = |seq: u32, body: String| ask(&state, "agent", json!({ "seq": seq, "body": body }), "agentAnswer")["text"].as_str().unwrap_or_default().to_owned();
    let act = |act, trusted| AgentScript::Act { target: 0, act, confirmed: false, submits: false, trusted }.source();
    let snapshot = run(1, AgentScript::Snapshot { signed_in: false }.source());
    assert!(snapshot.contains("[1] textbox") && snapshot.contains("[3] checkbox") && snapshot.contains("[5] button \"Menu\""), "{snapshot}");
    let fields = [(1, "Ada".to_string()), (2, "Two".to_string()), (3, "true".to_string())];
    let password = [(4, "x".to_string())];
    let radio = [(7, "false".to_string())];
    let typo = [(1, "Bob".to_string()), (3, "flase".to_string())];
    let submit = [(1, "Ada".to_string())];
    assert_eq!(run(2, act(Act::Fill { fields: &fields, submit: false }, false)), "confirm", "a filled password field makes a select or checkbox ask");
    assert_eq!(run(3, act(Act::Fill { fields: &fields, submit: false }, true)), "ok", "Allow All does not ask");
    let values = "const v = id => document.getElementById(id); return [v('n').value, v('s').value, v('c').checked, v('out').textContent].join();";
    assert_eq!(run(4, values.into()), "Ada,two,true,");
    assert_eq!(run(5, act(Act::Fill { fields: &password, submit: false }, true)), "refused:password", "Allow All never types passwords");
    let key = |key, ctrl| Act::Key { key, ctrl, alt: false, shift: false, meta: false };
    assert_eq!(run(6, act(key("z", false), false)), "ok");
    assert_eq!(run(7, act(key("k", true), false)), "confirm", "a shortcut asks while the password field holds a value");
    assert_eq!(run(70, act(key("k", true), true)), "ok");
    assert_eq!(run(8, AgentScript::Act { target: 5, act: Act::Hover, confirmed: false, submits: false, trusted: false }.source()), "ok");
    assert_eq!(run(9, values.into()), "Adaz,two,true,ctrl-k;hover;");
    let edit = "const e = document.getElementById('e'); e.focus(); e.setSelectionRange(1, 2); return 'x';";
    assert_eq!(run(90, edit.into()), "x");
    assert_eq!(run(91, act(key("x", false), false)), "ok");
    assert_eq!(run(92, act(key("Delete", false), false)), "ok");
    assert_eq!(run(93, "return document.getElementById('e').value;".into()), "ax", "a character replaces the selection and Delete removes the next one");
    assert_eq!(run(94, act(Act::Fill { fields: &radio, submit: false }, true)), "ok");
    assert_eq!(run(95, "return String(document.getElementById('r').checked);".into()), "false", "a radio can be cleared");
    assert_eq!(run(96, act(Act::Fill { fields: &typo, submit: false }, true)), "error:element 3 takes true or false");
    assert_eq!(run(97, values.into()), "Adaz,two,true,ctrl-k;hover;", "a bad toggle writes nothing");
    assert_eq!(run(10, act(Act::Fill { fields: &submit, submit: true }, false)), "confirm", "submitting asks while the password field holds a value");
    assert_eq!(run(11, act(Act::Fill { fields: &submit, submit: true }, true)), "ok");
    assert_eq!(run(12, values.into()), "Ada,two,true,ctrl-k;hover;submitted;");
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn an_element_keeps_its_number_in_later_snapshots_of_its_document() {
    on_display_thread(an_element_keeps_its_number_in_later_snapshots_of_its_document_in_a_view);
}

fn an_element_keeps_its_number_in_later_snapshots_of_its_document_in_a_view() {
    use engine::agent_scripts::AgentScript;
    let state = view(ShieldLevel::Standard, "burner:0123456789abcdef0123456789abcdef");
    let web = open(&state);
    state.events.borrow_mut().clear();
    web.load_html("<html><body><button>One</button><button>Two</button></body></html>", Some("http://page.test/"));
    assert!(spin_until(|| event(&state, "finished").is_some(), 30), "the page loaded");
    let run = |seq: u32, body: String| ask(&state, "agent", json!({ "seq": seq, "body": body }), "agentAnswer")["text"].as_str().unwrap_or_default().to_owned();
    let first = run(1, AgentScript::Snapshot { signed_in: false }.source());
    assert!(first.starts_with("Document: ") && first.contains("[1] button \"One\"") && first.contains("[2] button \"Two\""), "{first}");
    assert_eq!(run(2, "const b = document.createElement('button'); b.textContent = 'New'; document.body.prepend(b); return 'x';".into()), "x");
    let second = run(3, AgentScript::Snapshot { signed_in: false }.source());
    assert!(second.contains("[1] button \"One\"") && second.contains("[2] button \"Two\"") && second.contains("[3] button \"New\""), "{second}");
    assert_eq!(first.lines().next(), second.lines().next(), "the same document token");
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn an_allowed_upload_reaches_the_pages_file_field_and_nothing_else() {
    on_display_thread(an_allowed_upload_reaches_the_pages_file_field_and_nothing_else_in_a_view);
}

fn an_allowed_upload_reaches_the_pages_file_field_and_nothing_else_in_a_view() {
    use engine::agent_scripts::{Act, AgentScript};
    let state = view(ShieldLevel::Standard, "burner:0123456789abcdef0123456789abcdef");
    let web = open(&state);
    let html = "<html><body><input type=\"file\" id=\"f\"><input id=\"t\"><p id=\"out\"></p>\
        <script>const f = document.getElementById('f'); f.addEventListener('change', async () => { const x = f.files[0];\
        document.getElementById('out').textContent = x.name + ':' + x.size + ':' + x.type + ':' + await x.text(); });</script></body></html>";
    state.events.borrow_mut().clear();
    web.load_html(html, Some("http://page.test/"));
    assert!(spin_until(|| event(&state, "finished").is_some(), 30), "the page loaded");
    let run = |seq: u32, body: String| ask(&state, "agent", json!({ "seq": seq, "body": body }), "agentAnswer")["text"].as_str().unwrap_or_default().to_owned();
    let snapshot = run(1, AgentScript::Snapshot { signed_in: false }.source());
    assert!(snapshot.contains("[2]"), "{snapshot}");
    let upload = |target| {
        AgentScript::Act { target, act: Act::Upload { name: "cv.txt", mime: "text/plain", data: "aGk=" }, confirmed: true, submits: false, trusted: false }
            .source()
    };
    assert_eq!(run(2, upload(2)), "error:not a file field");
    assert_eq!(run(3, upload(1)), "ok");
    let out = std::cell::RefCell::new(String::new());
    spin_until(
        || {
            *out.borrow_mut() = run(4, "return document.getElementById('out').textContent;".into());
            !out.borrow().is_empty()
        },
        20,
    );
    assert_eq!(out.into_inner(), "cv.txt:2:text/plain:hi", "the page heard the change");
    assert_eq!(run(5, "document.getElementById('f').value = ''; history.pushState({}, '', '/next'); return 'x';".into()), "x");
    let guarded = format!("if (!(location.href === \"http://page.test/\")) return '';\n{}", upload(1));
    assert_eq!(run(6, guarded), "", "a same-document navigation since the check gets nothing");
    assert_eq!(run(7, "return String(document.getElementById('f').files.length);".into()), "0", "the field stays empty");
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_point_acts_only_in_its_screenshots_view_and_asks_like_a_click() {
    on_display_thread(a_point_acts_only_in_its_screenshots_view_and_asks_like_a_click_in_a_view);
}

fn a_point_acts_only_in_its_screenshots_view_and_asks_like_a_click_in_a_view() {
    use engine::agent_scripts::{Act, AgentScript};
    let window = gtk::Window::new();
    let state = view(ShieldLevel::Standard, "burner:0123456789abcdef0123456789abcdef");
    window.set_child(Some(state.container()));
    window.set_default_size(800, 600);
    window.present();
    let web = open(&state);
    assert!(spin_until(|| web.is_mapped(), 10), "the page is on screen, where it has a size");
    let html = "<html><body style=\"margin:0;height:3000px\"><form style=\"margin:0\" onsubmit=\"document.title = 'sent'; return false\">\
        <button onclick=\"event.preventDefault(); document.title = 'sent'\" style=\"display:block;width:200px;height:100px\"><x-in></x-in></button></form>\
        <script>customElements.define('x-in', class extends HTMLElement { constructor() { super();\
        this.attachShadow({ mode: 'open' }).innerHTML = '<span style=\"display:block;width:200px;height:100px\"></span>'; } });</script>\
        <div id=\"d\" style=\"width:200px;height:100px\" onclick=\"this.textContent = 'hit'\"></div>\
        <iframe style=\"display:block;width:200px;height:100px;border:0\"></iframe>\
        <form style=\"margin:0\"><my-btn><span style=\"display:block;width:200px;height:100px\"></span></my-btn></form>\
        <script>customElements.define('my-btn', class extends HTMLElement { constructor() { super();\
        this.attachShadow({ mode: 'open' }).innerHTML = '<button onclick=\"event.preventDefault()\"><slot></slot></button>'; } });</script>\
        <sh-form></sh-form><script>customElements.define('sh-form', class extends HTMLElement { constructor() { super();\
        this.attachShadow({ mode: 'open' }).innerHTML = '<form onsubmit=\"return false\"><div style=\"width:200px;height:100px\"\
        onclick=\"this.parentNode.requestSubmit()\"></div></form>'; } });</script>\
        <sh-box></sh-box><script>customElements.define('sh-box', class extends HTMLElement { constructor() { super();\
        this.attachShadow({ mode: 'open' }).innerHTML = '<div style=\"width:200px;height:100px;overflow:auto\"><div style=\"height:1000px\"></div></div>'; } });\
        </script></body></html>";
    state.events.borrow_mut().clear();
    web.load_html(html, Some("http://page.test/"));
    assert!(spin_until(|| event(&state, "finished").is_some(), 30), "the page loaded");
    let run = |seq: u32, body: String| ask(&state, "agent", json!({ "seq": seq, "body": body }), "agentAnswer")["text"].as_str().unwrap_or_default().to_owned();
    let doc = doc_of(&run(1, AgentScript::Sensitive { signed_in: false }.source()));
    let width = run(2, "return String(innerWidth);".into()).parse::<u32>().unwrap();
    let point = |y: u32, confirmed: bool| {
        AgentScript::Act { target: 0, act: Act::Point { x: 10, y, to: None, width, doc: &doc }, confirmed, submits: true, trusted: false }.source()
    };
    assert_eq!(run(3, point(150, false)), "ok");
    assert_eq!(run(4, "return document.getElementById('d').textContent;".into()), "hit", "the element at the point heard the click");
    assert_eq!(run(5, point(250, false)), "error:the point is inside a frame Tarn cannot reach");
    assert_eq!(run(15, point(350, false)), "confirm", "text slotted into a shadow submit button asks too");
    assert_eq!(run(16, point(450, false)), "confirm", "a submit inside a shadow root is caught too");
    assert_eq!(run(6, point(50, false)), "confirm", "a form's button asks first, also hit inside an open shadow root in it");
    let cover = "const b = document.createElement('button'); b.id = 'o'; b.style.cssText = 'position:fixed;left:0;top:0;width:50px;height:100px';\
        document.forms[0].append(b); return 'x';";
    assert_eq!(run(11, cover.into()), "x");
    assert!(
        run(12, point(50, true)).starts_with("error:the page changed since the user was asked"),
        "an allowed point clicks only what the user was asked about"
    );
    assert_eq!(run(13, "const t = document.title; document.getElementById('o').remove(); return t;".into()), "", "nothing was sent");
    assert_eq!(run(14, point(50, false)), "confirm");
    assert_eq!(run(7, point(50, true)), "ok");
    assert_eq!(run(8, "return document.title;".into()), "sent");
    let frames = "await new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));";
    assert_eq!(run(9, format!("scrollTo(0, 40); {frames} scrollTo(0, 0); {frames} return String(scrollY);")), "0");
    assert!(
        run(10, point(150, false)).starts_with("error:the page changed, scrolled or resized"),
        "a scroll since the screenshot refuses the point, also back"
    );
    let again = doc_of(&run(17, AgentScript::Sensitive { signed_in: false }.source()));
    let point_again = || {
        AgentScript::Act { target: 0, act: Act::Point { x: 10, y: 150, to: None, width, doc: &again }, confirmed: false, submits: true, trusted: false }
            .source()
    };
    assert_eq!(run(18, point_again()), "ok");
    assert_eq!(run(19, format!("document.querySelector('sh-box').shadowRoot.firstChild.scrollTop = 60; {frames} return 'x';")), "x");
    assert!(run(20, point_again()).starts_with("error:the page changed, scrolled or resized"), "a box scrolled inside a shadow root refuses the point too");
    let third = doc_of(&run(21, AgentScript::Sensitive { signed_in: false }.source()));
    let point_third = || {
        AgentScript::Act { target: 0, act: Act::Point { x: 10, y: 150, to: None, width, doc: &third }, confirmed: false, submits: true, trusted: false }
            .source()
    };
    assert_eq!(run(22, point_third()), "ok");
    assert_eq!(run(23, "document.body.append(document.createElement('div')); document.body.lastChild.attachShadow({ mode: 'open' }); return 'x';".into()), "x");
    assert!(
        run(24, point_third()).starts_with("error:the page changed, scrolled or resized"),
        "a shadow root added since the screenshot refuses the point, as its scrolls are not watched yet"
    );
    let fourth = doc_of(&run(25, AgentScript::Sensitive { signed_in: false }.source()));
    let point_fourth = || {
        AgentScript::Act { target: 0, act: Act::Point { x: 10, y: 150, to: None, width, doc: &fourth }, confirmed: false, submits: true, trusted: false }
            .source()
    };
    assert_eq!(run(26, point_fourth()), "ok");
    let swap = "document.body.lastChild.remove(); document.body.append(document.createElement('div')); document.body.lastChild.attachShadow({ mode: 'open' }); return 'x';";
    assert_eq!(run(27, swap.into()), "x");
    assert!(
        run(28, point_fourth()).starts_with("error:the page changed, scrolled or resized"),
        "a shadow root swapped for another since the screenshot refuses the point too"
    );
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_drag_moves_like_a_mouse_through_what_follows_it() {
    on_display_thread(a_drag_moves_like_a_mouse_through_what_follows_it_in_a_view);
}

/// The document token of a `Sensitive` answer for a page without a filled secret field.
fn doc_of(answer: &str) -> String {
    answer.strip_prefix("0:").and_then(|shown| shown.rsplit_once('\u{3}')).expect("no secret field").1.to_owned()
}

fn a_drag_moves_like_a_mouse_through_what_follows_it_in_a_view() {
    use engine::agent_scripts::{Act, AgentScript};
    let window = gtk::Window::new();
    let state = view(ShieldLevel::Standard, "burner:0123456789abcdef0123456789abcdef");
    window.set_child(Some(state.container()));
    window.set_default_size(800, 600);
    window.present();
    let web = open(&state);
    assert!(spin_until(|| web.is_mapped(), 10), "the page is on screen, where it has a size");
    let html = "<html><body style=\"margin:0\"><div style=\"position:relative;width:400px;height:40px\">\
        <div id=\"t\" style=\"position:absolute;left:0;top:10px;width:20px;height:20px\"></div></div>\
        <div id=\"d\" style=\"position:absolute;left:300px;top:100px;width:50px;height:50px\"></div>\
        <form onsubmit=\"return false\"><button id=\"s\" style=\"position:absolute;left:300px;top:300px;width:60px;height:40px;display:none\"></button></form>\
        <script>const t = document.getElementById('t'); let on = false;\
        t.addEventListener('pointerdown', () => { on = true; }); t.addEventListener('pointermove', e => { if (on) t.style.left = (e.clientX - 10) + 'px'; });\
        t.addEventListener('pointerup', e => { on = false; t.dataset.up = Math.round(e.clientX); });\
        document.getElementById('d').addEventListener('pointerup', () => { document.title = 'dropped'; });\
        const s = document.getElementById('s'); document.addEventListener('pointermove', e => { if (e.clientY > 250) s.style.display = 'block'; });\
        s.addEventListener('pointerup', () => { s.dataset.up = 'yes'; }); document.addEventListener('pointerup', e => { document.body.dataset.up = e.target.localName; });\
        </script></body></html>";
    state.events.borrow_mut().clear();
    web.load_html(html, Some("http://page.test/"));
    assert!(spin_until(|| event(&state, "finished").is_some(), 30), "the page loaded");
    let run = |seq: u32, body: String| ask(&state, "agent", json!({ "seq": seq, "body": body }), "agentAnswer")["text"].as_str().unwrap_or_default().to_owned();
    let width = run(1, "return String(innerWidth);".into()).parse::<u32>().unwrap();
    let drag = |seq: u32, from: (u32, u32), to: (u32, u32)| {
        let doc = doc_of(&run(seq, AgentScript::Sensitive { signed_in: false }.source()));
        let act = Act::Point { x: from.0, y: from.1, to: Some(to), width, doc: &doc };
        run(seq + 1, AgentScript::Act { target: 0, act, confirmed: false, submits: true, trusted: false }.source())
    };
    assert_eq!(drag(2, (10, 20), (200, 20)), "ok");
    assert_eq!(run(4, "return t.style.left + ' ' + t.dataset.up;".into()), "190px 200", "a thumb that follows the pointer stays under it to the release");
    assert_eq!(drag(5, (100, 120), (320, 120)), "ok");
    assert_eq!(run(7, "return document.title;".into()), "dropped", "the element under the release gets it");
    assert_eq!(drag(8, (10, 320), (320, 320)), "ok");
    assert_eq!(
        run(10, "return (s.dataset.up || 'no') + ' ' + document.body.dataset.up;".into()),
        "no body",
        "a submit button the page put under the release during the drag does not get it; the element checked before does"
    );
}

#[test]
fn the_agent_gate_reports_only_a_known_main_frame_navigation() {
    let state = State::default();
    let away = Url::parse("https://other.test/away").unwrap();
    assert!(!agent_held(&state, &away, true, true), "no gate outside an agent's window");
    *state.agent_sites.borrow_mut() = Some(HashSet::from(["page.test".to_owned()]));
    assert!(!agent_held(&state, &Url::parse("https://www.page.test/").unwrap(), true, true), "an allowed site goes through");
    assert!(!agent_held(&state, &away, false, true), "the shell's own load goes through");
    assert!(agent_held(&state, &away, true, false) && event(&state, "agentHeld").is_none(), "a frame's or a script's is only cancelled");
    assert!(agent_held(&state, &away, true, true));
    assert_eq!(event(&state, "agentHeld").unwrap(), json!({ "url": "https://other.test/away" }));
}

#[test]
fn a_sign_in_window_stops_at_its_redirect_host_only() {
    let state = State::default();
    let back = Url::parse("https://abc.chromiumapp.org/cb?code=1").unwrap();
    assert!(!auth_stopped(&state, &back, true), "no stop outside a sign-in window");
    *state.auth_redirect.borrow_mut() = Some("https://abc.chromiumapp.org/".to_owned());
    assert!(!auth_stopped(&state, &Url::parse("https://login.test/").unwrap(), true));
    assert!(
        auth_stopped(&state, &Url::parse("http://abc.chromiumapp.org/").unwrap(), false) && event(&state, "authStop").is_none(),
        "a frame's is only cancelled"
    );
    assert!(auth_stopped(&state, &back, true));
    assert_eq!(event(&state, "authStop").unwrap(), json!({ "url": "https://abc.chromiumapp.org/cb?code=1" }));
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn ask_assistant_reads_the_selection_with_its_command_but_never_a_secret_field() {
    on_display_thread(ask_assistant_reads_the_selection_with_its_command_but_never_a_secret_field_in_a_view);
}

fn ask_assistant_reads_the_selection_with_its_command_but_never_a_secret_field_in_a_view() {
    let state = view(ShieldLevel::Standard, "burner:0123456789abcdef0123456789abcdef");
    let web = open(&state);
    let asked = |command: Option<&str>| {
        state.events.borrow_mut().clear();
        scripts::ask_selection(&state, command.map(str::to_owned));
        assert!(spin_until(|| event(&state, "assistantSelection").is_some(), 20), "the selection was read");
        event(&state, "assistantSelection").unwrap()
    };
    page_eval(&web, "getSelection().selectAllChildren(document.getElementById('p')); 'ok'");
    let read = asked(Some("Explain"));
    assert!(read["text"].as_str().unwrap().starts_with("The quick zebrafish"), "{read}");
    assert_eq!(read["command"], "Explain");
    assert!(read["url"].as_str().is_some_and(|u| !u.is_empty()));
    assert_eq!(asked(None)["command"], JsonValue::Null);
    page_eval(
        &web,
        "const f = document.createElement('input'); f.type = 'password'; f.value = 'typed value'; document.body.append(f); f.focus(); f.select(); 'ok'",
    );
    assert_eq!(asked(None)["text"], "", "a password field's text never reaches the assistant");
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn the_selection_is_read_but_never_from_a_secret_field() {
    on_display_thread(the_selection_is_read_but_never_from_a_secret_field_in_a_view);
}

fn the_selection_is_read_but_never_from_a_secret_field_in_a_view() {
    let state = view(ShieldLevel::Standard, "burner:0123456789abcdef0123456789abcdef");
    let web = open(&state);
    page_eval(&web, "getSelection().selectAllChildren(document.getElementById('p')); 'ok'");
    let read = ask(&state, "readSelection", json!({ "seq": 1 }), "selection");
    assert!(read["text"].as_str().unwrap().starts_with("The quick zebrafish"), "{read}");
    for (field, autocomplete) in [("input", "one-time-code"), ("input", "section-a cc-number"), ("textarea", "new-password")] {
        page_eval(
            &web,
            &format!(
                "(() => {{ const host = document.createElement('div'); document.body.append(host);
                 const f = host.attachShadow({{ mode: 'open' }}).appendChild(document.createElement('{field}'));
                 f.setAttribute('autocomplete', '{autocomplete}'); f.value = '4111111111111111'; f.focus(); f.select(); return 'ok'; }})()"
            ),
        );
        assert_eq!(ask(&state, "readSelection", json!({ "seq": 2 }), "selection")["text"], "", "{field} {autocomplete}");
    }
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_page_says_what_sleep_would_lose_and_scrolls_back_but_not_under_lockdown() {
    on_display_thread(a_page_says_what_sleep_would_lose_and_scrolls_back_but_not_under_lockdown_in_a_view);
}

fn a_page_says_what_sleep_would_lose_and_scrolls_back_but_not_under_lockdown_in_a_view() {
    let state = view(ShieldLevel::Standard, "burner:0123456789abcdef0123456789abcdef");
    let web = open(&state);
    page_eval(&web, "document.body.style.height = '5000px'; 'ok'");
    assert!(scripts::command(&state, "scrollTo", &json!({ "x": 0.0, "y": 700.0 })));
    assert!(spin_until(|| page_eval(&web, "String(scrollY)") == "700", 20), "the page scrolled back to the offset");
    let keep = ask(&state, "readKeep", json!({ "seq": 1 }), "pageKeep");
    assert_eq!(engine::page_scripts::page_keep(keep["text"].as_str().unwrap()), engine::page_scripts::PageKeep { edited: false, scroll: (0., 700.) }, "{keep}");
    let locked = view(ShieldLevel::Lockdown, "burner:0123456789abcdef0123456789abcdef");
    open(&locked);
    assert!(scripts::command(&locked, "scrollTo", &json!({ "x": 0.0, "y": 700.0 })));
    assert_eq!(ask(&locked, "readKeep", json!({ "seq": 2 }), "pageKeep")["text"], "", "no script of Tarn's runs under Lockdown");
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn an_extension_page_allowed_every_server_gets_rules_webkit_compiles() {
    on_display_thread(|| {
        let compiled: Rc<RefCell<Option<Option<UserContentFilter>>>> = Rc::default();
        let slot = compiled.clone();
        let rules = shield::rules::extension_page_rules(&ShieldLevel::Standard.policy(), true, &[], &[]);
        filters::compile_one("every-server.test".into(), rules, move |f| *slot.borrow_mut() = Some(f));
        assert!(spin_until(|| compiled.borrow().is_some(), 20), "the compile answered");
        assert!(compiled.borrow().as_ref().unwrap().is_some(), "WebKitGTK compiles an extension page's rules with every server allowed");
    });
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn an_app_question_names_no_page() {
    on_display_thread(an_app_question_names_no_page_in_a_view);
}

fn an_app_question_names_no_page_in_a_view() {
    let state = view(ShieldLevel::Standard, "burner:0123456789abcdef0123456789abcdee");
    let web = open(&state);
    web.load_html(PAGE, Some("http://page.test/"));
    assert!(spin_until(|| event(&state, "finished").is_some() && !web.is_loading(), 30), "the page loaded");
    page_eval(&web, "location.href = 'mailto:a@b.test'; 1");
    assert!(spin_until(|| event(&state, "external").is_some(), 20), "{:?}", state.events.borrow());
    assert_eq!(event(&state, "external").unwrap()["origin"], "", "a frame of the page could have asked");
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn only_the_users_own_navigation_to_a_store_link_asks_to_install() {
    on_display_thread(only_the_users_own_navigation_to_a_store_link_asks_to_install_in_a_view);
}

fn only_the_users_own_navigation_to_a_store_link_asks_to_install_in_a_view() {
    let state = view(ShieldLevel::Standard, "burner:0123456789abcdef0123456789abcdef");
    let web = open(&state);
    let block: Rc<RefCell<Option<UserContentFilter>>> = Rc::default();
    let slot = block.clone();
    let rules = r#"[{"trigger":{"url-filter":"^https://extensions\\.tarnbrowser\\.com/"},"action":{"type":"block"}},
        {"trigger":{"url-filter":"^https://rules-ready\\.invalid/"},"action":{"type":"block"}}]"#;
    filters::compile_one("store-block.test".into(), rules.into(), move |f| *slot.borrow_mut() = f);
    assert!(spin_until(|| block.borrow().is_some(), 20), "the test's rule compiled");
    state.content.borrow().as_ref().unwrap().add_filter(block.borrow().as_ref().unwrap());
    let failed = |state: &State, url: &str, why: &str| {
        state
            .events
            .borrow()
            .iter()
            .any(|(n, d)| n == "failed" && d["url"].as_str().is_some_and(|u| u.starts_with(url)) && d["message"].as_str().is_some_and(|m| m.contains(why)))
    };
    let ready = (0..10).any(|_| {
        state.events.borrow_mut().clear();
        web.load_html("<html><body><script>location.href = 'https://rules-ready.invalid/'</script></body></html>", Some("http://page.test/"));
        spin_until(|| failed(&state, "https://rules-ready.invalid/", "content blocker"), 3)
    });
    assert!(ready, "the test's rule is in effect (WebKit's English error text; run under the C locale as display-tests.sh does): {:?}", state.events.borrow());
    let link = "https://extensions.tarnbrowser.com/install/helper";
    let decided = |state: &State| state.events.borrow().iter().any(|(n, d)| n == "decided" && d["url"].as_str().is_some_and(|u| u.starts_with(link)));
    for script in [
        format!("location.href = '{link}'"),
        format!("const a = document.createElement('a'); a.href = '{link}/'; document.body.append(a); a.click()"),
        format!("const f = document.createElement('iframe'); f.src = '{link}'; document.body.append(f)"),
    ] {
        state.events.borrow_mut().clear();
        web.load_html(&format!("<html><body><script>{script}</script></body></html>"), Some("http://page.test/"));
        assert!(spin_until(|| decided(&state), 20), "{script}: the navigation reached the policy: {:?}", state.events.borrow());
        if !script.contains("iframe") {
            assert!(spin_until(|| failed(&state, link, "content blocker"), 20), "{script}: the test's rule stopped the request: {:?}", state.events.borrow());
        }
        spin_until(|| false, 1);
        assert!(event(&state, "committed").is_some(), "{script}: the page loaded");
        assert!(event(&state, engine::tarn_ext::STORE_EVENT).is_none(), "{script}: {:?}", state.events.borrow());
    }
    state.events.borrow_mut().clear();
    *state.load.borrow_mut() = Some((link.to_owned(), 1));
    state.load_link.set(true);
    load(&state, None);
    assert!(spin_until(|| decided(&state), 20), "the pop-up's load reached the policy");
    spin_until(|| false, 1);
    assert!(event(&state, engine::tarn_ext::STORE_EVENT).is_none(), "a page's pop-up tab never asks: {:?}", state.events.borrow());
    web.load_html(PAGE, Some("http://page.test/"));
    assert!(spin_until(|| event(&state, "finished").is_some(), 30), "the page loaded");
    *state.load.borrow_mut() = Some((link.to_owned(), 2));
    state.load_link.set(false);
    load(&state, None);
    assert!(spin_until(|| event(&state, engine::tarn_ext::STORE_EVENT).is_some(), 20), "the user's own load asks");
    assert_eq!(event(&state, engine::tarn_ext::STORE_EVENT).unwrap(), json!({ "id": "helper" }));
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn only_the_shells_open_file_load_shows_a_local_file() {
    on_display_thread(only_the_shells_open_file_load_shows_a_local_file_in_a_view);
}

fn only_the_shells_open_file_load_shows_a_local_file_in_a_view() {
    let state = view(ShieldLevel::Standard, "burner:0123456789abcdef0123456789abcdef");
    let web = open(&state);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("page.html");
    std::fs::write(&path, "<p id=\"p\">local file</p>").unwrap();
    let url = browser_core::open_file::url_for(&path).unwrap();
    state.events.borrow_mut().clear();
    *state.load.borrow_mut() = Some((url.to_string(), 1));
    load(&state, None);
    assert!(spin_until(|| event(&state, "blocked").is_some(), 20), "a plain load: {:?}", state.events.borrow());
    assert_eq!(event(&state, "blocked").unwrap(), json!({ "url": url.as_str(), "reason": "nav_policy" }));
    state.events.borrow_mut().clear();
    *state.load.borrow_mut() = Some((url.to_string(), 2));
    state.load_file.set(true);
    load(&state, None);
    assert!(spin_until(|| event(&state, "finished").is_some(), 30), "the Open File load: {:?}", state.events.borrow());
    assert_eq!(page_eval(&web, "document.getElementById('p').textContent"), "local file");
    state.events.borrow_mut().clear();
    page_eval(&web, "location.href = 'file:///etc/hostname'; 1");
    assert!(spin_until(|| event(&state, "blocked").is_some_and(|d| d["url"] == "file:///etc/hostname"), 20), "the file page's own navigation");
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn nothing_runs_or_applies_under_lockdown() {
    on_display_thread(nothing_runs_or_applies_under_lockdown_in_a_view);
}

fn nothing_runs_or_applies_under_lockdown_in_a_view() {
    let state = view(ShieldLevel::Lockdown, "private:display-lockdown");
    let web = open(&state);
    spin_until(|| false, 2);
    let found = ask(&state, "findText", json!({ "seq": 1, "query": "zebrafish" }), "textFound");
    assert_eq!(found["snippets"], json!([]));
    assert_eq!(ask(&state, "readIconLinks", json!({ "seq": 2 }), "iconLinks")["text"], "");
    assert!(state.zap_filter.borrow().is_none(), "no zap filter under Lockdown");
    let settings = WebViewExt::settings(&web).unwrap();
    assert!(!settings.enables_javascript());
}

fn patched_on(state: &Rc<State>, base: &str) -> String {
    let web = state.web().unwrap();
    state.events.borrow_mut().clear();
    web.load_html(PAGE, Some(base));
    assert!(spin_until(|| event(state, "finished").is_some(), 30), "{base} loaded");
    let probe = "[document.hasFocus, JSON.parse].map(f => Function.prototype.toString.call(f).includes('[native code]') ? '-' : 'patched').join()";
    page_eval(&web, probe)
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn youtube_and_netflix_scripts_run_only_on_their_hosts_and_never_under_lockdown() {
    on_display_thread(youtube_and_netflix_scripts_run_only_on_their_hosts_and_never_under_lockdown_in_a_view);
}

fn youtube_and_netflix_scripts_run_only_on_their_hosts_and_never_under_lockdown_in_a_view() {
    let built = |level: ShieldLevel, profile: &str, youtube: bool| {
        let state = Rc::new(State { container: Some(gtk::Box::new(gtk::Orientation::Vertical, 0)), ..State::default() });
        state.level.set(level);
        *state.profile.borrow_mut() = profile.to_owned();
        *state.levels.borrow_mut() = Levels::parse(&json!({ "*": level.as_str() }), level);
        let lists = if youtube { vec![shield::groups::YOUTUBE_GROUP.to_owned()] } else { Vec::new() };
        let wanted = Build { key: StoreKey::parse(profile).unwrap(), level, lists };
        *state.built.borrow_mut() = Some(wanted.clone());
        build(&state, &wanted, &[], None);
        state
    };
    let (neither, netflix, youtube) = ("-,-", "patched,-", "-,patched");

    let on = built(ShieldLevel::Standard, "burner:0123456789abcdef0123456789abcdef", true);
    assert_eq!(on.page_scripts.borrow().len(), 2);
    assert_eq!(patched_on(&on, "https://www.youtube.com/watch?v=1"), youtube);
    assert_eq!(patched_on(&on, "https://m.youtube.com/"), youtube);
    assert_eq!(patched_on(&on, "https://accounts.youtube.com/"), neither, "never on accounts.youtube.com");
    assert_eq!(patched_on(&on, "https://notyoutube.com/"), neither);
    assert_eq!(patched_on(&on, "https://www.netflix.com/browse"), netflix);
    assert_eq!(patched_on(&on, "https://netflix.com.evil.test/"), neither);
    assert_eq!(patched_on(&on, "http://page.test/"), neither);

    *on.levels.borrow_mut() = Levels::parse(&json!({ "*": "standard", "www.youtube.com": "lockdown", "www.netflix.com": "lockdown" }), ShieldLevel::Standard);
    scripts::apply_page_scripts(&on, on.content.borrow().as_ref().unwrap());
    assert_eq!(on.page_scripts.borrow().len(), 2, "the old scripts were replaced, not added to");
    assert_eq!(patched_on(&on, "https://m.youtube.com/"), youtube);
    let lockdown = on.levels.replace(Levels::parse(&json!({ "*": "standard" }), ShieldLevel::Standard));
    assert_eq!(patched_on(&on, "https://www.youtube.com/"), neither, "the installed scripts skip the hosts set to Lockdown when they were installed");
    assert_eq!(patched_on(&on, "https://www.netflix.com/"), neither, "the installed scripts skip the hosts set to Lockdown when they were installed");
    *on.levels.borrow_mut() = lockdown;
    for host in ["https://www.youtube.com/", "https://www.netflix.com/"] {
        let answer = patched_on(&on, host);
        assert!(answer.starts_with("error ") && answer.contains("Cannot execute JavaScript"), "not on a host set to Lockdown: {host} answered {answer}");
        assert!(!WebViewExt::settings(&on.web().unwrap()).unwrap().enables_javascript(), "JavaScript is off on {host}, so no page-world script runs");
    }

    let off = built(ShieldLevel::Strict, "burner:1123456789abcdef0123456789abcdef", false);
    assert_eq!(off.page_scripts.borrow().len(), 1, "only the Netflix script while YouTube ads are not blocked");
    assert_eq!(patched_on(&off, "https://www.youtube.com/"), neither);
    assert_eq!(patched_on(&off, "https://www.netflix.com/"), netflix);

    let locked = built(ShieldLevel::Lockdown, "private:display-page-scripts", true);
    assert!(locked.page_scripts.borrow().is_empty(), "no page script under Lockdown");

    let counts: Rc<RefCell<Vec<usize>>> = Rc::default();
    for lists in [Vec::new(), vec![shield::groups::YOUTUBE_GROUP.to_owned()]] {
        let counts = counts.clone();
        filters::with_filters(ShieldLevel::Standard, lists, move |f| counts.borrow_mut().push(f.map_or(0, |f| f.len())));
    }
    assert!(spin_until(|| counts.borrow().len() == 2, 60), "the filters compiled");
    assert_eq!(*counts.borrow(), [1, 2], "the YouTube rules join the built-in rules only when asked for");
    eprintln!("YouTube and Netflix scripts installed only where they belong");
}

fn slow_server(chunks: usize) -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let mut request = [0; 2048];
                let _ = stream.read(&mut request);
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nContent-Length: {}\r\nContent-Disposition: attachment; filename=\"big.zip\"\r\n\r\n",
                    chunks * 1024
                );
                let _ = stream.write_all(head.as_bytes());
                for _ in 0..chunks {
                    if stream.write_all(&[b'x'; 1024]).and_then(|()| stream.flush()).is_err() {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            });
        }
    });
    format!("http://127.0.0.1:{port}/big.zip")
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_download_outlives_its_view_and_burned_store_and_cancels_by_id() {
    on_display_thread(a_download_outlives_its_view_and_burned_store_and_cancels_by_id_in_a_view);
}

fn a_download_outlives_its_view_and_burned_store_and_cancels_by_id_in_a_view() {
    let route = RefCell::new(session::route());
    let reports: RefCell<Vec<(String, JsonValue)>> = RefCell::default();
    let states = |id: &str| -> Vec<String> {
        while let Ok(report) = route.borrow_mut().try_recv() {
            reports.borrow_mut().push(report);
        }
        reports.borrow().iter().filter(|(_, d)| d["id"] == id).map(|(_, d)| d["state"].as_str().unwrap_or_default().to_owned()).collect()
    };
    let burner = "burner:00112233445566778899aabbccddeeff";
    let state = view(ShieldLevel::Standard, burner);
    *state.tab.borrow_mut() = "true-5".to_owned();
    VIEWS.with_borrow_mut(|views| views.push(Rc::downgrade(&state)));
    let web = open(&state);
    let url = slow_server(20);
    web.download_uri(&url);
    web.download_uri(&url);
    assert!(spin_until(|| states("1").contains(&"started".to_owned()) && states("2").contains(&"started".to_owned()), 20), "{:?}", reports.borrow());
    state.drop_view();
    drop((web, state));
    session::release(&StoreKey::parse(burner).unwrap());
    session::cancel("2");
    session::cancel("2");
    assert!(spin_until(|| states("1").last().is_some_and(|s| s == "finished"), 30), "{:?}", reports.borrow());
    assert!(spin_until(|| states("2").last().is_some_and(|s| s == "failed"), 10), "a cancelled download never reports finished: {:?}", reports.borrow());
    assert!(!states("2").contains(&"finished".to_owned()), "{:?}", reports.borrow());
    assert_eq!(states("2").iter().filter(|s| *s == "failed").count(), 1, "a cancel reports once: {:?}", reports.borrow());
    let path = |id: &str| reports.borrow().iter().find(|(_, d)| d["id"] == id && d["state"] == "started").map(|(_, d)| d["path"].clone());
    assert_ne!(path("1"), path("2"), "two downloads of one name never share a file");
    assert!(!std::path::Path::new(path("2").unwrap().as_str().unwrap()).exists(), "a cancelled download leaves no file");
    assert!(reports.borrow().iter().all(|(tab, _)| tab == "true-5"));
    let done = reports.borrow().iter().rev().find(|(_, d)| d["id"] == "1").map(|(_, d)| d.clone()).unwrap();
    assert_eq!(std::fs::metadata(done["path"].as_str().unwrap()).unwrap().len(), 20 * 1024);
    assert!(session::DOWNLOADS.with_borrow(HashMap::is_empty), "finished and cancelled downloads leave the map");
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_closed_private_pages_process_ends_while_open_and_ordinary_pages_live_on() {
    on_display_thread(a_closed_private_pages_process_ends_while_open_and_ordinary_pages_live_on_in_a_view);
}

fn a_closed_private_pages_process_ends_while_open_and_ordinary_pages_live_on_in_a_view() {
    let running = || processes::web_processes(std::path::Path::new("/proc"), std::process::id() as i32);
    let shown = |profile: &str| {
        let before = running();
        let state = view(ShieldLevel::Standard, profile);
        open(&state);
        let new: Vec<i32> = running().difference(&before).copied().collect();
        assert_eq!(new.len(), 1, "a page of its own process");
        (state, new[0])
    };
    let close = |state: Rc<State>| state.drop_view();
    let ended = |pid: i32| spin_until(|| !running().contains(&pid), 15);
    let (ordinary, ordinary_pid) = shown("display-ends");
    for profile in ["private:display-ends", "burner:0123456789abcdef0123456789abcdaa"] {
        let ((first, first_pid), (second, second_pid)) = (shown(profile), shown(profile));
        page_eval(&first.web().unwrap(), "document.cookie = 'kept=1'; 'ok'");
        let popup = WebView::builder().related_view(&second.web().unwrap()).build();
        popup.load_html("<title>popup</title>", Some("http://page.test/"));
        assert!(spin_until(|| popup.title().is_some_and(|t| t == "popup"), 20), "the pop-up loaded");
        close(first);
        assert!(ended(first_pid), "{profile}: the closed page's process ends");
        assert_eq!(page_eval(&second.web().unwrap(), "document.cookie"), "kept=1", "{profile}: the open page and the store's cookies stay");
        close(second);
        spin_until(|| false, 6);
        assert_eq!(page_eval(&popup, "document.title"), "popup", "{profile}: a pop-up outlives the page that opened it");
        let last = State { container: Some(gtk::Box::new(gtk::Orientation::Vertical, 0)), ..State::default() };
        *last.view.borrow_mut() = Some(popup);
        close(Rc::new(last));
        session::release(&StoreKey::parse(profile).unwrap());
        assert!(ended(second_pid), "{profile}: the last page's process ends after its store is let go");
    }
    assert!(running().contains(&ordinary_pid));
    assert_eq!(page_eval(&ordinary.web().unwrap(), "document.querySelector('h1').textContent"), "Title", "the ordinary page lives on");
}

const PDF: &str = "%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n\
    3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 200]>>endobj\ntrailer<</Root 1 0 R>>\n%%EOF\n";

/// A proxy that answers every request with `PDF`, so a test can use a web host; counts the requests.
fn pdf_server() -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let count = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let seen = count.clone();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut request = [0; 2048];
            let _ = stream.read(&mut request);
            seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let head = format!("HTTP/1.1 200 OK\r\nContent-Type: application/pdf\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", PDF.len());
            let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(PDF.as_bytes()));
        }
    });
    (format!("http://127.0.0.1:{port}"), count)
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_pdf_shown_in_the_page_saves_from_the_viewer_under_its_name_with_no_new_request() {
    on_display_thread(a_pdf_shown_in_the_page_saves_from_the_viewer_under_its_name_with_no_new_request_in_a_view);
}

fn a_pdf_shown_in_the_page_saves_from_the_viewer_under_its_name_with_no_new_request_in_a_view() {
    let route = RefCell::new(session::route());
    let reports: RefCell<Vec<JsonValue>> = RefCell::default();
    let finished = || {
        while let Ok((_, report)) = route.borrow_mut().try_recv() {
            reports.borrow_mut().push(report);
        }
        reports.borrow().iter().find(|r| r["state"] == "finished").cloned()
    };
    let profile = "private:display-shown-pdf";
    let (proxy, requests) = pdf_server();
    let settings = webkit6::NetworkProxySettings::new(Some(&proxy), &[]);
    session::acquire(&StoreKey::parse(profile).unwrap()).unwrap().set_proxy_settings(webkit6::NetworkProxyMode::Custom, Some(&settings));
    let state = view(ShieldLevel::Standard, profile);
    *state.tab.borrow_mut() = "tab-shown-pdf".to_owned();
    VIEWS.with_borrow_mut(|views| views.push(Rc::downgrade(&state)));
    let web = state.web().unwrap();
    let save = "if (location.protocol === 'webkit-pdfjs-viewer:') { const tick = setInterval(() => { \
        if (window.PDFViewerApplication && PDFViewerApplication.pdfDocument) { clearInterval(tick); PDFViewerApplication.downloadOrSave(); } }, 100); }";
    let user_content = web.user_content_manager().unwrap();
    user_content.add_script(&webkit6::UserScript::new(save, webkit6::UserContentInjectedFrames::AllFrames, webkit6::UserScriptInjectionTime::End, &[], &[]));
    web.load_uri("http://docs.test/files/Quarterly%20report.pdf");
    assert!(spin_until(|| event(&state, "finished").is_some() || finished().is_some(), 30), "the PDF showed or downloaded: {:?}", reports.borrow());
    let viewer = page_eval(&web, "String(document.querySelector('iframe[src^=\"webkit-pdfjs-viewer:\"]') !== null)") == "true";
    eprintln!("{}", if viewer { "shown in WebKitGTK's PDF viewer and saved from it" } else { "this WebKitGTK has no PDF viewer: the PDF downloaded" });
    assert!(spin_until(|| finished().is_some(), 30), "the PDF was saved: {:?}", reports.borrow());
    let done = finished().unwrap();
    assert_eq!(done["name"], "Quarterly report.pdf", "{done}");
    assert_eq!(std::fs::read(done["path"].as_str().unwrap()).unwrap(), PDF.as_bytes());
    assert_eq!(requests.load(std::sync::atomic::Ordering::SeqCst), 1, "saved with no new request");
}

/// A proxy every request of the session goes through, so a test can use web hosts: `/start`
/// redirects to a private-network address, anything else is a file named `big.zip`. Returns the
/// proxy's address and the request lines it saw.
fn proxy_server() -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen: std::sync::Arc<std::sync::Mutex<Vec<String>>> = std::sync::Arc::default();
    let log = seen.clone();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut request = [0; 2048];
            let read = stream.read(&mut request).unwrap_or(0);
            let line = String::from_utf8_lossy(&request[..read]).lines().next().unwrap_or_default().to_owned();
            log.lock().unwrap().push(line.clone());
            let head = if line.contains("/start") {
                "HTTP/1.1 302 Found\r\nLocation: http://192.168.7.7/secret\r\nContent-Length: 0\r\n\r\n".to_owned()
            } else {
                "HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nContent-Length: 4\r\nContent-Disposition: attachment; filename=\"big.zip\"\r\n\r\nzzzz"
                    .to_owned()
            };
            let _ = stream.write_all(head.as_bytes());
        }
    });
    (format!("http://127.0.0.1:{port}"), seen)
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn an_extension_download_saves_under_its_name_and_never_requests_a_refused_redirect() {
    on_display_thread(an_extension_download_saves_under_its_name_and_never_requests_a_refused_redirect_in_a_view);
}

fn an_extension_download_saves_under_its_name_and_never_requests_a_refused_redirect_in_a_view() {
    let route = RefCell::new(session::route());
    let reports: RefCell<Vec<JsonValue>> = RefCell::default();
    let all = || {
        while let Ok((_, data)) = route.borrow_mut().try_recv() {
            reports.borrow_mut().push(data);
        }
        reports.borrow().clone()
    };
    let profile = "display-extension-download";
    let (proxy, seen) = proxy_server();
    let settings = webkit6::NetworkProxySettings::new(Some(&proxy), &[]);
    session::acquire(&StoreKey::parse(profile).unwrap()).unwrap().set_proxy_settings(webkit6::NetworkProxyMode::Custom, Some(&settings));
    let state = view(ShieldLevel::Standard, profile);
    *state.tab.borrow_mut() = "false-9".to_owned();
    VIEWS.with_borrow_mut(|views| views.push(Rc::downgrade(&state)));
    open(&state);
    session::download_for_extension(&state, &json!({ "request": 4, "url": "http://files.test/big.zip", "name": "named.bin" }));
    let ended = |request: u64| all().into_iter().find(|d| d["request"] == request && matches!(d["state"].as_str(), Some("finished" | "failed")));
    assert!(spin_until(|| ended(4).is_some(), 30), "{:?}", reports.borrow());
    let done = ended(4).unwrap();
    assert_eq!((done["state"].as_str(), done["name"].as_str()), (Some("finished"), Some("named.bin")), "{done}");
    assert!(all().iter().any(|d| d["request"] == 4 && d["state"] == "started" && d["id"] == done["id"]), "it starts under its id: {:?}", reports.borrow());
    std::fs::remove_file(done["path"].as_str().unwrap()).ok();
    session::download_for_extension(&state, &json!({ "request": 5, "url": "http://files.test/start", "name": null }));
    assert!(spin_until(|| ended(5).is_some(), 30), "{:?}", reports.borrow());
    assert_eq!(ended(5).unwrap()["state"], "failed", "a redirect into the private network ends it");
    assert!(seen.lock().unwrap().iter().all(|l| !l.contains("192.168.7.7")), "and is never requested: {:?}", seen.lock().unwrap());
    session::download_for_extension(&state, &json!({ "request": 6, "url": "http://127.0.0.1:1/x" }));
    assert!(ended(6).is_some_and(|d| d["state"] == "failed"), "a private-network address never starts");
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_frames_download_is_refused_and_said_once() {
    on_display_thread(a_frames_download_is_refused_and_said_once_in_a_view);
}

fn a_frames_download_is_refused_and_said_once_in_a_view() {
    let route = RefCell::new(session::route());
    let reports: RefCell<Vec<JsonValue>> = RefCell::default();
    let count = |state: &str| {
        while let Ok((_, data)) = route.borrow_mut().try_recv() {
            reports.borrow_mut().push(data);
        }
        reports.borrow().iter().filter(|d| d["state"] == state).count()
    };
    let profile = "display-frame-download";
    let (proxy, seen) = proxy_server();
    let settings = webkit6::NetworkProxySettings::new(Some(&proxy), &[]);
    session::acquire(&StoreKey::parse(profile).unwrap()).unwrap().set_proxy_settings(webkit6::NetworkProxyMode::Custom, Some(&settings));
    let state = view(ShieldLevel::Standard, profile);
    *state.tab.borrow_mut() = "false-12".to_owned();
    VIEWS.with_borrow_mut(|views| views.push(Rc::downgrade(&state)));
    let web = open(&state);
    page_eval(
        &web,
        "for (const n of [1, 2]) { const f = document.createElement('iframe'); f.src = 'http://files.test/big.zip?' + n; document.body.append(f); } 1",
    );
    let asked = || seen.lock().unwrap().iter().filter(|l| l.contains("big.zip")).count();
    assert!(spin_until(|| asked() == 2 && count("failed") > 0, 20), "{:?} {:?}", seen.lock().unwrap(), reports.borrow());
    spin_until(|| false, 1);
    assert_eq!((count("failed"), count("started")), (1, 0), "{:?}", reports.borrow());
    assert_eq!(reports.borrow()[0]["message"], nav_policy::FRAME_DOWNLOAD_BLOCKED);
    web.load_uri("http://files.test/big.zip");
    assert!(spin_until(|| count("finished") == 1, 30), "{:?}", reports.borrow());
    let started = reports.borrow().iter().find(|d| d["state"] == "started").cloned().unwrap();
    assert_eq!(started["only"], false, "the tab showed a page before");
    std::fs::remove_file(started["path"].as_str().unwrap()).ok();
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_download_from_a_malware_site_waits_unsaved_until_kept() {
    on_display_thread(a_download_from_a_malware_site_waits_unsaved_until_kept_in_a_view);
}

fn a_download_from_a_malware_site_waits_unsaved_until_kept_in_a_view() {
    let route = RefCell::new(session::route());
    let reports: RefCell<Vec<JsonValue>> = RefCell::default();
    let all = || {
        while let Ok((_, data)) = route.borrow_mut().try_recv() {
            reports.borrow_mut().push(data);
        }
        reports.borrow().clone()
    };
    let states = |id: &str| all().iter().filter(|d| d["id"] == id).map(|d| d["state"].as_str().unwrap_or_default().to_owned()).collect::<Vec<_>>();
    let flagged = || all().into_iter().filter(|d| d["state"] == "flagged").collect::<Vec<_>>();
    let state = view(ShieldLevel::Standard, "private:display-flagged");
    *state.lists.borrow_mut() = vec!["malware".to_owned()];
    *state.tab.borrow_mut() = "true-6".to_owned();
    VIEWS.with_borrow_mut(|views| views.push(Rc::downgrade(&state)));
    let web = open(&state);
    list_malware(&["page.test"]);
    assert!(filters::malware().is_some_and(|s| s.contains("page.test")));
    let url = slow_server(5);
    web.download_uri(&url);
    web.download_uri(&url);
    assert!(spin_until(|| flagged().len() == 2, 20), "{:?}", reports.borrow());
    let held = flagged();
    assert!(held.iter().all(|d| d["host"] == "page.test" && d["name"] == "big.zip"), "{held:?}");
    let (kept, declined) = (held[0]["id"].as_str().unwrap().to_owned(), held[1]["id"].as_str().unwrap().to_owned());
    spin_until(|| false, 2);
    let saved = || std::fs::read_dir(session::downloads_dir()).map(|d| d.count()).unwrap_or(0);
    assert_eq!(saved(), 0, "nothing is written before the user keeps it");
    session::keep(&kept, true);
    session::keep(&declined, false);
    assert!(spin_until(|| states(&kept).last().is_some_and(|s| s == "finished"), 30), "{:?}", reports.borrow());
    spin_until(|| false, 1);
    assert_eq!(states(&declined), ["started", "flagged"], "a declined download ends without a failure");
    let done = all().into_iter().rev().find(|d| d["id"] == kept.as_str()).unwrap();
    assert_eq!(std::fs::metadata(done["path"].as_str().unwrap()).unwrap().len(), 5 * 1024);
    assert_eq!(saved(), 1, "only the kept file is on disk");
    assert!(session::DOWNLOADS.with_borrow(HashMap::is_empty));
    state.lists.borrow_mut().clear();
    web.download_uri(&url);
    assert!(spin_until(|| all().iter().any(|d| d["state"] == "finished" && d["id"] != kept.as_str()), 30), "{:?}", reports.borrow());
    assert_eq!(flagged().len(), 2, "with the malware switch off nothing is flagged");
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn the_page_joins_the_window_only_once_its_area_has_a_size() {
    on_display_thread(the_page_joins_the_window_only_once_its_area_has_a_size_in_a_view);
}

fn the_page_joins_the_window_only_once_its_area_has_a_size_in_a_view() {
    let state = Rc::new(State { container: Some(gtk::Box::new(gtk::Orientation::Vertical, 0)), ..State::default() });
    let area = gtk::Fixed::new();
    area.put(state.container(), 0., 0.);
    let window = gtk::Window::builder().default_width(400).default_height(300).child(&area).build();
    window.present();
    assert!(spin_until(|| state.container().is_mapped(), 10), "the empty area is on screen");
    let wanted = Build { key: StoreKey::parse("private:display-size").unwrap(), level: ShieldLevel::Standard, lists: Vec::new() };
    *state.built.borrow_mut() = Some(wanted.clone());
    build(&state, &wanted, &[], None);
    let web = state.web().unwrap();
    spin_until(|| false, 1);
    assert!(web.parent().is_none(), "a page mapped at no size never paints");
    state.container().set_size_request(300, 200);
    assert!(spin_until(|| web.parent().as_ref() == Some(state.container().upcast_ref()), 10), "the page joins once the area is laid out");
    state.drop_view();
    assert!(state.container().first_child().is_none());
    window.destroy();
}

fn counting_listener(hold: Duration) -> (u16, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let count = std::sync::Arc::new(AtomicUsize::new(0));
    let seen = count.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            seen.fetch_add(1, Ordering::SeqCst);
            std::thread::spawn(move || {
                std::thread::sleep(hold);
                drop(stream);
            });
        }
    });
    (port, count)
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn icon_candidates_stop_once_the_tab_leaves_the_origin() {
    on_display_thread(icon_candidates_stop_once_the_tab_leaves_the_origin_in_a_view);
}

fn icon_candidates_stop_once_the_tab_leaves_the_origin_in_a_view() {
    use std::sync::atomic::Ordering;
    let state = view(ShieldLevel::Standard, "private:display-icons");
    let web = state.web().unwrap();
    web.load_html(PAGE, Some("https://page.test/"));
    assert!(spin_until(|| event(&state, "finished").is_some(), 30), "the page loaded");
    *state.page.borrow_mut() = Url::parse("https://page.test/").ok();
    let (first, first_seen) = counting_listener(Duration::from_secs(2));
    let (second, second_seen) = counting_listener(Duration::ZERO);
    let urls = json!([format!("https://127.0.0.1:{first}/a.png"), format!("https://127.0.0.1:{second}/b.png")]);
    state.events.borrow_mut().clear();
    assert!(scripts::command(&state, "fetchIcon", &json!({ "seq": 3, "page": "https://page.test/", "urls": urls })));
    assert!(spin_until(|| first_seen.load(Ordering::SeqCst) > 0, 20), "the first candidate was asked");
    *state.page.borrow_mut() = Url::parse("https://other.test/").ok();
    assert!(spin_until(|| event(&state, "iconData").is_some(), 30), "fetchIcon answered");
    spin_until(|| false, 2);
    assert_eq!(event(&state, "iconData").unwrap()["text"], "");
    assert_eq!(second_seen.load(Ordering::SeqCst), 0, "no candidate is asked once the tab shows another origin");
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn save_pdf_prints_the_page_to_the_chosen_file_and_lists_it_as_a_download() {
    on_display_thread(save_pdf_prints_the_page_to_the_chosen_file_and_lists_it_as_a_download_in_a_view);
}

fn save_pdf_prints_the_page_to_the_chosen_file_and_lists_it_as_a_download_in_a_view() {
    let route = RefCell::new(session::route());
    let state = view(ShieldLevel::Standard, "private:display-pdf");
    *state.tab.borrow_mut() = "tab-pdf".to_owned();
    let web = open(&state);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Title.pdf");
    save_pdf(&state, &web, &json!({ "path": "relative.pdf" }));
    save_pdf(&state, &web, &json!({ "path": path }));
    let reported = RefCell::new(None);
    let arrived = || {
        if reported.borrow().is_none() {
            *reported.borrow_mut() = route.borrow_mut().try_recv().ok();
        }
        reported.borrow().is_some()
    };
    assert!(spin_until(arrived, 30), "the save was reported");
    let (tab, data) = reported.take().unwrap();
    assert_eq!(tab, "tab-pdf");
    assert_eq!(
        (data["state"].as_str(), data["name"].as_str(), data["url"].as_str()),
        (Some("finished"), Some("Title.pdf"), Some("http://page.test/")),
        "{data}"
    );
    assert_eq!(data["path"], json!(path));
    let bytes = std::fs::read(&path).unwrap();
    assert!(bytes.starts_with(b"%PDF-"), "a PDF was written");
    assert!(!dir.path().join("relative.pdf").exists() && std::fs::read_dir(dir.path()).unwrap().count() == 1, "a relative path is refused");
}

fn list_malware(hosts: &[&str]) {
    filters::want_sets(vec![Category::Malware]);
    let set = shield::domains::DomainSet::from_bytes(&shield::domains::DomainSet::encode(hosts.iter().copied())).map(std::sync::Arc::new);
    filters::install_sets(browser_core::site::Sets { malware: set, ..Default::default() });
}

fn listed(state: &State) -> Option<JsonValue> {
    state.events.borrow().iter().find(|(n, d)| n == "blocked" && d["reason"] == "listed").map(|(_, d)| d.clone())
}

fn redirect_server(to: String) -> u16 {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut request = [0; 2048];
            let _ = stream.read(&mut request);
            let _ = stream.write_all(format!("HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes());
        }
    });
    port
}

#[test]
fn a_snapshot_is_scaled_down_to_the_card_width() {
    let pixels: Vec<u8> = (0..4u8).flat_map(|p| [p, p, p, 255]).collect();
    let (scaled, w, h) = scale_down(&pixels, 4, 1, 2);
    assert_eq!((w, h), (2, 1));
    assert_eq!(scaled, vec![0, 0, 0, 255, 2, 2, 2, 255]);
    assert_eq!(scale_down(&pixels, 2, 2, 8).1, 2, "never scaled up");
}

#[test]
fn a_full_page_texture_larger_than_the_checked_document_is_refused() {
    assert!(as_checked((800, 2000), [800., 2000.], 1.));
    assert!(as_checked((1601, 4001), [800.4, 2000.4], 2.), "a fraction rounds up");
    assert!(!as_checked((800, 2001), [800., 2000.], 1.), "the page grew after it was measured");
    assert!(!as_checked((1601, 4000), [800., 2000.], 2.));
}

#[test]
fn a_snapshot_area_is_cut_inside_the_texture() {
    assert_eq!(pixel_rect([10., 5., 20., 10.], 2., 1000, 1000), Some([20, 10, 60, 30]));
    assert_eq!(pixel_rect([90., 0., 50., 10.], 1., 100, 100), Some([90, 0, 100, 10]), "cut at the edge");
    assert_eq!(pixel_rect([200., 0., 10., 10.], 1., 100, 100), None, "outside the visible page");
    assert_eq!(pixel_rect([0., 0., 10., 10.], f64::NAN, 100, 100), None);
    let pixels: Vec<u8> = (0..9u8).flat_map(|p| [p, p, p, 255]).collect();
    assert_eq!(crop(&pixels, 3, [1, 1, 3, 2]), vec![4, 4, 4, 255, 5, 5, 5, 255]);
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_muted_view_stays_muted_when_rebuilt_and_unmutes() {
    on_display_thread(a_muted_view_stays_muted_when_rebuilt_and_unmutes_in_a_view);
}

fn a_muted_view_stays_muted_when_rebuilt_and_unmutes_in_a_view() {
    let state = view(ShieldLevel::Standard, "burner:0123456789abcdef0123456789abcdee");
    assert!(!state.web().unwrap().is_muted());
    mute(&state, true);
    assert!(state.web().unwrap().is_muted());
    let wanted = Build { key: StoreKey::parse("burner:0123456789abcdef0123456789abcdee").unwrap(), level: ShieldLevel::Strict, lists: Vec::new() };
    state.drop_view();
    build(&state, &wanted, &[], None);
    assert!(state.web().unwrap().is_muted(), "a rebuilt view keeps the mute");
    mute(&state, false);
    assert!(!state.web().unwrap().is_muted());
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn the_gate_stops_a_listed_host_in_every_frame_and_redirect_before_any_request() {
    on_display_thread(the_gate_stops_a_listed_host_in_every_frame_and_redirect_before_any_request_in_a_view);
}

fn the_gate_stops_a_listed_host_in_every_frame_and_redirect_before_any_request_in_a_view() {
    use std::sync::atomic::Ordering;
    let (port, seen) = counting_listener(Duration::ZERO);
    let target = format!("http://127.0.0.1:{port}/page");
    list_malware(&["127.0.0.1"]);
    for (level, profile) in [(ShieldLevel::Standard, "private:display-gate"), (ShieldLevel::Lockdown, "private:display-gate-lockdown")] {
        let state = view(level, profile);
        VIEWS.with_borrow_mut(|views| views.push(Rc::downgrade(&state)));
        let web = open(&state);
        state.events.borrow_mut().clear();
        *state.load.borrow_mut() = Some((target.clone(), 1));
        load(&state, None);
        assert!(spin_until(|| listed(&state).is_some(), 20), "{level:?}: the typed load is stopped: {:?}", state.events.borrow());
        assert_eq!(listed(&state).unwrap(), json!({ "url": target, "reason": "listed", "category": "malware" }));
        assert_eq!(web.uri().as_deref(), Some("http://page.test/"), "{level:?}: the tab keeps its page");
        spin_until(|| false, 1);
        assert_eq!(seen.load(Ordering::SeqCst), 0, "{level:?}: the typed load never connects to the listed host");
        state.events.borrow_mut().clear();
        web.load_html(&format!("<html><body><iframe src=\"{target}\"></iframe></body></html>"), Some("http://page.test/"));
        let decided = |state: &State| state.events.borrow().iter().any(|(n, d)| n == "decided" && d["url"] == target.as_str());
        assert!(spin_until(|| decided(&state), 20), "{level:?}: the frame reached the gate: {:?}", state.events.borrow());
        spin_until(|| false, 1);
        assert!(listed(&state).is_none(), "{level:?}: a frame is stopped without a warning page: {:?}", state.events.borrow());
        assert_eq!(seen.load(Ordering::SeqCst), 0, "{level:?}: the frame never connects to the listed host");
        if level == ShieldLevel::Standard {
            state.events.borrow_mut().clear();
            let redirect = format!("http://localhost:{}/go", redirect_server(target.clone()));
            *state.load.borrow_mut() = Some((redirect, 2));
            load(&state, None);
            assert!(spin_until(|| listed(&state).is_some(), 20), "the redirect hop is stopped: {:?}", state.events.borrow());
            spin_until(|| false, 1);
            assert_eq!(seen.load(Ordering::SeqCst), 0, "the redirect hop never connects to the listed host");
        }
        state.drop_view();
    }
    assert_eq!(seen.load(Ordering::SeqCst), 0, "no request ever reached the listed host");
    let state = view(ShieldLevel::Standard, "private:display-gate-script");
    let web = open(&state);
    state.events.borrow_mut().clear();
    web.load_html(&format!("<html><body><script>location.href = '{target}'</script></body></html>"), Some("http://page.test/"));
    assert!(
        spin_until(|| state.events.borrow().iter().any(|(n, d)| n == "decided" && d["url"] == target.as_str()), 20),
        "the script's navigation reached the gate"
    );
    spin_until(|| false, 1);
    assert_eq!(seen.load(Ordering::SeqCst), 0, "a page's own navigation never reaches the listed host either");
    *state.rules.exceptions.borrow_mut() = ["127.0.0.1".to_owned()].into();
    *state.load.borrow_mut() = Some((target.clone(), 3));
    load(&state, None);
    assert!(spin_until(|| seen.load(Ordering::SeqCst) > 0, 20), "Visit Anyway's exception lets the host through");
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_commit_names_the_document_that_was_committed() {
    on_display_thread(a_commit_names_the_document_that_was_committed_in_a_view);
}

fn a_commit_names_the_document_that_was_committed_in_a_view() {
    let state = view(ShieldLevel::Standard, "private:display-commit");
    let web = open(&state);
    state.events.borrow_mut().clear();
    web.load_html(PAGE, Some("http://page.test/two?q"));
    assert!(spin_until(|| event(&state, "finished").is_some(), 30), "the page was shown");
    assert_eq!(event(&state, "committed").unwrap()["url"], "http://page.test/two?q");
    web.load_uri("http://later.test/");
    assert_eq!(web.uri().as_deref(), Some("http://later.test/"), "the view already names the next load");
    assert_eq!(committed_url(&web).as_ref().map(Url::as_str), Some("http://page.test/two?q"));
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_page_already_open_gets_the_warning_once_its_set_arrives() {
    on_display_thread(a_page_already_open_gets_the_warning_once_its_set_arrives_in_a_view);
}

fn a_page_already_open_gets_the_warning_once_its_set_arrives_in_a_view() {
    let state = view(ShieldLevel::Standard, "private:display-gate-late");
    VIEWS.with_borrow_mut(|views| views.push(Rc::downgrade(&state)));
    open(&state);
    *state.page.borrow_mut() = Url::parse("http://page.test/").ok();
    state.events.borrow_mut().clear();
    list_malware(&["page.test"]);
    assert_eq!(listed(&state).map(|d| d["category"].clone()), Some(json!("malware")));
    state.events.borrow_mut().clear();
    filters::want_sets(Vec::new());
    list_malware(&[]);
    assert!(listed(&state).is_none(), "a switched-off set stops nothing");
}

#[test]
fn a_sites_allow_never_covers_the_pop_ups_of_frames_it_embeds() {
    let state = State::default();
    state.rules.popups.borrow_mut().insert("https://a.test".into(), PopupRule::Allow);
    state.rules.popups.borrow_mut().insert("https://b.test".into(), PopupRule::Block);
    let page = |u: &str| Url::parse(u).ok();
    assert_eq!(opener(&state, page("https://a.test/x").as_ref()).popups, PopupRule::Default);
    assert_eq!(opener(&state, page("https://b.test/x").as_ref()).popups, PopupRule::Block);
    assert_eq!(opener(&state, None).popups, PopupRule::Default);
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn blocking_a_pages_requests_declines_them_until_the_next_navigation() {
    on_display_thread(blocking_a_pages_requests_declines_them_until_the_next_navigation_in_a_view);
}

fn blocking_a_pages_requests_declines_them_until_the_next_navigation_in_a_view() {
    let state = view(ShieldLevel::Standard, "burner:0123456789abcdef0123456789abcdef");
    let web = open(&state);
    state.events.borrow_mut().clear();
    page_eval(&web, "setTimeout(() => { alert('one'); window.second = confirm('two'); }, 0); 'ok'");
    assert!(spin_until(|| event(&state, "prompt").is_some(), 20), "the alert asks");
    let id = event(&state, "prompt").unwrap()["id"].clone();
    answer(&state, &json!({ "id": id, "accept": false, "silence": true }));
    assert!(spin_until(|| page_eval(&web, "String(window.second)") == "false", 20), "the confirm is declined unasked");
    assert_eq!(state.events.borrow().iter().filter(|(n, _)| n == "prompt").count(), 1, "the page asks no more");
    open(&state);
    state.events.borrow_mut().clear();
    page_eval(&web, "setTimeout(() => alert('three'), 0); 'ok'");
    assert!(spin_until(|| event(&state, "prompt").is_some(), 20), "the next page may ask again");
    answer(&state, &json!({ "id": event(&state, "prompt").unwrap()["id"], "accept": false }));
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn only_a_page_without_frames_names_itself_as_the_top_origin() {
    on_display_thread(only_a_page_without_frames_names_itself_as_the_top_origin_in_a_view);
}

fn only_a_page_without_frames_names_itself_as_the_top_origin_in_a_view() {
    let state = view(ShieldLevel::Standard, "burner:0123456789abcdef0123456789abcdef");
    let web = state.web().unwrap();
    state.container().set_size_request(300, 200);
    let window = gtk::Window::builder().default_width(400).default_height(300).child(state.container()).build();
    window.present();
    assert!(spin_until(|| web.is_mapped(), 10), "the page is on screen, where WebKit asks for the location");
    web.load_html("<p>where</p>", Some("https://geo.test/"));
    assert!(spin_until(|| event(&state, "finished").is_some(), 30), "the page loaded");
    let locate = "navigator.geolocation.getCurrentPosition(() => {}, () => {}); 'ok'";
    state.events.borrow_mut().clear();
    page_eval(&web, locate);
    assert!(spin_until(|| event(&state, "prompt").is_some(), 20), "the page asks for the location");
    let asked = event(&state, "prompt").unwrap();
    assert_eq!((asked["origin"].as_str(), asked["topOrigin"].as_str()), (Some("https://geo.test"), Some("https://geo.test")));
    answer(&state, &json!({ "id": asked["id"], "accept": false }));
    state.events.borrow_mut().clear();
    web.load_html("<p>where</p><iframe></iframe>", Some("https://geo.test/"));
    assert!(spin_until(|| event(&state, "finished").is_some(), 30), "the page with a frame loaded");
    state.events.borrow_mut().clear();
    page_eval(&web, locate);
    assert!(spin_until(|| event(&state, "prompt").is_some(), 20), "the page asks again");
    let asked = event(&state, "prompt").unwrap();
    assert_eq!(asked["topOrigin"], "", "a frame could be the one asking");
    answer(&state, &json!({ "id": asked["id"], "accept": false }));
    window.destroy();
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_popup_shares_its_openers_prompt_and_popup_limits() {
    on_display_thread(a_popup_shares_its_openers_prompt_and_popup_limits_in_a_view);
}

fn a_popup_shares_its_openers_prompt_and_popup_limits_in_a_view() {
    let opener = Rc::new(State::default());
    *opener.tab.borrow_mut() = "false-1".to_owned();
    let mut popup = TarnWebView(Rc::new(State::default()), None);
    VIEWS.with_borrow_mut(|views| views.extend([Rc::downgrade(&opener), Rc::downgrade(&popup.0)]));
    popup.set_prop("tab", Some(&json!("false-2")));
    popup.set_prop("burstsOf", Some(&json!("false-1")));
    assert!((0..policy::POPUP_BURST).all(|_| opener.admit_popup(true)));
    assert!(!popup.0.admit_popup(true), "the opener used the popups");
    assert!((0..policy::PROMPT_BURST).all(|_| popup.0.admit_prompt()));
    assert!(!opener.admit_prompt(), "the popup used the prompts");
    let alone = TarnWebView(Rc::new(State::default()), None);
    assert!(alone.0.admit_popup(true));
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_snapshot_answers_and_a_scripted_shift_click_does_not_peek() {
    on_display_thread(a_snapshot_answers_and_a_scripted_shift_click_does_not_peek_in_a_view);
}

fn a_snapshot_answers_and_a_scripted_shift_click_does_not_peek_in_a_view() {
    let window = gtk::Window::new();
    let state = view(ShieldLevel::Standard, "burner:0123456789abcdef0123456789abcdef");
    window.set_child(Some(state.container()));
    window.set_default_size(800, 600);
    window.present();
    let web = open(&state);
    state.events.borrow_mut().clear();
    snapshot(&state, &web, &json!({ "seq": 5 }));
    assert!(spin_until(|| event(&state, "snapshot").is_some(), 20), "the snapshot answered");
    assert_eq!(event(&state, "snapshot").unwrap()["seq"], 5, "the answer names its request");
    let png = event(&state, "snapshot").unwrap()["png"].clone();
    assert!(png.as_str().is_some_and(|p| p.starts_with("data:image/png;base64,")), "a PNG of the page");
    state.events.borrow_mut().clear();
    page_eval(
        &web,
        "const a = document.createElement('a'); a.href = 'https://peek.test/'; document.body.append(a); a.dispatchEvent(new MouseEvent('click', { shiftKey: true, bubbles: true })); 1",
    );
    spin_until(|| false, 1);
    assert!(event(&state, "peek").is_none(), "only the user's Shift-click peeks");
    window.close();
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_screenshot_saves_a_new_png_under_the_given_name_only() {
    on_display_thread(a_screenshot_saves_a_new_png_under_the_given_name_only_in_a_view);
}

fn a_screenshot_saves_a_new_png_under_the_given_name_only_in_a_view() {
    let state = view(ShieldLevel::Standard, "private:display-snapshot");
    state.gestures.set(true);
    let window = gtk::Window::builder().default_width(400).default_height(300).child(state.container()).build();
    window.present();
    let web = open(&state);
    assert!(
        spin_until(|| web.is_mapped() && WebViewExt::settings(&web).unwrap().enables_back_forward_navigation_gestures(), 10),
        "touchpad swipes step through history on a page on screen"
    );
    window.set_child(None::<&gtk::Widget>);
    assert!(spin_until(|| !WebViewExt::settings(&web).unwrap().enables_back_forward_navigation_gestures(), 10), "and not once the page is off screen");
    window.set_child(Some(state.container()));
    assert!(spin_until(|| web.is_mapped(), 10), "the page is back on screen");
    state.gestures.set(false);
    window.set_child(None::<&gtk::Widget>);
    window.set_child(Some(state.container()));
    assert!(spin_until(|| web.is_mapped(), 10));
    assert!(!WebViewExt::settings(&web).unwrap().enables_back_forward_navigation_gestures(), "nor while Touchpad gestures is off");
    state.events.borrow_mut().clear();
    screenshot(&state, &web, &json!({ "seq": 3, "name": "../tarn-display-snapshot.png" }));
    assert!(spin_until(|| event(&state, "screenshot").is_some(), 20), "the screenshot answered");
    let answer = event(&state, "screenshot").unwrap();
    assert_eq!(answer["seq"], 3, "{answer}");
    let path = std::path::PathBuf::from(answer["path"].as_str().unwrap_or_default());
    assert_eq!(path.parent(), Some(session::downloads_dir().as_path()), "{answer}");
    assert!(path.file_name().unwrap().to_string_lossy().starts_with("tarn-display-snapshot"), "{answer}");
    let png = std::fs::read(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n") && png.len() > 100);
    state.events.borrow_mut().clear();
    screenshot(&state, &web, &json!({ "seq": 4, "name": "tarn-display-area.png", "x": 10, "y": 10, "width": 50, "height": 40 }));
    assert!(spin_until(|| event(&state, "screenshot").is_some(), 20), "the area screenshot answered");
    let answer = event(&state, "screenshot").unwrap();
    let path = std::path::PathBuf::from(answer["path"].as_str().unwrap_or_default());
    let png = std::fs::read(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    let side = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
    assert_eq!((side(16), side(20)), (50, 40), "only the area is saved");
    state.events.borrow_mut().clear();
    screenshot(&state, &web, &json!({ "seq": 6, "name": "tarn-display-full.png", "fullPage": true }));
    assert!(spin_until(|| event(&state, "screenshot").is_some(), 20), "the full-page screenshot answered");
    let answer = event(&state, "screenshot").unwrap();
    let path = std::path::PathBuf::from(answer["path"].as_str().unwrap_or_default());
    assert!(std::fs::read(&path).is_ok_and(|png| png.starts_with(b"\x89PNG")), "a full page as measured is saved: {answer}");
    std::fs::remove_file(&path).unwrap();
    state.events.borrow_mut().clear();
    screenshot(&state, &web, &json!({ "seq": 5, "name": "tarn-display-none.png", "x": -1, "y": 0, "width": 50, "height": 40 }));
    assert!(spin_until(|| event(&state, "screenshot").is_some(), 20));
    assert!(event(&state, "screenshot").unwrap()["message"].is_string(), "a malformed area saves nothing");
    window.destroy();
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn imported_cookies_land_in_the_profile_jar_with_every_attribute() {
    on_display_thread(imported_cookies_land_in_the_profile_jar_with_every_attribute_in_a_view);
}

fn imported_cookies_land_in_the_profile_jar_with_every_attribute_in_a_view() {
    use engine::cookies::{Cookie, SameSite};
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    let cookie = |name: &str, domain: &str, host_only: bool, expires: Option<i64>| Cookie {
        name: name.into(),
        value: format!("{name}-value"),
        domain: domain.into(),
        host_only,
        path: "/".into(),
        secure: true,
        http_only: true,
        same_site: SameSite::Strict,
        expires,
        partitioned: false,
    };
    let key = StoreKey::parse("import-display-test").unwrap();
    let run = |cookies: Vec<Cookie>| {
        let rx = RefCell::new(session::import_cookies(&key, cookies, now));
        let answer = Rc::new(Cell::new(None));
        let slot = answer.clone();
        assert!(
            spin_until(
                || {
                    if let Ok(Some(a)) = rx.borrow_mut().try_recv() {
                        slot.set(Some(a));
                    }
                    slot.get().is_some()
                },
                20
            ),
            "the jar answered"
        );
        answer.get().unwrap()
    };
    let host = cookie("host", "a.test", true, Some(now + 3600));
    let domain = cookie("dom", "a.test", false, Some(now + 3600));
    let expired = cookie("old", "a.test", true, Some(now - 10));
    assert_eq!(run(vec![host.clone(), domain.clone(), expired]), (2, 1), "the expired cookie is refused and counted");
    let manager = session::acquire(&key).and_then(|s| s.cookie_manager()).unwrap();
    let jar = Rc::new(RefCell::new(None));
    let slot = jar.clone();
    manager.all_cookies(None::<&webkit6::gio::Cancellable>, move |r| *slot.borrow_mut() = Some(r.unwrap()));
    assert!(spin_until(|| jar.borrow().is_some(), 20), "the jar was read");
    let mut stored: Vec<Cookie> = jar.take().unwrap().into_iter().filter_map(|mut c| session::from_soup(&mut c)).collect();
    stored.sort_by(|a, b| a.name.cmp(&b.name));
    assert_eq!(stored, [domain.clone(), host.clone()], "both kept every attribute");
    assert_eq!(run(vec![Cookie { value: "replaced".into(), ..host }]), (0, 1), "an import never replaces a cookie the jar holds");
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_cleared_store_and_a_wiped_one_lose_their_cookies() {
    on_display_thread(a_cleared_store_and_a_wiped_one_lose_their_cookies_in_a_view);
}

fn a_cleared_store_and_a_wiped_one_lose_their_cookies_in_a_view() {
    use engine::cookies::{Cookie, SameSite};
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    let cookie = Cookie {
        name: "login".into(),
        value: "kept".into(),
        domain: "a.test".into(),
        host_only: true,
        path: "/".into(),
        secure: true,
        http_only: true,
        same_site: SameSite::Lax,
        expires: Some(now + 3600),
        partitioned: false,
    };
    let key = StoreKey::parse("cleared-display-test").unwrap();
    let folder = data::store_dir(&data::root(), "cleared-display-test").unwrap();
    let held = || {
        let names = Rc::new(RefCell::new(None));
        let slot = names.clone();
        session::cookies(&key, move |jar| *slot.borrow_mut() = Some(jar.into_iter().map(|c| c.name).collect::<Vec<_>>()));
        assert!(spin_until(|| names.borrow().is_some(), 20), "the jar was read");
        names.take().unwrap()
    };
    for wiped in [false, true] {
        session::acquire(&key).unwrap();
        let written = Rc::new(Cell::new(None));
        let slot = written.clone();
        session::set_cookie(&key, &cookie, move |done| slot.set(Some(done)));
        assert!(spin_until(|| written.get().is_some(), 20) && written.get() == Some(true));
        assert!(held() == ["login"] && folder.exists());
        let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = done.clone();
        let tell = move || flag.store(true, std::sync::atomic::Ordering::SeqCst);
        if wiped {
            session::wipe_then(data::Wipe { key: key.clone(), remove: Some("cleared-display-test".into()) }, tell);
        } else {
            session::clear_then(&key, tell);
        }
        assert!(spin_until(|| done.load(std::sync::atomic::Ordering::SeqCst), 20), "the store answered");
        assert!(!wiped || !folder.exists(), "the folder goes too");
        session::acquire(&key).unwrap();
        assert_eq!(held(), [""; 0], "wiped: {wiped}");
    }
    session::release(&key);
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_filter_update_with_a_group_that_does_not_compile_swaps_no_group() {
    on_display_thread(a_filter_update_with_a_group_that_does_not_compile_swaps_no_group_in_a_view);
}

fn a_filter_update_with_a_group_that_does_not_compile_swaps_no_group_in_a_view() {
    let ready = Rc::new(Cell::new(false));
    let flag = ready.clone();
    filters::when_groups_ready(Box::new(move || flag.set(true)));
    assert!(spin_until(|| ready.get(), 60), "the installed lists loaded");
    let rule = r#"[{"trigger":{"url-filter":"replaced\\.test"},"action":{"type":"block"}}]"#;
    let group = |name, key: &str, chunk: &str| shield::groups::Group { name, key: key.repeat(16), chunks: vec![chunk.to_owned()] };
    let replace = |groups| {
        let out = Rc::new(RefCell::new(None));
        let slot = out.clone();
        filters::stage(groups, move |r| *slot.borrow_mut() = Some(r));
        assert!(spin_until(|| out.borrow().is_some(), 60), "the update finished");
        let result = out.take().unwrap();
        if result.is_ok() {
            filters::commit()
        } else {
            filters::discard()
        }
        result
    };
    let ads = || {
        let out = Rc::new(RefCell::new(None));
        let slot = out.clone();
        filters::with_filters(ShieldLevel::Standard, vec!["ads".into()], move |f| *slot.borrow_mut() = Some(f));
        assert!(spin_until(|| out.borrow().is_some(), 60), "the filters compiled");
        out.take().unwrap().unwrap().iter().skip(1).filter_map(UserContentFilter::identifier).map(|id| id.to_string()).collect::<Vec<_>>()
    };

    assert_eq!(replace(vec![group("ads", "a", rule), group("trackers", "b", rule)]), Ok(()));
    assert_eq!(ads(), ["tarn-ads-aaaaaaaaaaaaaaaa-0"]);
    assert_eq!(replace(vec![group("ads", "a", "not json")]), Ok(()), "a list already compiled is loaded, not compiled again");
    let staged = Rc::new(RefCell::new(None));
    let slot = staged.clone();
    filters::stage(vec![group("ads", "f", rule)], move |r| *slot.borrow_mut() = Some(r));
    assert!(spin_until(|| staged.borrow().is_some(), 60), "the lists compiled");
    assert_eq!(ads(), ["tarn-ads-aaaaaaaaaaaaaaaa-0"], "compiled lists wait for the cache");
    filters::discard();
    assert!(spin_until(|| !filters::stored("tarn-ads-ffffffffffffffff-0"), 20), "lists the cache did not take are not kept");
    assert_eq!(ads(), ["tarn-ads-aaaaaaaaaaaaaaaa-0"], "nor do they replace the installed ones");
    assert!(replace(vec![group("ads", "c", rule), group("trackers", "d", "not json")]).is_err(), "a list that does not compile fails the update");
    assert_eq!(ads(), ["tarn-ads-aaaaaaaaaaaaaaaa-0"], "no list of a failed update replaces the installed one");
    assert!(!filters::stored("tarn-ads-cccccccccccccccc-0"), "and the list it compiled is not kept");
    assert!(filters::stored("tarn-ads-aaaaaaaaaaaaaaaa-0"), "while the installed one stays");
    let split = shield::groups::Group { name: "trackers", key: "e".repeat(16), chunks: vec![rule.to_owned(), "not json".to_owned()] };
    assert!(replace(vec![split]).is_err());
    assert!(!filters::stored("tarn-trackers-eeeeeeeeeeeeeeee-0"), "nor the chunks of a list that failed partway");
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn closing_find_keeps_the_last_match_selected() {
    on_display_thread(closing_find_keeps_the_last_match_selected_in_a_view);
}

fn closing_find_keeps_the_last_match_selected_in_a_view() {
    let state = view(ShieldLevel::Standard, "burner:0123456789abcdef0123456789abcdef");
    let web = open(&state);
    state.events.borrow_mut().clear();
    find(&state, &json!({ "text": "zebrafish" }));
    assert!(spin_until(|| event(&state, "found").is_some(), 20), "find counted");
    assert_eq!(event(&state, "found").unwrap()["matched"], 1);
    assert!(spin_until(|| page_eval(&web, "String(getSelection())") == "zebrafish", 5), "find selected the match");
    clear_find(&state);
    assert!(!spin_until(|| page_eval(&web, "String(getSelection())") != "zebrafish", 5), "the last match stays selected");
    assert!(state.find_text.borrow().is_empty(), "the next find starts afresh");
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_longer_search_leaves_no_marks_of_the_shorter_one() {
    on_display_thread(a_longer_search_leaves_no_marks_of_the_shorter_one_in_a_view);
}

fn a_longer_search_leaves_no_marks_of_the_shorter_one_in_a_view() {
    let window = gtk::Window::new();
    let state = view(ShieldLevel::Standard, "burner:0123456789abcdef0123456789abcdef");
    window.set_child(Some(state.container()));
    window.set_default_size(800, 600);
    window.present();
    let web = open(&state);
    let marked = || {
        spin_until(|| false, 1);
        let seen = Rc::new(Cell::new(None));
        let slot = seen.clone();
        web.snapshot(webkit6::SnapshotRegion::Visible, webkit6::SnapshotOptions::NONE, None::<&gio::Cancellable>, move |picture| {
            let picture = picture.expect("a picture of the page");
            let width = picture.width() as usize * 4;
            let mut pixels = vec![0; width * picture.height() as usize];
            picture.download(&mut pixels, width);
            slot.set(Some(pixels.as_chunks::<4>().0.iter().filter(|p| p[0] < 40 && p[1] > 200 && p[2] > 200).count()));
        });
        assert!(spin_until(|| seen.get().is_some(), 20), "the page was drawn");
        seen.get().unwrap()
    };
    let search = |text| {
        state.events.borrow_mut().clear();
        find(&state, &json!({ "text": text }));
        (marked(), event(&state, "found").unwrap()["matched"].clone())
    };
    let shorter = search("t");
    let longer = search("the");
    clear_find(&state);
    assert_eq!(marked(), 0, "closing takes the marks away");
    assert_eq!(longer, search("the"), "only the text searched for is marked");
    assert_eq!((shorter.1, longer.1), (json!(9), json!(4)));
    assert_ne!(shorter.0, longer.0);
    window.close();
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_self_signed_site_shows_the_certificate_error_and_never_loads() {
    on_display_thread(a_self_signed_site_shows_the_certificate_error_and_never_loads_in_a_view);
}

fn a_self_signed_site_shows_the_certificate_error_and_never_loads_in_a_view() {
    let dir = tempfile::tempdir().unwrap();
    let (cert, key) = (dir.path().join("cert.pem"), dir.path().join("key.pem"));
    let made = std::process::Command::new("openssl")
        .args(["req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:P-256", "-nodes", "-days", "2", "-subj", "/CN=cert.test", "-keyout"])
        .arg(&key)
        .arg("-out")
        .arg(&cert)
        .status()
        .unwrap();
    assert!(made.success(), "openssl made a certificate");
    let serve = format!(
        "import http.server, ssl\nc = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)\nc.load_cert_chain('{}', '{}')\ns = http.server.HTTPServer(('127.0.0.1', 0), http.server.SimpleHTTPRequestHandler)\ns.socket = c.wrap_socket(s.socket, server_side=True)\nprint(s.server_port, flush=True)\ns.serve_forever()",
        cert.display(),
        key.display()
    );
    let mut server = std::process::Command::new("python3").arg("-c").arg(serve).current_dir(dir.path()).stdout(std::process::Stdio::piped()).spawn().unwrap();
    let mut port = String::new();
    std::io::BufRead::read_line(&mut std::io::BufReader::new(server.stdout.take().unwrap()), &mut port).unwrap();
    let port = port.trim();
    let url = format!("https://127.0.0.1:{port}/");
    let state = view(ShieldLevel::Standard, "burner:0123456789abcdef0123456789abcdef");
    let error = || event(&state, "certificate_error");
    for seq in 1..=20 {
        state.events.borrow_mut().clear();
        *state.load.borrow_mut() = Some((url.clone(), seq));
        load(&state, None);
        if spin_until(|| error().is_some() || event(&state, "failed").is_some(), 5) && error().is_some() {
            break;
        }
        spin_until(|| false, 1);
    }
    let shown = error().expect("the certificate error page was asked for");
    assert_eq!((shown["url"].as_str(), shown["problem"].as_str()), (Some(url.as_str()), Some("name")), "{shown}");
    let leaf = glib::base64_decode(shown["chain"][0].as_str().unwrap());
    let read = std::process::Command::new("openssl").args(["x509", "-outform", "DER", "-in"]).arg(&cert).output().unwrap();
    assert_eq!(leaf, read.stdout, "the event carries the server's certificate");
    assert!(event(&state, "committed").is_none() && event(&state, "finished").is_none(), "nothing of the site loaded");
    server.kill().ok();
    server.wait().ok();
}

fn form_server() -> (u16, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let posts = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let seen = posts.clone();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut request = [0; 4096];
            let _ = stream.read(&mut request);
            let post = request.starts_with(b"POST");
            seen.fetch_add(post.into(), std::sync::atomic::Ordering::SeqCst);
            let body = if post {
                "<html><body><p>sent</p></body></html>"
            } else {
                "<html><body><form method=\"post\" action=\"/sent\"><input name=\"a\" value=\"1\"></form></body></html>"
            };
            let head =
                format!("HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = stream.write_all(format!("{head}{body}").as_bytes());
        }
    });
    (port, posts)
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn the_users_own_reload_of_a_posted_page_asks_to_send_it_again() {
    on_display_thread(the_users_own_reload_of_a_posted_page_asks_to_send_it_again_in_a_view);
}

fn the_users_own_reload_of_a_posted_page_asks_to_send_it_again_in_a_view() {
    let state = view(ShieldLevel::Standard, "burner:0123456789abcdef0123456789abcdef");
    let web = state.web().unwrap();
    let (port, posts) = form_server();
    let base = format!("http://127.0.0.1:{port}/");
    *state.load.borrow_mut() = Some((base.clone(), 1));
    load(&state, None);
    assert!(spin_until(|| event(&state, "finished").is_some(), 30), "the form loaded: {:?}", state.events.borrow());
    state.events.borrow_mut().clear();
    page_eval(&web, "document.forms[0].submit(); 'ok'");
    assert!(spin_until(|| event(&state, "finished").is_some_and(|p| p["url"] == format!("{base}sent")), 30), "the form was sent: {:?}", state.events.borrow());
    state.events.borrow_mut().clear();
    let mut shell = std::mem::ManuallyDrop::new(TarnWebView(state.clone(), None));
    shell.command("reload", &json!({}));
    assert!(spin_until(|| event(&state, "prompt").is_some(), 20), "the user's reload asks first: {:?}", state.events.borrow());
    assert_eq!(event(&state, "prompt").unwrap()["kind"], "resend form");
    assert!(!state.user_step.get(), "the step is used up");
    answer(&state, &json!({ "id": event(&state, "prompt").unwrap()["id"], "accept": false }));
    spin_until(|| false, 1);
    assert_eq!(posts.load(std::sync::atomic::Ordering::SeqCst), 1, "Cancel sends nothing");
    state.events.borrow_mut().clear();
    shell.command("reload", &json!({}));
    assert!(spin_until(|| event(&state, "prompt").is_some(), 20), "the next reload asks again: {:?}", state.events.borrow());
    answer(&state, &json!({ "id": event(&state, "prompt").unwrap()["id"], "accept": true }));
    assert!(spin_until(|| posts.load(std::sync::atomic::Ordering::SeqCst) == 2, 20), "Send Again sends the form again");
    state.drop_view();
}

/// Every built-in rule set and group is compiled, as `popup_view` needs.
pub(super) fn rules_ready() {
    filters::prepare_builtin();
    let ready = Rc::new(Cell::new(false));
    let flag = ready.clone();
    filters::when_groups_ready(Box::new(move || flag.set(true)));
    assert!(spin_until(|| ready.get() && ShieldLevel::ALL.iter().all(|l| filters::prepared(*l)), 60), "the rules are compiled");
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_window_a_page_opens_keeps_its_opener_its_store_and_its_rules_once_per_click() {
    on_display_thread(a_window_a_page_opens_keeps_its_opener_its_store_and_its_rules_once_per_click_in_a_view);
}

fn a_window_a_page_opens_keeps_its_opener_its_store_and_its_rules_once_per_click_in_a_view() {
    rules_ready();
    let state = view(ShieldLevel::Strict, "burner:0123456789abcdef0123456789abcdef");
    state.rules.paused.borrow_mut().insert("paused.test".to_owned());
    let web = open(&state);
    state.levels.borrow_mut().default = ShieldLevel::Strict;
    let opens = |script: &str| {
        state.events.borrow_mut().clear();
        page_eval(&web, script);
        spin_until(|| event(&state, "popup").is_some() || event(&state, "blocked").is_some(), 5);
        event(&state, "popup").and_then(|p| p["view"].as_u64())
    };
    state.turn.set(PopupTurn::Click);
    assert_eq!(opens("window.w = open('about:blank'); String(!!w)"), None, "a shell that takes no windows over gets the address alone");

    state.openers.set(true);
    state.turn.set(PopupTurn::Click);
    let id = opens("window.name = 'first'; window.w = open('about:blank'); 1").expect("a window of its own");
    assert_eq!(opens("open('about:blank'); 1"), None, "a second one from the same click");
    assert_eq!(event(&state, "blocked").unwrap()["reason"], "popup_limit");
    let mut shown = TarnWebView::new(Rc::new(|_, _| {}));
    take_popup(id, "taken");
    shown.set_prop("tab", Some(&json!("taken")));
    let window = shown.0.web().expect("the shell took the window over");
    assert_eq!(page_eval(&window, "opener && opener.name"), "first");
    assert_eq!(page_eval(&web, "String(w.opener === window && !w.closed)"), "true");
    assert_eq!(window.network_session(), web.network_session(), "the store of the page that opened it");
    assert_eq!((shown.0.level.get(), shown.0.levels.borrow().default), (ShieldLevel::Strict, ShieldLevel::Strict));
    assert!(shown.0.rules.paused.borrow().contains("paused.test"));
    assert!(!WebViewExt::settings(&window).unwrap().allows_file_access_from_file_urls());

    state.turn.set(PopupTurn::Click);
    let id = opens("window.w = open('about:blank', '', 'noopener'); 1").expect("a window without an opener");
    let apart = PARKED.with_borrow(|p| p.iter().find(|(parked, _)| *parked == id).map(|(_, s)| s.clone())).unwrap();
    assert_eq!(page_eval(&apart.web().unwrap(), "String(opener)"), "null");
    assert_eq!(page_eval(&web, "String(w)"), "null");
    drop_popup(id);
    assert!(apart.web().is_none(), "a window nobody takes over is gone");

    for (target, own) in [("_blank", false), ("named", true)] {
        state.turn.set(PopupTurn::Click);
        let link =
            format!("const a = document.createElement('a'); a.href = 'https://there.test/'; a.target = '{target}'; document.body.append(a); a.click(); 1");
        let id = opens(&format!("{{ {link} }}"));
        assert_eq!(event(&state, "popup").unwrap()["url"], "https://there.test/", "{target}");
        assert_eq!(id.is_some(), own, "{target}");
        id.into_iter().for_each(drop_popup);
    }

    for refused in ["open('file:///etc/passwd'); 1", "open('http://192.168.1.1/'); 1"] {
        state.turn.set(PopupTurn::Click);
        assert_eq!(opens(refused), None, "{refused}");
        assert!(event(&state, "popup").is_none(), "{refused}");
    }
    state.levels.borrow_mut().default = ShieldLevel::Lockdown;
    state.bursts.take();
    state.turn.take();
    let made = (0..=policy::POPUP_BURST).filter(|_| opens("open('about:blank'); 1").is_some()).count();
    assert_eq!(made, policy::POPUP_BURST, "Lockdown counts pop-ups in ten seconds, not clicks");
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_closed_window_stops_its_page_and_the_last_of_its_process_ends_it() {
    on_display_thread(a_closed_window_stops_its_page_and_the_last_of_its_process_ends_it_in_a_view);
}

fn a_closed_window_stops_its_page_and_the_last_of_its_process_ends_it_in_a_view() {
    rules_ready();
    let running = || processes::web_processes(std::path::Path::new("/proc"), std::process::id() as i32);
    for profile in ["display-window", "burner:0123456789abcdef0123456789abcdab"] {
        let before = running();
        let state = view(ShieldLevel::Standard, profile);
        state.openers.set(true);
        let web = open(&state);
        let window = || {
            state.events.borrow_mut().clear();
            state.turn.set(PopupTurn::Click);
            page_eval(&web, "window.beats = 0; window.w = open('about:blank'); w.setInterval(() => window.beats++, 50); 1");
            assert!(spin_until(|| event(&state, "popup").is_some(), 5));
            let id = event(&state, "popup").unwrap()["view"].as_u64().unwrap();
            assert!(spin_until(|| page_eval(&web, "String(window.beats > 3)") == "true", 10), "{profile}: the window runs");
            id
        };
        drop_popup(window());
        spin_until(|| false, 2);
        let beats = page_eval(&web, "String(window.beats)");
        spin_until(|| false, 1);
        assert_eq!(page_eval(&web, "String(window.beats)"), beats, "{profile}: the closed window's page stops");
        let last = window();
        let (_, lasting) = PARKED.with_borrow(|p| p.iter().find(|(id, _)| *id == last).cloned()).unwrap();
        let mine: Vec<i32> = running().difference(&before).copied().collect();
        assert_eq!(mine.len(), 1, "{profile}: one process for the page and its windows");
        state.drop_view();
        drop((web, state));
        spin_until(|| false, 1);
        assert_eq!(page_eval(&lasting.web().unwrap(), "1 + 1"), "2", "{profile}: a window outlives the page that opened it");
        drop(lasting);
        drop_popup(last);
        assert!(spin_until(|| !running().contains(&mine[0]), 15), "{profile}: the process ends with its last page");
    }
}

/// A web server and proxy that leaves every page where it is; returns its address and the request lines it saw.
fn staying_server() -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen: std::sync::Arc<std::sync::Mutex<Vec<String>>> = std::sync::Arc::default();
    let log = seen.clone();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut request = [0; 2048];
            let read = stream.read(&mut request).unwrap_or(0);
            log.lock().unwrap().push(String::from_utf8_lossy(&request[..read]).lines().next().unwrap_or_default().to_owned());
            let _ = stream.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n");
        }
    });
    (format!("http://127.0.0.1:{port}"), seen)
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_closed_window_that_keeps_navigating_goes_nowhere_and_ends() {
    on_display_thread(a_closed_window_that_keeps_navigating_goes_nowhere_and_ends_in_a_view);
}

fn a_closed_window_that_keeps_navigating_goes_nowhere_and_ends_in_a_view() {
    rules_ready();
    let running = || processes::web_processes(std::path::Path::new("/proc"), std::process::id() as i32);
    let (server, seen) = staying_server();
    let count = |part: &str| seen.lock().unwrap().iter().filter(|line| line.contains(part)).count();
    // Messages, as WebKit slows the timers of a window that is not shown.
    let storm = "let n = 0, last = 0; const { port1, port2 } = new MessageChannel(), form = document.createElement('form');
        document.documentElement.append(form); form.method = 'post';
        const go = () => { const to = (++n % 2 ? 'SERVER/local' : 'http://away.test/') + n; if (n % 4 < 2) location = to; else { form.action = to; form.submit(); } };
        port1.onmessage = () => { if (performance.now() > last + 4) { last = performance.now(); opener.beats++; go(); } port2.postMessage(0); };
        port2.postMessage(0); addEventListener('beforeunload', go); addEventListener('pagehide', go);"
        .replace("SERVER", &server);
    for round in 0..12 {
        let profile = if round % 2 == 0 { "display-storm" } else { "burner:0123456789abcdef0123456789abcdac" };
        let settings = webkit6::NetworkProxySettings::new(Some(&server), &[]);
        session::acquire(&StoreKey::parse(profile).unwrap()).unwrap().set_proxy_settings(webkit6::NetworkProxyMode::Custom, Some(&settings));
        let before = running();
        let state = view(ShieldLevel::Standard, profile);
        state.openers.set(true);
        let web = open(&state);
        state.turn.set(PopupTurn::Click);
        page_eval(&web, "window.beats = 0; window.w = open('about:blank'); 1");
        assert!(spin_until(|| event(&state, "popup").is_some(), 5));
        let id = event(&state, "popup").unwrap()["view"].as_u64().unwrap();
        let mine: Vec<i32> = running().difference(&before).copied().collect();
        assert_eq!(mine.len(), 1, "one process for the page and its window");
        let arrived = count("first");
        page_eval(&web, "w.location = 'http://away.test/first'; 1");
        assert!(spin_until(|| count("first") > arrived, 20), "round {round}: an open window's request arrives");
        page_eval(&web, &format!("w.eval({}); 1", json!(storm)));
        let beats = || page_eval(&web, "String(window.beats)");
        assert!(spin_until(|| beats().parse::<u32>().unwrap() > 20, 20), "round {round}: the window keeps navigating");
        drop_popup(id);
        spin_until(|| false, 1);
        let (asked, beat) = (count(""), beats());
        spin_until(|| false, 1);
        assert_eq!(beats(), beat, "round {round}: a closed window's page stops");
        assert_eq!(count(""), asked, "round {round}: it asks for nothing more");
        assert_eq!(count("/local"), 0, "round {round}: it never reached a local address");
        state.drop_view();
        drop((web, state));
        assert!(spin_until(|| !running().contains(&mine[0]), 15), "round {round}: its process ends");
    }
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_new_windows_first_load_is_the_users_only_at_the_address_let_through() {
    on_display_thread(a_new_windows_first_load_is_the_users_only_at_the_address_let_through_in_a_view);
}

fn a_new_windows_first_load_is_the_users_only_at_the_address_let_through_in_a_view() {
    rules_ready();
    let state = view(ShieldLevel::Standard, "burner:0123456789abcdef0123456789abcdef");
    let web = open(&state);
    state.openers.set(true);
    let window_of = |id: u64| PARKED.with_borrow(|p| p.iter().find(|(parked, _)| *parked == id).map(|(_, s)| s.clone())).unwrap();
    let decided = |window: &State, url: &str| window.events.borrow().iter().find(|(n, d)| n == "decided" && d["url"] == url).map(|(_, d)| d["user"] == true);
    state.events.borrow_mut().clear();
    state.turn.set(PopupTurn::Click);
    page_eval(&web, "window.w = open('https://there.test/'); 1");
    assert!(spin_until(|| event(&state, "popup").is_some(), 5));
    let id = event(&state, "popup").unwrap()["view"].as_u64().unwrap();
    let window = window_of(id);
    for (url, user) in [("https://there.test/", true), ("https://elsewhere.test/", false)] {
        assert!(spin_until(|| decided(&window, url).is_some(), 10), "{url}");
        assert_eq!(decided(&window, url), Some(user), "{url}");
        page_eval(&web, "w.location = 'https://elsewhere.test/'; 1");
    }
    drop_popup(id);
    for (let_through, user) in [("https://there.test/", true), ("https://elsewhere.test/", false)] {
        state.events.borrow_mut().clear();
        state.turn.set(PopupTurn::Click);
        page_eval(&web, "window.w = open('about:blank'); 1");
        assert!(spin_until(|| event(&state, "popup").is_some(), 5));
        let popup = event(&state, "popup").unwrap();
        assert_eq!(popup["agent"], false);
        let id = popup["view"].as_u64().unwrap();
        let window = window_of(id);
        *window.opening.borrow_mut() = Some(Url::parse(let_through).unwrap());
        page_eval(&web, "w.location = 'https://there.test/'; 1");
        assert!(spin_until(|| decided(&window, "https://there.test/").is_some(), 10));
        assert_eq!(decided(&window, "https://there.test/"), Some(user), "let through for {let_through}");
        assert!(window.opening.borrow().is_none());
        drop_popup(id);
    }
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_load_under_way_ends_when_the_agent_loses_its_site() {
    on_display_thread(a_load_under_way_ends_when_the_agent_loses_its_site_in_a_view);
}

fn a_load_under_way_ends_when_the_agent_loses_its_site_in_a_view() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let [here, there] = ["here", "there"].map(|page| format!("http://127.0.0.1:{port}/{page}"));
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            std::thread::spawn(move || {
                use std::io::{Read, Write};
                let mut request = [0; 4096];
                let _ = stream.read(&mut request);
                if request.starts_with(b"GET /there") {
                    std::thread::sleep(Duration::from_secs(2));
                }
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\n\r\n<title>there</title>");
            });
        }
    });
    let sites = |url: &str| json!([browser_core::agent::site_of(&Url::parse(url).unwrap()).unwrap()]);
    // The shell's own load is the agent's where it had the site, and else the user's.
    for (own, had, left, arrives) in [(false, true, false, true), (false, true, true, false), (true, true, true, false), (true, false, true, true)] {
        let mut shown = TarnWebView(view(ShieldLevel::Standard, "burner:0123456789abcdef0123456789abcdef"), None);
        let state = shown.0.clone();
        let web = state.web().unwrap();
        *state.load.borrow_mut() = Some((here.clone(), 1));
        load(&state, None);
        assert!(spin_until(|| event(&state, "finished").is_some(), 20), "{:?}", state.events.borrow());
        shown.set_prop("agentSites", Some(&if had { sites(&there) } else { json!([]) }));
        state.events.borrow_mut().clear();
        if own {
            *state.load.borrow_mut() = Some((there.clone(), 2));
            load(&state, None);
        } else {
            page_eval(&web, &format!("const a = document.createElement('a'); a.href = '{there}'; document.body.append(a); a.click(); 1"));
        }
        assert!(spin_until(|| event(&state, "started").is_some(), 10), "{:?}", state.events.borrow());
        shown.set_prop("agentSites", Some(&if left { json!([]) } else { sites(&there) }));
        assert!(spin_until(|| event(&state, "committed").is_some() || event(&state, "stopped").is_some(), 10));
        spin_until(|| false, 3);
        assert_eq!(event(&state, "committed").is_some(), arrives, "own {own}, had {had}, left {left}: {:?}", state.events.borrow());
    }
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_sign_in_window_asks_nothing_about_printing() {
    on_display_thread(a_sign_in_window_asks_nothing_about_printing_in_a_view);
}

fn a_sign_in_window_asks_nothing_about_printing_in_a_view() {
    let state = view(ShieldLevel::Standard, "burner:0123456789abcdef0123456789abcdef");
    state.cards.set(true);
    let window = gtk::Window::builder().default_width(400).default_height(300).child(state.container()).build();
    window.present();
    state.printing.set(true);
    let web = open(&state);
    assert!(spin_until(|| web.is_mapped(), 10), "the page is on screen");
    assert!(!state.printing.get(), "what another page printed does not count for this one");
    for sign_in in [true, false] {
        *state.auth_redirect.borrow_mut() = sign_in.then(|| "abc.chromiumapp.org".to_owned());
        page_eval(&web, "print(); 1");
        spin_until(|| event(&state, "notice").is_some(), if sign_in { 2 } else { 10 });
        assert_eq!(event(&state, "notice").is_none(), sign_in, "{:?}", state.events.borrow());
    }
}

#[test]
#[ignore = "needs a display and WebKitGTK; run scripts/test-display.sh"]
fn a_page_under_a_card_starts_nothing_until_the_card_goes() {
    on_display_thread(a_page_under_a_card_starts_nothing_until_the_card_goes_in_a_view);
}

fn a_page_under_a_card_starts_nothing_until_the_card_goes_in_a_view() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            use std::io::{Read, Write};
            let mut stream = stream;
            let _ = stream.read(&mut [0; 4096]);
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\n\r\n<title>there</title>");
        }
    });
    let here = format!("http://127.0.0.1:{port}/here");
    let away = |state: &State| event(state, "committed").is_some_and(|c| c["url"].as_str().is_some_and(|u| u.contains("/away")));
    let tries = format!("clearInterval(window.t); window.t = setInterval(() => location = 'http://127.0.0.1:{port}/away?' + Math.random(), 100); 1");
    for cards in [false, true] {
        let mut shown = TarnWebView(view(ShieldLevel::Standard, "burner:0123456789abcdef0123456789abcdef"), None);
        let state = shown.0.clone();
        shown.set_prop("cards", Some(&json!(cards)));
        let web = state.web().unwrap();
        let go = |url: &str| {
            state.events.borrow_mut().clear();
            state.load.replace(Some((url.to_owned(), state.commits.get() + 1)));
            load(&state, None);
        };
        go(&here);
        assert!(spin_until(|| event(&state, "finished").is_some(), 20), "the page loaded");
        state.events.borrow_mut().clear();
        state.emit("failed", json!({ "url": "http://dead.test/", "message": "" }));
        page_eval(&web, &tries);
        if !cards {
            assert!(spin_until(|| away(&state), 10), "a shell without cards leaves the page free");
            continue;
        }
        assert!(!spin_until(|| away(&state), 2), "it stays where it is under the card");
        shown.command("cover", &json!({ "on": false }));
        assert!(spin_until(|| away(&state), 10), "and goes on once the card is gone");
        state.emit("certificate_error", json!({ "url": "https://bad.test/" }));
        go(&here);
        assert!(spin_until(|| event(&state, "committed").is_some_and(|c| c["url"] == here.as_str()), 10), "the user's own load");
        page_eval(&web, &tries);
        assert!(spin_until(|| away(&state), 10), "which takes the card away");
    }
}
