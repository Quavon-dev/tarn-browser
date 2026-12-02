// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A profile's tab loads wait, after its store opens, until its installs on Tarn's runtime are
//! loaded and their network rules attached, at most `LIMIT`, as Chrome defers navigations until
//! its rulesets are loaded. The shell holds the engine's loads; this keeps what the hold waits for.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::path::PathBuf;
use std::time::Duration;

use shield::ShieldLevel;
use store::InstalledExtension;

/// The longest a hold lasts; the shell ends it with `expire` after this.
pub const LIMIT: Duration = Duration::from_secs(5);

/// The installs whose network rules a profile's tab loads wait for when its store opens: its
/// enabled installs on Tarn's runtime; none at Lockdown, where no extension runs.
pub fn held_installs(
    rows: Vec<InstalledExtension>,
    dir: impl Fn(&InstalledExtension) -> PathBuf,
    classic_available: bool,
    level: ShieldLevel,
) -> HashSet<String> {
    if level == ShieldLevel::Lockdown {
        return HashSet::new();
    }
    rows.into_iter().filter(|r| r.enabled && super::uses_tarn_runtime(&dir(r), classic_available, r.tarn_runtime)).map(|r| r.install_id).collect()
}

/// The holds of each profile (or data store) `K`.
pub struct LoadHolds<K> {
    held: HashMap<K, Held>,
    next: u64,
}

impl<K> Default for LoadHolds<K> {
    fn default() -> Self {
        LoadHolds { held: HashMap::new(), next: 0 }
    }
}

struct Held {
    hold: u64,
    installs: HashSet<String>,
    compiling: usize,
}

impl<K: Eq + Hash + Clone> LoadHolds<K> {
    /// The store of `key` opened: an earlier hold of it ends, and with `installs` a new one
    /// begins. Returns the new hold, for `expire` after `LIMIT`.
    pub fn open(&mut self, key: K, installs: HashSet<String>) -> Option<u64> {
        self.held.remove(&key);
        if installs.is_empty() {
            return None;
        }
        self.next += 1;
        self.held.insert(key, Held { hold: self.next, installs, compiling: 0 });
        Some(self.next)
    }

    pub fn held(&self, key: &K) -> bool {
        self.held.contains_key(key)
    }

    /// The installs `done` says are loaded (or failed) no longer hold; their rule lists, compiled
    /// after this, do.
    pub fn loaded(&mut self, key: &K, done: impl Fn(&str) -> bool) {
        if let Some(held) = self.held.get_mut(key) {
            held.installs.retain(|id| !done(id));
        }
    }

    /// A rule list of `key` starts compiling; pass the returned token to `compiled`.
    pub fn compiling(&mut self, key: &K) -> Option<u64> {
        let held = self.held.get_mut(key)?;
        held.compiling += 1;
        Some(held.hold)
    }

    /// A list `compiling` counted attached or failed; one of an ended hold counts for nothing.
    pub fn compiled(&mut self, key: &K, token: Option<u64>) {
        if let Some(held) = self.held.get_mut(key).filter(|h| Some(h.hold) == token) {
            held.compiling = held.compiling.saturating_sub(1);
        }
    }

    /// Ends the hold once no list compiles and no waited-for install is still `enabled`; true
    /// when the shell should let the loads go now.
    pub fn ready(&mut self, key: &K, enabled: impl Fn(&str) -> bool) -> bool {
        let done = self.held.get(key).is_some_and(|h| h.compiling == 0 && !h.installs.iter().any(|id| enabled(id)));
        if done {
            self.held.remove(key);
        }
        done
    }

    /// `LIMIT` passed for `hold`: it ends unless a later `open` replaced it. True when the shell
    /// should let the loads go now.
    pub fn expire(&mut self, key: &K, hold: u64) -> bool {
        let current = self.held.get(key).is_some_and(|h| h.hold == hold);
        if current {
            self.held.remove(key);
        }
        current
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn a_hold_waits_for_its_installs_then_their_lists() {
        let mut holds = LoadHolds::default();
        assert_eq!(holds.open(1, HashSet::new()), None, "a profile without installs never waits");
        assert!(!holds.held(&1));
        holds.open(1, set(&["a", "b"])).unwrap();
        assert!(!holds.ready(&1, |_| true), "both installs still load");
        holds.loaded(&1, |id| id == "a");
        let token = holds.compiling(&1);
        holds.loaded(&1, |id| id == "b");
        assert!(!holds.ready(&1, |_| true), "a's list still compiles");
        holds.compiled(&1, token);
        assert!(holds.ready(&1, |_| true), "all loaded and compiled");
        assert!(!holds.held(&1) && !holds.ready(&1, |_| true), "it ends once");
    }

    #[test]
    fn an_install_turned_off_mid_hold_no_longer_holds() {
        let mut holds = LoadHolds::default();
        holds.open(1, set(&["a", "b"]));
        holds.loaded(&1, |id| id == "a");
        assert!(!holds.ready(&1, |id| id == "b"));
        assert!(holds.ready(&1, |_| false), "b was turned off or removed");
    }

    #[test]
    fn the_limit_ends_only_its_own_hold_and_a_reopen_starts_afresh() {
        let mut holds = LoadHolds::default();
        let first = holds.open("store", set(&["a"])).unwrap();
        let stale = holds.compiling(&"store");
        let second = holds.open("store", set(&["a"])).unwrap();
        assert_ne!(first, second);
        assert!(!holds.expire(&"store", first), "the first hold's timer leaves the reopened one");
        holds.compiled(&"store", stale);
        let token = holds.compiling(&"store");
        holds.compiled(&"store", stale);
        holds.loaded(&"store", |_| true);
        assert!(!holds.ready(&"store", |_| true), "a list of the ended hold does not count down the new one");
        holds.compiled(&"store", token);
        holds.open("store", set(&["a"]));
        let third = holds.open("store", set(&["a"])).unwrap();
        assert!(holds.expire(&"store", third), "the limit ends a hold still waiting");
        assert!(!holds.held(&"store"));
    }

    #[test]
    fn only_enabled_installs_on_tarns_runtime_below_lockdown_are_waited_for() {
        let tarn = tempfile::tempdir().unwrap();
        std::fs::write(
            tarn.path().join("manifest.json"),
            r#"{"manifest_version":3,"name":"T","version":"1","browser_specific_settings":{"tarn":{"runtime":1}}}"#,
        )
        .unwrap();
        let classic = tempfile::tempdir().unwrap();
        std::fs::write(classic.path().join("manifest.json"), r#"{"manifest_version":2,"name":"C","version":"1"}"#).unwrap();
        let at = |id: &str, dir: &tempfile::TempDir, enabled: bool| InstalledExtension {
            install_id: id.into(),
            path: dir.path().to_string_lossy().into_owned(),
            enabled,
            ..Default::default()
        };
        let rows = || vec![at("on", &tarn, true), at("off", &tarn, false), at("classic", &classic, true)];
        let held = |level| held_installs(rows(), super::super::runtime::row_dir, true, level);
        assert_eq!(held(ShieldLevel::Standard), set(&["on"]));
        assert!(held(ShieldLevel::Lockdown).is_empty(), "no extension runs at Lockdown, so nothing waits");
    }
}
