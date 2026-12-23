//! Split view: two to four tabs side by side in the card. The core keeps which and how wide
//! (`browser_core::split`); each pane is that tab's page, and the one in use is outlined.

use browser_core::split::{Divider, Split, ratio_at};
use browser_core::tabs::TabKey;
use rune::{Cursor, Drag, El, Phase, PointerButton, PointerEvent, Tx, col, el, text};

use crate::design::{Palette, motion, radius, size, space, text as type_};
use crate::drag::Target;
use crate::state::State;
use crate::views::{key_id, tab_page};

/// The air between two panes, which is also the handle that resizes them.
const GUTTER: f32 = 6.0;

/// The edge around a pane.
const RING: f32 = 1.5;

/// The shown tab's split, once it has one.
pub fn shown(s: &State) -> Option<&Split<TabKey>> {
    s.splits.of(s.model.active?)
}

/// Follows where the page lies, for aiming a dragged tab at it.
fn track(area: El) -> El {
    area.on_layout(|s: &mut State, r: [f32; 4]| s.bar.page = r)
}

/// The page area: the shown tab's page, or its split's panes, and where a dragged tab would join.
pub fn view(s: &State, p: &Palette) -> El {
    let mut area = track(col().key("page-area").grow(1.0).w_full().min_h(0.0));
    match shown(s) {
        Some(split) => area = panes(s, area, split, p),
        None => {
            if let Some(t) = s.active_tab() {
                area = area.child(crate::dev::frame(s, tab_page(s, t, p), p));
            }
        }
    }
    if let Some(Target::Page(before)) = s.drag.filter(|d| d.lifted).and_then(|d| d.target) {
        area = area.child(
            el().key("split-drop")
                .absolute_frac(if before { 0.0 } else { 0.5 }, 0.0)
                .w_frac(0.5)
                .h_full()
                .padding(space::S4)
                .motion(motion::PANEL)
                .a11y_hidden()
                .child(
                    el().w_full()
                        .h_full()
                        .radius(radius::FLOAT)
                        .center()
                        .fill(p.float)
                        .border(1.5, p.accent)
                        .child(text(browser_core::split::side_label(before)).font(type_::LABEL).color(p.accent)),
                ),
        );
    }
    area
}

fn panes(s: &State, mut area: El, split: &Split<TabKey>, p: &Palette) -> El {
    let spring = if s.resizing || s.prefs.reduce_motion { motion::INSTANT } else { motion::PANEL };
    area = area.fill(p.backdrop);
    for (key, (x, y, w, h)) in split.shares() {
        let Some(t) = s.tab(key) else { continue };
        let on = s.model.active == Some(key);
        let half = GUTTER / 2.0;
        // Only the edges that face another pane give way to the gutter.
        let inset = |at: f32, end: f32| (if at > 0.0 { half } else { 0.0 }, if end < 0.999 { half } else { 0.0 });
        let ((left, right), (top, bottom)) = (inset(x, x + w), inset(y, y + h));
        area = area.child(
            col()
                .key(format!("pane-{}", key_id(key)))
                .absolute_frac(x, y)
                .w_frac(w)
                .h_frac(h)
                .motion(spring)
                .pl(left)
                .pr(right)
                .pt(top)
                .pb(bottom)
                .on_any_press(move |s: &mut State, _: PointerButton, e: PointerEvent, _: &mut Tx| {
                    if e.x >= 0.0 && e.y >= 0.0 && e.x < e.w && e.y < e.h {
                        s.focus_pane(key);
                    }
                })
                .child(
                    col()
                        .grow(1.0)
                        .min_h(0.0)
                        .radius(radius::ROW)
                        .clip_rounded(radius::ROW)
                        // A page in the engine's own view covers what is drawn under it, so the
                        // edge that marks the pane in use has room of its own, also while unlit.
                        .padding(RING)
                        .fill(if on { p.accent } else { p.card_edge })
                        .child(tab_page(s, t, p).radius(radius::ROW - RING).clip_rounded(radius::ROW - RING)),
                ),
        );
    }
    for (divider, (x, y, w, h)) in split.dividers() {
        let column = divider == Divider::Column;
        let line = el()
            .key(if column { "split-column" } else { "split-row" })
            .role("separator")
            .label(if column { "Resize columns" } else { "Resize rows" })
            .absolute_frac(x, y)
            .cursor(if column { Cursor::ResizeColumn } else { Cursor::ResizeRow })
            .motion(spring);
        let line = if column { line.w(GUTTER).h_frac(h).ml(-GUTTER / 2.0) } else { line.h(GUTTER).w_frac(w).mt(-GUTTER / 2.0) };
        area = area.child(line.hover_fill(p.press).on_drag(move |s: &mut State, d: &mut Drag, tx: &mut Tx| {
            let Some(active) = s.model.active else { return };
            s.resizing = d.phase != Phase::Up;
            let ([left, top, width, height], [px, py]) = (s.bar.page, d.window_point());
            if d.clicks == 2 && d.phase == Phase::Up {
                s.splits.equalise(active);
                return tx.animated();
            }
            if d.phase == Phase::Move {
                let share = if column { ratio_at(px - left, width) } else { ratio_at(py - top, height) };
                s.splits.resize(active, divider, share);
            }
            tx.instant();
        }));
    }
    area
}

/// The toolbar's button while tabs are split: swap, rotate, or close the split.
pub fn toolbar_button(s: &State, p: &Palette) -> Option<El> {
    shown(s)?;
    let button = crate::views::button("split-menu", "columns-2", "Split View", p).size(size::BUTTON, size::BUTTON);
    Some(button.on_press(|s: &mut State, tx: &mut Tx| crate::tab_menus::split(s, tx)))
}
