//! Pointing at an element of the page, to hide it on its site for good (Zap Element) or to take a
//! picture of it, and typing a snippet into the page's focused field.

use browser_core::tabs::TabKey;
use browser_core::{capture, snippets};
use engine::view_policy::SnapshotArea;
use rune::{El, Tx, row, text};
use shield::{ShieldLevel, lists};
use url::Url;

use crate::design::{Palette, radius, space, text as type_};
use crate::icons::glyph;
use crate::library::view::pill;
use crate::state::State;
use crate::tools::{Answer, Asked, Shot, crop, web_link};
use crate::web::{Msg, on_view};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aim {
    Hide,
    Capture,
}

pub struct Picking {
    key: TabKey,
    url: String,
    aim: Aim,
}

const HIDE_HINT: &str = "Click the element to hide. Esc cancels.";

impl State {
    /// The level a tool asks before it runs a script on a page: as stored, and Lockdown when the
    /// store cannot say, so a profile that is not open yet never counts as Standard.
    pub fn stored_level(&self, key: TabKey, url: &str) -> ShieldLevel {
        let Some((private, profile)) = self.profile_of(key) else { return ShieldLevel::Lockdown };
        let store = self.core.store(private);
        let (Ok(profile), Ok(overrides)) = (store.profile(profile), store.site_overrides(profile)) else { return ShieldLevel::Lockdown };
        let overrides = std::rc::Rc::new(std::cell::RefCell::new(overrides.into_iter().collect()));
        browser_core::site::effective_level(&profile, &overrides, Url::parse(url).ok().as_ref())
    }

    /// Whether a page is at Lockdown, where no script of Tarn's runs.
    pub fn locked_down(&self, key: TabKey, url: &str) -> bool {
        self.stored_level(key, url) == ShieldLevel::Lockdown
    }

    /// Lets the user point at an element of the shown page; asking again lets go.
    pub fn pick(&mut self, aim: Aim) {
        if self.stop_picking() == Some(aim) {
            return;
        }
        let Some((key, asked)) = self.asked().filter(|(k, a)| web_link(&a.url) && self.pages.contains_key(k)) else {
            return self.show_toast("Open a web page first");
        };
        if self.locked_down(key, &asked.url) {
            return match aim {
                Aim::Capture => self.hold_warning(capture::NO_PICKER),
                Aim::Hide => self.show_toast("Elements cannot be hidden on a Lockdown page"),
            };
        }
        if aim == Aim::Hide && key.private {
            return self.show_toast("A private space keeps no hidden elements");
        }
        self.close_overlays();
        self.close_tools();
        self.tools.picking = Some(Picking { key, url: asked.url.clone(), aim });
        let send = self.engine.sink(key, Msg::Tool);
        let done = move |picked: String| send(Answer::Picked(aim, asked.clone(), picked));
        if let Some(page) = self.pages.get(&key) {
            on_view!(page, v => match aim {
                Aim::Hide => v.pick_element(done),
                Aim::Capture => v.pick_rect(done),
            });
        }
    }

    /// Ends a pick that still waits; what it was for.
    pub fn stop_picking(&mut self) -> Option<Aim> {
        let p = self.tools.picking.take()?;
        if let Some(page) = self.pages.get(&p.key) {
            on_view!(page, v => v.stop_picking());
        }
        self.covers(p.key, &p.url).then_some(p.aim)
    }

    pub fn picked(&mut self, key: TabKey, aim: Aim, asked: Asked, answer: String) {
        self.tools.picking.take_if(|p| p.key == key && p.aim == aim);
        if answer.is_empty() || !self.covers(key, &asked.url) {
            return;
        }
        match aim {
            Aim::Hide => self.hide_element(key, &asked, &answer),
            Aim::Capture => self.capture_element(key, asked, &answer),
        }
    }

    /// Hides the picked element on its host. The selector comes from page content, so only the
    /// picker's own shape is stored.
    fn hide_element(&mut self, key: TabKey, asked: &Asked, selector: &str) {
        let Some(host) = Url::parse(&asked.url).ok().and_then(|u| u.host_str().map(str::to_owned)) else { return };
        if key.private || lists::kept_zaps([(&*host, selector)]).next().is_none() || self.locked_down(key, &asked.url) {
            return self.show_toast("This element cannot be hidden");
        }
        if self.hidden_elements(&host).len() >= lists::MAX_ZAPS_PER_SITE {
            return self.show_toast("This site has as many hidden elements as Tarn keeps");
        }
        if self.core.disk.zap_element(asked.profile, &host, selector).is_ok() {
            self.restyle(asked.profile);
            let selector = selector.to_owned();
            // WebKit applies a new rule list with the page's next load.
            let later = self.pages.get(&key).is_some_and(|p| p.webkit().is_some());
            let said = if later { "Element hidden from the next load on. Reload to hide it now." } else { "Element hidden on this site" };
            self.offer(said, "Undo", move |s, _| s.unhide(&host, Some(&selector)));
        }
    }

    fn capture_element(&mut self, key: TabKey, asked: Asked, answer: &str) {
        let Some(page) = self.pages.get(&key) else { return };
        // The answer is in CSS pixels, of which a zoomed page has fewer.
        let ((w, h), zoom) = (page.size.get(), page.zoom());
        let css = (f64::from(w) / zoom, f64::from(h) / zoom);
        let Some(SnapshotArea::Rect { x, y, width, height }) = capture::element_area(answer, css) else { return self.show_toast(capture::OFF_SCREEN) };
        let send = self.engine.sink(key, Msg::Tool);
        let done = move |png: Option<Vec<u8>>| send(Answer::Cut([x, y, width, height].map(|v| v / css.0.max(1.0)), asked.clone(), png));
        if let Some(v) = page.osr() {
            v.snapshot_png(done);
        } else if let Some(v) = page.webkit() {
            v.snapshot_png(None, done);
        }
    }

    /// The page's picture came: cuts out `part`, in shares of the page's width.
    pub fn cut_out(&mut self, key: TabKey, part: [f64; 4], asked: Asked, png: Option<Vec<u8>>) {
        let image = png.and_then(|b| rune::image::png_rgba_bytes(&b));
        let cut = image.and_then(|image| crop(&image, part.map(|v| v * f64::from(image.0))));
        self.save_capture(key.private, Shot::Area, asked, cut);
    }

    /// Types a snippet into the field the page has the focus in.
    pub fn insert_snippet(&mut self, key: TabKey, id: store::Id) {
        let (Some(text), Some(t)) = (crate::library::snippets::snippet_text(self, id), self.model.tab(key)) else { return };
        if self.locked_down(key, &t.url) {
            return self.hold_warning(snippets::NO_INSERT);
        }
        let send = self.engine.sink(key, Msg::Tool);
        let done = move |answer: String| send(Answer::Typed(answer));
        self.type_in_page(key, text, done);
    }
}

/// What to do while the page waits for a click, with a way out; the page has the keyboard then.
pub fn hint(s: &State, p: &Palette) -> Option<El> {
    let picking = s.tools.picking.as_ref().filter(|a| s.covers(a.key, &a.url))?;
    let (icon, words) = match picking.aim {
        Aim::Hide => ("eye-off", HIDE_HINT),
        Aim::Capture => ("camera", capture::ELEMENT_HINT),
    };
    Some(banner("pick-hint", icon, words, p, |s, _| {
        s.stop_picking();
    }))
}

/// A line over the page that says what the pointer does now, and Cancel.
pub fn banner(key: &'static str, icon: &'static str, words: &'static str, p: &Palette, cancel: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    row().key(key).pin(Some(0.0), Some(space::S5), Some(0.0), None).center().child(
        row()
            .key(format!("{key}-line"))
            .role("status")
            .label(words)
            .h(34.0)
            .pl(space::S5)
            .pr(space::S2)
            .gap(space::S4)
            .radius(radius::float())
            .center_y()
            .fill(p.float)
            .border(1.0, p.line)
            .shadow(6.0, 20.0, p.shadow)
            .transition(crate::menus::pop(rune::Side::Bottom, rune::Align::Center))
            .child(glyph(icon, 14.0, p.ink_muted))
            .child(text(words).font(type_::BODY).color(p.ink))
            .child(pill(format!("{key}-cancel"), "Cancel", false, p, cancel)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;

    #[test]
    fn a_picked_element_is_hidden_on_its_host_and_undo_shows_it() {
        let mut s = fresh();
        s.new_tab("https://a.test/x");
        let (key, asked) = s.asked().unwrap();
        for bad in ["", "body", "p { color: red }", "*"] {
            s.picked(key, Aim::Hide, asked.clone(), bad.into());
        }
        assert!(s.hidden_elements("a.test").is_empty(), "only the picker's own shape");
        s.picked(key, Aim::Hide, asked.clone(), "#top > p".into());
        assert_eq!(s.hidden_elements("a.test"), ["#top > p"]);
        s.unhide("a.test", Some("#top > p"));
        assert!(s.hidden_elements("a.test").is_empty());
        for (host, selector) in [("a.test", "#top > p"), ("a.test", "#side"), ("b.test", "#top")] {
            s.core.disk.zap_element(asked.profile, host, selector).unwrap();
        }
        s.unhide("a.test", None);
        assert!(s.hidden_elements("a.test").is_empty());
        assert_eq!(s.hidden_elements("b.test"), ["#top"], "another site keeps its own");
        s.load_in(key, "http://[::1]/");
        let (_, there) = s.asked().unwrap();
        s.picked(key, Aim::Hide, there, "#top > p".into());
        assert!(s.hidden_elements("[::1]").is_empty(), "no rule can name this host, so nothing says it is hidden");
        s.load_in(key, "https://b.test/");
        s.picked(key, Aim::Hide, asked, "#top > p".into());
        assert!(s.hidden_elements("a.test").is_empty(), "the tab moved on since");
    }

    #[test]
    fn a_private_space_and_lockdown_hide_nothing() {
        let mut s = fresh();
        s.new_tab("https://a.test/");
        s.site_shield(Some(ShieldLevel::Lockdown));
        let (key, asked) = s.asked().unwrap();
        s.picked(key, Aim::Hide, asked, "#top".into());
        assert!(s.hidden_elements("a.test").is_empty());
        s.private_space();
        s.new_tab("https://a.test/");
        let (key, asked) = s.asked().unwrap();
        s.picked(key, Aim::Hide, asked.clone(), "#top".into());
        assert!(s.core.disk.zapped_elements(asked.profile).unwrap_or_default().is_empty());
        assert!(s.core.store(true).zapped_elements(asked.profile).unwrap_or_default().is_empty());
    }
}
