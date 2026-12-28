// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The browser behind the C functions of `Tarn/Core/tarn.h`. Every call comes on the main thread,
//! which owns the browser; other threads ring `wake`, and pages report through `Emit`.

use std::cell::RefCell;
use std::ffi::{CStr, CString, c_char, c_void};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use ai::ApiToken;
use ai::secrets::Keyring;
use browser_core::backdrop::Input;
use mobile_core::extensions::FRAME;
use mobile_core::session::Session;
use objc2_ui_kit::UIView;
use serde_json::{Value, json};

use crate::host::{self, PageContext, PageHost};
use crate::{Data, system, tarn_ext};

/// Takes an answer in, before the call that gives it returns.
type Take = extern "C" fn(*mut c_void, *const u8, usize);
type TakeShapes = extern "C" fn(*mut c_void, *const f32, usize);
/// Takes what a page reports, as a command for `tarn_call`; from any thread.
type Emit = extern "C" fn(u64, *const u8, usize);

/// Draws the white glyph of a brand on a tile in the colour `rgb` as a PNG.
type Tile = extern "C" fn(*const c_char, u32, *mut c_void, Take);

static TILE: OnceLock<Tile> = OnceLock::new();

thread_local! {
    static SESSION: RefCell<Option<Session<Data>>> = const { RefCell::new(None) };
}

fn with<R>(act: impl FnOnce(&mut Session<Data>) -> R) -> Option<R> {
    SESSION.with_borrow_mut(|s| s.as_mut().map(act))
}

extern "C" fn keep(to: *mut c_void, bytes: *const u8, count: usize) {
    // SAFETY: only `brand_tile` hands this out, with its own `Vec`; the bytes live through the call.
    unsafe { (*to.cast::<Vec<u8>>()).extend_from_slice(std::slice::from_raw_parts(bytes, count)) };
}

pub fn brand_tile(slug: &str, rgb: u32) -> Option<Vec<u8>> {
    let (draw, slug, mut png) = (TILE.get()?, CString::new(slug).ok()?, Vec::new());
    draw(slug.as_ptr(), rgb, (&raw mut png).cast(), keep);
    Some(png).filter(|png| !png.is_empty())
}

/// Where the app on Native Shell kept its data, so an update finds it.
fn data_dir() -> Option<PathBuf> {
    let base = std::env::home_dir().map(|home| home.join("Library/Application Support/nsh/de.quavon.tarn"));
    browser_core::data_dir(base.as_deref())
}

fn open(wake: extern "C" fn()) -> Option<Value> {
    let dir = data_dir()?;
    std::fs::create_dir_all(&dir).ok()?;
    host::prepare();
    system::TRANSLATOR.store(true, Ordering::Relaxed);
    crate::rebuild::BY_PAGE.store(true, Ordering::Relaxed);
    browser_core::theme_library::set_system_glass(true);
    browser_core::theme_library::set_lake(true);
    browser_core::theme_library::set_lake_without_glass(true);
    let mut session = Session::<Data>::open(&dir, Arc::new(move || wake()));
    let state = session.all();
    SESSION.set(Some(session));
    tarn_ext::set_gate(Rc::new(|tab, store, world, nav| with(|s| s.gate(tab, store, world, nav, Instant::now())).unwrap_or_default()));
    Some(state)
}

fn call(command: &str) -> Option<Value> {
    let call: Value = serde_json::from_str(command).ok()?;
    // Its gate asks the session, so the session is not borrowed around it.
    if call["do"] == "event" && call["name"] == FRAME {
        tarn_ext::frame_event(&call["data"]);
        return Some(json!({}));
    }
    with(|s| s.call_at(&call, Instant::now()))
}

fn answer(value: Option<Value>, to: *mut c_void, take: Take) {
    if let Some(value) = value {
        let text = value.to_string();
        take(to, text.as_ptr(), text.len());
    }
}

/// # Safety
/// `text` is null or a C string that lives through the call.
unsafe fn string<'a>(text: *const c_char) -> &'a str {
    if text.is_null() {
        return "";
    }
    // SAFETY: not null, and a C string by this function's contract.
    unsafe { CStr::from_ptr(text) }.to_str().unwrap_or_default()
}

/// Opens the browser and answers with the whole state.
#[unsafe(no_mangle)]
pub extern "C" fn tarn_open(wake: extern "C" fn(), tile: Tile, to: *mut c_void, take: Take) {
    TILE.set(tile).ok();
    answer(open(wake), to, take);
}

/// Asks what only a launched app can answer, before its first scene connects.
#[unsafe(no_mangle)]
pub extern "C" fn tarn_launched() {
    with(|s| s.shell.mini_windows = system::mini_windows());
}

/// # Safety
/// `command` is a C string that lives through the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tarn_call(command: *const c_char, to: *mut c_void, take: Take) {
    // SAFETY: by this function's contract.
    let command = unsafe { string(command) };
    answer(call(command), to, take);
}

/// # Safety
/// `name` is a C string that lives through the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tarn_image(name: *const c_char, to: *mut c_void, take: Take) {
    // SAFETY: by this function's contract.
    let name = unsafe { string(name) };
    if let Some(png) = with(|s| s.image(name)).flatten() {
        take(to, png.as_ptr(), png.len());
    }
}

/// Keeps the `key` of `account` in the Keychain, or takes it out when it is null; says only why that failed.
///
/// # Safety
/// `account` and `key` are null or C strings that live through the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tarn_key(account: *const c_char, key: *const c_char, to: *mut c_void, take: Take) {
    // SAFETY: by this function's contract.
    let (account, token) = unsafe { (string(account), string(key)) };
    let kept = if key.is_null() {
        ai::secrets::delete_token(&Keyring, account)
    } else {
        ai::secrets::store_token(&Keyring, account, &ApiToken::new(token.to_owned()))
    };
    if let Err(why) = kept {
        let why = why.to_string();
        take(to, why.as_ptr(), why.len());
    }
}

/// The shapes of the backdrop, packed by `mobile_core::frame`. `pointer`: a finger's place (NaN, NaN while it
/// is up), then a tap's place and the seconds since.
///
/// # Safety
/// `pointer` is null or points to `count` numbers that live through the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tarn_frame(width: f32, height: f32, seconds: f32, pointer: *const f32, count: usize, still: bool, to: *mut c_void, take: TakeShapes) {
    // SAFETY: by this function's contract.
    let pointer = if pointer.is_null() { &[][..] } else { unsafe { std::slice::from_raw_parts(pointer, count) } };
    let at = |ix: usize| pointer.get(ix).copied().filter(|v| v.is_finite());
    let input = Input { pointer: at(0).zip(at(1)), click: at(2).zip(at(3)).zip(at(4)) };
    if let Some(shapes) = with(|s| s.frame((width, height), seconds, &input, still)) {
        take(to, shapes.as_ptr(), shapes.len());
    }
}

pub struct TarnPage(Box<dyn PageHost>);

/// Makes the page `view` of the `views` part; what it reports carries `id`.
///
/// # Safety
/// `kind` and `view` are C strings that live through the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tarn_page_new(kind: *const c_char, view: *const c_char, id: u64, emit: Emit) -> *mut TarnPage {
    // SAFETY: by this function's contract.
    let (kind, view) = unsafe { (string(kind), string(view).to_owned()) };
    let context = PageContext::new(move |name, data| {
        let event = json!({ "do": "event", "view": view, "name": name, "data": data }).to_string();
        emit(id, event.as_ptr(), event.len());
    });
    Box::into_raw(Box::new(TarnPage(host::make(kind, context))))
}

/// The page's `UIView`, which the page keeps.
///
/// # Safety
/// `page` comes from `tarn_page_new` and is not freed yet.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tarn_page_view(page: *const TarnPage) -> *const UIView {
    // SAFETY: by this function's contract.
    unsafe { &*page }.0.view()
}

/// Sets a prop to the JSON `value`; null removes it.
///
/// # Safety
/// `page` comes from `tarn_page_new` and is not freed yet; `name` and `value` are C strings that live through the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tarn_page_set(page: *mut TarnPage, name: *const c_char, value: *const c_char) {
    // SAFETY: by this function's contract; the main thread alone reaches the page.
    let (page, name, value) = unsafe { (&mut *page, string(name), string(value)) };
    let value: Value = serde_json::from_str(value).unwrap_or_default();
    page.0.set_prop(name, Some(&value).filter(|v| !v.is_null()));
}

/// # Safety
/// As `tarn_page_set`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tarn_page_command(page: *mut TarnPage, name: *const c_char, args: *const c_char) {
    // SAFETY: by this function's contract; the main thread alone reaches the page.
    let (page, name, args) = unsafe { (&mut *page, string(name), string(args)) };
    page.0.command(name, &serde_json::from_str(args).unwrap_or_default());
}

/// # Safety
/// `page` comes from `tarn_page_new` and is not used again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tarn_page_free(page: *mut TarnPage) {
    // SAFETY: by this function's contract.
    drop(unsafe { Box::from_raw(page) });
}
