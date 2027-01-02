// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A page nobody sees: Browse for Me's results (threat model S40) and an easel's live clips (S35).
//! It loads as a page's link with its site's Shield rules, refuses downloads and passkeys, and
//! every address and redirect hop must pass the caller's gate.

use std::cell::RefCell;
use std::rc::Rc;

use engine::agent_scripts::Gate;
use engine::osr::{self, By, Opening, OsrEvent, OsrView, Readiness, Rules};
use rune::NativeView;
use shield::ShieldLevel;
use store::Id;
use url::Url;

use crate::native::{DataStore, Host, WebView};
use crate::state::State;

/// Its size, so a page lays out as in a window.
const SIZE: (f64, f64) = (1280.0, 800.0);

/// In WebKit where Tarn has it, else in Chromium.
pub enum Hidden {
    WebKit(WebView),
    Chromium(OsrView),
}

impl Hidden {
    pub fn agent(&self, script: &str, done: impl Fn(String) + 'static) {
        match self {
            Hidden::WebKit(view) => view.agent(script, done),
            Hidden::Chromium(view) => view.agent(script, done),
        }
    }

    /// The part a window would show, as PNG; WebKit scales it to `width` points.
    pub fn picture(&self, width: f64, done: impl Fn(Option<Vec<u8>>) + 'static) {
        match self {
            Hidden::WebKit(view) => view.snapshot_png(Some(width), done),
            Hidden::Chromium(view) => {
                view.set_hidden(false);
                view.snapshot_png(done);
            }
        }
    }
}

/// Turns what a hidden Chromium page reports into what `Event::hidden_step` reads: once the page
/// stops loading, its address and title.
fn events(send: impl Fn(engine::Event)) -> impl Fn(OsrEvent) {
    let (shown, title) = (RefCell::new(None), RefCell::new(String::new()));
    move |event| match event {
        OsrEvent::Engine(event) => {
            if let engine::Event::Committed { url, .. } = &event {
                shown.replace(Some(url.clone()));
            }
            send(event);
        }
        OsrEvent::Title(text) => drop(title.replace(text)),
        OsrEvent::Loading { loading: false, .. } => {
            let url = shown.borrow().clone();
            if let Some(url) = url {
                send(engine::Event::Finished { url, title: title.borrow().clone(), can_go_back: false, can_go_forward: false });
            }
        }
        _ => {}
    }
}

impl State {
    /// The level each address has in the profile's normal store, Lockdown when it is not open.
    pub fn level_in(&self, profile: Id) -> impl Fn(&Url) -> ShieldLevel + use<> {
        let core = self.core.clone();
        move |u: &Url| core.level(false, profile, Some(u)).unwrap_or(ShieldLevel::Lockdown)
    }

    /// Whether a hidden page of the profile must wait for Chromium to open `data`.
    pub fn hidden_waits(&self, profile: Id, data: &DataStore) -> bool {
        let Some(seat) = crate::native::seat(data) else { return false };
        if !osr::has_shield(&seat) {
            crate::web::give_shield(&self.core, (false, profile), &seat, Default::default());
        }
        osr::readiness(&seat) == Readiness::Opening
    }

    /// Loads `url` in a hidden page of the profile, with the cookies in `data`; WebKit's view is
    /// held by `slot`, which must be in a window.
    pub fn hidden_page(
        &self,
        profile: Id,
        data: &DataStore,
        slot: &NativeView,
        url: &Url,
        gate: Gate,
        send: impl Fn(engine::Event) + 'static,
    ) -> Option<Hidden> {
        let profiles = self.core.profiles.borrow();
        let rt = profiles.get(&(false, profile))?;
        let site_for = browser_core::site::site_for(rt.profile.clone(), rt.overrides.clone(), rt.rules.clone(), self.core.sets.clone());
        let site = site_for(url);
        if let Some(seat) = crate::native::seat(data) {
            // Nobody sees this page, so going on with an outdated Chromium does not reach it (S45).
            if crate::web::stale(&self.core) {
                return None;
            }
            let rules = Rules {
                lockdown: site.level == ShieldLevel::Lockdown,
                agent_gate: Some(gate),
                refuse_downloads: true,
                refuse_passkeys: true,
                stays_closed: true,
                ..Default::default()
            };
            let (by, size) = (By::Page(None), (SIZE.0 as f32, SIZE.1 as f32));
            let opening = Opening { seat, url: url.as_str(), by, size, ext: None, rules, sink: Rc::new(events(send)), downloads: Rc::new(|_| {}) };
            let view = OsrView::new(opening, 1.0)?;
            view.set_hidden(true);
            return Some(Hidden::Chromium(view));
        }
        crate::native::follow(&self.core, (false, profile), data);
        let host = Host::from_window(slot)?;
        let features = engine::Features { filtered: site.filtered, extensions: false };
        let view = crate::native::web_view(&host, data, site.level, features, site_for, Rc::new(send))?;
        crate::native::keep_hidden(&view, gate, url);
        view.set_frame(0.0, 0.0, SIZE.0, SIZE.1);
        view.set_visible(false);
        view.load_link(url, None);
        Some(Hidden::WebKit(view))
    }
}

#[cfg(test)]
mod tests {
    use engine::HiddenStep;

    use super::*;

    #[test]
    fn a_hidden_chromium_page_is_read_once_it_shows_an_address_and_stopped_loading() {
        let steps = Rc::new(RefCell::new(Vec::new()));
        let heard = steps.clone();
        let committed = std::cell::Cell::new(false);
        let hear = events(move |event| {
            committed.set(committed.get() || matches!(event, engine::Event::Committed { .. }));
            heard.borrow_mut().push(event.hidden_step(committed.get()));
        });
        let stopped = || OsrEvent::Loading { loading: false, back: false, forward: false };
        hear(stopped());
        assert!(steps.borrow().is_empty(), "nothing was shown yet");
        let url = Url::parse("https://a.test/").unwrap();
        hear(OsrEvent::Engine(engine::Event::Committed {
            url: url.clone(),
            title: String::new(),
            can_go_back: false,
            can_go_forward: false,
            error_page: false,
        }));
        hear(OsrEvent::Title("A".into()));
        hear(stopped());
        assert!(matches!(steps.borrow().last(), Some(HiddenStep::Read(at, title)) if *at == url && title == "A"));
    }
}
