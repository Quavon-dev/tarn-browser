// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The page a tab shows when a Shield level that opens sites only over HTTPS kept a plain-HTTP
//! load from showing (threat model S7). It offers Go Back and Try HTTPS and never a way to the
//! insecure address; the site's level changes only in its site settings.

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

impl HttpsPage {
    pub const HEADING: &'static str = "This site needs a secure connection";
    pub const GO_BACK: &'static str = "Go Back";
    pub const TRY_HTTPS: &'static str = "Try HTTPS";
    pub const SETTINGS_HINT: &'static str = "You can change this site's Shield level in its site settings.";

    /// A plain-HTTP main-frame navigation Shield refused (`https_only`) for a site at `level`.
    pub fn refused(url: &Url, level: ShieldLevel) -> Option<Self> {
        if url.scheme() != "http" || !level.policy().https_only {
            return None;
        }
        Some(Self { url: engine::view_policy::https(url)?, level, failure: None })
    }

    /// A main-frame load that failed after Tarn upgraded it to HTTPS: `upgraded` is the host of
    /// the tab's last upgrade since a page committed. WebKit's own upgrade (iOS) reports the
    /// failure under the plain-HTTP address. A certificate error has its own page.
    pub fn failed(url: &Url, upgraded: Option<&str>, level: ShieldLevel, message: &str) -> Option<Self> {
        let upgraded = upgraded.is_some_and(|h| url.host_str().is_some_and(|u| u.eq_ignore_ascii_case(h.trim_end_matches('.'))));
        if !upgraded || !level.policy().https_only {
            return None;
        }
        let url = match url.scheme() {
            "https" => url.clone(),
            "http" => engine::view_policy::https(url)?,
            _ => return None,
        };
        Some(Self { url, level, failure: Some(crate::text::bounded_title(message)) })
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
        let rule = format!("{} is set to {}, which opens sites only over a secure (HTTPS) connection.", self.site(), self.level.label());
        match self.failure {
            Some(_) => format!("{rule} Tarn tried one, but the site did not answer over HTTPS, so Tarn did not open its insecure address."),
            None => format!("{rule} Tarn did not open its insecure address."),
        }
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
    fn a_failure_shows_the_page_only_after_tarn_upgraded_that_host() {
        let secure = u("https://news.test/a");
        let page = HttpsPage::failed(&secure, Some("news.test"), ShieldLevel::Lockdown, "TLS handshake failed").unwrap();
        assert_eq!(page.url, secure, "Try HTTPS loads the same secure address");
        assert_eq!(page.detail().as_deref(), Some("The secure connection failed: TLS handshake failed"));
        assert!(HttpsPage::failed(&u("https://NEWS.test/"), Some("news.test."), ShieldLevel::Strict, "").is_some_and(|p| p.detail().is_none()));
        assert_eq!(HttpsPage::failed(&secure, None, ShieldLevel::Lockdown, "x"), None, "typed as HTTPS");
        assert_eq!(HttpsPage::failed(&secure, Some("other.test"), ShieldLevel::Lockdown, "x"), None);
        assert_eq!(HttpsPage::failed(&secure, Some("news.test"), ShieldLevel::Standard, "x"), None);
        let plain = HttpsPage::failed(&u("http://news.test/a"), Some("news.test"), ShieldLevel::Lockdown, "x").unwrap();
        assert_eq!(plain.url.as_str(), "https://news.test/a", "Try HTTPS never loads the plain address WebKit reported");
        assert_eq!(HttpsPage::failed(&u("ftp://news.test/"), Some("news.test"), ShieldLevel::Lockdown, "x"), None);
    }

    #[test]
    fn the_page_names_the_site_and_its_level_and_offers_no_way_to_the_insecure_address() {
        let refused = HttpsPage::refused(&u("http://dev.test:8080/"), ShieldLevel::Lockdown).unwrap();
        assert_eq!(refused.site(), "dev.test:8080");
        assert_eq!(
            refused.reason(),
            "dev.test:8080 is set to Lockdown, which opens sites only over a secure (HTTPS) connection. Tarn did not open its insecure address."
        );
        assert_eq!(refused.detail(), None);
        let failed = HttpsPage::failed(&u("https://news.test/"), Some("news.test"), ShieldLevel::Strict, "refused").unwrap();
        assert!(failed.reason().starts_with("news.test is set to Strict, "), "{}", failed.reason());
        assert_eq!(HttpsPage::TRY_HTTPS, "Try HTTPS");
    }
}
