// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The downloads' page: each running one a card with its bar, those that ended in lists by day.

use browser_core::library::{code_note, retry, time_left, transfer_note};
use browser_core::space_share::plural;
use rune::{Color, El, col, el, row, text};

use super::view::{TILE, line, row_tool, unless_used};
use super::{Row, Transfer, frame};
use crate::design::{Palette, motion, space, text as type_};
use crate::icons::glyph;
use crate::menus::{more, shared::opens_here};
use crate::state::State;

impl Transfer {
    pub fn name(&self) -> String {
        self.path.file_name().map(|n| browser_core::text::bounded_title(&n.to_string_lossy())).unwrap_or_default()
    }

    fn note(&self) -> String {
        let note = transfer_note(self.done, self.total, self.paused);
        let (at, before) = self.since;
        let left = self.total.filter(|_| !self.paused).and_then(|all| time_left(all.saturating_sub(self.done), self.done.saturating_sub(before), at.elapsed()));
        left.map_or_else(|| note.clone(), |left| format!("{note} · {left}"))
    }
}

/// The line under the page's title.
pub fn summary(s: &State) -> String {
    let running = s.transfers().count();
    let saved = s.library.rows.iter().filter(|r| matches!(r, Row::Download { .. })).count();
    match (running, saved) {
        (0, 0) if s.library.query.text.trim().is_empty() => "Nothing saved yet".into(),
        (0, saved) => plural(saved, "download"),
        (running, _) => format!("{running} in progress"),
    }
}

/// A file's sign on the colour of its kind.
pub fn file_tile(name: &str) -> El {
    let icon = crate::icons::known(browser_core::glyphs::file_glyph(name)).unwrap_or("file");
    let fill = Color::srgba(browser_core::glyphs::file_colour(name) << 8 | 0xff);
    el().size(TILE, TILE).radius(TILE * 0.3).fill(fill).center().child(glyph(icon, TILE / 2.0, Color::WHITE))
}

/// How much of a download is saved, where its size is known.
pub fn bar(t: &Transfer, key: &str, high: f32, p: &Palette) -> Option<El> {
    let share = t.total.filter(|n| *n > 0).map(|n| (t.done as f32 / n as f32).clamp(0.0, 1.0))?;
    let fill = if t.paused { p.ink_faint } else { p.accent };
    let saved = el().key(format!("{key}-{}", t.serial)).grow(share).h(high).radius(high / 2.0).fill(fill).motion(motion::PANEL);
    Some(row().w_full().h(high).radius(high / 2.0).fill(p.press).child(saved).child(el().grow(1.0 - share)))
}

pub fn running(s: &State, t: &Transfer, p: &Palette) -> El {
    let (serial, name) = (t.serial, t.name());
    let words = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(text(name.clone()).font(super::view::NAME.lh(18.0)).color(p.ink).truncate())
        .child(text(t.note()).font(type_::NOTE.lh(16.0)).color(p.ink_muted).truncate());
    let (icon, label) = if t.paused { ("play", "Resume") } else { ("pause", "Pause") };
    let hold = crate::native::PAUSES.then(|| frame::small_button(s, format!("page-pause-{serial}"), icon, label, p, move |s, _| s.pause_or_resume(serial)));
    let cancel = frame::small_button(s, format!("page-cancel-{serial}"), "close", "Cancel", p, move |s, _| s.cancel_transfer(serial)).label("Cancel download");
    let card = col().key(format!("transfer-{serial}-card")).role("group").label(name.clone()).w_full().px(18.0).py(space::S6).gap(14.0);
    s.sheet_of_page(card, 20.0).child(row().w_full().gap(space::S5).center_y().child(file_tile(&name)).child(words).children(hold).child(cancel)).children(bar(
        t,
        "page-saved",
        6.0,
        p,
    ))
}

/// A download that ended.
pub fn saved(s: &State, item: &Row, on: bool, p: &Palette) -> El {
    let Row::Download { row: d, name, note, warns, missing, when } = item else { return el() };
    let (id, key) = (d.id, format!("download-{}", d.id));
    let anchor = format!("{key}-row");
    let more_at = anchor.clone();
    let mut tools = Vec::new();
    if !missing {
        let path = std::path::PathBuf::from(&d.path);
        tools.push(row_tool(format!("{key}-show"), "folder-open", crate::native::SHOW_FILE, p, move |_, _| crate::native::reveal_in_finder(&path)));
    }
    tools.push(row_tool(format!("{key}-more"), "ellipsis", "Download options", p, move |s, tx| more::download(s, id, more_at.clone(), tx)));
    tools.push(row_tool(format!("{key}-forget"), "close", "Remove from list", p, move |s, _| s.remove_download(id)));
    let code = code_note(d).filter(|_| !missing);
    let ink = match (*warns || code.is_some(), d.state.as_str()) {
        (false, _) => p.ink_muted,
        (true, "failed") => p.danger,
        (true, _) => p.warning,
    };
    let again = retry(d).map(|_| {
        let failed = d.clone();
        frame::small_button(s, format!("{key}-retry"), "reload", "Try Again", p, move |s, _| s.retry_download(&failed))
    });
    let r = line(key, file_tile(name), name.clone(), (code.unwrap_or_else(|| note.clone()), ink), on, p, vec![])
        .child(unless_used(when.clone(), tools, p))
        .children(again);
    let r = opens_here(s, r, &anchor, move |s, at, tx| more::download(s, id, at, tx));
    let r = if *missing { r.focusable(false) } else { r };
    let r = if gone(item) { r.opacity(0.6) } else { r };
    drags_out(r, d)
}

/// A saved file that was moved or deleted since, which shows pale; one that failed never had a file.
pub fn gone(item: &Row) -> bool {
    matches!(item, Row::Download { row, missing: true, .. } if row.state.starts_with("finished"))
}

/// A file still there can be dragged to another app.
pub fn drags_out(r: El, d: &store::Download) -> El {
    let (state, file) = (d.state.clone(), std::path::PathBuf::from(&d.path));
    r.drag_out(move |_: &State| {
        let size = std::fs::metadata(&file).ok().filter(|m| m.is_file()).map(|m| m.len());
        browser_core::library::draggable(&state, size).then(|| rune::DragItem::new().file(&file))
    })
}
