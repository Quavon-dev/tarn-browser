// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::io::{BufReader, Read};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;

use ai::ApiToken;
use ai::transport::Response;
use browser_core::assistant::{ProfileKind, SUMMARY_ATTACHED};

use super::*;
use crate::data::Memory;
use crate::device::{Kept, LISTENED, ON_DEVICE, PROVIDER};

const CLAUDE: &str = "https://api.anthropic.com/v1/messages";
const OPENAI: &str = "https://api.openai.com/v1/responses";

/// Answers from this process only: what a test lets out of `gate`, or `reply` at once.
#[derive(Debug, Default)]
struct Fake {
    asked: Mutex<Vec<(String, String)>>,
    reply: Mutex<String>,
    gate: Mutex<Option<Receiver<String>>>,
}

struct Gate(Receiver<String>, Vec<u8>);

impl Read for Gate {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        if self.1.is_empty() {
            self.1 = self.0.recv().unwrap_or_default().into_bytes();
        }
        let n = self.1.len().min(into.len());
        into[..n].copy_from_slice(&self.1[..n]);
        self.1.drain(..n);
        Ok(n)
    }
}

fn delta(text: &str) -> String {
    format!("data: {}\n\n", json!({ "type": "content_block_delta", "delta": { "type": "text_delta", "text": text } }))
}

const STOP: &str = "data: {\"type\":\"message_stop\"}\n\n";

impl Transport for Fake {
    fn post<'a>(&self, url: &str, headers: &[(&str, &str)], body: &[u8], _: u64, _: &'a AtomicBool) -> Result<Response<'a>, AiError> {
        let key = headers.iter().find_map(|(n, v)| match *n {
            "x-api-key" => Some(*v),
            "authorization" => v.strip_prefix("Bearer "),
            _ => None,
        });
        self.asked.lock().unwrap().push((url.to_owned(), format!("{} {}", key.unwrap_or_default(), String::from_utf8_lossy(body))));
        if let Some(gate) = self.gate.lock().unwrap().take() {
            return Ok(Response { status: 200, body: Box::new(BufReader::new(Gate(gate, Vec::new()))) });
        }
        let text = self.reply.lock().unwrap().clone();
        let reply = if url == OPENAI {
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Hi\"}\n\ndata: {\"type\":\"response.completed\"}\n\n".to_owned()
        } else {
            delta(&text) + STOP
        };
        Ok(Response { status: 200, body: Box::new(BufReader::new(std::io::Cursor::new(reply.into_bytes()))) })
    }
}

struct Test {
    _dir: tempfile::TempDir,
    session: Session<Memory>,
    net: Arc<Fake>,
    keys: &'static Kept,
    profile: Id,
}

impl Test {
    /// A window on `https://a.test/` with the assistant on and a key for Claude.
    fn new() -> Test {
        let dir = tempfile::tempdir().unwrap();
        let mut session = Session::<Memory>::open(dir.path(), Arc::new(|| {}));
        session.setup = None;
        let (net, keys): (_, &'static Kept) = (Arc::new(Fake { reply: Mutex::new("Hello **you**".into()), ..Fake::default() }), Box::leak(Box::default()));
        PROVIDER.set(Some((net.clone(), keys)));
        ai::secrets::store_token(keys, Provider::ClaudeApi.key_account().unwrap(), &ApiToken::new("claude-key".into())).unwrap();
        let profile = session.shell.profile_id().unwrap();
        session.shell.core.disk.set_profile_ai(profile, true).unwrap();
        let mut test = Test { _dir: dir, session, net, keys, profile };
        test.call(json!({ "do": "size", "width": 411.0, "height": 891.0 }));
        test.visit("https://a.test/", "Alpha");
        test
    }

    fn call(&mut self, call: Value) -> Value {
        self.session.call(&call.to_string())
    }

    fn act(&mut self, act: &str, fields: Value) -> Value {
        self.call(does_test(act, fields))
    }

    fn event(&mut self, name: &str, data: Value) -> Value {
        let view = crate::session::tab_name(self.session.shell.model.active.unwrap());
        self.call(json!({ "do": "event", "view": view, "name": name, "data": data }))
    }

    fn visit(&mut self, url: &str, title: &str) {
        self.call(json!({ "do": "open", "text": url }));
        self.event("committed", json!({ "url": url, "title": title }));
        self.event("finished", json!({ "url": url, "title": title }));
    }

    fn part(&mut self, name: &str) -> Value {
        self.session.all()["parts"][name].clone()
    }

    fn panel(&mut self) -> Value {
        self.part("assistant")
    }

    fn rows(&mut self) -> Vec<Value> {
        self.part("chat")["rows"].as_array().cloned().unwrap_or_default()
    }

    /// Takes in what threads leave until `done`; what the answers carried on the way.
    fn until(&mut self, done: impl Fn(&Test) -> bool) -> Vec<Value> {
        let (since, mut answers) = (Instant::now(), Vec::new());
        while !done(self) {
            assert!(since.elapsed() < Duration::from_secs(10), "nothing came");
            answers.push(self.call(json!({ "do": "wake" })));
            std::thread::sleep(Duration::from_millis(2));
        }
        answers
    }

    fn answered(&mut self) {
        self.until(|t| t.session.shell.chat.running.is_none());
    }

    fn ask(&mut self, question: &str) {
        self.act("text", json!({ "text": question }));
        self.act("send", json!({}));
    }

    fn asked(&self) -> Vec<(String, String)> {
        self.net.asked.lock().unwrap().clone()
    }

    fn origin(&self) -> Origin {
        Origin { profile: self.profile, kind: ProfileKind::Normal, level: ShieldLevel::Standard }
    }

    fn feature(&self, feature: AiFeature, on: bool) {
        assert!(feature.set(&self.session.shell.core.disk, self.profile, on));
    }

    fn gate(&self) -> Sender<String> {
        let (let_out, gate) = channel();
        *self.net.gate.lock().unwrap() = Some(gate);
        let_out
    }

    fn read_page(&mut self, answer: &Value, text: &str) -> Value {
        let read = answer["effects"].as_array().unwrap().iter().find(|e| e["name"] == "readText").expect("the page is read").clone();
        self.event("pageText", json!({ "seq": read["args"]["seq"], "url": "https://a.test/", "text": text }))
    }
}

fn does_test(act: &str, mut fields: Value) -> Value {
    (fields["do"], fields["act"]) = (json!("assistant"), json!(act));
    fields
}

fn note(id: Id) -> Pill {
    Pill::Note(id, "n".into())
}

fn page(url: &str) -> Pill {
    Pill::Page { url: url.into(), title: "A".into(), text: "body".into() }
}

#[test]
fn a_question_is_answered_drawn_and_kept_and_leaves_the_shell_when_the_panel_closes() {
    let mut t = Test::new();
    assert!(!t.session.all()["parts"].as_object().unwrap().contains_key("assistant"), "nothing before it opens");
    let opened = t.act("open", json!({}));
    assert_eq!(opened["parts"]["assistant"]["empty"]["sent"], chat::SENT, "what is sent is named before the first question");
    assert!(t.asked().is_empty(), "opening sends nothing");
    t.ask("Who?");
    t.answered();
    assert_eq!(t.asked().len(), 1);
    let rows = t.rows();
    assert_eq!((rows[0]["you"].as_bool(), rows[0]["text"].as_str()), (Some(true), Some("Who?")));
    assert_eq!(rows[1]["blocks"][0]["spans"][1]["text"], "you");
    assert_eq!(rows[1]["blocks"][0]["spans"][1]["bold"], true);
    assert_eq!(rows[1]["by"], "Answered by Claude API");
    assert_eq!(t.panel()["title"], "Who?");
    assert_eq!(t.session.shell.core.disk.chat_titles(t.profile).unwrap().len(), 1);

    let copied = t.act("copy", json!({ "ix": 1 }));
    assert!(copied["effects"].as_array().unwrap().contains(&json!({ "do": "copy", "text": "Hello **you**" })));
    let closed = t.act("close", json!({}));
    assert_eq!(closed["parts"]["assistant"], json!({ "open": false }));
    assert_eq!(closed["parts"]["chat"], json!({ "rows": [] }));
    assert!(!t.session.all().to_string().contains("Hello"), "no answer in the state of a closed panel");
    t.act("open", json!({}));
    assert_eq!(t.rows().len(), 2, "the conversation is still there");
}

#[test]
fn a_streaming_answer_changes_only_its_own_part_and_stop_ends_it() {
    let mut t = Test::new();
    let out = t.gate();
    t.act("open", json!({}));
    t.ask("Who?");
    assert_eq!(t.panel()["send"]["label"], "Stop");
    out.send(delta("One")).unwrap();
    t.until(|t| t.session.shell.chat.answer == "One");
    t.session.all();
    out.send(delta(" two")).unwrap();
    let answers = t.until(|t| t.session.shell.chat.answer == "One two");
    let grown: Vec<&Value> = answers.iter().filter(|a| a["parts"] != json!({})).collect();
    assert_eq!(grown.len(), 1);
    assert_eq!(
        grown[0]["parts"],
        json!({ "answer": { "blocks": [{ "kind": "text", "spans": [{ "text": "One two", "bold": false, "italic": false, "strike": false, "code": false, "link": null }] }] } })
    );
    t.act("stop", json!({}));
    let panel = t.panel();
    assert_eq!((panel["send"]["label"].as_str(), panel["notice"]["text"].as_str()), (Some("Send"), Some("Stopped.")));
    assert!(t.rows()[1]["faded"].as_bool().unwrap());
    out.send(delta(" three") + STOP).ok();
    std::thread::sleep(FRAME * 3);
    t.call(json!({ "do": "wake" }));
    assert!(!t.part("chat").to_string().contains("three"), "a stopped request adds nothing");
}

#[test]
fn every_word_of_a_frame_comes_as_one_and_a_thread_that_died_ends_the_request() {
    let (tx, rx) = channel();
    tx.send(Msg::Model("M".into())).unwrap();
    for text in ["a", "b", "c"] {
        tx.send(Msg::Text(text.into())).unwrap();
    }
    assert_eq!(Heard::next(&rx), Heard { model: Some("M".into()), text: "abc".into(), end: None });
    tx.send(Msg::Text("d".into())).unwrap();
    tx.send(Msg::End(Ok(()))).unwrap();
    assert_eq!(Heard::next(&rx), Heard { model: None, text: "d".into(), end: Some(Ok(())) });
    drop(tx);
    assert!(matches!(Heard::next(&rx).end, Some(Err(_))));
}

#[test]
fn a_key_goes_only_to_its_own_api_and_nothing_is_sent_without_one() {
    let mut t = Test::new();
    t.act("open", json!({}));
    assert!(settings::set_provider(&t.session.shell.core.disk, Provider::OpenAiApi));
    t.ask("Who?");
    t.answered();
    assert!(t.asked().is_empty(), "the Claude key never goes to OpenAI");
    let notice = t.panel()["notice"].clone();
    assert!(notice["text"].as_str().unwrap().ends_with(NOT_CONNECTED));
    assert_eq!(notice["act"]["opens"], "settings:ai");
    ai::secrets::store_token(t.keys, Provider::OpenAiApi.key_account().unwrap(), &ApiToken::new("openai-key".into())).unwrap();
    std::thread::sleep(Duration::from_millis(chat::MIN_SEND_INTERVAL_MS as u64));
    t.act("retry", json!({}));
    t.answered();
    let asked = t.asked();
    assert_eq!((asked.len(), asked[0].0.as_str()), (1, OPENAI));
    assert!(asked[0].1.starts_with("openai-key ") && asked[0].1.contains("\"store\":false") && !asked[0].1.contains("\"tools\""));
    assert!(settings::set_provider(&t.session.shell.core.disk, Provider::ClaudeApi));
    assert!(settings::set_model(&t.session.shell.core.disk, Provider::ClaudeApi, 2));
    std::thread::sleep(Duration::from_millis(chat::MIN_SEND_INTERVAL_MS as u64));
    t.ask("And?");
    t.answered();
    let asked = t.asked();
    assert_eq!((asked.len(), asked[1].0.as_str()), (2, CLAUDE));
    assert!(asked[1].1.starts_with("claude-key ") && asked[1].1.contains(settings::CLAUDE_MODELS[2].0), "the chosen model answers");
    assert!(!t.session.all().to_string().contains("-key"), "no key in the state");
}

struct Own;

impl LocalModel for Own {
    fn availability(&self) -> ai::Availability {
        ai::Availability::Available
    }

    fn respond(&self, _: &ai::Request, _: &AtomicBool, on_text: &mut dyn FnMut(&str), _: ai::local::Checked) -> Result<(), AiError> {
        on_text("From here");
        Ok(())
    }
}

#[test]
fn the_systems_model_answers_commands_and_their_retries_and_a_question_goes_where_chosen() {
    let mut t = Test::new();
    ON_DEVICE.set(Some((&Own, settings::ON_DEVICE)));
    t.act("open", json!({}));
    t.ask("/Explain a tide");
    t.answered();
    let told = |t: &mut Test| t.rows().last().map(|row| row["by"].clone());
    let own = Some(json!(format!("Answered by {}", settings::ON_DEVICE)));
    assert_eq!((told(&mut t), t.asked().len()), (own.clone(), 0), "a command the device answers sends nothing");
    let wait = || std::thread::sleep(Duration::from_millis(chat::MIN_SEND_INTERVAL_MS as u64));
    wait();
    t.act("retry", json!({}));
    t.answered();
    assert_eq!((told(&mut t), t.asked().len()), (own, 0));
    wait();
    t.ask("Who?");
    t.answered();
    assert_eq!((told(&mut t), t.asked().len()), (Some(json!("Answered by Claude API")), 1));
}

#[test]
fn a_provider_no_phone_has_sends_nothing() {
    let (net, keys): (_, &'static Kept) = (Arc::new(Fake::default()), Box::leak(Box::default()));
    let request = ai::Request { system: "s".into(), page: None, question: "q".into() };
    for provider in [Provider::ClaudeCli, Provider::CodexCli, Provider::Ollama] {
        let end = ask((provider, None), keys, net.clone(), None, &request, &AtomicBool::new(false), &|_| {});
        assert!(matches!(end, Err(AiError::Unavailable(ref why)) if why == NOT_CONNECTED));
    }
    assert!(net.asked.lock().unwrap().is_empty());
}

#[test]
fn the_chat_ends_once_the_window_shows_what_it_may_not_see() {
    let mut t = Test::new();
    let attached = |t: &mut Test| t.panel()["chips"].as_array().is_some_and(|c| !c.is_empty());
    let hold = |t: &mut Test| {
        t.act("open", json!({}));
        let origin = t.origin();
        t.session.shell.chat_attach(origin, note(1));
        assert!(attached(t));
    };
    hold(&mut t);
    t.call(json!({ "do": "newTab" }));
    assert!(attached(&mut t), "the same profile keeps its conversation");

    t.call(json!({ "do": "private", "on": true }));
    assert_eq!(t.panel()["closed"], NOT_HERE);
    assert!(t.session.shell.chat.talk.is_none(), "a private space ends the chat");
    t.call(json!({ "do": "private", "on": false }));
    assert!(!attached(&mut t) && t.panel()["closed"].is_null(), "back in the profile the chat starts empty");

    hold(&mut t);
    t.call(json!({ "do": "burner" }));
    assert_eq!(t.panel()["closed"], NOT_HERE, "nor in a burner tab");
    let burner = t.session.shell.model.active.unwrap();
    t.call(json!({ "do": "close", "tab": crate::session::tab_name(burner) }));

    t.visit("https://a.test/", "Alpha");
    hold(&mut t);
    let about = t.session.shell.site_about();
    t.call(json!({ "do": "siteLevel", "about": about, "level": "lockdown", "confirmed": true }));
    assert_eq!(t.panel()["closed"], NOT_HERE, "nor on a Lockdown page");
    t.call(json!({ "do": "siteLevel", "about": about, "level": null }));

    hold(&mut t);
    t.call(json!({ "do": "setting", "act": "ai", "on": false }));
    assert_eq!(t.panel()["closed"], OFF);
    assert!(t.session.shell.chat.talk.is_none(), "AI turned off ends the chat");
    t.act("close", json!({}));
    let refused = t.act("open", json!({}));
    assert_eq!(refused["parts"]["prompts"]["notice"]["text"], OFF);
    assert!(!t.session.shell.chat.open);
}

#[test]
fn deleting_the_chats_or_the_profile_ends_only_that_profiles_chat() {
    let mut t = Test::new();
    t.act("open", json!({}));
    let origin = t.origin();
    t.session.shell.chat_attach(origin, note(1));
    t.session.shell.forget_chat_of(t.profile + 1);
    assert_eq!(t.panel()["chips"].as_array().unwrap().len(), 1, "another profile's chat stays");
    t.call(json!({ "do": "setting", "act": "deleteChats", "confirmed": true }));
    assert!(t.panel()["chips"].as_array().unwrap().is_empty());
}

#[test]
fn a_selection_command_sends_only_when_its_selection_was_attached() {
    let mut t = Test::new();
    t.act("open", json!({}));
    let origin = t.origin();
    t.session.shell.chat_attach(origin, note(1));
    let locked = Origin { level: ShieldLevel::Lockdown, ..origin };
    t.session.shell.chat_take(locked, Pill::Selection { url: "https://bank.test/".into(), text: "secret".into() }, Some("Explain"));
    assert!(t.rows().is_empty() && !t.panel()["notice"].is_null(), "a refused selection sends nothing, not even the note");
    t.act("close", json!({}));
    t.event("assistantSelection", json!({ "url": "https://a.test/", "text": "tides", "command": "Explain" }));
    assert_eq!(t.panel()["open"], true, "a selection opens the panel");
    t.answered();
    let asked = t.asked();
    assert!(asked.len() == 1 && asked[0].1.contains("tides") && asked[0].1.contains("Explain Selection 1"), "{asked:?}");
}

#[test]
fn a_page_command_attaches_the_page_and_waits_for_send() {
    let mut t = Test::new();
    let pinched = t.event("pinched", json!({ "scale": 0.4 }));
    assert_eq!(t.panel()["open"], true);
    t.read_page(&pinched, "body");
    let panel = t.panel();
    assert_eq!((&panel["chips"][0]["label"], &panel["question"]["text"]), (&json!("Page 1: Alpha"), &json!("/Summarize ")));
    assert!(panel["willSend"].as_str().unwrap().starts_with("Will send with your question ("));
    assert!(t.rows().is_empty() && t.asked().is_empty(), "nothing is sent before Send");
    t.act("text", json!({ "text": "my draft" }));
    let origin = t.origin();
    t.session.shell.chat_take(origin, page("https://a.test/2"), Some(commands::SUMMARIZE));
    assert_eq!(t.panel()["question"]["text"], "my draft", "a draft is kept");
    t.session.shell.chat_take(Origin { kind: ProfileKind::Private, ..origin }, page("https://a.test/3"), Some(commands::SUMMARIZE));
    assert_eq!(t.panel()["chips"].as_array().unwrap().len(), 2, "never a private space's page");
    t.act("remove", json!({ "ix": 0 }));
    assert_eq!(t.panel()["chips"].as_array().unwrap().len(), 1);
}

#[test]
fn summarise_starts_nothing_where_it_is_not_offered_or_the_chat_holds_unsent_pills() {
    let mut t = Test::new();
    let origin = t.origin();
    let news = || page("https://news.test/a");
    assert_eq!(t.session.shell.chat_summarise(origin, news()), Err(NOT_HERE), "off until its switch is on");
    t.feature(AiFeature::Summary, true);
    assert_eq!(t.session.shell.chat_summarise(origin, page("http://192.168.1.2/")), Err(NOT_HERE), "never a home-network page");
    assert_eq!(t.session.shell.chat_summarise(origin, page("file:///sdcard/a.html")), Err(NOT_HERE), "never a local file");
    assert_eq!(t.session.shell.chat_summarise(Origin { level: ShieldLevel::Lockdown, ..origin }, news()), Err(NOT_HERE), "nor a Lockdown one");
    t.act("open", json!({}));
    t.session.shell.chat_attach(origin, page("https://news.test/b"));
    assert_eq!(t.session.shell.chat_summarise(origin, news()), Err(SUMMARY_ATTACHED));
    assert_eq!(t.panel()["chips"].as_array().unwrap().len(), 1, "what the user attached stays as it was");
    assert!(t.asked().is_empty());
}

#[test]
fn summarise_sends_the_page_alone_in_a_chat_that_keeps_the_typed_question_and_is_never_saved() {
    let mut t = Test::new();
    t.feature(AiFeature::Summary, true);
    t.act("open", json!({}));
    t.ask("first");
    t.answered();
    t.act("text", json!({ "text": "my draft" }));
    let origin = t.origin();
    assert_eq!(t.session.shell.chat_summarise(origin, page("https://news.test/a")), Ok(()));
    t.answered();
    let panel = t.panel();
    assert_eq!((panel["chips"].as_array().unwrap().len(), &panel["question"]["text"]), (1, &json!("my draft")));
    let asked = t.asked();
    assert!(asked.len() == 2 && asked[1].1.contains("Summarize Page 1") && !asked[1].1.contains("first"), "{asked:?}");
    assert_eq!(t.session.shell.core.disk.chat_titles(t.profile).unwrap().len(), 1, "the summary is not kept, the chat before it is");
}

#[test]
fn a_chat_is_restored_renamed_searched_and_deleted_only_after_the_question() {
    let mut t = Test::new();
    t.act("open", json!({}));
    t.ask("Hi?");
    t.answered();
    t.act("pane", json!({ "id": "chats" }));
    let id = t.panel()["pane"]["rows"][0]["call"]["id"].clone();
    t.act("rename", json!({ "id": id }));
    t.act("renameChat", json!({ "text": " " }));
    assert!(t.panel()["pane"]["rename"]["error"].is_string());
    t.act("renameChat", json!({ "text": "Tides" }));
    assert_eq!(t.panel()["pane"]["rows"][0]["label"], "Tides");
    t.act("rename", json!({ "id": id }));
    let save = t.panel()["pane"]["rename"]["call"].clone();
    t.call(json!({ "do": "back" }));
    for title in ["Moon", " "] {
        let mut save = save.clone();
        save["text"] = json!(title);
        t.call(save);
        assert_eq!(t.panel()["pane"]["rows"][0]["label"], "Moon", "a title is saved after its form closed, an empty one is not");
    }
    t.act("rename", json!({ "id": id }));
    t.act("close", json!({}));
    let mut tides = save.clone();
    tides["text"] = json!("Tides");
    t.call(tides);
    t.act("open", json!({}));
    assert_eq!(t.panel()["pane"]["rows"][0]["label"], "Tides", "closing the panel saves it as well");
    t.act("chatsText", json!({ "text": "zzz" }));
    assert_eq!(t.panel()["pane"]["empty"], "No chats match.");
    t.act("new", json!({}));
    assert!(t.rows().is_empty());
    t.act("chat", json!({ "id": id }));
    assert_eq!((t.rows().len(), t.panel()["title"].clone()), (2, json!("Tides")));

    let asks = t.act("deleteChat", json!({ "id": id }));
    assert_eq!(asks["result"]["confirm"]["title"], "Delete Tides?");
    assert_eq!(t.rows().len(), 2, "nothing goes before the user agrees");
    t.act("deleteChat", json!({ "id": id, "confirmed": true }));
    assert!(t.rows().is_empty() && t.session.shell.core.disk.chat_titles(t.profile).unwrap().is_empty());
}

#[test]
fn editing_the_last_question_puts_it_back_in_the_field() {
    let mut t = Test::new();
    t.act("open", json!({}));
    t.ask("Hi?");
    t.answered();
    let placed = t.panel()["question"]["placed"].as_u64().unwrap();
    t.act("edit", json!({}));
    let question = t.panel()["question"].clone();
    assert_eq!(question["text"], "Hi?");
    assert!(question["placed"].as_u64().unwrap() > placed);
    assert!(t.rows().is_empty() && t.session.shell.core.disk.chat_titles(t.profile).unwrap().is_empty(), "its chat held nothing else");
}

#[test]
fn a_link_asks_with_its_whole_address_and_a_refused_one_opens_nothing() {
    let mut t = Test::new();
    t.act("open", json!({}));
    let tabs = t.session.shell.tab_count();
    let asks = t.act("link", json!({ "url": "https://b.test/x?q=1" }));
    assert_eq!(asks["result"]["confirm"]["title"], "Open a page on b.test?");
    assert_eq!(asks["result"]["confirm"]["detail"], "https://b.test/x?q=1");
    for refused in ["http://192.168.1.1/", "file:///sdcard/a.html", "javascript:alert(1)", "https://user:pass@b.test/"] {
        t.act("link", json!({ "url": refused, "confirmed": true }));
    }
    assert_eq!(t.session.shell.tab_count(), tabs, "no tab before the question or for a refused link");
    assert!(t.session.shell.notice.as_deref().unwrap().starts_with("This link cannot be opened: "));
    t.act("link", json!({ "url": "https://b.test/x?q=1", "confirmed": true }));
    assert_eq!(t.session.shell.tab_count(), tabs + 1);
    assert!(!t.session.shell.chat.open);
}

#[test]
fn insert_into_page_types_the_last_answer_only_where_the_chat_belongs() {
    let mut t = Test::new();
    let out = t.gate();
    t.act("open", json!({}));
    t.ask("Hi?");
    let inserted = |answer: Value| answer["effects"].as_array().unwrap().iter().any(|e| e["name"] == "insertText" && e["args"]["text"] == "Hello");
    out.send(delta("Hello")).unwrap();
    t.until(|t| t.session.shell.chat.answer == "Hello");
    assert!(!inserted(t.act("insert", json!({}))), "nothing while the answer streams");
    out.send(STOP.into()).unwrap();
    t.answered();
    assert!(inserted(t.act("insert", json!({}))));
    t.session.shell.core.disk.set_profile_ai(t.profile, false).unwrap();
    assert!(!inserted(t.act("insert", json!({}))), "never while the profile's AI switch is off");
}

#[test]
fn browse_for_me_drives_one_hidden_view_and_closes_it_when_the_run_ends() {
    let mut t = Test::new();
    let view = |t: &mut Test| -> Option<Value> { t.part("views").as_array().unwrap().iter().find(|v| v["kind"] == "browse").cloned() };
    let prop = |v: &Value, name: &str| v["props"].as_array().unwrap().iter().find(|p| p[0] == name).unwrap()[1].clone();
    t.act("open", json!({}));
    t.act("text", json!({ "text": "tides" }));
    t.act("browse", json!({}));
    assert!(view(&mut t).is_none(), "off by default");
    t.feature(AiFeature::Browse, true);
    let started = t.act("browse", json!({}));
    let later = started["effects"].as_array().unwrap().iter().find(|e| e["do"] == "later").expect("each page has its time").clone();
    assert_eq!(later["ms"], browser_core::browse::PAGE_TIMEOUT_MS);
    let shown = view(&mut t).unwrap();
    let (name, search) = (shown["view"].as_str().unwrap().to_owned(), prop(&shown, "load")["url"].as_str().unwrap().to_owned());
    assert_eq!(search, "https://duckduckgo.com/?q=tides");
    assert!(prop(&shown, "profile").as_str().unwrap().starts_with("burner:"), "a store of its own");
    let panel = t.panel();
    assert_eq!((&panel["question"]["text"], &panel["send"]["label"]), (&json!(""), &json!("Stop")));

    let event = |t: &mut Test, name: &str, what: &str, data: Value| t.call(json!({ "do": "event", "view": name, "name": what, "data": data }));
    assert_eq!(event(&mut t, "browse:999", "finished", json!({ "url": search }))["effects"], json!([]), "a view of another run gets nothing");
    let refused = event(&mut t, &name, "prompt", json!({ "id": 3 }));
    assert_eq!(refused["effects"][0]["args"], json!({ "id": 3, "accept": false }));
    let read = event(&mut t, &name, "finished", json!({ "url": search, "title": "DuckDuckGo" }));
    assert_eq!(read["effects"][0]["name"], "readResultLinks");
    let answer =
        json!({ "seq": read["effects"][0]["args"]["seq"], "url": search, "text": "file:///sdcard/a.html\nhttp://192.168.1.1/\nhttps://sea.test/tides" });
    event(&mut t, &name, "resultLinks", answer);
    assert_eq!(prop(&view(&mut t).unwrap(), "load")["url"], "https://sea.test/tides");
    t.call(later["call"].clone());
    assert!(view(&mut t).is_some(), "a timer of a page before leaves this one alone");
    let read = event(&mut t, &name, "finished", json!({ "url": "https://sea.test/tides", "title": "Tides" }));
    assert_eq!(read["effects"][0]["name"], "readText");
    event(&mut t, &name, "pageText", json!({ "seq": read["effects"][0]["args"]["seq"], "url": "https://sea.test/tides", "text": "high water" }));
    assert!(view(&mut t).is_none(), "the view closes when the run ends");
    t.answered();
    let asked = t.asked();
    assert!(asked.len() == 1 && asked[0].1.contains("high water") && asked[0].1.contains("tides"), "{asked:?}");
    assert!(t.part("chat").to_string().contains("sea.test"), "the answer names its source");
    assert!(t.session.shell.core.disk.chat_titles(t.profile).unwrap().is_empty(), "such a chat is never saved");

    t.act("text", json!({ "text": "again" }));
    t.act("browse", json!({}));
    assert!(view(&mut t).is_some());
    t.act("stop", json!({}));
    assert!(view(&mut t).is_none());
}

#[test]
fn tabs_are_grouped_as_proposed_only_after_the_question() {
    let mut t = Test::new();
    for ix in 0..3 {
        t.call(json!({ "do": "open", "text": format!("https://b{ix}.test/"), "new": true }));
        t.event("committed", json!({ "url": format!("https://b{ix}.test/"), "title": format!("B{ix}") }));
    }
    let ids: Vec<Id> = t.session.shell.model.tabs.iter().map(|t| t.id).collect();
    *t.net.reply.lock().unwrap() = json!({ "groups": [{ "name": "Sea\u{202e}", "tab_ids": [ids[1], ids[2]] }] }).to_string();
    let grouped = |t: &Test| t.session.shell.model.tabs.iter().filter(|t| t.group_id.is_some()).count();
    let propose = |t: &mut Test| {
        t.act("group", json!({}));
        assert!(t.part("prompts")["notice"]["text"].as_str().unwrap().starts_with("Asking"));
        t.until(|t| t.session.shell.chat.proposal.is_some());
        assert_eq!(t.part("prompts")["notice"], Value::Null, "the question takes the place of the wait for it");
        t.part("prompts")["card"].clone()
    };
    let card = propose(&mut t);
    assert_eq!((&card["title"], &card["lines"][0]["text"]), (&json!("Group tabs as the assistant suggests?"), &json!("Sea (2). You can undo this.")));
    assert_eq!(grouped(&t), 0);
    t.call(card["buttons"][0]["call"].clone());
    assert_eq!((grouped(&t), t.part("prompts")["card"].clone()), (0, Value::Null));
    let card = propose(&mut t);
    t.call(json!({ "do": "refuse" }));
    assert_eq!(grouped(&t), 0);
    t.call(card["buttons"][1]["call"].clone());
    assert_eq!(grouped(&t), 0, "an answer to a question that is gone does nothing");
    let card = propose(&mut t);
    t.call(json!({ "do": "private", "on": true }));
    t.call(card["buttons"][1]["call"].clone());
    t.call(json!({ "do": "private", "on": false }));
    assert_eq!(grouped(&t), 0, "nor one for a space no longer shown");
    let card = propose(&mut t);
    t.call(card["buttons"][1]["call"].clone());
    assert_eq!(grouped(&t), 2);
    *t.net.reply.lock().unwrap() = "not json".into();
    assert!(t.call(json!({ "do": "sidebarMenu", "on": "space" }))["result"].as_array().unwrap().iter().any(|row| row["id"] == "group"));
    t.call(json!({ "do": "sidebarCommand", "on": "space", "act": "group" }));
    assert!(t.session.shell.chat.asking.is_some());
    t.until(|t| t.session.shell.chat.asking.is_none());
    assert!(t.session.shell.chat.proposal.is_none());
}

#[test]
fn back_closes_what_is_open_in_the_panel_then_the_panel() {
    let mut t = Test::new();
    t.act("open", json!({}));
    t.act("pane", json!({ "id": "notes" }));
    assert_eq!(t.call(json!({ "do": "back" }))["result"], "stay");
    assert_eq!((t.panel()["open"].clone(), t.panel()["pane"].clone()), (json!(true), Value::Null));
    assert_eq!(t.call(json!({ "do": "back" }))["result"], "stay");
    assert!(!t.session.shell.chat.open);
}

#[test]
fn a_picture_of_the_page_never_shows_the_panel() {
    let mut t = Test::new();
    let tab = crate::session::tab_name(t.session.shell.model.active.unwrap());
    let still = |t: &mut Test| t.call(json!({ "do": "still", "tab": tab, "width": 100.0, "height": 100.0 }))["effects"][0]["args"]["uncovered"].clone();
    assert_eq!(still(&mut t), true);
    t.act("open", json!({}));
    assert_eq!(still(&mut t), false);
}

fn hears(heard: engine::listen::Heard) {
    LISTENED.with_borrow_mut(|(_, waiting)| waiting.push(heard));
}

fn listens() -> bool {
    LISTENED.with_borrow(|(on, _)| *on)
}

fn timers(answer: &Value) -> usize {
    answer["effects"].as_array().unwrap().iter().filter(|e| e["call"]["act"] == "voiceTick").count()
}

#[test]
fn a_held_microphone_fills_the_question_field_and_sends_nothing() {
    use engine::listen::Heard;
    let mut t = Test::new();
    t.act("press", json!({}));
    assert!(!listens(), "nothing listens while the panel is closed");
    t.act("open", json!({}));
    t.act("text", json!({ "text": "Summarise" }));
    assert_eq!(timers(&t.act("press", json!({}))), 1);
    assert!(listens());
    let voice = t.panel()["voice"].clone();
    assert_eq!((voice["on"].clone(), voice["text"].clone()), (json!(true), json!(browser_core::voice::LISTENING)));
    assert_eq!(timers(&t.act("lift", json!({}))), 0, "the timer that runs goes on");
    assert!(!listens());
    hears(Heard::Text("this page".into()));
    assert_eq!(timers(&t.act("voiceTick", json!({}))), 1, "the last word is still to come");
    let question = t.panel()["question"].clone();
    assert_eq!((question["text"].clone(), question["typing"].clone()), (json!("Summarise this page"), json!(false)));
    hears(Heard::Ended);
    assert_eq!(timers(&t.act("voiceTick", json!({}))), 0);
    assert_eq!(t.panel()["voice"]["on"], false);
    assert!(t.net.asked.lock().unwrap().is_empty());
}

#[test]
fn listening_ends_with_the_panel_its_space_and_the_app_and_says_why_it_cannot() {
    use engine::listen::Heard;
    let mut t = Test::new();
    for leave in ["close", "voiceAway"] {
        t.act("open", json!({}));
        t.act("listen", json!({}));
        assert!(listens());
        t.act(leave, json!({}));
        t.act("voiceTick", json!({}));
        assert!(!listens(), "{leave}");
        hears(Heard::Text("late".into()));
        t.act("open", json!({}));
        t.act("voiceTick", json!({}));
        assert_eq!(t.panel()["question"]["text"], "", "{leave}");
    }
    t.act("press", json!({}));
    hears(Heard::Denied);
    t.act("voiceTick", json!({}));
    assert_eq!(t.panel()["voice"]["text"], browser_core::voice::DENIED);
    t.act("press", json!({}));
    t.call(json!({ "do": "private", "on": true }));
    t.act("voiceTick", json!({}));
    assert!(!listens(), "a private space hears nothing");
}
