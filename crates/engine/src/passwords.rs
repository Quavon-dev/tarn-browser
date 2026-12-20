// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Local AppKit integration. No message handler or credential API in a page's world.
use crate::delegates::Delegate;
use objc2::DefinedClass;
use objc2_web_kit::WKWebView;
use shield::ShieldLevel;
use std::ffi::{CStr, CString, c_char, c_void};
use url::Url;

type Policy = extern "C" fn(*const c_void, *const c_char) -> i32;

unsafe extern "C" {
    fn tarn_passwords_set(view: *const c_void, delegate: *const c_void, vault: *const c_char, palette: *const f32, policy: Policy, script: *const c_char);
    fn tarn_passwords_theme(values: *const f32);
    fn tarn_passwords_dismiss(view: *const c_void);
    fn tarn_passwords_open(vault: *const c_char, action: i32);
    fn tarn_passwords_purge(vault: *const c_char) -> i32;
}

fn secure_match(committed: &Url, live: &Url) -> bool {
    committed.scheme() == "https"
        && committed.has_host()
        && committed.origin() == live.origin()
        && [committed, live].iter().all(|u| u.username().is_empty() && u.password().is_none())
}

extern "C" fn allowed(delegate: *const c_void, url: *const c_char) -> i32 {
    if delegate.is_null() || url.is_null() || objc2::MainThreadMarker::new().is_none() {
        return 0;
    }
    // SAFETY: Swift holds a strong reference to this exact delegate during this main-thread call.
    let delegate = unsafe { &*delegate.cast::<Delegate>() };
    // SAFETY: the live top-level URL is passed by String.withCString for this call only.
    let Ok(s) = unsafe { CStr::from_ptr(url) }.to_str() else { return 0 };
    let (Some(committed), Ok(live)) = (delegate.committed_url(), Url::parse(s)) else { return 0 };
    let state = delegate.ivars();
    i32::from(
        secure_match(&committed, &live)
            && state.provisional.get().is_none()
            && state.agent_gate.borrow().is_none()
            && state.level != ShieldLevel::Lockdown
            && (state.site_for)(&live).level != ShieldLevel::Lockdown
            && !state.cert_exceptions.covers(&live),
    )
}

pub(crate) fn configure(view: &WKWebView, delegate: &Delegate, vault: Option<&str>, palette: &[f32]) {
    let vault = vault.filter(|_| palette.len() == 18).and_then(|v| CString::new(v).ok());
    let id = vault.as_ref().map_or(std::ptr::null(), |v| v.as_ptr());
    let script = concat!(include_str!("passwords/fields.js"), "\0");
    // SAFETY: both objects are live on the main thread. Swift keeps weak references,
    // copies the strings and reads the 18 floats synchronously only for a non-null id.
    unsafe { tarn_passwords_set(std::ptr::from_ref(view).cast(), std::ptr::from_ref(delegate).cast(), id, palette.as_ptr(), allowed, script.as_ptr().cast()) }
}

pub(crate) fn dismiss(view: &WKWebView) {
    // SAFETY: synchronous, on a live main-thread WKWebView.
    unsafe { tarn_passwords_dismiss(std::ptr::from_ref(view).cast()) }
}

fn action(vault: &str, action: i32) {
    if objc2::MainThreadMarker::new().is_some()
        && let Ok(id) = CString::new(vault)
    {
        // SAFETY: Swift copies the identifier synchronously on the main thread.
        unsafe { tarn_passwords_open(id.as_ptr(), action) }
    }
}

pub fn theme(values: &[f32; 18]) {
    if objc2::MainThreadMarker::new().is_some() {
        // SAFETY: Swift copies these 18 theme components on the main thread.
        unsafe { tarn_passwords_theme(values.as_ptr()) }
    }
}

pub fn open(vault: &str, import: bool) {
    action(vault, i32::from(import))
}

pub fn retire(vault: &str) {
    action(vault, 2)
}

/// Run off the main thread. A failed removal stays in the persistent retry queue.
pub fn purge(vault: &str) -> bool {
    let Ok(id) = CString::new(vault) else { return false };
    // SAFETY: Swift copies this live C string and serializes access on the vault queue.
    unsafe { tarn_passwords_purge(id.as_ptr()) == 1 }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn passwords_match_only_the_committed_https_origin() {
        let a = Url::parse("https://example.test/a").unwrap();
        assert!(secure_match(&a, &Url::parse("https://EXAMPLE.test:443/login").unwrap()));
        for b in [
            "http://example.test",
            "https://example.test.invalid",
            "https://login.example.test",
            "https://example.test:444",
            "https://me@example.test",
            "file:///tmp/test",
            "data:text/html,test",
        ] {
            let b = Url::parse(b).unwrap();
            assert!(!secure_match(&a, &b));
            assert!(!secure_match(&b, &a));
        }
    }
}
