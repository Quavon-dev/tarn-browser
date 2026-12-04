// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An install's own page on Windows (`tarn_ext::PageKind`): a Chromium view of the profile's
//! store that loads only the install's `tarn-extension://` origin. The background page stays
//! hidden; the popup is placed under the toolbar button until it is closed.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use shield::ShieldLevel;
use url::Url;

use crate::tarn_ext::{PageSpec, SCHEME};
use crate::{DataStore, Event, Host};

const POPUP_SIZE: (f64, f64) = (360.0, 480.0);
/// A toolbar button's height: the popup starts this far below the click, so it never covers the button.
const BUTTON_HEIGHT: f64 = 28.0;

thread_local! {
    static SHOWN: RefCell<Option<Rc<dyn Fn()>>> = const { RefCell::new(None) };
}

/// Closes the open popup, as a click outside a transient popover does on macOS.
pub fn dismiss_popup() {
    if let Some(closed) = SHOWN.take() {
        closed();
    }
}

pub struct ExtensionPage {
    view: Rc<crate::chromium::WebView>,
    origin: String,
    closed: Rc<dyn Fn()>,
    /// Where the open popup points (`show_popup`'s `x, y`); `None` while it is hidden or docked.
    anchor: Rc<Cell<Option<(f64, f64)>>>,
}

impl ExtensionPage {
    /// `closed` runs when the popup is closed. A Lockdown `level` makes no page.
    pub fn new(host: &Host, data: &DataStore, level: ShieldLevel, spec: PageSpec, sink: Rc<dyn Fn(Event)>, closed: Rc<dyn Fn()>) -> Option<Self> {
        if level == ShieldLevel::Lockdown {
            return None;
        }
        let origin = spec.origin.clone();
        let inspectable = spec.inspectable;
        let anchor = Rc::new(Cell::new(None));
        let fit = Rc::new(RefCell::new(Weak::<crate::chromium::WebView>::new()));
        let (fits, pointed) = (fit.clone(), anchor.clone());
        let sink: Rc<dyn Fn(Event)> = Rc::new(move |event| {
            if matches!(event, Event::Finished { .. })
                && pointed.get().is_some()
                && let Some(view) = fits.borrow().upgrade()
            {
                fit_popup(&view, &pointed);
            }
            sink(event);
        });
        let view = Rc::new(crate::chromium::WebView::for_store(host, data, false, true, inspectable, sink));
        *fit.borrow_mut() = Rc::downgrade(&view);
        view.set_extension_page(spec);
        view.set_visible(false);
        Some(ExtensionPage { view, origin, closed, anchor })
    }

    pub fn load(&self, url: &Url) {
        if url.scheme() == SCHEME && url.host_str() == Some(self.origin.as_str()) {
            self.view.load(url);
        }
    }

    pub fn post(&self, json: &str) {
        self.view.post_to_page(json);
    }

    /// Shows the page below a click at `x, y` (shell points, origin top-left) on a toolbar button,
    /// its right edge at `x`, or its left edge when the window has no room for it left of `x`, as
    /// for a button in the sidebar.
    pub fn show_popup(&self, _host: &Host, x: f64, y: f64) {
        self.forget();
        dismiss_popup();
        self.anchor.set(Some((x, y)));
        place(&self.view, (x, y), POPUP_SIZE);
        self.view.set_visible(true);
        self.view.raise();
        self.view.focus();
        SHOWN.set(Some(self.closed.clone()));
    }

    /// Shows the page at `frame` (shell points, origin top-left) of the window it was made for,
    /// as a side panel beside the page; `None` hides it.
    pub fn dock(&self, _host: &Host, frame: Option<(f64, f64, f64, f64)>) {
        self.anchor.set(None);
        let Some((x, y, width, height)) = frame else { return self.view.set_visible(false) };
        self.view.set_frame(x, y, width, height);
        self.view.set_visible(true);
    }

    fn forget(&self) {
        SHOWN.with_borrow_mut(|shown| {
            if shown.as_ref().is_some_and(|closed| Rc::ptr_eq(closed, &self.closed)) {
                *shown = None;
            }
        });
    }

    pub fn close_popup(&self) {
        self.anchor.set(None);
        self.view.set_visible(false);
        self.forget();
        (self.closed)();
    }
}

/// Puts the popup below `x, y`, its right edge there, or its left edge when the window has no room
/// for it left of `x`.
fn place(view: &crate::chromium::WebView, (x, y): (f64, f64), (width, height): (f64, f64)) {
    let left = if x >= width { x - width } else { x };
    view.set_frame(left, y + BUTTON_HEIGHT, width, height);
}

/// Sizes an open popup to its page, now and again once the page's own script has drawn it.
fn fit_popup(view: &Rc<crate::chromium::WebView>, anchor: &Rc<Cell<Option<(f64, f64)>>>) {
    for delay in [0, 300] {
        let (view, anchor) = (Rc::downgrade(view), anchor.clone());
        crate::chromium::runtime::after(std::time::Duration::from_millis(delay), move || {
            let Some(measured) = view.upgrade() else { return };
            let placed = Rc::downgrade(&measured);
            let anchor = anchor.clone();
            measured.popup_size(move |size| {
                if let (Some(size), Some(at), Some(view)) = (size, anchor.get(), placed.upgrade()) {
                    place(&view, at, size);
                }
            });
        });
    }
}

impl Drop for ExtensionPage {
    fn drop(&mut self) {
        self.forget();
    }
}
