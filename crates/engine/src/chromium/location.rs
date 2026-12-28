// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Location for Chromium pages, given out only by Tarn's own prompt. Chromium keeps a yes as a
//! content setting of the site; Tarn keeps its own answers, so that setting goes when the page that
//! got it is left, and one a crash left behind goes before Chromium starts (`runtime`).

use std::cell::RefCell;

use cef::*;

struct Given {
    page: u64,
    context: RequestContext,
    /// The asking origin and the page's.
    site: (String, String),
}

thread_local! {
    static GIVEN: RefCell<Vec<Given>> = const { RefCell::new(Vec::new()) };
}

/// Whether Chromium asks for the location and nothing else. Never on Linux, where its only source is
/// Google's service, which stays off; it ends the browser when a yes finds none.
pub(crate) fn asked(permissions: u32) -> bool {
    !cfg!(target_os = "linux") && permissions == sys::cef_permission_request_types_t::CEF_PERMISSION_TYPE_GEOLOCATION as u32
}

/// Passes the user's answer on; a no is dismissed, since a denial would be kept by Chromium.
pub(crate) fn answer(page: u64, browser: Option<&Browser>, site: (String, String), allowed: bool, callback: &PermissionPromptCallback) {
    let context = browser.and_then(|b| b.host()).and_then(|h| h.request_context()).filter(|_| allowed);
    let Some(context) = context else { return callback.cont(PermissionRequestResult::DISMISS) };
    GIVEN.with_borrow_mut(|g| g.push(Given { page, context, site }));
    callback.cont(PermissionRequestResult::ACCEPT);
}

fn take_back(left: impl Fn(&Given) -> bool) {
    let (gone, kept): (Vec<Given>, Vec<Given>) = GIVEN.take().into_iter().partition(left);
    // Another open page of the same profile may have been given the same site's location.
    let held = |g: &Given| kept.iter().any(|k| k.site == g.site && k.context.is_same(Some(&mut g.context.clone())) == 1);
    for given in gone.iter().filter(|g| !held(g)) {
        let (origin, top) = (CefString::from(given.site.0.as_str()), CefString::from(given.site.1.as_str()));
        given.context.set_content_setting(Some(&origin), Some(&top), ContentSettingTypes::GEOLOCATION, ContentSettingValues::DEFAULT);
    }
    GIVEN.with_borrow_mut(|g| g.extend(kept));
}

/// The page was left or closed: its site asks again.
pub(crate) fn left(page: u64) {
    take_back(|g| g.page == page);
}

/// Every site asks again, as after the user changed a permission.
pub fn forget_locations() {
    take_back(|_| true);
}
