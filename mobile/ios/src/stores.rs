// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_foundation::{NSArray, NSDate, NSError, NSOperationQueue, NSString, NSUUID};
use objc2_web_kit::{WKContentRuleList, WKContentRuleListStore, WKWebsiteDataStore};
use shield::ShieldLevel;
use shield::rules::{builtin_id, builtin_rules};

use crate::data::{StoreKind, store_kind};

thread_local! {
    static SESSIONS: RefCell<HashMap<String, Retained<WKWebsiteDataStore>>> = RefCell::new(HashMap::new());
    static RULES: RefCell<HashMap<ShieldLevel, Retained<WKContentRuleList>>> = RefCell::new(HashMap::new());
}

pub fn store_for(profile: &str, mtm: MainThreadMarker) -> Retained<WKWebsiteDataStore> {
    match store_kind(profile) {
        StoreKind::Persistent(uuid) => match NSUUID::from_string(&NSString::from_str(&uuid)) {
            // SAFETY: main thread (marker); `id` is a valid, non-zero UUID (`store_kind`).
            Some(id) => unsafe { WKWebsiteDataStore::dataStoreForIdentifier(&id, mtm) },
            None => ephemeral(profile, mtm),
        },
        StoreKind::Ephemeral(session) => ephemeral(&session, mtm),
    }
}

pub fn live_store(profile: &str, mtm: MainThreadMarker) -> Retained<WKWebsiteDataStore> {
    match store_kind(profile) {
        StoreKind::Ephemeral(session) => SESSIONS
            .with(|s| s.borrow().get(&session).cloned())
            // SAFETY: main thread (marker); the store is never registered, so it goes with its last user.
            .unwrap_or_else(|| unsafe { WKWebsiteDataStore::nonPersistentDataStore(mtm) }),
        StoreKind::Persistent(_) => store_for(profile, mtm),
    }
}

fn ephemeral(session: &str, mtm: MainThreadMarker) -> Retained<WKWebsiteDataStore> {
    SESSIONS.with(|s| {
        let mut sessions = s.borrow_mut();
        if let Some(store) = sessions.get(session) {
            return store.clone();
        }
        // SAFETY: main thread (marker).
        let store = unsafe { WKWebsiteDataStore::nonPersistentDataStore(mtm) };
        sessions.insert(session.to_owned(), store.clone());
        store
    })
}

pub fn release(session: &str) {
    let session = session.to_owned();
    let block = RcBlock::new(move || {
        let _ = SESSIONS.try_with(|s| s.borrow_mut().remove(&session));
    });
    // SAFETY: the stores live in the main thread's map, so the block runs on the main queue; it captures only an owned string.
    unsafe { NSOperationQueue::mainQueue().addOperationWithBlock(&block) };
}

pub fn rule_list(level: ShieldLevel) -> Option<Retained<WKContentRuleList>> {
    RULES.with(|r| r.borrow().get(&level).cloned())
}

fn keep_rule_list(level: ShieldLevel, list: Retained<WKContentRuleList>) {
    RULES.with(|r| r.borrow_mut().insert(level, list));
}

const BUILTIN_PREFIX: &str = "tarn.builtin.";

/// Compiles every level's built-in list ahead, so the first page does not wait for it.
pub fn prepare_builtin_rules(mtm: MainThreadMarker) {
    for level in ShieldLevel::ALL {
        builtin_list(level, mtm, |_| {});
    }
}

/// The level's built-in list: the one kept in memory, else one an earlier run compiled from the same
/// rules (`builtin_id` carries their hash), else compiled now, which removes the level's older lists.
pub fn builtin_list(level: ShieldLevel, mtm: MainThreadMarker, done: impl FnOnce(Result<Retained<WKContentRuleList>, String>) + 'static) {
    if let Some(list) = rule_list(level) {
        return done(Ok(list));
    }
    // SAFETY: main thread (marker); the default store exists in an app container.
    let Some(store) = (unsafe { WKContentRuleListStore::defaultStore(mtm) }) else {
        return done(Err("no content rule list store".into()));
    };
    let id = NSString::from_str(&builtin_id(BUILTIN_PREFIX, level));
    let done = Cell::new(Some(done));
    let (compiler, wanted) = (store.clone(), id.clone());
    let found = RcBlock::new(move |list: *mut WKContentRuleList, _: *mut NSError| {
        let Some(done) = done.take() else { return };
        // SAFETY: WebKit passes a valid rule list or null, retained for the call.
        if let Some(list) = unsafe { Retained::retain(list) } {
            keep_rule_list(level, list.clone());
            return done(Ok(list));
        }
        let done = Cell::new(Some(done));
        let (remover, keep) = (compiler.clone(), wanted.to_string());
        let compiled = RcBlock::new(move |list: *mut WKContentRuleList, error: *mut NSError| {
            let Some(done) = done.take() else { return };
            // SAFETY: WebKit passes a valid rule list or null, retained for the call.
            match unsafe { Retained::retain(list) } {
                Some(list) => {
                    keep_rule_list(level, list.clone());
                    remove_builtin_except(&remover, level, keep.clone());
                    done(Ok(list));
                }
                // SAFETY: WebKit passes a valid error or null.
                None => done(Err(unsafe { error.as_ref() }.map(|e| e.localizedDescription().to_string()).unwrap_or_default())),
            }
        });
        let json = NSString::from_str(&builtin_rules(&level.policy()));
        // SAFETY: main thread (WebKit calls back there); the arguments are valid and WebKit copies the block.
        unsafe { compiler.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(Some(&wanted), Some(&json), Some(&compiled)) };
    });
    // SAFETY: main thread; the arguments are valid and WebKit copies the block.
    unsafe { store.lookUpContentRuleListForIdentifier_completionHandler(Some(&id), Some(&found)) };
}

fn remove_builtin_except(store: &Retained<WKContentRuleListStore>, level: ShieldLevel, keep: String) {
    let prefix = format!("{BUILTIN_PREFIX}{}", level.as_str());
    let remover = store.clone();
    let handler = RcBlock::new(move |ids: *mut NSArray<NSString>| {
        // SAFETY: WebKit passes a valid array or null, alive for the call.
        let Some(ids) = (unsafe { ids.as_ref() }) else { return };
        let ignore = RcBlock::new(|_: *mut NSError| {});
        for id in ids.iter().filter(|id| id.to_string().starts_with(&prefix) && id.to_string() != keep) {
            // SAFETY: main thread (WebKit calls back there); the arguments are valid and WebKit copies the block.
            unsafe { remover.removeContentRuleListForIdentifier_completionHandler(Some(&id), Some(&ignore)) };
        }
    });
    // SAFETY: main thread; WebKit copies the block.
    unsafe { store.getAvailableContentRuleListIdentifiers(Some(&handler)) };
}

pub fn wipe(uuid: String) {
    let block = RcBlock::new(move || {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let store = store_for(&uuid, mtm);
        let done = RcBlock::new(|| {});
        // SAFETY: main thread (marker); WebKit copies the block and the type set.
        unsafe { store.removeDataOfTypes_modifiedSince_completionHandler(&WKWebsiteDataStore::allWebsiteDataTypes(mtm), &NSDate::distantPast(), &done) };
    });
    // SAFETY: the main queue runs the block on the main thread; it captures only an owned string.
    unsafe { NSOperationQueue::mainQueue().addOperationWithBlock(&block) };
}

static REMOVED: Mutex<Vec<(String, bool)>> = Mutex::new(Vec::new());

fn removed() -> std::sync::MutexGuard<'static, Vec<(String, bool)>> {
    REMOVED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Deletes the folder WebKit keeps for the store; `store_removed` has the answer. WebKit refuses
/// while a web view still uses the store, and a store with a download stays.
pub fn remove_store(uuid: String) {
    let block = RcBlock::new(move || {
        let id = NSUUID::from_string(&NSString::from_str(&uuid)).filter(|_| !crate::transfers::uses(&uuid));
        let (Some(mtm), Some(id)) = (MainThreadMarker::new(), id) else { return removed().push((uuid.clone(), false)) };
        let uuid = uuid.clone();
        let done = RcBlock::new(move |error: *mut NSError| removed().push((uuid.clone(), error.is_null())));
        // SAFETY: main thread (marker); `id` is a valid UUID and WebKit copies the block.
        unsafe { WKWebsiteDataStore::removeDataStoreForIdentifier_completionHandler(&id, &done, mtm) };
    });
    // SAFETY: the main queue runs the block on the main thread; it captures only an owned string.
    unsafe { NSOperationQueue::mainQueue().addOperationWithBlock(&block) };
}

/// `None` while the removal runs, then whether the store is gone, once.
pub fn store_removed(uuid: &str) -> Option<bool> {
    let mut removed = removed();
    let at = removed.iter().position(|(u, _)| u == uuid)?;
    Some(removed.swap_remove(at).1)
}
