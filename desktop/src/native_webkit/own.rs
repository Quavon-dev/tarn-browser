// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An extension's own page (popup, options, side panel, background): GTK's thread holds it, and the
//! window that shows it draws it as it draws a tab's.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use engine::Event;
use engine::osr::Cursor;
use engine::tarn_ext::{FrameId, PageSpec, SCHEME};
use shield::ShieldLevel;
use tarn_webkit::data::StoreKey;
use tarn_webkit::ext;
use tarn_webkit::serde_json::Value;
use url::Url;

use super::PageHost;
use super::data::{DataStore, Props};
use super::thread::{self, Own};
use super::view::WebView;
use crate::web::{Drawn, OwnPage};

/// The size of a popup until its document says one.
const POPUP_SIZE: (f32, f32) = (360.0, 480.0);

pub struct ExtensionPage(Rc<Page>);

struct Page {
    view: Rc<WebView>,
    store: StoreKey,
    level: ShieldLevel,
    lists: Vec<String>,
    spec: PageSpec,
    shown: Cell<bool>,
    size: Cell<(f32, f32)>,
    sink: Rc<dyn Fn(Event)>,
    closed: Rc<dyn Fn()>,
}

thread_local! {
    static PAGES: RefCell<HashMap<u64, Weak<Page>>> = RefCell::default();
}

impl Drop for Page {
    fn drop(&mut self) {
        PAGES.with_borrow_mut(|pages| pages.remove(&self.view.id()));
    }
}

/// Hands page `id` what GTK's thread heard of it.
pub fn hear(id: u64, said: Own) {
    if let Some(page) = PAGES.with_borrow(|pages| pages.get(&id).and_then(Weak::upgrade)) {
        page.hear(said);
    }
}

pub fn drawn(page: &ExtensionPage) -> Option<Rc<dyn OwnPage>> {
    Some(page.0.clone())
}

/// The switched-on lists a page of the profile is told of.
fn lists(props: &Props) -> Option<Vec<String>> {
    let (_, lists) = props.iter().find(|(name, _)| *name == "lists")?;
    Some(lists.as_array()?.iter().filter_map(Value::as_str).map(str::to_owned).collect())
}

impl Page {
    fn hear(&self, said: Own) {
        match said {
            Own::Message(json) => (self.sink)(Event::ExtensionMessage { world: self.spec.world.clone(), frame: FrameId::MAIN, origin: None, json }),
            Own::Link(url) => (self.sink)(Event::OpenTab { url, from: None, background: false, split: false }),
            Own::Size(width, height) => self.size.set((width as f32, height as f32)),
            Own::Gone => (self.closed)(),
        }
    }

    /// Whether `url` is one of the install's own pages; nothing else loads.
    fn owns(&self, url: &Url) -> bool {
        url.scheme() == SCHEME && url.host_str() == Some(self.spec.origin.as_str())
    }
}

impl ExtensionPage {
    /// `closed` runs when the page closes itself or its process ends. There is no page at Lockdown,
    /// for a store in memory or before the profile's lists are known.
    pub fn new(_: &PageHost, data: &DataStore, level: ShieldLevel, spec: PageSpec, sink: Rc<dyn Fn(Event)>, closed: Rc<dyn Fn()>) -> Option<Self> {
        let store = data.key().clone();
        if level == ShieldLevel::Lockdown || !matches!(store, StoreKey::Persistent(_)) {
            return None;
        }
        let lists = lists(&data.choices()()?)?;
        let view = Rc::new(WebView::for_extension(store.clone(), level)?);
        let page = Rc::new(Page { view, store, level, lists, spec, shown: Cell::new(false), size: Cell::new(POPUP_SIZE), sink, closed });
        PAGES.with_borrow_mut(|pages| pages.insert(page.view.id(), Rc::downgrade(&page)));
        Some(ExtensionPage(page))
    }

    pub fn load(&self, url: &Url) {
        let page = &self.0;
        if !page.owns(url) {
            return;
        }
        let PageSpec { origin, bootstrap, resources, rules, cors, .. } = page.spec.clone();
        let (key, level, lists, url) = (page.store.clone(), page.level, page.lists.clone(), url.clone());
        thread::open_own(page.view.id(), ext::PageSpec { key, level, lists, origin, url, bootstrap, resources, rules, cors });
    }

    pub fn post(&self, json: &str) {
        ext::post_page(self.0.view.id(), json.to_owned());
    }

    /// The servers the page may reach from now on (`PageSpec::rules`, `cors`).
    pub fn set_servers(&self, data: &DataStore, level: ShieldLevel, rules: Option<String>, cors: &[String]) {
        let lists = data.choices()().as_ref().and_then(lists).unwrap_or_else(|| self.0.lists.clone());
        ext::set_servers(self.0.view.id(), level, lists, rules, cors.to_vec());
    }

    pub fn close_popup(&self) {
        (self.0.closed)();
    }

    pub fn hide_web_search(&self) {}

    pub fn show_popup(&self, _: &PageHost, _: f64, _: f64) {}

    pub fn dock(&self, _: &PageHost, _: Option<(f64, f64, f64, f64)>) {}
}

impl OwnPage for Page {
    fn drawn(&self) -> Rc<dyn Drawn> {
        self.view.clone()
    }

    fn show(&self, _: bool) {
        if !self.shown.replace(true) {
            thread::show_own(self.view.id());
        }
    }

    fn popup_size(&self) -> (f32, f32) {
        self.size.get()
    }

    fn cursor(&self) -> Cursor {
        self.view.cursor().unwrap_or_default()
    }
}
