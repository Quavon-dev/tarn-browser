// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A cookie survives the round trip through CEF.

// No test harness: loading Chromium's framework swaps the allocator, which other threads survive
// only behind the zone registered while there is one thread.
#[cfg(any(windows, feature = "chromium"))]
fn main() {
    use engine::chromium::jar::{from_cef, to_cef, url};
    use engine::cookies::{self as rules, SameSite};

    #[cfg(target_os = "macos")]
    {
        use cef::*;
        engine::chromium::register_early_malloc_zone();
        let framework = sys::get_cef_dir().expect("CEF").join("Chromium Embedded Framework.framework/Chromium Embedded Framework");
        let path = std::ffi::CString::new(framework.into_os_string().into_encoded_bytes()).unwrap();
        // SAFETY: `path` is a NUL-terminated path to CEF's own framework binary.
        assert_eq!(load_library(Some(unsafe { &*path.as_ptr() })), 1);
    }
    let c = rules::Cookie {
        name: "sid".into(),
        value: "v".into(),
        domain: "a.test".into(),
        host_only: false,
        path: "/x".into(),
        secure: true,
        http_only: true,
        same_site: SameSite::Strict,
        expires: Some(1_800_000_000),
        partitioned: false,
    };
    assert_eq!(from_cef(&to_cef(&c)), c);
    assert_eq!(url(&c).to_string(), "https://a.test/x");
    let session = rules::Cookie { expires: None, ..c };
    assert_eq!(from_cef(&to_cef(&session)).expires, None);
}

#[cfg(not(any(windows, feature = "chromium")))]
fn main() {}
