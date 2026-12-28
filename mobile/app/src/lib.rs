// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

pub mod data;
#[cfg(target_os = "ios")]
mod host;
pub mod platform;
pub mod theme;
pub mod ui;

use mobile_core::{device, events, extensions, filters, mini_window, scripts, shell, themes};
pub use ui::App;

use nsh_core::prelude::*;

#[native_module("tarn-mobile/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
    registry.assets(assets!());
}

#[cfg(target_os = "ios")]
#[native_components(ios)]
fn components(components: &nsh_platform_ios::Components) {
    host::register(components);
}
