// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Who asked for each main-frame load of a view in the native app. A load of the shell carries a tag
//! as its request's timeout, which WebKit keeps through its redirects and no page can set. A page's
//! `history.back()` can bring an old tag back, so only the latest load's says who asked while that load
//! lives; an older one only ever cancels. Whatever cannot be told apart counts as a page's.

use engine::nav_policy::{OpenedAnyway, into_private_network, local_page};
use serde_json::{Value, json};
use url::Url;

use crate::rebuild::{Asked, blank, same_place};

/// The page a main-frame navigation comes from: the one `shown`, or the `frame` in it that is less trusted.
pub fn asking(frame: Url, shown: Url) -> Url {
    if local_page(&frame) { shown } else { frame }
}

/// What the shell hears of a new window at `url`: the page it counts as opened `from`, which judges its redirects too.
/// A `frame` of the page opens it, or the user from the page `shown`. `None` where that page may not reach it.
pub fn window(url: &Url, frame: Option<Url>, shown: Option<Url>, block_private_network: bool) -> Option<Value> {
    let from = match (frame, shown) {
        (Some(frame), Some(shown)) => Some(asking(frame, shown)),
        (_, shown) => shown,
    };
    let refused = into_private_network(url, from.as_ref(), false, block_private_network);
    (!refused).then(|| json!({ "url": url.as_str(), "from": from.as_ref().map(Url::as_str) }))
}

/// WebKit's own timeout, to which a load's tag adds less than a second.
const SECONDS: f64 = 60.0;
const TAGS: f64 = 65_536.0;

/// How WebKit asks about a main-frame navigation.
pub struct Step {
    /// The timeout of its request.
    pub tag: f64,
    pub url: Url,
    /// It goes through the history, whoever took the step.
    pub back: bool,
    /// The user's Back, Forward or Reload by one of the shell's controls led to it.
    pub history: bool,
    /// The view's address already is the target: at each redirect, and at once for a step the app or
    /// a swipe takes, but for a page's own step only if the page took that address before.
    pub named: bool,
    /// The view says that it loads.
    pub loading: bool,
}

struct Load<N> {
    id: Option<N>,
    url: Url,
    asked: Asked,
}

/// The loads of one view; `N` is WebKit's object for one.
pub struct Loads<N> {
    /// The shell's latest load, until that very load ends.
    own: Option<Load<N>>,
    /// Whether WebKit has asked about the first address of `own`.
    decided: bool,
    given: u32,
    /// The latest navigation of any other kind that was allowed.
    other: Option<Load<N>>,
    running: Option<N>,
    /// The shell's Reload of the page shown.
    again: Option<N>,
    /// The page shown has loaded, so a view that loads with nothing running has a step of the user's ahead.
    settled: bool,
    /// The view has no page, so only the shell or the user can start a load.
    empty: bool,
}

impl<N> Default for Loads<N> {
    fn default() -> Self {
        Loads { own: None, decided: false, given: 0, other: None, running: None, again: None, settled: false, empty: false }
    }
}

impl<N: PartialEq> Loads<N> {
    /// A new view starts without any; the tags go on.
    pub fn reset(&mut self) {
        *self = Loads { given: self.given, ..Loads::default() };
    }

    /// Takes note of the shell's load of `url` and answers its tag.
    pub fn set(&mut self, url: Url, asked: Asked) -> f64 {
        self.own = Some(Load { id: None, url, asked });
        self.again = None;
        self.decided = false;
        self.given += 1;
        self.tag()
    }

    /// WebKit's object for the load just set.
    pub fn named(&mut self, id: Option<N>) {
        if let Some(own) = &mut self.own {
            own.id = id;
        }
    }

    /// The tag of the shell's latest load, which has ended or not.
    pub fn tag(&self) -> f64 {
        SECONDS + f64::from(self.given) / TAGS
    }

    /// The shell's load, if it is what WebKit asks about. A file, which leads nowhere else, goes
    /// without a tag: WebKit keeps no way back to one loaded by a request.
    fn own(&self, tag: f64, url: Option<&Url>) -> Option<&Load<N>> {
        self.own.as_ref().filter(|own| tag == self.tag() || own.url.scheme() == "file" && Some(&own.url) == url)
    }

    /// Whether WebKit asks about the shell's latest load, or a redirect of it.
    pub fn is_own(&self, tag: f64, url: Option<&Url>) -> bool {
        self.own(tag, url).is_some()
    }

    /// Whether `id` is the shell's latest load.
    pub fn is(&self, id: Option<&N>) -> bool {
        id.is_some() && self.own.as_ref().is_some_and(|own| own.id.as_ref() == id)
    }

    /// The shell's Reload or step through the history started as `id`.
    pub fn steps(&mut self, id: Option<N>) {
        self.again = id;
    }

    /// The view lost its page.
    pub fn emptied(&mut self) {
        self.empty = true;
    }

    /// Whether `id` is what the shell started last, its load, its Reload or a step through the history,
    /// or a swipe in a view without a page.
    pub fn of_shell(&self, id: Option<&N>) -> bool {
        self.is(id) || id.is_some() && self.again.as_ref() == id
    }

    /// Whether the answer to what runs, which the view `shows` or not, ends the shell's latest load without a page.
    pub fn ends(&self, shows: bool) -> bool {
        !shows && self.runs()
    }

    /// As `of_shell`, of what runs.
    pub fn runs_of_shell(&self) -> bool {
        self.of_shell(self.running.as_ref())
    }

    /// Whether the shell's latest load runs.
    pub fn runs(&self) -> bool {
        self.is(self.running.as_ref())
    }

    /// Whether the shell's latest load may go on but does not run yet.
    pub fn due(&self) -> bool {
        self.decided && self.own.is_some() && !self.runs()
    }

    /// Whether a load by the shell with `tag` was replaced by a later one before WebKit asked about it.
    pub fn replaced(&self, tag: f64) -> bool {
        tag > SECONDS && tag < self.tag()
    }

    /// The page that led to the shell's load, if one did, once WebKit asks about its first address;
    /// `None` for any other navigation.
    pub fn first(&self, tag: f64, url: &Url) -> Option<Option<&Url>> {
        self.own(tag, Some(url)).filter(|_| !self.decided).map(|own| own.asked.page())
    }

    /// Who asks for `step`, and whether they may not go there by `private(url, from)`; `page` is the
    /// page that a navigation of no known load comes from.
    pub fn judge(&self, step: &Step, page: Url, private: impl Fn(&Url, Option<&Url>) -> bool) -> (Asked, bool) {
        let mut asked = self.asked(step, page);
        let refused = asked.refused(self.first(step.tag, &step.url).is_some(), &step.url, private);
        (asked, refused)
    }

    fn asked(&self, step: &Step, page: Url) -> Asked {
        if let Some(own) = self.own(step.tag, Some(&step.url)) {
            return own.asked.clone();
        }
        let swiped = step.back && self.settled && self.running.is_none() && step.loading;
        if step.named && (step.history || swiped) {
            return Asked::User(None);
        }
        let going = self.other.as_ref().filter(|load| step.named && load.id.is_some() && load.id == self.running);
        going.map(|load| &load.asked).filter(|asked| asked.page().map_or(step.back, |from| !local_page(from))).cloned().unwrap_or(Asked::Page(page))
    }

    /// `step` may go on, asked for by `asked`.
    pub fn allowed(&mut self, step: Step, asked: Asked) {
        if self.own(step.tag, Some(&step.url)).is_some() {
            self.decided = true;
            if let Some(own) = &mut self.own {
                (own.url, own.asked) = (step.url, asked);
            }
            return;
        }
        let ahead = self.other.take();
        // Of two that wait to start, the next start does not say which it is.
        let page_ahead = ahead.as_ref().is_some_and(|load| load.id.is_none() && load.asked.page().is_some());
        let asked = if page_ahead && asked.page().is_none() { Asked::Page(blank()) } else { asked };
        let id = ahead.and_then(|load| load.id).filter(|id| step.named && self.running.as_ref() == Some(id));
        self.other = Some(Load { id, url: step.url, asked });
    }

    /// The navigation to `url` with `tag` was stopped. Whether it was the shell's latest load.
    pub fn stopped(&mut self, tag: f64, url: Option<&Url>) -> bool {
        let own = self.own(tag, url).is_some();
        if own {
            self.own = None;
        }
        own
    }

    /// WebKit started the load `id` of `url`.
    pub fn started(&mut self, id: Option<N>, url: Option<&Url>)
    where
        N: Clone,
    {
        self.running.clone_from(&id);
        if id.is_none() || self.own.as_ref().is_some_and(|own| own.id == id) {
            return;
        }
        // The history a new view takes over may start a load of its own beside the shell's.
        if self.empty && self.own.is_none() {
            self.again.clone_from(&id);
        }
        let known = self.other.take().filter(|load| Some(&load.url) == url || load.asked.page().is_some());
        self.other = url.map(|url| Load { id, url: url.clone(), asked: known.map_or_else(|| Asked::Page(blank()), |load| load.asked) });
    }

    /// The load `id` showed its page (`committed`) or ended without one.
    pub fn ended(&mut self, id: Option<&N>, committed: bool) {
        self.settled &= !committed;
        self.empty &= !committed;
        let is = |load: &mut Load<N>| id.is_some() && load.id.as_ref() == id;
        self.own.take_if(is);
        self.other.take_if(is);
        self.again.take_if(|again| Some(&*again) == id);
        self.running.take_if(|running| Some(&*running) == id);
    }

    /// The page shown has loaded, or stopped loading.
    pub fn settled(&mut self) {
        self.settled = true;
    }

    /// Who asked for `url`, which a new view takes over from one that shows `shown`.
    pub fn carried(&self, url: &Url, shown: Option<Url>) -> Asked {
        // One that WebKit let through but never started, such as to a part of the page shown, is not on its way.
        let runs = |load: &&Load<N>| load.id.is_some() && load.id == self.running;
        let own = self.own.as_ref().filter(|own| !self.decided || runs(own));
        let on_the_way = [own, self.other.as_ref().filter(runs)].into_iter().flatten().find(|load| load.url == *url).map(|load| load.asked.clone());
        match (on_the_way, shown) {
            (Some(asked), shown) if asked.opened().is_some_and(|opened: &OpenedAnyway| !opened.covers(url)) => Asked::Page(shown.unwrap_or_else(blank)),
            (Some(asked), _) => asked,
            (None, Some(shown)) if same_place(&shown, url) => Asked::Again(shown),
            (None, shown) => Asked::Page(shown.unwrap_or_else(blank)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The timeout WebKit gives a page's own requests.
    const PAGE: f64 = i32::MAX as f64;
    const ROUTER: &str = "http://192.168.1.1/";
    const NAS: &str = "http://nas.local/";

    fn u(address: &str) -> Url {
        Url::parse(address).unwrap()
    }

    #[test]
    fn a_frame_reaches_home_only_where_it_and_its_page_do() {
        let refused = |frame: &str, shown: &str, target: &str| window(&u(target), Some(u(frame)), Some(u(shown)), true).is_none();
        assert!(refused("https://ads.test/", ROUTER, NAS));
        assert!(refused("about:blank", ROUTER, NAS));
        assert!(refused(NAS, "https://news.test/", ROUTER));
        assert!(!refused(NAS, ROUTER, NAS));
        assert!(!refused("https://ads.test/", ROUTER, "https://shop.test/"));
    }

    #[test]
    fn a_new_window_is_judged_by_who_opens_it_through_redirects_too() {
        let to = "https://shop.test/";
        for (frame, from, goes) in [(Some("https://ads.test/"), "https://ads.test/", false), (Some(NAS), ROUTER, true), (None, ROUTER, true)] {
            let told = window(&u(to), frame.map(u), Some(u(ROUTER)), true).unwrap();
            assert_eq!(told, json!({ "url": to, "from": from }));
            let mut v = View { loads: Loads::default(), shown: None };
            let tag = v.loads.set(u(to), Asked::given(&u(to), told["from"].as_str().map(u), false));
            assert!(v.goes(v.step(tag, to, true)));
            assert_eq!(v.goes(v.step(tag, NAS, true)), goes, "{frame:?}");
        }
    }

    /// A view and what WebKit reports about it.
    struct View {
        loads: Loads<u32>,
        shown: Option<Url>,
    }

    impl View {
        fn showing(address: &str) -> View {
            let mut view = View { loads: Loads::default(), shown: None };
            let tag = view.loads.set(u(address), Asked::User(None));
            view.loads.named(Some(1));
            assert!(view.goes(view.step(tag, address, true)));
            view.loads.started(Some(1), Some(&u(address)));
            view.shows(1, address);
            view.loads.settled();
            view
        }

        fn shows(&mut self, id: u32, address: &str) {
            self.loads.ended(Some(&id), true);
            self.shown = Some(u(address));
        }

        fn step(&self, tag: f64, address: &str, named: bool) -> Step {
            Step { tag, url: u(address), back: false, history: false, named, loading: named }
        }

        fn back(&self, address: &str, loading: bool) -> Step {
            Step { back: true, loading, ..self.step(PAGE, address, true) }
        }

        /// Whether `step` is let through.
        fn goes(&mut self, step: Step) -> bool {
            let page = self.shown.clone().unwrap_or_else(blank);
            let (asked, refused) = self.loads.judge(&step, page, |url, from| into_private_network(url, from, false, true));
            if refused {
                self.loads.stopped(step.tag, Some(&step.url));
            } else {
                self.loads.allowed(step, asked);
            }
            !refused
        }

        fn user_opens(&mut self, address: &str, id: u32) -> f64 {
            let tag = self.loads.set(u(address), Asked::User(None));
            self.loads.named(Some(id));
            tag
        }

        fn page_opens(&mut self, address: &str, id: u32) {
            assert!(self.goes(self.step(PAGE, address, false)));
            self.loads.started(Some(id), Some(&u(address)));
        }
    }

    #[test]
    fn a_replaced_load_takes_nothing_from_the_users_whenever_it_ends() {
        for shown in [true, false] {
            for before in [true, false] {
                let mut v = View::showing("https://a.test/");
                if !shown {
                    v = View { loads: Loads::default(), shown: None };
                }
                v.page_opens("https://b.test/slow", 2);
                let tag = v.user_opens(NAS, 3);
                if before {
                    v.loads.ended(Some(&2), false);
                }
                assert!(v.goes(v.step(tag, NAS, true)), "shown: {shown}, before: {before}");
                if !before {
                    v.loads.ended(Some(&2), false);
                }
                v.loads.started(Some(3), Some(&u(NAS)));
                assert!(v.goes(v.step(tag, ROUTER, true)), "one step on; shown: {shown}, before: {before}");
            }
        }
    }

    #[test]
    fn a_page_gains_nothing_from_the_users_load_beside_it() {
        let mut v = View::showing("https://a.test/");
        v.page_opens("https://a.test/slow", 2);
        let tag = v.user_opens(NAS, 3);
        assert!(!v.goes(v.step(PAGE, ROUTER, true)), "a redirect of the page's load");
        assert!(!v.goes(v.step(PAGE, NAS, true)), "the page's own way to that very address");
        assert!(v.goes(v.step(tag, NAS, true)), "neither uses up the user's");
        v.loads.started(Some(3), Some(&u(NAS)));
        assert!(!v.goes(v.step(PAGE, NAS, true)));
        assert!(v.goes(v.step(tag, ROUTER, true)));
        v.shows(3, ROUTER);
        assert!(v.goes(v.step(PAGE, NAS, false)), "a local page's own link");

        let mut v = View::showing("https://a.test/");
        let tag = v.user_opens("https://b.test/", 2);
        assert!(v.goes(v.step(tag, "https://b.test/", true)));
        v.loads.started(Some(2), Some(&u("https://b.test/")));
        v.shows(2, "https://b.test/");
        assert!(!v.goes(v.step(tag, ROUTER, true)), "a tag ends with its load");
    }

    #[test]
    fn of_two_loads_by_the_shell_only_the_later_one_goes_on() {
        let mut v = View::showing("https://a.test/");
        let first = v.user_opens("https://b.test/", 2);
        assert!(!v.loads.replaced(first));
        let second = v.user_opens("https://c.test/", 3);
        assert!(v.loads.replaced(first));
        assert!(!v.loads.replaced(second) && !v.loads.replaced(PAGE) && !v.loads.replaced(SECONDS), "nor a page's or a file");
        assert!(v.goes(v.step(second, "https://c.test/", true)));
    }

    #[test]
    fn the_shells_latest_load_is_due_until_it_runs_or_ends() {
        let mut v = View::showing("https://a.test/");
        let first = v.user_opens("https://b.test/", 2);
        assert!(!v.loads.due(), "WebKit has not asked yet");
        assert!(v.goes(v.step(first, "https://b.test/", true)));
        assert!(v.loads.due() && !v.loads.runs() && v.loads.is_own(first, None) && !v.loads.is_own(PAGE, Some(&u("https://b.test/"))));
        v.loads.started(Some(2), Some(&u("https://b.test/")));
        assert!(v.loads.runs() && !v.loads.due() && v.loads.is(Some(&2)) && !v.loads.is(Some(&1)) && !v.loads.is(None));
        v.loads.ended(Some(&2), false);
        assert!(!v.loads.runs() && !v.loads.due() && v.loads.tag() == first);
        let second = v.user_opens("https://b.test/", 3);
        assert!(v.loads.tag() == second && second != first);
        assert!(!v.loads.stopped(first, None) && v.loads.stopped(second, None) && !v.loads.stopped(second, None));
    }

    #[test]
    fn an_answer_without_a_page_ends_only_what_the_shell_started() {
        let mut v = View::showing("https://a.test/");
        v.page_opens("https://a.test/file", 2);
        assert!(!v.loads.ends(false) && !v.loads.runs_of_shell(), "a page's own load");
        let tag = v.user_opens("https://b.test/", 3);
        assert!(!v.loads.ends(false) && v.loads.of_shell(Some(&3)), "the user's does not run yet");
        assert!(v.goes(v.step(tag, "https://b.test/", true)));
        v.loads.started(Some(3), Some(&u("https://b.test/")));
        assert!(v.loads.ends(false) && !v.loads.ends(true) && v.loads.runs_of_shell());
        v.loads.ended(Some(&3), false);
        assert!(!v.loads.ends(false) && !v.loads.of_shell(Some(&3)) && !v.loads.of_shell(None));

        v.loads.steps(Some(4));
        v.loads.started(Some(4), Some(&u("https://a.test/")));
        assert!(v.loads.runs_of_shell() && !v.loads.ends(false), "Reload or Back, for which no address waits");
        v.user_opens("https://b.test/", 5);
        assert!(!v.loads.of_shell(Some(&4)) && v.loads.of_shell(Some(&5)), "replaced");
        v.loads.steps(Some(6));
        v.loads.started(Some(6), Some(&u("https://a.test/")));
        assert!(v.loads.runs_of_shell(), "Back while an address waits");
        v.page_opens("https://a.test/file", 7);
        assert!(!v.loads.runs_of_shell(), "what the page starts then");
    }

    #[test]
    fn a_swipe_in_a_view_that_lost_its_page_is_named_until_a_page_shows() {
        let to = "https://a.test/r";
        let mut v = View::showing("https://a.test/");
        v.page_opens("https://a.test/slow", 2);
        v.loads.emptied();
        assert!(!v.loads.of_shell(Some(&2)), "it began while there was a page");
        v.loads.ended(Some(&2), false);
        assert!(v.goes(v.back(to, false)));
        v.loads.started(Some(3), Some(&u(to)));
        assert!(v.loads.runs_of_shell() && !v.loads.runs());
        assert!(!v.goes(v.back(ROUTER, true)), "its number gives it no right");
        v.loads.ended(Some(&3), false);
        v.loads.started(Some(4), Some(&u(to)));
        assert!(v.loads.of_shell(Some(&4)), "still without a page");
        v.user_opens("https://b.test/", 5);
        assert!(!v.loads.of_shell(Some(&4)), "replaced");
        v.loads.started(Some(7), Some(&u(to)));
        assert!(!v.loads.of_shell(Some(&7)) && v.loads.of_shell(Some(&5)), "beside the user's address");
        v.shows(5, "https://b.test/");
        v.page_opens(to, 6);
        assert!(!v.loads.of_shell(Some(&6)), "a page's own");
    }

    #[test]
    fn a_file_the_user_opens_is_known_without_a_tag() {
        let (file, other) = ("file:///data/a.html", "file:///data/b.html");
        let mut v = View::showing("https://a.test/");
        v.user_opens(file, 2);
        assert_eq!(v.loads.first(SECONDS, &u(other)), None);
        assert_eq!(v.loads.first(SECONDS, &u(file)), Some(None));
        assert!(v.goes(v.step(SECONDS, file, true)));
        assert_eq!(v.loads.first(SECONDS, &u(file)), None, "once");
        v.user_opens("https://b.test/", 3);
        assert_eq!(v.loads.first(PAGE, &u("https://b.test/")), None, "a web address needs its tag");
    }

    #[test]
    fn only_a_step_the_view_took_itself_is_the_users() {
        let to = "https://a.test/r";
        for (swiped, settled, goes) in [(true, true, true), (false, true, false), (true, false, false)] {
            let mut v = View::showing("https://a.test/");
            v.page_opens("https://a.test/p", 2);
            v.shows(2, "https://a.test/p");
            if settled {
                v.loads.settled();
            }
            assert!(v.goes(v.back(to, swiped)));
            v.loads.started(Some(3), Some(&u(to)));
            assert_eq!(v.goes(v.back(ROUTER, true)), goes, "swiped: {swiped}, settled: {settled}");
        }

        let mut v = View::showing("https://a.test/");
        assert!(!v.goes(Step { named: false, ..v.back(ROUTER, false) }), "history.back()");
        assert!(v.goes(Step { history: true, ..v.back(to, true) }));
        v.loads.started(Some(2), Some(&u(to)));
        assert!(!v.goes(Step { named: false, ..v.back(ROUTER, true) }), "history.back() while the user's Back runs");
        assert!(v.goes(v.step(PAGE, to, true)), "the page goes where that Back goes");
        v.loads.started(Some(3), Some(&u(to)));
        assert!(!v.goes(v.step(PAGE, ROUTER, true)), "and is led on from there");
    }

    #[test]
    fn a_step_allowed_before_the_one_ahead_of_it_started_is_not_told_from_it() {
        let (page, user) = ("https://a.test/x", "https://a.test/r");
        let mut v = View::showing("https://a.test/");
        assert!(v.goes(Step { named: false, ..v.back(page, true) }));
        assert!(v.goes(Step { history: true, ..v.back(user, true) }));
        v.loads.started(Some(2), Some(&u(user)));
        assert!(!v.goes(v.back(ROUTER, true)), "the page's step started under the user's address");
        v.loads.started(Some(3), Some(&u(user)));
        assert!(!v.goes(v.back(ROUTER, true)));

        let mut v = View::showing("https://a.test/");
        assert!(v.goes(Step { history: true, ..v.back(page, true) }));
        assert!(v.goes(Step { history: true, ..v.back(user, true) }));
        v.loads.started(Some(2), Some(&u(user)));
        assert!(v.goes(v.back(ROUTER, true)), "both are the user's");
    }

    #[test]
    fn back_to_a_forms_answer_does_not_lead_on_to_the_home_network() {
        let to = "https://a.test/r";
        let mut v = View::showing("https://a.test/");
        assert!(v.goes(Step { history: true, ..v.step(PAGE, to, true) }));
        v.loads.started(Some(2), Some(&u(to)));
        assert!(!v.goes(v.step(PAGE, ROUTER, true)));
    }

    #[test]
    fn a_new_view_knows_whose_load_it_takes_over() {
        let page = "https://a.test/r";
        let again = |v: &mut View, address: &str| {
            let asked = v.loads.carried(&u(address), v.shown.take());
            v.loads.reset();
            let tag = v.loads.set(u(address), asked);
            v.loads.named(Some(9));
            let first = v.goes(v.step(tag, address, true));
            v.loads.started(Some(9), Some(&u(address)));
            (first, v.goes(v.step(tag, ROUTER, true)))
        };
        assert_eq!(again(&mut View::showing(page), page), (true, false), "the page shown");
        assert_eq!(again(&mut View::showing(page), "https://a.test/path"), (true, false), "under the address it took");
        assert_eq!(again(&mut View::showing(NAS), NAS), (true, true), "a local page");

        let mut v = View::showing(page);
        v.page_opens("https://b.test/", 2);
        assert_eq!(again(&mut v, "https://b.test/"), (true, false), "a page's load");
        let mut v = View::showing(page);
        let tag = v.user_opens(NAS, 2);
        assert_eq!(again(&mut v, NAS), (true, true), "the user's");
        assert!(!v.goes(v.step(tag, ROUTER, true)), "a tag ends with its view");

        let mut v = View::showing(page);
        v.loads.set(u(NAS), Asked::User(Some(OpenedAnyway::new(u(NAS)))));
        assert_eq!(again(&mut v, NAS), (true, false), "opened anyway, up to another host");
        assert_eq!(v.loads.carried(&u("https://b.test/"), Some(u(page))), Asked::Page(u(page)), "a load of nobody known");

        let (mut v, within) = (View::showing(page), "https://a.test/r#part");
        let tag = v.user_opens(within, 2);
        assert!(v.goes(v.step(tag, within, true)));
        assert_eq!(again(&mut v, within), (true, false), "a load that never started, as it stays on the page");
        let mut v = View::showing(page);
        let tag = v.user_opens(page, 2);
        assert!(v.goes(v.step(tag, page, true)));
        v.loads.started(Some(2), Some(&u(page)));
        assert_eq!(again(&mut v, page), (true, true), "the user's, on its way");
    }
}
