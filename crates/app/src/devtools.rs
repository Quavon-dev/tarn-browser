// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use devkit::json_view::{self, Kind, Tree};
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, div,
    prelude::FluentBuilder, px,
};
use ui::controls::button;
use ui::icon::{Icon, icon};
use ui::motion::hover_fill;
use ui::theme::{TEXT_SMALL, Theme};
use url::Url;

use crate::browser::{Browser, TabKey};

/// The longest page source shown, in UTF-16 units as the page script cuts it.
pub const SOURCE_MAX_CHARS: usize = 512 * 1024;

/// A view Tarn draws in place of a tab's page: its JSON document, or its source.
pub struct DevPage {
    pub url: Url,
    shown: Shown,
}

enum Shown {
    Json {
        tree: Tree,
        pretty: SharedString,
    },
    /// `under` is the JSON view it covers, shown again when the source closes.
    Source {
        text: SharedString,
        cut: bool,
        under: Option<Box<DevPage>>,
    },
}

impl DevPage {
    pub fn parse(url: Url, text: &str) -> Result<Self, json_view::Error> {
        let tree = Tree::parse(text)?;
        Ok(DevPage { url, shown: Shown::Json { pretty: tree.pretty.clone().into(), tree } })
    }

    pub fn source(url: Url, text: String, under: Option<DevPage>) -> Self {
        let cut = text.encode_utf16().count() >= SOURCE_MAX_CHARS;
        DevPage { url, shown: Shown::Source { text: text.into(), cut, under: under.map(Box::new) } }
    }

    pub fn cover(&mut self, page: DevPage) {
        if let Shown::Source { under, .. } = &mut self.shown {
            *under = Some(Box::new(page));
        }
    }

    pub fn under(self) -> Option<DevPage> {
        if let Shown::Source { under, .. } = self.shown { under.map(|p| *p) } else { None }
    }

    pub fn is_source(&self) -> bool {
        matches!(self.shown, Shown::Source { .. })
    }

    pub fn set_raw(&mut self, raw: bool) {
        if let Shown::Json { tree, .. } = &mut self.shown {
            tree.raw = raw;
        }
    }

    pub fn toggle(&mut self, path: Vec<usize>) {
        if let Shown::Json { tree, .. } = &mut self.shown {
            tree.toggle(&path);
        }
    }
}

pub fn render(key: TabKey, page: &DevPage, cx: &mut Context<Browser>) -> AnyElement {
    match &page.shown {
        Shown::Json { tree, pretty } => render_json(key, tree, pretty, cx),
        Shown::Source { text, cut, .. } => render_source(key, text, *cut, cx),
    }
}

fn render_source(key: TabKey, text: &SharedString, cut: bool, cx: &mut Context<Browser>) -> AnyElement {
    let header = header(Icon::Code, "Page Source")
        .child(div().flex_1())
        .child(button("source-close", "Close", false).on_click(cx.listener(move |b, _, _, cx| b.close_source(key, cx))));
    let body = div()
        .p_3()
        .font_family(ui::theme::MONO_FONT)
        .text_size(px(TEXT_SMALL))
        .child(text.clone())
        .when(cut, |d| d.child(div().pt_2().text_color(Theme::muted()).child("Only the start of the source is shown.")));
    frame("source-body", header, body)
}

fn header(glyph: Icon, title: &'static str) -> gpui::Div {
    div()
        .h(px(40.))
        .flex_none()
        .px_3()
        .flex()
        .items_center()
        .gap_2()
        .border_b_1()
        .border_color(Theme::hairline())
        .child(icon(glyph, 14., Theme::muted()))
        .child(div().font_weight(FontWeight::MEDIUM).child(title))
}

fn frame(id: &'static str, header: gpui::Div, body: impl IntoElement) -> AnyElement {
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .rounded(px(Theme::radius_page()))
        .bg(Theme::surface())
        .border_1()
        .border_color(Theme::hairline())
        .child(header)
        .child(div().id(id).flex_1().min_h_0().overflow_y_scroll().child(body))
        .into_any_element()
}

fn value_color(kind: Kind) -> gpui::Rgba {
    match kind {
        Kind::String => Theme::success(),
        Kind::Number | Kind::Bool => Theme::warning(),
        Kind::Null => Theme::muted(),
        Kind::Array | Kind::Object => Theme::muted(),
    }
}

fn render_json(key: TabKey, tree: &Tree, pretty: &SharedString, cx: &mut Context<Browser>) -> AnyElement {
    let header = header(Icon::Braces, "JSON")
        .child(div().flex_1())
        .child(button("json-tree", "Tree", !tree.raw).on_click(cx.listener(move |b, _, _, cx| b.set_json_raw(key, false, cx))))
        .child(button("json-raw", "Raw", tree.raw).on_click(cx.listener(move |b, _, _, cx| b.set_json_raw(key, true, cx))));

    let body = if tree.raw {
        div().p_3().font_family(ui::theme::MONO_FONT).text_size(px(TEXT_SMALL)).child(pretty.clone()).into_any_element()
    } else {
        let rows = &tree.rows;
        let truncated = tree.truncated();
        div()
            .py_2()
            .font_family(ui::theme::MONO_FONT)
            .text_size(px(TEXT_SMALL))
            .children(rows.iter().enumerate().map(|(ix, row)| {
                let expandable = row.expandable();
                let path = row.path.clone();
                div()
                    .id(("json-row", ix))
                    .h(px(20.))
                    .pl(px(12. + row.depth as f32 * 16.))
                    .pr_3()
                    .flex()
                    .items_center()
                    .gap_1()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .when(expandable, |d| {
                        d.cursor_pointer()
                            .relative()
                            .child(hover_fill(Theme::radius_row()))
                            .on_click(cx.listener(move |b, _, _, cx| b.toggle_json_node(key, path.clone(), cx)))
                    })
                    .child(
                        div()
                            .w(px(12.))
                            .flex_none()
                            .when(expandable, |d| d.child(icon(if row.open { Icon::ChevronDown } else { Icon::ChevronRight }, 10., Theme::muted()))),
                    )
                    .when(!row.label.is_empty(), |d| d.child(div().text_color(Theme::accent_text()).child(SharedString::from(format!("{}:", row.label)))))
                    .child(div().text_color(value_color(row.kind)).text_ellipsis().child(SharedString::from(row.value.clone())))
            }))
            .when(truncated, |d| d.child(div().px_3().text_color(Theme::muted()).child("Only the first 2,000 rows are shown.")))
            .into_any_element()
    };
    frame("json-body", header, body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_cut_at_the_limit_counts_as_javascript_does() {
        let url = Url::parse("https://example.com/").unwrap();
        let cut = |text: String| matches!(DevPage::source(url.clone(), text, None).shown, Shown::Source { cut, .. } if cut);
        assert!(cut("\u{1F600}".repeat(SOURCE_MAX_CHARS / 2)));
        assert!(!cut("a".repeat(SOURCE_MAX_CHARS - 1)));
    }

    #[test]
    fn closing_the_source_brings_back_the_json_view_it_covers() {
        let url = Url::parse("https://example.com/a.json").unwrap();
        let json = |text| DevPage::parse(url.clone(), text).unwrap();
        let under = DevPage::source(url.clone(), "<html>".into(), Some(json("[1]"))).under().unwrap();
        assert!(!under.is_source());
        let mut source = DevPage::source(url.clone(), "<html>".into(), None);
        source.cover(json("{}"));
        assert!(source.under().is_some_and(|p| !p.is_source()));
        assert!(DevPage::source(url, "<html>".into(), None).under().is_none());
    }
}
