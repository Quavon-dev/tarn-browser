// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

pub mod agent_scripts;
pub mod agent_socket;
pub mod cert;
#[cfg(unix)]
pub mod chromium_owner;
pub mod content_rules;
pub mod cookies;
pub mod downloads;
pub mod events;
pub mod favicon;
#[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "foundation-models"))]
pub mod foundation_models;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub mod handover;
pub mod lifecycle;
pub mod listen;
pub mod logins;
pub mod nav_policy;
pub mod page_edge;
pub mod page_scripts;
pub mod page_tree;
#[cfg(target_os = "macos")]
pub mod passwords;
pub mod qr;
pub mod reader;
pub mod request_filter;
pub mod startup;
pub mod still;
pub mod tarn_ext;
pub mod translation;
#[cfg(target_os = "linux")]
pub mod trim;
pub mod view_policy;
pub mod windows_shortcuts;

#[cfg(target_os = "macos")]
mod biometrics;
#[cfg(target_os = "macos")]
pub use biometrics::confirm_owner;

#[cfg(windows)]
mod owner_windows;
#[cfg(windows)]
pub use owner_windows::{confirm_owner, confirm_owner_in_front};
#[cfg(any(windows, feature = "chromium"))]
pub mod chromium;
#[cfg(all(target_os = "linux", not(feature = "chromium")))]
#[path = "chromium_none.rs"]
pub mod chromium;
#[cfg(target_os = "macos")]
#[cfg_attr(not(feature = "chromium"), allow(dead_code))]
mod cookies_webkit;
#[cfg(target_os = "macos")]
mod data_store;
#[cfg(target_os = "macos")]
mod delegates;
#[cfg(target_os = "macos")]
pub mod extensions;
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
mod load_gate;
#[cfg(any(windows, feature = "chromium"))]
pub mod osr;
#[cfg(all(target_os = "linux", not(feature = "chromium")))]
#[path = "osr_none.rs"]
pub mod osr;
#[cfg(target_os = "macos")]
mod rule_compiler;
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
pub use load_gate::{FilterHold, filter_lists_held, filter_matcher_held, hold_for_filter_lists, release_filter_matcher};
#[cfg(any(target_os = "macos", windows))]
mod native_window;
#[cfg(any(target_os = "macos", windows))]
pub use native_window::native_window;
#[cfg(target_os = "macos")]
pub mod menu;
#[cfg(any(target_os = "macos", windows))]
mod menu_item;
#[cfg(any(target_os = "macos", windows, feature = "chromium"))]
mod page;
#[cfg(target_os = "macos")]
mod page_view;
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
mod prompts;
#[cfg(target_os = "macos")]
pub mod share;
#[cfg(target_os = "macos")]
pub mod speech;
#[cfg(target_os = "macos")]
mod tarn_webkit;
#[cfg(target_os = "macos")]
mod view;
#[cfg(target_os = "macos")]
mod webview;

#[cfg(windows)]
mod data_store_windows;
#[cfg(any(windows, target_os = "linux"))]
#[path = "extensions_windows.rs"]
pub mod extensions;
#[cfg(windows)]
mod host_windows;
#[cfg(windows)]
#[path = "instance_windows.rs"]
pub mod instance;
#[cfg(windows)]
#[path = "menu_windows.rs"]
pub mod menu;
#[cfg(windows)]
#[path = "share_windows.rs"]
pub mod share;
#[cfg(windows)]
#[path = "speech_windows.rs"]
pub mod speech;
#[cfg(target_os = "linux")]
#[path = "speech_linux.rs"]
pub mod speech;
#[cfg(windows)]
mod tarn_page_windows;
#[cfg(windows)]
mod view_windows;

#[cfg(windows)]
pub use chromium::runtime::set_swipe_navigation;
#[cfg(target_os = "macos")]
pub use data_store::{DataStore, FilterLists, builtin_rules_failed, prepare_builtin_rules};
#[cfg(windows)]
pub use data_store_windows::{DataStore, FilterLists, builtin_rules_failed, prepare_builtin_rules};
#[cfg(target_os = "linux")]
pub use events::Popup;
pub use events::{AuthStep, Event, HiddenStep, Protection};
#[cfg(windows)]
pub use host_windows::{
    Host, MIN_ZOOM, Popup, alert, app_active, app_icon_png, bundle_identifier, input_idle, is_default_browser, local_app_data, make_default_browser,
    modifier_held, open_external, option_held, reduce_motion, refresh_browser_registration, restrict_to_user, reveal_in_finder, screen_insets,
    screenshot_location, shift_held,
};
pub use nav_policy::{Features, SiteFor};
#[cfg(target_os = "macos")]
pub use page_view::give_keyboard_only_from_shell;
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
pub use prompts::{Prompt, PromptKind};
#[cfg(target_os = "macos")]
pub use rule_compiler::{compile_apart, compiler_process};
#[cfg(windows)]
pub use tarn_page_windows::{ExtensionPage, dismiss_popup as dismiss_extension_popup};
#[cfg(target_os = "macos")]
pub use tarn_webkit::ExtensionPage;
#[cfg(target_os = "macos")]
pub use view::WebView;
#[cfg(windows)]
pub use view_windows::WebView;
#[cfg(target_os = "macos")]
pub use webview::{
    Host, MIN_ZOOM, Popup, alert, app_active, app_icon_png, bundle_identifier, extends_background, input_idle, is_default_browser, macos_version,
    make_default_browser, modifier_held, open_external, option_held, reduce_motion, reveal_in_finder, runs_twice, screen_insets, screenshot_location,
    shift_held,
};
