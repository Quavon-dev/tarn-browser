// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The owner check before a certificate is trusted: Windows Hello over Tarn's window.

use std::sync::atomic::{AtomicBool, Ordering};

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Security::Credentials::UI::{UserConsentVerificationResult, UserConsentVerifier};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::IUserConsentVerifierInterop;
use windows::core::{HSTRING, Interface, factory};

/// One prompt at a time, so repeated clicks cannot stack prompts for the user to approve.
static PROMPTING: AtomicBool = AtomicBool::new(false);

/// Asks the PC's owner to confirm with Windows Hello (face, fingerprint or PIN); `done` runs with
/// the answer, on any thread. Without Windows Hello set up the answer is no. `reason`
/// completes "Tarn is trying to …". Called on the UI thread that owns `window`, which the prompt sits over.
pub fn confirm_owner(window: &impl HasWindowHandle, reason: &str, done: impl FnOnce(bool) + Send + 'static) {
    if PROMPTING.swap(true, Ordering::SeqCst) {
        done(false);
        return;
    }
    let message = HSTRING::from(format!("Tarn is trying to {reason}."));
    let Some(answer) = hwnd(window).and_then(|window| request(UserConsentVerifier::RequestVerificationAsync, window, &message).ok()) else {
        PROMPTING.store(false, Ordering::SeqCst);
        done(false);
        return;
    };
    let done = std::sync::Arc::new(std::sync::Mutex::new(Some(done)));
    let (waiter, prompt) = (done.clone(), answer.clone());
    // The prompt is modal over the window, so its answer is waited for off the UI thread.
    let waiting = std::thread::Builder::new().spawn(move || {
        let verified = answer.get().is_ok_and(|result| result == UserConsentVerificationResult::Verified);
        finish(&waiter, verified);
    });
    if waiting.is_err() {
        let _ = prompt.Cancel();
        finish(&done, false);
    }
}

fn finish(done: &std::sync::Mutex<Option<impl FnOnce(bool)>>, verified: bool) {
    PROMPTING.store(false, Ordering::SeqCst);
    if let Some(done) = done.lock().ok().and_then(|mut d| d.take()) {
        done(verified);
    }
}

fn hwnd(window: &impl HasWindowHandle) -> Option<HWND> {
    let RawWindowHandle::Win32(handle) = window.window_handle().ok()?.as_raw() else { return None };
    Some(HWND(handle.hwnd.get() as *mut _))
}

/// `like` only names the operation type, which `windows` does not export.
fn request<T: Interface>(_like: fn(&HSTRING) -> windows::core::Result<T>, window: HWND, message: &HSTRING) -> windows::core::Result<T> {
    let interop = factory::<UserConsentVerifier, IUserConsentVerifierInterop>()?;
    // SAFETY: `window` is a live top-level window of this thread.
    unsafe { interop.RequestVerificationForWindowAsync(window, message) }
}
