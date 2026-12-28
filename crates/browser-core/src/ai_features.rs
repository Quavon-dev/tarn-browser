// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The assistant's features that send more than a question and what the user attached: each its
//! own switch per profile on top of AI, off by default (`AGENTS.md` rule 9, threat model S38).

use std::collections::HashSet;

use shield::ShieldLevel;
use store::{Id, Store};

use crate::assistant::{Origin, Pill, settings};

/// The chat's button that lists today's events.
pub const ADD_EVENT: &str = "Add Calendar Event";

/// The chat's button that adds matching history, on every client.
pub const ADD_HISTORY: &str = "Add Matching History";

/// The most history entries one question carries (S38).
pub const MAX_HISTORY_ENTRIES: usize = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AiFeature {
    History,
    TidyTitles,
    Summary,
    Browse,
    Calendar,
}

impl AiFeature {
    pub const ALL: [AiFeature; 5] = [AiFeature::History, AiFeature::TidyTitles, AiFeature::Summary, AiFeature::Browse, AiFeature::Calendar];

    pub fn key(self) -> &'static str {
        match self {
            AiFeature::History => "history",
            AiFeature::TidyTitles => "tidy_titles",
            AiFeature::Summary => "link_summary",
            AiFeature::Browse => "browse_for_me",
            AiFeature::Calendar => "calendar_event",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AiFeature::History => "Chat with history",
            AiFeature::TidyTitles => "Tidy Tab Titles",
            AiFeature::Summary => "Summarize link previews",
            AiFeature::Browse => crate::browse::BUTTON,
            AiFeature::Calendar => "Attach calendar events",
        }
    }

    /// What leaves the device and to whom, as Settings says it beside the switch.
    pub fn detail(self) -> &'static str {
        match self {
            AiFeature::History => {
                "Adds your history to a question when you press Add Matching History in the chat: at most 50 entries of this profile that match, each a title, an address without query or fragment and a date, sent with the question to the assistant's provider. You can remove them before sending. Never from a private space, a local file, a home-network or Lockdown page, and not while a CLI runs with all access."
            }
            AiFeature::TidyTitles => {
                "Shortens the titles of pinned tabs when you choose Tidy Tab Titles: the site, without a path, and title of each pinned web tab go to the assistant's provider. You see the new titles before they apply and can undo them. Not offered with the OpenAI API."
            }
            AiFeature::Summary => {
                "Adds Summarize to a link preview: when you click it, the previewed page's address without query or fragment, its title and text go to the assistant's provider, and the summary shows in the chat. Never for a local file, a home-network page or a private, burner or Lockdown page, not while a CLI runs with all access, and not offered with the OpenAI API."
            }
            AiFeature::Browse => {
                "Adds Browse for Me to the chat: when you press it, your question goes to your search engine, and up to 6 result pages load out of sight at this profile's Shield level, without its cookies or site data and without adding to its history. Their addresses without query or fragment, titles and text then go with your question to the assistant's provider. A chat that used it is not saved. Never in a private space, a burner tab, at Lockdown or for a local file or home-network page, not while a CLI runs with all access, and not offered with the OpenAI API."
            }
            AiFeature::Calendar => {
                "Adds Add Calendar Event to the chat: Tarn then reads today's events from the system's calendar, after its permission prompt, and lists them for you to pick one. Its title, date, times and place, without links or notes, go with your question to the assistant's provider. You can remove it before sending. A chat that sent one is not saved. Never in a private space, a burner tab or at Lockdown, and not while a CLI runs with all access."
            }
        }
    }

    /// Whether `profile` may use it now: AI on, the feature switched on, except for Tidy Tab Titles
    /// no CLI with all access, which would run with what the question carries (S17), and Tidy Tab
    /// Titles, link-preview summaries and Browse for Me never with the OpenAI API, which may send
    /// only on Send, Retry, a command or Group with Assistant (`AGENTS.md` hard rule 8).
    pub fn on(self, store: &Store, profile: Id) -> bool {
        let provider = settings::provider(store);
        let allowed = match self {
            AiFeature::TidyTitles => provider != settings::Provider::OpenAiApi,
            AiFeature::Summary => provider != settings::Provider::OpenAiApi && !settings::all_access(store, provider),
            AiFeature::History | AiFeature::Calendar => !settings::all_access(store, provider),
            AiFeature::Browse => provider != settings::Provider::OpenAiApi && !settings::all_access(store, provider),
        };
        store.profile(profile).is_ok_and(|p| p.ai_enabled) && store.ai_feature(profile, self.key()) && allowed
    }

    /// Whether the feature needs a link preview, so a client without one does not offer it.
    pub fn needs_link_preview(self) -> bool {
        self == AiFeature::Summary
    }

    /// Whether the feature needs a calendar the chat can read, so a client without one does not offer it.
    pub fn needs_calendar(self) -> bool {
        self == AiFeature::Calendar
    }

    pub fn set(self, store: &Store, profile: Id, on: bool) -> bool {
        store.set_ai_feature(profile, self.key(), on).is_ok()
    }
}

/// Whether a link preview offers Summarise for the page at `url` it shows: its switch is on and
/// the assistant may read that page, a web page that is no local file or home-network address
/// (S39). `origin` is the preview's profile and kind with the page's own level.
pub fn summary_offered(store: &Store, origin: Origin, url: &url::Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && !shield::rules::local_target(url)
        && crate::assistant::allowed(origin)
        && AiFeature::Summary.on(store, origin.profile)
}

/// Takes attached history and events, and what Summarise gave, out of `session` while their switch is off or
/// a CLI has all access, before a send or a retry.
pub fn before_send(store: &Store, session: &mut crate::assistant::Session) {
    if !AiFeature::History.on(store, session.profile()) {
        session.drop_history();
    }
    if !AiFeature::Summary.on(store, session.profile()) {
        session.drop_summary();
    }
    if !AiFeature::Browse.on(store, session.profile()) {
        session.drop_browsed();
    }
    if !AiFeature::Calendar.on(store, session.profile()) {
        session.drop_events();
    }
}

/// The profile's history entries that match `query`, searched on the device by title, address and
/// kept page text, as a pill the user sees and may remove before sending: at most
/// `MAX_HISTORY_ENTRIES`, web pages only, none of a local file, a home-network address or a host
/// at Lockdown (`level_of`). `None` when nothing matches.
pub fn history_pill(store: &Store, profile: Id, query: &str, level_of: impl Fn(&url::Url) -> ShieldLevel) -> Option<Pill> {
    let query: String = query.trim().chars().take(200).collect();
    if query.is_empty() {
        return None;
    }
    let recent = crate::library::unique_history(store.history(profile, 5_000).unwrap_or_default());
    let by_title = crate::library::history_hits(&recent, &query).into_iter().map(|ix| recent[ix].clone());
    let by_text = store.search_history_text(profile, &query, 200).unwrap_or_default();
    let sendable = |raw: &str| {
        url::Url::parse(raw).is_ok_and(|u| matches!(u.scheme(), "http" | "https") && !shield::rules::local_target(&u) && level_of(&u) != ShieldLevel::Lockdown)
    };
    let mut seen = HashSet::new();
    let entries: Vec<(String, String, String)> = by_title
        .chain(by_text)
        .filter(|e| seen.insert(e.url.clone()) && sendable(&e.url))
        .take(MAX_HISTORY_ENTRIES)
        .map(|e| (crate::text::bounded_title(&e.title), e.url, crate::shield_card::date(e.visited_at)))
        .collect();
    (!entries.is_empty()).then_some(Pill::History { query, entries })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_is_searched_on_the_device_and_leaves_out_what_must_not_be_sent() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "uuid", false).unwrap().id;
        for (url, title) in [
            ("https://reef.test/a?q=secret#x", "Reef guide"),
            ("http://192.168.1.4/reef", "Router reef"),
            ("file:///home/me/reef.txt", "reef notes"),
            ("https://bank.test/reef", "Bank reef"),
            ("https://other.test/", "Nothing"),
        ] {
            store.add_history(p, url, title, 86_400_000, false).unwrap();
        }
        for i in 0..80 {
            store.add_history(p, &format!("https://many.test/reef/{i}"), "reef", 1, false).unwrap();
        }
        let level = |u: &url::Url| if u.host_str() == Some("bank.test") { ShieldLevel::Lockdown } else { ShieldLevel::Standard };
        let Some(Pill::History { query, entries }) = history_pill(&store, p, "  reef ", level) else { panic!("matches") };
        assert_eq!(query, "reef");
        assert_eq!(entries.len(), MAX_HISTORY_ENTRIES);
        assert_eq!(entries[0], ("Reef guide".to_owned(), "https://reef.test/a?q=secret#x".to_owned(), "1970-01-02".to_owned()));
        assert!(entries.iter().all(|(_, url, _)| !url.contains("192.168") && !url.starts_with("file:") && !url.contains("bank.test")));
        assert_eq!(history_pill(&store, p, "nowhere", level), None);
        assert_eq!(history_pill(&store, p, " ", level), None);
    }

    #[test]
    fn each_feature_is_off_until_switched_on_needs_ai_and_history_stays_off_with_all_access() {
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "uuid", false).unwrap().id;
        for feature in AiFeature::ALL {
            assert!(!feature.on(&store, p), "{feature:?} is off by default");
            assert!(feature.set(&store, p, true));
            assert!(!feature.on(&store, p), "{feature:?} needs the profile's AI");
        }
        store.set_profile_ai(p, true).unwrap();
        assert!(AiFeature::ALL.iter().all(|f| f.on(&store, p)));
        settings::set_provider(&store, settings::Provider::ClaudeCli);
        settings::set_all_access(&store, Some(settings::Provider::ClaudeCli));
        assert!(!AiFeature::History.on(&store, p), "never with CLI all access (S17)");
        assert!(!AiFeature::Summary.on(&store, p), "never with CLI all access (S17)");
        assert!(!AiFeature::Calendar.on(&store, p), "never with CLI all access (S17)");
        assert!(AiFeature::TidyTitles.on(&store, p), "Tidy Tab Titles runs with the CLI's tools off, as grouping does");
        AiFeature::TidyTitles.set(&store, p, false);
        assert!(!AiFeature::TidyTitles.on(&store, p));
    }

    #[test]
    fn a_calendar_event_goes_only_while_its_switch_is_on_and_its_chat_is_never_saved() {
        use crate::assistant::{ASK, Effect, Event, ProfileKind, Session, view};
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "uuid", false).unwrap().id;
        store.set_profile_ai(p, true).unwrap();
        AiFeature::Calendar.set(&store, p, true);
        let me = Origin { profile: p, kind: ProfileKind::Normal, level: ShieldLevel::Standard };
        let open = |_: &url::Url| ShieldLevel::Standard;
        let event = Pill::Event { title: "Review".into(), text: "Title: Review".into() };
        let asked = |s: &mut Session, question: &str, at: i64| {
            before_send(&store, s);
            let effects = s.send(question, ASK, at, me, true, open);
            let Some(Effect::Start { id, request }) = effects.into_iter().next() else { panic!("sent") };
            s.apply(Event::Chunk { id, text: "Bring the plan".into() });
            s.apply(Event::Done { id });
            request.user_message()
        };
        let mut s = Session::new(me, true).unwrap();
        s.apply(Event::AddPill(Origin { level: ShieldLevel::Lockdown, ..me }, event.clone()));
        assert!(!s.holds(&event), "never at Lockdown");
        s.apply(Event::AddPill(me, event.clone()));
        assert_eq!(view(&s).chips, ["Event 1: Review"]);
        assert!(asked(&mut s, "Prepare me", 10_000).contains("Title: Review"));
        assert!(s.save_with(&store, open).is_none() && store.chat_titles(p).unwrap().is_empty(), "events never reach the disk (S36)");
        s.apply(Event::RemovePill(0));
        AiFeature::Calendar.set(&store, p, false);
        let sent = asked(&mut s, "And now?", 20_000);
        assert!(!sent.contains("Review") && !sent.contains("Bring the plan"), "{sent}");
        assert!(view(&s).rows.iter().filter(|r| r.text == "Bring the plan").count() == 1, "only the new answer is left");
    }

    #[test]
    fn a_retried_question_about_an_event_is_forgotten_too() {
        use crate::assistant::{ASK, Effect, Event, ProfileKind, Session, view};
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "uuid", false).unwrap().id;
        let me = Origin { profile: p, kind: ProfileKind::Normal, level: ShieldLevel::Standard };
        let open = |_: &url::Url| ShieldLevel::Standard;
        let mut s = Session::new(me, true).unwrap();
        let answer = |s: &mut Session, effects: Vec<Effect>| {
            let Some(Effect::Start { id, .. }) = effects.into_iter().next() else { panic!("sent") };
            s.apply(Event::Chunk { id, text: "At ten".into() });
            s.apply(Event::Done { id });
        };
        let first = s.send("When?", ASK, 10_000, me, true, open);
        answer(&mut s, first);
        s.apply(Event::AddPill(me, Pill::Event { title: "Review".into(), text: "Title: Review".into() }));
        let again = s.retry(20_000, me, true, open);
        answer(&mut s, again);
        before_send(&store, &mut s);
        assert!(view(&s).rows.iter().all(|r| r.text != "At ten") && view(&s).chips.is_empty());
    }

    #[test]
    fn summarise_is_offered_only_for_a_web_page_the_assistant_may_read_with_its_switch_on() {
        use crate::assistant::ProfileKind;
        let store = Store::open_in_memory().unwrap();
        let p = store.create_profile("P", "uuid", false).unwrap().id;
        store.set_profile_ai(p, true).unwrap();
        let me = Origin { profile: p, kind: ProfileKind::Normal, level: ShieldLevel::Standard };
        let page = url::Url::parse("https://news.test/a").unwrap();
        assert!(!summary_offered(&store, me, &page), "off by default");
        AiFeature::Summary.set(&store, p, true);
        assert!(summary_offered(&store, me, &page));
        for raw in ["file:///Users/me/taxes.pdf", "http://192.168.1.1/", "http://localhost:3000/", "about:blank"] {
            assert!(!summary_offered(&store, me, &url::Url::parse(raw).unwrap()), "{raw}");
        }
        for origin in [Origin { kind: ProfileKind::Private, ..me }, Origin { kind: ProfileKind::Burner, ..me }, Origin { level: ShieldLevel::Lockdown, ..me }] {
            assert!(!summary_offered(&store, origin, &page), "{origin:?}");
        }
        AiFeature::Browse.set(&store, p, true);
        assert!(AiFeature::Browse.on(&store, p));
        assert!(settings::set_provider(&store, settings::Provider::OpenAiApi));
        assert!(!summary_offered(&store, me, &page), "never sent to the OpenAI API");
        assert!(!AiFeature::Browse.on(&store, p), "Browse for Me is never sent to the OpenAI API");
        assert!(settings::set_provider(&store, settings::Provider::ClaudeApi));
        assert!(summary_offered(&store, me, &page));
        store.set_profile_ai(p, false).unwrap();
        assert!(!summary_offered(&store, me, &page), "AI off");
    }
}
