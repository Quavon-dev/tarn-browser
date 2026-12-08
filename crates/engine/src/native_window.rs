// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;

use raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// The window's `NSView` on macOS or `HWND` on Windows, or null when it has none.
pub fn native_window(window: &impl HasWindowHandle) -> *mut c_void {
    match window.window_handle().map(|handle| handle.as_raw()) {
        #[cfg(target_os = "macos")]
        Ok(RawWindowHandle::AppKit(handle)) => handle.ns_view.as_ptr(),
        #[cfg(windows)]
        Ok(RawWindowHandle::Win32(handle)) => handle.hwnd.get() as *mut c_void,
        _ => std::ptr::null_mut(),
    }
}
