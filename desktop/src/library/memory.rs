//! The Memory shelf: what each tab's page costs, read again every few seconds while it is shown.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use browser_core::memory::{Cost, Samples, Usage, costs, detail};
use browser_core::tabs::TabKey;

use super::{Row, Shelf};
use crate::state::State;

const EVERY: Duration = Duration::from_secs(2);

#[derive(Default)]
pub struct Memory {
    samples: Samples,
    costs: HashMap<TabKey, Cost>,
    at: Option<Instant>,
    /// Counts readings, so the shelf is built again after each.
    pub readings: usize,
    /// What the pages use together, each process counted once.
    pub total: Option<u64>,
}

impl State {
    /// How long until the pages are read again, while the shelf shows them.
    pub fn memory_due(&self) -> Option<Duration> {
        let shown = self.library.shelf == Some(Shelf::Memory);
        shown.then(|| self.library.memory.at.map_or(Duration::ZERO, |at| EVERY.saturating_sub(at.elapsed())))
    }

    pub fn read_memory(&mut self) {
        if self.memory_due().is_none_or(|left| !left.is_zero()) {
            return;
        }
        let (mut pids, mut found) = (Vec::new(), HashMap::new());
        for (key, page) in &self.pages {
            if let Some(pid) = page.webkit().and_then(|v| v.process_id()) {
                pids.push((*key, pid));
            } else if let Some((footprint, cpu)) = page.osr().and_then(|v| v.cost()) {
                found.insert(*key, Cost { footprint, cpu: Some(cpu), sharing: 1 });
            }
        }
        let live = pids.iter().filter_map(|(_, pid)| Some((*pid, platform::memory::usage(*pid)?)));
        let live: HashMap<i32, Usage> = live.map(|(pid, u)| (pid, Usage { footprint: u.footprint, cpu_ns: u.cpu_ns })).collect();
        let memory = &mut self.library.memory;
        let used: u64 = live.values().map(|u| u.footprint).chain(found.values().map(|c| c.footprint)).sum();
        memory.total = (used > 0).then_some(used);
        memory.samples.record(live, Instant::now());
        found.extend(costs(&pids, &memory.samples));
        memory.costs = found;
        memory.at = Some(Instant::now());
        memory.readings += 1;
    }

    /// The space's tabs, the costliest first.
    pub(super) fn memory_rows(&self, query: &str) -> Vec<Row> {
        let costs = &self.library.memory.costs;
        let mut tabs = browser_core::library::open_tabs(&self.model.tabs, query);
        tabs.sort_by_key(|t| Reverse(costs.get(&self.model.key(t)).map_or(0, |c| c.footprint)));
        tabs.into_iter()
            .map(|t| {
                let key = self.model.key(t);
                let title = browser_core::command::display_title(&t.custom_title, &t.title, &t.url);
                Row::Tab { key, url: t.url.clone(), title, detail: detail(costs.get(&key).copied(), self.sleeping(key)) }
            })
            .collect()
    }
}
