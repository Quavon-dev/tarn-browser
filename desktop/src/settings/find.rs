// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Settings search down to one row: the sections are built once for a search, their rows note
//! themselves, and a pick opens the section with the row marked and in view.

use std::cell::RefCell;

use browser_core::settings::words_match;

use super::*;

const SHOWN: &str = "setting-shown";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    section: Section,
    title: String,
    note: String,
}

thread_local! {
    static ROWS: RefCell<Option<Vec<(String, String)>>> = const { RefCell::new(None) };
    static MARKED: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Every row of Settings passes through here: it notes itself while a search collects them, and
/// is marked when it is the one a search led to.
pub fn note_row(title: &str, note: &str, row: El, p: &Palette) -> El {
    ROWS.with_borrow_mut(|rows| {
        if let Some(rows) = rows {
            rows.push((title.to_owned(), note.to_owned()));
        }
    });
    match MARKED.with_borrow_mut(|marked| marked.take_if(|m| m == title)) {
        Some(_) => {
            let mark = el().pin(Some(0.0), Some(-space::S3), Some(0.0), Some(-space::S3)).radius(radius::row()).a11y_hidden().fill(p.accent.alpha(0.15));
            col().key(SHOWN).w_full().child(mark).child(row)
        }
        None => row,
    }
}

/// Whether the rows being built are searched or hold the one to mark, so folded ones count too.
pub fn looking() -> bool {
    ROWS.with_borrow(Option::is_some) || MARKED.with_borrow(Option::is_some)
}

/// Builds rows, and says whether the marked one is among them.
pub fn leads<T>(build: impl FnOnce() -> T) -> (T, bool) {
    let marks = || MARKED.with_borrow(Option::is_some);
    let before = marks();
    let built = build();
    (built, before && !marks())
}

pub fn marking<T>(title: Option<String>, build: impl FnOnce() -> T) -> T {
    MARKED.set(title);
    let built = build();
    MARKED.set(None);
    built
}

fn all(s: &State, dark: bool, p: &Palette) -> Vec<Found> {
    let mut all = Vec::new();
    for section in Section::ALL {
        ROWS.set(Some(Vec::new()));
        blocks(s, section, dark, p);
        let rows = ROWS.take().unwrap_or_default();
        all.extend(rows.into_iter().map(|(title, note)| Found { section, title, note }));
    }
    all
}

/// The rows named by `query`, then those that only explain themselves with its words.
pub fn matching<'a>(all: &'a [Found], query: &'a str) -> impl Iterator<Item = &'a Found> {
    let named = move |f: &&Found| words_match(query, &f.title);
    let told = move |f: &&Found| !words_match(query, &f.title) && words_match(query, &format!("{} {}", f.title, f.note));
    all.iter().filter(named).chain(all.iter().filter(told))
}

pub fn open(s: &mut State, hit: &Found, tx: &mut Tx) {
    s.section = hit.section;
    s.settings_shown = Some(hit.title.clone());
    set_recording(s, None);
    tx.scroll_center(SHOWN);
    tx.instant();
}

pub fn rows(s: &State, query: &str, dark: bool, p: &Palette) -> Vec<El> {
    let mut found = s.settings_found.borrow_mut();
    let all = found.get_or_insert_with(|| all(s, dark, p));
    let on = |hit: &Found| s.section == hit.section && s.settings_shown.as_ref() == Some(&hit.title);
    let hits = matching(all, query).enumerate().map(|(i, hit)| {
        let row = col()
            .key(format!("found-{i}"))
            .role("link")
            .label(format!("{}, in {}", hit.title, hit.section.label()))
            .focusable(true)
            .w_full()
            .px(space::S4)
            .py(space::S3)
            .radius(radius::row())
            .child(text(hit.title.clone()).font(NAV).color(p.ink).truncate())
            .child(text(hit.section.label()).font(type_::LABEL).color(p.ink_faint));
        let row = if on(hit) { row.fill(p.press) } else { row.hover_fill(p.hover) };
        let hit = hit.clone();
        row.on_press(move |s: &mut State, tx: &mut Tx| open(s, &hit, tx))
    });
    hits.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;

    fn settle(rt: &mut rune::Runtime<State>) {
        rt.invalidate();
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
        }
    }

    #[test]
    fn search_finds_a_single_setting_in_its_section() {
        let s = fresh();
        let all = all(&s, false, &s.palette(false));
        let first = |query: &'static str| matching(&all, query).next().map(|f| (f.section, f.title.as_str()));
        assert_eq!(first("clear hist"), Some((Section::Privacy, "Clear history")));
        assert_eq!(first("text visited"), Some((Section::Search, "Search the text of visited pages")));
        assert_eq!(first("reduce"), Some((Section::General, "Reduce motion")));
        assert_eq!(first("new space"), Some((Section::Shortcuts, "New Space…")));
        assert_eq!(first("istory"), None, "words match from their start");
        assert_eq!(first("zzzz"), None);
    }

    #[test]
    fn a_pick_opens_the_section_with_the_row_marked() {
        let mut s = fresh();
        s.open_settings(Section::General);
        s.settings_query = rune::TextEdit::new("clear history");
        let mut rt = rune::Runtime::new(s, crate::settings::view, (900.0, 640.0), rune::Env::new(true, 1.0));
        settle(&mut rt);
        assert!(rt.find(SHOWN).is_none());
        let ([x, y, w, h], _) = rt.presented("found-0").expect("the row is listed");
        rt.pointer_down(x + w / 2.0, y + h / 2.0);
        rt.pointer_up(x + w / 2.0, y + h / 2.0);
        settle(&mut rt);
        assert_eq!(rt.state.section, Section::Privacy);
        let ([_, y, _, h], _) = rt.presented(SHOWN).expect("the row is marked");
        assert!(y >= 0.0 && y + h <= 640.0, "and scrolled into view");
    }
}
