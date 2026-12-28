// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The browser behind the `Shell` class of the host. Every call comes on the main thread, which
//! owns the browser; other threads ring `Host.wake`.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use browser_core::backdrop::Input;
use jni::JNIEnv;
use jni::objects::{JClass, JFloatArray, JString};
use jni::sys::{jboolean, jbyteArray, jfloat, jfloatArray, jlong, jstring};
use mobile_core::data::Platform;
use mobile_core::device::Device;
use mobile_core::extensions::FRAME;
use mobile_core::session::Session;
use serde_json::{Value, json};

use crate::device::Phone;
use crate::{Data, system, tarn_ext};

thread_local! {
    static SESSION: RefCell<Owned<Session<Data>>> = const { RefCell::new(Owned(None)) };
}

/// A value only its last owner reaches: the late calls of an earlier one change and close nothing.
struct Owned<T>(Option<(i64, T)>);

impl<T> Owned<T> {
    fn of(&mut self, owner: i64) -> Option<&mut T> {
        self.0.as_mut().filter(|(held, _)| *held == owner).map(|(_, value)| value)
    }

    fn close(&mut self, owner: i64) -> Option<T> {
        self.of(owner)?;
        self.0.take().map(|(_, value)| value)
    }
}

fn with<R>(owner: i64, act: impl FnOnce(&mut Session<Data>) -> R) -> Option<R> {
    SESSION.with_borrow_mut(|s| s.of(owner).map(act))
}

fn open(owner: i64) -> Option<Value> {
    let dir = Data::data_dir()?;
    std::fs::create_dir_all(&dir).ok();
    let tablet = system::mini_windows();
    browser_core::theme_library::set_system_glass(true);
    browser_core::theme_library::set_lake(true);
    browser_core::theme_library::set_lake_without_glass(true);
    SESSION.set(Owned(None));
    let mut session = Session::<Data>::open(&dir, Arc::new(crate::host::wake));
    if !Data::private_process() {
        Phone::set_app_icon(session.shell.switch_on(browser_core::prefs::ORIGINAL_LOGO));
        session.shell.mini_windows = tablet;
    }
    let state = session.all();
    SESSION.set(Owned(Some((owner, session))));
    tarn_ext::set_gate(Rc::new(move |tab, store, world, nav| with(owner, |s| s.gate(tab, store, world, nav, Instant::now())).unwrap_or_default()));
    Some(state)
}

fn call(owner: i64, call: &str) -> Option<Value> {
    let call: Value = serde_json::from_str(call).ok()?;
    // Its gate asks the session, so the session is not borrowed around it.
    if call["do"] == "event" && call["name"] == FRAME {
        tarn_ext::frame_event(&call["data"]);
        return Some(json!({}));
    }
    with(owner, |s| s.call_at(&call, Instant::now()))
}

fn input(pointer: &[f32]) -> Input {
    let at = |ix: usize| pointer.get(ix).copied().filter(|v| v.is_finite());
    Input { pointer: at(0).zip(at(1)), click: at(2).zip(at(3)).zip(at(4)) }
}

fn answer(env: &mut JNIEnv, value: Option<Value>) -> jstring {
    value.and_then(|v| env.new_string(v.to_string()).ok()).map_or(std::ptr::null_mut(), |s| s.into_raw())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_tarn_android_Shell_open(mut env: JNIEnv, _: JClass, owner: jlong) -> jstring {
    let state = open(owner);
    answer(&mut env, state)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_tarn_android_Shell_close(_: JNIEnv, _: JClass, owner: jlong) {
    drop(SESSION.with_borrow_mut(|s| s.close(owner)));
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_tarn_android_Shell_call(mut env: JNIEnv, _: JClass, owner: jlong, command: JString) -> jstring {
    let state = crate::string(&mut env, &command).and_then(|command| call(owner, &command));
    answer(&mut env, state)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_tarn_android_Shell_image(mut env: JNIEnv, _: JClass, owner: jlong, name: JString) -> jbyteArray {
    let png = crate::string(&mut env, &name).and_then(|name| with(owner, |s| s.image(&name)).flatten());
    png.and_then(|png| env.byte_array_from_slice(&png).ok()).map_or(std::ptr::null_mut(), |bytes| bytes.into_raw())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_tarn_android_Shell_frame(
    env: JNIEnv,
    _: JClass,
    owner: jlong,
    width: jfloat,
    height: jfloat,
    seconds: jfloat,
    pointer: JFloatArray,
    still: jboolean,
) -> jfloatArray {
    let mut place = [0f32; 5];
    let given = if pointer.is_null() { 0 } else { env.get_array_length(&pointer).ok().and_then(|n| usize::try_from(n).ok()).unwrap_or(0).min(place.len()) };
    if given > 0 && env.get_float_array_region(&pointer, 0, &mut place[..given]).is_err() {
        return std::ptr::null_mut();
    }
    let shapes = with(owner, |s| s.frame((width, height), seconds, &input(&place[..given]), still != 0)).unwrap_or_default();
    let array = i32::try_from(shapes.len()).ok().and_then(|n| env.new_float_array(n).ok());
    array.filter(|a| env.set_float_array_region(a, 0, &shapes).is_ok()).map_or(std::ptr::null_mut(), |a| a.into_raw())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pointer_carries_its_place_and_then_its_tap() {
        assert_eq!((input(&[]).pointer, input(&[1., 2.]).click), (None, None));
        let both = input(&[1., 2., 3., 4., 0.5]);
        assert_eq!(input(&[f32::NAN, f32::NAN, 3., 4., 0.5]).pointer, None, "the finger is up while its tap still ripples");
        assert_eq!((both.pointer, both.click), (Some((1., 2.)), Some(((3., 4.), 0.5))));
    }

    #[test]
    fn a_window_that_closes_late_leaves_the_next_ones_browser_alone() {
        let mut held = Owned(Some((1, "first")));
        assert_eq!(held.of(1), Some(&mut "first"));
        held = Owned(Some((2, "second")));
        assert_eq!(held.of(1), None);
        assert_eq!(held.close(1), None, "the first window's onDestroy comes after the second opened");
        assert_eq!(held.of(2), Some(&mut "second"));
        assert_eq!(held.close(2), Some("second"));
        assert_eq!(held.of(2), None);
    }

    #[test]
    fn without_a_host_nothing_opens_and_nothing_answers() {
        assert!(open(1).is_none());
        assert!(call(1, r#"{"do":"tick"}"#).is_none());
        assert!(call(1, "no json").is_none());
    }
}
