// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The engine side of Tarn extensions for the shell (`mobile-hooks`). The shell calls these on its
//! own thread; WebKit lives on the main thread, so each call hands owned data to the main queue,
//! and a frame's question to the gate travels as the `extensionFrame` event and comes back here.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::{Rc, Weak};

use block2::RcBlock;
use browser_core::tarn_ext::load_hold::{self, LoadHolds};
use engine::tarn_ext::{FrameNav, Resources, World, WorldScripts};
use objc2::MainThreadMarker;
use objc2_foundation::NSOperationQueue;
use serde_json::Value;
use url::Url;

use crate::component::Inner;

pub use engine::tarn_ext::MAX_MESSAGE_BYTES;

pub type Gate = Rc<dyn Fn(&str, &str, &World, &FrameNav<'_>) -> Vec<usize>>;

thread_local! {
    static GATE: RefCell<Option<Gate>> = const { RefCell::new(None) };
    static SCRIPTS: RefCell<HashMap<String, Vec<Rc<WorldScripts>>>> = RefCell::new(HashMap::new());
    static RULES: RefCell<HashMap<String, Vec<(String, String)>>> = RefCell::new(HashMap::new());
    static SERVED: RefCell<HashMap<String, Resources>> = RefCell::new(HashMap::new());
    static VIEWS: RefCell<Vec<Weak<Inner>>> = const { RefCell::new(Vec::new()) };
    static HOLDS: RefCell<LoadHolds<String>> = RefCell::default();
}

pub(crate) fn on_main(work: impl FnOnce() + Send + 'static) {
    let work = Cell::new(Some(work));
    let block = RcBlock::new(move || {
        if let Some(work) = work.take() {
            work();
        }
    });
    // SAFETY: the main queue runs the block once on the main thread; it captures only owned data
    // that may move between threads.
    unsafe { NSOperationQueue::mainQueue().addOperationWithBlock(&block) };
}

/// `cookies` calls reach the profile's `WKHTTPCookieStore` through a view of the profile.
pub const COOKIES: bool = true;

/// What a view evaluates for `scripting.executeScript`, `insertCSS` and `removeCSS`, in order, in
/// the install's content world and the top frame (`ext_view::Inner::ext_run`).
pub fn run_scripts(run: &engine::tarn_ext::ScriptRun) -> Vec<String> {
    engine::tarn_ext::run_scripts(run, crate::ext_scripts::SETUP)
}

/// A run's sources for subframes; each frame's view guards them with its document's token
/// (`ext_view::Inner::ext_run`).
pub fn subframe_scripts(sources: &[String]) -> Vec<String> {
    sources.to_vec()
}

/// Registered on the shell's thread, where `frame_event` asks it.
pub fn set_gate(gate: Gate) {
    GATE.with(|g| *g.borrow_mut() = Some(gate));
}

pub fn set_scripts(store_id: &str, worlds: Vec<Rc<WorldScripts>>) {
    let (store, worlds): (String, Vec<WorldScripts>) = (store_id.to_owned(), worlds.iter().map(|w| (**w).clone()).collect());
    on_main(move || {
        SCRIPTS.with(|s| s.borrow_mut().insert(store.clone(), worlds.into_iter().map(Rc::new).collect()));
        refresh(&store);
    });
}

pub fn set_rule_lists(store_id: &str, lists: Vec<(String, String)>) {
    let store = store_id.to_owned();
    on_main(move || {
        if let Some(mtm) = MainThreadMarker::new() {
            crate::ext_view::compile(&store, &lists, mtm);
        }
        RULES.with(|r| r.borrow_mut().insert(store.clone(), lists));
        refresh(&store);
    });
}

/// The loads of the views of `store_id` wait for `installs` and their rule lists, at most
/// `load_hold::LIMIT` from now.
pub fn hold_loads(store_id: &str, installs: HashSet<String>) {
    let store = store_id.to_owned();
    on_main(move || {
        let Some(hold) = HOLDS.with(|h| h.borrow_mut().open(store.clone(), installs)) else { return };
        std::thread::spawn(move || {
            std::thread::sleep(load_hold::LIMIT);
            on_main(move || {
                if HOLDS.with(|h| h.borrow_mut().expire(&store, hold)) {
                    resume(&store);
                }
            });
        });
    });
}

/// The shell loaded the installs of `store_id` and handed over their rules.
pub fn release_loads(store_id: &str) {
    let store = store_id.to_owned();
    on_main(move || {
        HOLDS.with(|h| h.borrow_mut().loaded(&store, |_| true));
        settle(&store);
    });
}

pub(crate) fn loads_held(store_id: &str) -> bool {
    HOLDS.with(|h| h.borrow().held(&store_id.to_owned()))
}

pub(crate) fn compiling(store_id: &str) -> Option<u64> {
    HOLDS.with(|h| h.borrow_mut().compiling(&store_id.to_owned()))
}

pub(crate) fn compiled(store_id: &str, token: Option<u64>) {
    HOLDS.with(|h| h.borrow_mut().compiled(&store_id.to_owned(), token));
    settle(store_id);
}

fn settle(store_id: &str) {
    if HOLDS.with(|h| h.borrow_mut().ready(&store_id.to_owned(), |_| true)) {
        resume(store_id);
    }
}

/// The views of `store_id` attach the lists compiled meanwhile and load what waited.
fn resume(store_id: &str) {
    for inner in views_of(store_id) {
        inner.reapply_rules();
        inner.schedule();
    }
}

/// The views of `store_id` attach the lists compiled since they last asked.
pub(crate) fn lists_compiled(store_id: &str) {
    for inner in views_of(store_id) {
        inner.reapply_rules();
    }
}

pub(crate) fn each_view(apply: impl Fn(&Rc<Inner>)) {
    let views: Vec<Rc<Inner>> = VIEWS.with(|v| v.borrow().iter().filter_map(Weak::upgrade).collect());
    views.iter().for_each(apply);
}

fn views_of(store_id: &str) -> Vec<Rc<Inner>> {
    let views: Vec<Rc<Inner>> = VIEWS.with(|v| v.borrow().iter().filter_map(Weak::upgrade).collect());
    views.into_iter().filter(|i| i.profile() == store_id).collect()
}

pub fn serve(store_id: &str, resources: Resources) {
    let store = store_id.to_owned();
    on_main(move || {
        SERVED.with(|s| s.borrow_mut().insert(store, resources));
    });
}

pub fn worlds_supported() -> bool {
    true
}

/// Answers a view's `extensionFrame` question on the shell's thread with the gate, then lets the
/// held navigation go on with what the gate approved.
pub fn frame_event(data: &Value) {
    let text = |k: &str| data.get(k).and_then(Value::as_str).unwrap_or_default();
    let (Some(request), Ok(url), Ok(top)) = (data.get("request").and_then(Value::as_u64), Url::parse(text("url")), Url::parse(text("top"))) else { return };
    let main = data.get("main").and_then(Value::as_bool).unwrap_or(false);
    let gate = GATE.with(|g| g.borrow().clone());
    let nav = FrameNav { url: &url, top: &top, main_frame: main };
    let runs: Vec<(String, Vec<usize>)> = data
        .get("worlds")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|w| World::parse(w.as_str()?))
        .map(|world| {
            let run = gate.as_ref().map(|g| g(text("tab"), text("store"), &world, &nav)).unwrap_or_default();
            (world.name().to_owned(), run)
        })
        .collect();
    on_main(move || {
        let views: Vec<Rc<Inner>> = VIEWS.with(|v| v.borrow().iter().filter_map(Weak::upgrade).collect());
        for inner in views {
            if inner.frame_answer(request, &runs) {
                break;
            }
        }
    });
}

pub(crate) fn scripts(store_id: &str) -> Vec<Rc<WorldScripts>> {
    SCRIPTS.with(|s| s.borrow().get(store_id).cloned().unwrap_or_default())
}

pub(crate) fn rules(store_id: &str) -> Vec<(String, String)> {
    RULES.with(|r| r.borrow().get(store_id).cloned().unwrap_or_default())
}

pub(crate) fn resources(store_id: &str) -> Option<Resources> {
    SERVED.with(|s| s.borrow().get(store_id).cloned())
}

pub(crate) fn register(inner: &Rc<Inner>) {
    VIEWS.with(|v| {
        let mut views = v.borrow_mut();
        views.retain(|w| w.strong_count() > 0);
        views.push(Rc::downgrade(inner));
    });
}

fn refresh(store_id: &str) {
    for inner in views_of(store_id) {
        inner.apply_extensions();
    }
}
