// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol, Sel};
use objc2::{ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSResponder, NSView};
use objc2_foundation::{NSRange, NSRect, NSString};
use objc2_web_kit::{WKWebView, WKWebViewConfiguration};

/// WebKit does not report text the page dropped, so an input method counts as composing for no longer
/// than this after its last word: a page must not keep the shell's keys with one.
const COMPOSING: Duration = Duration::from_secs(10);

/// A key press: the window it is for, when it was, and the key.
type Press = (isize, f64, u16);

fn press(event: &NSEvent) -> Press {
    (event.windowNumber(), event.timestamp(), event.keyCode())
}

/// Whether a page in `window` may have a ⌘ chord. WebKit sends the app what its page leaves alone once
/// more, and AppKit then offers it to every window: two pages would hand it to each other for ever.
fn takes_chord(window: isize, press: Press, answered: Option<Press>) -> bool {
    press.0 == window && takes_key(press, answered)
}

fn takes_key(press: Press, answered: Option<Press>) -> bool {
    answered != Some(press)
}

#[derive(Default)]
struct Keys {
    composed: Cell<Option<Instant>>,
    answered: Cell<Option<Press>>,
}

define_class!(
    // SAFETY: the superclass allows subclassing, and each override passes on what the superclass has to know.
    /// A `WKWebView` that knows whether an input method composes in it, for which WebKit has no answer.
    #[unsafe(super(WKWebView))]
    #[thread_kind = MainThreadOnly]
    #[name = "TarnPageView"]
    #[ivars = Keys]
    struct PageView;

    impl PageView {
        #[unsafe(method(setMarkedText:selectedRange:replacementRange:))]
        fn set_marked_text(&self, text: &AnyObject, selected: NSRange, replaced: NSRange) {
            // SAFETY: AppKit passes an NSString or an NSAttributedString, and both have a length.
            let length: usize = unsafe { msg_send![text, length] };
            self.ivars().composed.set((length > 0).then(Instant::now));
            // SAFETY: the superclass's own method with the caller's arguments.
            unsafe { msg_send![super(self), setMarkedText: text, selectedRange: selected, replacementRange: replaced] }
        }

        #[unsafe(method(insertText:replacementRange:))]
        fn insert_text(&self, text: &AnyObject, replaced: NSRange) {
            self.ivars().composed.set(None);
            // Esc is no text, though a view around the page that offers it to an input method can make it arrive as one.
            if text.downcast_ref::<NSString>().is_some_and(|t| t.to_string() == "\u{1b}") {
                return;
            }
            // SAFETY: as above.
            unsafe { msg_send![super(self), insertText: text, replacementRange: replaced] }
        }

        #[unsafe(method(unmarkText))]
        fn unmark_text(&self) {
            self.ivars().composed.set(None);
            // SAFETY: as above.
            unsafe { msg_send![super(self), unmarkText] }
        }

        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &NSEvent) -> bool {
            let (press, answered) = (press(event), &self.ivars().answered);
            let its_own = self.window().is_some_and(|w| takes_chord(w.windowNumber(), press, answered.get()));
            // SAFETY: as above.
            let taken: bool = its_own && unsafe { msg_send![super(self), performKeyEquivalent: event] };
            if taken {
                answered.set(Some(press));
            }
            taken
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            if takes_key(press(event), self.ivars().answered.get()) {
                // SAFETY: as above.
                return unsafe { msg_send![super(self), keyDown: event] };
            }
            // SAFETY: main thread; the next responder is alive while this view is in its chain.
            if let Some(next) = unsafe { self.nextResponder() } {
                next.keyDown(event);
            }
        }

        /// What AppKit makes of a ⌘ chord nothing is bound to, and of ⇧Esc. A view around the page that
        /// accepts it would tell WebKit the key press is dealt with, and the shell would never get it.
        #[unsafe(method(doCommandBySelector:))]
        fn do_command(&self, command: Sel) {
            let shifted = || NSApplication::sharedApplication(self.mtm()).currentEvent().is_some_and(|e| e.modifierFlags().contains(NSEventModifierFlags::Shift));
            if command != sel!(noop:) && !(command == sel!(cancelOperation:) && shifted()) {
                // SAFETY: as above.
                unsafe { msg_send![super(self), doCommandBySelector: command] }
            }
        }

        /// WebKit leaves the menu's Undo and Redo to the window, which a view around the page that
        /// takes them itself keeps them from.
        #[unsafe(method(undo:))]
        fn undo(&self, sender: Option<&AnyObject>) {
            match self.undoManager().filter(|m| m.canUndo()) {
                Some(manager) => manager.undo(),
                None => self.pass_on(sel!(undo:), sender),
            }
        }

        #[unsafe(method(redo:))]
        fn redo(&self, sender: Option<&AnyObject>) {
            match self.undoManager().filter(|m| m.canRedo()) {
                Some(manager) => manager.redo(),
                None => self.pass_on(sel!(redo:), sender),
            }
        }

        #[unsafe(method(validateUserInterfaceItem:))]
        fn validate(&self, item: &AnyObject) -> bool {
            // SAFETY: AppKit passes an item with an action, which every validated item has.
            let action: Option<Sel> = unsafe { msg_send![item, action] };
            let Some(action) = action.filter(|a| [sel!(undo:), sel!(redo:)].contains(a)) else {
                // SAFETY: the superclass's own method with the caller's argument.
                return unsafe { msg_send![super(self), validateUserInterfaceItem: item] };
            };
            let own = self.undoManager().is_some_and(|m| if action == sel!(undo:) { m.canUndo() } else { m.canRedo() });
            own || self.next_answers(action, item)
        }
    }
);

impl PageView {
    fn pass_on(&self, action: Sel, sender: Option<&AnyObject>) {
        // SAFETY: main thread; the next responder is alive while this view is in its chain, and
        // `undo:` and `redo:` take the sender.
        unsafe {
            if let Some(next) = self.nextResponder() {
                next.tryToPerform_with(action, sender);
            }
        }
    }

    /// Whether the first view or window after this one that takes `action` would take it now.
    fn next_answers(&self, action: Sel, item: &AnyObject) -> bool {
        // SAFETY: main thread, along the live responder chain.
        let step = |from: &NSResponder| unsafe { from.nextResponder() };
        let taker = std::iter::successors(step(self), |r| step(r)).find(|r| r.respondsToSelector(action));
        taker.is_some_and(|r| {
            let asks = sel!(validateUserInterfaceItem:);
            // SAFETY: sent only to a responder that has the method, with the item AppKit asked about.
            !r.respondsToSelector(asks) || unsafe { msg_send![&*r, validateUserInterfaceItem: item] }
        })
    }
}

thread_local! {
    static SHELL_GIVES: Cell<bool> = const { Cell::new(false) };
}

/// From now on a new page has the keyboard only once the shell gives it or the user clicks in the page.
pub fn give_keyboard_only_from_shell() {
    SHELL_GIVES.set(true);
    if WKWebView::class().instance_method(sel!(_setShouldSuppressFirstResponderChanges:)).is_none() {
        eprintln!("this macOS lets a page decide when it has the keyboard");
    }
}

/// Whether `view` waits for the keyboard, for a shell that gives it. Refusing it in
/// `becomeFirstResponder` would be too late: AppKit then leaves it with the bare window.
pub(crate) fn leave_keyboard(view: &WKWebView, waits: bool) {
    if SHELL_GIVES.get() && view.respondsToSelector(sel!(_setShouldSuppressFirstResponderChanges:)) {
        // SAFETY: the view answers to this WebKit method, which takes a BOOL.
        let _: () = unsafe { msg_send![view, _setShouldSuppressFirstResponderChanges: waits] };
    }
}

pub(crate) fn new(mtm: MainThreadMarker, config: &WKWebViewConfiguration) -> Retained<WKWebView> {
    let view = PageView::alloc(mtm).set_ivars(Keys::default());
    // SAFETY: the superclass's designated initializer, on the main thread (marker).
    let view: Retained<PageView> = unsafe { msg_send![super(view), initWithFrame: NSRect::ZERO, configuration: config] };
    leave_keyboard(&view, true);
    view.into_super()
}

/// Whether a field of the page `focused` is in has the keyboard: either engine's view has an input
/// context only then.
pub(crate) fn in_field(focused: &NSView) -> bool {
    // SAFETY: a main-thread read of a live view's own property, an object or nil.
    let context: Option<Retained<AnyObject>> = unsafe { msg_send![focused, inputContext] };
    context.is_some()
}

/// Whether an input method has text in `view` that it has yet to commit.
pub(crate) fn composing(view: &NSView) -> bool {
    match view.downcast_ref::<PageView>() {
        Some(view) => view.ivars().composed.get().is_some_and(|at| at.elapsed() < COMPOSING),
        // SAFETY: asked only of a view that has this method of `NSTextInputClient`, without arguments.
        None => view.respondsToSelector(sel!(hasMarkedText)) && unsafe { msg_send![view, hasMarkedText] },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_has_a_key_press_once_and_only_its_own_windows() {
        let (press, mut answered) = ((1, 5., 40), [None; 2]);
        let mut rounds = 0;
        while let Some(page) = (0..2).find(|&page| takes_chord(page as isize + 1, press, answered[page])) {
            answered[page] = Some(press);
            rounds += 1;
            assert!(rounds < 3, "two pages hand it back and forth");
        }
        assert_eq!((rounds, answered), (1, [Some(press), None]));
        for next in [(1, 5.1, 40), (1, 5., 41)] {
            assert!(takes_chord(1, next, answered[0]) && takes_key(next, answered[0]), "the next press, or a held key's repeat, is the page's again");
        }
        assert!(!takes_key(press, answered[0]), "the chord comes back as a key when no menu has it");
        assert!(takes_key(press, None), "a key that was no chord");
        assert!(!takes_chord(2, (1, 5.1, 40), None), "another window's");
    }
}
