// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::Hash;
use std::path::Path;
use std::time::{Duration, Instant};

use browser_core::settings::{self, Pressure};
use browser_core::tabs::TabKey;
use engine::page_scripts;
use store::TabKind;
pub use tarn_webkit::processes::Usage;
use tarn_webkit::processes::usage;
use webkit6::gio::{self, prelude::*};

use crate::browser::Browser;
use crate::browser::pages::Request;

const WINDOW: Duration = Duration::from_secs(60);
const HEAVY_TABS: usize = 3;
const KEEP_WAIT: Duration = Duration::from_secs(5);
const EXPLICIT_KEEP_WAIT: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cost {
    pub footprint: u64,
    pub cpu: Option<f64>,
    pub sharing: usize,
}

#[derive(Default)]
pub struct Samples(HashMap<i32, VecDeque<(Instant, Usage)>>);

impl Samples {
    pub fn record(&mut self, live: HashMap<i32, Usage>, at: Instant) {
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

    fn cpu(&self, pid: i32) -> Option<f64> {
        let samples = self.0.get(&pid)?;
        let ((t0, u0), (t1, u1)) = (samples.front()?, samples.back()?);
        let elapsed = t1.duration_since(*t0).as_nanos();
        (elapsed > 0).then(|| u1.cpu_ns.saturating_sub(u0.cpu_ns) as f64 * 100. / elapsed as f64)
    }
}

pub fn costs<K: Copy + Eq + Hash>(tabs: &[(K, i32)], samples: &Samples) -> HashMap<K, Cost> {
    let mut sharing: HashMap<i32, usize> = HashMap::new();
    for (_, pid) in tabs {
        *sharing.entry(*pid).or_default() += 1;
    }
    tabs.iter()
        .filter_map(|(key, pid)| Some((*key, Cost { footprint: samples.latest(*pid)?.footprint, cpu: samples.cpu(*pid), sharing: sharing[pid] })))
        .collect()
}

pub use browser_core::library::memory_size as size;

pub fn detail(cost: Option<Cost>, asleep: bool) -> String {
    let Some(cost) = cost.filter(|_| !asleep) else { return if asleep { "Sleeping" } else { "Not measured" }.into() };
    let mut parts = vec![size(cost.footprint)];
    parts.extend(cost.cpu.map(|cpu| format!("{cpu:.1}% CPU")));
    if cost.sharing > 1 {
        parts.push(format!("Process shared by {} tabs", cost.sharing));
    }
    parts.join(" · ")
}

pub fn warning_level(level: gio::MemoryMonitorWarningLevel) -> Pressure {
    match level {
        gio::MemoryMonitorWarningLevel::Critical => Pressure::Critical,
        _ => Pressure::Warning,
    }
}

thread_local! {
    static ON_CRITICAL: std::cell::RefCell<HashMap<u64, std::rc::Rc<dyn Fn()>>> = std::cell::RefCell::default();
    static MONITOR: std::cell::OnceCell<gio::MemoryMonitor> = const { std::cell::OnceCell::new() };
}

/// Runs `act` for `window` when the system reports critically low memory; a later call for the same
/// window replaces the earlier one, and `forget_critical` drops it.
pub fn on_critical(window: u64, act: impl Fn() + 'static) {
    MONITOR.with(|monitor| {
        monitor.get_or_init(|| {
            let monitor = gio::MemoryMonitor::dup_default();
            monitor.connect_low_memory_warning(|_, level| {
                if warning_level(level) == Pressure::Critical {
                    let acts: Vec<_> = ON_CRITICAL.with_borrow(|acts| acts.values().cloned().collect());
                    acts.iter().for_each(|act| act());
                }
            });
            monitor
        });
    });
    ON_CRITICAL.with_borrow_mut(|acts| acts.insert(window, std::rc::Rc::new(act)));
}

pub fn forget_critical(window: u64) {
    ON_CRITICAL.with_borrow_mut(|acts| acts.remove(&window));
}

impl Browser {
    pub fn sample_processes(&mut self) {
        let root = Path::new("/proc");
        let live = self.processes.values().filter_map(|pid| Some((*pid, usage(root, *pid, std::process::id() as i32)?))).collect();
        self.samples.record(live, Instant::now());
    }

    fn tab_processes(&self) -> Vec<(TabKey, i32)> {
        let live: HashSet<TabKey> = self.model.lifecycle.live().collect();
        self.processes.iter().filter(|(k, _)| live.contains(k)).map(|(k, p)| (*k, *p)).collect()
    }

    pub fn tab_costs(&self) -> HashMap<TabKey, Cost> {
        costs(&self.tab_processes(), &self.samples)
    }

    /// What the open tabs' page processes use together, once one has been measured; a process
    /// several tabs share counts once.
    pub fn memory_used(&self) -> Option<u64> {
        browser_core::library::memory_used(self.tab_processes().into_iter().map(|(_, pid)| pid), |pid| self.samples.latest(pid).map(|u| u.footprint))
    }

    pub fn heavy_tabs(&self) -> HashSet<TabKey> {
        let costs = self.tab_costs();
        let idle = |k: &TabKey| self.used.get(k).map_or(Duration::MAX, Instant::elapsed);
        let awake = self
            .model
            .lifecycle
            .live()
            .filter(|k| Some(*k) != self.model.active)
            .map(|k| (k, costs.get(&k).map_or(0, |c| c.footprint), self.playing.contains(&k), idle(&k)));
        engine::lifecycle::heaviest(awake, HEAVY_TABS).into_iter().filter(|k| costs.contains_key(k)).collect()
    }

    pub fn sleep_tab(&mut self, key: TabKey) {
        self.ask_keep(key, false, EXPLICIT_KEEP_WAIT);
    }

    pub fn sleep_unless_typed(&mut self, key: TabKey) {
        self.ask_keep(key, true, KEEP_WAIT);
    }

    fn ask_keep(&mut self, key: TabKey, spare_input: bool, wait: Duration) {
        if self.model.active == Some(key) || self.keeping.contains_key(&key) {
            return;
        }
        if self.unlocked(key).is_none() || !self.model.lifecycle.live().any(|k| k == key) {
            self.model.lifecycle.remove(key);
            return self.unload(key);
        }
        self.model.lifecycle.keep(key);
        self.keeping.insert(key, (Instant::now() + wait, spare_input));
        self.ask(key, Request::Keep(key), "readKeep", serde_json::Value::Null);
    }

    pub(super) fn ask_leaving(&mut self, key: TabKey) {
        if self.unlocked(key).is_some() && self.model.lifecycle.live().any(|k| k == key) {
            self.ask(key, Request::Keep(key), "readKeep", serde_json::Value::Null);
        }
    }

    pub(super) fn keep_answered(&mut self, key: TabKey, answer: &str) {
        let keep = page_scripts::page_keep(answer);
        if let Some((_, spare_input)) = self.keeping.remove(&key) {
            self.sleep_keeping(key, keep, spare_input);
        } else if self.model.active != Some(key) && self.model.lifecycle.live().any(|k| k == key) {
            let page = self.pages.entry(key).or_default();
            page.scroll_back = (keep.scroll != (0., 0.)).then(|| (page.url.clone(), keep.scroll));
            if keep.edited {
                self.typed_in.insert(key);
            } else {
                self.typed_in.remove(&key);
            }
        }
    }

    pub fn expire_keeps(&mut self, now: Instant) -> bool {
        let due: Vec<_> = self.keeping.iter().filter(|(_, (at, _))| *at <= now).map(|(key, (_, spare_input))| (*key, *spare_input)).collect();
        for (key, spare_input) in &due {
            self.keeping.remove(key);
            self.sleep_keeping(*key, Default::default(), *spare_input);
        }
        !due.is_empty()
    }

    #[cfg(test)]
    pub fn settle_sleeps(&mut self) {
        self.expire_keeps(Instant::now() + KEEP_WAIT);
    }

    fn sleep_keeping(&mut self, key: TabKey, keep: page_scripts::PageKeep, spare_input: bool) {
        if self.model.active == Some(key) || self.in_split(key) || !self.model.lifecycle.live().any(|k| k == key) {
            return;
        }
        if spare_input && keep.edited {
            self.typed_in.insert(key);
            return;
        }
        let page = self.pages.entry(key).or_default();
        page.scroll_back = (keep.scroll != (0., 0.)).then(|| (page.url.clone(), keep.scroll));
        self.model.lifecycle.remove(key);
        self.unload(key);
    }

    pub fn unload(&mut self, key: TabKey) {
        if let Some(page) = self.pages.get_mut(&key) {
            (page.load, page.loading) = (None, false);
        }
        self.processes.remove(&key);
        self.playing.remove(&key);
        self.typed_in.remove(&key);
        self.keeping.remove(&key);
    }

    pub fn forget_silent_views(&mut self) {
        let shown: HashSet<TabKey> = self.model.lifecycle.live().filter(|k| self.model.tab(*k).is_some()).collect();
        self.playing.retain(|k| shown.contains(k));
    }

    pub fn idle_tick(&mut self, windows: usize, reported: Pressure) {
        let measured = std::fs::read_to_string("/proc/meminfo").map_or(Pressure::Normal, |m| settings::linux_pressure(&m));
        let now = Instant::now();
        self.sleep_idle_tabs(now, measured.max(reported), tarn_webkit::power::saving());
        if settings::sleep_after(&self.core.disk).is_some() {
            self.sleep_over_budget(now, engine::lifecycle::BACKGROUND_BUDGET / windows.max(1) as u64);
        }
    }

    pub fn sleep_over_budget(&mut self, now: Instant, budget: u64) {
        let costs = self.tab_costs();
        let awake: Vec<_> = self
            .model
            .lifecycle
            .live()
            .filter(|k| Some(*k) != self.model.active && !self.in_split(*k))
            .map(|k| {
                let pinned = self.model.tab(k).is_some_and(|t| t.kind != TabKind::Ephemeral);
                let idle = self.used.get(&k).map_or(Duration::ZERO, |used| now.saturating_duration_since(*used));
                let share = costs.get(&k).map_or(0, |c| c.footprint / c.sharing as u64);
                (k, share, self.playing.contains(&k) || self.typed_in.contains(&k), engine::lifecycle::budget_idle(idle, pinned))
            })
            .collect();
        for key in engine::lifecycle::over_budget(awake, budget) {
            self.sleep_unless_typed(key);
        }
    }

    pub fn set_live_tabs(&mut self, ix: usize) {
        if let Some(name) = settings::LIVE_TABS.get(ix) {
            self.core.disk.set_setting(settings::LIVE_TABS_KEY, name).ok();
        }
    }

    /// Whether this turned sleeping on after Never, so idle times start afresh.
    pub fn set_sleep_after(&mut self, ix: usize) -> bool {
        let was_never = settings::sleep_after(&self.core.disk).is_none();
        let Some((name, _)) = settings::SLEEP_AFTER.get(ix) else { return false };
        self.core.disk.set_setting(settings::SLEEP_AFTER_KEY, name).is_ok() && was_never && settings::sleep_after(&self.core.disk).is_some()
    }

    pub fn apply_tab_choices(&mut self, restart: bool, windows: usize) {
        let shown = self.model.active.map(|active| self.split_partners(active).into_iter().chain([active]).collect::<Vec<_>>()).unwrap_or_default();
        let (playing, typed_in) = (&self.playing, &self.typed_in);
        for key in self.model.lifecycle.set_max_live_sparing(
            settings::live_tabs(&self.core.disk),
            |k| playing.contains(&k) || shown.contains(&k),
            |k| typed_in.contains(&k),
        ) {
            self.unload(key);
        }
        if restart {
            let now = Instant::now();
            self.used.values_mut().for_each(|used| *used = now);
        }
        self.idle_tick(windows, Pressure::Normal);
    }

    pub fn sleep_idle_tabs(&mut self, now: Instant, pressure: Pressure, saving_power: bool) {
        let max_idle = settings::max_idle(settings::sleep_after(&self.core.disk), pressure, saving_power);
        self.forget_silent_views();
        let live: Vec<TabKey> = self.model.lifecycle.live().collect();
        for key in live {
            let Some(tab) = self.model.tab(key) else {
                self.used.insert(key, now);
                continue;
            };
            let ephemeral = tab.kind == TabKind::Ephemeral;
            let used = *self.used.entry(key).or_insert(now);
            if ephemeral
                && self.model.active != Some(key)
                && !self.playing.contains(&key)
                && !self.typed_in.contains(&key)
                && max_idle.is_some_and(|max| now.saturating_duration_since(used) >= max)
            {
                self.sleep_unless_typed(key);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usage_of(footprint: u64, cpu_ns: u64) -> Usage {
        Usage { footprint, cpu_ns }
    }

    #[test]
    fn cpu_is_measured_over_the_last_minute_and_tabs_share_a_process() {
        let (mut s, t) = (Samples::default(), Instant::now());
        s.record(HashMap::from([(7, usage_of(100, 0))]), t);
        assert_eq!(s.cpu(7), None);
        s.record(HashMap::from([(7, usage_of(100, 1_000_000_000))]), t + Duration::from_secs(10));
        assert_eq!(s.cpu(7), Some(10.));
        let costs = costs(&[('a', 7), ('b', 7), ('c', 8)], &s);
        assert_eq!(costs[&'a'], Cost { footprint: 100, cpu: Some(10.), sharing: 2 });
        assert!(!costs.contains_key(&'c'));
        assert_eq!(detail(Some(costs[&'a']), false), "0 MB · 10.0% CPU · Process shared by 2 tabs");
        assert_eq!(detail(None, true), "Sleeping");
        assert_eq!(size(3 << 30), "3.0 GB");
    }

    #[test]
    fn the_system_monitor_levels_map_to_pressure() {
        use gio::MemoryMonitorWarningLevel as Level;
        assert_eq!(warning_level(Level::Low), Pressure::Warning);
        assert_eq!(warning_level(Level::Medium), Pressure::Warning);
        assert_eq!(warning_level(Level::Critical), Pressure::Critical);
    }
}
