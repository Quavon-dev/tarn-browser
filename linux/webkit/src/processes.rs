// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The web processes of this app, and what each costs, as `/proc` tells it.

use std::collections::{HashMap, HashSet};
use std::path::Path;

const TICK_NS: u64 = 10_000_000;
const WEB_PROCESS: &str = "WebKitWebProces";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Usage {
    pub footprint: u64,
    pub cpu_ns: u64,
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
}
