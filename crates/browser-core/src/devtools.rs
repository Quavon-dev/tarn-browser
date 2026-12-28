// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use shield::ShieldLevel;
use url::{Host, Url};

use crate::prefs::Switch;

/// Web Inspector on the pages of loopback addresses, for a tab of any non-private profile; off until the user turns it on.
pub const LOCAL_PAGES: Switch = Switch { key: "developer_tools_local", default: false };

fn loopback(page: &Url) -> bool {
    match page.host() {
        Some(Host::Domain(d)) => {
            let d = d.trim_end_matches('.').to_ascii_lowercase();
            d == "localhost" || d.ends_with(".localhost")
        }
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

/// Whether Web Inspector may attach to a tab showing `top`: with the developer tools on or in a Developer
/// profile, or with `local_pages` on while the top page is on this computer outside a private space;
/// never at Lockdown.
pub fn inspectable(developer: bool, dev_profile: bool, local_pages: bool, private: bool, level: ShieldLevel, top: Option<&Url>) -> bool {
    level != ShieldLevel::Lockdown
        && (developer || dev_profile || (local_pages && !private && top.is_some_and(|u| matches!(u.scheme(), "http" | "https") && loopback(u))))
}

pub const PRIVATE: &str = "The inspector is not available in private windows";

/// Whether the shell offers the inspector on a tab where `inspectable` allows the developer tools:
/// not WebKit's on a private page, as it saves outside the private session.
pub fn offers_inspector(inspectable: bool, webkit: bool, private: bool) -> bool {
    inspectable && !(webkit && private)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local(url: &str, private: bool, level: ShieldLevel) -> bool {
        inspectable(false, false, true, private, level, Url::parse(url).ok().as_ref())
    }

    #[test]
    fn loopback_pages_turn_the_inspector_on_only_with_the_setting() {
        for url in
            ["http://localhost:3000/", "http://127.0.0.1/", "http://127.9.9.9:8080/x", "http://[::1]:5173/", "https://app.localhost/", "http://localhost./"]
        {
            assert!(local(url, false, ShieldLevel::Standard), "{url}");
            assert!(!inspectable(false, false, false, false, ShieldLevel::Standard, Url::parse(url).ok().as_ref()), "{url}");
        }
    }

    #[test]
    fn look_alike_and_remote_hosts_stay_off() {
        for url in [
            "http://localhost.evil.com/",
            "http://evil-localhost/",
            "http://notlocalhost/",
            "http://127.0.0.1.evil.com/",
            "http://128.0.0.1/",
            "http://192.168.0.2/",
            "http://example.com/",
            "http://localhost@evil.com/",
            "file:///tmp/a.html",
            "about:blank",
        ] {
            assert!(!local(url, false, ShieldLevel::Standard), "{url}");
        }
        assert!(!inspectable(false, false, true, false, ShieldLevel::Standard, None));
    }

    #[test]
    fn never_in_a_private_space_or_at_lockdown() {
        assert!(!local("http://localhost/", true, ShieldLevel::Standard));
        assert!(!local("http://localhost/", false, ShieldLevel::Lockdown));
    }

    #[test]
    fn webkits_inspector_is_never_offered_on_a_private_page() {
        assert!(!offers_inspector(true, true, true));
        assert!(offers_inspector(true, true, false));
        assert!(offers_inspector(true, false, true), "Chromium's");
        assert!(!offers_inspector(false, false, false));
    }

    #[test]
    fn the_developer_switch_and_profile_keep_their_reach() {
        assert!(inspectable(true, false, false, false, ShieldLevel::Strict, None));
        assert!(inspectable(false, true, false, true, ShieldLevel::Standard, None));
        assert!(!inspectable(false, false, false, false, ShieldLevel::Standard, None));
        assert!(!inspectable(true, true, true, false, ShieldLevel::Lockdown, None), "never at Lockdown, whatever turned it on");
    }
}
