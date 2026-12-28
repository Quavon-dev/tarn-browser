// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The page a tab shows when a Shield level that opens sites only over HTTPS kept a plain-HTTP
//! load from showing (threat model S7). It offers Go Back and Try HTTPS and never a way to the
//! insecure address; the site's level changes only in its site settings. Phones, whose system loads
//! no plain HTTP at all, show it at every level.

use shield::ShieldLevel;
use url::Url;

/// A main-frame load stopped because its site allows only HTTPS, shown in place of the page.
#[derive(Clone, Debug, PartialEq)]
pub struct HttpsPage {
    /// The secure address Try HTTPS loads.
    pub url: Url,
    pub level: ShieldLevel,
    /// What the engine said when the secure connection Tarn tried failed.
    pub failure: Option<String>,
}

/// Why a load failed, as far as the page cares: only `Unreachable` may mean the site does not
/// answer over HTTPS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Unreachable,
    /// No network, or the host's name did not resolve.
    Offline,
    /// A content rule or request filter stopped the load.
    Blocked,
    /// The system refused a plain-HTTP load.
    PlainHttp,
    /// Tarn failed the load itself.
    Tarn,
}

impl Failure {
    /// An error code of macOS, Windows or iOS: WebKit's own codes are positive, Foundation's are
    /// -1 and from -995 down, and Chromium's net errors lie between, so they never meet. Tarn fails
    /// loads itself with 0 or -1.
    pub fn from_code(code: i64) -> Self {
        match code {
            0 | -1 => Self::Tarn,
            -1022 => Self::PlainHttp,
            1.. | -20 | -22 | -27 => Self::Blocked,
            -105 | -106 | -137 | -1003 | -1006 | -1009 | -1018 | -1020 => Self::Offline,
            _ => Self::Unreachable,
        }
    }

    /// A `failed` event of Linux, iOS or Android: iOS sends its error's domain and code,
    /// WebKitGTK its error's domain, and Android WebView names the net error in the message.
    pub fn from_event(domain: Option<&str>, code: Option<i64>, message: &str) -> Self {
        match domain {
            Some("NSURLErrorDomain" | "WebKitErrorDomain") => code.map_or(Self::Tarn, Self::from_code),
            Some("WebKitPolicyError") => Self::Blocked,
            Some("g-resolver-error-quark") => Self::Offline,
            Some(_) => Self::Unreachable,
            None => Self::from_net_error(message),
        }
    }

    fn from_net_error(message: &str) -> Self {
        let words = message.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'));
        match words.into_iter().find(|w| w.starts_with("ERR_")) {
            None => Self::Tarn,
            Some("ERR_BLOCKED_BY_CLIENT" | "ERR_BLOCKED_BY_ADMINISTRATOR" | "ERR_BLOCKED_BY_RESPONSE") => Self::Blocked,
            Some("ERR_INTERNET_DISCONNECTED" | "ERR_NAME_NOT_RESOLVED" | "ERR_NAME_RESOLUTION_FAILED") => Self::Offline,
            Some("ERR_CLEARTEXT_NOT_PERMITTED") => Self::PlainHttp,
            Some(_) => Self::Unreachable,
        }
    }
}

/// The host a tab's load was upgraded to HTTPS for, until a page commits or another load starts:
/// that load's failure shows the page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Upgrade(Option<String>);

impl Upgrade {
    /// A link from another app that a mini window opens: the engine upgrades its plain-HTTP
    /// address, so that host counts as upgraded.
    pub fn asked(url: &Url) -> Self {
        Self(url.host_str().filter(|_| url.scheme() == "http").map(host_key))
    }

    /// The engine upgraded a load to `host`.
    pub fn record(&mut self, host: Option<&str>) {
        self.0 = host.map(host_key);
    }

    /// A page committed or another load started.
    pub fn clear(&mut self) {
        self.0 = None;
    }

    /// Try HTTPS loads `page`'s secure address, whose failure shows the page again.
    pub fn retry(&mut self, page: &HttpsPage) {
        self.0 = page.url.host_str().map(host_key);
    }

    /// The page for a main-frame load that failed after the upgrade, which it forgets. WebKit's own
    /// upgrade (iOS) reports the failure under the plain-HTTP address; a certificate error has
    /// its own page.
    pub fn failed(&mut self, url: &Url, level: ShieldLevel, failure: Failure, message: &str) -> Option<HttpsPage> {
        let upgraded = self.0.take();
        if failure == Failure::PlainHttp && !level.policy().https_only && url.scheme() == "http" {
            return Some(HttpsPage { url: engine::view_policy::https(url)?, level, failure: None });
        }
        if !matches!(failure, Failure::Unreachable | Failure::PlainHttp)
            || !level.policy().https_only
            || upgraded.is_none()
            || url.host_str().map(host_key) != upgraded
        {
            return None;
        }
        let url = match url.scheme() {
            "https" => url.clone(),
            "http" => engine::view_policy::https(url)?,
            _ => return None,
        };
        Some(HttpsPage { url, level, failure: Some(crate::text::bounded_title(message)) })
    }
}

fn host_key(host: &str) -> String {
    host.trim_end_matches('.').to_ascii_lowercase()
}

impl HttpsPage {
    pub const HEADING: &'static str = "This site needs a secure connection";
    pub const GO_BACK: &'static str = "Go Back";
    pub const TRY_HTTPS: &'static str = "Try HTTPS";
    const SETTINGS_HINT: &'static str = "You can change this site's Shield level in its site settings.";

    /// The user's own plain-HTTP main-frame navigation that Shield refused (`https_only`) for a
    /// site at `level`; a page's own refused navigation gets a notice instead.
    pub fn refused(url: &Url, level: ShieldLevel) -> Option<Self> {
        if url.scheme() != "http" || !level.policy().https_only {
            return None;
        }
        Some(Self { url: engine::view_policy::https(url)?, level, failure: None })
    }

    /// `host` or `host:port` when the port is not the scheme's default.
    pub fn site(&self) -> String {
        let host = self.url.host_str().unwrap_or_default();
        crate::text::bounded_origin(&match self.url.port() {
            Some(port) => format!("{host}:{port}"),
            None => host.to_owned(),
        })
    }

    pub fn reason(&self) -> String {
        if !self.level.policy().https_only {
            return format!(
                "{} uses plain HTTP, so others on the network could read and change what you see and send. On this device Tarn opens only secure (HTTPS) pages.",
                self.site()
            );
        }
        let rule = format!("{} is set to {}, which opens sites only over a secure (HTTPS) connection.", self.site(), self.level.label());
        match self.failure {
            Some(_) => format!("{rule} The secure connection did not load, so Tarn did not open the insecure address."),
            None => format!("{rule} Tarn did not open the insecure address."),
        }
    }

    /// Where the rule that stopped the load can be changed.
    pub fn hint(&self) -> Option<&'static str> {
        self.level.policy().https_only.then_some(Self::SETTINGS_HINT)
    }

    pub fn detail(&self) -> Option<String> {
        self.failure.as_ref().filter(|f| !f.is_empty()).map(|f| format!("The secure connection failed: {f}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    fn upgraded(host: &str) -> Upgrade {
        let mut upgrade = Upgrade::default();
        upgrade.record(Some(host));
        upgrade
    }

    #[test]
    fn only_levels_that_refuse_plain_http_show_the_page() {
        let plain = u("http://news.test/a?b=1");
        assert_eq!(HttpsPage::refused(&plain, ShieldLevel::Standard), None);
        for level in [ShieldLevel::Strict, ShieldLevel::Lockdown] {
            let page = HttpsPage::refused(&plain, level).unwrap();
            assert_eq!((page.url.as_str(), page.level, page.failure), ("https://news.test/a?b=1", level, None));
        }
        assert_eq!(HttpsPage::refused(&u("https://news.test/"), ShieldLevel::Lockdown), None, "nothing to refuse");
        assert_eq!(HttpsPage::refused(&u("http://dev.test:8080/"), ShieldLevel::Lockdown).unwrap().url.as_str(), "https://dev.test:8080/");
    }

    #[test]
    fn a_failure_shows_the_page_only_once_after_tarn_upgraded_that_host() {
        let secure = u("https://news.test/a");
        let fail = |upgrade: &mut Upgrade, url: &Url, level| upgrade.failed(url, level, Failure::Unreachable, "TLS handshake failed");
        let mut upgrade = upgraded("news.test");
        let page = fail(&mut upgrade, &secure, ShieldLevel::Lockdown).unwrap();
        assert_eq!(page.url, secure, "Try HTTPS loads the same secure address");
        assert_eq!(page.detail().as_deref(), Some("The secure connection failed: TLS handshake failed"));
        assert_eq!(fail(&mut upgrade, &secure, ShieldLevel::Lockdown), None, "the next failure is the engine's");
        assert_eq!(fail(&mut Upgrade::default(), &secure, ShieldLevel::Lockdown), None, "typed as HTTPS");
        assert_eq!(fail(&mut upgraded("other.test"), &secure, ShieldLevel::Lockdown), None);
        assert_eq!(fail(&mut upgraded("news.test"), &secure, ShieldLevel::Standard), None);
        let mut cleared = upgraded("news.test");
        cleared.clear();
        assert_eq!(fail(&mut cleared, &secure, ShieldLevel::Lockdown), None, "a page committed in between");
        let plain = fail(&mut upgraded("news.test"), &u("http://news.test/a"), ShieldLevel::Lockdown).unwrap();
        assert_eq!(plain.url.as_str(), "https://news.test/a", "Try HTTPS never loads the plain address WebKit reported");
        assert_eq!(fail(&mut upgraded("news.test"), &u("ftp://news.test/"), ShieldLevel::Lockdown), None);
        let mut retried = Upgrade::default();
        retried.retry(&page);
        assert!(fail(&mut retried, &secure, ShieldLevel::Strict).is_some(), "Try HTTPS failed again");
    }

    #[test]
    fn hosts_compare_without_case_or_a_trailing_dot_on_either_side() {
        let page = |recorded: &str, failed: &str| upgraded(recorded).failed(&u(failed), ShieldLevel::Strict, Failure::Unreachable, "").is_some();
        assert!(page("news.test.", "https://NEWS.test/"));
        assert!(page("News.Test", "https://news.test./"));
        assert!(Upgrade::asked(&u("http://News.Test./x")).failed(&u("https://news.test/x"), ShieldLevel::Lockdown, Failure::Unreachable, "").is_some());
        assert_eq!(Upgrade::asked(&u("https://news.test/")), Upgrade::default(), "an https link was not upgraded");
        assert!(upgraded("news.test").failed(&u("https://news.test/"), ShieldLevel::Strict, Failure::Unreachable, "").is_some_and(|p| p.detail().is_none()));
    }

    #[test]
    fn only_a_site_that_did_not_answer_shows_the_page() {
        let page = |failure| upgraded("news.test").failed(&u("https://news.test/"), ShieldLevel::Lockdown, failure, "x").is_some();
        assert!(page(Failure::Unreachable));
        assert!(!page(Failure::Offline) && !page(Failure::Blocked) && !page(Failure::Tarn));
        for (code, failure) in [
            (-1004, Failure::Unreachable),
            (-1200, Failure::Unreachable),
            (-102, Failure::Unreachable),
            (-2, Failure::Unreachable),
            (104, Failure::Blocked),
            (102, Failure::Blocked),
            (-20, Failure::Blocked),
            (0, Failure::Tarn),
            (-1, Failure::Tarn),
            (-1009, Failure::Offline),
            (-1003, Failure::Offline),
            (-105, Failure::Offline),
            (-106, Failure::Offline),
        ] {
            assert_eq!(Failure::from_code(code), failure, "{code}");
        }
        for (domain, code, message, failure) in [
            (Some("NSURLErrorDomain"), Some(-1004), "", Failure::Unreachable),
            (Some("WebKitErrorDomain"), Some(104), "", Failure::Blocked),
            (Some("NSURLErrorDomain"), None, "", Failure::Tarn),
            (Some("WebKitPolicyError"), None, "", Failure::Blocked),
            (Some("g-resolver-error-quark"), None, "", Failure::Offline),
            (Some("g-io-error-quark"), None, "Connection refused", Failure::Unreachable),
            (None, None, "net::ERR_CONNECTION_REFUSED", Failure::Unreachable),
            (None, None, "net::ERR_BLOCKED_BY_CLIENT", Failure::Blocked),
            (None, None, "net::ERR_NAME_NOT_RESOLVED", Failure::Offline),
            (None, None, "This profile's data store is not available here", Failure::Tarn),
        ] {
            assert_eq!(Failure::from_event(domain, code, message), failure, "{domain:?} {code:?} {message}");
        }
    }

    #[test]
    fn a_system_that_refuses_plain_http_shows_the_page_at_every_level() {
        let plain = u("http://news.test:8080/a");
        for (domain, code, message) in [(Some("NSURLErrorDomain"), Some(-1022), ""), (None, None, "net::ERR_CLEARTEXT_NOT_PERMITTED")] {
            let failure = Failure::from_event(domain, code, message);
            assert_eq!(failure, Failure::PlainHttp);
            let page = Upgrade::default().failed(&plain, ShieldLevel::Standard, failure, "policy").unwrap();
            assert_eq!((page.url.as_str(), page.detail(), page.hint()), ("https://news.test:8080/a", None, None));
            assert!(page.reason().starts_with("news.test:8080 uses plain HTTP"));
            assert_eq!(Upgrade::default().failed(&u("https://news.test/"), ShieldLevel::Standard, failure, ""), None);
            let strict = upgraded("news.test").failed(&plain, ShieldLevel::Strict, failure, "policy").unwrap();
            assert!(strict.reason().contains("set to Strict") && strict.hint().is_some());
        }
    }

    #[test]
    fn the_page_names_the_site_and_its_level_and_offers_no_way_to_the_insecure_address() {
        let refused = HttpsPage::refused(&u("http://dev.test:8080/"), ShieldLevel::Lockdown).unwrap();
        assert_eq!(refused.site(), "dev.test:8080");
        assert_eq!(
            refused.reason(),
            "dev.test:8080 is set to Lockdown, which opens sites only over a secure (HTTPS) connection. Tarn did not open the insecure address."
        );
        assert_eq!(refused.detail(), None);
        let failed = upgraded("news.test").failed(&u("https://news.test/"), ShieldLevel::Strict, Failure::Unreachable, "refused").unwrap();
        assert_eq!(
            failed.reason(),
            "news.test is set to Strict, which opens sites only over a secure (HTTPS) connection. The secure connection did not load, so Tarn did not open the insecure address."
        );
        assert_eq!(failed.url.scheme(), "https");
    }
}
