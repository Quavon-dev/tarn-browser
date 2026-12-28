// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::os::fd::OwnedFd;

use rustix::fs::{MemfdFlags, SealFlags};

/// A key as the page sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Enter,
    Tab,
    Escape,
    Backspace,
    Delete,
    Insert,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Menu,
    /// F1 to F24.
    F(u8),
}

/// The rows of a US keyboard, by their first key code.
const ROWS: [(u32, &str, &str); 4] =
    [(2, "1234567890-=", "!@#$%^&*()_+"), (16, "qwertyuiop[]", "QWERTYUIOP{}"), (30, "asdfghjkl;'`", "ASDFGHJKL:\"~"), (43, "\\zxcvbnm,./", "|ZXCVBNM<>?")];
/// Where the keys for characters no US keyboard has begin, above every real key.
const EXTRA: u32 = 1000;
/// More characters than this come as text instead.
const MAX_EXTRA: usize = 500;
/// xkb counts keys from 8, Wayland from 0.
const XKB_FIRST: u32 = 8;

/// A US keyboard, with one more key for each other character typed so far: the layout that made the
/// character is the system's business, the page is told the character itself.
#[derive(Default)]
pub struct Keymap {
    extra: Vec<char>,
}

impl Keymap {
    /// The code of `key`, whether it takes Shift, and whether the keymap grew for it.
    pub fn code(&mut self, key: Key) -> Option<(u32, bool, bool)> {
        let plain = |code| Some((code, false, false));
        match key {
            Key::Char(' ') => plain(57),
            Key::Char(c) => {
                let row = |shifted: bool| {
                    ROWS.iter().find_map(|(first, low, high)| Some(first + (if shifted { high } else { low }).chars().position(|k| k == c)? as u32))
                };
                if let Some(code) = row(false) {
                    return plain(code);
                }
                if let Some(code) = row(true) {
                    return Some((code, true, false));
                }
                if c.is_control() {
                    return None;
                }
                let known = self.extra.iter().position(|k| *k == c);
                if known.is_none() && self.extra.len() == MAX_EXTRA {
                    return None;
                }
                let at = known.unwrap_or_else(|| {
                    self.extra.push(c);
                    self.extra.len() - 1
                });
                Some((EXTRA + at as u32, false, known.is_none()))
            }
            Key::Enter => plain(28),
            Key::Tab => plain(15),
            Key::Escape => plain(1),
            Key::Backspace => plain(14),
            Key::Delete => plain(111),
            Key::Insert => plain(110),
            Key::Left => plain(105),
            Key::Right => plain(106),
            Key::Up => plain(103),
            Key::Down => plain(108),
            Key::Home => plain(102),
            Key::End => plain(107),
            Key::PageUp => plain(104),
            Key::PageDown => plain(109),
            Key::Menu => plain(127),
            Key::F(n @ 1..=10) => plain(58 + u32::from(n)),
            Key::F(n @ 11..=12) => plain(76 + u32::from(n)),
            Key::F(n @ 13..=24) => plain(170 + u32::from(n)),
            Key::F(_) => None,
        }
    }

    fn text(&self) -> String {
        let keys: String = (0..self.extra.len()).map(|i| format!("<T{i}> = {};", EXTRA + XKB_FIRST + i as u32)).collect();
        let symbols: String = self.extra.iter().enumerate().map(|(i, c)| format!("key <T{i}> {{ [ U{:04X} ] }};", u32::from(*c))).collect();
        format!(
            "xkb_keymap {{ xkb_keycodes {{ include \"evdev+aliases(qwerty)\" {keys} }}; xkb_types {{ include \"complete\" }}; \
             xkb_compat {{ include \"complete\" }}; xkb_symbols {{ include \"pc+us+inet(evdev)\" {symbols} }}; }};\0"
        )
    }

    /// The keymap in a file without a name that nobody can change, as a compositor hands it out.
    pub fn file(&self) -> std::io::Result<(OwnedFd, u32)> {
        let text = self.text();
        let file = rustix::fs::memfd_create("keymap", MemfdFlags::CLOEXEC | MemfdFlags::ALLOW_SEALING)?;
        rustix::io::write(&file, text.as_bytes())?;
        rustix::fs::fcntl_add_seals(&file, SealFlags::SHRINK | SealFlags::GROW | SealFlags::WRITE | SealFlags::SEAL)?;
        Ok((file, text.len() as u32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_character_has_its_us_key_or_one_of_its_own() {
        let mut map = Keymap::default();
        assert_eq!(map.code(Key::Char('a')), Some((30, false, false)));
        assert_eq!(map.code(Key::Char('?')), Some((53, true, false)));
        assert_eq!(map.code(Key::Char('ö')), Some((1000, false, true)));
        assert_eq!(map.code(Key::Char('Ö')), Some((1001, false, true)));
        assert_eq!(map.code(Key::Char('ö')), Some((1000, false, false)));
        assert_eq!(map.code(Key::Char('\u{7}')), None);
        assert!(map.text().contains("<T1> = 1009;") && map.text().contains("key <T1> { [ U00D6 ] };"));
    }

    #[test]
    fn the_function_keys_have_the_kernels_codes() {
        let mut map = Keymap::default();
        assert_eq!([1, 10, 11, 12, 13, 24].map(|n| map.code(Key::F(n)).unwrap().0), [59, 68, 87, 88, 183, 194]);
        assert_eq!(map.code(Key::F(25)), None);
    }
}
