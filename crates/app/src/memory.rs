// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The page processes of this window's tabs: what they cost (`browser_core::memory`), and ending one
//! that outlived its tab.

use std::collections::HashMap;
#[cfg(any(target_os = "macos", test))]
use std::path::Path;
use std::time::{Duration, Instant};

use browser_core::memory::{Cost, Usage, costs};

use crate::browser::{Browser, TabKey};

#[cfg(any(target_os = "macos", test))]
const WEB_CONTENT: &str = "com.apple.WebKit.WebContent";

/// Whether a page process that outlived its closed tab is still spinning and may be killed: `stuck`
/// since the tab went, the same process (not a reused id), a WebKit page process or this bundle's
/// Chromium renderer, and no view left that could be using it.
#[cfg(any(target_os = "macos", test))]
fn should_end(cpu_before_ns: u64, cpu_after_ns: u64, waited: Duration, same_start: bool, executable: Option<&Path>, in_use: bool) -> bool {
    !in_use
        && same_start
        && engine::lifecycle::stuck(cpu_before_ns, cpu_after_ns, waited)
        && executable.is_some_and(|e| e.file_name().is_some_and(|name| name == WEB_CONTENT) || chromium_renderer(e))
}

#[cfg(all(target_os = "macos", feature = "chromium"))]
fn chromium_renderer(executable: &Path) -> bool {
    engine::chromium::renderer_helper(executable)
}

#[cfg(all(any(target_os = "macos", test), not(all(target_os = "macos", feature = "chromium"))))]
fn chromium_renderer(_executable: &Path) -> bool {
    false
}

/// Ends the page process of a view that was just dropped if it keeps running a loop: WebKit can
/// leave one behind that ignores the view going away. Not while a view of the same site lives, as
/// the process may host that site's workers.
#[cfg(target_os = "macos")]
pub(crate) fn end_stray_process(view: std::rc::Rc<engine::WebView>, cx: &mut gpui::App) {
    let Some(pid) = view.process_id() else { return };
    let site = view.url().as_ref().and_then(browser_core::agent::site_of);
    let chromium = view.is_chromium();
    let (Some(started), Some(before)) = (platform::memory::started(pid), platform::memory::usage(pid)) else { return };
    let (view, since) = (std::rc::Rc::downgrade(&view), Instant::now());
    cx.spawn(async move |cx| {
        cx.background_executor().timer(engine::lifecycle::STUCK_WAIT).await;
        cx.update(|cx| {
            let mut in_use = view.strong_count() > 0;
            let mut checked = 0;
            crate::shared::each(cx, |b, _, _| {
                in_use |= b.runs_in(pid, site.as_deref(), chromium);
                checked += 1;
            });
            in_use |= checked < crate::shared::browser_windows(cx);
            let after = platform::memory::usage(pid);
            let executable = platform::memory::executable(pid);
            let same_start = platform::memory::started(pid) == Some(started);
            if after.is_some_and(|after| should_end(before.cpu_ns, after.cpu_ns, since.elapsed(), same_start, executable.as_deref(), in_use)) {
                platform::memory::kill(pid);
            }
        })
        .ok();
    })
    .detach();
}

#[cfg(windows)]
pub(crate) fn end_stray_process(_view: std::rc::Rc<engine::WebView>, _cx: &mut gpui::App) {}

impl Browser {
    /// Whether one of this window's web views, link peek included, runs in the process or shows `site`.
    /// For a Chromium renderer any Chromium view counts, since a view can keep another site's frame in it.
    #[cfg(target_os = "macos")]
    fn runs_in(&self, pid: i32, site: Option<&str>, chromium: bool) -> bool {
        self.views.values().chain(&self.link_peek.view).any(|v| {
            v.process_id() == Some(pid)
                || (chromium && v.is_chromium())
                || site.is_some_and(|site| v.url().as_ref().and_then(browser_core::agent::site_of).as_deref() == Some(site))
        })
    }

    fn tab_processes(&self) -> Vec<(TabKey, i32)> {
        self.views.iter().filter_map(|(key, view)| Some((*key, view.process_id()?))).collect()
    }

    /// Samples every tab's process; the CPU figures come from the change between samples.
    pub(crate) fn sample_processes(&mut self) {
        let live = self
            .tab_processes()
            .into_iter()
            .filter_map(|(_, pid)| platform::memory::usage(pid).map(|u| (pid, Usage { footprint: u.footprint, cpu_ns: u.cpu_ns })))
            .collect();
        self.samples.record(live, Instant::now());
    }

    pub(crate) fn tab_costs(&self) -> HashMap<TabKey, Cost> {
        costs(&self.tab_processes(), &self.samples)
    }

    /// What the tabs' processes use together, each process counted once, once one was measured.
    pub(crate) fn memory_used(&self) -> Option<u64> {
        browser_core::library::memory_used(self.tab_processes().into_iter().map(|(_, pid)| pid), |pid| self.samples.latest(pid).map(|u| u.footprint))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_spinning_unused_web_content_process_is_ended() {
        let web = Some(Path::new("/S/WebKit.framework/XPCServices/com.apple.WebKit.WebContent.xpc/Contents/MacOS/com.apple.WebKit.WebContent"));
        let (busy, idle, wait) = (10_000_000_000, 100_000_000, engine::lifecycle::STUCK_WAIT);
        assert!(should_end(0, busy, wait, true, web, false));
        assert!(!should_end(0, idle, wait, true, web, false));
        assert!(!should_end(0, busy, wait, true, web, true));
        assert!(!should_end(0, busy, wait, false, web, false));
        assert!(!should_end(busy, 0, wait, true, web, false));
        assert!(!should_end(0, busy, wait, true, Some(Path::new("/usr/bin/yes")), false));
        assert!(!should_end(0, busy, wait, true, Some(Path::new("/S/com.apple.WebKit.WebContent.CaptivePortal")), false));
        assert!(!should_end(0, busy, wait, true, None, false));
        assert!(
            !should_end(
                0,
                busy,
                wait,
                true,
                Some(Path::new("/tmp/x.app/Contents/Frameworks/tarn Helper (Renderer).app/Contents/MacOS/tarn Helper (Renderer)")),
                false
            ),
            "only this bundle's renderer"
        );
        assert!(!should_end(0, busy, wait * 2, true, web, false), "a late check measures the time it really waited");
    }
}
