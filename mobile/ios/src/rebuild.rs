// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use engine::nav_policy::OpenedAnyway;
use url::Url;

/// How long after the user's swipe from the edge a step through the history counts as its own.
const SWIPED: Duration = Duration::from_secs(1);

/// Set by the native app, which judges a navigation by the page shown and the frame that asks.
pub static BY_PAGE: AtomicBool = AtomicBool::new(false);

pub fn by_page() -> bool {
    BY_PAGE.load(Ordering::Relaxed)
}

/// The page a view shows; WebKit's `named` address also follows one that changes only its path.
pub fn page_shown(by_page: bool, shown: Option<Url>, named: Option<Url>) -> Option<Url> {
    let same = match (&shown, &named) {
        (Some(shown), Some(named)) => same_place(shown, named),
        (shown, named) => shown == named,
    };
    if by_page && !same { shown } else { named }
}

/// Whether a page may take `b` as its own address in place of `a`.
pub fn same_place(a: &Url, b: &Url) -> bool {
    (a.scheme(), a.host_str(), a.port()) == (b.scheme(), b.host_str(), b.port())
}

/// Whether loading `url` only moves to a part of the page at `shown`, which starts no new page.
pub fn within(shown: &Url, url: &Url) -> bool {
    let bare = |url: &Url| {
        let mut url = url.clone();
        url.set_fragment(None);
        url
    };
    url.fragment().is_some() && bare(shown) == bare(url)
}

/// Whether the user pressed a link or a button: a script's click has no `button`, which iOS before 18.4 does not name.
pub fn pressed(button: Option<isize>) -> bool {
    button.is_some_and(|button| button != 0)
}

/// Whether a step through the history is the user's swipe: one ended `since` then, and the view has the step's address (`named`).
pub fn swiped(since: Option<Duration>, named: bool) -> bool {
    named && since.is_some_and(|since| since < SWIPED)
}

/// Whether a navigation WebKit calls a form `submitted_again` sends one. The redirect that answers it has that type too, but sends nothing.
pub fn resends(by_page: bool, submitted_again: bool, method: Option<&str>) -> bool {
    submitted_again && (!by_page || method.is_none_or(|method| method != "GET"))
}

/// Who asked for a main-frame load: the user, with Open Anyway as far as that holds, or a page.
#[derive(Clone, Debug, PartialEq)]
pub enum Asked {
    User(Option<OpenedAnyway>),
    /// The shell loads the page it shows once more; where that then leads is the page's doing.
    Again(Url),
    Page(Url),
}

impl Asked {
    /// Whose load of `url` the shell starts, `opener` being the page that led to it.
    pub fn given(url: &Url, opener: Option<Url>, anyway: bool) -> Self {
        opener.map_or_else(|| Asked::User(anyway.then(|| OpenedAnyway::new(url.clone()))), Asked::Page)
    }

    pub fn page(&self) -> Option<&Url> {
        match self {
            Asked::Page(page) => Some(page),
            Asked::User(_) | Asked::Again(_) => None,
        }
    }

    pub fn opened(&self) -> Option<&OpenedAnyway> {
        match self {
            Asked::User(opened) => opened.as_ref(),
            Asked::Again(_) | Asked::Page(_) => None,
        }
    }

    /// Whether they may not go to `url`, by `private(url, from)`. The user may, with Open Anyway only
    /// as far as that holds; `first` is the address a load of the shell starts with.
    pub fn refused(&mut self, first: bool, url: &Url, private: impl Fn(&Url, Option<&Url>) -> bool) -> bool {
        match self {
            Asked::User(None) => false,
            Asked::User(Some(opened)) => !first && !opened.follow(url) && private(url, None),
            Asked::Again(page) => !first && private(url, Some(page)),
            Asked::Page(page) => private(url, Some(page)),
        }
    }
}

/// Who asked for the load of `url` that a new view takes over from one that shows `shown`.
pub fn carried(url: &Url, shown: Option<Url>, asked: Option<Asked>) -> Asked {
    if shown.as_ref() == Some(url) {
        return Asked::User(None);
    }
    match asked {
        Some(Asked::User(Some(opened))) if !opened.covers(url) => Asked::Page(shown.unwrap_or_else(blank)),
        asked => asked.unwrap_or(Asked::User(None)),
    }
}

pub fn blank() -> Url {
    Url::parse("about:blank").expect("a valid address")
}

/// Whether the user's Open Anyway still holds for a navigation to `url`, and the page it comes
/// `from`. `redirect`: it is a further step of a load allowed that way, which no page stands behind.
pub fn hop(redirect: bool, opened: Option<&mut OpenedAnyway>, url: &Url, from: Option<Url>) -> (bool, Option<Url>) {
    if redirect { (opened.is_some_and(|opened| opened.follow(url)), None) } else { (false, from) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::nav_policy::into_private_network;

    #[test]
    fn the_page_shown_is_not_the_one_that_waits() {
        let u = |s: &str| Url::parse(s).ok();
        let (page, path, next) = (u("https://a.test/"), u("https://a.test/b"), u("https://nas.local/"));
        assert_eq!(page_shown(true, page.clone(), next.clone()), page);
        assert_eq!(page_shown(true, page.clone(), path.clone()), path, "a page that changed its path");
        assert_eq!(page_shown(true, None, next.clone()), None, "nothing shows yet");
        assert_eq!(page_shown(false, page, next.clone()), next);
    }

    #[test]
    fn only_a_press_or_a_fresh_swipe_is_the_users() {
        assert!(pressed(Some(1)) && !pressed(Some(0)) && !pressed(None));
        let ago = |millis| Some(Duration::from_millis(millis));
        assert!(swiped(ago(200), true));
        assert!(!swiped(ago(200), false) && !swiped(ago(1000), true) && !swiped(None, true));
    }

    #[test]
    fn a_form_is_sent_again_only_by_a_request_that_sends_it() {
        assert!(resends(true, true, Some("POST")) && resends(true, true, None) && !resends(true, true, Some("GET")));
        assert!(!resends(true, false, Some("POST")) && resends(false, true, Some("GET")));
    }

    #[test]
    fn only_a_part_of_the_page_shown_starts_no_page() {
        let part = |shown: &str, url: &str| within(&Url::parse(shown).unwrap(), &Url::parse(url).unwrap());
        assert!(part("https://a.test/x", "https://a.test/x#b") && part("https://a.test/x#a", "https://a.test/x#b"));
        assert!(!part("https://a.test/x#a", "https://a.test/x"), "without a part it loads the page again");
        assert!(!part("https://a.test/x", "https://a.test/y#b") && !part("https://a.test/x?1", "https://a.test/x?2#b"));
    }

    #[test]
    fn a_page_opened_anyway_can_be_loaded_again_and_its_load_ends_at_another_host() {
        let u = |s: &str| Url::parse(s).unwrap();
        let (nas, router) = (u("http://nas.local/"), u("http://192.168.1.1/"));
        let refused = |redirect, opened: Option<&mut OpenedAnyway>, url: &Url, from: &Url| {
            let (holds, from) = hop(redirect, opened, url, Some(from.clone()));
            into_private_network(url, from.as_ref(), holds, true)
        };
        assert!(!refused(false, None, &nas, &nas), "a reload of the page");
        assert!(refused(false, Some(&mut OpenedAnyway::new(nas.clone())), &nas, &u("https://a.test/")), "a page's own way there meanwhile");
        let mut opened = OpenedAnyway::new(nas.clone());
        assert!(!refused(true, Some(&mut opened), &u("http://nas.local/login"), &nas));
        assert!(refused(true, Some(&mut opened), &router, &nas), "a redirect to another device");
        assert!(refused(true, Some(&mut opened), &nas, &nas), "nor back again");
        assert!(refused(true, None, &nas, &nas));
    }

    #[test]
    fn a_new_view_keeps_whose_load_it_takes_over() {
        let u = |s: &str| Url::parse(s).unwrap();
        let (nas, page, next) = (u("http://nas.local/"), u("https://a.test/"), u("https://b.test/"));
        let opened = Asked::User(Some(OpenedAnyway::new(nas.clone())));
        let user = Asked::User(None);
        assert_eq!(carried(&next, Some(page.clone()), Some(Asked::Page(page.clone()))), Asked::Page(page.clone()), "a page's link");
        assert_eq!(carried(&next, Some(page.clone()), Some(user.clone())), user, "the user's own");
        assert_eq!(carried(&page, Some(page.clone()), Some(Asked::Page(next.clone()))), user, "the page that shows");
        assert_eq!(carried(&u("https://nas.local/a"), Some(page.clone()), Some(opened.clone())), opened);
        assert_eq!(carried(&next, Some(page.clone()), Some(opened.clone())), Asked::Page(page.clone()), "another host is the page's link");
        assert_eq!(carried(&next, None, Some(opened)), Asked::Page(blank()));
        let mut left = OpenedAnyway::new(nas.clone());
        left.follow(&next);
        assert_eq!(carried(&nas, Some(page.clone()), Some(Asked::User(Some(left)))), Asked::Page(page), "nor is the first host once it was left");
    }
}
