// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

pub fn markup(slug: &str) -> Option<&'static str> {
    macro_rules! brands {
        ($($slug:literal),*) => {
            match slug {
                $($slug => Some(include_str!(concat!("../../crates/ui/brands/", $slug, ".svg"))),)*
                _ => None,
            }
        };
    }
    brands!(
        "arc",
        "brave",
        "duckduckgo",
        "ecosia",
        "figma",
        "firefoxbrowser",
        "github",
        "gmail",
        "google",
        "googlecalendar",
        "googlechrome",
        "googledocs",
        "googledrive",
        "linear",
        "notion",
        "safari",
        "slack",
        "spotify",
        "startpage",
        "youtube",
        "zenbrowser"
    )
}

/// The white glyph of a brand named by `browser_core::onboarding`, for a tile in its colour.
pub fn brand(slug: &str, size: f32) -> Option<Svg> {
    markup(slug).map(|m| svg(ImageSrc::svg_markup(&m.replacen("<svg ", "<svg fill=\"#fff\" ", 1))).w(px(size)).h(px(size)))
}

/// The brand's white glyph on a rounded tile in `colour`: a pinned app's icon before its first visit.
pub fn tile_svg(slug: &str, colour: u32) -> Option<String> {
    let inner = markup(slug)?.split_once('>')?.1.rsplit_once("</svg>")?.0;
    Some(format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect width="64" height="64" rx="14" fill="#{colour:06x}"/><g transform="translate(14 14) scale(1.5)" fill="#fff">{inner}</g></svg>"##
    ))
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_brand_setup_names_ships() {
        for slug in browser_core::onboarding::brands() {
            assert!(super::markup(slug).is_some(), "{slug}");
            assert!(super::tile_svg(slug, 0x123456).is_some_and(|t| t.contains("#123456") && t.ends_with("</g></svg>")), "{slug}");
        }
    }
}
