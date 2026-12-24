// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Local AppKit integration. No message handler or credential API in a page's world.
use crate::delegates::Delegate;
use crate::logins::{self, ExportError};
use objc2::DefinedClass;
use objc2_web_kit::WKWebView;
use std::cell::RefCell;
use std::ffi::{CStr, CString, c_char, c_void};
use std::sync::Once;
use url::Url;

type Policy = extern "C" fn(*const c_void, *const c_char) -> i32;
type Account = extern "C" fn(*const u8, usize, *const u8, usize, *mut u8, usize) -> isize;
type Row = extern "C" fn(*mut c_void, *const u8, usize, *const u8, usize);
type Export = extern "C" fn(*const u8, usize, *mut c_void, Row) -> isize;
type MayImport = extern "C" fn(*const c_char) -> i32;

unsafe extern "C" {
    fn tarn_passwords_rules(account: Account, export: Export, may_import: MayImport);
    fn tarn_passwords_set(view: *const c_void, delegate: *const c_void, vault: *const c_char, palette: *const f32, policy: Policy, script: *const c_char);
    fn tarn_passwords_theme(values: *const f32);
    fn tarn_passwords_dismiss(view: *const c_void);
    fn tarn_passwords_show(view: *const c_void);
    fn tarn_passwords_open(vault: *const c_char, action: i32);
    fn tarn_passwords_purge(vault: *const c_char) -> i32;
}

/// # Safety
/// `data` is null or points to `len` bytes that stay unchanged while the slice is used.
unsafe fn bytes<'a>(data: *const u8, len: usize) -> &'a [u8] {
    if data.is_null() {
        return &[];
    }
    // SAFETY: the caller guarantees `len` readable bytes.
    unsafe { std::slice::from_raw_parts(data, len) }
}

extern "C" fn account(site: *const u8, site_len: usize, name: *const u8, name_len: usize, out: *mut u8, capacity: usize) -> isize {
    // SAFETY: Swift passes two byte arrays that live for this call.
    let (site, name) = unsafe { (bytes(site, site_len), bytes(name, name_len)) };
    let (Ok(site), Ok(name)) = (std::str::from_utf8(site), std::str::from_utf8(name)) else { return -1 };
    let Some(account) = logins::account(site, name).filter(|a| a.len() <= capacity) else { return -1 };
    // SAFETY: Swift's own buffer holds `capacity` bytes and overlaps no other argument.
    unsafe { std::ptr::copy_nonoverlapping(account.as_ptr(), out, account.len()) };
    account.len() as isize
}

extern "C" fn export(data: *const u8, len: usize, context: *mut c_void, row: Row) -> isize {
    // SAFETY: Swift passes one byte array that lives for this call.
    let data = unsafe { bytes(data, len) };
    match logins::export(data) {
        Ok(export) => {
            for (account, password) in &export.logins {
                row(context, account.as_ptr(), account.len(), password.as_ptr(), password.len());
            }
            export.skipped as isize
        }
        Err(ExportError::Invalid) => -1,
        Err(ExportError::TooLarge) => -2,
    }
}

type Allowed = Box<dyn Fn(&str) -> bool>;

thread_local! {
    static IMPORTS: RefCell<Option<Allowed>> = const { RefCell::new(None) };
}

extern "C" fn may_import(vault: *const c_char) -> i32 {
    // SAFETY: Swift passes a string that lives for this call.
    let Ok(vault) = unsafe { CStr::from_ptr(vault) }.to_str() else { return 0 };
    IMPORTS.with_borrow(|allowed| i32::from(allowed.as_ref().is_some_and(|allowed| allowed(vault))))
}

fn give_rules() {
    static GIVEN: Once = Once::new();
    // SAFETY: Swift keeps the three functions, which live as long as the program.
    GIVEN.call_once(|| unsafe { tarn_passwords_rules(account, export, may_import) });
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
    let page = logins::Page {
        committed: committed.as_str(),
        live: s,
        leaving: state.provisional.get().is_some(),
        agent: state.agent_gate.borrow().is_some(),
        levels: [state.level, (state.site_for)(&live).level],
        cert_exception: state.cert_exceptions.covers(&live),
    };
    i32::from(page.takes_logins())
}

pub(crate) fn configure(view: &WKWebView, delegate: &Delegate, vault: Option<&str>, palette: &[f32]) {
    give_rules();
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

pub(crate) fn show(view: &WKWebView) {
    // SAFETY: a live main-thread WKWebView, which Swift keeps weakly past this call.
    unsafe { tarn_passwords_show(std::ptr::from_ref(view).cast()) }
}

fn action(vault: &str, action: i32) {
    if objc2::MainThreadMarker::new().is_some()
        && let Ok(id) = CString::new(vault)
    {
        give_rules();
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

/// Lists the saved logins. They can only be deleted while `allowed`, asked on the main thread, refuses.
pub fn manage(vault: &str, allowed: impl Fn(&str) -> bool + 'static) {
    IMPORTS.set(Some(Box::new(allowed)));
    action(vault, 0)
}

/// Asks for a file and imports it. `allowed` is asked again, on the main thread, before each login
/// is written.
pub fn import(vault: &str, allowed: impl Fn(&str) -> bool + 'static) {
    IMPORTS.set(Some(Box::new(allowed)));
    action(vault, 1)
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
    fn swift_gets_the_shared_rules_through_bounded_buffers() {
        let ask = |site: &str, name: &str, capacity: usize| {
            let mut out = [0u8; 64];
            let len = account(site.as_ptr(), site.len(), name.as_ptr(), name.len(), out.as_mut_ptr(), capacity);
            usize::try_from(len).ok().map(|len| String::from_utf8(out[..len].to_vec()).unwrap())
        };
        assert_eq!(ask("https://A.test/x", "me", 64).as_deref(), Some("https://a.test me"));
        assert_eq!(ask("https://A.test/x", "me", 16), None);
        assert_eq!(ask("http://a.test", "me", 64), None);
        assert_eq!(account(std::ptr::null(), 0, std::ptr::null(), 0, [0u8; 1].as_mut_ptr(), 1), -1);

        extern "C" fn collect(context: *mut c_void, account: *const u8, account_len: usize, password: *const u8, password_len: usize) {
            // SAFETY: `context` is the vector `read` lends for this call, and both slices live for it.
            let (rows, account, password) =
                unsafe { (&mut *context.cast::<Vec<(Vec<u8>, Vec<u8>)>>(), bytes(account, account_len), bytes(password, password_len)) };
            rows.push((account.to_vec(), password.to_vec()));
        }
        let read = |text: &str| {
            let mut rows: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
            let skipped = export(text.as_ptr(), text.len(), std::ptr::from_mut(&mut rows).cast(), collect);
            (skipped, rows)
        };
        assert_eq!(read("url,username,password\nhttps://a.test,me,pw\nhttp://a.test,me,pw"), (1, vec![(b"https://a.test me".to_vec(), b"pw".to_vec())]));
        assert_eq!(read("url,username"), (-1, vec![]));
    }

    #[test]
    fn an_import_is_refused_unless_the_app_allows_its_vault() {
        assert_eq!(may_import(c"one".as_ptr()), 0);
        IMPORTS.set(Some(Box::new(|vault| vault == "one")));
        assert_eq!((may_import(c"one".as_ptr()), may_import(c"two".as_ptr())), (1, 0));
    }
}
