// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

pub(crate) const MODIFIER_KEYS: [i32; 15] = [0x10, 0x11, 0x12, 0x14, 0x5b, 0x5c, 0x5d, 0x90, 0x91, 0xa0, 0xa1, 0xa2, 0xa3, 0xa4, 0xa5];
pub(crate) const PAGE_KEYS: [i32; 11] = [0x08, 0x0d, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x2e];

/// Whether CEF forwards a Windows virtual-key code to the shell. Ctrl+Alt types characters on
/// AltGr layouts, and the page keeps normal editing keys.
pub(crate) fn forwarded(ctrl: bool, alt: bool, shift: bool, command: bool, key: i32) -> bool {
    // F6 moves the keyboard out of the page; Ctrl+Page Up and Page Down switch tabs.
    if key == 0x75 || (matches!(key, 0x21 | 0x22) && ctrl && !alt && !shift && !command) {
        return true;
    }
    if MODIFIER_KEYS.contains(&key) {
        return false;
    }
    let letters: &[u8] = if shift { b"VZ" } else { b"ACVXYZ" };
    let editing = PAGE_KEYS.contains(&key) || u8::try_from(key).is_ok_and(|k| letters.contains(&k));
    match (ctrl, alt) {
        (true, false) => !editing,
        (false, true) => true,
        _ => false,
    }
}

/// Whether a recorded Windows shortcut can reach the shell from a focused page. Only keys that
/// receive special treatment in the forwarding rules need their virtual-key codes here.
pub fn binding_reaches_shell(ctrl: bool, alt: bool, shift: bool, key: &str) -> bool {
    let code = match key {
        "backspace" => 0x08,
        "tab" => 0x09,
        "enter" => 0x0d,
        "escape" => 0x1b,
        "space" => 0x20,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "end" => 0x23,
        "home" => 0x24,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "insert" => 0x2d,
        "delete" => 0x2e,
        "menu" => 0x5d,
        "back" => 0xa6,
        "forward" => 0xa7,
        _ if key.len() == 1 && key.as_bytes()[0].is_ascii_alphabetic() => i32::from(key.as_bytes()[0].to_ascii_uppercase()),
        _ if key.chars().count() == 1 && !key.chars().any(char::is_control) => 0,
        _ => {
            let Some(n) = key.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()) else { return false };
            if !(1..=24).contains(&n) || key != format!("f{n}") {
                return false;
            }
            0x6f + i32::from(n)
        }
    };
    // Unmodified Alt+Left and Alt+Right belong to Chromium's page history.
    if alt && !ctrl && !shift && matches!(code, 0x25 | 0x27) {
        return false;
    }
    forwarded(ctrl, alt, shift, false, code)
}
