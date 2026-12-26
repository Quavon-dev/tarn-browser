// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What each tab's web content process costs, measured per process: WebKit may run several tabs
//! in one process, and then each of them shows that process's total.

use std::collections::{HashMap, VecDeque};
use std::hash::Hash;
#[cfg(any(target_os = "macos", test))]
use std::path::Path;
use std::time::{Duration, Instant};

use platform::memory::Usage;

use crate::browser::{Browser, TabKey};

const WINDOW: Duration = Duration::from_secs(60);

/// Each process's recent samples, oldest first; one at or before the start of the window stays as
/// the baseline.
#[derive(Default)]
pub(crate) struct Samples(HashMap<i32, VecDeque<(Instant, Usage)>>);

impl Samples {
    /// Adds one sample per live process and forgets the processes not among them.
    fn record(&mut self, live: HashMap<i32, Usage>, at: Instant) {
        self.0.retain(|pid, _| live.contains_key(pid));
        for (pid, usage) in live {
            let samples = self.0.entry(pid).or_default();
            samples.push_back((at, usage));
            while samples.len() > 2 && at.duration_since(samples[1].0) >= WINDOW {
                samples.pop_front();
            }
        }
    }

    fn latest(&self, pid: i32) -> Option<Usage> {
        self.0.get(&pid)?.back().map(|(_, u)| *u)
    }

    /// Percent of one core over the last minute, or since the first sample when that is younger.
    fn cpu(&self, pid: i32) -> Option<f64> {
        let samples = self.0.get(&pid)?;
        let ((t0, u0), (t1, u1)) = (samples.front()?, samples.back()?);
        let elapsed = t1.duration_since(*t0).as_nanos();
        (elapsed > 0).then(|| u1.cpu_ns.saturating_sub(u0.cpu_ns) as f64 * 100. / elapsed as f64)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Cost {
    pub footprint: u64,
    pub cpu: Option<f64>,
    /// How many of the tabs run in the same process.
    pub sharing: usize,
}

/// WebKit can share one process across several tabs. Read each process at most once.
fn process_usage<K>(tabs: &[(K, i32)], mut read: impl FnMut(i32) -> Option<Usage>) -> HashMap<i32, Usage> {
    let mut by_pid = HashMap::with_capacity(tabs.len());
    for &(_, pid) in tabs {
        by_pid.entry(pid).or_insert_with(|| read(pid));
    }
    by_pid.into_iter().filter_map(|(pid, usage)| Some((pid, usage?))).collect()
}

/// Each tab's cost from its process's latest sample.
fn costs<K: Copy + Eq + Hash>(tabs: &[(K, i32)], samples: &Samples) -> HashMap<K, Cost> {
    let mut sharing: HashMap<i32, usize> = HashMap::new();
    for (_, pid) in tabs {
        *sharing.entry(*pid).or_default() += 1;
    }
    tabs.iter()
        .filter_map(|(key, pid)| Some((*key, Cost { footprint: samples.latest(*pid)?.footprint, cpu: samples.cpu(*pid), sharing: sharing[pid] })))
        .collect()
}

/// The library's line under a tab.
pub(crate) fn detail(cost: Option<Cost>, asleep: bool) -> String {
    let Some(cost) = cost.filter(|_| !asleep) else { return if asleep { "Sleeping" } else { "Not measured" }.into() };
    let mut parts = vec![browser_core::library::memory_size(cost.footprint)];
    parts.extend(cost.cpu.map(|cpu| format!("{cpu:.1}% CPU")));
    if cost.sharing > 1 {
        parts.push(format!("Process shared by {} tabs", cost.sharing));
    }
    parts.join(" · ")
}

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
    pub(crate) fn sample_processes(&mut self) -> Vec<(TabKey, i32)> {
        let tabs = self.tab_processes();
        self.samples.record(process_usage(&tabs, platform::memory::usage), Instant::now());
        tabs
    }

    pub(crate) fn sample_tab_costs(&mut self) -> HashMap<TabKey, Cost> {
        let tabs = self.sample_processes();
        costs(&tabs, &self.samples)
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

    fn usage(footprint: u64, cpu_ns: u64) -> Usage {
        Usage { footprint, cpu_ns }
    }

    #[test]
    fn one_process_read_even_when_tabs_share_or_a_process_has_gone() {
        let mut read = Vec::new();
        let samples = process_usage(&[('a', 7), ('b', 7), ('c', 9), ('d', 9)], |pid| {
            read.push(pid);
            (pid == 7).then(|| usage(100, 0))
        });
        assert_eq!(read, [7, 9]);
        assert_eq!(samples.len(), 1);
        assert_eq!(samples[&7].footprint, 100);
    }

    #[test]
    fn cpu_is_measured_over_the_last_minute() {
        let (mut s, t) = (Samples::default(), Instant::now());
        s.record(HashMap::from([(7, usage(1, 0))]), t);
        assert_eq!(s.cpu(7), None);
        s.record(HashMap::from([(7, usage(1, 1_000_000_000))]), t + Duration::from_secs(10));
        assert_eq!(s.cpu(7), Some(10.));
        s.record(HashMap::from([(7, usage(1, 1_000_000_000))]), t + Duration::from_secs(70));
        assert_eq!(s.0[&7].len(), 2, "the sample from a minute ago is the baseline");
        assert_eq!(s.cpu(7), Some(0.));
        s.record(HashMap::new(), t + Duration::from_secs(80));
        assert_eq!(s.cpu(7), None);
    }

    #[test]
    fn a_reused_process_id_does_not_count_backwards() {
        let (mut s, t) = (Samples::default(), Instant::now());
        s.record(HashMap::from([(7, usage(1, 5_000))]), t);
        s.record(HashMap::from([(7, usage(1, 0))]), t + Duration::from_secs(1));
        assert_eq!(s.cpu(7), Some(0.));
    }

    #[test]
    fn tabs_sharing_a_process_each_show_its_total() {
        let mut s = Samples::default();
        s.record(HashMap::from([(1, usage(100, 0)), (2, usage(50, 0))]), Instant::now());
        let costs = costs(&[('a', 1), ('b', 1), ('c', 2), ('d', 3)], &s);
        assert_eq!(costs[&'a'], Cost { footprint: 100, cpu: None, sharing: 2 });
        assert_eq!(costs[&'b'], costs[&'a']);
        assert_eq!(costs[&'c'].sharing, 1);
        assert!(!costs.contains_key(&'d'), "a process without a sample is not measured");
    }

    #[test]
    fn details_read_like_activity_monitor() {
        assert_eq!(browser_core::library::memory_size(312 << 20), "312 MB");
        assert_eq!(browser_core::library::memory_size(1500 << 20), "1.5 GB");
        let cost = Cost { footprint: 200 << 20, cpu: Some(3.04), sharing: 1 };
        assert_eq!(detail(Some(cost), false), "200 MB · 3.0% CPU");
        assert_eq!(detail(Some(Cost { cpu: None, sharing: 3, ..cost }), false), "200 MB · Process shared by 3 tabs");
        assert_eq!(detail(None, false), "Not measured");
        assert_eq!(detail(Some(cost), true), "Sleeping");
    }
}
