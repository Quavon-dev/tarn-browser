// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tarn's shared core for the SwiftUI iOS app: tabs, spaces, Shield, filter lists and history,
//! the same crates the desktop shell drives. The app calls in with JSON commands on its main
//! thread (`tarn_call`) and gets JSON back; the views, web views and gestures are Swift's.

pub mod browser;
mod data;
pub mod filters;

pub mod ffi {
    use std::cell::RefCell;
    use std::ffi::{CStr, CString, c_char, c_void};
    use std::path::PathBuf;
    use std::sync::OnceLock;

    use serde_json::{Value, json};

    use crate::browser::Browser;

    /// Fetches `url` (at most `max` bytes) on the calling worker thread and hands the body or the
    /// failure to `deliver` before returning.
    pub type FetchFn = extern "C" fn(url: *const c_char, max: u64, ctx: *mut c_void, deliver: extern "C" fn(*mut c_void, *const u8, usize, bool));
    /// Asks the app to `poll` on its main thread soon.
    pub type WakeFn = extern "C" fn();
    /// Empties the persistent website data store with this UUID.
    pub type WipeFn = extern "C" fn(uuid: *const c_char);

    struct Hooks {
        fetch: FetchFn,
        wake: WakeFn,
        wipe: WipeFn,
    }

    static HOOKS: OnceLock<Hooks> = OnceLock::new();

    thread_local! {
        static BROWSER: RefCell<Option<Browser>> = const { RefCell::new(None) };
    }

    pub(crate) fn wipe_store(uuid: &str) {
        if let (Some(h), Ok(c)) = (HOOKS.get(), CString::new(uuid)) {
            (h.wipe)(c.as_ptr());
        }
    }

    extern "C" fn collect(ctx: *mut c_void, bytes: *const u8, len: usize, ok: bool) {
        // SAFETY: `ctx` is the `Option<Result<..>>` that `fetch` below passes for this one call
        // and owns until `fetch` returns; `deliver` runs before that.
        let slot = unsafe { &mut *ctx.cast::<Option<Result<Vec<u8>, String>>>() };
        *slot = Some(if ok && !bytes.is_null() {
            // SAFETY: the app passes `len` readable bytes at `bytes`, alive for this call.
            Ok(unsafe { std::slice::from_raw_parts(bytes, len) }.to_vec())
        } else if ok {
            Ok(Vec::new())
        } else {
            Err(if bytes.is_null() || len == 0 {
                "download failed".to_owned()
            } else {
                // SAFETY: as above; on failure the bytes are the error's UTF-8 text.
                String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(bytes, len) }).into_owned()
            })
        });
    }

    fn fetch(url: &str, max: u64) -> Result<Vec<u8>, String> {
        let hooks = HOOKS.get().ok_or("not started")?;
        let c = CString::new(url).map_err(|e| e.to_string())?;
        let mut slot: Option<Result<Vec<u8>, String>> = None;
        (hooks.fetch)(c.as_ptr(), max, std::ptr::from_mut(&mut slot).cast(), collect);
        let body = slot.unwrap_or_else(|| Err("no answer".into()))?;
        if body.len() as u64 > max {
            return Err("response too large".into());
        }
        Ok(body)
    }

    fn read(s: *const c_char) -> Option<String> {
        if s.is_null() {
            return None;
        }
        // SAFETY: the app passes a NUL-terminated UTF-8 string that outlives this call.
        Some(unsafe { CStr::from_ptr(s) }.to_string_lossy().into_owned())
    }

    fn answer(v: &Value) -> *mut c_char {
        CString::new(v.to_string()).unwrap_or_default().into_raw()
    }

    /// Opens the profile data in `dir` and starts loading filter lists. Main thread, once.
    ///
    /// # Safety
    /// `dir` is null or a NUL-terminated string that outlives the call.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn tarn_start(dir: *const c_char, fetch_fn: FetchFn, wake: WakeFn, wipe: WipeFn) {
        let Some(dir) = read(dir).map(PathBuf::from) else { return };
        std::fs::create_dir_all(&dir).ok();
        HOOKS.set(Hooks { fetch: fetch_fn, wake, wipe }).ok();
        BROWSER.with(|b| {
            let mut browser = Browser::open(&dir);
            browser.start_filters(&dir, Box::new(fetch), || {
                if let Some(h) = HOOKS.get() {
                    (h.wake)();
                }
            });
            *b.borrow_mut() = Some(browser);
        });
    }

    /// Runs one JSON command and returns the JSON answer, to be freed with `tarn_free`.
    ///
    /// # Safety
    /// `request` is null or a NUL-terminated string that outlives the call.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn tarn_call(request: *const c_char) -> *mut c_char {
        let req: Value = read(request).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null);
        let out = BROWSER.with(|b| match b.borrow_mut().as_mut() {
            Some(browser) => browser.call(&req),
            None => json!({ "error": "not started" }),
        });
        answer(&out)
    }

    /// Frees an answer of `tarn_call`.
    ///
    /// # Safety
    /// `s` is null or an answer of `tarn_call` not freed before.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn tarn_free(s: *mut c_char) {
        if !s.is_null() {
            // SAFETY: `s` came from `CString::into_raw` in `answer` and is freed once.
            drop(unsafe { CString::from_raw(s) });
        }
    }
}
