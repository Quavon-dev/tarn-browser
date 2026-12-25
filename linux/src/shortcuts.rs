// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;

use browser_core::shortcuts::{self as core, Keyboard, Keystrokes};
pub use browser_core::shortcuts::{Action, stored};
use nsh_core::keymap::Keystroke;
use nsh_core::platform::Os;

pub const ZOOM_IN_SHIFTED: &str = "ctrl+shift+=";
pub const FIND_NEXT: &str = "ctrl+g";
pub const FIND_PREVIOUS: &str = "ctrl+shift+g";

pub const FIXED: [(&str, &str, &str); 10] = [
    ("Tabs", "Select tab 1–8", "Ctrl+1 … Ctrl+8"),
    ("Page", "Stop loading", "Esc"),
    ("Page", "Find next", "Ctrl+G"),
    ("Page", "Find previous", "Ctrl+Shift+G"),
    ("Window", "Switch to space 1–9", "Alt+1 … Alt+9"),
    ("Window", "Enter or exit full screen", "F11"),
    ("Window", "Move between page, address field and sidebar", "F6  Shift+F6"),
    ("Window", "Close command bar, panel or pop-up", "Esc"),
    ("Window", "Undo / Redo", "Ctrl+Z  Ctrl+Shift+Z"),
    ("Window", "Quit", "Ctrl+Q"),
];

const RESERVED: [&str; 18] = [
    "ctrl+1",
    "ctrl+2",
    "ctrl+3",
    "ctrl+4",
    "ctrl+5",
    "ctrl+6",
    "ctrl+7",
    "ctrl+8",
    "ctrl+z",
    "ctrl+shift+z",
    "ctrl+x",
    "ctrl+c",
    "ctrl+v",
    "ctrl+a",
    "escape",
    ZOOM_IN_SHIFTED,
    FIND_NEXT,
    FIND_PREVIOUS,
];

pub struct Linux;

impl Keystrokes for Linux {
    fn keyboard(&self) -> Keyboard {
        Keyboard::Linux
    }

    fn offered(&self, action: Action) -> bool {
        offered(action)
    }

    fn written(&self, keys: &str) -> String {
        let keys = keys.replace("mod", "ctrl");
        canonical(&keys).map_or(keys, |k| k.to_string())
    }

    fn parse(&self, raw: &str) -> Result<String, &'static str> {
        parse_keys(raw)
    }

    fn fixed(&self, keys: &str) -> bool {
        RESERVED.iter().filter_map(|r| canonical(r)).any(|r| r.to_string() == keys)
    }

    fn display(&self, keys: &str) -> String {
        display(keys)
    }
}

pub fn offered(action: Action) -> bool {
    !matches!(
        action,
        Action::CommandBar
            | Action::StopLoading
            | Action::FindNext
            | Action::FindPrevious
            | Action::PictureInPicture
            | Action::ToggleFullScreen
            | Action::HideTarn
            | Action::HideOthers
            | Action::SelectTab(_)
            | Action::SwitchSpace(_)
    )
}

pub fn sections() -> impl Iterator<Item = (&'static str, Vec<(&'static str, Action)>)> {
    core::SECTIONS.iter().map(|(name, rows)| (*name, rows.iter().filter(|(_, a, _)| offered(*a)).map(|(l, a, _)| (*l, *a)).collect()))
}

fn canonical(text: &str) -> Option<Keystroke> {
    Keystroke::parse_with(text.trim(), false).ok().filter(|_| !text.trim().contains(char::is_whitespace))
}

pub fn parse_keys(raw: &str) -> Result<String, &'static str> {
    let keystroke = canonical(raw).ok_or("Not a key combination.")?;
    if !keystroke.modifiers.ctrl {
        return Err("Use Ctrl with the key.");
    }
    if keystroke.reserved(Os::Linux).is_some() {
        return Err("The desktop keeps this key.");
    }
    Ok(keystroke.to_string())
}

/// Keys `bind_fixed` and the desktop take beside `RESERVED` that an extension's key could name.
const TAKEN: [&str; 11] = ["alt+1", "alt+2", "alt+3", "alt+4", "alt+5", "alt+6", "alt+7", "alt+8", "alt+9", "ctrl+q", "f11"];

/// An extension command's suggested key as Linux binds it: none where Tarn binds the key itself or
/// the desktop keeps it, so every key of Tarn's wins.
pub fn extension_key(shortcut: &browser_core::tarn_ext::manifest::Shortcut, stored: &HashMap<String, String>) -> Option<String> {
    let mods = [(shortcut.primary || shortcut.control, "ctrl+"), (shortcut.alt, "alt+"), (shortcut.shift, "shift+")];
    let key = match shortcut.key.as_str() {
        "comma" => ",",
        "period" => ".",
        k => k,
    };
    let text = mods.iter().filter(|(on, _)| *on).map(|(_, m)| *m).collect::<String>() + key;
    let keys = canonical(&text).filter(|k| k.reserved(Os::Linux).is_none())?.to_string();
    let tarn = keymap(stored).into_iter().map(|(k, _)| k).chain(RESERVED.iter().chain(&TAKEN).map(|k| (*k).to_owned()));
    let mut tarn = tarn.filter_map(|k| canonical(&k).map(|k| k.to_string()));
    (!tarn.any(|k| k == keys)).then_some(keys)
}

pub fn keymap(stored: &HashMap<String, String>) -> Vec<(String, Action)> {
    core::keymap(&Linux, stored)
}

pub fn display(keys: &str) -> String {
    keys.split('+')
        .map(|part| match part {
            "ctrl" => "Ctrl".to_owned(),
            "alt" => "Alt".to_owned(),
            "shift" => "Shift".to_owned(),
            "" => "+".to_owned(),
            "pageup" => "Page Up".to_owned(),
            "pagedown" => "Page Down".to_owned(),
            key if key.chars().count() == 1 => key.to_uppercase(),
            key => {
                let mut c = key.chars();
                c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
            }
        })
        .collect::<Vec<_>>()
        .join("+")
        .replace("++", "+")
}

pub fn save(disk: &store::Store, action: Action, raw: &str) -> Result<(), String> {
    core::save(&Linux, disk, action, raw)
}

pub fn reset(disk: &store::Store, action: Option<Action>) -> Result<(), String> {
    core::reset(&Linux, disk, action)
}

pub fn ctrl_tab(disk: &store::Store) -> core::CtrlTab {
    core::ctrl_tab(&Linux, disk)
}

pub fn set_ctrl_tab(disk: &store::Store, mode: core::CtrlTab) -> Result<(), String> {
    core::set_ctrl_tab(&Linux, disk, mode)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conflict(keys: &str, action: Action, keymap: &[(String, Action)]) -> Option<&'static str> {
        core::conflict(&Linux, keys, action, keymap)
    }

    fn default(action: Action) -> String {
        core::default(&Linux, action)
    }

    #[test]
    fn keys_parse_to_one_canonical_keystroke_with_ctrl() {
        assert_eq!(parse_keys("Shift+Ctrl+T"), Ok("ctrl+shift+t".to_owned()));
        assert_eq!(parse_keys(" ctrl+alt+k "), Ok("ctrl+alt+k".to_owned()));
        assert_eq!(parse_keys("ctrl+-"), Ok("ctrl+-".to_owned()));
        assert!(parse_keys("t").is_err() && parse_keys("alt+t").is_err() && parse_keys("ctrl+k ctrl+s").is_err());
    }

    #[test]
    fn defaults_are_distinct_and_stored_keys_replace_them_unless_taken() {
        let defaults = keymap(&HashMap::new());
        let mut keys: Vec<&String> = defaults.iter().map(|(k, _)| k).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), defaults.len());
        for action in [
            Action::ToggleSplitView,
            Action::FocusNextPane,
            Action::FocusPreviousPane,
            Action::SwapPanes,
            Action::RotateSplitLayout,
            Action::RemoveFromSplitView,
            Action::TakeScreenshot,
        ] {
            assert_eq!(parse_keys(&default(action)).as_deref(), Ok(default(action).as_str()), "{action:?} can be typed back in");
        }
        assert_eq!(Action::NewTab.setting_key(), "keymap.tarn::NewTab");
        let stored = HashMap::from([
            (Action::NewTab.setting_key(), "ctrl+shift+y".to_owned()),
            (Action::Reload.setting_key(), "ctrl+w".to_owned()),
            (Action::Find.setting_key(), "ctrl+1".to_owned()),
        ]);
        let map = keymap(&stored);
        let of = |a: Action| map.iter().find(|(_, x)| *x == a).unwrap().0.clone();
        assert_eq!(of(Action::NewTab), "ctrl+shift+y");
        assert_eq!(of(Action::Reload), "ctrl+r", "taken by Close tab");
        assert_eq!(of(Action::Find), "ctrl+f", "a fixed key");
        assert_eq!(conflict("ctrl+w", Action::Reload, &map), Some("Close tab"));
        assert_eq!(conflict(&parse_keys(ZOOM_IN_SHIFTED).unwrap(), Action::NewTab, &map), Some("a fixed shortcut"));
        assert_eq!(conflict(FIND_PREVIOUS, Action::NewTab, &map), Some("a fixed shortcut"));
        assert_eq!(display("ctrl+shift+t"), "Ctrl+Shift+T");
        assert_eq!(display("alt+left"), "Alt+Left");
    }

    #[test]
    fn every_linux_default_stays_where_it_was() {
        let map = keymap(&HashMap::new());
        let of = |a: Action| map.iter().find(|(_, x)| *x == a).unwrap().0.clone();
        for (action, keys) in [
            (Action::CloseAllTabs, "ctrl+shift+k"),
            (Action::LastTab, "ctrl+9"),
            (Action::CopyMarkdownLink, "ctrl+alt+c"),
            (Action::ToggleShortcuts, "ctrl+/"),
            (Action::Back, "alt+left"),
            (Action::Forward, "alt+right"),
            (Action::ToggleReader, "ctrl+alt+e"),
            (Action::ShowHistory, "ctrl+h"),
            (Action::ToggleDownloads, "ctrl+j"),
            (Action::TakeScreenshot, "ctrl+alt+shift+s"),
            (Action::ToggleSplitView, "ctrl+alt+n"),
            (Action::RemoveFromSplitView, "ctrl+alt+w"),
            (Action::NewGroup, "ctrl+alt+g"),
            (Action::BurnerTab, "ctrl+alt+shift+n"),
            (Action::CopyCleanLink, "ctrl+alt+shift+c"),
            (Action::ToggleBookmarkBar, "ctrl+shift+b"),
            (Action::ManageBookmarks, "ctrl+alt+b"),
            (Action::NewWindow, "ctrl+n"),
            (Action::ToggleLibrary, "ctrl+shift+a"),
            (Action::Minimize, "ctrl+m"),
        ] {
            assert_eq!(of(action), keys, "{action:?}");
        }
        assert_eq!(conflict("ctrl+9", Action::NewTab, &map), Some("Select last tab"));
        assert!(FIXED.iter().all(|(section, ..)| core::SECTIONS.iter().any(|(name, _)| name == section)));
        assert!(!map.iter().any(|(_, a)| *a == Action::HideTarn), "macOS-only actions take no key here");
    }

    #[test]
    fn saving_and_resetting_go_through_the_store() {
        let disk = store::Store::open_in_memory().unwrap();
        assert!(save(&disk, Action::NewTab, "ctrl+w").unwrap_err().contains("Close tab"));
        save(&disk, Action::NewTab, "ctrl+shift+y").unwrap();
        assert_eq!(stored(&disk)["keymap.tarn::NewTab"], "ctrl+shift+y");
        save(&disk, Action::CloseTab, "ctrl+t").unwrap();
        assert!(reset(&disk, Some(Action::NewTab)).unwrap_err().contains("Close tab"));
        reset(&disk, None).unwrap();
        assert!(stored(&disk).is_empty());
    }

    #[test]
    fn an_extension_key_binds_only_where_tarn_and_the_desktop_leave_it_free() {
        let key =
            |alt: bool, shift: bool, key: &str| browser_core::tarn_ext::manifest::Shortcut { primary: !alt, alt, shift, key: key.into(), ..Default::default() };
        let canonical = |k: &str| canonical(k).map(|k| k.to_string());
        let mut stored = HashMap::new();
        assert_eq!(extension_key(&key(false, true, "y"), &stored), canonical("ctrl+shift+y"));
        assert_eq!(extension_key(&key(false, true, "comma"), &stored), canonical("ctrl+shift+,"));
        assert_eq!(extension_key(&key(false, false, "comma"), &stored), None, "Settings keeps Ctrl+,");
        for taken in [key(false, false, "t"), key(false, false, "c"), key(true, false, "1"), key(false, false, "q")] {
            assert_eq!(extension_key(&taken, &stored), None, "{taken:?}");
        }
        stored.insert("keymap.tarn::NewTab".to_owned(), "ctrl+shift+y".to_owned());
        assert_eq!(extension_key(&key(false, true, "y"), &stored), None, "a key the user gave Tarn");
        assert_eq!(extension_key(&key(false, false, "t"), &stored), canonical("ctrl+t"), "and the one it left");
    }
}
