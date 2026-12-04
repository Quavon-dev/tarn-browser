// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The text sizes and weights every client sets its interface in.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub size: f32,
    pub weight: u16,
}

/// A page's or dialog's title.
pub const TITLE: Style = Style { size: 17., weight: 600 };
/// A heading above a group of rows, in the muted colour and sentence case.
pub const SECTION: Style = Style { size: 12., weight: 600 };
/// The name of a setting, a menu item or a list row.
pub const ROW: Style = Style { size: 13., weight: 500 };
/// Running text.
pub const BODY: Style = Style { size: 13., weight: 400 };
/// The line under a row's name, in the muted colour.
pub const DETAIL: Style = Style { size: 12., weight: 400 };
/// Small labels: sidebar headings, counts, shortcuts.
pub const LABEL: Style = Style { size: 11., weight: 600 };

/// `text` in sentence case, for headings a list gives in capitals.
pub fn sentence_case(text: &str) -> String {
    let lower = text.to_lowercase();
    let mut chars = lower.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::sentence_case;

    #[test]
    fn headings_given_in_capitals_read_in_sentence_case() {
        assert_eq!(sentence_case(crate::command::Section::RecentTabs.title()), "Recent tabs");
        assert_eq!(sentence_case("RECENT TABS"), "Recent tabs");
        assert_eq!(sentence_case("Commands"), "Commands");
        assert_eq!(sentence_case(""), "");
    }
}
