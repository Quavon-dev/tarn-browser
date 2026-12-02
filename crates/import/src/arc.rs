// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde_json::Value;

use crate::{Bookmark, Error, MAX_DEPTH, Result, Sidebar, Space, read_json, title, web_url};

const MAX_FILE: u64 = 64 * 1024 * 1024;
const MAX_ITEMS: usize = 50_000;
const MAX_SPACES: usize = 100;

/// Reads Arc's `StorableSidebar.json`: the pinned tabs and folders of each space that belongs
/// to the profile folder `profile`, and that profile's Favorites. Unpinned tabs are left out.
pub(crate) fn sidebar(path: &Path, profile: &str) -> Result<Sidebar> {
    let json = read_json(path, MAX_FILE, "sidebar", "sidebar file too large")?;
    let container = json
        .pointer("/sidebar/containers")
        .and_then(Value::as_array)
        .and_then(|c| c.iter().find(|c| c.get("spaces").is_some() && c.get("items").is_some()))
        .ok_or(Error::Format("sidebar"))?;
    let mut out = Sidebar::default();
    let list = |key: &str| container.get(key).and_then(Value::as_array).into_iter().flatten().filter(|v| v.is_object());
    let mut tree = Tree { items: HashMap::new(), by_parent: HashMap::new(), seen: HashSet::new() };
    for item in list("items") {
        match item.get("id").and_then(Value::as_str) {
            Some(id) if tree.items.len() < MAX_ITEMS => {
                tree.items.insert(id, item);
                if let Some(parent) = item.get("parentID").and_then(Value::as_str) {
                    tree.by_parent.entry(parent).or_default().push(id);
                }
            }
            _ => out.spaces.skipped += 1,
        }
    }
    let mut n = 0;
    for space in list("spaces") {
        if !owned_by(space.get("profile"), profile) {
            continue;
        }
        n += 1;
        let Some(pinned) = container_id(space.get("newContainerIDs").or_else(|| space.get("containerIDs")), |m| is_key(m, "pinned")) else { continue };
        if out.spaces.items.len() == MAX_SPACES {
            out.spaces.skipped += 1;
            continue;
        }
        let pinned = tree.children(pinned, 0, &mut out.spaces.skipped);
        let name = space.get("title").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()).map_or_else(|| format!("Space {n}"), str::to_owned);
        let icon = space.pointer("/customInfo/iconType/emoji_v2").and_then(Value::as_str).unwrap_or_default();
        out.spaces.items.push(Space { title: title(name), icon: icon.chars().take(16).collect(), pinned });
    }
    if let Some(id) = container_id(container.get("topAppsContainerIDs"), |m| owned_by(Some(m), profile)) {
        out.favorites = tree.children(id, 0, &mut out.spaces.skipped);
    }
    Ok(out)
}

/// Arc stores a list of containers as markers each followed by its id; the id after the first
/// marker `wanted` accepts.
fn container_id(ids: Option<&Value>, wanted: impl Fn(&Value) -> bool) -> Option<&str> {
    let ids = ids?.as_array()?;
    ids.windows(2).find(|w| w[1].is_string() && wanted(&w[0])).and_then(|w| w[1].as_str())
}

/// A marker that is the string `key` or an object with that key.
fn is_key(marker: &Value, key: &str) -> bool {
    marker.as_str() == Some(key) || marker.get(key).is_some()
}

/// Whether a space's or the Favorites' profile marker names the profile folder `profile`; a
/// missing or `default` marker is the `Default` folder's.
fn owned_by(marker: Option<&Value>, profile: &str) -> bool {
    match marker.and_then(|m| m.pointer("/custom/_0/directoryBasename")).and_then(Value::as_str) {
        Some(dir) => dir == profile,
        None => profile == "Default" && marker.is_none_or(|m| is_key(m, "default")),
    }
}

struct Tree<'a> {
    items: HashMap<&'a str, &'a Value>,
    /// Item ids by `parentID`, in file order.
    by_parent: HashMap<&'a str, Vec<&'a str>>,
    /// Each item is expanded once, so repeated ids or cycles in a crafted file stay linear.
    seen: HashSet<&'a str>,
}

impl<'a> Tree<'a> {
    /// The children of `id` in the order its `childrenIds` gives, or in file order by `parentID`.
    fn children(&mut self, id: &str, depth: usize, skipped: &mut usize) -> Vec<Bookmark> {
        let listed = self.items.get(id).copied().and_then(|i| i.get("childrenIds")).and_then(Value::as_array);
        let ids: Vec<&'a str> = match listed {
            Some(ids) => ids.iter().filter_map(Value::as_str).collect(),
            None => self.by_parent.get(id).cloned().unwrap_or_default(),
        };
        let mut out = Vec::new();
        for child in ids {
            self.node(child, depth, skipped, &mut out);
        }
        out
    }

    /// Adds item `id` to `out`: a tab, a folder, or the tabs of another container such as a split
    /// view, in the container's place.
    fn node(&mut self, id: &'a str, depth: usize, skipped: &mut usize, out: &mut Vec<Bookmark>) {
        let Some(item) = self.items.get(id).copied().filter(|_| self.seen.insert(id)) else {
            *skipped += 1;
            return;
        };
        let named = item.get("title").and_then(Value::as_str);
        let container = item.get("childrenIds").is_some() || self.by_parent.contains_key(id);
        match item.pointer("/data/tab") {
            Some(tab) => match tab.get("savedURL").and_then(Value::as_str).filter(|u| web_url(u)) {
                Some(url) => {
                    let name = named.filter(|t| !t.trim().is_empty()).or_else(|| tab.get("savedTitle").and_then(Value::as_str));
                    out.push(Bookmark::Url { title: title(name.unwrap_or_default().to_owned()), url: url.to_owned() });
                }
                None => *skipped += 1,
            },
            None if depth < MAX_DEPTH && item.pointer("/data/list").is_some() => {
                let children = self.children(id, depth + 1, skipped);
                out.push(Bookmark::Folder { title: title(named.unwrap_or_default().to_owned()), children });
            }
            None if depth < MAX_DEPTH && container => {
                let children = self.children(id, depth + 1, skipped);
                out.extend(children);
            }
            None => *skipped += 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(title: &str, url: &str) -> Bookmark {
        Bookmark::Url { title: title.into(), url: url.into() }
    }

    fn folder(title: &str, children: Vec<Bookmark>) -> Bookmark {
        Bookmark::Folder { title: title.into(), children }
    }

    fn read(json: &str, profile: &str) -> Result<Sidebar> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("StorableSidebar.json");
        std::fs::write(&path, json).unwrap();
        sidebar(&path, profile)
    }

    const SIDEBAR: &str = r#"{"sidebar":{"containers":[{"global":{}},{
        "topAppsContainerIDs":[{"default":true},"fav",{"custom":{"_0":{"directoryBasename":"Profile 2"}}},"fav2"],
        "spaces":["s1",{"id":"s1","title":"Work","profile":{"default":true},"customInfo":{"iconType":{"emoji_v2":"💼"}},
                        "newContainerIDs":[{"unpinned":{}},"u1",{"pinned":{}},"p1"]},
                  "s2",{"id":"s2","title":"","containerIDs":["unpinned","u2","pinned","p2"]},
                  "s3",{"id":"s3","title":"Other","profile":{"custom":{"_0":{"directoryBasename":"Profile 2"}}},"newContainerIDs":[{"pinned":{}},"p3"]}],
        "items":["p1",{"id":"p1","childrenIds":["t2","f1","sv","t1"],"data":{"itemContainer":{}}},
                 {"id":"sv","parentID":"p1","childrenIds":["t9"],"data":{"splitView":{}}},
                 {"id":"t9","parentID":"sv","title":"S","data":{"tab":{"savedURL":"https://s.test/"}}},
                 {"id":"t1","parentID":"p1","title":null,"data":{"tab":{"savedURL":"https://a.test/","savedTitle":"A"}}},
                 {"id":"f1","parentID":"p1","title":"Docs","childrenIds":["t3","t4","f1"],"data":{"list":{}}},
                 {"id":"t2","parentID":"p1","title":"Named","data":{"tab":{"savedURL":"https://b.test/","savedTitle":"B"}}},
                 {"id":"t3","parentID":"f1","title":"C","data":{"tab":{"savedURL":"https://c.test/"}}},
                 {"id":"t4","parentID":"f1","title":"J","data":{"tab":{"savedURL":"javascript:alert(1)"}}},
                 {"id":"u1x","parentID":"u1","title":"Unpinned","data":{"tab":{"savedURL":"https://u.test/"}}},
                 {"id":"t5","parentID":"p2","title":"E","data":{"tab":{"savedURL":"https://e.test/"}}},
                 {"id":"a5","parentID":"p2","title":"E2","data":{"tab":{"savedURL":"https://e2.test/"}}},
                 {"id":"t6","parentID":"p3","title":"O","data":{"tab":{"savedURL":"https://o.test/"}}},
                 {"id":"t7","parentID":"fav","title":"F","data":{"tab":{"savedURL":"https://f.test/"}}},
                 {"id":"t8","parentID":"fav2","title":"G","data":{"tab":{"savedURL":"https://g.test/"}}}]}]}}"#;

    #[test]
    fn reads_each_spaces_pinned_tree_in_order() {
        let s = read(SIDEBAR, "Default").unwrap();
        assert_eq!(s.spaces.items.len(), 2, "the other profile's space is left out");
        let work = &s.spaces.items[0];
        assert_eq!((work.title.as_str(), work.icon.as_str()), ("Work", "💼"));
        assert_eq!(
            work.pinned,
            [url("Named", "https://b.test/"), folder("Docs", vec![url("C", "https://c.test/")]), url("S", "https://s.test/"), url("A", "https://a.test/")],
            "a split view's tabs keep its place"
        );
        assert_eq!(s.spaces.items[1].title, "Space 2", "an untitled space gets a name");
        assert_eq!(
            s.spaces.items[1].pinned,
            [url("E", "https://e.test/"), url("E2", "https://e2.test/")],
            "the old container list is read too, and parentID children keep file order"
        );
        assert_eq!(s.favorites, [url("F", "https://f.test/")]);
        assert_eq!(s.spaces.skipped, 2, "the javascript: tab and the folder that holds itself");
    }

    #[test]
    fn another_profile_gets_only_its_own_spaces() {
        let s = read(SIDEBAR, "Profile 2").unwrap();
        assert_eq!(s.spaces.items.len(), 1);
        assert_eq!(s.spaces.items[0].pinned, [url("O", "https://o.test/")]);
        assert_eq!(s.favorites, [url("G", "https://g.test/")]);
    }

    #[test]
    fn repeated_ids_and_cycles_stay_linear() {
        let mut items = String::new();
        for i in 0..200 {
            items.push_str(&format!(r#"{{"id":"f{i}","title":"f","childrenIds":["f{}","f0","f{i}"],"data":{{"list":{{}}}}}},"#, i + 1));
        }
        let json = format!(
            r#"{{"sidebar":{{"containers":[{{"spaces":[{{"title":"S","newContainerIDs":[{{"pinned":{{}}}},"p"]}}],
               "items":[{items}{{"id":"p","childrenIds":["f0","f0"]}}]}}]}}}}"#
        );
        let s = read(&json, "Default").unwrap();
        let mut depth = 0;
        let mut node = &s.spaces.items[0].pinned[0];
        while let Bookmark::Folder { children, .. } = node {
            depth += 1;
            let Some(next) = children.first() else { break };
            node = next;
        }
        assert_eq!(depth, MAX_DEPTH);
    }

    /// Reads the sidebar of every local Arc profile: `cargo test -p import arc -- --ignored --nocapture`.
    #[test]
    #[ignore = "reads the local browser profile"]
    fn reads_a_real_sidebar() {
        fn count(nodes: &[Bookmark]) -> (usize, usize) {
            nodes.iter().fold((0, 0), |(tabs, folders), n| match n {
                Bookmark::Url { .. } => (tabs + 1, folders),
                Bookmark::Folder { children, .. } => {
                    let (t, f) = count(children);
                    (tabs + t, folders + f + 1)
                }
            })
        }
        let arcs: Vec<_> = crate::sources(&std::env::home_dir().unwrap()).into_iter().filter(|s| s.browser == crate::Browser::Arc).collect();
        assert!(!arcs.is_empty(), "an Arc profile");
        for source in arcs {
            let s = source.sidebar().unwrap().unwrap();
            let spaces: Vec<_> = s.spaces.items.iter().map(|sp| count(&sp.pinned)).collect();
            println!("{}: spaces (tabs, folders) {spaces:?}, {} skipped, {} favorites", source.label, s.spaces.skipped, s.favorites.len());
        }
    }

    #[test]
    fn spaces_past_the_cap_are_skipped_unread() {
        let spaces: Vec<String> = (0..=MAX_SPACES).map(|i| format!(r#"{{"title":"S{i}","newContainerIDs":[{{"pinned":{{}}}},"p{i}"]}}"#)).collect();
        let items: Vec<String> =
            (0..=MAX_SPACES).map(|i| format!(r#"{{"id":"t{i}","parentID":"p{i}","data":{{"tab":{{"savedURL":"javascript:{i}"}}}}}}"#)).collect();
        let json = format!(r#"{{"sidebar":{{"containers":[{{"spaces":[{}],"items":[{}]}}]}}}}"#, spaces.join(","), items.join(","));
        let s = read(&json, "Default").unwrap();
        assert_eq!(s.spaces.items.len(), MAX_SPACES);
        assert_eq!(s.spaces.skipped, MAX_SPACES + 1, "each kept space's bad tab, and the space past the cap without its tab");
    }

    #[test]
    fn a_file_without_spaces_is_a_format_error() {
        assert_eq!(read("{}", "Default").unwrap_err(), Error::Format("sidebar"));
        assert_eq!(read("not json", "Default").unwrap_err(), Error::Format("sidebar"));
    }
}
