// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The import step: what it says Tarn can bring over and what its illustration shows. It reads
//! nothing of the profile it found: import parses that only once the user chooses (threat model
//! S27), so the step names what comes over without counting it.

use store::{Id, Store};

use super::Source;
use crate::motion::migrate::PAGES;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Bookmarks,
    History,
    SignIns,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Bookmarks => "Bookmarks",
            Kind::History => "History",
            Kind::SignIns => "Sign-ins",
        }
    }
}

/// What import can bring over from `source`: sign-ins only where Tarn can read its cookies.
pub fn kinds(source: Source) -> Vec<Kind> {
    let sign_ins = source.browsers().iter().any(|b| crate::import::cookies_readable(*b));
    [Kind::Bookmarks, Kind::History].into_iter().chain(sign_ins.then_some(Kind::SignIns)).collect()
}

/// What the pill says came over, once the pages have landed.
pub fn came_over(kinds: &[Kind]) -> String {
    let words: Vec<String> = kinds.iter().enumerate().map(|(ix, k)| if ix == 0 { k.label().to_owned() } else { k.label().to_lowercase() }).collect();
    match words.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => words.concat(),
    }
}

/// What each of `kinds` brought over, as the import's own report counts it; a kind that failed or
/// was not read brought none.
pub fn brought(kinds: &[Kind], report: &crate::import::Report) -> Vec<usize> {
    let imported = |kind: &Option<Result<crate::import::Outcome, crate::import::Error>>| kind.as_ref().and_then(|r| r.as_ref().ok()).map_or(0, |o| o.imported);
    kinds
        .iter()
        .map(|kind| match kind {
            Kind::Bookmarks => imported(&report.bookmarks) + imported(&report.spaces),
            Kind::History => imported(&report.history),
            Kind::SignIns => imported(&report.cookies),
        })
        .collect()
}

pub fn found_on(device: &str) -> String {
    format!("Found on {device}")
}

pub fn from(source: Source) -> String {
    format!("From {}", source.label())
}

/// The colours of the pages that fly across where Tarn holds no icon for them.
pub const PAGE_COLOURS: [u32; PAGES] = [0xe0457b, 0x3c8bd8, 0xf0a23a, 0x3aa676, 0x7b5bd6, 0xd6453a];

/// The addresses of the profile's first bookmarks in Tarn, whose stored icons the pages show
/// where Tarn has them; nothing is fetched for them.
pub fn pages(store: &Store, profile: Id) -> Vec<String> {
    store.bookmarks(profile).unwrap_or_default().into_iter().filter_map(|b| b.url).take(PAGES).collect()
}

const WINDOW_TINT: f32 = 0.12;
/// How strongly the old browser's colour fills its sidebar.
pub const SIDEBAR_TINT: f32 = 0.3;

/// The old browser's window behind Tarn's: its background, the browser's colour faintly over
/// the dark or light base, as `0xRRGGBB`.
pub fn old_window(source: Source, light: bool) -> u32 {
    let base: u32 = if light { 0xffffff } else { 0x14141a };
    let colour = source.monogram().1;
    let channel = |shift: u32| {
        let (b, c) = (((base >> shift) & 0xff) as f32, ((colour >> shift) & 0xff) as f32);
        ((b + (c - b) * WINDOW_TINT).round() as u32) << shift
    };
    channel(16) | channel(8) | channel(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_ins_come_over_only_where_tarn_reads_their_cookies() {
        assert_eq!(kinds(Source::Firefox), [Kind::Bookmarks, Kind::History, Kind::SignIns]);
        let arc = kinds(Source::Arc);
        assert_eq!(arc.contains(&Kind::SignIns), !cfg!(windows));
    }

    #[test]
    fn the_pill_lists_what_comes_over_in_words() {
        assert_eq!(came_over(&[Kind::Bookmarks, Kind::History, Kind::SignIns]), "Bookmarks, history and sign-ins");
        assert_eq!(came_over(&[Kind::Bookmarks, Kind::History]), "Bookmarks and history");
        assert_eq!(came_over(&[Kind::History]), "History");
        assert_eq!(came_over(&[]), "");
    }

    #[test]
    fn the_counts_are_what_the_import_brought() {
        use crate::import::{Error, Outcome, Report};
        let outcome = |imported| Some(Ok(Outcome { imported, skipped: 3, failed: 1 }));
        let report = Report { bookmarks: outcome(12), spaces: outcome(2), history: outcome(480), cookies: Some(Err(Error::Closed)) };
        assert_eq!(brought(&[Kind::Bookmarks, Kind::History, Kind::SignIns], &report), [14, 480, 0]);
        assert_eq!(brought(&[Kind::History], &Report::default()), [0]);
    }

    #[test]
    fn the_old_window_takes_a_faint_wash_of_its_browser() {
        let dark = old_window(Source::Arc, false);
        let light = old_window(Source::Arc, true);
        assert!(dark >> 16 > (dark >> 8) & 0xff, "Arc's red shows in the dark: {dark:06x}");
        assert!(light >> 16 > light & 0xff && (light >> 8) & 0xff < 0xf0 && light >> 16 > 0xf0, "{light:06x}");
    }

    #[test]
    fn pages_are_the_first_bookmarks_tarn_holds() {
        let store = Store::open_in_memory().unwrap();
        let profile = store.create_first_profile("Personal", "uuid", "Home", &[]).unwrap().id;
        assert!(pages(&store, profile).is_empty(), "a new profile has none, so the pages are coloured squares");
        for ix in 0..8 {
            store.add_bookmark(profile, None, Some(&format!("https://site{ix}.example/")), "Site", ix).unwrap();
        }
        let shown = pages(&store, profile);
        assert_eq!(shown.len(), PAGES);
        assert_eq!(shown[0], "https://site0.example/");
    }
}
