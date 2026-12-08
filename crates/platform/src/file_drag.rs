// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Dragging a file out of a Tarn window to Finder, Explorer or another app. The drag only copies:
//! the file stays where it is.

use std::ffi::c_void;
use std::path::Path;

/// Starts dragging the file at `path` from the window `native_window` (an `NSView` on macOS, an
/// `HWND` on Windows) while a mouse button is down, and returns whether a drag started. Call it
/// from the mouse event that moves the pointer away from the row; the system then runs the drag
/// and the window sees no mouse-up for it.
#[cfg(target_os = "macos")]
pub fn drag_file(native_window: *mut c_void, path: &Path) -> bool {
    mac::drag_file(native_window, path)
}

/// Windows has no drag source yet: `docs/port-backlog.md` lists the OLE drag it needs.
#[cfg(windows)]
pub fn drag_file(_native_window: *mut c_void, _path: &Path) -> bool {
    false
}

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::c_void;
    use std::path::Path;

    use objc2::rc::{Allocated, Retained};
    use objc2::runtime::{AnyClass, AnyObject, NSObjectProtocol};
    use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
    use objc2_foundation::{NSArray, NSObject, NSPoint, NSRect, NSSize, NSString};

    const COPY: usize = 1;
    /// `NSDraggingContextOutsideApplication`.
    const OUTSIDE_APPLICATION: isize = 0;
    const ICON: f64 = 32.;

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "TarnFileDragSource"]
        struct Source;

        unsafe impl NSObjectProtocol for Source {}

        impl Source {
            /// What the drag may do: copy into another app, and nothing over Tarn's own windows.
            #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
            fn operations(&self, _session: &AnyObject, context: isize) -> usize {
                if context == OUTSIDE_APPLICATION { COPY } else { 0 }
            }
        }
    );

    thread_local! {
        /// The drag session does not keep its source alive.
        static SOURCE: Retained<Source> = {
            let mtm = MainThreadMarker::new().expect("the drag source is made on the main thread");
            // SAFETY: NSObject's designated initializer on a freshly allocated instance.
            unsafe { msg_send![super(Source::alloc(mtm).set_ivars(())), init] }
        };
    }

    pub fn drag_file(native_window: *mut c_void, path: &Path) -> bool {
        let (Some(_), Some(path)) = (MainThreadMarker::new(), path.to_str()) else { return false };
        // SAFETY: `native_window` is the `NSView` of a live window, which the caller got from the
        // window's handle while handling its mouse event on this thread.
        let Some(view) = (unsafe { (native_window as *const AnyObject).as_ref() }) else { return false };
        let (Some(application), Some(url_class), Some(item_class), Some(workspace_class)) =
            (AnyClass::get(c"NSApplication"), AnyClass::get(c"NSURL"), AnyClass::get(c"NSDraggingItem"), AnyClass::get(c"NSWorkspace"))
        else {
            return false;
        };
        let name = NSString::from_str(path);
        // SAFETY: class methods and getters with the signatures AppKit and Foundation declare; the
        // event is the mouse event being handled, so it is a mouse event that started the drag.
        unsafe {
            let application: Retained<AnyObject> = msg_send![application, sharedApplication];
            let Some(event): Option<Retained<AnyObject>> = msg_send![&application, currentEvent] else { return false };
            let url: Retained<AnyObject> = msg_send![url_class, fileURLWithPath: &*name];
            let allocated: Allocated<AnyObject> = msg_send![item_class, alloc];
            let Some(item): Option<Retained<AnyObject>> = msg_send![allocated, initWithPasteboardWriter: &*url] else { return false };
            let workspace: Retained<AnyObject> = msg_send![workspace_class, sharedWorkspace];
            let icon: Retained<AnyObject> = msg_send![&workspace, iconForFile: &*name];
            let window_point: NSPoint = msg_send![&event, locationInWindow];
            let none: Option<&AnyObject> = None;
            let at: NSPoint = msg_send![view, convertPoint: window_point, fromView: none];
            let frame = NSRect::new(NSPoint::new(at.x - ICON / 2., at.y - ICON / 2.), NSSize::new(ICON, ICON));
            let _: () = msg_send![&item, setDraggingFrame: frame, contents: &*icon];
            let items = NSArray::from_slice(&[&*item]);
            let session: Option<Retained<AnyObject>> =
                SOURCE.with(|source| msg_send![view, beginDraggingSessionWithItems: &*items, event: &*event, source: &**source]);
            session.is_some()
        }
    }
}
