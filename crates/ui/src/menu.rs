// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use engine::menu::Item;
use gpui::AsyncWindowContext;

/// Shows `items` at `at` (points from the top left of `host`'s window, such as a button's lower
/// left corner), or at the pointer, with the menu's bottom at `at` when `above`; the value of the
/// chosen entry, or `None` once the menu closes without one.
#[cfg(target_os = "macos")]
pub async fn show<T: 'static>(host: &engine::Host, items: Vec<Item<T>>, at: Option<(f64, f64)>, above: bool, _: &mut AsyncWindowContext) -> Option<T> {
    let (tx, rx) = futures::channel::oneshot::channel();
    engine::menu::show_at(host, items, at, above, move |value| drop(tx.send(value)));
    rx.await.ok()
}

/// Windows' own menus cannot take Tarn's theme, so the menu is a pop-up window drawn like the
/// rest of the shell. As with a system menu, the window it opened from stays active: the menu
/// takes the keys while it is open and closes on a click elsewhere or when that window goes.
#[cfg(windows)]
pub async fn show<T: 'static>(host: &engine::Host, items: Vec<Item<T>>, at: Option<(f64, f64)>, above: bool, cx: &mut AsyncWindowContext) -> Option<T> {
    let mut values = Vec::new();
    let rows = windows::rows(items, &mut values);
    let (tx, rx) = futures::channel::oneshot::channel();
    cx.update(|window, cx| windows::open(host.clone(), rows, at, above, tx, window, cx)).ok()?;
    let ix = rx.await.ok()?;
    values.get_mut(ix)?.take()
}

#[cfg(windows)]
mod windows {
    use std::rc::Rc;
    use std::sync::Arc;

    use crate::controls::popup_options;
    use crate::icon::{Icon, icon};
    use crate::text::OneLine;
    use crate::theme::{Elevation, TEXT, TEXT_SMALL, Theme};
    use futures::StreamExt;
    use futures::channel::{mpsc, oneshot};
    use gpui::{
        AnyWindowHandle, App, AppContext, Bounds, Context, Entity, InteractiveElement, IntoElement, Keystroke, MouseButton, ParentElement, Render,
        ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div, img, point, prelude::FluentBuilder, px, size,
    };

    use super::Item;

    thread_local! {
        static OPEN: std::cell::Cell<Option<gpui::WeakEntity<Menu>>> = const { std::cell::Cell::new(None) };
    }

    const ROW: f32 = 28.;
    const SUBMENU_GRACE: std::time::Duration = std::time::Duration::from_millis(250);
    const RULE: f32 = 9.;
    const PAD: f32 = 4.;
    const SLOT: f32 = 16.;

    pub(super) enum Row {
        Action {
            title: SharedString,
            keys: Option<SharedString>,
            checked: bool,
            enabled: bool,
            image: Option<Arc<gpui::Image>>,
            dot: Option<u32>,
            value: usize,
        },
        Submenu(SharedString, Rc<Vec<Row>>),
        Separator,
    }

    impl Row {
        fn height(&self) -> f32 {
            if matches!(self, Row::Separator) { RULE } else { ROW }
        }

        fn enabled(&self) -> bool {
            match self {
                Row::Action { enabled, .. } => *enabled,
                Row::Submenu(_, rows) => !rows.is_empty(),
                Row::Separator => false,
            }
        }
    }

    /// The rows of `items`, each action's value moved into `values` at the index the row keeps.
    pub(super) fn rows<T>(items: Vec<Item<T>>, values: &mut Vec<Option<T>>) -> Rc<Vec<Row>> {
        let rows = items
            .into_iter()
            .map(|item| match item {
                Item::Separator => Row::Separator,
                Item::Submenu(title, children) => Row::Submenu(title.into(), rows(children, values)),
                Item::Action { title, key, checked, enabled, image, value } => {
                    values.push(Some(value));
                    let (image, dot) = match image {
                        Some(engine::menu::Image::Png(png)) => (Some(Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, png.to_vec()))), None),
                        Some(engine::menu::Image::Dot(rgb)) => (None, Some(rgb)),
                        _ => (None, None),
                    };
                    let keys = (!key.is_empty()).then(|| engine::menu::shortcut(&key).into());
                    Row::Action { title: title.into(), keys, checked, enabled, image, dot, value: values.len() - 1 }
                }
            })
            .collect();
        Rc::new(rows)
    }

    struct Level {
        rows: Rc<Vec<Row>>,
        selected: Option<usize>,
        /// Where the level's window sits, in points of the owner window.
        frame: Bounds<f32>,
        window: Option<AnyWindowHandle>,
        /// Tells this level from one opened at the same depth after it closed.
        id: usize,
        scroll: ScrollHandle,
    }

    pub(super) struct Menu {
        owner: engine::Host,
        /// The owner window's origin on screen and its display, where each level's window opens.
        origin: (f32, f32),
        display: Option<gpui::DisplayId>,
        /// The screen the menu may use, in points of the owner window.
        area: Bounds<f32>,
        levels: Vec<Level>,
        opened: usize,
        /// Counts changes of the row under the pointer and keyboard moves, so a delayed hover knows
        /// whether it is still the latest; `hovered` is that row.
        hovering: usize,
        hovered: Option<(usize, usize)>,
        done: Option<oneshot::Sender<usize>>,
        /// The keys and the owner window's activation, while the menu is open.
        watching: Vec<Subscription>,
        clicks: Option<engine::menu::EventMonitor>,
    }

    fn width(rows: &[Row]) -> f32 {
        let chars = |s: &str| s.chars().count() as f32;
        let widest = rows
            .iter()
            .map(|r| match r {
                Row::Action { title, keys, .. } => chars(title) * 7.2 + keys.as_ref().map_or(0., |k| chars(k) * 6.6 + 24.),
                Row::Submenu(title, _) => chars(title) * 7.2 + 24.,
                Row::Separator => 0.,
            })
            .fold(0., f32::max);
        (widest + SLOT + 40.).clamp(180., 420.)
    }

    fn height(rows: &[Row]) -> f32 {
        rows.iter().map(Row::height).sum::<f32>() + 2. * PAD + 2.
    }

    pub(super) fn open(
        owner: engine::Host,
        rows: Rc<Vec<Row>>,
        at: Option<(f64, f64)>,
        above: bool,
        done: oneshot::Sender<usize>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let mouse = window.mouse_position();
        let (x, y) = at.map_or((f32::from(mouse.x), f32::from(mouse.y)), |(x, y)| (x as f32, y as f32));
        let (w, h) = (width(&rows), height(&rows));
        let y = if above && at.is_some() { y - h } else { y };
        let origin = window.bounds().origin;
        let origin = (f32::from(origin.x), f32::from(origin.y));
        let display = window.display(cx);
        let area = display.as_ref().map_or_else(
            || Bounds::new(point(0., 0.), size(f32::from(window.viewport_size().width), f32::from(window.viewport_size().height))),
            |d| {
                let b = d.bounds();
                Bounds::new(point(f32::from(b.origin.x) - origin.0, f32::from(b.origin.y) - origin.1), size(f32::from(b.size.width), f32::from(b.size.height)))
            },
        );
        let frame = fit(Bounds::new(point(x, y), size(w, h)), area);
        let display = display.map(|d| d.id());
        let menu = Menu {
            owner: owner.clone(),
            origin,
            display,
            area,
            levels: Vec::new(),
            opened: 0,
            hovering: 0,
            hovered: None,
            done: Some(done),
            watching: Vec::new(),
            clicks: None,
        };
        // One menu at a time, as with the system's: a right click while one is open opens the next.
        if let Some(open) = OPEN.take().and_then(|m| m.upgrade()) {
            open.update(cx, |m, cx| m.close(cx));
        }
        let state = cx.new(|_| menu);
        OPEN.set(Some(state.downgrade()));
        let keys = state.downgrade();
        let (tx, mut rx) = mpsc::unbounded();
        // The close a click queues may run after a key typed right after it; the key then closes
        // the menu itself and goes on to the window that was clicked.
        let clicked = Rc::new(std::cell::Cell::new(false));
        let flag = clicked.clone();
        let clicks = owner.on_mouse_down(move |_, _| {
            flag.set(true);
            drop(tx.unbounded_send(()));
        });
        state.update(cx, |menu, cx| {
            menu.watching = vec![
                cx.intercept_keystrokes(move |e, _, cx| {
                    if clicked.get() {
                        drop(keys.update(cx, |m, cx| m.close(cx)));
                    } else if keys.update(cx, |m, cx| m.key(&e.keystroke, cx)).is_ok() {
                        cx.stop_propagation();
                    }
                }),
                cx.observe_window_activation(window, |menu, window, cx| {
                    if !window.is_window_active() {
                        menu.close(cx);
                    }
                }),
            ];
            menu.clicks = clicks;
            cx.spawn(async move |this, cx| {
                if rx.next().await.is_some() {
                    this.update(cx, |m, cx| m.close(cx)).ok();
                }
            })
            .detach();
            menu.push(rows, frame, cx);
        });
    }

    #[cfg(test)]
    pub(super) fn fit_for_test(frame: Bounds<f32>, area: Bounds<f32>) -> Bounds<f32> {
        fit(frame, area)
    }

    /// `frame` moved inside `area` where it fits, flipped up or left where it does not.
    fn fit(frame: Bounds<f32>, area: Bounds<f32>) -> Bounds<f32> {
        let (left, top) = (area.origin.x + 4., area.origin.y + 4.);
        let (right, bottom) = (area.origin.x + area.size.width - 4., area.origin.y + area.size.height - 4.);
        let size = size(frame.size.width, frame.size.height.min(bottom - top));
        let x = frame.origin.x.min(right - size.width).max(left);
        let y = if frame.origin.y + size.height > bottom { (bottom - size.height).max(top) } else { frame.origin.y.max(top) };
        Bounds::new(point(x, y), size)
    }

    impl Menu {
        fn push(&mut self, rows: Rc<Vec<Row>>, frame: Bounds<f32>, cx: &mut Context<Self>) {
            let (origin, display) = (self.origin, self.display);
            let depth = self.levels.len();
            self.opened += 1;
            let id = self.opened;
            self.levels.push(Level { rows, selected: None, frame, window: None, id, scroll: ScrollHandle::new() });
            let screen = Bounds::new(point(px(origin.0 + frame.origin.x), px(origin.1 + frame.origin.y)), size(px(frame.size.width), px(frame.size.height)));
            let state = cx.entity();
            let owner = self.owner.clone();
            cx.defer(move |cx| {
                let opened = cx.open_window(popup_options(screen, display, false), |window, cx| {
                    if let Some(host) = engine::Host::from_window(window) {
                        host.round_corners(0., 0., 0., 0., f64::from(Theme::radius_card()));
                        owner.follow(&host);
                        host.never_activate();
                    }
                    cx.new(|cx| {
                        cx.observe(&state, |_, _, cx| cx.notify()).detach();
                        View { state: state.clone(), depth }
                    })
                });
                let handle = opened.ok().map(|h| *h);
                state.update(cx, |menu, cx| match menu.levels.get_mut(depth).filter(|l| l.id == id) {
                    Some(level) => level.window = handle,
                    None => drop(handle.map(|h| h.update(cx, |_, window, _| window.remove_window()))),
                });
            });
        }

        /// Closes the levels deeper than `depth`.
        fn truncate(&mut self, depth: usize, cx: &mut App) {
            self.hovered = None;
            for level in self.levels.drain(depth + 1..) {
                if let Some(window) = level.window {
                    cx.defer(move |cx| drop(window.update(cx, |_, window, _| window.remove_window())));
                }
            }
        }

        fn close(&mut self, cx: &mut App) {
            self.done = None;
            self.watching.clear();
            self.clicks = None;
            if !self.levels.is_empty() {
                self.truncate(0, cx);
                if let Some(window) = self.levels.pop().and_then(|l| l.window) {
                    cx.defer(move |cx| drop(window.update(cx, |_, window, _| window.remove_window())));
                }
            }
        }

        /// The pointer over row `ix` of `depth`. While a deeper level is open from another row, the
        /// change waits `SUBMENU_GRACE`, so a pointer on its way into that submenu may cross rows.
        fn hover(&mut self, depth: usize, ix: usize, open: bool, cx: &mut Context<Self>) {
            if self.hovered.replace((depth, ix)) == Some((depth, ix)) {
                return;
            }
            self.hovering += 1;
            let leaving = self.levels.len() > depth + 1 && self.levels.get(depth).is_some_and(|l| l.selected != Some(ix));
            if !leaving {
                return self.select(depth, Some(ix), open, cx);
            }
            let ticket = self.hovering;
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SUBMENU_GRACE).await;
                this.update(cx, |m, cx| {
                    if m.hovering == ticket {
                        m.select(depth, Some(ix), open, cx);
                    }
                })
                .ok();
            })
            .detach();
        }

        fn select(&mut self, depth: usize, ix: Option<usize>, open: bool, cx: &mut Context<Self>) {
            let deeper = self.levels.len() > depth + 1;
            let Some(level) = self.levels.get_mut(depth) else { return };
            if level.selected == ix && (!open || deeper) {
                return;
            }
            level.selected = ix;
            if let Some(ix) = ix {
                level.scroll.scroll_to_item(ix);
            }
            let (frame, rows, scrolled) = (level.frame, level.rows.clone(), f32::from(level.scroll.offset().y));
            self.truncate(depth, cx);
            if let (true, Some(ix)) = (open, ix)
                && let Some(Row::Submenu(_, children)) = rows.get(ix).filter(|r| r.enabled())
            {
                // The submenu's first row level with the row that opened it.
                let top = frame.origin.y + scrolled + rows[..ix].iter().map(Row::height).sum::<f32>();
                let (w, h) = (width(children), height(children));
                let right = frame.origin.x + frame.size.width - 2.;
                let x = if right + w > self.area.origin.x + self.area.size.width - 4. { frame.origin.x - w + 2. } else { right };
                self.push(children.clone(), fit(Bounds::new(point(x, top), size(w, h)), self.area), cx);
            }
            cx.notify();
        }

        fn activate(&mut self, depth: usize, ix: usize, cx: &mut Context<Self>) {
            match self.levels.get(depth).and_then(|l| l.rows.get(ix)) {
                Some(Row::Action { enabled: true, value, .. }) => {
                    let value = *value;
                    if let Some(done) = self.done.take() {
                        done.send(value).ok();
                    }
                    self.close(cx);
                }
                Some(Row::Submenu(..)) => {
                    self.select(depth, Some(ix), true, cx);
                    if let Some(first) = self.levels.get(depth + 1).and_then(|l| l.rows.iter().position(Row::enabled)) {
                        self.levels[depth + 1].selected = Some(first);
                    }
                }
                _ => {}
            }
        }

        /// Every key goes to the menu while it is open, as with a system menu.
        fn key(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) {
            self.hovering += 1;
            self.hovered = None;
            let Some(deepest) = self.levels.len().checked_sub(1) else { return };
            // A submenu the pointer opened has no row selected yet; arrows move in the row above it.
            let depth = if self.levels[deepest].selected.is_none() && deepest > 0 { deepest - 1 } else { deepest };
            let level = &self.levels[depth];
            let enabled: Vec<usize> = level.rows.iter().enumerate().filter(|(_, r)| r.enabled()).map(|(ix, _)| ix).collect();
            let at = level.selected.and_then(|s| enabled.iter().position(|e| *e == s));
            let step = |forward: bool| match at {
                None if forward => enabled.first().copied(),
                None => enabled.last().copied(),
                Some(i) if forward => enabled.get((i + 1) % enabled.len()).copied(),
                Some(i) => enabled.get((i + enabled.len() - 1) % enabled.len()).copied(),
            };
            match keystroke.key.as_str() {
                "down" => self.select(depth, step(true), false, cx),
                "up" => self.select(depth, step(false), false, cx),
                "home" => self.select(depth, enabled.first().copied(), false, cx),
                "end" => self.select(depth, enabled.last().copied(), false, cx),
                "enter" | "space" | "right" => {
                    if let Some(ix) = level.selected {
                        let sub = matches!(level.rows.get(ix), Some(Row::Submenu(..)));
                        if keystroke.key != "right" || sub {
                            self.activate(depth, ix, cx);
                        }
                    }
                }
                "left" if deepest > 0 => {
                    self.truncate(deepest - 1, cx);
                    cx.notify();
                }
                "escape" if deepest > 0 => {
                    self.truncate(deepest - 1, cx);
                    cx.notify();
                }
                "escape" => self.close(cx),
                _ => {}
            }
        }
    }

    struct View {
        state: Entity<Menu>,
        depth: usize,
    }

    impl Render for View {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let menu = self.state.read(cx);
            let Some(level) = menu.levels.get(self.depth) else { return div().into_any_element() };
            let (depth, state) = (self.depth, self.state.clone());
            let reduce = crate::motion::reduced();
            let rows = level.rows.iter().enumerate().map(|(ix, row)| {
                let selected = level.selected == Some(ix);
                let state = state.clone();
                let row = match row {
                    Row::Separator => {
                        div().h(px(RULE)).flex_none().flex().items_center().px_2().child(div().h(px(1.)).flex_1().bg(Theme::separator())).into_any_element()
                    }
                    Row::Action { title, keys, checked, enabled, image, dot, .. } => {
                        let glyph = Some(browser_core::command::glyph(title)).filter(|g| *g != "command").and_then(Icon::named);
                        let lead = if *checked {
                            Some(icon(Icon::Check, SLOT, Theme::accent()).into_any_element())
                        } else if let Some(image) = image {
                            Some(img(image.clone()).size(px(SLOT)).into_any_element())
                        } else if let Some(rgb) = dot {
                            Some(div().size(px(10.)).m(px(3.)).rounded_full().bg(gpui::rgb(*rgb)).into_any_element())
                        } else {
                            glyph.map(|g| icon(g, SLOT, if *enabled { Theme::muted() } else { Theme::faint() }).into_any_element())
                        };
                        line(("menu-row", ix), selected, *enabled, lead, title.clone())
                            .children(keys.clone().map(|k| div().flex_none().text_size(px(TEXT_SMALL)).text_color(Theme::faint()).child(k)))
                            .on_mouse_move(move |_, _, cx| state.update(cx, |m, cx| m.hover(depth, ix, false, cx)))
                            .when(*enabled, |d| {
                                let state = self.state.clone();
                                d.on_mouse_up(MouseButton::Left, move |_, _, cx| state.update(cx, |m, cx| m.activate(depth, ix, cx)))
                            })
                            .into_any_element()
                    }
                    Row::Submenu(title, _) => {
                        let enabled = row.enabled();
                        line(("menu-row", ix), selected, enabled, None, title.clone())
                            .child(icon(Icon::ChevronRight, 12., Theme::faint()))
                            .on_mouse_move(move |_, _, cx| state.update(cx, |m, cx| m.hover(depth, ix, true, cx)))
                            .into_any_element()
                    }
                };
                crate::motion::stagger_in(div().flex_none().child(row), ("menu-in", ix), ix, reduce)
            });
            let radius = Theme::radius_row();
            let list = div().id("menu").size_full().p(px(PAD)).flex().flex_col().overflow_y_scroll().track_scroll(&level.scroll);
            let list = crate::glide::track("menu-glide", list).pill(move || div().rounded(px(radius)).bg(Theme::hover())).children(rows);
            let on_glass = if Theme::floats_drawn() { crate::glass::floating } else { crate::glass::control };
            let panel = on_glass(crate::controls::glass_surface(Theme::radius_card()), Theme::radius_card())
                .size_full()
                .when(Theme::liquid().is_none(), |d| d.shadow(Elevation::Floating.shadow()))
                .text_size(px(TEXT))
                .text_color(Theme::text())
                .child(list);
            crate::motion::fade_in(panel, "menu-open", reduce)
        }
    }

    fn line(id: (&'static str, usize), selected: bool, enabled: bool, lead: Option<gpui::AnyElement>, title: SharedString) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .h(px(ROW))
            .flex_none()
            .px_2()
            .flex()
            .items_center()
            .gap_2()
            .relative()
            .rounded(px(Theme::radius_row()))
            .child(crate::glide::spot(selected && enabled, Theme::radius_row()))
            .text_color(if enabled { Theme::text() } else { Theme::faint() })
            .child(div().size(px(SLOT)).flex_none().flex().items_center().justify_center().children(lead))
            .child(div().flex_1().min_w_0().one_line(title))
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::windows::{Row, fit_for_test, rows};
    use engine::menu::Item;
    use gpui::{Bounds, point, size};

    #[test]
    fn values_keep_their_rows_through_submenus() {
        let mut values = Vec::new();
        let menu =
            rows(vec![Item::action("A", 'a'), Item::Separator, Item::Submenu("S".into(), vec![Item::action("B", 'b')]), Item::action("C", 'c')], &mut values);
        let value = |row: &Row| match row {
            Row::Action { value, .. } => values[*value],
            _ => None,
        };
        assert_eq!(value(&menu[0]), Some('a'));
        let Row::Submenu(_, inner) = &menu[2] else { panic!("a submenu") };
        assert_eq!(value(&inner[0]), Some('b'));
        assert_eq!(value(&menu[3]), Some('c'));
    }

    #[test]
    fn a_menu_moves_onto_the_screen() {
        let screen = Bounds::new(point(0., 0.), size(800., 600.));
        assert_eq!(fit_for_test(Bounds::new(point(100., 100.), size(200., 100.)), screen).origin, point(100., 100.));
        assert_eq!(fit_for_test(Bounds::new(point(700., 550.), size(200., 100.)), screen).origin, point(596., 496.), "past the right and bottom edges");
        let tall = fit_for_test(Bounds::new(point(-50., 10.), size(200., 900.)), screen);
        assert_eq!((tall.origin, tall.size.height), (point(4., 4.), 592.), "taller than the screen, it scrolls");
    }
}
