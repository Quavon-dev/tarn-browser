// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tarn's shortcuts on a tablet's hardware keyboard, rebound with the shared keymap
//! (`browser_core::shortcuts`): keys are kept in nsh-core's canonical text (`ctrl+alt+shift+cmd+k`).

use browser_core::shortcuts::{self, Action, Keyboard, Keystrokes, SELECTABLE_TABS, SWITCHABLE_SPACES};
use nsh_core::keymap::Keystroke;
use nsh_core::platform::Os;

/// Editing keys, the find bar's keys and Esc, which Tarn's own bindings never take.
const RESERVED: [&str; 9] = ["mod+z", "mod+shift+z", "mod+x", "mod+c", "mod+v", "mod+a", "mod+g", "mod+shift+g", "escape"];

pub struct HardwareKeys {
    pub os: Os,
    /// Whether `mod` is ⌘, as on an Apple keyboard.
    pub apple: bool,
    pub offered: fn(Action) -> bool,
}

impl HardwareKeys {
    fn canonical(&self, text: &str) -> Option<Keystroke> {
        let text = text.trim();
        Keystroke::parse_with(text, self.apple).ok().filter(|_| !text.contains(char::is_whitespace))
    }

    /// The fixed keys: editing, Esc, and the numbered tab and space keys.
    fn taken(&self) -> impl Iterator<Item = String> + '_ {
        let numbered = (1..=SELECTABLE_TABS).map(Action::SelectTab).chain((1..=SWITCHABLE_SPACES).map(Action::SwitchSpace));
        RESERVED.iter().map(|k| (*k).to_owned()).chain(numbered.filter_map(|a| shortcuts::default_keys(a, self.keyboard()))).map(|k| self.written(&k))
    }

    /// What to type, such as `cmd+shift+y`.
    pub fn example(&self) -> &'static str {
        if self.apple { "cmd+shift+y" } else { "ctrl+shift+y" }
    }
}

impl Keystrokes for HardwareKeys {
    fn keyboard(&self) -> Keyboard {
        if self.apple { Keyboard::Apple } else { Keyboard::Other }
    }

    fn offered(&self, action: Action) -> bool {
        (self.offered)(action)
    }

    fn written(&self, keys: &str) -> String {
        self.canonical(keys).map_or_else(|| keys.to_owned(), |k| k.to_string())
    }

    fn parse(&self, raw: &str) -> Result<String, &'static str> {
        let keys = self.canonical(raw).ok_or("Not a key combination.")?;
        if !(if self.apple { keys.modifiers.cmd } else { keys.modifiers.ctrl }) {
            return Err(if self.apple { "Use ⌘ with the key." } else { "Use Ctrl with the key." });
        }
        if keys.reserved(self.os).is_some() {
            return Err("The system keeps this key.");
        }
        Ok(keys.to_string())
    }

    fn fixed(&self, keys: &str) -> bool {
        let keys = self.written(keys);
        self.taken().any(|t| t == keys)
    }

    fn display(&self, keys: &str) -> String {
        let keys = self.written(keys);
        let keys = if self.apple { keys.replace("cmd", "mod") } else { keys };
        shortcuts::shown(&keys, self.keyboard())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use browser_core::shortcuts::{default, keymap, reset, save, stored};
    use store::Store;

    fn ipad() -> HardwareKeys {
        HardwareKeys { os: Os::Ios, apple: true, offered: |a| !matches!(a, Action::NewWindow | Action::HideTarn | Action::HideOthers | Action::Minimize) }
    }

    fn android() -> HardwareKeys {
        HardwareKeys { os: Os::Android, apple: false, ..ipad() }
    }

    #[test]
    fn typed_keys_become_one_canonical_keystroke_with_the_primary_modifier() {
        let (ipad, android) = (ipad(), android());
        assert_eq!(ipad.parse(" Shift+Cmd+Y "), Ok("shift+cmd+y".to_owned()));
        assert_eq!(ipad.parse("mod+shift+y"), Ok("shift+cmd+y".to_owned()));
        assert_eq!(android.parse("mod+shift+y"), Ok("ctrl+shift+y".to_owned()));
        assert_eq!(ipad.parse("ctrl+y"), Err("Use ⌘ with the key."));
        assert_eq!(android.parse("alt+y"), Err("Use Ctrl with the key."));
        assert_eq!(ipad.parse("cmd+q"), Err("The system keeps this key."));
        assert_eq!(android.parse("ctrl+q"), Err("The system keeps this key."));
        assert!(ipad.parse("cmd+k cmd+s").is_err() && ipad.parse("").is_err());
    }

    #[test]
    fn the_numbered_and_editing_keys_stay_fixed() {
        for keys in [ipad(), android()] {
            let tab = keys.written(&shortcuts::default_keys(Action::SelectTab(3), keys.keyboard()).unwrap());
            let space = keys.written(&shortcuts::default_keys(Action::SwitchSpace(2), keys.keyboard()).unwrap());
            assert!(
                keys.fixed(&tab)
                    && keys.fixed(&space)
                    && keys.fixed(&keys.written("mod+c"))
                    && keys.fixed(&keys.written("mod+shift+g"))
                    && keys.fixed("escape")
            );
            assert!(!keys.fixed(&keys.written("mod+shift+y")));
        }
    }

    #[test]
    fn keys_show_as_the_keyboard_labels_them() {
        assert_eq!(ipad().display("shift+cmd+y"), "⇧⌘Y");
        assert_eq!(android().display("ctrl+shift+y"), "Ctrl+Shift+Y");
    }

    #[test]
    fn a_saved_key_replaces_the_default_and_a_taken_one_is_refused() {
        let keys = ipad();
        let disk = Store::open_in_memory().unwrap();
        assert_eq!(save(&keys, &disk, Action::NewTab, "cmd+shift+y"), Ok(()));
        let map = keymap(&keys, &stored(&disk));
        assert!(map.contains(&("shift+cmd+y".to_owned(), Action::NewTab)));
        let reload = default(&keys, Action::Reload);
        assert_eq!(save(&keys, &disk, Action::NewTab, &reload), Err(format!("{} is already used by Reload.", keys.display(&reload))));
        assert_eq!(save(&keys, &disk, Action::NewTab, "cmd+1"), Err("⌘1 is already used by a fixed shortcut.".to_owned()));
        assert_eq!(reset(&keys, &disk, Some(Action::NewTab)), Ok(()));
        assert!(keymap(&keys, &stored(&disk)).contains(&(default(&keys, Action::NewTab), Action::NewTab)));
    }
}
