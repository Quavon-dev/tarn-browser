// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What each tab's page process costs, measured per process: an engine may run several tabs in one
//! process, and then each of them shows that process's total. The shell reads the processes.

use std::collections::{HashMap, VecDeque};
use std::hash::Hash;
use std::time::{Duration, Instant};

const WINDOW: Duration = Duration::from_secs(60);

/// One reading of a process: its memory in bytes and the CPU time it has used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Usage {
    pub footprint: u64,
    pub cpu_ns: u64,
}

/// Each process's recent samples, oldest first; one at or before the start of the window stays as
/// the baseline.
#[derive(Default)]
pub struct Samples(HashMap<i32, VecDeque<(Instant, Usage)>>);

impl Samples {
    /// Adds one sample per live process and forgets the processes not among them.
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

    pub fn latest(&self, pid: i32) -> Option<Usage> {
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
pub struct Cost {
    pub footprint: u64,
    pub cpu: Option<f64>,
    /// How many of the tabs run in the same process.
    pub sharing: usize,
}

/// Each tab's cost from its process's latest sample.
pub fn costs<K: Copy + Eq + Hash>(tabs: &[(K, i32)], samples: &Samples) -> HashMap<K, Cost> {
    let mut sharing: HashMap<i32, usize> = HashMap::new();
    for (_, pid) in tabs {
        *sharing.entry(*pid).or_default() += 1;
    }
    tabs.iter()
        .filter_map(|(key, pid)| Some((*key, Cost { footprint: samples.latest(*pid)?.footprint, cpu: samples.cpu(*pid), sharing: sharing[pid] })))
        .collect()
}

/// The library's line under a tab.
pub fn detail(cost: Option<Cost>, asleep: bool) -> String {
    let Some(cost) = cost.filter(|_| !asleep) else { return if asleep { "Sleeping" } else { "Not measured" }.into() };
    [crate::library::memory_size(cost.footprint)].into_iter().chain(besides(cost)).collect::<Vec<_>>().join(" · ")
}

/// What the line under a tab says beside its memory.
pub fn besides(cost: Cost) -> impl Iterator<Item = String> {
    let shared = (cost.sharing > 1).then(|| format!("Process shared by {} tabs", cost.sharing));
    cost.cpu.map(|cpu| format!("{cpu:.1}% CPU")).into_iter().chain(shared)
}

/// The least width and height of a tile on the `Map`, so that every page stays readable.
pub const TILE: (f32, f32) = (168.0, 62.0);
/// The room between two tiles.
pub const GAP: f32 = 8.0;

/// The pages as tiles in the order given, the larger the more memory each uses. The cuts are made
/// once and stay while the sizes change, so a tile grows or shrinks but never changes places.
#[derive(Debug, PartialEq)]
pub enum Map {
    Tile(usize),
    Cut { beside: bool, parts: Box<[Map; 2]> },
}

impl Map {
    /// The cuts for pages of these sizes in a room this wide and tall; none without a page.
    pub fn new(sizes: &[u64], (w, h): (f32, f32)) -> Option<Self> {
        let h = tall(sizes.len(), (w, h));
        (!sizes.is_empty()).then(|| Self::cut(0, &weights(sizes, (w, h)), (w, h)))
    }

    fn cut(first: usize, weights: &[f32], (w, h): (f32, f32)) -> Self {
        if weights.len() == 1 {
            return Map::Tile(first);
        }
        let all: f32 = weights.iter().sum();
        let mut before = 0.0;
        let halves = weights[..weights.len() - 1].iter().enumerate().map(|(i, weight)| {
            before += weight;
            (i + 1, before / all)
        });
        let (at, share) = halves.min_by(|a, b| (a.1 - 0.5).abs().total_cmp(&(b.1 - 0.5).abs())).unwrap_or((1, 0.5));
        // Along the longer side, unless the smaller part would only there be less than a tile.
        let small = share.min(1.0 - share);
        let [across, down] = [small * (w - GAP) >= TILE.0, small * (h - GAP) >= TILE.1];
        let beside = w >= 2.0 * TILE.0 + GAP && if across == down { w > h } else { across };
        let (room, least) = if beside { (w - GAP, TILE.0) } else { (h - GAP, TILE.1) };
        let one = (room * share).min(room - least).max(least);
        let [a, b] = [one, (room - one).max(least)].map(|part| if beside { (part, h) } else { (w, part) });
        Map::Cut { beside, parts: Box::new([Self::cut(first, &weights[..at], a), Self::cut(first + at, &weights[at..], b)]) }
    }

    fn least(&self) -> (f32, f32) {
        let Map::Cut { beside, parts } = self else { return TILE };
        let [(aw, ah), (bw, bh)] = [parts[0].least(), parts[1].least()];
        if *beside { (aw + GAP + bw, ah.max(bh)) } else { (aw.max(bw), ah + GAP + bh) }
    }

    /// Each page's tile as `[x, y, w, h]` and how tall they are together, which is more than the
    /// room where the pages are too many for it.
    pub fn tiles(&self, sizes: &[u64], (w, h): (f32, f32)) -> (Vec<[f32; 4]>, f32) {
        let h = tall(sizes.len(), (w, h)).max(self.least().1);
        let mut tiles = vec![[0.0; 4]; sizes.len()];
        self.lay(&weights(sizes, (w, h)), [0.0, 0.0, w, h], &mut tiles);
        (tiles, h)
    }

    fn lay(&self, weights: &[f32], [x, y, w, h]: [f32; 4], tiles: &mut [[f32; 4]]) {
        let (beside, parts) = match self {
            Map::Tile(at) => return tiles[*at] = [x, y, w, h],
            Map::Cut { beside, parts } => (*beside, parts),
        };
        let [a, b] = [parts[0].weight(weights), parts[1].weight(weights)];
        let along = |(w, h): (f32, f32)| if beside { w } else { h };
        let room = along((w, h)) - GAP;
        let one = (room * a / (a + b)).min(room - along(parts[1].least())).max(along(parts[0].least()));
        let (first, second) = if beside { ([x, y, one, h], [x + one + GAP, y, room - one, h]) } else { ([x, y, w, one], [x, y + one + GAP, w, room - one]) };
        parts[0].lay(weights, first, tiles);
        parts[1].lay(weights, second, tiles);
    }

    fn weight(&self, weights: &[f32]) -> f32 {
        match self {
            Map::Tile(at) => weights[*at],
            Map::Cut { parts, .. } => parts[0].weight(weights) + parts[1].weight(weights),
        }
    }
}

/// The height the tiles get: the room's, or more so that each of `count` has twice its least area.
fn tall(count: usize, (w, h): (f32, f32)) -> f32 {
    h.max(count as f32 * 2.0 * TILE.0 * TILE.1 / w.max(TILE.0))
}

/// What each page counts for: its size, but at least what fills the smallest tile.
fn weights(sizes: &[u64], (w, h): (f32, f32)) -> Vec<f32> {
    let all: f32 = sizes.iter().map(|size| *size as f32).sum::<f32>().max(1.0);
    let least = all * (TILE.0 * TILE.1 / (w * h).max(1.0)).min(1.0);
    sizes.iter().map(|size| (*size as f32).max(least)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usage(footprint: u64, cpu_ns: u64) -> Usage {
        Usage { footprint, cpu_ns }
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

    const ROOM: (f32, f32) = (1020.0, 646.0);

    fn map(sizes: &[u64], room: (f32, f32)) -> (Vec<[f32; 4]>, f32) {
        let (tiles, tall) = Map::new(sizes, room).unwrap().tiles(sizes, room);
        for (i, [x, y, w, h]) in tiles.iter().copied().enumerate() {
            assert!(w >= TILE.0 - 0.1 && h >= TILE.1 - 0.1, "{i} of {}: {w} x {h}", sizes.len());
            assert!(x >= 0.0 && y >= 0.0 && x + w <= room.0 + 0.1 && y + h <= tall + 0.1, "{i} of {} lies inside", sizes.len());
            for [bx, by, bw, bh] in &tiles[i + 1..] {
                assert!(x + w <= bx + 0.1 || bx + bw <= x + 0.1 || y + h <= by + 0.1 || by + bh <= y + 0.1, "{i} of {} lies alone", sizes.len());
            }
        }
        (tiles, tall)
    }

    #[test]
    fn a_pages_tile_is_as_large_as_its_share_of_the_memory() {
        let sizes = [148, 112, 84, 46, 22].map(|mb: u64| mb << 20);
        let (tiles, tall) = map(&sizes, ROOM);
        assert_eq!(tall, ROOM.1);
        for (size, [_, _, w, h]) in sizes.iter().zip(&tiles) {
            let (share, area) = (*size as f32 / (412 << 20) as f32, w * h / (ROOM.0 * ROOM.1));
            assert!((area / share - 1.0).abs() < 0.1, "{share} of the memory has {area} of the room");
        }
        assert_eq!(map(&[5], ROOM).0, [[0.0, 0.0, ROOM.0, ROOM.1]], "one page has it all");
        assert_eq!(Map::new(&[], ROOM), None);
    }

    #[test]
    fn tiny_and_unknown_pages_and_very_many_keep_a_tile_each() {
        let mut one_large = vec![1 << 20; 30];
        one_large[0] = 4 << 30;
        for room in [ROOM, (438.0, 300.0), (168.0, 200.0)] {
            assert!(map(&one_large, room).1 >= room.1);
            assert_eq!(map(&[300 << 20, 0, 1], room).0.len(), 3);
            let same = map(&[0; 4], room).0.iter().map(|[_, _, w, h]| w * h).collect::<Vec<_>>();
            assert!(same.iter().all(|area| area / same[0] > 0.8 && area / same[0] < 1.25), "{same:?}");
            assert!(map(&[1 << 28; 200], room).1 > room.1, "more than fit go on below");
        }
    }

    #[test]
    fn a_tile_keeps_its_place_while_the_sizes_change() {
        let (before, after) = ([400, 300, 200, 100, 50, 10], [20, 900, 10, 300, 1, 700]);
        let map = Map::new(&before, ROOM).unwrap();
        let (a, b) = (map.tiles(&before, ROOM).0, map.tiles(&after, ROOM).0);
        let beside = |tiles: &[[f32; 4]], i: usize, j: usize| [tiles[i][0] + tiles[i][2] <= tiles[j][0], tiles[i][1] + tiles[i][3] <= tiles[j][1]];
        for (i, j) in (0..6).flat_map(|i| (0..6).map(move |j| (i, j))) {
            let kept = beside(&a, i, j).into_iter().zip(beside(&b, i, j)).any(|(a, b)| a && b);
            assert!(i >= j || kept, "{i} stays left of or above {j}");
        }
        assert!(b[1][2] * b[1][3] > a[1][2] * a[1][3] && b[0][2] * b[0][3] < a[0][2] * a[0][3]);
    }

    #[test]
    fn details_read_like_activity_monitor() {
        assert_eq!(crate::library::memory_size(312 << 20), "312 MB");
        assert_eq!(crate::library::memory_size(1500 << 20), "1.5 GB");
        let cost = Cost { footprint: 200 << 20, cpu: Some(3.04), sharing: 1 };
        assert_eq!(detail(Some(cost), false), "200 MB · 3.0% CPU");
        assert_eq!(detail(Some(Cost { cpu: None, sharing: 3, ..cost }), false), "200 MB · Process shared by 3 tabs");
        assert_eq!(detail(None, false), "Not measured");
        assert_eq!(detail(Some(cost), true), "Sleeping");
    }
}
