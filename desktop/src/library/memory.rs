// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The Memory shelf: what each tab's page costs, read again every few seconds while it is shown.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use browser_core::memory::{Cost, Samples, Usage, costs, detail};
use browser_core::tabs::TabKey;

use super::{Row, Shelf, map};
use crate::state::State;

const EVERY: Duration = Duration::from_secs(2);

#[derive(Default)]
pub struct Memory {
    samples: Samples,
    pub(super) costs: HashMap<TabKey, Cost>,
    /// The costliest first when the shelf was opened; what comes later stands behind.
    order: Vec<TabKey>,
    pub(super) tints: HashMap<TabKey, u32>,
    pub(super) shown: Option<map::Shown>,
    /// The height of the page.
    pub(super) tall: Option<f32>,
    at: Option<Instant>,
    /// Counts readings, so the shelf is built again after each.
    pub readings: usize,
    /// What the pages use together, each process counted once.
    pub total: Option<u64>,
}

impl Memory {
    /// The shelf was opened: the pages are read at once and stand in a new order.
    pub(super) fn open(&mut self) {
        self.order.clear();
        self.at = None;
    }

    #[cfg(test)]
    pub fn set_cost(&mut self, key: TabKey, cost: Cost) {
        self.costs.insert(key, cost);
    }
}

impl State {
    /// How long until the pages are read again, while the shelf shows them.
    pub fn memory_due(&self) -> Option<Duration> {
        let shown = self.library.shelf == Some(Shelf::Memory);
        shown.then(|| self.library.memory.at.map_or(Duration::ZERO, |at| EVERY.saturating_sub(at.elapsed())))
    }

    pub fn read_memory(&mut self) {
        if self.memory_due().is_some_and(|left| left.is_zero()) {
            self.measure_pages();
        }
    }

    /// What the page uses, its part of the process where several pages share one.
    pub fn page_share(&self, key: TabKey) -> u64 {
        self.library.memory.costs.get(&key).map_or(0, |c| c.footprint / c.sharing.max(1) as u64)
    }

    pub fn measure_pages(&mut self) {
        let (mut pids, mut found) = (Vec::new(), HashMap::new());
        for (key, page) in &self.pages {
            let shown_by = page.webkit().and_then(|v| v.process_id()).or_else(|| page.osr().and_then(|v| crate::native::renderer(&v)));
            if let Some(pid) = shown_by {
                pids.push((*key, pid));
            } else if let Some((footprint, cpu)) = page.osr().and_then(|v| v.cost()) {
                found.insert(*key, Cost { footprint, cpu: Some(cpu), sharing: 1 });
            }
        }
        let processes: HashSet<i32> = pids.iter().map(|(_, pid)| *pid).collect();
        let live: HashMap<i32, Usage> = processes.into_iter().filter_map(|pid| Some((pid, crate::native::usage(pid)?))).collect();
        let memory = &mut self.library.memory;
        let used: u64 = live.values().map(|u| u.footprint).chain(found.values().map(|c| c.footprint)).sum();
        memory.samples.record(live, Instant::now());
        found.extend(costs(&pids, &memory.samples));
        self.take_costs(found, used);
    }

    pub fn take_costs(&mut self, costs: HashMap<TabKey, Cost>, used: u64) {
        let memory = &mut self.library.memory;
        let mut came: Vec<TabKey> = costs.keys().copied().filter(|key| !memory.order.contains(key)).collect();
        came.sort_by_key(|key| (Reverse(costs[key].footprint), key.id));
        memory.order.extend(came);
        memory.total = (used > 0).then_some(used);
        memory.costs = costs;
        memory.at = Some(Instant::now());
        memory.readings += 1;
        if self.library.shelf == Some(Shelf::Memory) {
            self.read_tints();
        }
    }

    /// The space's tabs: those that use memory, the costliest first as long as the shelf is open,
    /// then the others.
    pub(super) fn memory_rows(&self, query: &str) -> Vec<Row> {
        let costs = &self.library.memory.costs;
        let mut tabs = browser_core::library::open_tabs(&self.model.tabs, query);
        tabs.sort_by_key(|t| {
            let key = self.model.key(t);
            (!self.uses_memory(key), self.library.memory.order.iter().position(|k| *k == key))
        });
        tabs.into_iter()
            .map(|t| {
                let key = self.model.key(t);
                let title = browser_core::command::display_title(&t.custom_title, &t.title, &t.url);
                Row::Tab { key, url: t.url.clone(), title, detail: detail(costs.get(&key).copied(), self.sleeping(key)) }
            })
            .collect()
    }
}
