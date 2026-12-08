// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

pub mod capture;
pub mod cert;
pub mod data;
pub mod devtools;
pub mod events;
pub mod extensions;
pub mod features;
pub mod filters;
pub mod link_peek;
pub mod media;
pub mod mini_window;
pub mod platform;
pub mod scripts;
pub mod shell;
pub mod snippets;
pub mod tab_actions;
pub mod theme;
pub mod themes;
pub mod translate;
pub mod ui;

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
    tarn_mobile_ios::register(components);
}
