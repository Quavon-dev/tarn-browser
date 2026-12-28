// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The questions before Chromium is used: the first time the user chooses it, what it asks Google
//! for, and after it became the default, whether open pages move to it.

use browser_core::site::{GOOGLE_NOTICE, GOOGLE_NOTICE_SEEN, GOOGLE_NOTICE_TITLE};
use rune::{Align, Side, Tx};
use store::WebEngine;

use super::more::{cancel, words};
use super::{Entry, Item, TabKey};
use crate::state::State;
use crate::state::windows::{SETTINGS, Start};

/// What waits for an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    Tab(TabKey),
    Window,
    Default,
    /// Whether open WebKit pages follow the new default.
    Reload,
}

impl State {
    pub fn chromium_closed(&self) -> bool {
        matches!(self.core.chromium_staleness.get(), browser_core::staleness::Staleness::Unavailable(_))
    }

    /// Whether the user has agreed that Chromium connects to Google; if not, they are asked and
    /// `choice` runs once they do.
    pub fn agrees_to_google(&mut self, choice: Ask) -> bool {
        let agreed = self.core.disk.setting(GOOGLE_NOTICE_SEEN).ok().flatten().is_some();
        if !agreed {
            self.engine_ask = Some(choice);
        }
        agreed
    }

    pub fn new_chromium_window(&mut self, tx: &mut Tx) {
        if self.chromium_closed() {
            self.hold_warning(self.core.chromium_staleness.get().message());
        } else if self.agrees_to_google(Ask::Window) {
            self.open_window(Start::Chromium, tx);
        }
    }

    /// Open WebKit pages without an engine of their own; sleeping tabs already wake in the default.
    fn follows_default(&self) -> Vec<TabKey> {
        let open = self.pages.iter().filter(|(_, p)| p.engine() == WebEngine::WebKit).map(|(k, _)| *k);
        open.filter(|k| self.model.tab(*k).is_some_and(|t| t.web_engine.is_none() && self.engine_for(*k, &t.url) == WebEngine::Chromium)).collect()
    }
}

/// Asks what waits, in the window the choice was made in.
pub fn poll(s: &mut State, tx: &mut Tx) {
    let settings = tx.window_key() == Some(SETTINGS);
    let here = |ask: &mut Ask| matches!(ask, Ask::Default | Ask::Reload) == settings;
    let Some(ask) = s.engine_ask.take_if(here) else { return };
    let (at, side, align) = if settings { ("web-engine", Side::Bottom, Align::End) } else { ("toolbar", Side::Bottom, Align::Center) };
    (s.menu, s.menu_closed) = (None, None);
    if ask == Ask::Reload {
        let keys = s.follows_default();
        if keys.is_empty() {
            return;
        }
        let (tabs, them) = if keys.len() == 1 { ("tab is", "it") } else { ("tabs are", "them") };
        let detail = format!("{} open {tabs} still in WebKit. Reloading moves {them} to Chromium; back history and unsaved input are lost.", keys.len());
        let entries = vec![
            Entry::Header("Reload open tabs in Chromium?".into()),
            words(detail),
            Entry::Item(Item::new("reload", "Reload Tabs")),
            Entry::Item(Item::new("cancel", "Not Now")),
        ];
        return super::open(s, tx, at, side, align, 360.0, entries, move |s, picked, _| {
            if picked == "reload" {
                keys.iter().for_each(|k| s.drop_page(*k));
                s.sync();
            }
        });
    }
    let entries = vec![Entry::Header(GOOGLE_NOTICE_TITLE.into()), words(GOOGLE_NOTICE.into()), Entry::Item(Item::new("use", "Use Chromium")), cancel()];
    super::open(s, tx, at, side, align, 380.0, entries, move |s, picked, tx| {
        if picked != "use" || s.core.disk.set_setting(GOOGLE_NOTICE_SEEN, "1").is_err() {
            return;
        }
        match ask {
            Ask::Tab(key) => s.switch_engine(key),
            Ask::Window => s.new_chromium_window(tx),
            Ask::Default => s.set_default_engine(WebEngine::Chromium),
            Ask::Reload => {}
        }
    });
}
