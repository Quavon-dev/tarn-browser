// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What `osr` needs from Linux and Windows, where Chromium is linked in and every page is drawn
//! offscreen: the shell has the keyboard and hands pages their keys.

use cef::*;

#[cfg(windows)]
pub(super) type CursorHandle = *mut sys::HICON__;
#[cfg(windows)]
pub(super) type KeyPress<'a> = Option<&'a mut sys::tagMSG>;
#[cfg(target_os = "linux")]
pub(super) type CursorHandle = std::ffi::c_ulong;
#[cfg(target_os = "linux")]
pub(super) type KeyPress<'a> = Option<&'a mut sys::_XEvent>;

/// Only macOS shows pages as Chromium's own views.
pub(super) fn prepare_native() -> bool {
    false
}

pub(super) struct Loaded;

pub(super) fn load(_helper: Option<&args::Args>) -> Option<Loaded> {
    Some(Loaded)
}

/// Whether Chromium's children get their sandbox: they have it from CEF's launcher, which must
/// have started this process.
#[cfg(windows)]
pub(super) fn can_sandbox() -> bool {
    !sandbox_info().is_null()
}

#[cfg(windows)]
pub(super) use crate::chromium::runtime::sandbox_info;

/// None reports its process id: seen on Linux, Chromium itself ends the process of a closed page.
pub(super) fn child_app() -> Option<App> {
    Some(ChildApp::new())
}

wrap_app! {
    struct ChildApp;

    impl App {
        fn on_register_custom_schemes(&self, registrar: Option<&mut SchemeRegistrar>) {
            crate::chromium::tarn::declare_scheme(registrar);
        }
    }
}

#[cfg(target_os = "linux")]
pub(super) fn sandbox_info() -> *mut u8 {
    std::ptr::null_mut()
}

/// Whether Chromium's children can enter their sandbox: a process of this user may make a user
/// namespace and has full rights in it, which some distributions and containers refuse.
#[cfg(target_os = "linux")]
pub(super) fn can_sandbox() -> bool {
    use std::ffi::c_int;
    const NEW_USER: c_int = 0x1000_0000;
    const NEW_PID: c_int = 0x2000_0000;
    const NEW_NET: c_int = 0x4000_0000;
    unsafe extern "C" {
        fn fork() -> c_int;
        fn unshare(flags: c_int) -> c_int;
        fn waitpid(pid: c_int, status: *mut c_int, options: c_int) -> c_int;
        fn _exit(status: c_int) -> !;
    }
    // SAFETY: the child of this threaded process only makes system calls and ends without running
    // anything of the parent's; `status` outlives the wait for it.
    unsafe {
        let child = fork();
        if child == 0 {
            _exit(c_int::from(unshare(NEW_USER) != 0 || unshare(NEW_PID | NEW_NET) != 0));
        }
        let mut status = -1;
        child > 0 && waitpid(child, &raw mut status, 0) == child && status == 0
    }
}

/// Hands Chromium what waits in GLib's loop, such as the clipboard's answer to a paste, which its
/// pump leaves to the shell; bounded so a busy source cannot hold a frame.
pub(super) fn turn_system_loop() {
    #[cfg(target_os = "linux")]
    {
        use std::ffi::{c_int, c_void};
        #[link(name = "glib-2.0")]
        unsafe extern "C" {
            fn g_main_context_iteration(context: *mut c_void, may_block: c_int) -> c_int;
        }
        // SAFETY: null is the default context, which this thread, the one Chromium started on, turns
        // without blocking.
        (0..32).take_while(|_| unsafe { g_main_context_iteration(std::ptr::null_mut(), 0) } != 0).count();
    }
}

pub(super) fn detach(_host: &BrowserHost, _closing: bool) {}

pub(super) fn release_views() {}

/// DevTools has a window of its own, whose keys Chromium handles.
pub(super) fn has_keyboard(_host: &BrowserHost) -> bool {
    false
}

pub(super) fn command_to_shell() {}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    #[test]
    fn chromium_starts_only_where_its_children_can_enter_their_sandbox() {
        let entered = std::process::Command::new("unshare").args(["--user", "--pid", "--net", "true"]).stderr(std::process::Stdio::null()).status();
        assert_eq!(super::can_sandbox(), entered.unwrap().success());
    }
}
