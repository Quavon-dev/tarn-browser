// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Browse for Me (threat model S40): after the user sends a question, the shell loads the search
//! engine's results and at most `MAX_PAGES` of the pages they link in hidden views of a temporary
//! data store, and the pages' text goes with the question to the user's own provider. This holds
//! every decision; the shell only loads what `Browse` names, runs its scripts and hands back what
//! they answered.

use std::collections::HashSet;

use shield::ShieldLevel;
use store::Store;
use url::Url;

use crate::ai_features::AiFeature;
use crate::assistant::{Origin, Pill, allowed};
use crate::command::{ENGINES, Engine, search_url};

pub const MAX_PAGES: usize = 6;
/// The most text one page gives, in UTF-16 units: what the mobile components read at most.
pub const MAX_PAGE_CHARS: usize = 4 * 1024;
/// How long a hidden view may take for one page before the shell skips it.
pub const PAGE_TIMEOUT_MS: u64 = 15_000;
const MAX_LINKS: usize = 200;
const MAX_LINK_BYTES: usize = 2048;

/// The chat's button that sends the typed question with Browse for Me.
pub const BUTTON: &str = "Browse for Me";
pub const NOT_ALLOWED: &str = "Browse for Me is not available here: it never runs in a private space, a burner tab, at Lockdown or while a CLI has all access.";
pub const NO_QUESTION: &str = "Type a question first, then press Browse for Me.";
pub const NO_RESULTS: &str = "Browse for Me found no pages it could read.";
const SOURCES: &str = "Sources:";

/// One run: the search, then the result pages one after another in a hidden view.
#[derive(Clone, Debug)]
pub struct Browse {
    origin: Origin,
    question: String,
    engine: &'static str,
    engine_site: String,
    searching: bool,
    queue: Vec<Url>,
    total: usize,
    loading: Url,
    pages: Vec<Pill>,
}

impl Browse {
    /// A run for `question` from a chat at `origin`, searching `engine`, and the search page the
    /// shell loads first. Refused unless AI and Browse for Me are on for the profile, no CLI has
    /// all access, the chat may use the assistant at all and the profile's own level, which the
    /// hidden views get, is not Lockdown.
    pub fn start(store: &Store, origin: Origin, profile_level: ShieldLevel, engine: &'static Engine, question: &str) -> Result<(Self, Url), &'static str> {
        if !allowed(origin) || profile_level == ShieldLevel::Lockdown || !AiFeature::Browse.on(store, origin.profile) {
            return Err(NOT_ALLOWED);
        }
        let question = question.trim();
        if question.is_empty() {
            return Err(NO_QUESTION);
        }
        let search = search_url(engine, question);
        let engine_site = site(&search).ok_or(NOT_ALLOWED)?;
        let browse = Browse {
            origin,
            question: question.to_owned(),
            engine: engine.name,
            engine_site,
            searching: true,
            queue: Vec::new(),
            total: 0,
            loading: search.clone(),
            pages: Vec::new(),
        };
        Ok((browse, search))
    }

    pub fn origin(&self) -> Origin {
        self.origin
    }

    pub fn question(&self) -> &str {
        &self.question
    }

    /// Whether a hidden view may load `url`, as an address or a redirect hop: a web page that is
    /// no local file or home-network address (S10) and whose site is not at Lockdown.
    pub fn may_load(url: &Url, level_of: impl Fn(&Url) -> ShieldLevel) -> bool {
        matches!(url.scheme(), "http" | "https")
            && url.host_str().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && !shield::rules::local_target(url)
            && level_of(url) != ShieldLevel::Lockdown
    }

    /// The script the shell runs in the hidden view once it shows `shown`: the result links while
    /// searching, else the page's text. `None` when the view shows a page it may not keep.
    pub fn script(&self, shown: &Url, level_of: impl Fn(&Url) -> ShieldLevel) -> Option<String> {
        if !Self::may_load(shown, level_of) {
            return None;
        }
        if self.searching { engine::page_scripts::result_links_script(shown) } else { engine::page_scripts::page_text_script(shown, MAX_PAGE_CHARS) }
    }

    /// Takes what `script` answered in the view showing `shown`, titled `title`, and gives the next
    /// page to load; `None` once every page is read and `finish` may run.
    pub fn answered(&mut self, shown: &Url, title: &str, answer: &str, level_of: impl Fn(&Url) -> ShieldLevel) -> Option<Url> {
        if Self::may_load(shown, &level_of) {
            if std::mem::take(&mut self.searching) {
                self.queue = result_links(answer, &self.engine_site).into_iter().filter(|u| Self::may_load(u, &level_of)).collect();
                self.queue.reverse();
                self.total = self.queue.len();
            } else if !answer.trim().is_empty() {
                let title = crate::text::bounded_title(title);
                self.pages.push(Pill::Page { url: shown.to_string(), title, text: answer.to_owned() });
            }
        }
        self.next()
    }

    /// Skips the page being loaded, which failed or took longer than `PAGE_TIMEOUT_MS`, and gives
    /// the next one.
    pub fn skipped(&mut self) -> Option<Url> {
        self.searching = false;
        self.next()
    }

    fn next(&mut self) -> Option<Url> {
        self.searching = false;
        self.loading = self.queue.pop()?;
        Some(self.loading.clone())
    }

    /// What the chat shows while the run goes on.
    pub fn status(&self) -> String {
        if self.searching {
            return format!("Searching {}…", self.engine);
        }
        let host = self.loading.host_str().unwrap_or_default();
        format!("Reading page {} of {}: {host}", self.total - self.queue.len(), self.total)
    }

    /// The pages read, each a pill with its address, title and text, empty when none was read;
    /// refused once AI or Browse for Me went off for the profile or a CLI got all access meanwhile.
    pub fn finish(self, store: &Store) -> Result<Vec<Pill>, &'static str> {
        if AiFeature::Browse.on(store, self.origin.profile) { Ok(self.pages) } else { Err(NOT_ALLOWED) }
    }
}

/// A host without a leading `www.`, which the search engine's own links share.
fn site(url: &Url) -> Option<String> {
    let host = url.host_str()?;
    Some(host.strip_prefix("www.").unwrap_or(host).to_ascii_lowercase())
}

fn on_site(url: &Url, site: &str) -> bool {
    url.host_str().is_some_and(|h| {
        let h = h.to_ascii_lowercase();
        h == site || h.ends_with(&format!(".{site}"))
    })
}

/// The result pages a search page links, from `result_links_script`'s answer: web pages off the
/// engine's own site, a link through the engine's redirect followed to where it points, no click on
/// an ad, at most one per host and `MAX_PAGES` in all, in the page's order.
pub fn result_links(answer: &str, engine_site: &str) -> Vec<Url> {
    let mut hosts = HashSet::new();
    answer
        .lines()
        .take(MAX_LINKS)
        .filter(|l| l.len() <= MAX_LINK_BYTES)
        .filter_map(|l| Url::parse(l.trim()).ok())
        .filter_map(|u| if on_site(&u, engine_site) { unwrapped(&u) } else { Some(u) })
        .filter(|u| matches!(u.scheme(), "http" | "https") && !on_site(u, engine_site) && !ad_click(u))
        .map(|mut u| {
            u.set_fragment(None);
            u
        })
        .filter(|u| u.host_str().is_some_and(|h| hosts.insert(h.to_ascii_lowercase())))
        .take(MAX_PAGES)
        .collect()
}

/// Whether `url` counts a click on an ad: some engines show another engine's ads.
fn ad_click(url: &Url) -> bool {
    matches!(url.path(), "/aclk" | "/aclick") && ENGINES.iter().any(|e| site(&search_url(e, "")).is_some_and(|s| on_site(url, &s)))
}

/// Where an engine's redirect link points: `uddg`, `url` or `q` holding an address, or Bing's `u`
/// holding `a1` and the address in URL-safe base64.
fn unwrapped(link: &Url) -> Option<Url> {
    link.query_pairs().find_map(|(key, value)| match key.as_ref() {
        "uddg" | "url" | "q" => Url::parse(&value).ok(),
        "u" => value.strip_prefix("a1").and_then(bing_target),
        _ => None,
    })
}

fn bing_target(encoded: &str) -> Option<Url> {
    let mut standard: String = encoded
        .chars()
        .map(|c| match c {
            '-' => '+',
            '_' => '/',
            c => c,
        })
        .collect();
    while !standard.len().is_multiple_of(4) {
        standard.push('=');
    }
    let bytes = engine::agent_scripts::unbase64(&standard)?;
    Url::parse(std::str::from_utf8(&bytes).ok()?).ok()
}

/// The line the chat adds under an answer Browse for Me gave: each page's origin, in the order read.
pub fn sources_line(pages: &[Pill]) -> Option<String> {
    let mut seen = HashSet::new();
    let origins: Vec<String> = pages
        .iter()
        .filter_map(|p| match p {
            Pill::Page { url, .. } => Url::parse(url).ok().map(|u| u.origin().ascii_serialization()),
            _ => None,
        })
        .filter(|o| seen.insert(o.clone()))
        .collect();
    (!origins.is_empty()).then(|| format!("{SOURCES}\n{}", origins.join("\n")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assistant::ProfileKind;
    use crate::command::ENGINES;

    fn on(kind: ProfileKind, level: ShieldLevel) -> (Store, Origin) {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "uuid", false).unwrap();
        store.set_profile_ai(p.id, true).unwrap();
        (store, Origin { profile: p.id, kind, level })
    }

    fn standard(_: &Url) -> ShieldLevel {
        ShieldLevel::Standard
    }

    #[test]
    fn it_starts_only_with_its_switch_on_outside_private_burner_and_lockdown() {
        let (store, origin) = on(ProfileKind::Normal, ShieldLevel::Standard);
        let start = |o, level| Browse::start(&store, o, level, &ENGINES[0], "best tide tables").map(|(_, url)| url);
        assert_eq!(start(origin, ShieldLevel::Standard).err(), Some(NOT_ALLOWED), "off by default");
        assert!(AiFeature::Browse.set(&store, origin.profile, true));
        assert_eq!(start(origin, ShieldLevel::Standard).unwrap().as_str(), "https://duckduckgo.com/?q=best+tide+tables");
        assert_eq!(start(origin, ShieldLevel::Lockdown).err(), Some(NOT_ALLOWED));
        for o in
            [Origin { kind: ProfileKind::Private, ..origin }, Origin { kind: ProfileKind::Burner, ..origin }, Origin { level: ShieldLevel::Lockdown, ..origin }]
        {
            assert_eq!(start(o, ShieldLevel::Standard).err(), Some(NOT_ALLOWED));
        }
        assert_eq!(Browse::start(&store, origin, ShieldLevel::Standard, &ENGINES[0], "  ").err(), Some(NO_QUESTION));
        store.set_profile_ai(origin.profile, false).unwrap();
        assert_eq!(start(origin, ShieldLevel::Standard).err(), Some(NOT_ALLOWED), "AI off");
    }

    #[test]
    fn it_never_runs_while_a_cli_has_all_access() {
        use crate::assistant::settings::{Provider, set_all_access, set_provider};
        let (store, origin) = on(ProfileKind::Normal, ShieldLevel::Standard);
        assert!(AiFeature::Browse.set(&store, origin.profile, true));
        assert!(set_provider(&store, Provider::ClaudeCli));
        assert!(set_all_access(&store, Some(Provider::ClaudeCli)));
        assert_eq!(Browse::start(&store, origin, ShieldLevel::Standard, &ENGINES[0], "q").err(), Some(NOT_ALLOWED));
    }

    #[test]
    fn hidden_views_load_only_public_web_pages_off_lockdown() {
        let level = |u: &Url| if u.host_str() == Some("bank.test") { ShieldLevel::Lockdown } else { ShieldLevel::Standard };
        let may = |raw: &str| Browse::may_load(&Url::parse(raw).unwrap(), level);
        assert!(may("https://example.com/a"));
        assert!(may("http://example.com/a"));
        for refused in [
            "file:///etc/passwd",
            "http://192.168.1.1/",
            "http://localhost:8080/",
            "http://router.local/",
            "https://bank.test/",
            "https://me:pw@example.com/",
            "data:text/html,hi",
            "tarn://start",
        ] {
            assert!(!may(refused), "{refused}");
        }
    }

    #[test]
    fn result_links_leave_the_engine_and_follow_its_redirects() {
        let bing = format!("https://www.bing.com/ck/a?u=a1{}&ntb=1", "aHR0cHM6Ly9iaW5nLXJlc3VsdC50ZXN0L3BhZ2U_eD0x");
        let answer = [
            "https://duckduckgo.com/settings",
            "https://www.bing.com/aclick?ld=x&u=a1aHR0cHM6Ly9hZC50ZXN0Lw",
            "https://www.google.com/aclk?sa=L&adurl=https://ad.test/",
            "https://links.duckduckgo.com/l/?uddg=https%3A%2F%2Fone.test%2Fa&rut=x",
            "https://two.test/b#frag",
            "https://two.test/c",
            "https://www.google.com/url?q=https://three.test/&sa=U",
            "javascript:alert(1)",
            "mailto:a@b.test",
            "not a url",
            "https://four.test/",
            "https://five.test/",
            "https://six.test/",
            "https://seven.test/",
        ]
        .join("\n");
        let got: Vec<String> = result_links(&answer, "duckduckgo.com").into_iter().map(String::from).collect();
        assert_eq!(
            got,
            [
                "https://one.test/a",
                "https://two.test/b",
                "https://www.google.com/url?q=https://three.test/&sa=U",
                "https://four.test/",
                "https://five.test/",
                "https://six.test/"
            ]
        );
        let bing = result_links(&format!("{bing}\nhttps://www.bing.com/images"), "bing.com");
        assert_eq!(bing.iter().map(Url::as_str).collect::<Vec<_>>(), ["https://bing-result.test/page?x=1"]);
        let google = result_links("https://www.google.com/url?q=https://three.test/&sa=U\nhttps://maps.google.com/x", "google.com");
        assert_eq!(google.iter().map(Url::as_str).collect::<Vec<_>>(), ["https://three.test/"]);
    }

    #[test]
    fn a_run_reads_at_most_six_pages_and_skips_what_it_may_not_keep() {
        let (store, origin) = on(ProfileKind::Normal, ShieldLevel::Standard);
        assert!(AiFeature::Browse.set(&store, origin.profile, true));
        let (mut run, search) = Browse::start(&store, origin, ShieldLevel::Standard, &ENGINES[0], "tides").unwrap();
        assert_eq!(run.status(), "Searching DuckDuckGo…");
        assert!(run.script(&search, standard).unwrap().contains("querySelectorAll"));
        let links = (1..=9).map(|i| format!("https://site{i}.test/")).chain(["http://10.0.0.1/".into()]).collect::<Vec<_>>().join("\n");
        let mut read = Vec::new();
        let mut next = run.answered(&search, "DuckDuckGo", &links, standard);
        while let Some(url) = next {
            read.push(url.to_string());
            assert!(run.status().starts_with(&format!("Reading page {} of 6:", read.len())));
            next = match read.len() {
                2 => run.skipped(),
                3 => run.answered(&Url::parse("http://192.168.0.2/").unwrap(), "Router", "secret", standard),
                _ => run.answered(&url, &format!("Title {}", read.len()), "page text", standard),
            };
        }
        assert_eq!(read.len(), MAX_PAGES);
        let pages = run.clone().finish(&store).unwrap();
        assert_eq!(pages.len(), 4, "the skipped page and the home-network redirect are left out");
        assert_eq!(sources_line(&pages).unwrap(), "Sources:\nhttps://site1.test\nhttps://site4.test\nhttps://site5.test\nhttps://site6.test");
        assert!(AiFeature::Browse.set(&store, origin.profile, false));
        assert_eq!(run.finish(&store).err(), Some(NOT_ALLOWED), "nothing is sent once switched off meanwhile");
    }

    #[test]
    fn a_search_that_answers_nothing_ends_the_run() {
        let (store, origin) = on(ProfileKind::Normal, ShieldLevel::Standard);
        assert!(AiFeature::Browse.set(&store, origin.profile, true));
        let (mut run, search) = Browse::start(&store, origin, ShieldLevel::Standard, &ENGINES[0], "tides").unwrap();
        assert_eq!(run.answered(&search, "", "", standard), None);
        assert!(run.finish(&store).unwrap().is_empty());
        assert_eq!(sources_line(&[]), None);
    }
}
