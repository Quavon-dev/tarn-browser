// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What `osr` needs from the system: loading Chromium, and the views, keys and scrolls of native
//! pages.

use std::cell::{Cell, RefCell};
use std::ffi::{c_char, c_int};
use std::rc::Rc;

use cef::*;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, msg_send, sel};
use objc2_app_kit::{NSApplication, NSEvent, NSEventMask, NSEventModifierFlags, NSEventPhase, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use super::{OsrEvent, SwipePhase};
use crate::chromium::{runtime, view};
use crate::menu::EventMonitor;

pub(super) use runtime::adopt_app_protocols as prepare_native;

/// Keeps `watch_swipes` running.
pub(super) type Swipes = EventMonitor;

pub(super) type CursorHandle = *mut u8;
/// The `NSEvent` of a key press, or null.
pub(super) type KeyPress = *mut u8;

thread_local! {
    /// Pages' native views to take out of the window as Chromium shuts down.
    static DETACHED: RefCell<Vec<Retained<NSView>>> = RefCell::default();
}

unsafe extern "C" {
    fn sandbox_check(pid: c_int, operation: *const c_char, filter: c_int, ...) -> c_int;
}

/// Whether Chromium's helpers can enter their sandbox: macOS starts none inside another one.
pub(super) fn can_sandbox() -> bool {
    // SAFETY: `sandbox_check` with a null operation and no filter only queries this process.
    unsafe { sandbox_check(std::process::id() as c_int, std::ptr::null(), 0) == 0 }
}

/// A helper that shows pages reports its process id.
pub(super) fn child_app() -> Option<App> {
    Some(HelperApp::new())
}

wrap_app! {
    struct HelperApp;

    impl App {
        fn render_process_handler(&self) -> Option<RenderProcessHandler> {
            Some(runtime::ChildRenderer::new())
        }
    }
}

/// The helpers enter their sandbox themselves (`load`).
pub(super) fn sandbox_info() -> *mut u8 {
    std::ptr::null_mut()
}

/// Chromium's framework and, in a helper, the sandbox it runs in; both end when this is dropped,
/// the framework first.
pub(super) struct Loaded {
    _framework: library_loader::LibraryLoader,
    _sandbox: Option<sandbox::Sandbox>,
}

/// Loads Chromium for the browser process or, with its arguments, for a `helper`, which enters its
/// sandbox before anything of Chromium runs and ends here if it cannot. The result must outlive
/// Chromium.
pub(super) fn load(helper: Option<&args::Args>) -> Option<Loaded> {
    let exe = std::env::current_exe().ok()?;
    // The loader panics on a path that is not there, as for a build outside its bundle.
    if helper.is_none() && !exe.parent().is_some_and(|d| d.join("../Frameworks/Chromium Embedded Framework.framework").exists()) {
        return None;
    }
    let sandbox = helper.map(|args| {
        let mut sandbox = sandbox::Sandbox::new();
        sandbox.initialize(args.as_main_args());
        sandbox
    });
    let framework = library_loader::LibraryLoader::new(&exe, helper.is_some());
    framework.load().then_some(Loaded { _framework: framework, _sandbox: sandbox })
}

/// How a page opens as a child view of `host`. CEF makes a view with a parent `NSView` Alloy style
/// on macOS; Chrome style there needs a window of its own, which Rune cannot place under its
/// overlays.
pub(super) fn child_of(host: &crate::Host, bounds: &Rect) -> WindowInfo {
    let parent = Retained::as_ptr(&host.view).cast_mut().cast();
    WindowInfo { runtime_style: RuntimeStyle::ALLOY, ..Default::default() }.set_as_child(parent, bounds)
}

/// Chromium's work runs in the application's own loop here.
pub(super) fn turn_system_loop() {}

/// Takes a closing page's view out of the shell's window, on a later turn of the main thread; at
/// quit (`closing`), when its run loop no longer turns, in `release_views`.
pub(super) fn detach(host: &BrowserHost, closing: bool) {
    let view = host.window_handle().cast::<NSView>();
    if closing {
        // SAFETY: CEF gives the page's own `NSView`, or null, on the main thread, alive for this
        // call; the retain keeps it until `release_views` removes it, on this thread.
        DETACHED.with_borrow_mut(|d| d.extend(unsafe { Retained::retain(view) }));
        return;
    }
    // SAFETY: CEF gives the page's own `NSView` here, on the main thread, alive for this call;
    // AppKit keeps it until the selector, which takes nothing, has run.
    unsafe {
        if let Some(view) = view.as_ref() {
            let none: Option<&AnyObject> = None;
            let _: () = msg_send![view, performSelectorOnMainThread: sel!(removeFromSuperview), withObject: none, waitUntilDone: false];
        }
    }
}

/// Takes the views of `detach` out at quit. A page ends once its view is freed, which waits for the
/// pool the run loop would drain.
pub(super) fn release_views() {
    objc2::rc::autoreleasepool(|_| {
        for view in DETACHED.with_borrow_mut(std::mem::take) {
            view.removeFromSuperview();
        }
    });
}

/// Whether the window of `host`'s DevTools has the keyboard.
pub(super) fn has_keyboard(host: &BrowserHost) -> bool {
    let view = host.window_handle().cast::<NSView>();
    // SAFETY: CEF gives DevTools' own `NSView`, or null, on the main thread; it lives while its
    // browser is listed, which ends in `on_before_close`.
    unsafe { view.as_ref() }.and_then(|v| v.window()).is_some_and(|w| w.isKeyWindow())
}

/// Puts the window of `host`'s DevTools along the other side of its screen (`view_policy::other_side`).
pub(super) fn change_side(host: &BrowserHost) {
    let view = host.window_handle().cast::<NSView>();
    // SAFETY: as in `has_keyboard`.
    let Some(window) = unsafe { view.as_ref() }.and_then(|v| v.window()) else { return };
    let Some(screen) = window.screen().map(|s| s.visibleFrame()) else { return };
    let (x, width) = crate::view_policy::other_side(screen.origin.x, screen.size.width, window.frame().origin.x);
    window.setFrame_display(NSRect::new(NSPoint::new(x, screen.origin.y), NSSize::new(width, screen.size.height)), true);
}

/// Whether `focused`, the view with the keyboard, is in the page of `host`.
pub(super) fn holds(host: &BrowserHost, focused: &NSView) -> bool {
    // SAFETY: as in `has_keyboard`, for the view of a page.
    unsafe { host.window_handle().cast::<NSView>().as_ref() }.is_some_and(|page| focused.isDescendantOf(page))
}

/// Whether a field of the page of `host` has the keyboard.
pub(super) fn in_field(host: &BrowserHost) -> bool {
    // SAFETY: as in `holds`.
    let window = unsafe { host.window_handle().cast::<NSView>().as_ref() }.and_then(|page| page.window());
    let focused = window.and_then(|w| w.firstResponder()).and_then(|r| r.downcast::<NSView>().ok());
    focused.is_some_and(|view| holds(host, &view) && crate::page_view::in_field(&view))
}

/// Gives the shell the key press CEF handed `Keys`; true when the shell took it.
pub(super) fn key_to_shell(os_event: KeyPress) -> bool {
    // SAFETY: CEF passes the NSEvent of this key press, or null.
    unsafe { os_event.cast::<NSEvent>().as_ref() }.is_some_and(to_shell)
}

/// Gives the shell the key press behind the Chrome command being run, if one is.
pub(super) fn command_to_shell() {
    if let Some(event) = MainThreadMarker::new().filter(|_| runtime::in_send_event()).and_then(|mtm| NSApplication::sharedApplication(mtm).currentEvent()) {
        to_shell(&event);
    }
}

/// Runs the shell's shortcut for a key press in a native page: a menu bar item's (every command
/// has one), or, for keys the shell handles without a menu item (⌘ and ⌃ with a digit), the
/// shell's own view gets the key press. True when the shell took it.
fn to_shell(event: &NSEvent) -> bool {
    let Some(mtm) = MainThreadMarker::new() else { return false };
    view::once_per_key_press(event, || {
        // AppKit offers a key press without ⌘ to the menu bar before the page, so only one with
        // ⌘, which Chromium takes first, is offered again.
        let app = NSApplication::sharedApplication(mtm);
        if event.modifierFlags().contains(NSEventModifierFlags::Command) && app.mainMenu().is_some_and(|m| m.performKeyEquivalent(event)) {
            return true;
        }
        let digit = event.charactersIgnoringModifiers().is_some_and(|c| c.to_string().chars().next().is_some_and(|c| c.is_ascii_digit() && c != '0'));
        let Some(view) = digit.then(|| event.window(mtm).and_then(|w| w.contentView())).flatten() else { return false };
        view.keyDown(event);
        true
    })
}

/// Reports the user's two-finger scrolls over the page in `host`, without the glide after them; the
/// page gets every event as before.
pub(super) fn watch_swipes(host: &crate::Host, sink: Rc<dyn Fn(OsrEvent)>) -> Option<Swipes> {
    let page = host.view.clone();
    let ours = Cell::new(false);
    let over = move |e: &NSEvent| {
        let Some(content) = page.window().filter(|w| w.windowNumber() == e.windowNumber()).and_then(|w| w.contentView()) else { return false };
        // SAFETY: a main-thread read of the live content view's superview, kept for this call only.
        let Some(frame) = (unsafe { content.superview() }) else { return false };
        content.hitTest(frame.convertPoint_fromView(e.locationInWindow(), None)).is_some_and(|v: Retained<NSView>| v.isDescendantOf(&page))
    };
    EventMonitor::watching(NSEventMask::ScrollWheel, move |e| {
        let phase = e.phase();
        if phase.contains(NSEventPhase::Began) {
            ours.set(over(e));
        }
        // The glide after the fingers lift has no phase of its own.
        if !ours.get() || phase.is_empty() {
            return;
        }
        let at = if phase.contains(NSEventPhase::Began) {
            SwipePhase::Started
        } else if phase.intersects(NSEventPhase::Ended | NSEventPhase::Cancelled) {
            SwipePhase::Ended
        } else {
            SwipePhase::Moved
        };
        ours.set(at != SwipePhase::Ended);
        sink(OsrEvent::Swipe(at, e.scrollingDeltaX() as f32, e.scrollingDeltaY() as f32));
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn chromium_cannot_start_inside_another_sandbox() {
        const INSIDE: &str = "TARN_TEST_INSIDE_SANDBOX";
        if std::env::var_os(INSIDE).is_some() {
            assert!(!super::can_sandbox());
        } else {
            let mut inside = std::process::Command::new("/usr/bin/sandbox-exec");
            inside.args(["-p", "(version 1)(allow default)"]).arg(std::env::current_exe().unwrap());
            inside.args(["--exact", "osr::platform::tests::chromium_cannot_start_inside_another_sandbox"]).env(INSIDE, "1");
            // macOS nests no sandbox either, so where this test runs in one, the inner one fails.
            assert_eq!(inside.status().unwrap().success(), super::can_sandbox());
        }
    }
}
