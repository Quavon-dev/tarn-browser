//! A link opened over the page it is on: a tab of its own that the sidebar does not list until the
//! user keeps it. Closing it leaves nothing behind.

use browser_core::tabs::{Opened, TabKey};
use rune::{Align, El, Side, Tx, col, row, spacer, text};
use url::Url;

use crate::design::{Palette, radius, size, space, text as type_};
use crate::library::view::pill;
use crate::state::{State, Tab};
use crate::views::{button, favicon, tab_page};
use crate::web::Msg;

pub struct Peek {
    pub key: TabKey,
    /// The tab as the views draw it; `State::sync` keeps it.
    pub tab: Option<Tab>,
    /// Esc closes the peek also while its page has the keyboard.
    escape: Option<engine::menu::EventMonitor>,
}

const MAX_W: f32 = 1100.0;
const MARGIN: f32 = 48.0;

impl State {
    pub fn peeks(&self, key: TabKey) -> bool {
        self.tools.peek.as_ref().is_some_and(|p| p.key == key)
    }

    /// Opens `url` over the page of `opener`. Its first load is that page's link (S10), as a tab's
    /// opened from it is; `None` for a link the user gave Tarn. The burner keeps to its one tab.
    pub fn open_peek(&mut self, opener: Option<TabKey>, url: &str, from: Option<Option<Url>>) {
        self.close_peek();
        if self.model.burner_shown()
            && let Some(key) = self.model.active
        {
            self.drop_page(key);
            self.load_in(key, url);
            self.live_mut(key).safety.link = from;
            return;
        }
        let opened = opener.map_or(Opened::Typed, Opened::Link);
        let Some(key) = self.model.open_tab(&self.core, url, None, opened, browser_core::layout::TabPlacement::Top) else { return };
        self.close_overlays();
        self.tools.peek = Some(Peek { key, tab: None, escape: None });
        self.live_mut(key).safety.link = from;
        self.model.reload_space(&self.core);
        self.sync();
    }

    /// Shows a link from another app over the page, in the space its rule names; one already shown
    /// becomes a tab first, so no link hides another. `typed` as `nav_policy::app_link_typed`.
    pub fn peek_from_app(&mut self, url: &str, typed: bool) {
        self.keep_peek(false);
        self.follow_route(url);
        self.open_peek(None, url, (!typed).then_some(None));
    }

    /// Closes the peek and its tab; whether one was open.
    pub fn close_peek(&mut self) -> bool {
        let Some(peek) = self.tools.peek.take() else { return false };
        self.core.store(peek.key.private).delete_tab(peek.key.id).ok();
        self.forget_tab(peek.key);
        self.model.reload_space(&self.core);
        self.sync();
        true
    }

    /// Makes the peek a tab like any other, shown now or beside the page it was opened from.
    pub fn keep_peek(&mut self, split: bool) {
        let Some(peek) = self.tools.peek.take() else { return };
        let opener = self.model.active;
        self.sync();
        self.select_key(peek.key);
        if split && let Some(opener) = opener {
            self.split_with(Some(opener));
        }
        if let Some((url, title)) = self.model.tab(peek.key).map(|t| (t.url.clone(), t.title.clone())) {
            self.record_visit(peek.key, &url, &title);
        }
    }

    /// A question or a stopped load needs a tab's own card and address, so the peek becomes one.
    pub fn poll_peek(&mut self) {
        let Some(key) = self.tools.peek.as_ref().map(|p| p.key) else { return };
        if self.model.tab(key).is_none() {
            self.tools.peek = None;
            return self.sync();
        }
        if self.live.get(&key).is_some_and(|l| l.safety.asks()) {
            return self.keep_peek(false);
        }
        let send = self.engine.sink(key, Msg::Tool);
        let slot = self.pages.get(&key).and_then(|p| p.slot()).filter(|s| s.in_window());
        if let (Some(peek), Some(slot)) = (self.tools.peek.as_mut().filter(|p| p.escape.is_none()), slot) {
            peek.escape = engine::Host::from_window(slot).and_then(|h| h.on_escape(move || send(crate::tools::Answer::Leave)));
        }
    }
}

/// The peek over the card. No dimming: a page in the engine's own view cannot be drawn over with
/// something see-through.
pub fn view(s: &State, page: &Palette, dark: bool) -> Option<El> {
    let t = s.tools.peek.as_ref()?.tab.as_ref()?;
    // The bar names the site, so it keeps the fixed colours of security surfaces (S29).
    let p = &s.secure_palette();
    let act = |f: fn(&mut State)| {
        move |s: &mut State, tx: &mut Tx| {
            f(s);
            tx.instant();
        }
    };
    let lock = if t.secure { crate::icons::glyph("lock", 12.0, p.ink_faint) } else { crate::icons::glyph("triangle-alert", 12.0, p.danger) };
    let host = browser_core::command::history_detail(&t.url).0;
    let bar = row()
        .h(44.0)
        .pl(space::S5)
        .pr(space::S3)
        .gap(space::S3)
        .center_y()
        .child(favicon(t, size::FAVICON, p, dark))
        .child(lock)
        .child(text(browser_core::command::host_tail(&host, 60)).font(type_::STRONG).color(p.ink).truncate().shrink().min_w(0.0))
        .children((t.title != t.host).then(|| text(t.title.clone()).font(type_::BODY).color(p.ink_faint).truncate().shrink().min_w(0.0)))
        .child(spacer())
        .child(pill("peek-split", "Split View", false, p, act(|s| s.keep_peek(true))))
        .child(pill("peek-tab", "Open as Tab", false, p, act(|s| s.keep_peek(false))))
        .child(button("peek-close", "close", "Close", p).on_press(act(|s| {
            s.close_peek();
        })));
    let card = col()
        .key("peek")
        .role("dialog")
        .label(format!("Link from {host}"))
        .w_full()
        .max_w(MAX_W)
        .h_full()
        .radius(radius::FLOAT)
        .fill(s.secure_ground())
        .border(1.0, p.line)
        .shadow(16.0, 56.0, p.shadow)
        .transition(crate::menus::pop(Side::Bottom, Align::Center))
        .child(crate::views::outside(|s| {
            s.close_peek();
        }))
        .child(bar)
        .child(tab_page(s, t, page).radius(radius::FLOAT).clip_corners([0.0, 0.0, radius::FLOAT, radius::FLOAT]));
    Some(row().key("peek-place").pin(Some(MARGIN), Some(size::TOOLBAR + space::S4), Some(MARGIN), Some(space::S7)).justify_center().child(card))
}

#[cfg(test)]
mod tests {
    use crate::state::tests::fresh;

    #[test]
    fn a_peek_is_off_the_sidebar_until_kept_and_leaves_nothing_when_closed() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        let opener = s.model.active;
        s.open_peek(opener, "https://b.test/", None);
        let peek = s.tools.peek.as_ref().unwrap().key;
        assert_eq!((s.current().tabs.len(), s.model.active), (1, opener));
        assert!(s.tab(peek).is_some() && s.on_screen().contains(&peek));
        assert!(!s.bar.tabs.iter().any(|l| l.item.holds(peek)));
        assert!(s.close_tools(), "Esc closes it");
        assert!(s.model.tab(peek).is_none() && s.model.closed_tabs.newest().is_none());

        s.open_peek(opener, "https://b.test/", None);
        let peek = s.tools.peek.as_ref().unwrap().key;
        s.keep_peek(false);
        assert_eq!((s.current().tabs.len(), s.model.active), (2, Some(peek)));
    }

    #[test]
    fn a_link_from_another_app_peeks_and_the_next_one_keeps_it() {
        let mut s = fresh();
        s.peek_from_app("https://a.test/", false);
        let first = s.tools.peek.as_ref().unwrap().key;
        assert_eq!(s.live[&first].safety.link, Some(None), "judged as a link of no page");
        s.peek_from_app("http://localhost:3000/", true);
        let second = s.tools.peek.as_ref().unwrap().key;
        assert!(s.live[&second].safety.link.is_none(), "the user's own");
        assert_eq!((s.model.active, s.current().tabs.len()), (Some(first), 1));
    }

    #[test]
    fn showing_another_tab_closes_the_peek() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        let first = s.model.active.unwrap();
        s.new_tab("https://b.test/");
        s.open_peek(s.model.active, "https://c.test/", None);
        s.select_key(first);
        assert!(s.tools.peek.is_none());
        assert_eq!(s.current().tabs.len(), 2);
    }

    #[test]
    fn a_peek_counts_as_a_visit_once_kept() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        s.open_peek(s.model.active, "https://b.test/", None);
        let peek = s.tools.peek.as_ref().unwrap().key;
        s.record_visit(peek, "https://b.test/", "B");
        assert!(!s.history().iter().any(|h| h.url == "https://b.test/"));
        s.keep_peek(false);
        assert!(s.history().iter().any(|h| h.url == "https://b.test/"));
    }
}
