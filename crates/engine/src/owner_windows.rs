// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The owner check before a certificate is trusted: Windows Hello over Tarn's window, or the
//! Windows password where Windows Hello is missing (Windows 10), not set up or turned off.

use std::sync::atomic::{AtomicBool, Ordering};

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Security::Credentials::UI::{UserConsentVerificationResult, UserConsentVerifier};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::IUserConsentVerifierInterop;
use windows::core::{HSTRING, Interface, factory};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::Security::Credentials::{
    CREDUI_INFOW, CREDUI_MAX_DOMAIN_TARGET_LENGTH, CREDUI_MAX_USERNAME_LENGTH, CREDUIWIN_ENUMERATE_CURRENT_USER, CredUIPromptForWindowsCredentialsW,
    CredUnPackAuthenticationBufferW,
};
use windows_sys::Win32::Security::{LOGON32_LOGON_INTERACTIVE, LOGON32_PROVIDER_DEFAULT, LogonUserW};
use windows_sys::Win32::System::Com::CoTaskMemFree;

use crate::host_windows::{current_user_sid, token_user_sid, wide};

/// One prompt at a time, so repeated clicks cannot stack prompts for the user to approve.
static PROMPTING: AtomicBool = AtomicBool::new(false);

/// CredUI's own limit for a password, plus its terminating NUL.
const PASSWORD_CHARS: usize = 257;

/// `.` as LogonUserW's domain: an account of this PC.
const LOCAL_MACHINE: [u16; 2] = [b'.' as u16, 0];

/// Asks the PC's owner to confirm with Windows Hello (face, fingerprint or PIN), or with their
/// Windows password where Windows Hello is unavailable; `done` runs with the answer, on any thread.
/// `reason` completes "Tarn is trying to …". Called on the UI thread that owns `window`, which the
/// prompt sits over.
pub fn confirm_owner(window: &impl HasWindowHandle, reason: &str, done: impl FnOnce(bool) + Send + 'static) {
    confirm_over(hwnd(window), reason, done);
}

/// As `confirm_owner`, over the window of Tarn's that the user works in, for a shell without a
/// handle to it; without one the answer is no.
pub fn confirm_owner_in_front(reason: &str, done: impl FnOnce(bool) + Send + 'static) {
    confirm_over(crate::host_windows::own_foreground_window(), reason, done);
}

fn confirm_over(window: Option<HWND>, reason: &str, done: impl FnOnce(bool) + Send + 'static) {
    if PROMPTING.swap(true, Ordering::SeqCst) {
        done(false);
        return;
    }
    let Some(window) = window else {
        PROMPTING.store(false, Ordering::SeqCst);
        done(false);
        return;
    };
    let message = format!("Tarn is trying to {reason}.");
    let hello = request(UserConsentVerifier::RequestVerificationAsync, window, &HSTRING::from(&message)).ok();
    let done = std::sync::Arc::new(std::sync::Mutex::new(Some(done)));
    let (waiter, prompt, owner) = (done.clone(), hello.clone(), window.0 as isize);
    // Both prompts are modal over the window, so they are answered off the UI thread.
    let waiting = std::thread::Builder::new().spawn(move || {
        let verified = match hello.map(|answer| answer.get()) {
            Some(Ok(UserConsentVerificationResult::Verified)) => true,
            None
            | Some(Ok(
                UserConsentVerificationResult::DeviceNotPresent
                | UserConsentVerificationResult::NotConfiguredForUser
                | UserConsentVerificationResult::DisabledByPolicy,
            )) => password_confirms(owner as *mut _, &message),
            Some(_) => false,
        };
        finish(&waiter, verified);
    });
    if waiting.is_err() {
        if let Some(prompt) = prompt {
            let _ = prompt.Cancel();
        }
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

/// Windows' credential prompt for the signed-in user over `owner`; true only when Windows accepts
/// the password typed and it belongs to the user Tarn runs as.
fn password_confirms(owner: *mut core::ffi::c_void, message: &str) -> bool {
    let (text, caption) = (wide(&format!("{message} Enter your Windows password to allow it.")), wide("Tarn"));
    let info = CREDUI_INFOW {
        cbSize: size_of::<CREDUI_INFOW>() as u32,
        hwndParent: owner,
        pszMessageText: text.as_ptr(),
        pszCaptionText: caption.as_ptr(),
        hbmBanner: std::ptr::null_mut(),
    };
    let (mut package, mut packed, mut packed_len) = (0u32, std::ptr::null_mut(), 0u32);
    // SAFETY: `info` and its strings outlive the call; with no save checkbox `pfsave` may be null; on
    // success `packed` is a CoTaskMem buffer of `packed_len` bytes, wiped and freed below.
    let asked = unsafe {
        CredUIPromptForWindowsCredentialsW(
            &info,
            0,
            &mut package,
            std::ptr::null(),
            0,
            &mut packed,
            &mut packed_len,
            std::ptr::null_mut(),
            CREDUIWIN_ENUMERATE_CURRENT_USER,
        )
    };
    if asked != 0 || packed.is_null() {
        return false;
    }
    let mut name = [0u16; CREDUI_MAX_USERNAME_LENGTH as usize + 1];
    let mut domain = [0u16; CREDUI_MAX_DOMAIN_TARGET_LENGTH as usize + 1];
    let mut password = [0u16; PASSWORD_CHARS];
    let (mut name_len, mut domain_len, mut password_len) = (name.len() as u32, domain.len() as u32, password.len() as u32);
    // SAFETY: `packed` holds `packed_len` bytes from the prompt; each buffer is writable for the
    // length in characters passed beside it.
    let unpacked = unsafe {
        CredUnPackAuthenticationBufferW(
            0,
            packed,
            packed_len,
            name.as_mut_ptr(),
            &mut name_len,
            domain.as_mut_ptr(),
            &mut domain_len,
            password.as_mut_ptr(),
            &mut password_len,
        )
    } != 0;
    wipe(packed.cast::<u8>(), packed_len as usize);
    // SAFETY: frees the buffer the prompt allocated, wiped above.
    unsafe { CoTaskMemFree(packed) };
    // An empty password would let anyone at an account without one through.
    let verified = unpacked && password[0] != 0 && logs_on_as_this_user(&name, &domain, &password);
    wipe(password.as_mut_ptr(), password.len());
    verified
}

fn logs_on_as_this_user(name: &[u16], domain: &[u16], password: &[u16]) -> bool {
    let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
    let mut user = name[..end].to_vec();
    let domain: Option<Vec<u16>> = if domain[0] != 0 {
        Some(domain.to_vec())
    } else if let Some(slash) = user.iter().position(|&c| c == u16::from(b'\\')) {
        let domain = user[..slash].iter().copied().chain(Some(0)).collect();
        user = user[slash + 1..].to_vec();
        Some(domain)
    } else if user.contains(&u16::from(b'@')) {
        None
    } else {
        Some(LOCAL_MACHINE.to_vec())
    };
    user.push(0);
    let mut token: HANDLE = std::ptr::null_mut();
    // SAFETY: the strings are NUL-terminated; on success `token` is closed below.
    if unsafe {
        LogonUserW(
            user.as_ptr(),
            domain.as_ref().map_or(std::ptr::null(), |d| d.as_ptr()),
            password.as_ptr(),
            LOGON32_LOGON_INTERACTIVE,
            LOGON32_PROVIDER_DEFAULT,
            &mut token,
        )
    } == 0
    {
        return false;
    }
    let same = matches!((token_user_sid(token), current_user_sid()), (Ok(signed_in), Ok(me)) if signed_in == me);
    // SAFETY: closes the token LogonUserW opened.
    unsafe { CloseHandle(token) };
    same
}

/// Overwrites `len` values at `at` with zeros so the password does not linger in memory.
fn wipe<T: Default>(at: *mut T, len: usize) {
    for i in 0..len {
        // SAFETY: the caller passes a buffer writable for `len` values; volatile keeps the writes.
        unsafe { at.add(i).write_volatile(T::default()) };
    }
}
