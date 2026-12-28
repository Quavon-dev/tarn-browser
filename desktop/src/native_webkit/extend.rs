// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The extensions' scripts on GTK's thread, which holds them by store, and the gate on this one.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use engine::tarn_ext::{FrameNav, Gate, World, WorldScripts};
use tarn_webkit::data::StoreKey;
use tarn_webkit::ext;

type Worlds = BTreeMap<World, Rc<WorldScripts>>;

thread_local! {
    static STORES: RefCell<HashMap<String, Worlds>> = RefCell::default();
}

/// Changes the scripts of `store` and hands them over; every page of it says the same change.
fn change(store: &StoreKey, change: impl FnOnce(&mut Worlds) -> bool) {
    let StoreKey::Persistent(id) = store else { return };
    let changed = STORES.with_borrow_mut(|stores| {
        let worlds = stores.entry(id.clone()).or_default();
        change(worlds).then(|| worlds.values().map(|w| (**w).clone()).collect())
    });
    if let Some(worlds) = changed {
        ext::set_scripts(id.clone(), worlds);
    }
}

pub fn add(store: &StoreKey, scripts: Rc<WorldScripts>) {
    change(store, |worlds| !worlds.insert(scripts.world.clone(), scripts.clone()).is_some_and(|old| Rc::ptr_eq(&old, &scripts)));
}

pub fn remove(store: &StoreKey, world: &World) {
    change(store, |worlds| worlds.remove(world).is_some());
}

#[cfg(test)]
pub fn count(store: &StoreKey) -> usize {
    let StoreKey::Persistent(id) = store else { return 0 };
    STORES.with_borrow(|stores| stores.get(id).map_or(0, BTreeMap::len))
}

/// What may run in a frame that waits: nothing once its page is gone or has no gate.
pub fn allowed(gate: Option<Gate>, frame: &ext::Frame) -> Vec<(World, Vec<usize>)> {
    let Some(gate) = gate else { return Vec::new() };
    let nav = FrameNav { url: &frame.url, top: &frame.top, main_frame: frame.main };
    frame.worlds.iter().map(|world| (world.clone(), gate(world, &nav))).collect()
}

#[cfg(test)]
mod tests {
    use url::Url;

    use super::*;

    fn frame(url: &str, main: bool) -> ext::Frame {
        let url = Url::parse(url).unwrap();
        let worlds = ["one1", "two2"].into_iter().filter_map(World::for_install).collect();
        ext::Frame { request: 1, tab: "page-1".into(), store: "s".into(), worlds, url, top: Url::parse("https://top.test/").unwrap(), main }
    }

    #[test]
    fn a_waiting_frame_gets_what_its_pages_gate_says_for_each_world_and_nothing_without_one() {
        let gate: Gate = Rc::new(|world, nav| {
            assert_eq!(nav.top.as_str(), "https://top.test/");
            if world.install_id() == "one1" && nav.url.host_str() == Some("a.test") && !nav.main_frame { vec![0, 2] } else { Vec::new() }
        });
        let runs = |url: &str, main| allowed(Some(gate.clone()), &frame(url, main)).into_iter().map(|(_, runs)| runs).collect::<Vec<_>>();
        assert_eq!(runs("https://a.test/", false), [vec![0, 2], vec![]]);
        assert_eq!(runs("https://a.test/", true), [Vec::<usize>::new(), vec![]]);
        assert_eq!(runs("https://b.test/", false), [Vec::<usize>::new(), vec![]]);
        assert!(allowed(None, &frame("https://a.test/", false)).is_empty());
    }

    #[test]
    fn a_store_hears_only_of_scripts_that_changed_and_a_private_one_of_none() {
        let world = World::for_install("one1").unwrap();
        let scripts = |boot: &str| Rc::new(WorldScripts { world: world.clone(), bootstrap: boot.into(), scripts: Vec::new() });
        let held = |id: &str| STORES.with_borrow(|s| s.get(id).map(|w| w.values().map(|w| w.bootstrap.clone()).collect::<Vec<_>>()));
        let store = StoreKey::Persistent("a".into());
        add(&store, scripts("first"));
        add(&store, scripts("second"));
        assert_eq!(held("a").unwrap(), ["second"]);
        remove(&store, &world);
        assert_eq!(held("a").unwrap(), [""; 0]);
        add(&StoreKey::Ephemeral("p".into()), scripts("first"));
        assert!(held("p").is_none());
    }
}
