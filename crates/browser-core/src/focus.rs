// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/// The parts of a browser window F6 moves the keyboard between, in its order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Region {
    Page,
    Address,
    Sidebar,
}

const ORDER: [Region; 3] = [Region::Page, Region::Address, Region::Sidebar];

/// Where F6 (Shift+F6 with `back`) moves the keyboard from `from`, skipping the page while no tab
/// shows one and the sidebar while it is hidden. The address field is always there.
pub fn next_region(from: Region, back: bool, page: bool, sidebar: bool) -> Region {
    let shown = |r: Region| match r {
        Region::Page => page,
        Region::Address => true,
        Region::Sidebar => sidebar,
    };
    let at = ORDER.iter().position(|r| *r == from).unwrap_or(0);
    (1..ORDER.len()).map(|step| ORDER[if back { at + ORDER.len() - step } else { at + step } % ORDER.len()]).find(|r| shown(*r)).unwrap_or(Region::Address)
}

/// The choice an arrow key moves to in a group of `len` choices from `at`, as in a radio group:
/// Left and Up to the one before, Right and Down to the one after. None at either end or for
/// any other key.
pub fn arrow_choice(key: &str, at: usize, len: usize) -> Option<usize> {
    match key {
        "left" | "up" => at.checked_sub(1),
        "right" | "down" => Some(at + 1).filter(|n| *n < len),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{Region::*, arrow_choice, next_region};

    #[test]
    fn arrows_step_through_a_group_and_stop_at_its_ends() {
        assert_eq!(arrow_choice("right", 0, 3), Some(1));
        assert_eq!(arrow_choice("down", 1, 3), Some(2));
        assert_eq!(arrow_choice("down", 2, 3), None);
        assert_eq!(arrow_choice("left", 2, 3), Some(1));
        assert_eq!(arrow_choice("up", 0, 3), None);
        assert_eq!(arrow_choice("tab", 0, 3), None);
    }

    #[test]
    fn f6_cycles_page_address_sidebar() {
        assert_eq!(next_region(Page, false, true, true), Address);
        assert_eq!(next_region(Address, false, true, true), Sidebar);
        assert_eq!(next_region(Sidebar, false, true, true), Page);
    }

    #[test]
    fn shift_f6_goes_back() {
        assert_eq!(next_region(Page, true, true, true), Sidebar);
        assert_eq!(next_region(Sidebar, true, true, true), Address);
        assert_eq!(next_region(Address, true, true, true), Page);
    }

    #[test]
    fn hidden_regions_are_skipped() {
        assert_eq!(next_region(Address, false, true, false), Page, "no sidebar");
        assert_eq!(next_region(Sidebar, false, false, true), Address, "no page");
        assert_eq!(next_region(Address, false, false, false), Address, "only the address field");
    }
}
