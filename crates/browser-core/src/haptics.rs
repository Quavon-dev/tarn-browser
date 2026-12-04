// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the device plays under the finger for an action, the same on every touch client.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Press,
    Toggle,
    Snap,
    Refresh,
    LongPress,
    Overview,
    TabClosed,
    Copied,
    Rejected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Selection,
    Light,
    Medium,
    Success,
    Error,
}

impl Event {
    pub const fn kind(self) -> Kind {
        match self {
            Event::Toggle | Event::Snap => Kind::Selection,
            Event::Press | Event::Refresh => Kind::Light,
            Event::LongPress | Event::Overview | Event::TabClosed => Kind::Medium,
            Event::Copied => Kind::Success,
            Event::Rejected => Kind::Error,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_event_has_the_weight_of_what_it_does() {
        assert_eq!(Event::Toggle.kind(), Kind::Selection);
        assert_eq!(Event::Snap.kind(), Kind::Selection);
        assert_eq!(Event::Press.kind(), Kind::Light);
        assert_eq!(Event::Refresh.kind(), Kind::Light);
        assert_eq!(Event::LongPress.kind(), Kind::Medium);
        assert_eq!(Event::Overview.kind(), Kind::Medium);
        assert_eq!(Event::TabClosed.kind(), Kind::Medium);
        assert_eq!(Event::Copied.kind(), Kind::Success);
        assert_eq!(Event::Rejected.kind(), Kind::Error);
    }
}
