// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use store::{Id, SpaceRule};
use url::Url;

/// The space a rule sends a new tab of `url` to. An exact host beats `*.host`, which covers the
/// host and its subdomains, and a longer `*.` rule beats a shorter one. Nothing leaves a private space.
pub fn route(rules: &[SpaceRule], url: &Url, from_private: bool) -> Option<Id> {
    if from_private || !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str()?.trim_end_matches('.');
    rules
        .iter()
        .filter_map(|r| match r.host_pattern.strip_prefix("*.") {
            Some(base) => (host == base || host.strip_suffix(base).is_some_and(|sub| sub.ends_with('.'))).then_some((base.len(), r.space_id)),
            None => (host == r.host_pattern).then_some((usize::MAX, r.space_id)),
        })
        .max_by_key(|(rank, _)| *rank)
        .map(|(_, space_id)| space_id)
}

/// The rule pattern for another browser's rule that sends addresses containing (`contains`) or
/// matching `text` to a space: `*.host` or `host` when `text` is a bare host, with or without
/// `http://` or `https://` and a final `/`, with at least one dot and no empty label; `None` for any other text, which a host rule cannot hold.
pub fn imported_pattern(text: &str, contains: bool) -> Option<String> {
    let lower = text.trim().to_ascii_lowercase();
    let bare = lower.strip_prefix("https://").or_else(|| lower.strip_prefix("http://")).unwrap_or(&lower);
    let bare = bare.strip_suffix('/').unwrap_or(bare);
    let url = Url::parse(&format!("https://{bare}/")).ok()?;
    match url.host()? {
        url::Host::Domain(host)
            if host == bare
                && host.len() <= 253
                && host.contains('.')
                && host.split('.').all(|l| !l.is_empty() && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')) =>
        {
            Some(if contains { format!("*.{host}") } else { host.to_owned() })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_bare_host_becomes_a_pattern() {
        assert_eq!(imported_pattern("Meet.Google.com", true).as_deref(), Some("*.meet.google.com"));
        assert_eq!(imported_pattern("https://linear.app/", false).as_deref(), Some("linear.app"));
        assert_eq!(imported_pattern(" http://a.test ", false).as_deref(), Some("a.test"));
        for text in [
            "",
            "a.test/path",
            "a.test:8080",
            "a.test:443",
            "user@a.test",
            "a.test?q",
            "a.test#x",
            "10.0.0.1",
            "[::1]",
            "a test",
            "bücher.de",
            "file:///etc",
            "*.a.test",
            "notion",
            "a_b.test",
            "a.test.",
            "a..test",
        ] {
            assert_eq!(imported_pattern(text, true), None, "{text}");
        }
    }

    fn rules(list: &[(&str, Id)]) -> Vec<SpaceRule> {
        (0..).zip(list).map(|(id, (p, s))| SpaceRule { id, host_pattern: (*p).to_owned(), space_id: *s }).collect()
    }

    fn at(rules: &[SpaceRule], url: &str) -> Option<Id> {
        route(rules, &Url::parse(url).unwrap(), false)
    }

    #[test]
    fn exact_host_matches_only_itself() {
        let r = rules(&[("github.com", 7)]);
        assert_eq!(at(&r, "https://GitHub.com./x"), Some(7));
        assert_eq!(at(&r, "http://github.com:8080/"), Some(7));
        assert_eq!(at(&r, "https://gist.github.com/"), None);
    }

    #[test]
    fn wildcard_matches_host_and_subdomains_only() {
        let r = rules(&[("*.example.com", 3)]);
        assert_eq!(at(&r, "https://example.com/"), Some(3));
        assert_eq!(at(&r, "https://a.b.example.com/"), Some(3));
        assert_eq!(at(&r, "https://notexample.com/"), None);
        assert_eq!(at(&r, "https://example.com.evil.test/"), None);
    }

    #[test]
    fn exact_beats_wildcard_and_longer_wildcard_beats_shorter() {
        let r = rules(&[("*.example.com", 1), ("*.mail.example.com", 2), ("login.mail.example.com", 3)]);
        assert_eq!(at(&r, "https://inbox.mail.example.com/"), Some(2));
        assert_eq!(at(&r, "https://login.mail.example.com/"), Some(3));
        assert_eq!(at(&r, "https://www.example.com/"), Some(1));
    }

    #[test]
    fn no_match_without_rule_host_or_web_scheme() {
        let r = rules(&[("example.com", 1)]);
        assert_eq!(at(&r, "https://other.test/"), None);
        assert_eq!(at(&r, "file:///etc/hosts"), None);
        assert_eq!(at(&r, "ftp://example.com/"), None);
        assert_eq!(at(&[], "https://example.com/"), None);
    }

    #[test]
    fn private_source_is_never_routed() {
        let r = rules(&[("example.com", 1)]);
        assert_eq!(route(&r, &Url::parse("https://example.com/").unwrap(), true), None);
    }
}
