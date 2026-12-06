// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

pub use browser_core::settings_layout::{ElsewhereInfo, Fold, Hit, Pane, SiteRow, TABS, elsewhere, first, fold_info, info, search, site_rows, tab_of, visible};

use browser_core::settings_layout::{SITES_SHOWN, all_sites_label, sites_summary};

use nsh_core::prelude::*;

use crate::controls::{Density, density, empty, group, hint, icon_size, label, open_row, pressable};
use crate::icons;
use crate::theme::Theme;

pub fn name(pane: Pane) -> &'static str {
    info(pane).name
}

pub const TAB_ICONS: [&str; 6] = [icons::PERSON, icons::GLOBE, icons::PALETTE, icons::SHIELD, icons::BRACES, icons::GEAR];

pub fn icon(pane: Pane) -> &'static str {
    match pane {
        Pane::Profile => icons::SHIELD,
        Pane::Sync => icons::RELOAD,
        Pane::Search => icons::SEARCH,
        Pane::Tabs => icons::APP_WINDOW,
        Pane::Appearance => icons::PALETTE,
        Pane::Privacy => icons::HAND,
        Pane::Extensions => icons::BRACES,
        Pane::Ai => icons::SPARKLES,
        Pane::General => icons::GEAR,
        Pane::Developer => icons::CODE,
    }
}

/// The profile tab's Sites list: the first sites with what is set for each, then a row to all of
/// them; every row opens Protection › Sites, which holds each site's controls.
pub fn sites(rows: Vec<SiteRow>, open: impl Fn() + Copy + 'static) -> View {
    if rows.is_empty() {
        return group().child(empty(icons::GLOBE, sites_summary(0), None));
    }
    let count = rows.len();
    let shown = rows.into_iter().take(SITES_SHOWN).enumerate().map(|(ix, r)| {
        let name = format!("Settings for {}", r.host);
        open_row(ix, browser_core::text::bounded_title(&r.host), r.detail, name, open).into_element()
    });
    let all = (count > SITES_SHOWN).then(|| open_row(SITES_SHOWN, all_sites_label(count), "", all_sites_label(count), open));
    group().children(shown.collect::<Vec<_>>()).children(all)
}

/// One group of rows that each open what they summarise right below it; a row added with
/// [`Folds::row`] brings its own `grouped::rule`.
#[derive(Default)]
pub struct Folds {
    rows: Vec<AnyElement>,
}

impl Folds {
    pub fn fold<V: IntoElement>(
        mut self,
        open: Signal<Vec<Fold>>,
        fold: Fold,
        glyph: &'static str,
        summary: impl IntoReactive<Option<SharedString>>,
        content: impl Fn() -> V + 'static,
    ) -> Self {
        let info = fold_info(fold);
        let shown = computed(move || open.with(|f| f.contains(&fold)));
        let flip = move || {
            open.update(|f| match f.iter().position(|o| *o == fold) {
                Some(ix) => drop(f.remove(ix)),
                None => f.push(fold),
            })
        };
        let touch = density() == Density::Touch;
        let summary = summary.into_reactive().map(move |s| s.unwrap_or_else(|| info.summary.into()));
        let head = pressable(info.title, flip)
            .flex_row()
            .items_center()
            .gap_3()
            .px_3()
            .py_2()
            .min_h(px(if touch { 44. } else { 48. }))
            .relative()
            .child(crate::grouped::rule())
            .child(view().text_color(Theme::muted).child(icons::icon(glyph, icon_size())))
            .child(view().flex_col().flex_1().min_w(px(0.)).child(label(info.title)).child(hint(summary).text_color(if touch {
                Theme::faint
            } else {
                Theme::muted
            })))
            .child(dynamic(move || {
                Some(view().text_color(Theme::faint).child(icons::icon(if shown.get() { icons::CHEVRON_DOWN } else { icons::CHEVRON_RIGHT }, 14.)))
            }));
        let inset = if touch { 8. } else { 12. };
        let body = dynamic(move || shown.get().then(|| untracked(|| view().flex_col().relative().p(px(inset)).child(content()).child(crate::grouped::rule()))));
        self.rows.push(view().flex_col().child(head).child(body).into_element());
        self
    }

    pub fn row(mut self, row: impl IntoElement) -> Self {
        self.rows.push(row.into_element());
        self
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn view(self) -> View {
        let touch = density() == Density::Touch;
        view().flex_col().when(!touch, |v| v.pt_2()).child(group().children(self.rows))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tab_has_an_icon_and_every_pane_a_name() {
        assert_eq!(TAB_ICONS.len(), TABS.len());
        let panes = TABS.iter().flat_map(|t| t.main.iter().chain(t.more));
        assert!(panes.copied().all(|p| !name(p).is_empty() && !icon(p).is_empty()));
    }
}
