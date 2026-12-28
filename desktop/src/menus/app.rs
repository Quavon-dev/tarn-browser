// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Every command as one menu, where the system has no menu bar: a submenu for each of its menus.

use rune::{MenuItem, MenuLocation};

use super::*;

/// The button the menu hangs from.
pub const ANCHOR: &str = "app-menu";
const WIDTH: f32 = 290.0;

/// Whether the system leaves it to the window to show the app's menus.
pub fn needed() -> bool {
    !cfg!(target_os = "macos")
}

type Picks = Vec<Rc<MenuItem<State>>>;

fn entries(s: &State, items: Vec<MenuItem<State>>, picks: &mut Picks) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    let line = |out: &mut Vec<Entry>| {
        if out.last().is_some_and(|e| !matches!(e, Entry::Separator)) {
            out.push(Entry::Separator);
        }
    };
    for item in items {
        if item.is_separator() {
            line(&mut out);
        } else if let Some(inside) = item.children() {
            line(&mut out);
            out.push(Entry::Header(item.title().to_owned()));
            out.extend(entries(s, inside.to_vec(), picks));
            line(&mut out);
        } else {
            let keys = keys::specs().find(|spec| spec.id == item.item_id()).and_then(|spec| s.bindings.get(spec.command));
            let entry = Item::new(picks.len().to_string(), item.title()).keys(keys).checked(item.is_checked()).enabled(item.is_enabled());
            out.push(Entry::Item(entry));
            picks.push(Rc::new(item));
        }
    }
    if matches!(out.last(), Some(Entry::Separator)) {
        out.pop();
    }
    out
}

/// The menus by name, the app's own first, with what each entry does.
fn menus(s: &State) -> Vec<(String, Vec<Entry>, Picks)> {
    let mut menus: Vec<(String, Vec<MenuItem<State>>)> = Vec::new();
    for item in crate::menubar::items(s) {
        let name = match item.location() {
            MenuLocation::App => "Tarn",
            MenuLocation::Named(name) => name,
            _ => continue,
        };
        match menus.iter_mut().find(|(menu, _)| menu == name) {
            Some((_, items)) => items.push(item),
            None => menus.push((name.to_owned(), vec![item])),
        }
    }
    menus
        .into_iter()
        .map(|(name, items)| {
            let mut picks = Vec::new();
            let entries = entries(s, items, &mut picks);
            (name, entries, picks)
        })
        .collect()
}

pub fn show(s: &mut State, anchor: &str, tx: &mut Tx) {
    let rows = menus(s).into_iter().map(|(name, entries, picks)| {
        Entry::Item(Item::new(&*name, &*name).submenu(entries, move |s, picked, tx| {
            if let Some(item) = picked.parse().ok().and_then(|i: usize| picks.get(i)) {
                item.invoke(s, tx);
            }
        }))
    });
    open(s, tx, anchor, Side::Bottom, Align::Start, WIDTH, rows.collect(), |_, _, _| {});
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_holds_every_entry_of_the_menu_bar_with_its_keys() {
        fn leaves(items: &[MenuItem<State>]) -> usize {
            items.iter().map(|i| i.children().map_or(usize::from(!i.is_separator()), leaves)).sum()
        }
        let s = crate::state::tests::fresh();
        let bar: Vec<_> = crate::menubar::items(&s).into_iter().filter(|i| *i.location() != MenuLocation::Dock).collect();
        let menus = menus(&s);
        assert_eq!(menus.iter().map(|m| m.2.len()).sum::<usize>(), leaves(&bar));
        assert_eq!(menus.iter().map(|m| &*m.0).collect::<Vec<_>>(), ["Tarn", "File", "Edit", "View", "Tabs", "Bookmarks", "History", "Extensions", "Window"]);
        let new_tab = menus[1].1.iter().find_map(|e| if let Entry::Item(it) = e { (it.title == "New Tab").then_some(it) } else { None }).unwrap();
        assert_eq!(new_tab.keys, Some(keys::label("mod+t")));
        for (name, entries, _) in &menus {
            let twice = entries.windows(2).any(|w| matches!(w, [Entry::Separator, Entry::Separator]));
            assert!(!twice && !matches!(entries.first(), Some(Entry::Separator)) && !matches!(entries.last(), Some(Entry::Separator)), "{name}");
        }
    }
}
