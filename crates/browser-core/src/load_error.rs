// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a tab says in a page's place when the page could not load.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    NotFound,
    Offline,
    NoAnswer,
    Insecure,
    /// Tarn's own words say what happened.
    Told,
    Unknown,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LoadError {
    pub problem: Problem,
    /// What the engine said, or for `Told` what Tarn did.
    pub words: String,
    /// The computer was offline since the load failed, so the page loads again once it is not.
    pub waits: bool,
    pub details: bool,
}

impl LoadError {
    pub const OTHER_KIND: &'static str = "Tarn doesn't open this address";
    pub const FILE: &'static str = "Tarn opens files only when you pick them";
    pub const CRASHED: &'static str = "The page crashed again and was not reloaded.";

    /// `code` as WebKit, Foundation or Chromium give it, whose numbers never meet; Tarn's own is 0 or -1.
    pub fn new(code: i64, words: &str, online: bool) -> Self {
        let problem = match code {
            0 | -1 => Problem::Told,
            -106 | -1009 | -1018 | -1020 => Problem::Offline,
            -105 | -137 | -1003 | -1006 if !online => Problem::Offline,
            -105 | -137 | -1003 | -1006 => Problem::NotFound,
            -7 | -21 | -104..=-100 | -109 | -118 | -324 | -1001 | -1004 | -1005 => Problem::NoAnswer,
            -107 | -113 | -219..=-200 | -1206..=-1200 => Problem::Insecure,
            _ => Problem::Unknown,
        };
        Self { problem, words: words.to_owned(), waits: problem == Problem::Offline && !online, details: false }
    }

    pub fn heading(&self, site: &str) -> String {
        match self.problem {
            Problem::NotFound => format!("Can't find {site}"),
            Problem::Offline => "You're offline".into(),
            Problem::NoAnswer => format!("{site} isn't answering"),
            Problem::Insecure => format!("No secure connection to {site}"),
            Problem::Told if self.words == Self::CRASHED => "This page keeps crashing".into(),
            Problem::Told | Problem::Unknown => "This page didn't open".into(),
        }
    }

    pub fn advice(&self) -> &str {
        match self.problem {
            Problem::NotFound => "Check the address for typos.",
            Problem::Offline => "Check your Wi-Fi or cable. The page loads by itself once you're back online.",
            Problem::NoAnswer => "It may be down or busy. Try again in a moment.",
            Problem::Insecure => "The site's security settings don't work with Tarn.",
            Problem::Told => &self.words,
            Problem::Unknown => "Something went wrong on the way. Try again in a moment.",
        }
    }

    /// The engine's own words, for those who want them.
    pub fn technical(&self) -> Option<&str> {
        Some(&*self.words).filter(|words| self.problem != Problem::Told && !words.is_empty())
    }

    /// Whether the page loads again now, called while its tab is in front.
    pub fn comes_back(&mut self, online: bool) -> bool {
        self.problem == Problem::Offline && std::mem::replace(&mut self.waits, !online) && online
    }
}

impl From<String> for LoadError {
    fn from(words: String) -> Self {
        Self::new(0, &words, true)
    }
}

impl From<&str> for LoadError {
    fn from(words: &str) -> Self {
        Self::new(0, words, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_failure_is_named_in_plain_words_with_its_site() {
        for (code, online, problem, heading) in [
            (-1003, true, Problem::NotFound, "Can't find a.test"),
            (-105, true, Problem::NotFound, "Can't find a.test"),
            (-105, false, Problem::Offline, "You're offline"),
            (-1009, true, Problem::Offline, "You're offline"),
            (-1004, false, Problem::NoAnswer, "a.test isn't answering"),
            (-102, true, Problem::NoAnswer, "a.test isn't answering"),
            (-1200, true, Problem::Insecure, "No secure connection to a.test"),
            (-113, true, Problem::Insecure, "No secure connection to a.test"),
            (103, true, Problem::Unknown, "This page didn't open"),
        ] {
            let error = LoadError::new(code, "the engine's words", online);
            assert_eq!((error.problem, &*error.heading("a.test")), (problem, heading), "{code}");
            assert_eq!(error.technical(), Some("the engine's words"));
            assert!(!error.advice().contains("engine"));
        }
        let own = LoadError::from("Chromium could not start.");
        assert_eq!((own.advice(), own.technical()), ("Chromium could not start.", None));
        assert_eq!(LoadError::from(LoadError::CRASHED).heading("a.test"), "This page keeps crashing");
    }

    #[test]
    fn a_page_comes_back_once_each_time_the_computer_is_online_again() {
        let mut error = LoadError::new(-1009, "", false);
        assert!(!error.comes_back(false));
        assert!(error.comes_back(true) && !error.comes_back(true));
        let mut never_seen_offline = LoadError::new(-1009, "", true);
        assert!(!never_seen_offline.comes_back(true), "a load that fails while online is not tried over and over");
        assert!(!never_seen_offline.comes_back(false) && never_seen_offline.comes_back(true));
        assert!(!LoadError::new(-1003, "", true).comes_back(true));
    }
}
