// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

use engine::nav_policy::{self, Decision, Source};
use url::Url;

pub const MAX_INCOMING: usize = 10;
pub const INCOMING_WINDOW: Duration = Duration::from_secs(10);
pub const LOCALHOST_FROM_APPS: &str = "localhost_from_apps";
pub const PRIVATE_WINDOW_ARG: &str = "--private-window";
pub const BURNER_WINDOW_ARG: &str = "--burner-window";

/// What the app icon's menu asked for: a window in the private space or a burner tab.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WindowMode {
    Private,
    Burner,
}

pub fn window_mode(arg: &str) -> Option<WindowMode> {
    match arg {
        PRIVATE_WINDOW_ARG => Some(WindowMode::Private),
        BURNER_WINDOW_ARG => Some(WindowMode::Burner),
        _ => None,
    }
}

pub fn admit(seen: &mut Vec<Instant>, now: Instant, n: usize) -> usize {
    seen.retain(|at| now.duration_since(*at) < INCOMING_WINDOW);
    let admitted = n.min(MAX_INCOMING.saturating_sub(seen.len()));
    seen.extend(std::iter::repeat_n(now, admitted));
    admitted
}

pub fn admit_links(seen: &mut Vec<Instant>, now: Instant, mut urls: Vec<String>) -> (Vec<String>, usize) {
    let admitted = admit(seen, now, urls.len());
    let dropped = urls.len() - admitted;
    urls.truncate(admitted);
    (urls, dropped)
}

/// The addresses among a starting app's arguments, and whether another app opened them. Windows
/// passes such a link after `--single-argument`, where the rest of the line is one address; Linux
/// passes it bare. Any other bare address is the user's own, from a command line.
pub fn launch_links(args: impl IntoIterator<Item = String>) -> (Vec<String>, bool) {
    let mut args: Vec<String> = args.into_iter().collect();
    if args.first().is_some_and(|a| a == "--single-argument") {
        return (vec![args.split_off(1).join(" ")], true);
    }
    (args, cfg!(target_os = "linux"))
}

pub fn dropped_notice(dropped: usize) -> String {
    format!("{dropped} more {} from another app not opened", if dropped == 1 { "link" } else { "links" })
}

pub fn app_link(arg: &str, localhost_allowed: bool) -> Option<(Url, bool)> {
    let url = Url::parse(arg).ok()?;
    if nav_policy::decide(&url, Source::ExternalApp) != Decision::Allow {
        return None;
    }
    let typed = nav_policy::app_link_typed(&url, localhost_allowed);
    Some((url, typed))
}

/// Whether links from another app open in a mini window: a single link while the setting is on; a
/// batch opens as tabs, so no link hides another.
pub fn in_mini_window(setting_on: bool, links: usize) -> bool {
    setting_on && links == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_two_window_arguments_ask_for_a_window_mode() {
        assert_eq!(window_mode("--private-window"), Some(WindowMode::Private));
        assert_eq!(window_mode("--burner-window"), Some(WindowMode::Burner));
        assert_eq!(window_mode("https://a.test/"), None);
        assert_eq!(window_mode("--private-window "), None);
    }

    #[test]
    fn a_flood_of_links_is_capped_per_window_of_time() {
        let (mut seen, now) = (Vec::new(), Instant::now());
        assert_eq!(admit(&mut seen, now, 4), 4);
        assert_eq!(admit(&mut seen, now, 20), 6);
        assert_eq!(admit(&mut seen, now + Duration::from_secs(5), 1), 0);
        assert_eq!(admit(&mut seen, now + Duration::from_secs(11), 3), 3);
        let urls = |n: usize| (0..n).map(|i| format!("https://{i}.test/")).collect::<Vec<_>>();
        let (mut seen, now) = (Vec::new(), Instant::now());
        assert_eq!(admit_links(&mut seen, now, urls(12)), (urls(10), 2));
        assert_eq!(admit_links(&mut seen, now, urls(1)), (Vec::new(), 1));
    }

    #[test]
    fn links_from_other_apps_pass_the_policy_and_only_loopback_loads_as_typed() {
        let link = |arg: &str, allowed: bool| app_link(arg, allowed).map(|(u, typed)| (u.to_string(), typed));
        assert_eq!(link("https://example.com/a", true), Some(("https://example.com/a".into(), false)));
        assert_eq!(link("http://localhost:3000/", true), Some(("http://localhost:3000/".into(), true)));
        assert_eq!(link("http://127.0.0.1:8080/", true), Some(("http://127.0.0.1:8080/".into(), true)));
        assert_eq!(link("http://localhost:3000/", false), Some(("http://localhost:3000/".into(), false)));
        assert_eq!(link("http://192.168.1.1/", true), Some(("http://192.168.1.1/".into(), false)));
        for refused in ["file:///etc/passwd", "javascript:alert(1)", "mailto:a@example.com", "data:text/html,x", "--new-window", "not a url", ""] {
            assert_eq!(link(refused, true), None, "{refused}");
        }
    }

    #[test]
    fn only_a_single_link_opens_in_a_mini_window() {
        assert!(in_mini_window(true, 1));
        assert!(!in_mini_window(false, 1));
        assert!(!in_mini_window(true, 2));
        assert!(!in_mini_window(true, 0));
    }

    #[test]
    fn an_address_on_the_command_line_is_the_users_and_a_single_argument_another_apps() {
        let links = |a: &[&str]| launch_links(a.iter().map(|s| (*s).to_owned()));
        let own = !cfg!(target_os = "linux");
        assert_eq!(links(&["https://a.test", "https://b.test"]), (vec!["https://a.test".into(), "https://b.test".into()], !own));
        assert_eq!(links(&["--single-argument", "https://a.test/x", "--type=renderer"]), (vec!["https://a.test/x --type=renderer".into()], true));
        assert_eq!(links(&["--single-argument"]), (vec![String::new()], true));
        assert_eq!(links(&[]), (Vec::new(), !own));
    }

    #[test]
    fn the_dropped_notice_counts_links() {
        assert_eq!(dropped_notice(1), "1 more link from another app not opened");
        assert_eq!(dropped_notice(3), "3 more links from another app not opened");
    }
}
