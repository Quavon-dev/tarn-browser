// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! WebKit content rule lists that Shield builds itself, independent of filter lists.

use std::net::Ipv4Addr;

use serde_json::{Value, json};
use url::{Host, Url};

use crate::Policy;
use crate::domains;
use crate::lists::MAX_RULES_PER_LIST;

/// Hosts in loopback, private, CGNAT, link-local and unspecified ranges, each matched up to its
/// end so `127.example.com` is not local. WebKit's rule regex has no alternation, so each range is
/// its own pattern.
const LOCAL_HOSTS: &[&str] = &[
    r"127\.[0-9.]*",
    r"10\.[0-9.]*",
    r"192\.168\.[0-9.]*",
    r"172\.1[6-9]\.[0-9.]*",
    r"172\.2[0-9]\.[0-9.]*",
    r"172\.3[01]\.[0-9.]*",
    r"169\.254\.[0-9.]*",
    r"100\.6[4-9]\.[0-9.]*",
    r"100\.[7-9][0-9]\.[0-9.]*",
    r"100\.1[01][0-9]\.[0-9.]*",
    r"100\.12[0-7]\.[0-9.]*",
    r"0\.0\.0\.0\.?",
    r"localhost\.?",
    r"[-_a-z0-9.]*\.localhost\.?",
    r"\[::1\]",
    r"\[::\]",
    r"\[f[cd][0-9a-f:]*\]",
    r"\[fe[89ab][0-9a-f:]*\]",
];

/// IPv6 forms that embed any IPv4 address (mapped, NAT64): blocked as targets, but never a local
/// top page, since `[::ffff:808:808]` reaches a public server.
const EMBEDDED_V4_HOSTS: &[&str] = &[r"\[::ffff:[0-9a-f:.]*\]", r"\[64:ff9b::[0-9a-f:.]*\]"];

/// A host ends at the path or at a numeric port, never at a password (`127.0.0.1:x@evil.com`).
const HOST_ENDS: [&str; 2] = ["/", ":[0-9]+/"];

/// Anchored patterns for local URLs; `target` adds the `http://user@10.0.0.1/` forms and IPv6
/// forms embedding IPv4. The top-page exception leaves those out, so a URL with credentials or
/// an embedded public IPv4 address never counts as local.
fn local_url_patterns(target: bool) -> Vec<String> {
    let prefixes: &[&str] = if target { &["^[a-z]+://", "^[a-z]+://[^/]*@"] } else { &["^[a-z]+://"] };
    let embedded = if target { EMBEDDED_V4_HOSTS } else { &[] };
    LOCAL_HOSTS
        .iter()
        .chain(embedded)
        .flat_map(|h| HOST_ENDS.iter().map(move |end| format!("{h}{end}")))
        .flat_map(|host| prefixes.iter().map(move |p| format!("{p}{host}")))
        .collect()
}

/// `local_url_patterns` for an engine that checks each request itself: `target` counts
/// credentials and IPv6 forms embedding IPv4 as local, a top page with either is never local.
pub fn is_local(url: &Url, target: bool) -> bool {
    if !target && (!url.username().is_empty() || url.password().is_some()) {
        return false;
    }
    match url.host() {
        Some(Host::Domain(d)) => {
            let d = d.trim_end_matches('.');
            d == "localhost" || d.ends_with(".localhost")
        }
        Some(Host::Ipv4(ip)) => local_v4(ip),
        Some(Host::Ipv6(ip)) => {
            let s = ip.segments();
            let embeds_v4 = ip.to_ipv4_mapped().is_some() || s[..6] == [0x64, 0xff9b, 0, 0, 0, 0];
            if embeds_v4 { target } else { ip.is_loopback() || ip.is_unspecified() || s[0] & 0xfe00 == 0xfc00 || s[0] & 0xffc0 == 0xfe80 }
        }
        None => false,
    }
}

/// Host names under suffixes that never resolve publicly (mDNS, RFC 8375, ICANN's reserved and
/// undelegated ones), which `is_local` cannot see as addresses. Registrable suffixes such as
/// `.box` and single-label names (intranet go-links) are left out on purpose. For navigation
/// checks only; the content rules cannot match names that are not addresses.
pub fn home_network_name(url: &Url) -> bool {
    const SUFFIXES: [&str; 6] = [".local", ".lan", ".home", ".home.arpa", ".internal", ".localdomain"];
    let Some(Host::Domain(host)) = url.host() else { return false };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    SUFFIXES.iter().any(|s| host.ends_with(s))
}

/// A navigation target S10 keeps public pages away from: a local address, a home-network name or
/// a router name that is public in the DNS but answered by the router itself (`fritz.box`). Such
/// a name is a target only: a page under it is never treated as local, since `.box` is registrable.
pub fn local_target(url: &Url) -> bool {
    const ROUTER_NAMES: [&str; 1] = ["fritz.box"];
    let router = matches!(url.host(), Some(Host::Domain(h)) if ROUTER_NAMES.contains(&h.trim_end_matches('.').to_ascii_lowercase().as_str()));
    is_local(url, true) || home_network_name(url) || router
}

/// This computer, without credentials: `localhost`, 127.0.0.0/8, `0.0.0.0` (which macOS connects
/// here), `::1` and loopback mapped into IPv6. Subdomains of `localhost` are left out: the system
/// resolver, not a rule, decides where they go.
pub fn is_loopback(url: &Url) -> bool {
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    match url.host() {
        Some(Host::Domain(d)) => d.trim_end_matches('.').eq_ignore_ascii_case("localhost"),
        Some(Host::Ipv4(ip)) => ip.is_loopback() || ip.is_unspecified(),
        Some(Host::Ipv6(ip)) => ip.is_loopback() || ip.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback()),
        None => false,
    }
}

fn local_v4(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    ip.is_loopback() || ip.is_private() || ip.is_link_local() || ip.is_unspecified() || (a == 100 && b & 0xc0 == 64)
}

/// Blocks requests to local addresses unless the top-level page is local itself (S10).
fn private_network_rules() -> Vec<Value> {
    let unless_top = local_url_patterns(false);
    local_url_patterns(true)
        .into_iter()
        .map(|filter| {
            json!({
                "trigger": { "url-filter": filter, "unless-top-url": unless_top },
                "action": { "type": "block" }
            })
        })
        .collect()
}

fn https_upgrade_rules() -> Vec<Value> {
    vec![json!({ "trigger": { "url-filter": "^http://" }, "action": { "type": "make-https" } })]
}

/// The built-in rule list for a policy, as WebKit content-blocker JSON.
pub fn builtin_rules(policy: &Policy) -> String {
    extension_page_rules(policy, false, &[], &[])
}

/// `builtin_rules` for an extension's own pages. Each granted server (`scheme://host[:port]`) is
/// reachable on its own port only, past the private-network block; `every` lifts that block for
/// every address. `blocked` hosts stay out of reach either way.
pub fn extension_page_rules(policy: &Policy, every: bool, servers: &[Url], blocked: &[String]) -> String {
    let block = |filter: String| json!({ "trigger": { "url-filter": filter }, "action": { "type": "block" } });
    let mut rules = Vec::new();
    if policy.block_private_network && !every {
        rules.extend(private_network_rules());
    }
    let servers: Vec<(String, String)> = servers.iter().filter_map(server_patterns).collect();
    rules.extend(servers.iter().map(|(host, _)| block(format!("{host}\\.?:[0-9]+/"))));
    rules.extend(servers.iter().map(|(host, _)| block(format!("{host}\\.?/"))));
    rules.extend(servers.into_iter().map(|(_, exact)| json!({ "trigger": { "url-filter": exact }, "action": { "type": "ignore-previous-rules" } })));
    rules.extend(blocked.iter().filter_map(|h| plain_host(h)).map(|h| block(format!("^[^:]+://+([^/]*@)?{}\\.?[:/]", escape(&h)))));
    if policy.https_only {
        rules.extend(https_upgrade_rules());
    }
    if rules.is_empty() {
        // WebKit refuses to compile an empty list ("Empty extension."); this rule matches no address.
        rules.push(block("^tarn-no-rule:".into()));
    }
    Value::Array(rules).to_string()
}

fn plain_host(host: &str) -> Option<String> {
    let host = Host::parse(host.trim_end_matches('.')).ok()?.to_string();
    host.bytes().all(|b| b.is_ascii_alphanumeric() || b".-_:[]".contains(&b)).then_some(host)
}

fn escape(host: &str) -> String {
    host.chars().flat_map(|c| if matches!(c, '.' | '[' | ']') { vec!['\\', c] } else { vec![c] }).collect()
}

/// For `server`: a pattern for its scheme and host in any form, credentials included, and one for
/// its exact origin without them.
fn server_patterns(server: &Url) -> Option<(String, String)> {
    if !matches!(server.scheme(), "http" | "https") || !server.username().is_empty() || server.password().is_some() {
        return None;
    }
    let (scheme, host) = (server.scheme(), escape(&plain_host(server.host_str()?)?));
    let exact = server.port().map_or_else(|| format!("^{scheme}://{host}/"), |port| format!("^{scheme}://{host}:{port}/"));
    Some((format!("^{scheme}://([^/]*@)?{host}"), exact))
}

/// The store identifier for `level`'s built-in list, `<prefix><level>.<key>`: the key follows the
/// rules, so a list compiled in an earlier run is reused only while its rules are unchanged.
pub fn builtin_id(prefix: &str, level: crate::ShieldLevel) -> String {
    let key = crate::groups::hex(crate::lists::fingerprint(&[&builtin_rules(&level.policy())]));
    format!("{prefix}{}.{}", level.as_str(), &key[..16])
}

/// Every resource type except `document`: a listed host cannot load into a page, while top-level
/// navigations to it reach the navigation gate and its warning page instead of a WebKit error.
const SUBRESOURCES: &[&str] = &["image", "style-sheet", "script", "font", "raw", "svg-document", "media", "popup", "ping", "fetch", "websocket", "other"];

/// Part of the malware group's key; bump it when `domain_rules` changes its output.
/// Includes the pinned `psl` version, whose suffixes `domains::entry` refuses.
pub const DOMAIN_RULES_VERSION: &str = "\0domain-rules-2/psl-2.1.252";

/// Block rules for the hosts in `text` (one per line) and their subdomains, chunked under WebKit's
/// limit. Lines are checked again with `domains::entry`, so the bundle cannot widen them.
pub fn domain_rules(text: &str) -> Vec<String> {
    let rules: Vec<Value> = text
        .lines()
        .filter_map(domains::entry)
        .map(|d| {
            json!({
                "trigger": { "url-filter": format!("^[^:]+://+([^/]*@)?([^:/]+\\.)?{}\\.?[:/]", d.replace('.', "\\.")), "resource-type": SUBRESOURCES },
                "action": { "type": "block" }
            })
        })
        .collect();
    rules.chunks(MAX_RULES_PER_LIST).map(|c| Value::Array(c.to_vec()).to_string()).collect()
}

/// YouTube's ad containers and the player's ad overlay, not its playback warning: hidden, that leaves
/// its backdrop over the page with nothing to dismiss it. Written for Tarn, on with the YouTube
/// switch beside `youtube::script`.
const YOUTUBE_SELECTORS: &[&str] = &[
    "#masthead-ad",
    "#player-ads",
    "ytd-ad-slot-renderer",
    "ytd-in-feed-ad-layout-renderer",
    "ytd-banner-promo-renderer",
    "ytd-statement-banner-renderer",
    "ytd-display-ad-renderer",
    "ytd-promoted-sparkles-web-renderer",
    "ytd-promoted-video-renderer",
    "ytd-player-legacy-desktop-watch-ads-renderer",
    "ytd-engagement-panel-section-list-renderer[target-id=\"engagement-panel-ads\"]",
    ".ytp-ad-overlay-container",
    ".ytp-ad-image-overlay",
    "ad-slot-renderer",
    "ytm-promoted-sparkles-web-renderer",
    "ytm-companion-ad-renderer",
];

pub fn youtube_rules() -> String {
    let domains = ["*youtube.com", "*youtube-nocookie.com", "*youtubekids.com"];
    let rules: Vec<Value> = YOUTUBE_SELECTORS
        .iter()
        .map(|s| json!({ "trigger": { "url-filter": ".*", "resource-type": [crate::lists::HIDE_ON], "if-domain": domains }, "action": { "type": "css-display-none", "selector": s } }))
        .collect();
    Value::Array(rules).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ShieldLevel;

    #[test]
    fn domain_rules_skip_documents_and_revalidate() {
        let chunks = domain_rules("evil.example\ncom\ngoogle.com\nnot a host\n203.0.113.7\n");
        assert_eq!(chunks.len(), 1);
        let rules: Vec<Value> = serde_json::from_str(&chunks[0]).unwrap();
        assert_eq!(rules.len(), 2);
        assert_eq!(rules[0]["trigger"]["url-filter"], "^[^:]+://+([^/]*@)?([^:/]+\\.)?evil\\.example\\.?[:/]");
        assert!(rules.iter().all(|r| !r["trigger"]["resource-type"].as_array().unwrap().contains(&json!("document"))));
        assert!(domain_rules("").is_empty());
    }

    #[test]
    fn youtube_rules_stay_on_youtube() {
        let rules: Vec<Value> = serde_json::from_str(&youtube_rules()).unwrap();
        assert_eq!(rules.len(), YOUTUBE_SELECTORS.len());
        assert!(rules.iter().all(|r| r["trigger"]["if-domain"][0] == "*youtube.com" && r["action"]["type"] == "css-display-none"));
        assert!(rules.iter().all(|r| r["trigger"]["resource-type"] == json!(["document"])));
    }

    #[test]
    fn youtube_rules_hide_ads_but_not_the_playback_warning() {
        let rules: Vec<Value> = serde_json::from_str(&youtube_rules()).unwrap();
        assert!(rules.iter().any(|r| r["action"]["selector"] == "#player-ads"));
        assert!(rules.iter().all(|r| !r["action"]["selector"].as_str().unwrap().contains("enforcement-message")));
    }

    #[test]
    fn builtin_ids_change_with_the_rules() {
        let [standard, strict] = [ShieldLevel::Standard, ShieldLevel::Strict].map(|l| builtin_id("tarn.builtin.", l));
        assert!(standard.starts_with("tarn.builtin.standard.") && strict.starts_with("tarn.builtin.strict."), "{standard} {strict}");
        assert_eq!(standard, builtin_id("tarn.builtin.", ShieldLevel::Standard), "the same rules keep their id");
        let key = |l: ShieldLevel| builtin_id("", l).rsplit('.').next().unwrap().to_owned();
        assert_ne!(key(ShieldLevel::Standard), key(ShieldLevel::Strict), "different rules get a different key");
    }

    #[test]
    fn standard_blocks_local_network_without_https_upgrade() {
        let rules: Vec<Value> = serde_json::from_str(&builtin_rules(&ShieldLevel::Standard.policy())).unwrap();
        assert_eq!(rules.len(), (LOCAL_HOSTS.len() + EMBEDDED_V4_HOSTS.len()) * HOST_ENDS.len() * 2);
        assert!(rules.iter().all(|r| r["action"]["type"] == "block"));
        assert!(rules.iter().all(|r| !r["trigger"]["url-filter"].as_str().unwrap().contains('|')));
    }

    fn matches(patterns: &[String], url: &str) -> bool {
        patterns.iter().any(|p| regex::Regex::new(&format!("(?i){p}")).unwrap().is_match(url))
    }

    #[test]
    fn local_patterns_stop_at_the_host() {
        let blocked = local_url_patterns(true);
        let top = local_url_patterns(false);
        for url in [
            "http://127.0.0.1/",
            "http://127.0.0.1:8080/x",
            "http://10.1.2.3./",
            "http://user:pw@192.168.1.1/",
            "http://100.100.100.100/",
            "http://0.0.0.0:3000/",
            "http://localhost:3000/",
            "http://app.localhost/",
            "http://my_app.localhost:8080/",
            "http://[::1]:8080/",
            "http://[::ffff:7f00:1]/",
            "http://[fd12::1]/",
            "http://[fe9a::1]/",
            "http://[64:ff9b::a00:1]/",
        ] {
            assert!(matches(&blocked, url), "{url} should be local");
            assert!(is_local(&Url::parse(url).unwrap(), true), "{url} should be local");
        }
        for url in ["http://127.0.0.1/", "http://localhost:3000/", "http://[::1]/"] {
            assert!(matches(&top, url), "{url} should be a local top page");
            assert!(is_local(&Url::parse(url).unwrap(), false), "{url}");
        }
        for url in [
            "https://127.attacker.com/",
            "https://10.1.attacker.com/",
            "https://192.168.attacker.com/",
            "https://0.0.0.0.attacker.com/",
            "https://100.64.example/",
            "https://100.128.0.1/",
            "https://localhost.attacker.com/",
            "https://localhost:x@evil.com/",
            "https://a.localhost:1@evil.com/",
            "https://127.0.0.1:80@evil.com/",
            "https://127.0.0.1@evil.com/",
            "https://evil.com/?http://127.0.0.1/",
            "http://[::ffff:808:808]/",
            "http://[64:ff9b::808:808]/",
        ] {
            assert!(!matches(&top, url), "{url} must not lift the private-network block");
            assert!(!is_local(&Url::parse(url).unwrap(), false), "{url} must not lift the private-network block");
        }
    }

    #[test]
    fn extension_pages_reach_only_the_servers_granted_to_them() {
        let servers = ["https://192.168.1.10:8443", "http://100.64.0.7", "https://[fe80::1]", "https://vault.example", "https://user@10.0.0.2"]
            .map(|u| Url::parse(u).unwrap());
        let policy = ShieldLevel::Standard.policy();
        let rules: Vec<Value> = serde_json::from_str(&extension_page_rules(&policy, false, &servers, &["Locked.example.".into()])).unwrap();
        let filters = |kind: &str| -> Vec<String> {
            rules.iter().filter(|r| r["action"]["type"] == kind).map(|r| r["trigger"]["url-filter"].as_str().unwrap().to_owned()).collect()
        };
        let lifted = filters("ignore-previous-rules");
        assert_eq!(lifted, [r"^https://192\.168\.1\.10:8443/", r"^http://100\.64\.0\.7/", r"^https://\[fe80::1\]/", r"^https://vault\.example/"]);
        let strict: Vec<Value> = serde_json::from_str(&extension_page_rules(&ShieldLevel::Strict.policy(), false, &servers, &[])).unwrap();
        assert_eq!(strict.last().unwrap()["action"]["type"], "make-https", "the HTTPS rule still applies after the exceptions");
        let reaches = |url: &str| {
            let before: Vec<String> = rules
                .iter()
                .take_while(|r| r["action"]["type"] != "ignore-previous-rules")
                .filter_map(|r| r["trigger"]["url-filter"].as_str().map(str::to_owned))
                .collect();
            let after: Vec<String> = rules
                .iter()
                .skip_while(|r| r["action"]["type"] != "ignore-previous-rules")
                .filter(|r| r["action"]["type"] == "block")
                .filter_map(|r| r["trigger"]["url-filter"].as_str().map(str::to_owned))
                .collect();
            (!matches(&before, url) || matches(&lifted, url)) && !matches(&after, url)
        };
        for url in ["https://192.168.1.10:8443/api", "http://100.64.0.7/x", "https://[fe80::1]/", "https://vault.example/api", "https://public.example/"] {
            assert!(reaches(url), "{url} is reachable");
        }
        for url in [
            "https://192.168.1.10/api",
            "https://192.168.1.10:8444/api",
            "http://192.168.1.10:8443/api",
            "https://192.168.1.11:8443/",
            "https://x@192.168.1.10:8443/",
            "http://100.64.0.70/",
            "https://vault.example:8443/",
            "https://u@vault.example:9999/",
            "https://u:p@vault.example/",
            "https://vault.example.:9999/",
            "https://10.0.0.2/",
            "http://127.0.0.1/",
            "https://locked.example/",
        ] {
            assert!(!reaches(url), "{url} is out of reach");
        }
        let every: Vec<Value> = serde_json::from_str(&extension_page_rules(&ShieldLevel::Strict.policy(), true, &[], &["locked.example".into()])).unwrap();
        assert_eq!(
            every.iter().map(|r| r["action"]["type"].as_str().unwrap()).collect::<Vec<_>>(),
            ["block", "make-https"],
            "every site lifts only the private-network block"
        );
        assert_eq!(builtin_rules(&ShieldLevel::Standard.policy()), extension_page_rules(&ShieldLevel::Standard.policy(), false, &[], &[]));
    }

    #[test]
    fn every_server_at_standard_still_gives_webkit_a_rule_to_compile() {
        let rules: Vec<Value> = serde_json::from_str(&extension_page_rules(&ShieldLevel::Standard.policy(), true, &[], &[])).unwrap();
        assert!(!rules.is_empty(), "WebKit refuses to compile an empty list");
        for url in ["http://127.0.0.1/", "http://192.168.1.1/", "https://example.com/"] {
            let filter = |r: &Value| regex::Regex::new(r["trigger"]["url-filter"].as_str().unwrap()).unwrap().is_match(url);
            assert!(!rules.iter().any(filter), "{url} stays reachable");
        }
    }

    #[test]
    fn strict_adds_https_upgrade() {
        let rules: Vec<Value> = serde_json::from_str(&builtin_rules(&ShieldLevel::Strict.policy())).unwrap();
        assert!(rules.iter().any(|r| r["action"]["type"] == "make-https"));
    }
}
