// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Live folders: a sidebar folder that fills with the newest items of a feed or a GitHub or GitLab list
//! whenever the user opens that page in a tab. The shell reads the page already loaded there in the
//! isolated world (`engine::page_scripts::live_items_script`); Tarn makes no request of its own.
//! The page counts as the source when it is the same address but for an upgrade from http to
//! https, a leading `www.`, a trailing `/` and the fragment; a redirect to another address is not
//! followed. A feed styled with XSLT is shown as a page and fills nothing.

use engine::nav_policy::{self, Decision};
use store::Id;
use url::Url;

use crate::tabs::{Model, TabKey};
use crate::{Core, WebsiteData};

pub const MAX_ITEMS: usize = 25;
const MAX_LINES: usize = 1000;
const MAX_URL_BYTES: usize = 2048;

pub const MAKE_LIVE: &str = "Make Live Folder…";
pub const OPEN_SOURCE: &str = "Open Source to Refresh";
pub const STOP: &str = "Stop Updating";
pub const PROMPT: &str = "Feed, GitHub or GitLab list address";
pub const REFUSED: &str = "Enter a feed address or a GitHub or GitLab pull request, merge request or issue list.";

/// Where a live folder's items come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// An RSS or Atom feed: its items, in the feed's order.
    Feed(Url),
    /// A repository's pull request or issue list on github.com: the pull requests and issues it links.
    GitHub { list: Url, repo: String },
    /// A project's merge request or issue list on gitlab.com: the merge requests and issues it links.
    GitLab { list: Url, project: String },
}

impl Source {
    /// The source an address names: a github.com `pulls` or `issues` list of one repository, a
    /// gitlab.com `merge_requests` or `issues` list of one project, or otherwise a feed; `None` for anything but a plain http(s) address.
    pub fn parse(typed: &str) -> Option<Source> {
        let typed = typed.trim();
        let typed = if typed.contains("://") { typed.to_owned() } else { format!("https://{typed}") };
        let mut url = web_url(&typed)?;
        url.set_fragment(None);
        let segments: Vec<&str> = url.path_segments().map(|s| s.filter(|s| !s.is_empty()).collect()).unwrap_or_default();
        match segments.as_slice() {
            [owner, repo, "pulls" | "issues"] if url.host_str() == Some("github.com") && url.scheme() == "https" => {
                let repo = format!("/{owner}/{repo}/").to_ascii_lowercase();
                Some(Source::GitHub { list: url, repo })
            }
            [group @ .., project, "-", "merge_requests" | "issues"] if !group.is_empty() && url.host_str() == Some("gitlab.com") && url.scheme() == "https" => {
                let project = format!("/{}/{project}/", group.join("/")).to_ascii_lowercase();
                Some(Source::GitLab { list: url, project })
            }
            _ => Some(Source::Feed(url)),
        }
    }

    pub fn url(&self) -> &Url {
        match self {
            Source::Feed(url) | Source::GitHub { list: url, .. } | Source::GitLab { list: url, .. } => url,
        }
    }

    /// Whether `url`, without query or fragment, is a pull request, merge request or issue of this list's own repository.
    fn links(&self, url: &Url) -> bool {
        match self {
            Source::Feed(_) => true,
            Source::GitHub { repo, .. } => list_item(url, "github.com", repo, &["pull/", "issues/"]),
            Source::GitLab { project, .. } => list_item(url, "gitlab.com", &format!("{project}-/"), &["merge_requests/", "issues/", "work_items/"]),
        }
    }

    /// The items in `document`, newest first: what `live_items_script` answers, `feed` or `page`
    /// and then one `address\ttitle` line per candidate. A feed takes only a feed's items and a
    /// GitHub list only a page's links, so an error page at a feed's address yields nothing.
    /// A later timed refresh hands the same lines here, however it read the source.
    pub fn refresh_from(&self, document: &str) -> Vec<Item> {
        let mut lines = document.lines();
        let kind = if matches!(self, Source::Feed(_)) { "feed" } else { "page" };
        if lines.next() != Some(kind) {
            return Vec::new();
        }
        let mut items: Vec<Item> = Vec::new();
        for line in lines.take(MAX_LINES) {
            let (address, title) = line.split_once('\t').unwrap_or((line, ""));
            let Some(mut url) = web_url(address) else { continue };
            let title = crate::text::clean_title(&title.chars().filter(|c| !store::is_invisible(*c)).collect::<String>());
            if !matches!(self, Source::Feed(_)) {
                url.set_query(None);
                url.set_fragment(None);
                if !self.links(&url) || title.is_empty() || title.trim_start_matches(['#', '!']).chars().all(|c| c.is_ascii_digit()) {
                    continue;
                }
            }
            if items.iter().any(|i| i.url == url.as_str()) {
                continue;
            }
            items.push(Item { url: url.into(), title });
            if items.len() == MAX_ITEMS {
                break;
            }
        }
        items
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub url: String,
    pub title: String,
}

fn web_url(address: &str) -> Option<Url> {
    let url = Url::parse(address.trim()).ok().filter(|_| address.len() <= MAX_URL_BYTES)?;
    let web = matches!(url.scheme(), "http" | "https") && nav_policy::decide(&url, nav_policy::Source::Sync) == Decision::Allow;
    (web && url.has_host() && url.username().is_empty() && url.password().is_none()).then_some(url)
}

/// `{prefix}{kind}7` on `host`, such as `/owner/repo/pull/7`, with nothing after the number.
fn list_item(url: &Url, host: &str, prefix: &str, kinds: &[&str]) -> bool {
    let path = url.path().to_ascii_lowercase();
    let Some(rest) = path.strip_prefix(prefix) else { return false };
    let number = kinds.iter().find_map(|kind| rest.strip_prefix(kind));
    url.scheme() == "https" && url.host_str() == Some(host) && number.is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// What the folder menu offers: live folders are never made in a private space.
pub fn offered(model: &Model) -> bool {
    !model.private()
}

/// The folder of the active tab, and whether it is live; `None` outside a folder or where
/// [`offered`] says no.
pub fn active_folder(model: &Model) -> Option<(Id, bool)> {
    let folder = model.active_tab()?.folder_id.filter(|_| offered(model))?;
    Some((folder, source_of(model, folder).is_some()))
}

/// The source a folder of the current space fills from.
pub fn source_of(model: &Model, folder: Id) -> Option<Source> {
    model.folders.iter().find(|f| f.id == folder).and_then(|f| Source::parse(&f.live_source))
}

/// Makes `folder` live from the address the user typed; `false` when it names no source.
pub fn make_live<D: WebsiteData>(model: &mut Model, core: &Core<D>, folder: Id, typed: &str) -> bool {
    let Some(source) = Source::parse(typed).filter(|_| offered(model)) else { return false };
    let set = core.store(false).set_live_source(folder, source.url().as_str()).is_ok();
    if set {
        model.reload_space(core);
    }
    set
}

/// Stops updating `folder`; its items stay as pinned tabs.
pub fn stop<D: WebsiteData>(model: &mut Model, core: &Core<D>, folder: Id) -> bool {
    let stopped = !model.private() && core.store(false).set_live_source(folder, "").is_ok();
    if stopped {
        model.reload_space(core);
    }
    stopped
}

fn same_page(source: &Url, page: &Url) -> bool {
    let key = |u: &Url| {
        let host = u.host_str().unwrap_or_default();
        let path = u.path().trim_end_matches('/');
        let path = if host == "github.com" || host == "gitlab.com" { path.to_ascii_lowercase() } else { path.to_owned() };
        (host.strip_prefix("www.").unwrap_or(host).to_owned(), u.port(), path, u.query().map(str::to_owned))
    };
    (source.scheme() == page.scheme() || page.scheme() == "https") && key(source) == key(page)
}

/// The live folders of `key`'s profile whose source is `page`, with their sources; none in a
/// private space or an AI agent's window, whose pages leave the user's profile as it was (S31).
fn sources_for<D: WebsiteData>(model: &Model, core: &Core<D>, key: TabKey, page: &str) -> Vec<(Id, Source)> {
    let Ok(page) = Url::parse(page) else { return Vec::new() };
    if key.private || model.agent_profile.is_some() {
        return Vec::new();
    }
    let sources = core.store(false).live_sources(key.id).unwrap_or_default();
    sources.into_iter().filter_map(|(id, s)| Source::parse(&s).filter(|s| same_page(s.url(), &page)).map(|s| (id, s))).collect()
}

/// Whether the page `key` loaded is the source of a live folder of its profile, so the shell
/// reads its items.
pub fn wanted<D: WebsiteData>(model: &Model, core: &Core<D>, key: TabKey, page: &Url) -> bool {
    !sources_for(model, core, key, page.as_str()).is_empty()
}

/// Fills every live folder of `key`'s profile whose source is `page`, the address the page
/// answered from, with the items in `answer`; an answer without items changes nothing. `None`
/// when no folder changed, else the tabs the refresh deleted, in any space, which the shell lets
/// go of.
pub fn apply<D: WebsiteData>(model: &mut Model, core: &Core<D>, key: TabKey, page: &str, answer: &str) -> Option<Vec<TabKey>> {
    let store = core.store(false);
    let mut deleted = None::<Vec<TabKey>>;
    for (folder, source) in sources_for(model, core, key, page) {
        let items: Vec<(String, String)> = source.refresh_from(answer).into_iter().map(|i| (i.url, i.title)).collect();
        if items.is_empty() {
            continue;
        }
        if let Ok(ids) = store.replace_live_items(folder, &items) {
            deleted.get_or_insert_default().extend(ids.into_iter().map(|id| TabKey { private: false, id }));
        }
    }
    if deleted.is_some() {
        model.reload_space(core);
    }
    deleted
}

/// Marks a live item read once the user opens it.
pub fn opened<D: WebsiteData>(model: &mut Model, core: &Core<D>, key: TabKey) {
    if model.take_live_unread(key) {
        core.store(false).mark_live_read(key.id).ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::TabPlacement;

    fn github(list: &str) -> Source {
        Source::parse(list).unwrap()
    }

    #[test]
    fn sources_are_web_addresses_and_github_lists_are_told_apart() {
        assert!(matches!(github("github.com/o/r/pulls"), Source::GitHub { ref repo, .. } if repo == "/o/r/"));
        assert!(matches!(github("https://github.com/o/r/issues?q=is%3Aopen#top"), Source::GitHub { ref list, .. } if list.fragment().is_none()));
        assert!(matches!(github("https://github.com/o/r/releases.atom"), Source::Feed(_)));
        assert!(matches!(github("http://github.com/o/r/pulls"), Source::Feed(_)), "only the https list is read as GitHub's");
        for bad in ["javascript:alert(1)", "file:///etc/passwd", "tarn://settings", "https://user:pw@a.test/feed", "data:text/plain,x", ""] {
            assert_eq!(Source::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_feed_keeps_the_first_25_web_items_with_clean_titles() {
        let mut doc = String::from(
            "feed\njavascript:alert(1)\tEvil\nhttps://a.test/1\t \u{202E}One\u{200B}  item\nhttps://a.test/1\tDuplicate\nhttps://u:p@a.test/x\tCreds\nnot a url\n",
        );
        for i in 2..40 {
            doc.push_str(&format!("https://a.test/{i}\tItem {i}\n"));
        }
        let items = Source::Feed(Url::parse("https://a.test/feed").unwrap()).refresh_from(&doc);
        assert_eq!(items.len(), MAX_ITEMS);
        assert_eq!(items[0], Item { url: "https://a.test/1".into(), title: "One item".into() });
        assert_eq!(items[1].url, "https://a.test/2");
        assert!(Source::Feed(Url::parse("https://a.test/feed").unwrap()).refresh_from(&doc.replacen("feed", "page", 1)).is_empty(), "an error page's links");
    }

    #[test]
    fn a_github_list_keeps_only_that_repositorys_pull_requests_and_issues() {
        let doc = "page\n\
                   https://github.com/o/r/pull/7\t\n\
                   https://github.com/o/r/pull/7\tFix the parser\n\
                   https://github.com/o/r/pull/7#comments\t3\n\
                   https://github.com/o/r/issues/8?x=1\tA bug\n\
                   https://github.com/o/r/issues/9\t#9\n\
                   https://github.com/o/r/pull/7/files\tFiles\n\
                   https://github.com/x/r/pull/1\tElsewhere\n\
                   https://evil.test/o/r/pull/2\tPhish\n\
                   https://github.com/o/r/pulls\tPull requests";
        let items = github("https://github.com/O/R/pulls").refresh_from(doc);
        let got: Vec<(&str, &str)> = items.iter().map(|i| (i.url.as_str(), i.title.as_str())).collect();
        assert_eq!(got, [("https://github.com/o/r/pull/7", "Fix the parser"), ("https://github.com/o/r/issues/8", "A bug")]);
    }

    #[test]
    fn gitlab_lists_are_told_apart_and_keep_only_that_projects_merge_requests_and_issues() {
        assert!(matches!(github("gitlab.com/g/s/p/-/merge_requests"), Source::GitLab { ref project, .. } if project == "/g/s/p/"));
        assert!(matches!(github("https://gitlab.com/g/p/-/issues?state=opened#top"), Source::GitLab { ref list, .. } if list.fragment().is_none()));
        for feed in
            ["https://gitlab.com/p/-/issues", "https://gitlab.com/g/p/-/pipelines", "http://gitlab.com/g/p/-/issues", "https://gitlab.example/g/p/-/issues"]
        {
            assert!(matches!(github(feed), Source::Feed(_)), "{feed}");
        }
        let doc = "page\n\
                   https://gitlab.com/g/s/p/-/merge_requests/7\t\n\
                   https://gitlab.com/g/s/p/-/merge_requests/7\tFix the parser\n\
                   https://gitlab.com/g/s/p/-/merge_requests/7#note_1\t3\n\
                   https://gitlab.com/g/s/p/-/issues/8?x=1\tA bug\n\
                   https://gitlab.com/g/s/p/-/work_items/11\tA work item\n\
                   https://gitlab.com/g/s/other/-/work_items/12\tElsewhere\n\
                   https://gitlab.com/g/s/p/-/issues/9\t#9\n\
                   https://gitlab.com/g/s/p/-/merge_requests/10\t!10\n\
                   https://gitlab.com/g/s/p/-/merge_requests/7/diffs\tDiffs\n\
                   https://gitlab.com/g/s/other/-/issues/1\tElsewhere\n\
                   https://evil.test/g/s/p/-/issues/2\tPhish\n\
                   https://gitlab.com/g/s/p/-/merge_requests\tMerge requests";
        let items = github("https://gitlab.com/G/S/P/-/merge_requests").refresh_from(doc);
        let got: Vec<(&str, &str)> = items.iter().map(|i| (i.url.as_str(), i.title.as_str())).collect();
        assert_eq!(
            got,
            [
                ("https://gitlab.com/g/s/p/-/merge_requests/7", "Fix the parser"),
                ("https://gitlab.com/g/s/p/-/issues/8", "A bug"),
                ("https://gitlab.com/g/s/p/-/work_items/11", "A work item")
            ]
        );
        assert!(same_page(&Url::parse("https://gitlab.com/G/S/P/-/issues").unwrap(), &Url::parse("https://gitlab.com/g/s/p/-/issues/").unwrap()));
    }

    #[test]
    fn a_folder_fills_from_its_source_page_and_never_in_a_private_space() {
        let dir = tempfile::tempdir().unwrap();
        let core = crate::TestCore::open(dir.path(), false);
        let mut model = Model::new(4);
        model.reload_spaces(&core);
        model.switch_space(&core, 0).unwrap();
        let folder = model.new_folder(&core, None).unwrap().id;
        let reader = model.new_tab(&core, "https://news.test/feed.xml", None, TabPlacement::Side).unwrap();
        let feed = Url::parse("https://news.test/feed.xml#top").unwrap();
        assert!(!wanted(&model, &core, reader, &feed), "a plain folder reads nothing");
        assert!(!make_live(&mut model, &core, folder, "file:///etc/hosts") && source_of(&model, folder).is_none());
        assert!(make_live(&mut model, &core, folder, "https://news.test/feed.xml"));
        assert!(wanted(&model, &core, reader, &feed) && !wanted(&model, &core, TabKey { private: true, ..reader }, &feed));
        let upgraded = Url::parse("https://www.news.test/feed.xml/").unwrap();
        assert!(wanted(&model, &core, reader, &upgraded), "the same page but for www. and a trailing slash");
        assert!(!wanted(&model, &core, reader, &Url::parse("http://news.test/feed.xml").unwrap()), "never an https source's plain-http page");
        assert_eq!(apply(&mut model, &core, reader, "https://news.test/other", "feed\nhttps://news.test/1\tOne"), None, "another page fills nothing");
        assert_eq!(apply(&mut model, &core, reader, "https://news.test/feed.xml", "feed\n"), None, "an empty answer keeps the items");
        let answer = "feed\nhttps://news.test/1\tOne\nhttps://news.test/2\tTwo";
        assert_eq!(apply(&mut model, &core, reader, "https://news.test/feed.xml", answer), Some(Vec::new()));
        let items: Vec<TabKey> = model.tabs.iter().filter(|t| t.folder_id == Some(folder)).map(|t| model.key(t)).collect();
        assert_eq!(items.len(), 2);
        assert!(items.iter().all(|k| model.unread(*k)));
        model.touch(&core, items[0], 1);
        assert!(!model.unread(items[0]) && model.unread(items[1]));
        model.reload_space(&core);
        assert!(!model.unread(items[0]), "read is stored");
        assert_eq!(apply(&mut model, &core, reader, "https://news.test/feed.xml", "feed\nhttps://news.test/1\tOne"), Some(vec![items[1]]));
        assert!(!model.unread(items[0]) && model.tab(items[1]).is_none());
        model.agent_profile = Some(1);
        assert!(!wanted(&model, &core, reader, &feed), "an agent's window leaves the folders alone");
        model.agent_profile = None;
        assert!(apply(&mut model, &core, reader, "https://news.test/feed.xml", answer).is_some());
        let two = model.tabs.iter().find(|t| t.url == "https://news.test/2").map(|t| model.key(t)).unwrap();
        let p = core.disk.profiles().unwrap()[0].id;
        core.disk.create_space(p, "Other", "").unwrap();
        model.reload_spaces(&core);
        model.switch_space(&core, 1).unwrap();
        let elsewhere = model.new_tab(&core, "https://news.test/feed.xml", None, TabPlacement::Side).unwrap();
        let dropped = apply(&mut model, &core, elsewhere, "https://news.test/feed.xml", "feed\nhttps://news.test/1\tOne");
        assert_eq!(dropped, Some(vec![two]), "an item of another space is named too");
        model.switch_space(&core, 0).unwrap();
        assert!(apply(&mut model, &core, reader, "https://news.test/feed.xml", answer).is_some());
        let two = model.tabs.iter().find(|t| t.url == "https://news.test/2").map(|t| model.key(t)).unwrap();
        assert!(stop(&mut model, &core, folder) && !model.unread(two) && model.tab(two).is_some());
        let ix = model.private_space(&core).unwrap();
        model.switch_space(&core, ix).unwrap();
        let private = model.new_folder(&core, None).unwrap().id;
        assert!(!offered(&model) && !make_live(&mut model, &core, private, "https://news.test/feed.xml"));
    }

    #[test]
    fn a_huge_answer_is_cut() {
        let doc = "feed\nhttps://a.test/x\t".to_owned() + &"y".repeat(100_000);
        let long = format!("feed\nhttps://a.test/{}\tLong", "z".repeat(MAX_URL_BYTES));
        let feed = Source::Feed(Url::parse("https://a.test/").unwrap());
        assert_eq!(feed.refresh_from(&doc)[0].title.chars().count(), engine::view_policy::MAX_TITLE);
        assert!(feed.refresh_from(&long).is_empty());
    }
}
