// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/// Where a menu asks to be, as `xdg_positioner` says it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Place {
    pub size: (i32, i32),
    pub rect: (i32, i32, i32, i32),
    pub anchor: u32,
    pub gravity: u32,
    pub offset: (i32, i32),
}

/// Whether an anchor or gravity points up, down, left, right.
fn edges(v: u32) -> (bool, bool, bool, bool) {
    (matches!(v, 1 | 5 | 7), matches!(v, 2 | 6 | 8), matches!(v, 3 | 5 | 6), matches!(v, 4 | 7 | 8))
}

fn along(before: bool, after: bool, start: i32, length: i32) -> i32 {
    match (before, after) {
        (true, _) => start,
        (_, true) => start + length,
        _ => start + length / 2,
    }
}

impl Place {
    /// Left and top in the parent, before it is kept inside the page.
    fn wanted(&self) -> (i32, i32) {
        let ((x, y, w, h), (pw, ph)) = (self.rect, self.size);
        let (up, down, left, right) = edges(self.anchor);
        let (ax, ay) = (along(left, right, x, w), along(up, down, y, h));
        let (up, down, left, right) = edges(self.gravity);
        (along(left, right, ax - pw, pw) + self.offset.0, along(up, down, ay - ph, ph) + self.offset.1)
    }

    /// Left and top in the page: over the anchor where it does not fit under it, else as far inside
    /// the page as it goes.
    pub fn within(&self, parent: (i32, i32), page: (i32, i32)) -> (i32, i32) {
        let (x, y) = self.wanted();
        let (x, mut y) = (parent.0 + x, parent.1 + y);
        let above = parent.1 + self.rect.1 - self.size.1;
        if y + self.size.1 > page.1 && above >= 0 {
            y = above;
        }
        (x.min(page.0 - self.size.0).max(0), y.min(page.1 - self.size.1).max(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_menu_opens_under_its_field_or_over_it_and_stays_in_the_page() {
        let under = Place { size: (100, 80), rect: (50, 20, 60, 20), anchor: 6, gravity: 8, offset: (0, 0) };
        assert_eq!(under.within((0, 0), (400, 300)), (50, 40));
        assert_eq!(under.within((10, 230), (400, 300)), (60, 170));
        assert_eq!(under.within((350, 0), (400, 300)), (300, 40));
        assert_eq!(under.within((0, 0), (60, 50)), (0, 0));
    }
}
