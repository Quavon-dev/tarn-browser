// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Outside macOS Chromium's cookie jar is each profile's own; there is no WebKit store to bridge.

#[cfg(windows)]
use std::cell::Cell;
#[cfg(windows)]
use std::rc::Rc;

use cef::{Callback, ReturnValue};
#[cfg(windows)]
use url::Url;

#[cfg(windows)]
pub(crate) fn hold_for(_url: &str) -> Option<String> {
    None
}

pub(crate) fn hold(_site: &str, _callback: Option<&mut Callback>) -> ReturnValue {
    ReturnValue::CONTINUE
}

#[cfg(windows)]
pub(crate) fn bridge_navigation(_url: &Url, _tab: u64) {}

#[cfg(windows)]
pub(crate) fn changed_in_chromium() {}

#[cfg(windows)]
pub(crate) fn finish() -> Rc<Cell<bool>> {
    Rc::new(Cell::new(true))
}
