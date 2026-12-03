// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The filter lists' WebKit rule lists, stored under the identifiers macOS uses
//! (`tarn.lists.<group>.<key>.<n>`) and found again on launch, and the domain sets the navigation
//! gate reads. The shell's thread calls in and waits; WebKit runs on the main thread.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use block2::RcBlock;
use browser_core::site::{SetQueue, Sets, SiteRules};
use engine::nav_policy::Site;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_foundation::{NSArray, NSError, NSString};
use objc2_web_kit::{WKContentRuleList, WKContentRuleListStore, WKUserContentController};
use serde_json::Value;
use shield::ShieldLevel;
use url::Url;

use crate::tarn_ext::on_main;

const PREFIX: &str = "tarn.lists.";
const WAIT: Duration = Duration::from_secs(300);

type Lists = HashMap<String, Vec<Retained<WKContentRuleList>>>;
type Gathered = (Vec<Option<Retained<WKContentRuleList>>>, Option<Sender<Result<(), String>>>);

thread_local! {
    static LIVE: RefCell<Lists> = RefCell::default();
    static STAGED: RefCell<Lists> = RefCell::default();
    static SETS: RefCell<Sets> = RefCell::default();
}

static PENDING_SETS: SetQueue = SetQueue::new();

fn store() -> Option<Retained<WKContentRuleListStore>> {
    let mtm = MainThreadMarker::new()?;
    // SAFETY: main thread (marker); the default store exists in an app container.
    unsafe { WKContentRuleListStore::defaultStore(mtm) }
}

/// Stages the `count` lists of `group` WebKit kept from an earlier run. Never on the main thread.
pub fn look_up(group: &str, key: &str, count: usize) -> Result<(), String> {
    gather(group, key, count, None)
}

/// Compiles `chunks` as `group`'s lists and stages them. Never on the main thread.
pub fn compile(group: &str, key: &str, chunks: Vec<String>) -> Result<(), String> {
    gather(group, key, chunks.len(), Some(chunks))
}

fn gather(group: &str, key: &str, count: usize, chunks: Option<Vec<String>>) -> Result<(), String> {
    let (group, ids): (String, Vec<String>) = (group.to_owned(), (0..count).map(|n| format!("{PREFIX}{group}.{key}.{n}")).collect());
    let (done, answer) = channel();
    let abandoned = Arc::new(AtomicBool::new(false));
    let (late, gathering) = (group.clone(), abandoned.clone());
    on_main(move || {
        let Some(store) = store() else { return drop(done.send(Err("no content rule list store".into()))) };
        if ids.is_empty() {
            STAGED.with(|s| s.borrow_mut().insert(group, Vec::new()));
            return drop(done.send(Ok(())));
        }
        let state: Rc<RefCell<Gathered>> = Rc::new(RefCell::new((vec![None; ids.len()], Some(done))));
        for (n, id) in ids.iter().enumerate() {
            let (state, group, gathering) = (state.clone(), group.clone(), gathering.clone());
            let handler = RcBlock::new(move |list: *mut WKContentRuleList, error: *mut NSError| {
                let mut s = state.borrow_mut();
                // SAFETY: WebKit passes a valid rule list or null, alive for the call.
                match unsafe { Retained::retain(list) } {
                    Some(list) => s.0[n] = Some(list),
                    None => {
                        // SAFETY: WebKit passes a valid error or null.
                        let message = unsafe { error.as_ref() }.map_or_else(|| "rule list not found".to_owned(), |e| e.localizedDescription().to_string());
                        if let Some(done) = s.1.take() {
                            drop(done.send(Err(format!("{group}: {message}"))));
                        }
                        return;
                    }
                }
                if s.0.iter().all(Option::is_some)
                    && let Some(done) = s.1.take()
                    && !gathering.load(Ordering::SeqCst)
                {
                    let lists = s.0.drain(..).flatten().collect();
                    STAGED.with(|staged| staged.borrow_mut().insert(group.clone(), lists));
                    drop(done.send(Ok(())));
                }
            });
            let id = NSString::from_str(id);
            match &chunks {
                // SAFETY: main thread; the arguments are valid and WebKit copies the block.
                Some(chunks) => unsafe {
                    store.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(
                        Some(&id),
                        Some(&NSString::from_str(&chunks[n])),
                        Some(&handler),
                    )
                },
                // SAFETY: as above.
                None => unsafe { store.lookUpContentRuleListForIdentifier_completionHandler(Some(&id), Some(&handler)) },
            }
        }
    });
    answer.recv_timeout(WAIT).unwrap_or_else(|_| {
        abandoned.store(true, Ordering::SeqCst);
        on_main(move || drop(STAGED.with(|s| s.borrow_mut().remove(&late))));
        Err("WebKit did not answer".into())
    })
}

pub fn commit() {
    on_main(|| {
        let staged = STAGED.take();
        LIVE.with(|live| live.borrow_mut().extend(staged));
        crate::tarn_ext::each_view(|inner| inner.apply_lists());
        crate::extpage::each(crate::extpage::Page::apply_lists);
        remove_unused();
    });
}

pub fn discard() {
    on_main(|| drop(STAGED.take()));
}

fn remove_unused() {
    let Some(store) = store() else { return };
    // SAFETY: main thread; each list is alive in the map.
    let live: Vec<String> = LIVE.with(|l| l.borrow().values().flatten().map(|list| unsafe { list.identifier() }.to_string()).collect());
    let remover = store.clone();
    let handler = RcBlock::new(move |ids: *mut NSArray<NSString>| {
        // SAFETY: WebKit passes a valid array or null, alive for the call.
        let Some(ids) = (unsafe { ids.as_ref() }) else { return };
        let ignore = RcBlock::new(|_: *mut NSError| {});
        for id in ids.iter().filter(|id| id.to_string().starts_with(PREFIX) && !live.contains(&id.to_string())) {
            // SAFETY: main thread (WebKit calls back there); the arguments are valid and WebKit copies the block.
            unsafe { remover.removeContentRuleListForIdentifier_completionHandler(Some(&id), Some(&ignore)) };
        }
    });
    // SAFETY: main thread; WebKit copies the block.
    unsafe { store.getAvailableContentRuleListIdentifiers(Some(&handler)) };
}

pub(crate) fn lists(groups: &[String]) -> Vec<Retained<WKContentRuleList>> {
    LIVE.with(|l| groups.iter().filter_map(|g| l.borrow().get(g).cloned()).flatten().collect())
}

/// The `lists` prop: the groups whose rule lists a view wants.
pub(crate) fn groups(value: Option<&Value>) -> Vec<String> {
    value.and_then(Value::as_array).into_iter().flatten().filter_map(|v| Some(v.as_str()?.to_owned())).collect()
}

/// Puts the live rule lists of `groups` on `controller` in place of the `attached` ones.
pub(crate) fn attach(controller: &WKUserContentController, attached: &mut Vec<Retained<WKContentRuleList>>, groups: &[String]) {
    let wanted = lists(groups);
    if attached.len() == wanted.len() && attached.iter().zip(&wanted).all(|(a, b)| Retained::as_ptr(a) == Retained::as_ptr(b)) {
        return;
    }
    // SAFETY: main thread; the lists were added to this controller and stay alive while attached.
    unsafe {
        for old in attached.drain(..) {
            controller.removeContentRuleList(&old);
        }
        for list in &wanted {
            controller.addContentRuleList(list);
        }
    }
    *attached = wanted;
}

pub fn install_sets(sets: Sets, keep: Vec<shield::Category>) {
    PENDING_SETS.push(sets, keep);
    on_main(|| SETS.with(|s| PENDING_SETS.drain_into(&mut s.borrow_mut())));
}

/// Returns once every domain set pushed before the call is live. Never on the main thread.
pub fn sets_live() -> Result<(), String> {
    let (done, live) = channel();
    on_main(move || {
        SETS.with(|s| PENDING_SETS.drain_into(&mut s.borrow_mut()));
        let _ = done.send(());
    });
    live.recv_timeout(WAIT).map_err(|_| "WebKit did not answer".into())
}

/// The gate's verdict for `url` at `level`; iOS keeps no paused sites, pop-up rules or exceptions.
pub(crate) fn site(level: ShieldLevel, url: &Url) -> Site {
    SETS.with(|sets| {
        PENDING_SETS.drain_into(&mut sets.borrow_mut());
        browser_core::site::site(level, &SiteRules::default(), sets, url)
    })
}
