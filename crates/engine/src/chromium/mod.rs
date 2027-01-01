// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(target_os = "macos")]
pub(crate) mod cookies;
#[cfg(not(target_os = "macos"))]
#[path = "cookies_windows.rs"]
pub(crate) mod cookies;
#[cfg(target_os = "macos")]
mod data;
/// Sites whose clear failed are retried across launches only on macOS, where one profile owns
/// Chromium; on Windows a profile's wipe removes its whole folder.
#[cfg(windows)]
mod data {
    pub(crate) fn record(_host: &str) {}

    pub(crate) fn take_pending_sites() -> Vec<String> {
        Vec::new()
    }
}
pub(crate) mod downloads;
pub(crate) mod filter;
pub mod jar;
pub(crate) mod launch;
pub(crate) mod location;
#[cfg(target_os = "linux")]
mod offscreen;
#[cfg(windows)]
mod pump_windows;
#[cfg(any(target_os = "macos", windows))]
pub(crate) mod runtime;
pub(crate) mod shared;
pub(crate) mod tarn;
#[cfg(any(target_os = "macos", windows))]
pub(crate) mod view;
#[cfg(target_os = "macos")]
mod zone;

#[cfg(target_os = "macos")]
pub use data::{clear_cache, clear_cert_decisions, clear_site, wipe};
pub(crate) use filter::frame_hiding_of;
#[cfg(target_os = "macos")]
pub use filter::take_blocked;
#[cfg(windows)]
pub(crate) use filter::{drop_shield, set_shield_for, shield_for, take_blocked_for};
#[cfg(target_os = "macos")]
pub use filter::{set_cert_exceptions, set_extension_rules, set_shield};
#[cfg(windows)]
pub(crate) use filter::{set_cert_exceptions_for, set_extension_rules_for};
pub use launch::{set_google_time_check, set_passkeys_at_start};
#[cfg(target_os = "linux")]
pub(crate) use offscreen::{after, offer_from_inspector, refuse_shell_download};
#[cfg(windows)]
pub use pump_windows::open_next_window_inactive;
#[cfg(windows)]
pub(crate) use pump_windows::{Watch, unwatch, watch};
#[cfg(windows)]
pub(crate) use runtime::after;
#[cfg(target_os = "macos")]
pub use runtime::after;
#[cfg(target_os = "macos")]
pub use runtime::renderer_helper;
#[cfg(any(target_os = "macos", windows))]
pub use runtime::shutdown;
#[cfg(windows)]
pub use runtime::{prepare_browser_process, set_sandbox_info, subprocess};
#[cfg(any(target_os = "macos", windows))]
pub(crate) use view::{offer_from_inspector, refuse_shell_download};
#[cfg(target_os = "macos")]
pub use zone::register_early_malloc_zone;

use std::sync::atomic::{AtomicI64, Ordering};

/// A read of the page's size, which its main thread answers without running a script.
pub(crate) const PING_WITHOUT_SCRIPT: &str = "Page.getLayoutMetrics";

/// Milliseconds after `START` from which Chromium is closed; a monotonic clock, so setting the
/// wall clock back does not reopen it. It stops while the Mac sleeps, so the wall-clock deadline
/// beside it closes it as well.
struct Deadline(AtomicI64, AtomicI64);

static CLOSES: Deadline = Deadline::passed_already();
/// The same for the pages a user who goes on with an outdated Chromium may still open (S45).
static CONTINUES: Deadline = Deadline::passed_already();
static START: std::sync::LazyLock<std::time::Instant> = std::sync::LazyLock::new(std::time::Instant::now);

fn since_start() -> i64 {
    i64::try_from(START.elapsed().as_millis()).unwrap_or(i64::MAX)
}

impl Deadline {
    const fn passed_already() -> Self {
        Self(AtomicI64::new(i64::MIN), AtomicI64::new(i64::MIN))
    }

    fn set(&self, remaining_ms: i64, wall_deadline_ms: i64) {
        self.0.store(since_start().saturating_add(remaining_ms.max(0)), Ordering::Relaxed);
        self.1.store(if remaining_ms <= 0 { i64::MIN } else { wall_deadline_ms }, Ordering::Relaxed);
    }

    fn passed(&self) -> bool {
        let wall = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
        since_start() >= self.0.load(Ordering::Relaxed) || wall >= self.1.load(Ordering::Relaxed)
    }
}

/// In `remaining_ms` from now, or at the wall-clock time `wall_deadline_ms`, whichever comes
/// first, every Chromium request is cancelled and main-frame navigations report
/// `Event::WebEngineOutdated`; zero or less closes it at once, as it is until the shell first
/// calls this.
pub fn close_in(remaining_ms: i64, wall_deadline_ms: i64) {
    CLOSES.set(remaining_ms, wall_deadline_ms);
}

/// As `close_in`, for how long the user goes on with a Chromium that `close_in` closed; never for
/// a store kept in memory or a page at Lockdown.
pub fn continue_in(remaining_ms: i64, wall_deadline_ms: i64) {
    CONTINUES.set(remaining_ms, wall_deadline_ms);
}

/// Whether Chromium is closed for a page of `store`, `lockdown` when it is at Lockdown.
pub(crate) fn outdated(store: &str, lockdown: bool) -> bool {
    closed(&CLOSES, &CONTINUES, store, lockdown)
}

fn closed(closes: &Deadline, continues: &Deadline, store: &str, lockdown: bool) -> bool {
    closes.passed() && (lockdown || downloads::in_memory(store) || continues.passed())
}

/// Whether a Chromium view can open for the profile with this UUID now: Chromium is not shut
/// until the next launch, and no other profile owns it.
#[cfg(target_os = "macos")]
pub fn available(root: &std::path::Path, profile: &str) -> bool {
    !runtime::retired() && crate::chromium_owner::may_claim(root, profile)
}

/// Where Chromium keeps its profiles on Windows; the shell sets it once at launch, before any
/// view opens.
#[cfg(windows)]
pub fn set_root(root: &std::path::Path) {
    crate::data_store_windows::sweep_wiped(root);
    runtime::set_root(root);
}

#[cfg(any(target_os = "macos", windows))]
pub use view::{EditCommand, WebView};

#[cfg(windows)]
thread_local! {
    static EXTENSION_KEY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether the shell is handling a key forwarded synchronously from an extension page.
#[cfg(windows)]
pub fn extension_key_dispatch() -> bool {
    EXTENSION_KEY.get()
}

#[cfg(windows)]
fn with_extension_key<T>(extension: bool, dispatch: impl FnOnce() -> T) -> T {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            EXTENSION_KEY.set(self.0);
        }
    }
    let _restore = Restore(EXTENSION_KEY.replace(extension));
    dispatch()
}

/// Whether Chromium could not start in this run, as without its framework in the bundle.
#[cfg(any(target_os = "macos", windows))]
pub fn failed() -> bool {
    runtime::failed()
}

#[cfg(all(test, windows))]
mod dispatch_tests {
    use super::{extension_key_dispatch, with_extension_key};

    #[test]
    fn extension_key_scope_restores_after_nested_dispatch_and_unwind() {
        assert!(!extension_key_dispatch());
        with_extension_key(true, || {
            assert!(extension_key_dispatch());
            with_extension_key(false, || assert!(!extension_key_dispatch()));
            assert!(extension_key_dispatch());
            let _ = std::panic::catch_unwind(|| with_extension_key(false, || panic!("test unwind")));
            assert!(extension_key_dispatch());
        });
        assert!(!extension_key_dispatch());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn going_on_opens_only_stored_pages_and_only_while_it_lasts() {
        let (over, runs) = (Deadline::passed_already(), Deadline::passed_already());
        runs.set(60_000, i64::MAX);
        let every = [("", false), ("a1", false), ("e:3", false), ("", true)];
        assert_eq!(every.map(|(store, lockdown)| closed(&over, &runs, store, lockdown)), [false, false, true, true]);
        assert!(every.iter().all(|(store, lockdown)| closed(&over, &over, store, *lockdown)));
        assert!(every.iter().all(|(store, lockdown)| !closed(&runs, &over, store, *lockdown)));
        runs.set(60_000, 1);
        assert!(closed(&over, &runs, "", false), "the wall clock ends it too");
        runs.set(0, i64::MAX);
        assert!(closed(&over, &runs, "", false));
    }
}
