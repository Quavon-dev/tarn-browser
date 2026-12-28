// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tarn's own icon set (`crates/ui/icons`, Lucide),
//! loaded once through Rune's restricted SVG reader.

use std::cell::RefCell;
use std::collections::HashMap;

use rune::{Color, El, OwnedIcon, icon};

macro_rules! svgs {
    ($dir:literal: $($name:literal),* $(,)?) => {
        &[$(($name, include_str!(concat!("../../crates/ui/", $dir, "/", $name, ".svg")))),*]
    };
}

const ICONS: &[(&str, &str)] = svgs!("icons": "house", "briefcase", "heart", "star", "chevron-left", "chevron-right", "reload", "sidebar", "plus", "ellipsis", "shield", "shield-check", "shield-alert", "lock", "search", "globe", "close", "check", "triangle-alert", "person", "circle-arrow-down", "gear", "history", "bookmark", "keyboard", "info", "file-down", "user-plus", "folder-open", "layout-grid", "chevrons-up-down", "external-link", "link", "trash", "minus", "eye-off", "chevron-up", "chevron-down", "printer", "volume-2", "volume-x", "folder", "folder-plus", "columns-2", "split-add", "group", "broom-sparkles", "pencil", "code", "sparkles", "bell", "play", "music", "shopping-cart", "book-open", "plane", "wallet", "graduation-cap", "flask-conical", "palette", "gamepad-2", "coffee", "arrow-left-right", "undo-2", "flame", "camera", "mic", "map-pin", "key-round", "moon", "app-window", "zoom-in", "pause", "file", "file-text", "file-image", "file-video", "file-archive", "share", "qr-code", "picture-in-picture-2", "square-pen", "square", "arrow-up", "copy", "braces", "command", "menu", "calendar", "zap", "gauge", "archive", "arrow-up-right", "library", "pin", "arrow-down");
/// The marks of browsers, search engines and sites; `crates/ui/brands/README.md` names their source.
const BRANDS: &[(&str, &str)] = svgs!("brands": "arc", "brave", "duckduckgo", "ecosia", "figma", "firefoxbrowser", "github", "gmail", "google", "googlecalendar", "googlechrome", "googledocs", "googledrive", "linear", "notion", "safari", "slack", "spotify", "startpage", "youtube", "zenbrowser");

thread_local! {
    static CACHE: RefCell<HashMap<&'static str, Option<OwnedIcon>>> = RefCell::new(HashMap::new());
    static MARKS: RefCell<HashMap<&'static str, Option<OwnedIcon>>> = RefCell::new(HashMap::new());
}

/// Tarn's icon files draw in black; Rune tints only `currentColor`, so black becomes that.
fn load(name: &'static str, svg: &'static str) -> Option<OwnedIcon> {
    CACHE.with_borrow_mut(|c| c.entry(name).or_insert_with(|| OwnedIcon::from_restricted_svg(name, &svg.replace("\"#000\"", "\"currentColor\"")).ok()).clone())
}

/// The set's own name for an icon the core named, when the set has it.
pub fn known(name: &str) -> Option<&'static str> {
    ICONS.iter().find(|(n, _)| *n == name).map(|(n, _)| *n)
}

/// A line icon from Tarn's set, `size` points square, in `color`.
pub fn glyph(name: &'static str, size: f32, color: Color) -> El {
    match ICONS.iter().find(|(n, _)| *n == name).and_then(|(n, svg)| load(n, svg)) {
        Some(i) => icon(i, size).color(color),
        None => rune::el().size(size, size),
    }
}

pub fn brand_svg(name: &str) -> Option<&'static str> {
    BRANDS.iter().find(|(n, _)| *n == name).map(|(_, svg)| *svg)
}

/// A brand's mark in one colour.
pub fn brand(name: &'static str, size: f32, color: Color) -> Option<El> {
    let svg = brand_svg(name)?;
    let drawn = |svg: &str| OwnedIcon::from_restricted_svg(name, &svg.replacen("<svg ", "<svg fill=\"currentColor\" ", 1)).ok();
    let mark = MARKS.with_borrow_mut(|c| c.entry(name).or_insert_with(|| drawn(svg)).clone())?;
    Some(icon(mark, size).color(color))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mark_setup_names_is_here_and_loads() {
        for name in browser_core::onboarding::brands() {
            assert!(brand(name, 20.0, Color::WHITE).is_some(), "{name}");
        }
    }

    #[test]
    fn every_icon_loads() {
        let bad: Vec<String> =
            ICONS.iter().map(|(n, s)| (*n, *s)).filter_map(|(n, s)| OwnedIcon::from_restricted_svg(n, s).err().map(|e| format!("{n}: {e:?}"))).collect();
        assert!(bad.is_empty(), "{bad:#?}");
    }
}
