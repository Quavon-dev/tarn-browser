// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The servers the user granted an install's own pages (popup, options, background), which they
//! may read across origins and reach on the user's network (`AGENTS.md`, "Extension servers").

use engine::tarn_ext::PageKind;
use shield::ShieldLevel;
use url::{Host, Url};

use super::manifest::Manifest;
use super::patterns::Pattern;
use super::runtime::Policy;

/// Whether a page of this kind gets the install's server grants: an offscreen document never does,
/// as `AGENTS.md` names only the install's popup, options and background pages.
pub fn reaches_servers(kind: PageKind) -> bool {
    kind != PageKind::Offscreen
}

/// The stored grant for every site, offered only to an install whose `host_permissions` has `<all_urls>`.
pub const EVERY: &str = "*";

/// `text` as a server origin: http or https with a plain host, no credentials and nothing after the port.
pub fn server(text: &str) -> Option<Url> {
    let url = Url::parse(text.trim()).ok()?;
    let plain = |h: &str| !h.ends_with('.') && h.bytes().all(|b| b.is_ascii_alphanumeric() || b".-_:[]".contains(&b));
    let bare = matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some_and(plain)
        && url.username().is_empty()
        && url.password().is_none()
        && url.path() == "/"
        && url.query().is_none()
        && url.fragment().is_none();
    bare.then_some(url)
}

/// How a granted server is stored: `scheme://host[:port]`.
pub fn key(server: &Url) -> String {
    server.origin().ascii_serialization()
}

pub fn wants_every(manifest: &Manifest) -> bool {
    manifest.host_permissions.iter().any(|p| p.as_str() == "<all_urls>")
}

/// Whether the user may grant `server` to the install: its `host_permissions` reach it.
pub fn may_grant(manifest: &Manifest, server: &Url) -> bool {
    grantable(&manifest.host_permissions, &key(server))
}

/// Whether an update whose `host_permissions` are `hosts` still covers the stored grant `origin`.
pub fn still_asked(hosts: &[String], origin: &str) -> bool {
    grantable(&hosts.iter().filter_map(|h| Pattern::parse(h).ok()).collect::<Vec<_>>(), origin)
}

/// Whether the prompt must say a stored grant reaches the user's own network: every site does,
/// and so does a server at a local address or under a home-network name.
pub fn on_network(stored: &str) -> bool {
    stored == EVERY || server(stored).is_some_and(|u| shield::rules::is_local(&u, true) || shield::rules::home_network_name(&u))
}

/// The stored form of an origin a page asks for with `permissions`: `<all_urls>` is `EVERY`, a
/// match pattern ending in `/*` or a bare origin is its server.
pub fn requested(origin: &str) -> Option<String> {
    if origin == "<all_urls>" {
        return Some(EVERY.to_owned());
    }
    server(origin.strip_suffix("/*").unwrap_or(origin)).map(|u| key(&u))
}

/// How `permissions` shows a stored grant: a match pattern, or `<all_urls>`.
pub fn shown(stored: &str) -> String {
    if stored == EVERY { "<all_urls>".to_owned() } else { format!("{stored}/*") }
}

/// Whether the stored grant `stored` may be given to an install with these `host_permissions`.
pub fn grantable(hosts: &[Pattern], stored: &str) -> bool {
    if stored == EVERY {
        return hosts.iter().any(|p| p.as_str() == "<all_urls>");
    }
    server(stored).is_some_and(|u| hosts.iter().any(|p| reaches(p, &u)))
}

/// `pattern` covers `server`'s scheme and host, and a subdomain wildcard never covers an address.
fn reaches(pattern: &Pattern, server: &Url) -> bool {
    let address = matches!(server.host(), Some(Host::Ipv4(_) | Host::Ipv6(_)));
    let wildcard = pattern.as_str().split_once("://").is_some_and(|(_, rest)| rest.starts_with("*."));
    pattern.covers(server) && !(address && wildcard)
}

/// What an install's own pages may reach beyond the profile's usual rules, at `level`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Servers {
    pub level: ShieldLevel,
    pub every: bool,
    pub granted: Vec<Url>,
    /// Hosts at Lockdown, kept out of an every-site grant's reach.
    pub blocked: Vec<String>,
}

/// The grants in `stored` that still hold: none at Lockdown, only servers the manifest asks for,
/// never a host at Lockdown, and no `http` server where the level upgrades every request to HTTPS.
pub fn servers(manifest: &Manifest, stored: &[String], policy: &Policy) -> Servers {
    let none = Servers { level: policy.level, every: false, granted: Vec::new(), blocked: Vec::new() };
    if policy.level == ShieldLevel::Lockdown {
        return none;
    }
    if wants_every(manifest) && stored.iter().any(|s| s == EVERY) {
        return Servers { every: true, blocked: policy.lockdown_hosts.clone(), ..none };
    }
    let https_only = policy.level.policy().https_only;
    let granted =
        stored.iter().filter_map(|s| server(s)).filter(|u| may_grant(manifest, u) && !policy.locks(u) && !(https_only && u.scheme() == "http")).collect();
    Servers { granted, ..none }
}

impl Servers {
    /// Whether a server in reach here is out of reach in `now`.
    pub fn loses(&self, now: &Servers) -> bool {
        if !self.every {
            return self.granted.iter().any(|u| !now.granted.contains(u));
        }
        !now.every || now.level.policy().https_only && !self.level.policy().https_only || now.blocked.iter().any(|h| !self.blocked.contains(h))
    }

    /// The engine's CORS allowlist as WebKit match patterns. They carry no port; the page's rule
    /// list (`rules`) keeps a granted host's other ports out of reach.
    pub fn cors_patterns(&self) -> Vec<String> {
        if self.every {
            return vec!["http://*/*".into(), "https://*/*".into()];
        }
        let mut out: Vec<String> = self.granted.iter().filter_map(|u| Some(format!("{}://{}/*", u.scheme(), u.host_str()?))).collect();
        out.sort();
        out.dedup();
        out
    }

    /// The page's content rules in place of the profile's built-in list; `None` while nothing is
    /// granted, when the built-in list applies.
    pub fn rules(&self) -> Option<String> {
        (self.every || !self.granted.is_empty()).then(|| shield::rules::extension_page_rules(&self.level.policy(), self.every, &self.granted, &self.blocked))
    }
}

/// The question and its detail for the prompt asking whether the pages of the extension `name`
/// (as shown) may reach `servers` (stored form): it names each one and says which are on the
/// user's own network.
pub fn question(name: &str, servers: &[String]) -> (String, String) {
    if servers.iter().any(|s| s == EVERY) {
        return (
            format!("Allow \u{201C}{name}\u{201D} to reach every server?"),
            "Its own pages could read what any site sends them, including servers and devices on your own network.".to_owned(),
        );
    }
    let lines: Vec<String> = servers.iter().map(|s| if on_network(s) { format!("{s} (on your own network)") } else { s.clone() }).collect();
    let (what, sends) = if servers.len() == 1 { ("this server", "sends") } else { ("these servers", "send") };
    (format!("Allow \u{201C}{name}\u{201D} to reach {what}?"), format!("{}\n\nIts own pages could read what {what} {sends} them.", lines.join("\n")))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn manifest(hosts: &[&str]) -> Manifest {
        super::super::manifest::parse(&json!({"manifest_version": 3, "name": "M", "version": "1", "host_permissions": hosts})).unwrap()
    }

    fn policy(level: ShieldLevel, lockdown: &[&str]) -> Policy {
        Policy { every_site: true, lockdown_hosts: lockdown.iter().map(|h| (*h).to_owned()).collect(), level }
    }

    fn stored(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn only_bare_http_origins_are_servers() {
        assert_eq!(server("https://Vault.Example:8443").map(|u| key(&u)), Some("https://vault.example:8443".into()));
        assert_eq!(server("https://vault.example:443/").map(|u| key(&u)), Some("https://vault.example".into()));
        assert_eq!(server("http://192.168.1.10:8080").map(|u| key(&u)), Some("http://192.168.1.10:8080".into()));
        for bad in [
            "ftp://a.example",
            "https://u@a.example",
            "https://a.example/path",
            "https://a.example/?q",
            "https://a.example/#f",
            "a.example",
            "*",
            "",
            "http://10.0.0.1*",
            "http://10.0.0.1(x)",
            "https://*.example",
            "http://192.168.1.1$x",
            "https://vault.example.",
        ] {
            assert_eq!(server(bad), None, "{bad}");
        }
    }

    #[test]
    fn grants_hold_only_for_hosts_the_manifest_asks_for() {
        let m = manifest(&["https://vault.example/*", "*://*.lan/*"]);
        let grants = stored(&["https://vault.example:8443", "http://nas.lan:5000", "https://other.example", "garbage"]);
        let got = servers(&m, &grants, &policy(ShieldLevel::Standard, &[]));
        assert_eq!(got.granted.iter().map(key).collect::<Vec<_>>(), ["https://vault.example:8443", "http://nas.lan:5000"]);
        assert!(!got.every);
        assert_eq!(got.cors_patterns(), ["http://nas.lan/*", "https://vault.example/*"]);
        let strict = servers(&m, &grants, &policy(ShieldLevel::Strict, &[]));
        assert_eq!(
            strict.granted.iter().map(key).collect::<Vec<_>>(),
            ["https://vault.example:8443"],
            "Strict upgrades http, so an http server is out of reach"
        );
    }

    #[test]
    fn a_subdomain_wildcard_never_reaches_an_address() {
        let m = manifest(&["http://*.10/*", "https://*.example/*"]);
        assert!(!may_grant(&m, &server("http://192.168.1.10").unwrap()));
        assert!(may_grant(&m, &server("https://vault.example").unwrap()));
    }

    #[test]
    fn pages_ask_with_match_patterns_or_origins() {
        assert_eq!(requested("<all_urls>").as_deref(), Some(EVERY));
        assert_eq!(requested("https://vault.example/*").as_deref(), Some("https://vault.example"));
        assert_eq!(requested("http://192.168.1.10:8080/*").as_deref(), Some("http://192.168.1.10:8080"));
        assert_eq!(requested("https://vault.example:8443").as_deref(), Some("https://vault.example:8443"));
        for bad in ["https://*.example/*", "https://vault.example/api/*", "*://vault.example/*", "file:///*"] {
            assert_eq!(requested(bad), None, "{bad}");
        }
        assert_eq!(shown(EVERY), "<all_urls>");
        for local in [EVERY, "http://192.168.1.10:8080", "http://[::ffff:c0a8:101]", "http://localhost:3000", "https://nas.local", "http://100.64.0.7"] {
            assert!(on_network(local), "{local}");
        }
        assert!(!on_network("https://vault.example"));
        assert_eq!(shown("https://vault.example:8443"), "https://vault.example:8443/*");
    }

    #[test]
    fn the_prompt_names_each_server_and_says_which_are_on_the_network() {
        let (title, detail) = question("Vault", &stored(&["https://vault.example", "http://192.168.1.10:8080"]));
        assert_eq!(title, "Allow \u{201C}Vault\u{201D} to reach these servers?");
        assert!(detail.starts_with("https://vault.example\nhttp://192.168.1.10:8080 (on your own network)\n"), "{detail}");
        let (title, detail) = question("Vault", &stored(&[EVERY]));
        assert!(title.ends_with("every server?") && detail.contains("your own network"));
    }

    #[test]
    fn an_update_keeps_the_grants_it_still_asks_for() {
        let hosts = ["https://vault.example/*".to_owned()];
        assert!(still_asked(&hosts, "https://vault.example:8443"));
        assert!(!still_asked(&hosts, "https://other.example"));
        assert!(!still_asked(&hosts, EVERY));
        assert!(still_asked(&["<all_urls>".to_owned()], EVERY));
        assert!(!still_asked(&["http://*.10/*".to_owned()], "http://192.168.1.10"), "the same rule as a new grant");
        assert!(!still_asked(&["http://vault.example/*".to_owned()], "https://vault.example"), "the scheme counts");
    }

    #[test]
    fn every_site_needs_all_urls_and_a_grant_of_its_own() {
        let all = manifest(&["<all_urls>"]);
        let level = policy(ShieldLevel::Standard, &["locked.example"]);
        let nothing = servers(&all, &[], &level);
        assert!(!nothing.every && nothing.granted.is_empty(), "the every-site switch alone grants nothing");
        let every = servers(&all, &stored(&[EVERY]), &level);
        assert!(every.every && every.granted.is_empty());
        assert_eq!(every.blocked, ["locked.example"]);
        assert_eq!(every.cors_patterns(), ["http://*/*", "https://*/*"]);
        assert!(every.rules().is_some());
        assert_eq!(nothing.rules(), None, "with nothing granted the built-in list applies");
        assert!(!servers(&manifest(&["https://*/*"]), &stored(&[EVERY]), &level).every, "only <all_urls> may be granted every site");
    }

    #[test]
    fn lockdown_takes_every_grant_away() {
        let m = manifest(&["<all_urls>"]);
        let grants = stored(&[EVERY, "https://vault.example"]);
        let locked = servers(&m, &grants, &policy(ShieldLevel::Lockdown, &[]));
        assert!(!locked.every && locked.granted.is_empty());
        let host =
            servers(&manifest(&["https://*/*"]), &stored(&["https://vault.example", "https://ok.example"]), &policy(ShieldLevel::Standard, &["vault.example"]));
        assert_eq!(host.granted.iter().map(key).collect::<Vec<_>>(), ["https://ok.example"]);
    }
}
