// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::rc::Rc;

use engine::favicon;
use engine::page_scripts::{self, PICKER};
use serde_json::Value as JsonValue;
use serde_json::json;
use shield::ShieldLevel;
use url::Url;
use webkit6::prelude::*;
use webkit6::{UserContentInjectedFrames, UserContentManager, UserScript, UserScriptInjectionTime, gio};

use super::{State, filters};

pub const WORLD: &str = "tarn";

thread_local! {
    /// WebKit drops a world, and all its scripts kept in the page, once nothing names it.
    static KEPT: UserScript = UserScript::for_world("", UserContentInjectedFrames::TopFrame, UserScriptInjectionTime::Start, WORLD, &[], &[]);
}

const PICK_CANCEL: &str = "if (window.tarnPick) window.tarnPick(); return '';";

pub fn locked(state: &State) -> bool {
    let page = state.page.borrow();
    state.level.get() == ShieldLevel::Lockdown || page.as_ref().is_some_and(|p| state.levels.borrow().level(p) == ShieldLevel::Lockdown)
}

pub(super) fn run(state: &Rc<State>, body: Option<String>, answer: impl FnOnce(&State, String, String) + 'static) {
    let url = state.page.borrow().as_ref().map(Url::to_string).unwrap_or_default();
    let (Some(web), Some(body)) = (state.web().filter(|_| !locked(state)), body) else {
        return answer(state, url, String::new());
    };
    let weak = Rc::downgrade(state);
    KEPT.with(|_| ());
    web.call_async_javascript_function(&body, None, Some(WORLD), None, None::<&gio::Cancellable>, move |result| {
        let Some(state) = weak.upgrade() else { return };
        let text = result.ok().filter(|v| v.is_string()).map(|v| v.to_str().to_string()).unwrap_or_default();
        answer(&state, url, text);
    });
}

fn seq(args: &JsonValue) -> JsonValue {
    args["seq"].as_u64().map_or(JsonValue::Null, JsonValue::from)
}

/// Reads the selection for Ask Assistant about Selection or one of its commands, in the isolated
/// world, which hands over no text from a password or card field; nothing under Lockdown.
pub fn ask_selection(state: &Rc<State>, command: Option<String>) {
    run(state, Some(page_scripts::SELECTED_TEXT.to_owned()), move |s, url, text| {
        s.emit("assistantSelection", json!({ "url": url, "text": browser_core::page_ops::selection_answer(&text), "command": command }))
    });
}

/// An extension entry of the page's menu was chosen: the shell hears it with the selection's text,
/// read in the isolated world while the page still shows the origin the menu opened on.
pub fn extension_menu(state: &Rc<State>, install: String, id: String, ctx: engine::tarn_ext::MenuContext) {
    let tell = move |s: &State, ctx: engine::tarn_ext::MenuContext| s.emit("extensionMenu", json!({ "install": install, "id": id, "ctx": ctx.to_json() }));
    if locked(state) {
        return;
    }
    if ctx.selection.is_none() {
        return tell(state, ctx);
    }
    run(state, Some(page_scripts::with_address(page_scripts::SELECTED_TEXT)), move |s, _, answer| {
        let (read, text) = answer.split_once('\n').unwrap_or_default();
        if Url::parse(read).ok().map(|u| u.origin()) == ctx.page.as_ref().map(Url::origin) {
            tell(s, ctx.with_selection(Some(text)));
        }
    });
}

pub fn command(state: &Rc<State>, name: &str, args: &JsonValue) -> bool {
    let seq = seq(args);
    let page = state.page.borrow().clone();
    let origin = page.as_ref().map(|p| p.origin().ascii_serialization()).filter(|o| o != "null");
    match name {
        "readArticle" => {
            let probe = args["probe"].as_bool().unwrap_or(false);
            let body = origin.map(|o| engine::reader::script(&o, probe));
            run(state, body, move |s, url, text| s.emit("article", json!({ "seq": seq, "url": url, "text": text })));
        }
        "readText" => {
            let max = args["maxChars"].as_u64().unwrap_or(0).min(store::MAX_HISTORY_TEXT as u64) as usize;
            let body = page.as_ref().filter(|_| max > 0).and_then(|p| page_scripts::page_text_script(p, max));
            run(state, body, move |s, url, text| s.emit("pageText", json!({ "seq": seq, "url": url, "text": text })));
        }
        "readResultLinks" => {
            let body = page.as_ref().and_then(page_scripts::result_links_script);
            run(state, body, move |s, url, text| s.emit("resultLinks", json!({ "seq": seq, "url": url, "text": text })));
        }
        "findText" => {
            let query = args["query"].as_str().unwrap_or_default();
            let body = (!query.is_empty()).then(|| page_scripts::find_text_script(query));
            run(state, body, move |s, url, text| s.emit("textFound", json!({ "seq": seq, "url": url, "snippets": page_scripts::find_snippets(&text) })));
        }
        "readIconLinks" => {
            let body = page.as_ref().and_then(page_scripts::icon_links_script);
            run(state, body, move |s, url, text| s.emit("iconLinks", json!({ "seq": seq, "url": url, "text": text })));
        }
        "fetchIcon" => {
            let urls = favicon::fetch_urls(args["urls"].as_array().into_iter().flatten().filter_map(|u| u.as_str()));
            let asked = args["page"].as_str().and_then(|p| Url::parse(p).ok());
            fetch_icon(state, seq, asked, &urls);
        }
        "readJson" => {
            let max = args["maxBytes"].as_u64().unwrap_or(0).min(devkit::json_view::MAX_BYTES as u64) as usize;
            let body = page.as_ref().filter(|_| max > 0).and_then(|p| page_scripts::json_text_script(p, max));
            run(state, body, move |s, url, text| s.emit("jsonText", json!({ "seq": seq, "url": url, "text": text })));
        }
        "readSource" => {
            let max = args["maxChars"].as_u64().unwrap_or(0).min(engine::page_scripts::SOURCE_MAX_CHARS as u64) as usize;
            let body = page.as_ref().filter(|_| max > 0).and_then(|p| page_scripts::page_source_script(p, max));
            run(state, body, move |s, url, text| s.emit("pageSource", json!({ "seq": seq, "url": url, "text": text })));
        }
        "readLiveItems" => {
            let body = page.as_ref().and_then(page_scripts::live_items_script);
            run(state, body, move |s, url, text| s.emit("liveItems", json!({ "seq": seq, "url": url, "text": text })));
        }
        "ping" => run(state, Some(page_scripts::PING.to_owned()), move |s, _, _| s.emit("pong", json!({ "seq": seq }))),
        "readKeep" => {
            run(state, Some(page_scripts::PAGE_KEEP.to_owned()), move |s, url, text| s.emit("pageKeep", json!({ "seq": seq, "url": url, "text": text })))
        }
        "scrollTo" => run(state, Some(page_scripts::scroll_script((args["x"].as_f64().unwrap_or(0.), args["y"].as_f64().unwrap_or(0.)))), |_, _, _| {}),
        "readSelection" => {
            run(state, Some(page_scripts::SELECTED_TEXT.to_owned()), move |s, url, text| {
                s.emit("selection", json!({ "seq": seq, "url": url, "text": browser_core::page_ops::selection_answer(&text) }))
            });
        }
        "readMedia" => run(state, Some(page_scripts::media_state_script()), move |s, url, text| {
            s.emit("mediaState", json!({ "seq": seq, "url": url, "text": browser_core::page_ops::media_answer(&text) }))
        }),
        "media" => run(state, browser_core::page_ops::media_command(args).map(page_scripts::media_command_script), |_, _, _| {}),
        "readMeet" => run(state, Some(page_scripts::meet_chat_script()), move |s, url, text| {
            s.emit("meetChat", json!({ "seq": seq, "url": url, "text": browser_core::page_ops::meet_answer(&text) }))
        }),
        "sendMeet" => {
            let body = args["text"].as_str().and_then(browser_core::page_ops::meet_line).map(|line| page_scripts::meet_send_script(&line));
            run(state, body, move |s, url, text| s.emit("meetChat", json!({ "seq": seq, "url": url, "text": browser_core::page_ops::meet_answer(&text) })));
        }
        "pick" if args["rect"].as_bool() == Some(true) => {
            run(state, Some(page_scripts::pick_rect_script()), move |s, url, rect| s.emit("picked", json!({ "seq": seq, "url": url, "rect": rect })))
        }
        "pick" => run(state, Some(PICKER.to_owned()), move |s, url, selector| s.emit("picked", json!({ "seq": seq, "url": url, "selector": selector }))),
        "insertText" => {
            let body = args["text"].as_str().filter(|t| t.len() <= browser_core::snippets::MAX_SNIPPET).map(page_scripts::insert_text_script);
            run(state, body, move |s, _, answer| s.emit("textInserted", json!({ "seq": seq, "inserted": browser_core::snippets::inserted(&answer) })));
        }
        "pickCancel" => run(state, Some(PICK_CANCEL.to_owned()), |_, _, _| {}),
        "agent" => {
            run(state, args["body"].as_str().map(str::to_owned), move |s, url, text| s.emit("agentAnswer", json!({ "seq": seq, "url": url, "text": text })))
        }
        _ => return false,
    }
    true
}

fn shows(state: &State, asked: Option<&Url>) -> bool {
    asked.is_some_and(|a| state.page.borrow().as_ref().is_some_and(|p| p.origin() == a.origin()))
}

fn fetch_icon(state: &Rc<State>, seq: JsonValue, asked: Option<Url>, urls: &[Url]) {
    let (Some((first, rest)), true) = (urls.split_first(), shows(state, asked.as_ref())) else {
        return run(state, None, move |s, url, _| s.emit("iconData", json!({ "seq": seq, "url": url, "text": "" })));
    };
    let body = asked.as_ref().and_then(|p| page_scripts::fetch_icon_script(p, std::slice::from_ref(first), favicon::MAX_BYTES));
    let (weak, rest) = (Rc::downgrade(state), rest.to_vec());
    run(state, body, move |s, url, text| match weak.upgrade() {
        Some(state) if text.is_empty() && shows(s, asked.as_ref()) => fetch_icon(&state, seq, asked, &rest),
        _ => s.emit("iconData", json!({ "seq": seq, "url": url, "text": if shows(s, asked.as_ref()) { text } else { String::new() } })),
    });
}

pub fn styles(value: &JsonValue) -> Vec<(String, String)> {
    let mut styles: Vec<(String, String)> = value
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(host, css)| Some((host.clone(), css.as_str()?.to_owned())))
        .filter(|(host, css)| !host.is_empty() && css.len() <= store::MAX_SITE_CSS + page_scripts::DARK_CSS.len() + 1)
        .collect();
    styles.sort();
    styles
}

pub fn theme_styles(value: &JsonValue) -> Vec<(String, String)> {
    page_scripts::theme_sheets(value)
}

pub fn zaps(value: &JsonValue) -> Vec<(String, String)> {
    let mut zaps: Vec<(String, String)> = value
        .as_object()
        .into_iter()
        .flatten()
        .flat_map(|(host, list)| {
            list.as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| s.as_str())
                .filter(|s| shield::lists::valid_zap(s))
                .map(|s| (host.clone(), s.to_owned()))
                .take(shield::lists::MAX_ZAPS_PER_SITE)
        })
        .collect();
    zaps.sort();
    zaps
}

pub fn unlocked<'a>(state: &State, entries: &'a [(String, String)]) -> impl Iterator<Item = &'a (String, String)> {
    let levels = state.levels.borrow().clone();
    let open = state.level.get() != ShieldLevel::Lockdown;
    entries.iter().filter(move |(host, _)| open && Url::parse(&format!("https://{host}/")).is_ok_and(|u| levels.level(&u) != ShieldLevel::Lockdown))
}

pub fn apply_styles(state: &State, content: &UserContentManager) {
    if let Some(old) = state.style_script.take() {
        content.remove_script(&old);
    }
    let themed = state.theme_styles.borrow().clone().into_iter().filter(|_| state.level.get() != ShieldLevel::Lockdown);
    let styles: Vec<(String, String)> = themed.chain(unlocked(state, &state.styles.borrow()).cloned()).collect();
    if let Some(source) = page_scripts::site_styles_script(&styles).map(|s| page_scripts::outside_lockdown(s, &state.levels.borrow())) {
        let script = UserScript::for_world(&source, UserContentInjectedFrames::TopFrame, UserScriptInjectionTime::Start, WORLD, &[], &[]);
        content.add_script(&script);
        *state.style_script.borrow_mut() = Some(script);
    }
}

/// The user's site scripts (S34), each in the top frame of its own host only, in a world of their
/// own; none in a Lockdown view or for a host at Lockdown. A change applies from the next load.
pub fn apply_site_scripts(state: &State, content: &UserContentManager) {
    state.site_script_scripts.take().iter().for_each(|old| content.remove_script(old));
    if state.level.get() == ShieldLevel::Lockdown {
        return;
    }
    let scripts: Vec<UserScript> = page_scripts::site_scripts(&state.site_scripts.borrow(), &state.levels.borrow())
        .iter()
        .map(|(host, source)| {
            let allow = [format!("http://{host}/*"), format!("https://{host}/*")];
            let allow: Vec<&str> = allow.iter().map(String::as_str).collect();
            UserScript::for_world(source, UserContentInjectedFrames::TopFrame, UserScriptInjectionTime::Start, page_scripts::SITE_SCRIPT_WORLD, &allow, &[])
        })
        .collect();
    scripts.iter().for_each(|s| content.add_script(s));
    *state.site_script_scripts.borrow_mut() = scripts;
}

pub fn apply_page_scripts(state: &State, content: &UserContentManager) {
    state.page_scripts.take().iter().for_each(|old| content.remove_script(old));
    let built = state.built.borrow();
    let Some(built) = built.as_ref() else { return };
    let youtube = built.lists.iter().any(|l| l == shield::groups::YOUTUBE_GROUP).then(filters::youtube_script);
    let scripts: Vec<UserScript> = [Some(page_scripts::ALWAYS_VISIBLE.to_owned()), youtube]
        .into_iter()
        .flatten()
        .filter_map(|source| page_scripts::tarn_page_script(source, built.level, &state.levels.borrow()))
        .map(|source| UserScript::new(&source, UserContentInjectedFrames::AllFrames, UserScriptInjectionTime::Start, &[], &[]))
        .collect();
    scripts.iter().for_each(|s| content.add_script(s));
    *state.page_scripts.borrow_mut() = scripts;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_and_zaps_keep_only_valid_entries() {
        let s = styles(&json!({ "b.test": "p{}", "a.test": "q{}", "": "x", "c.test": 3 }));
        assert_eq!(s, [("a.test".to_owned(), "q{}".to_owned()), ("b.test".to_owned(), "p{}".to_owned())]);
        let z = zaps(&json!({ "a.test": ["div.ad", "</style>", 5], "b.test": "x" }));
        assert_eq!(z, [("a.test".to_owned(), "div.ad".to_owned())]);
        let t = theme_styles(&json!([["*", "a{}"], ["b.test,*.c.test", "b{}"], ["", "x"], ["a b", "y"], [1, "z"], ["d.test"]]));
        assert_eq!(t, [("*".to_owned(), "a{}".to_owned()), ("b.test,*.c.test".to_owned(), "b{}".to_owned())], "theme sheets keep their order");
        let big = "p".repeat(store::MAX_SITE_CSS);
        assert_eq!(theme_styles(&json!([["*", big], ["e.test", "x"]])).len(), 1);
    }
}
