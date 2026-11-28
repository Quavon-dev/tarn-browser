use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::Hash;
use std::path::Path;
use std::time::{Duration, Instant};

use browser_core::settings::{self, Pressure};
use browser_core::tabs::TabKey;
use engine::page_scripts;
use store::TabKind;
use webkit6::gio::{self, prelude::*};

use crate::browser::Browser;
use crate::browser::pages::Request;

const WINDOW: Duration = Duration::from_secs(60);
const MB: f64 = (1u64 << 20) as f64;
const TICK_NS: u64 = 10_000_000;
const WEB_PROCESS: &str = "WebKitWebProces";
const HEAVY_TABS: usize = 3;
const KEEP_WAIT: Duration = Duration::from_secs(5);
const EXPLICIT_KEEP_WAIT: Duration = Duration::from_secs(2);
const WARNING_SHARE: u64 = 10;
const CRITICAL_SHARE: u64 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Usage {
    pub footprint: u64,
    pub cpu_ns: u64,
}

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

pub fn size(bytes: u64) -> String {
    let mb = bytes as f64 / MB;
    if mb < 1000. { format!("{mb:.0} MB") } else { format!("{:.1} GB", mb / 1024.) }
}

pub fn detail(cost: Option<Cost>, asleep: bool) -> String {
    let Some(cost) = cost.filter(|_| !asleep) else { return if asleep { "Sleeping" } else { "Not measured" }.into() };
    let mut parts = vec![size(cost.footprint)];
    parts.extend(cost.cpu.map(|cpu| format!("{cpu:.1}% CPU")));
    if cost.sharing > 1 {
        parts.push(format!("Process shared by {} tabs", cost.sharing));
    }
    parts.join(" · ")
}

fn stat_fields(stat: &str) -> Option<Vec<&str>> {
    let (_, rest) = stat.rsplit_once(')')?;
    Some(rest.split_whitespace().collect())
}

fn kilobytes(text: &str, field: &str) -> Option<u64> {
    text.lines().find_map(|l| l.strip_prefix(field))?.split_whitespace().next()?.parse().ok()
}

pub fn parse_usage(stat: &str, status: &str, smaps_rollup: Option<&str>) -> Option<Usage> {
    let fields = stat_fields(stat)?;
    let ticks = fields.get(11)?.parse::<u64>().ok()? + fields.get(12)?.parse::<u64>().ok()?;
    let kb = smaps_rollup.and_then(|s| kilobytes(s, "Pss:")).or_else(|| kilobytes(status, "VmRSS:"))?;
    Some(Usage { footprint: kb * 1024, cpu_ns: ticks * TICK_NS })
}

fn web_process_stat(root: &Path, pid: i32, ancestor: i32) -> Option<String> {
    let stat = std::fs::read_to_string(root.join(pid.to_string()).join("stat")).ok()?;
    let (mut parent, name) = parent_and_name(&stat)?;
    if name != WEB_PROCESS {
        return None;
    }
    for _ in 0..64 {
        if parent == ancestor {
            return Some(stat);
        }
        if parent <= 1 {
            return None;
        }
        parent = parent_and_name(&std::fs::read_to_string(root.join(parent.to_string()).join("stat")).ok()?)?.0;
    }
    None
}

pub fn usage(root: &Path, pid: i32, ancestor: i32) -> Option<Usage> {
    let stat = web_process_stat(root, pid, ancestor)?;
    let dir = root.join(pid.to_string());
    let smaps = std::fs::read_to_string(dir.join("smaps_rollup")).ok();
    parse_usage(&stat, &std::fs::read_to_string(dir.join("status")).ok()?, smaps.as_deref())
}

/// A web process whose view went away, as the shell found it, to be looked at again after `STUCK_WAIT`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Winding {
    pub pid: i32,
    started: u64,
    cpu_ns: u64,
    since: Instant,
}

fn start_and_cpu(stat: &str) -> Option<(u64, u64)> {
    let fields = stat_fields(stat)?;
    let ticks = fields.get(11)?.parse::<u64>().ok()? + fields.get(12)?.parse::<u64>().ok()?;
    Some((fields.get(19)?.parse().ok()?, ticks * TICK_NS))
}

pub fn winding(root: &Path, pid: i32, ancestor: i32, now: Instant) -> Option<Winding> {
    let (started, cpu_ns) = start_and_cpu(&web_process_stat(root, pid, ancestor)?)?;
    Some(Winding { pid, started, cpu_ns, since: now })
}

/// Whether a winding web process is still the same process, no live tab uses it, and it kept most
/// of a core busy since the view went: stuck in a loop, so only a kill ends it.
fn stuck(before: &Winding, after: Option<(u64, u64)>, now: Instant, in_use: bool) -> bool {
    after.is_some_and(|(started, cpu_ns)| {
        !in_use && started == before.started && engine::lifecycle::stuck(before.cpu_ns, cpu_ns, now.saturating_duration_since(before.since))
    })
}

fn kill(pid: i32) {
    if let Some(pid) = rustix::process::Pid::from_raw(pid) {
        rustix::process::kill_process(pid, rustix::process::Signal::KILL).ok();
    }
}

/// Kills the winding web processes that `engine::lifecycle::STUCK_WAIT` has passed for and that are
/// stuck; `in_use` holds the processes of every live tab. Returns those not yet due.
pub fn reap(root: &Path, windings: Vec<Winding>, ancestor: i32, now: Instant, in_use: &HashSet<i32>) -> Vec<Winding> {
    let (due, waiting): (Vec<_>, Vec<_>) = windings.into_iter().partition(|w| now.saturating_duration_since(w.since) >= engine::lifecycle::STUCK_WAIT);
    for w in due {
        let after = web_process_stat(root, w.pid, ancestor).and_then(|stat| start_and_cpu(&stat));
        if stuck(&w, after, now, in_use.contains(&w.pid)) {
            kill(w.pid);
        }
    }
    waiting
}

pub fn pressure(meminfo: &str) -> Pressure {
    let field = |name: &str| meminfo.lines().find_map(|l| l.strip_prefix(name)?.split_whitespace().next()?.parse::<u64>().ok());
    match field("MemAvailable:").zip(field("MemTotal:")) {
        Some((available, total)) if available * CRITICAL_SHARE < total => Pressure::Critical,
        Some((available, total)) if available * WARNING_SHARE < total => Pressure::Warning,
        _ => Pressure::Normal,
    }
}

pub fn warning_level(level: gio::MemoryMonitorWarningLevel) -> Pressure {
    match level {
        gio::MemoryMonitorWarningLevel::Critical => Pressure::Critical,
        _ => Pressure::Warning,
    }
}

pub fn on_critical(act: impl Fn() + 'static) {
    gio::MemoryMonitor::dup_default().connect_low_memory_warning(move |_, level| {
        if warning_level(level) == Pressure::Critical {
            act();
        }
    });
}

fn saving_power() -> bool {
    gio::PowerProfileMonitor::get_default().is_power_saver_enabled()
}

fn parent_and_name(stat: &str) -> Option<(i32, &str)> {
    let name = stat.split_once('(')?.1.rsplit_once(')')?.0;
    Some((stat_fields(stat)?.get(1)?.parse().ok()?, name))
}

pub fn web_processes(root: &Path, ancestor: i32) -> HashSet<i32> {
    let mut parents = HashMap::new();
    let mut web = Vec::new();
    for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let Some(pid) = entry.file_name().to_str().and_then(|n| n.parse::<i32>().ok()) else { continue };
        let Ok(stat) = std::fs::read_to_string(entry.path().join("stat")) else { continue };
        let Some((parent, name)) = parent_and_name(&stat) else { continue };
        parents.insert(pid, parent);
        if name == WEB_PROCESS {
            web.push(pid);
        }
    }
    let descends = |mut pid: i32| {
        for _ in 0..64 {
            match parents.get(&pid) {
                Some(&parent) if parent == ancestor => return true,
                Some(&parent) if parent > 1 => pid = parent,
                _ => return false,
            }
        }
        false
    };
    web.into_iter().filter(|pid| descends(*pid)).collect()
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

    pub(super) fn keep_answered(&mut self, key: TabKey, answer: &str) {
        if let Some((_, spare_input)) = self.keeping.remove(&key) {
            self.sleep_keeping(key, page_scripts::page_keep(answer), spare_input);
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
        let pid = self.processes.remove(&key);
        self.wind_down(pid);
        self.playing.remove(&key);
        self.typed_in.remove(&key);
        self.keeping.remove(&key);
    }

    pub fn wind_down(&mut self, pid: Option<i32>) {
        let Some(pid) = pid.filter(|p| !self.processes.values().any(|q| q == p) && !self.winding.iter().any(|w| w.pid == *p)) else { return };
        self.winding.extend(winding(Path::new("/proc"), pid, std::process::id() as i32, Instant::now()));
    }

    pub fn reap_stuck(&mut self, in_use: &HashSet<i32>) {
        let windings = std::mem::take(&mut self.winding);
        self.winding = reap(Path::new("/proc"), windings, std::process::id() as i32, Instant::now(), in_use);
    }

    pub fn forget_silent_views(&mut self) {
        let shown: HashSet<TabKey> = self.model.lifecycle.live().filter(|k| self.model.tab(*k).is_some()).collect();
        self.playing.retain(|k| shown.contains(k));
    }

    pub fn idle_tick(&mut self, windows: usize, reported: Pressure) {
        let measured = std::fs::read_to_string("/proc/meminfo").map_or(Pressure::Normal, |m| pressure(&m));
        let now = Instant::now();
        self.sleep_idle_tabs(now, measured.max(reported), saving_power());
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
        for key in
            self.model.lifecycle.set_max_live(settings::live_tabs(&self.core.disk), |k| playing.contains(&k) || typed_in.contains(&k) || shown.contains(&k))
        {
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
    fn proc_files_parse_into_memory_and_cpu_time() {
        let stat = "4242 (WebKitWebProces) S 4200 4242 4200 0 -1 4194560 100 0 0 0 250 50 0 0 20 0 30 0";
        let status = "Name:\tWebKitWebProcess\nVmRSS:\t  204800 kB\nThreads:\t30\n";
        let smaps = "55d0-7ffc ---p 00000000 00:00 0 [rollup]\nRss:\t  204800 kB\nPss:\t  51200 kB\nPss_Anon:\t 1 kB\n";
        assert_eq!(parse_usage(stat, status, None), Some(usage_of(204_800 * 1024, 300 * TICK_NS)));
        assert_eq!(parse_usage(stat, status, Some(smaps)), Some(usage_of(51_200 * 1024, 300 * TICK_NS)));
        assert_eq!(parse_usage(stat, status, Some("Rss: 1 kB\n")), Some(usage_of(204_800 * 1024, 300 * TICK_NS)), "a rollup without Pss");
        assert_eq!(parent_and_name(stat), Some((4200, "WebKitWebProces")));
        assert_eq!(parent_and_name("7 (a) b)) S 1 7"), Some((1, "a) b)")));
        assert_eq!(parse_usage("garbage", status, None), None);
    }

    #[test]
    fn web_processes_are_the_named_descendants_of_the_app() {
        let dir = tempfile::tempdir().unwrap();
        let proc = |pid: i32, name: &str, parent: i32| {
            let d = dir.path().join(pid.to_string());
            std::fs::create_dir(&d).unwrap();
            std::fs::write(d.join("stat"), format!("{pid} ({name}) S {parent} 0 0 0 0 0 0 0 0 0 1 1")).unwrap();
        };
        proc(10, "tarn", 1);
        proc(11, "bwrap", 10);
        proc(12, WEB_PROCESS, 11);
        proc(13, WEB_PROCESS, 10);
        proc(20, WEB_PROCESS, 1);
        assert_eq!(web_processes(dir.path(), 10), HashSet::from([12, 13]));
        let status = "VmRSS:\t1 kB\n";
        for pid in [11, 12, 20] {
            std::fs::write(dir.path().join(pid.to_string()).join("status"), status).unwrap();
        }
        assert!(usage(dir.path(), 12, 10).is_some());
        assert_eq!(usage(dir.path(), 20, 10), None, "a web process of another app");
        assert_eq!(usage(dir.path(), 11, 10), None, "a reused pid that is no web process");
    }

    #[test]
    fn only_a_busy_unused_web_process_that_is_still_the_same_one_is_killed_after_the_wait() {
        use std::os::unix::process::ExitStatusExt;
        use std::process::{Child, Command};
        let dir = tempfile::tempdir().unwrap();
        let sleeper = || Command::new("sleep").arg("60").spawn().unwrap();
        let set = |pid: u32, name: &str, ticks: u64, started: u64| {
            let d = dir.path().join(pid.to_string());
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("stat"), format!("{pid} ({name}) R 10 0 0 0 0 0 0 0 0 0 {ticks} 0 0 0 0 0 1 0 {started}")).unwrap();
        };
        let (t0, wait) = (Instant::now(), engine::lifecycle::STUCK_WAIT);
        let (busy, shared, reused, idle): (Child, Child, Child, Child) = (sleeper(), sleeper(), sleeper(), sleeper());
        let mut windings = Vec::new();
        for child in [&busy, &shared, &reused, &idle] {
            set(child.id(), WEB_PROCESS, 0, 500);
            windings.extend(winding(dir.path(), child.id() as i32, 10, t0));
        }
        assert_eq!(windings.len(), 4);
        assert_eq!(winding(dir.path(), 4_000_000, 10, t0), None, "no such process");
        set(busy.id(), WEB_PROCESS, 900, 500);
        set(shared.id(), WEB_PROCESS, 900, 500);
        set(reused.id(), WEB_PROCESS, 900, 501);
        set(idle.id(), WEB_PROCESS, 10, 500);
        let in_use = HashSet::from([shared.id() as i32]);
        assert_eq!(reap(dir.path(), windings.clone(), 10, t0 + wait - Duration::from_secs(1), &in_use), windings, "nothing is looked at before the wait");
        assert!(reap(dir.path(), windings, 10, t0 + wait, &in_use).is_empty());
        let [mut busy, mut shared, mut reused, mut idle] = [busy, shared, reused, idle];
        assert_eq!(busy.wait().unwrap().signal(), Some(9), "busy and unused");
        for survivor in [&mut shared, &mut reused, &mut idle] {
            assert!(survivor.try_wait().unwrap().is_none());
            survivor.kill().unwrap();
            survivor.wait().unwrap();
        }
    }

    #[test]
    fn a_winding_process_is_stuck_only_with_unchanged_start_and_a_busy_core() {
        let t0 = Instant::now();
        let before = Winding { pid: 7, started: 5, cpu_ns: 1_000_000_000, since: t0 };
        let later = t0 + Duration::from_secs(10);
        let busy = Some((5, 11_000_000_000));
        assert!(stuck(&before, busy, later, false));
        assert!(!stuck(&before, busy, later, true), "another tab uses it");
        assert!(!stuck(&before, Some((6, 11_000_000_000)), later, false), "a reused pid");
        assert!(!stuck(&before, Some((5, 2_000_000_000)), later, false), "winding down");
        assert!(!stuck(&before, None, later, false), "gone or no web process any more");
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
    fn memory_is_short_below_a_tenth_available_and_critical_below_a_twentieth() {
        let meminfo = |available: u64| format!("MemTotal:       16000000 kB\nMemFree: 1 kB\nMemAvailable:    {available} kB\n");
        assert_eq!(pressure(&meminfo(1_700_000)), Pressure::Normal);
        assert_eq!(pressure(&meminfo(1_500_000)), Pressure::Warning);
        assert_eq!(pressure(&meminfo(700_000)), Pressure::Critical);
        assert_eq!(pressure("MemTotal: 16000000 kB\n"), Pressure::Normal, "an old kernel without MemAvailable");
    }

    #[test]
    fn the_system_monitor_levels_map_to_pressure() {
        use gio::MemoryMonitorWarningLevel as Level;
        assert_eq!(warning_level(Level::Low), Pressure::Warning);
        assert_eq!(warning_level(Level::Medium), Pressure::Warning);
        assert_eq!(warning_level(Level::Critical), Pressure::Critical);
    }
}
