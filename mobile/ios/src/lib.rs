// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(target_os = "ios")]
pub mod calendar;
#[cfg(target_os = "ios")]
mod component;
#[cfg(target_os = "ios")]
mod cookies;
mod data;
#[cfg(target_os = "ios")]
mod device;
pub mod ext_scripts;
#[cfg(target_os = "ios")]
mod ext_view;
#[cfg(target_os = "ios")]
mod extpage;
#[cfg(target_os = "ios")]
mod fetch;
#[cfg(target_os = "ios")]
pub mod filter_lists;
#[cfg(target_os = "ios")]
mod find;
pub mod folders;
#[cfg(target_os = "ios")]
mod handler;
#[cfg(target_os = "ios")]
pub mod host;
pub mod loads;
#[cfg(target_os = "ios")]
mod mini_window;
#[cfg(target_os = "ios")]
mod page_root;
pub mod rebuild;
#[cfg(target_os = "ios")]
mod scripts;
#[cfg(target_os = "ios")]
mod shell;
pub mod store_link;
#[cfg(target_os = "ios")]
mod stores;
#[cfg(target_os = "ios")]
pub mod system;
#[cfg(target_os = "ios")]
pub mod tarn_ext;
#[cfg(target_os = "ios")]
mod transfers;
#[cfg(target_os = "ios")]
mod webkit;
pub mod zoom;

pub use data::{BURNER_PREFIX, Data, PRIVATE_PREFIX, StoreKind, burner_id, store_kind};

#[cfg(test)]
mod tests {
    /// What Apple asks of an app that may be the default browser.
    #[test]
    fn the_app_opens_web_links_and_asks_for_nothing_a_browser_may_not() {
        let plist = include_str!("../Info.plist");
        for scheme in ["http", "https"] {
            assert!(plist.contains(&format!("<string>{scheme}</string>")), "{scheme}");
        }
        for key in ["NSPhotoLibraryUsage", "NSLocationAlways", "NSHomeKit", "NSBluetoothAlways", "NSHealth"] {
            assert!(!plist.contains(key), "{key}");
        }
    }
}
