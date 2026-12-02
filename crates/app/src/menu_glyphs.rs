// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::collections::HashMap;

use engine::menu::{Image, Item};
use gpui::AssetSource;
use resvg::tiny_skia::{Pixmap, Transform};

const SIDE: u32 = 32;
const INK: &str = if cfg!(windows) { "#6b7280" } else { "#000000" };

thread_local! {
    static DRAWN: RefCell<HashMap<&'static str, Option<Vec<u8>>>> = RefCell::default();
}

fn png(name: &'static str) -> Option<Vec<u8>> {
    let icon = ui::icon::Icon::named(name)?;
    let svg = ui::icon::Assets.load(icon.path()).ok()??;
    let svg = std::str::from_utf8(&svg).ok()?.replace("currentColor", INK);
    let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()).ok()?;
    let scale = SIDE as f32 / tree.size().width().max(tree.size().height());
    let mut pixmap = Pixmap::new(SIDE, SIDE)?;
    resvg::render(&tree, Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    pixmap.encode_png().ok()
}

fn glyph(label: &str) -> Option<Image> {
    let name = browser_core::command::glyph(label);
    if name == "command" {
        return None;
    }
    DRAWN.with(|drawn| drawn.borrow_mut().entry(name).or_insert_with(|| png(name)).clone()).map(Image::Template)
}

pub fn with_glyphs<T>(items: Vec<Item<T>>) -> Vec<Item<T>> {
    items
        .into_iter()
        .map(|item| match item {
            Item::Submenu(title, children) => Item::Submenu(title, with_glyphs(children)),
            Item::Action { image: None, ref title, .. } => {
                let glyph = glyph(title);
                if glyph.is_some() { item.image(glyph) } else { item }
            }
            item => item,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_entries_get_their_label_glyph_and_names_none() {
        let items = with_glyphs(vec![
            Item::action("Copy Link", 1),
            Item::Separator,
            Item::action("Holiday plans", 2),
            Item::Submenu("Move to Space".into(), vec![Item::action("Copy Link", 3)]),
        ]);
        let glyphed = |i: &Item<i32>| matches!(i, Item::Action { image: Some(Image::Template(png)), .. } if png.starts_with(b"\x89PNG"));
        let images: Vec<bool> = items.iter().map(glyphed).collect();
        assert_eq!(images, [true, false, false, false]);
        assert!(matches!(&items[3], Item::Submenu(_, children) if glyphed(&children[0])), "submenu entries get glyphs too");
    }
}
