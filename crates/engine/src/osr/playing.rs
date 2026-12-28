// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Whether a Chromium page is on a call, records, or plays media in any of its frames, so the shell
//! does not put it to sleep.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

use serde_json::{Value, json};

use super::{OsrView, PageState, call_raw};
use crate::chromium::{after, tarn};
use crate::page_scripts::MEDIA_PLAYING;

/// How long frames in other processes get to be attached, and all frames to answer.
const SETTLE: Duration = Duration::from_millis(150);
const ANSWERS_WITHIN: Duration = Duration::from_secs(3);

/// The DevTools event with a player's log, and the entries after which it no longer plays. Media
/// that ends is paused too; one that loops only ends.
pub(super) const PLAYER_LOG: &str = "Media.playerEventsAdded";
const STOPS: [&str; 2] = ["kPause", "kWebMediaPlayerDestroyed"];

/// What the page's media do, as Chromium reports it.
#[derive(Default)]
pub(super) struct Media {
    capturing: Cell<bool>,
    dead: Cell<bool>,
    playing: Cell<bool>,
    asking: Cell<usize>,
}

impl Media {
    /// The page uses the camera or microphone, or no longer does.
    pub(super) fn capture(&self, on: bool) {
        self.capturing.set(on);
    }

    /// Another page took the place of the last one.
    pub(super) fn committed(&self) {
        self.capturing.set(false);
        self.dead.set(false);
    }

    pub(super) fn ended(&self) {
        self.capturing.set(false);
        self.dead.set(true);
    }

    /// Chromium's own log of a player, which takes no script: the last entry that says so tells
    /// whether it plays.
    pub(super) fn player(&self, params: &Value) {
        let entries = params["events"].as_array().into_iter().flatten().filter_map(|e| serde_json::from_str::<Value>(e["value"].as_str()?).ok());
        let mut last = entries.filter_map(|e| match e["event"].as_str()? {
            "kPlay" => Some(true),
            stop => STOPS.contains(&stop).then_some(false),
        });
        if last.next_back() == Some(true) {
            self.playing.set(true);
        }
    }

    /// The answer where the page need not be asked.
    fn known(&self, open: bool) -> Option<bool> {
        if !open || self.dead.get() {
            return Some(false);
        }
        self.capturing.get().then_some(true)
    }
}

type Done = Box<dyn FnOnce(bool)>;

/// One question to every frame of a page. The first that plays answers it, or the last that does not.
struct Asked {
    page: Rc<PageState>,
    done: RefCell<Option<Done>>,
    targets: RefCell<HashSet<Option<String>>>,
    owed: Cell<usize>,
}

impl Asked {
    fn answer(&self, playing: bool) {
        let Some(done) = self.done.take() else { return };
        let media = &self.page.media;
        media.asking.set(media.asking.get() - 1);
        if media.asking.get() == 0 {
            tarn::release_frames(&self.page);
        }
        done(playing);
    }

    /// Asks the frames attached since the last round; without a new one, nothing plays.
    fn round(self: Rc<Self>) {
        if self.done.borrow().is_none() {
            return;
        }
        let new: Vec<Option<String>> = tarn::targets(&*self.page).into_iter().filter(|t| self.targets.borrow_mut().insert(t.clone())).collect();
        if new.is_empty() {
            return self.answer(false);
        }
        self.owed.set(new.len());
        for target in new {
            self.ask_target(target);
        }
    }

    fn replied(self: &Rc<Self>) {
        self.owed.set(self.owed.get() - 1);
        if self.owed.get() == 0 {
            let asked = self.clone();
            after(SETTLE, move || asked.round());
        }
    }

    fn call(self: &Rc<Self>, target: &Option<String>, method: &str, params: Value, reply: impl FnOnce(Rc<Self>, Option<Value>) + 'static) {
        let Some(host) = self.page.browser.borrow().as_ref().and_then(cef::ImplBrowser::host) else { return self.answer(false) };
        let asked = self.clone();
        if !tarn::targets(&*self.page).contains(target) {
            return reply(asked, None);
        }
        call_raw(&host, &self.page.calls, target.as_deref(), method, &params.to_string(), move |raw| {
            reply(asked, raw.and_then(|r| serde_json::from_slice(r).ok()));
        });
    }

    /// Asks one process for the players of its topmost frame, which Chromium lists as the domain is
    /// turned on, then each of its frames. No script runs in a Lockdown page.
    fn ask_target(self: &Rc<Self>, target: Option<String>) {
        self.call(&target.clone(), "Media.enable", json!({}), move |asked, _| {
            asked.call(&target, "Media.disable", json!({}), |_, _| {});
            if asked.page.media.playing.get() {
                asked.answer(true);
            } else if asked.page.lockdown {
                asked.replied();
            } else {
                asked.ask_frames(target);
            }
        });
    }

    /// Asks each frame of one process. One that goes away while it is asked plays nothing.
    fn ask_frames(self: &Rc<Self>, target: Option<String>) {
        self.call(&target.clone(), "Page.getFrameTree", json!({}), move |asked, tree| {
            let frames = tree.map(|t| frame_ids(&t["frameTree"])).unwrap_or_default();
            asked.owed.set(asked.owed.get() + frames.len());
            for frame in frames {
                asked.ask_frame(target.clone(), frame);
            }
            asked.replied();
        });
    }

    fn ask_frame(self: &Rc<Self>, target: Option<String>, frame: String) {
        let params = json!({ "frameId": frame, "worldName": "tarn", "grantUniveralAccess": false });
        self.call(&target.clone(), "Page.createIsolatedWorld", params, move |asked, world| {
            let Some(context) = world.as_ref().and_then(|w| w["executionContextId"].as_i64()) else { return asked.replied() };
            let params = json!({ "expression": MEDIA_PLAYING, "contextId": context, "returnByValue": true });
            asked.call(&target, "Runtime.evaluate", params, |asked, result| {
                if result.is_some_and(|r| r["result"]["value"] == true) {
                    return asked.answer(true);
                }
                asked.replied();
            });
        });
    }
}

/// The frame of `tree` and all below it, as `Page.getFrameTree` answers them.
fn frame_ids(tree: &Value) -> Vec<String> {
    let mut found: Vec<String> = tree["frame"]["id"].as_str().map(str::to_owned).into_iter().collect();
    found.extend(tree["childFrames"].as_array().into_iter().flatten().flat_map(frame_ids));
    found
}

impl OsrView {
    /// Whether the page is on a call or records, or plays video or audio now, muted or not, in any
    /// frame. A page that gives no answer counts as playing, one that is gone does not. Sound of an
    /// element that is in no document, or at Lockdown, is found only in the page itself and in frames
    /// that lead a process of their own.
    pub fn media_playing(&self, done: impl FnOnce(bool) + 'static) {
        if let Some(known) = self.page.media.known(self.page.browser.borrow().is_some()) {
            return done(known);
        }
        let media = &self.page.media;
        if media.asking.replace(media.asking.get() + 1) == 0 {
            media.playing.set(false);
        }
        let asked = Rc::new(Asked { page: self.page.clone(), done: RefCell::new(Some(Box::new(done))), targets: Default::default(), owed: Cell::new(0) });
        let late = asked.clone();
        after(ANSWERS_WITHIN, move || late.answer(late.page.media.known(late.page.browser.borrow().is_some()).unwrap_or(true)));
        tarn::reach_frames(&self.page, move || after(SETTLE, move || asked.round()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_counts_and_ends_with_its_page() {
        let media = Media::default();
        assert_eq!(media.known(true), None);
        media.capture(true);
        assert_eq!(media.known(true), Some(true));
        media.committed();
        assert_eq!(media.known(true), None, "another page");
        media.capture(true);
        media.ended();
        assert_eq!(media.known(true), Some(false), "its process ended");
        media.committed();
        assert_eq!(media.known(true), None);
        media.capture(true);
        assert_eq!(media.known(false), Some(false), "the page is gone");
    }

    #[test]
    fn a_player_plays_until_its_log_says_otherwise() {
        let plays = |log: &[&str]| {
            let media = Media::default();
            let entries: Vec<Value> = log.iter().map(|e| json!({ "timestamp": 1, "value": json!({ "event": e }).to_string() })).collect();
            media.player(&json!({ "playerId": "p", "events": entries }));
            media.playing.get()
        };
        assert!(plays(&["kLoad", "kPlay", "kSeek"]) && plays(&["kPlay", "kEnded", "kSeek"]));
        assert!(!plays(&["kLoad"]) && !plays(&["kPlay", "kPause"]) && !plays(&["kPlay", "kEnded", "kPause"]) && !plays(&["kPlay", "kWebMediaPlayerDestroyed"]));
        Media::default().player(&json!({ "events": [{ "value": "{" }, {}, 1] }));
    }

    #[test]
    fn every_frame_of_a_process_is_asked() {
        let frame = |id: &str, children: Value| json!({ "frame": { "id": id }, "childFrames": children });
        let tree = frame("a", json!([frame("b", json!([frame("c", json!([]))])), { "frame": { "id": "d" } }]));
        assert_eq!(frame_ids(&tree), ["a", "b", "c", "d"]);
        assert!(frame_ids(&Value::Null).is_empty());
    }
}
