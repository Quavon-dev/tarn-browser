// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The voice question's recogniser (S41): Apple's Speech framework with on-device recognition
//! required, through the Swift shim in `listen.swift`. Audio stays in memory; only text returns.

/// What the recogniser reported.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    /// The text recognised so far in this press; a later one replaces it.
    Text(String),
    /// Listening ended; nothing more comes from this press.
    Ended,
    /// The device has no on-device recogniser for the user's language.
    Unavailable,
    /// The user refused the microphone or speech recognition.
    Denied,
    Failed,
}

impl Heard {
    pub fn is_final(&self) -> bool {
        !matches!(self, Heard::Text(_))
    }
}

/// Whether this build has an on-device recogniser to offer.
pub const AVAILABLE: bool = cfg!(any(target_os = "macos", target_os = "ios"));

#[cfg(any(target_os = "macos", target_os = "ios"))]
mod ffi {
    use std::ffi::{CStr, c_char, c_void};

    use super::Heard;

    type Report = Box<dyn Fn(Heard) + Send + Sync>;

    unsafe extern "C" {
        fn tarn_listen_start(context: *mut c_void, heard: extern "C" fn(*mut c_void, i32, *const c_char));
        fn tarn_listen_stop();
    }

    extern "C" fn heard(context: *mut c_void, kind: i32, text: *const c_char) {
        // SAFETY: Swift passes a NUL-terminated string that lives for this call.
        let text = unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned();
        let heard = super::heard(kind, text);
        if heard.is_final() {
            // SAFETY: `context` is the box `listen` leaked; Swift sends exactly one final report
            // and nothing after it, so the box is taken back once.
            let report = unsafe { Box::from_raw(context.cast::<Report>()) };
            report(heard);
        } else {
            // SAFETY: the box lives until the final report, which comes after every text report.
            let report = unsafe { &*context.cast::<Report>() };
            report(heard);
        }
    }

    pub fn listen(report: impl Fn(Heard) + Send + Sync + 'static) {
        let report: Box<Report> = Box::new(Box::new(report));
        // SAFETY: `heard` takes back the leaked box on the final report, exactly once.
        unsafe { tarn_listen_start(Box::into_raw(report).cast(), heard) };
    }

    pub fn stop() {
        // SAFETY: no arguments; stopping when nothing listens does nothing.
        unsafe { tarn_listen_stop() };
    }
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
pub use ffi::{listen, stop};

/// Starts listening; `report` gets the text so far any number of times, then one final report,
/// on any thread. A newer `listen` ends the one before.
#[cfg(not(any(target_os = "macos", target_os = "ios")))]
pub fn listen(report: impl Fn(Heard) + Send + Sync + 'static) {
    report(Heard::Unavailable);
}

/// Stops listening; the last text and the final report follow.
#[cfg(not(any(target_os = "macos", target_os = "ios")))]
pub fn stop() {}

#[cfg_attr(not(any(target_os = "macos", target_os = "ios")), allow(dead_code))]
fn heard(kind: i32, text: String) -> Heard {
    match kind {
        0 => Heard::Text(text),
        1 => Heard::Ended,
        2 => Heard::Unavailable,
        3 => Heard::Denied,
        _ => Heard::Failed,
    }
}
