// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A view's events by name (`docs/shared-core.md` §1) as the shared `engine::Event`.

use std::cell::Cell;
use std::rc::Rc;

use engine::tarn_ext::{FrameId, MenuContext, World};
use engine::{Event, Prompt, PromptKind, Protection, cert, nav_policy};
use shield::Category;
use tarn_webkit::serde_json::{Value as JsonValue, json};
use url::Url;

/// WebKit's code for a load the user or another one ended.
const CANCELLED: isize = -999;

/// `answer` sends the view its `answer` command; `page` is the page the view shows. `None` for an
/// answer to a command, which has no event of its own, and for one that names no usable address.
pub fn typed(name: &str, data: &JsonValue, page: Option<&Url>, answer: impl Fn(JsonValue) + Clone + 'static) -> Option<Event> {
    let text = |k: &str| data[k].as_str().unwrap_or_default().to_owned();
    let url = || Url::parse(data["url"].as_str()?).ok();
    let (back, forward) = (data["canGoBack"].as_bool() == Some(true), data["canGoForward"].as_bool() == Some(true));
    Some(match name {
        "started" => Event::Loading(true),
        "stopped" => Event::Failed { url: None, code: CANCELLED, message: String::new() },
        "committed" => Event::Committed { url: url()?, title: text("title"), can_go_back: back, can_go_forward: forward, error_page: false },
        "finished" => Event::Finished { url: url()?, title: text("title"), can_go_back: back, can_go_forward: forward },
        "title" => Event::TitleChanged(text("title")),
        "failed" => Event::Failed { url: url(), code: data["code"].as_i64().unwrap_or(0) as isize, message: text("message") },
        "certificate_error" => {
            let chain = data["chain"].as_array().into_iter().flatten().filter_map(|c| c.as_str()).map(gtk4::glib::base64_decode);
            Event::CertificateError { url: url()?, problem: cert::Problem::parse(&text("problem")), chain: cert::bounded_chain(chain) }
        }
        "blocked" => blocked(data, url())?,
        "external" => Event::ExternalScheme { url: url()?, origin: Some(text("origin")).filter(|o| !o.is_empty()) },
        "popup" if data["view"].is_u64() => return None,
        "popup" => Event::OpenTab { url: url()?, from: page.cloned(), background: false, split: data["split"].as_bool() == Some(true) },
        "peek" => Event::PeekLink(url()?, page.cloned()),
        "agentHeld" | engine::tarn_ext::AUTH_STOP_EVENT => Event::AgentHeld(url()?),
        engine::tarn_ext::STORE_EVENT => Event::StoreInstall(text("id")),
        "shielded" => {
            let https = data["kind"].as_str() == Some("https_upgrade");
            let host = url().and_then(|u| u.host_str().map(str::to_owned));
            Event::Protected(if https { Protection::HttpsUpgrade } else { Protection::LocalNetwork }, host.filter(|_| https))
        }
        "hover" => Event::LinkHovered(data["url"].as_str().map(str::to_owned)),
        "fullscreen" => Event::FullScreen(data["on"].as_bool() == Some(true)),
        "assistantSelection" => Event::AssistantSelection(data["command"].as_str().map(str::to_owned)),
        "insertSnippet" => Event::InsertSnippet,
        "zapElement" => Event::ZapElement,
        "crashed" => Event::ContentProcessTerminated,
        "closed" => Event::Closed,
        "prompt" => Event::Prompt(prompt(data, answer)?),
        "extensionMenu" => Event::ExtensionMenu { install_id: text("install"), id: text("id"), ctx: Box::new(MenuContext::from_json(&data["ctx"])) },
        "extensionMessage" => {
            let (world, frame) = (World::parse(data["world"].as_str()?)?, FrameId(data["frame"].as_u64()?));
            Event::ExtensionMessage { world, frame, origin: None, json: text("json") }
        }
        _ => return None,
    })
}

fn blocked(data: &JsonValue, url: Option<Url>) -> Option<Event> {
    if data["popup"].as_bool() == Some(true) {
        return Some(Event::PopupBlocked(url));
    }
    let (url, user) = (url?, data["user"].as_bool() == Some(true));
    let message = match data["reason"].as_str().unwrap_or_default() {
        "rebuild" if user => return Some(Event::ShieldLevelChanged(url)),
        "rebuild" => return Some(Event::RebuildForLink(url)),
        "https_only" if user => return Some(Event::HttpsRefused(url)),
        "listed" => {
            let category = data["category"].as_str().and_then(Category::parse)?;
            return Some(Event::Blocked { message: nav_policy::blocked_message(category, &url), url, category: Some(category) });
        }
        "resend" => nav_policy::RESEND_STOPPED,
        "https_only" => nav_policy::HTTPS_ONLY_BLOCKED,
        "local_network" => nav_policy::LOCAL_NETWORK_BLOCKED,
        "shield" => "Shield blocked this address.",
        _ => nav_policy::DOWNLOAD_ADDRESS_BLOCKED,
    };
    Some(Event::Blocked { url, message: message.to_owned(), category: None })
}

fn prompt(data: &JsonValue, answer: impl Fn(JsonValue) + Clone + 'static) -> Option<Prompt> {
    let text = |k: &str| data[k].as_str().unwrap_or_default().to_owned();
    let id = data["id"].as_u64()?;
    let kind = match data["kind"].as_str()? {
        "alert" => PromptKind::Alert,
        "confirm" => PromptKind::Confirm,
        "text" => PromptKind::Text { default: text("default") },
        "camera" => PromptKind::Camera,
        "microphone" => PromptKind::Microphone,
        "location" => PromptKind::Location,
        "credentials" => PromptKind::Credentials { realm: text("realm"), failed: false },
        "resend form" => PromptKind::ResendForm,
        _ => {
            answer(json!({ "id": id, "accept": false }));
            return None;
        }
    };
    let suppress = Rc::new(Cell::new(false));
    let silence = suppress.clone();
    let reply = move |given: Option<(String, Option<(String, String)>)>| {
        if silence.get() {
            return answer(json!({ "silence": true }));
        }
        let Some((text, credentials)) = given else { return answer(json!({ "id": id, "accept": false })) };
        let (user, password) = credentials.unwrap_or_default();
        answer(json!({ "id": id, "accept": true, "text": text, "user": user, "password": password }));
    };
    let top = data["topOrigin"].as_str().filter(|top| *top != data["origin"]).map(str::to_owned);
    Some(Prompt::answered(text("origin"), top, data["insecure"].as_bool() == Some(true), text("message"), kind, Box::new(reply), suppress))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    fn event(name: &str, data: JsonValue) -> Option<Event> {
        typed(name, &data, Url::parse("https://page.test/").ok().as_ref(), |_| {})
    }

    #[test]
    fn a_rebuild_says_whether_the_load_was_the_users() {
        let blocked = |user: bool| event("blocked", json!({ "url": "https://a.test/", "reason": "rebuild", "user": user }));
        assert!(matches!(blocked(true), Some(Event::ShieldLevelChanged(_))));
        assert!(matches!(blocked(false), Some(Event::RebuildForLink(_))));
        assert!(
            matches!(event("blocked", json!({ "url": "https://a.test/", "reason": "rebuild" })), Some(Event::RebuildForLink(_))),
            "unsaid, it is the page's"
        );
    }

    #[test]
    fn the_view_holds_its_page_for_the_same_events_the_shell_shows_a_card_for() {
        let url = "https://a.test/";
        let mut covered = 0;
        for name in ["started", "stopped", "committed", "finished", "failed", "certificate_error", "external", "popup", "crashed", "closed"] {
            let data = json!({ "url": url, "problem": "untrusted" });
            let event = event(name, data.clone()).unwrap();
            assert_eq!(tarn_webkit::covers(name, &data), event.covers(), "{name}");
            covered += usize::from(event.covers());
        }
        for reason in ["rebuild", "https_only", "listed", "resend", "local_network", "shield", "address"] {
            for (user, popup) in [(true, false), (false, false), (true, true)] {
                let category = (reason == "listed").then_some("malware");
                let data = json!({ "url": url, "reason": reason, "user": user, "popup": popup, "category": category });
                let event = event("blocked", data.clone()).unwrap();
                assert_eq!(tarn_webkit::covers("blocked", &data), event.covers(), "{data}");
                covered += usize::from(event.covers());
            }
        }
        assert_eq!(covered, 5, "a failure, a certificate, a refused upgrade and a listed site twice");
    }

    #[test]
    fn an_extensions_message_comes_from_its_world_and_frame_or_not_at_all() {
        let said = |world: &str| event("extensionMessage", json!({ "world": world, "frame": 0, "json": "{}" }));
        let Some(Event::ExtensionMessage { world, frame: FrameId::MAIN, origin: None, json }) = said("tarn-ext-one1") else { panic!() };
        assert_eq!((world.install_id(), json.as_str()), ("one1", "{}"));
        assert!(said("page").is_none() && said("tarn-ext-").is_none());
    }

    #[test]
    fn a_chosen_entry_names_its_extension_and_what_the_menu_opened_on() {
        let ctx = json!({ "page": "https://page.test/", "link": "https://a.test/", "selection": "words" });
        let Some(Event::ExtensionMenu { install_id, id, ctx }) = event("extensionMenu", json!({ "install": "one1", "id": "look", "ctx": ctx })) else {
            panic!()
        };
        assert_eq!((install_id.as_str(), id.as_str(), ctx.selection.as_deref()), ("one1", "look", Some("words")));
        assert_eq!((ctx.page.unwrap().as_str(), ctx.link.unwrap().as_str()), ("https://page.test/", "https://a.test/"));
    }

    #[test]
    fn a_link_names_the_page_it_was_on() {
        let Some(Event::OpenTab { from, split: true, .. }) = event("popup", json!({ "url": "https://a.test/", "link": true, "split": true })) else { panic!() };
        assert_eq!(from.unwrap().as_str(), "https://page.test/");
    }

    #[test]
    fn a_question_is_answered_once_and_declined_when_dropped() {
        let sent = Rc::new(RefCell::new(Vec::new()));
        let ask = |kind: &str| {
            let sent = sent.clone();
            let data = json!({ "id": 7, "kind": kind, "origin": "https://a.test", "topOrigin": "" });
            typed("prompt", &data, None, move |a| sent.borrow_mut().push(a))
        };
        let Some(Event::Prompt(prompt)) = ask("credentials") else { panic!() };
        assert_eq!(prompt.top_origin.as_deref(), Some(""), "the engine does not say which frame asks");
        prompt.accept("", Some(("me", "secret")));
        assert_eq!(sent.take(), [json!({ "id": 7, "accept": true, "text": "", "user": "me", "password": "secret" })]);
        drop(ask("camera"));
        assert_eq!(sent.take(), [json!({ "id": 7, "accept": false })]);
        let Some(Event::Prompt(prompt)) = ask("alert") else { panic!() };
        prompt.decline_and_silence_page();
        assert_eq!(sent.take(), [json!({ "silence": true })]);
        assert!(ask("something new").is_none());
        assert_eq!(sent.take(), [json!({ "id": 7, "accept": false })], "a kind Tarn does not know is declined");
    }
}
