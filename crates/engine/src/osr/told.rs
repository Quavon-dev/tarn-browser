// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a screen reader is told of an offscreen Chromium page (`page_tree`), and what it does there.

use serde_json::{Value as Json, json};

use super::*;
use crate::page_tree::{Item, NodeId, PageTree};

/// A longer report is left out.
const REPORT: usize = 64 << 20;

#[derive(Default)]
pub(super) struct Told {
    tree: RefCell<PageTree>,
    changed: Cell<bool>,
}

impl Told {
    fn hear(&self, report: Option<&mut Value>, take: fn(&mut PageTree, &Json)) {
        let text = CefString::from(&write_json(report, JsonWriterOptions::default())).to_string();
        let Some(report) = Some(text).filter(|t| t.len() < REPORT).and_then(|t| serde_json::from_str(&t).ok()) else { return };
        take(&mut self.tree.borrow_mut(), &report);
        self.changed.set(true);
        wake();
    }

    pub(super) fn scrolled(&self, x: f64, y: f64) {
        self.tree.borrow_mut().scrolled(x, y);
        self.changed.set(true);
    }
}

wrap_accessibility_handler! {
    pub(super) struct Reports {
        told: Rc<Told>,
    }

    impl AccessibilityHandler {
        fn on_accessibility_tree_change(&self, value: Option<&mut Value>) {
            self.told.hear(value, PageTree::changed);
        }

        fn on_accessibility_location_change(&self, value: Option<&mut Value>) {
            self.told.hear(value, PageTree::moved);
        }
    }
}

impl OsrView {
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Has Chromium keep the page's tree and report it, which costs it time and memory: only while a
    /// screen reader runs.
    pub fn tell(&self, on: bool) {
        if let Some(host) = self.host() {
            host.set_accessibility_state(if on { State::ENABLED } else { State::DISABLED });
        }
        self.page.told.tree.take();
        self.page.told.changed.set(true);
    }

    /// The page and what has the keyboard in it, when that changed since the last call.
    pub fn take_told(&self) -> Option<(Vec<Item>, Option<NodeId>)> {
        let told = &self.page.told;
        told.changed.take().then(|| (told.tree.borrow().items(self.shape.scale.get()), told.tree.borrow().focused()))
    }

    /// Scrolls `node` into view and hands `then` its middle in the view.
    fn reach(&self, node: NodeId, then: impl FnOnce([f32; 2]) + 'static) {
        let Some((host, (element, top))) = self.host().zip(self.page.told.tree.borrow().element(node)) else { return };
        if !top {
            let place = self.page.told.tree.borrow().middle(node, self.shape.scale.get());
            let (width, height) = (self.shape.width.get() as f32, self.shape.height.get() as f32);
            if let Some([x, y]) = place.filter(|[x, y]| (0. ..width).contains(x) && (0. ..height).contains(y)) {
                then([x, y]);
            }
            return;
        }
        let (calls, zoom, params) = (self.calls.clone(), self.zoom(), json!({ "backendNodeId": element }));
        call(&host.clone(), &calls.clone(), "DOM.scrollIntoViewIfNeeded", params.clone(), move |_| {
            call(&host, &calls, "DOM.getContentQuads", params, move |answer| {
                let quad = answer.as_ref().and_then(|a| a["quads"][0].as_array()).map(|q| q.iter().filter_map(Json::as_f64).collect::<Vec<_>>());
                if let Some([ax, ay, _, _, cx, cy, ..]) = quad.as_deref() {
                    then([((ax + cx) / 2. * zoom) as f32, ((ay + cy) / 2. * zoom) as f32]);
                }
            });
        });
    }

    pub fn show_told(&self, node: NodeId) {
        self.reach(node, |_| {});
    }

    pub fn focus_told(&self, node: NodeId) {
        let element = self.page.told.tree.borrow().element(node);
        if let Some((host, (element, true))) = self.host().zip(element) {
            call(&host, &self.calls, "DOM.focus", json!({ "backendNodeId": element }), |_| {});
        }
    }

    /// Presses `node` as a click on its middle, the user's own as any click is.
    pub fn press_told(&self, node: NodeId) {
        let (page, shape, host) = (self.page.clone(), self.shape.clone(), self.host());
        self.reach(node, move |[x, y]| {
            if let Some(host) = host {
                host.send_mouse_move_event(Some(&MouseEvent { x: x as i32, y: y as i32, modifiers: 0 }), 0);
            }
            for up in [false, true] {
                click(&page, &shape, (x, y), Button::Left, up, 1, Mods::default());
            }
        });
    }
}
