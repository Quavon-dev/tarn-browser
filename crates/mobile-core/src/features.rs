// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, HashMap};

use browser_core::bookmarks;
use browser_core::snapshot::{self, SpaceSnapshot};
use browser_core::split::{Share, Split};
use browser_core::tabs::{TabKey, duplicates};
use browser_core::toast;
use browser_core::undo::Step;
use engine::nav_policy::OpenedAnyway;
use store::{Bookmark, Counter, Id, Snapshot};
use url::Url;

use crate::data::Platform;
use crate::device::Device;
use crate::shell::{Effect, Shell};

pub const MAX_SITE_CSS: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct SiteRule {
    pub space: Option<usize>,
    pub choices: Vec<(usize, String)>,
}

impl<D: Platform> Shell<D> {
    pub fn toast(&mut self, text: String) {
        self.undo = self.model.closed_tabs.newest().map(|serial| (text.clone(), serial));
        self.notice = Some(text);
    }

    pub(crate) fn toast_closed(&mut self, text: String) {
        self.closed = Some(text.clone());
        self.toast(text);
    }

    pub(crate) fn burn_closed(&mut self, text: String) {
        self.closed = Some(text);
        self.burn();
    }

    pub fn toast_as(&mut self, tone: browser_core::toast::Tone, text: String) {
        self.tone = Some((text.clone(), tone));
        self.notice = Some(text);
    }

    /// A notice naming `keys` after `command` ran from the command bar, if the profile's hint
    /// throttle allows one and no other notice shows; none in a private space or a burner tab.
    pub fn offer_hint(&mut self, command: &str, keys: &str, typing: bool) {
        if self.notice.is_some() {
            return;
        }
        if let Some(text) = self.core.feature_hint(self.model.profile(), command, keys, browser_core::now(), typing) {
            self.toast_as(browser_core::toast::Tone::Info, text);
        }
    }

    /// The Gestures layout's tip that fits now, if the profile's hint throttle allows one and no
    /// notice shows; none in a private space or a burner tab.
    pub fn gesture_hint(&self, typing: bool) -> Option<browser_core::hints::Gesture> {
        if self.notice.is_some() {
            return None;
        }
        let at = browser_core::hints::Moment { tabs: self.tab_count(), loads: self.finished_loads };
        self.core.gesture_hint(self.model.profile(), at, browser_core::now(), typing)
    }

    pub fn gesture_learned(&self, gesture: browser_core::hints::Gesture) {
        self.core.gesture_learned(self.model.profile(), gesture);
    }

    pub fn notice_tone(&self) -> browser_core::toast::Tone {
        if self.can_undo() {
            return browser_core::toast::Tone::Undo;
        }
        self.tone.as_ref().filter(|(text, _)| self.notice.as_ref() == Some(text)).map_or_else(Default::default, |(_, tone)| *tone)
    }

    pub fn clean_up(&mut self) {
        if self.model.burner_shown() {
            return;
        }
        let archived = self.archive_unused_tabs();
        let private = self.model.private();
        let urls: HashMap<store::Id, String> = self.model.tabs.iter().map(|t| (t.id, self.tab_url(TabKey { private, id: t.id }))).collect();
        let Some(sorted) =
            browser_core::sidebar::clean_up(&mut self.model, &self.core, archived, |t| urls.get(&t.id).cloned().unwrap_or_else(|| t.url.clone()))
        else {
            return;
        };
        self.toast_as(sorted.tone, sorted.text.clone());
        self.sort_undo = sorted.undo.map(|undo| (sorted.text, undo));
    }

    pub fn set_archive_after(&mut self, ix: usize) {
        let Some((name, _)) = browser_core::closed::ARCHIVE_AFTER.get(ix) else { return };
        if self.core.disk.set_setting(browser_core::closed::ARCHIVE_AFTER_SETTING, name).is_ok() {
            self.archive_unused_tabs();
        }
    }

    /// Archives the tabs unused for longer than Settings allows into the Archived Tabs bookmarks; the number archived.
    pub fn archive_unused_tabs(&mut self) -> usize {
        let Some(max_age) = browser_core::closed::archive_after(&self.core.disk) else { return 0 };
        let now = browser_core::now();
        let archives = self.model.archive_unused(&self.core, max_age, now);
        let changed = !archives.is_empty();
        let mut archived = 0;
        for archive in archives {
            archived += archive.stale().len();
            let private = archive.private();
            let urls = archive.stale().iter().map(|t| self.tab_url(TabKey { private, id: t.id })).collect();
            let mut gone = Vec::new();
            archive.run(&self.core, now, urls, |key| gone.push(key));
            for key in gone {
                self.forget(key);
            }
        }
        if changed {
            self.model.reload_space(&self.core);
        }
        archived
    }

    /// Clean Up's assistant request for the current space's loose tabs, and that space.
    pub fn assistant_grouping(&self) -> Option<((bool, store::Id), browser_core::cleanup::ai::Request)> {
        let private = self.model.private();
        browser_core::sidebar::assistant_grouping(&self.model, &self.core, |t| {
            let key = TabKey { private, id: t.id };
            let url = self.tab_url(key);
            let level = self.model.level_for(&self.core, key, &url);
            (url, level)
        })
    }

    /// Files the tabs the assistant grouped, of those it was sent, as an undoable Clean Up.
    pub fn group_as_proposed(&mut self, space: (bool, store::Id), sent: &std::collections::HashSet<store::Id>, proposal: &[(String, Vec<store::Id>)]) {
        let done = browser_core::sidebar::group_as_proposed(&mut self.model, &self.core, space, sent, proposal);
        self.toast_as(done.tone, done.text.clone());
        self.sort_undo = done.undo.map(|undo| (done.text, undo));
    }

    /// Tidy Tab Titles' request for the current space's unnamed pinned web tabs (S38).
    pub fn assistant_titles(&self) -> Option<((bool, store::Id), browser_core::cleanup::ai::Request)> {
        let private = self.model.private();
        browser_core::sidebar::assistant_titles(&self.model, &self.core, |t| {
            let key = TabKey { private, id: t.id };
            let url = self.tab_url(key);
            let level = self.model.level_for(&self.core, key, &url);
            (url, level)
        })
    }

    /// Gives the pinned tabs the titles the user accepted, with Undo in the notice.
    pub fn retitle_as_proposed(&mut self, space: (bool, store::Id), renames: &[(store::Id, String)]) {
        let done = browser_core::sidebar::retitle_as_proposed(&mut self.model, &self.core, space, renames);
        self.toast_as(done.tone, done.text.clone());
        self.sort_undo = done.undo.map(|undo| (done.text, undo));
    }

    /// The label of the notice's Undo: Undo Sort or Undo Rename.
    pub fn undo_sort_label(&self) -> &'static str {
        self.sort_undo.as_ref().map_or("Undo Sort", |(_, (_, undo))| undo.label())
    }

    pub fn can_undo_sort(&self) -> bool {
        self.sort_undo.as_ref().is_some_and(|(text, _)| self.notice.as_ref() == Some(text))
    }

    pub fn undo_sort(&mut self) {
        let Some((_, (private, undo))) = self.sort_undo.take() else { return };
        self.notice = None;
        let failed = undo.failed();
        if !self.run_undo(Step::CleanUp(undo), private) {
            self.toast_as(browser_core::toast::Tone::Warning, failed.to_owned());
        }
    }

    pub fn can_undo(&self) -> bool {
        self.undo.as_ref().is_some_and(|(text, serial)| self.notice.as_ref() == Some(text) && self.model.closed_tabs.newest() == Some(*serial))
    }

    pub fn can_restore_downloads(&self) -> bool {
        self.cleared_downloads.as_ref().is_some_and(|(text, ..)| self.notice.as_ref() == Some(text))
    }

    pub fn restore_downloads(&mut self) {
        let Some((_, (private, id), list)) = self.cleared_downloads.take() else { return };
        self.notice = None;
        self.core.restore_downloads(private, id, &list);
    }

    /// Tells of a download in the space it belongs to: `private` is the download's own, whichever tab is in front.
    pub(crate) fn download_notice(&mut self, text: String, tone: browser_core::toast::Tone, private: bool) {
        if private && !self.model.spaces.iter().any(|s| s.private) {
            return;
        }
        let tab = self.model.active.filter(|key| key.private == private && tone != browser_core::toast::Tone::Warning);
        self.download_notices.push((text, tone, tab, private), |n| n.1 == browser_core::toast::Tone::Warning);
        if private == self.front_private() {
            self.show_download_notice();
        }
    }

    /// Forgets what was said of downloads in private spaces, on screen too.
    pub(crate) fn drop_private_notices(&mut self) {
        if self.download_notices.iter().any(|n| n.3 && self.notice.as_ref() == Some(&n.0)) {
            self.notice = None;
        }
        self.download_notices.retain(|n| !n.3);
    }

    /// The first waiting download notice of the tab in front.
    fn front_download(&self) -> Option<&(String, browser_core::toast::Tone, Option<TabKey>, bool)> {
        self.download_notices.front(|n| self.shows_here(n))
    }

    /// A download notice shows in the space it came from: a warning on any of its tabs, any other notice on its own tab.
    fn shows_here(&self, n: &(String, browser_core::toast::Tone, Option<TabKey>, bool)) -> bool {
        n.3 == self.front_private() && n.2.is_none_or(|tab| Some(tab) == self.model.active)
    }

    fn front_private(&self) -> bool {
        self.model.active.map_or_else(|| self.model.private(), |key| key.private)
    }

    pub(crate) fn show_download_notice(&mut self) {
        let shown = self.front_download().map(|(text, tone, ..)| (text.clone(), *tone));
        self.notice = shown
            .as_ref()
            .map(|n| n.0.clone())
            .or_else(|| self.active_page().and_then(|p| p.refused.clone().or_else(|| Some(p.sign_in.as_ref()?.message.clone()))));
        self.tone = shown;
    }

    /// The download notices of the tab in front waiting behind the notice shown, nearest first.
    pub fn notices_behind(&self) -> Vec<(String, browser_core::toast::Tone)> {
        let behind = self.download_notices.behind(|n| self.shows_here(n), self.is_download_notice());
        behind.into_iter().map(|n| (n.0.clone(), n.1)).collect()
    }

    pub fn is_download_notice(&self) -> bool {
        self.front_download().is_some_and(|(text, ..)| self.notice.as_ref() == Some(text))
    }

    pub fn notice_held(&self) -> bool {
        self.refusal_shown()
            || self.front_download().is_some_and(|(text, tone, ..)| *tone == browser_core::toast::Tone::Warning && self.notice.as_ref() == Some(text))
    }

    pub fn dismiss_notice(&mut self) {
        if self.can_open_notification() {
            let effects = self.notification_went(std::time::Instant::now());
            self.ext.queued.extend(effects);
        }
        let shown = self.download_notices.iter().find(|n| self.shows_here(n) && self.notice.as_ref() == Some(&n.0)).cloned();
        self.download_notices.take(|n| Some(n) == shown.as_ref());
        if let Some(key) = self.model.active.filter(|_| self.refusal_shown()) {
            self.forget_refusal(key);
        }
        if let Some(key) = self.model.active.filter(|_| self.sign_in_shown()) {
            self.forget_sign_in(key);
        }
        self.show_download_notice();
    }

    /// Keeps the notice of a refused load with its tab while the tab has no page to show in its place.
    pub(crate) fn note_refusal(&mut self, key: TabKey, data: &serde_json::Value) {
        if let Some(page) = self.pages.get_mut(&key).filter(|p| p.committed.is_none() && p.blocked.is_none() && data["popup"] != true) {
            page.refused = self.notice.clone();
        }
    }

    pub(crate) fn forget_refusal(&mut self, key: TabKey) {
        if let Some(refused) = self.pages.get_mut(&key).and_then(|p| p.refused.take())
            && self.notice.as_ref() == Some(&refused)
        {
            self.notice = None;
        }
    }

    pub(crate) fn refusal_shown(&self) -> bool {
        self.notice.is_some() && self.active_page().is_some_and(|p| p.refused == self.notice)
    }

    pub fn undo_close(&mut self) -> bool {
        let Some((_, serial)) = self.undo.take().filter(|(_, s)| self.model.closed_tabs.newest() == Some(*s)) else { return false };
        self.notice = None;
        self.run_undo(Step::Closed(serial), false)
    }

    /// The hardware keyboard's Undo outside a text field and the page: the newest close, Clean Up
    /// or sidebar move that can still be taken back; one that fails gives way to the next.
    pub fn undo_last(&mut self) -> bool {
        while let Some(step) = self.model.pop_undo(&self.core) {
            if self.run_undo(step, false) {
                return true;
            }
        }
        false
    }

    /// Takes back `step`, from Undo or a toast's Undo button; `private` is the space a Clean Up ran in.
    pub fn run_undo(&mut self, step: Step, private: bool) -> bool {
        self.model.undo.forget(&step);
        match step {
            Step::Closed(serial) => self.model.closed_tabs.take(serial, &self.model.spaces).is_some_and(|(ix, closed)| self.restore_closed(ix, closed)),
            Step::CleanUp(undo) => browser_core::sidebar::undo_sort(&mut self.model, &self.core, &(private, undo)),
            Step::Moved(from) => from.revert(&mut self.model, &self.core),
        }
    }

    pub fn return_url(&self, key: TabKey) -> Option<Url> {
        self.model.return_url(key, &self.tab_url(key))
    }

    pub fn return_to_pinned(&mut self, key: TabKey) {
        let Some(url) = self.return_url(key) else { return };
        self.activate(key);
        self.load_in(key, url.as_str(), None);
    }

    pub(crate) fn set_pinned_url(&mut self, key: TabKey) {
        let url = self.tab_url(key);
        if self.link_from(key, &url).is_some() {
            return;
        }
        self.core.store(key.private).set_pinned_url(key.id, &url).ok();
        self.model.reload_space(&self.core);
    }

    pub fn tab_url(&self, key: TabKey) -> String {
        let page = self.pages.get(&key).and_then(|p| p.committed.clone().or_else(|| Some(p.url.clone()))).filter(|u| !u.is_empty());
        page.or_else(|| self.model.tab(key).map(|t| t.url.clone())).unwrap_or_default()
    }

    /// The page `key` was opened from for `url`, until the tab has shown it.
    pub(crate) fn link_from(&self, key: TabKey, url: &str) -> Option<String> {
        let shown = self.pages.get(&key).is_some_and(|p| !p.engine_error_page && !p.emptied && p.committed.as_deref() == Some(url));
        if shown {
            return None;
        }
        let came = self.pages.get(&key).and_then(|p| p.came.clone());
        came.unwrap_or_else(|| self.loads.get(&key)?.opener.clone())
    }

    /// Notes which page led to `url`, which did not open in `key`, before the tab forgets it.
    pub(crate) fn note_came(&mut self, key: TabKey, url: &str) {
        let bare = |url: &str| Url::parse(url).ok().map(|u| u[url::Position::BeforeUsername..].to_owned());
        let load = self.loads.get(&key);
        let Some(page) = self.pages.get_mut(&key).filter(|p| p.anyway.is_none()) else { return };
        page.came = Some(match load {
            Some(load) if page.awaiting_commit || page.committed.is_none() => {
                load.opener.clone().or_else(|| (bare(&load.url) != bare(url)).then(|| load.url.clone()))
            }
            _ if page.engine_error_page => page.came.take().flatten(),
            _ => page.committed.clone(),
        });
    }

    /// Loads `url`, which did not open in `key`, as it was asked for: with Open Anyway, by the page
    /// that led to it or by the user.
    pub(crate) fn load_again(&mut self, key: TabKey, url: &str) {
        let opened = self.pages.get(&key).and_then(|p| p.anyway.clone()).filter(|a| Url::parse(url).is_ok_and(|url| a.covers(&url)));
        match opened {
            Some(opened) => self.load_anyway(key, url, opened),
            None => {
                let from = self.link_from(key, url);
                self.start_load(key, url, from);
            }
        }
    }

    pub(crate) fn load_anyway(&mut self, key: TabKey, url: &str, opened: OpenedAnyway) {
        let from = self.link_from(key, url).unwrap_or_else(|| "about:blank".to_owned());
        self.load_in(key, url, None);
        if let (Some(page), Some(load)) = (self.pages.get_mut(&key), self.loads.get_mut(&key)) {
            page.came = Some(Some(from));
            page.anyway = Some(opened);
            load.anyway = true;
        }
    }

    pub(crate) fn open_copy(&mut self, key: TabKey) -> Option<TabKey> {
        let url = self.tab_url(key);
        let Some(from) = self.link_from(key, &url) else { return self.new_tab(Some(&url)) };
        let copy = self.new_tab(None)?;
        self.load_in(copy, &url, Some(from));
        Some(copy)
    }

    pub fn shown_split(&self) -> Option<&Split<TabKey>> {
        self.model.active.and_then(|a| self.splits.of(a))
    }

    /// Where `key` sits in the split on screen, as shares of the page area.
    pub fn pane_share(&self, key: TabKey) -> Option<Share> {
        let split = self.shown_split()?;
        split.layout().get(split.panes().iter().position(|k| *k == key)?).copied()
    }

    /// Adds `key` to the active tab's split or starts one with the two; the active tab itself gets
    /// the space's most recently used tab outside a split, else a copy of itself.
    pub fn split_with(&mut self, key: TabKey) {
        let Some(active) = self.model.active else { return };
        let partner = if active != key { Some(key) } else { self.splits.partner(active, self.model.tabs.iter().map(|t| (self.model.key(t), t.last_active))) };
        let url = self.tab_url(active);
        // The burner has one tab, and a copy would load in it instead of beside it.
        let partner = match partner {
            None if self.in_burner() => return self.notice = Some("Split View needs a second tab.".into()),
            None if url::Url::parse(&url).is_err() => return,
            None => match self.open_copy(active) {
                Some(copy) => copy,
                None => return,
            },
            Some(partner) => partner,
        };
        if self.splits.join(active, partner) {
            self.activate(partner);
        }
    }

    /// A tab dropped on one side of the page outside a split: the two split there.
    pub fn drop_beside(&mut self, dragged: TabKey, before: bool) {
        if let Some(active) = self.model.active
            && self.splits.join_at(active, dragged, before)
        {
            self.activate(dragged);
        }
    }

    /// Takes `key` out of its split; a split left with one pane ends.
    pub fn leave_split(&mut self, key: TabKey) {
        if let Some(heir) = self.splits.leave(key).filter(|_| self.model.active == Some(key)) {
            self.activate(heir);
        }
    }

    /// The tabs Close Duplicates closes: every later tab with the page of an earlier one.
    pub fn duplicate_tabs(&self) -> Vec<TabKey> {
        let urls: BTreeMap<Id, String> = self.model.tabs.iter().map(|t| (t.id, self.tab_url(self.model.key(t)))).collect();
        let ids = duplicates(&self.model.tabs, self.model.active.map(|k| k.id), |t| urls.get(&t.id).cloned().unwrap_or_default());
        let private = self.model.private();
        ids.into_iter().map(|id| TabKey { private, id }).collect()
    }

    /// Whether Zap Element has a page to pick from that keeps what it hides.
    pub fn zappable(&self) -> bool {
        !self.model.private() && self.share_url().is_some()
    }

    pub fn permissions(&self) -> Vec<browser_core::permissions::SitePermission> {
        self.profile_id().map(|p| browser_core::permissions::list(self.store(), p)).unwrap_or_default()
    }

    /// The active page's remembered permissions, its own first, then those of frames in it.
    pub fn site_permissions(&self) -> Vec<browser_core::permissions::PermissionRow> {
        let (Some(id), Ok(url)) = (self.profile_id(), Url::parse(&self.active_url())) else { return Vec::new() };
        browser_core::permissions::site_rows(self.store(), id, &url)
    }

    /// Stores a site sheet answer as the desktop popovers do; `None` forgets it.
    pub fn set_site_permission(&mut self, origin: &str, kind: &str, decision: Option<&str>) {
        let Some(id) = self.profile_id() else { return };
        match decision {
            Some(decision) => self.store().set_permission(id, origin, kind, decision),
            None => self.store().delete_permission(id, origin, kind),
        }
        .ok();
    }

    pub fn close_duplicates(&mut self) {
        let keys = self.duplicate_tabs();
        match keys.len() {
            0 => self.notice = Some("No duplicate tabs in this space.".into()),
            _ => self.close_many(&keys),
        }
    }

    pub fn close_many(&mut self, keys: &[TabKey]) {
        if keys.is_empty() {
            return;
        }
        let text = toast::closed(false, keys.len());
        if self.in_burner() {
            self.burn_closed(text);
        } else if self.close_tabs(keys).is_some() {
            self.toast_closed(text);
        }
    }

    pub fn web_link_of(&self, key: TabKey) -> Option<String> {
        let url = self.tab_url(key);
        Url::parse(&url).ok().filter(|u| matches!(u.scheme(), "http" | "https")).map(|_| url)
    }

    pub fn copy_link(&mut self, clean: bool) -> Option<String> {
        let key = self.model.active?;
        self.copy_link_of(key, clean)
    }

    pub fn copy_link_of(&mut self, key: TabKey, clean: bool) -> Option<String> {
        if clean {
            return self.copy_clean_link_of(key);
        }
        let link = self.web_link_of(key)?;
        self.toast_as(browser_core::toast::Tone::Success, "Link copied".into());
        Some(link)
    }

    pub fn copy_clean_link_of(&mut self, key: TabKey) -> Option<String> {
        let url = self.web_link_of(key)?;
        let (url, removed) = shield::url_clean::clean_link(&url);
        if removed > 0
            && let Some((private, id)) = self.model.profile()
        {
            let host = Url::parse(&url).ok().and_then(|u| u.host_str().map(str::to_owned));
            self.core.store(private).count(id, Counter::TrackingParams, removed, host.as_deref()).ok();
        }
        let text = match removed {
            0 => "Link copied".to_owned(),
            1 => "Link copied, 1 tracking parameter removed".to_owned(),
            n => format!("Link copied, {n} tracking parameters removed"),
        };
        self.toast_as(browser_core::toast::Tone::Success, text);
        Some(url)
    }

    pub fn open_burner(&mut self) {
        if D::private_process() {
            self.notice = Some("Burner tabs open outside the private space.".into());
            return;
        }
        if let Some(ix) = self.model.spaces.iter().position(|s| s.private && Some(s.space.id) == self.model.burner) {
            self.switch_space(ix);
            return;
        }
        let from = self.model.current_space().map(|s| (s.private, s.space.id));
        let Some(ix) = self.model.open_burner(&self.core) else {
            self.toast_as(browser_core::toast::Tone::Warning, "Tarn could not open a burner tab.".into());
            return;
        };
        self.switch_space(ix);
        self.burner_from = from;
    }

    pub fn burn(&mut self) {
        let back = self.model.way_back(self.burner_from);
        if self.in_burner() && back != self.model.space_ix {
            self.switch_space(back);
        } else {
            self.drop_burner();
        }
    }

    pub(crate) fn drop_burner(&mut self) {
        let profile = self.model.burner.and_then(|id| self.model.spaces.iter().find(|s| s.private && s.space.id == id)).map(|s| s.space.profile_id);
        if let Some(profile) = profile {
            self.model.closed_tabs.clear_profile(true, profile);
            self.forget_icons((true, profile));
            self.part_transfers(|t| t.profile == Some((true, profile)));
            self.close_link_peek_of(|p| p == (true, profile));
        }
        if !self.model.spaces.iter().any(|s| s.private && Some(s.space.id) != self.model.burner) {
            self.drop_private_notices();
        }
        for key in self.model.burner_tabs(&self.core) {
            self.forget(key);
        }
        self.burner_from = None;
        browser_core::open_file::clear(&self.opened.join("burner"));
        self.model.burn(&self.core);
        self.model.reload_space(&self.core);
    }

    pub fn choose_space(&mut self, ix: usize, now: i64) -> bool {
        if ix != self.model.space_ix {
            self.switched_at = Some(now);
        }
        self.switch_space(ix)
    }

    pub fn follow_schedule(&mut self, weekday: u8, hour: u8, now: i64) -> bool {
        if self.model.private() || D::private_process() {
            return false;
        }
        let Some(ix) = browser_core::schedule::due(&self.model.spaces, self.model.space_ix, weekday, hour, self.switched_at, now) else { return false };
        self.switch_space(ix);
        true
    }

    pub fn move_targets(&self, key: TabKey) -> Vec<(usize, String)> {
        self.model.move_targets(&self.core, key).into_iter().filter_map(|ix| self.model.spaces.get(ix).map(|s| (ix, s.space.name.clone()))).collect()
    }

    pub fn move_tab(&mut self, key: TabKey, ix: usize) -> bool {
        let url = self.tab_url(key);
        let from = self.link_from(key, &url);
        let saved = if from.is_some() { "" } else { &url };
        let name = self.model.spaces.get(ix).map(|s| s.space.name.clone()).unwrap_or_default();
        if self.in_burner() || !self.model.move_to_space(&self.core, key, ix, saved) {
            return false;
        }
        let active = self.model.active == Some(key);
        let next = active.then(|| self.model.close_neighbour(key, &[], false)).flatten();
        let opened_file = self.opened_files.remove(&key);
        self.forget(key);
        self.opened_files.extend(opened_file.map(|file| (key, file)));
        if from.is_some() {
            self.load_in(key, &url, from);
            if let Some(page) = self.pages.get_mut(&key) {
                page.loading = false;
            }
        }
        self.model.reload_space(&self.core);
        if active {
            self.model.active = None;
            match next.or_else(|| self.model.pick(|_| false)) {
                Some(next) => self.activate(next),
                None => {
                    self.new_tab(None);
                }
            }
        }
        self.notice = Some(format!("Moved to {name}"));
        true
    }

    /// Links another app handed Tarn, each in a new tab of the space it is routed to, or a single
    /// one in a mini window where the device has one and Settings says so; each loads as the link
    /// of an opaque page so Shield judges every hop of it (S10), or as typed for a loopback address
    /// `nav_policy::app_link_typed` lets through; a flood is capped. None opens in the private space.
    pub fn open_app_links(&mut self, urls: Vec<String>, now: std::time::Instant) {
        let (modes, urls): (Vec<String>, Vec<String>) = urls.into_iter().partition(|u| browser_core::incoming::window_mode(u).is_some());
        if let Some(mode) = modes.last().and_then(|m| browser_core::incoming::window_mode(m))
            && browser_core::incoming::admit(&mut self.incoming, now, 1) == 1
        {
            self.arrived = true;
            match mode {
                browser_core::incoming::WindowMode::Private => self.enter_private(),
                browser_core::incoming::WindowMode::Burner => self.open_burner(),
            }
        }
        if urls.is_empty() {
            return;
        }
        let (urls, dropped) = browser_core::incoming::admit_links(&mut self.incoming, now, urls);
        let localhost = self.switch_on(browser_core::prefs::LOCALHOST_FROM_APPS_MOBILE);
        let links: Vec<(Url, bool)> = urls.iter().filter_map(|u| browser_core::incoming::app_link(u, localhost)).collect();
        if !links.is_empty() && self.model.private() {
            self.switch_space(self.model.way_back_from_private());
        }
        self.arrived |= !links.is_empty();
        let mini = browser_core::incoming::in_mini_window(self.switch_on(browser_core::prefs::MINI_WINDOW), links.len());
        for (url, typed) in links {
            if mini && self.open_mini_window(&url, typed) {
                continue;
            }
            if let Some(ix) = self.routed_space(&url) {
                self.switch_space(ix);
            }
            let url = self.core.clean_counted_url(self.model.profile(), url);
            let Some(key) = self.new_tab(None) else { continue };
            self.load_in(key, url.as_str(), (!typed).then(|| "about:blank".to_owned()));
        }
        if dropped > 0 {
            self.toast(browser_core::incoming::dropped_notice(dropped));
        }
    }

    pub(crate) fn routed_space(&self, url: &Url) -> Option<usize> {
        let from_private = self.model.current_space().is_none_or(|s| s.private);
        let space_id = browser_core::routing::route(&self.core.disk.space_rules().ok()?, url, from_private)?;
        self.model.spaces.iter().position(|s| !s.private && s.space.id == space_id).filter(|ix| *ix != self.model.space_ix)
    }

    pub fn site_rule(&self) -> Option<SiteRule> {
        let host = self.active_host().filter(|_| !self.model.private())?;
        let rule = self.core.disk.space_rules().unwrap_or_default().into_iter().find(|r| r.host_pattern == host);
        let space = rule.and_then(|r| self.model.spaces.iter().position(|s| !s.private && s.space.id == r.space_id));
        let choices = self.model.spaces.iter().enumerate().filter(|(_, s)| !s.private).map(|(ix, s)| (ix, s.space.name.clone())).collect();
        Some(SiteRule { space, choices })
    }

    pub fn set_site_rule(&mut self, ix: Option<usize>) -> bool {
        let Some(host) = self.active_host().filter(|_| !self.model.private()) else { return false };
        let disk = &self.core.disk;
        match ix.and_then(|ix| self.model.spaces.get(ix)).filter(|s| !s.private) {
            Some(space) => disk.set_space_rule(&host, space.space.id).is_ok(),
            None => {
                for rule in disk.space_rules().unwrap_or_default().into_iter().filter(|r| r.host_pattern == host) {
                    disk.delete_space_rule(rule.id).ok();
                }
                true
            }
        }
    }

    pub fn space_rule_rows(&self) -> Vec<(Id, String, String)> {
        let Some((false, profile)) = self.model.profile() else { return Vec::new() };
        let name = |id| {
            self.model
                .spaces
                .iter()
                .find(|s| !s.private && s.space.id == id && s.space.profile_id == profile)
                .map(|s| engine::view_policy::title(&s.space.name))
        };
        self.core.disk.space_rules().unwrap_or_default().into_iter().filter_map(|r| Some((r.id, r.host_pattern, name(r.space_id)?))).collect()
    }

    pub fn delete_space_rule(&mut self, id: Id) {
        self.core.disk.delete_space_rule(id).ok();
    }

    pub fn snapshots(&self) -> Vec<Snapshot> {
        match self.model.current_space().filter(|s| !s.private) {
            Some(space) => self.core.disk.snapshots(space.space.profile_id).unwrap_or_default(),
            None => Vec::new(),
        }
    }

    pub fn save_snapshot(&mut self, name: &str, now: i64) -> bool {
        let saved = self.model.current_space().and_then(|space| snapshot::save(&self.core.disk, space, name, now));
        match saved {
            Some(_) => self.toast_as(browser_core::toast::Tone::Success, format!("Saved snapshot {name}")),
            None => self.notice = Some("This space has nothing to save.".into()),
        }
        saved.is_some()
    }

    pub fn restore_snapshot(&mut self, saved: &Snapshot) -> bool {
        if self.model.current_space().is_none_or(|s| s.private || s.space.profile_id != saved.profile_id) {
            self.toast_as(browser_core::toast::Tone::Warning, "Switch to a space of this snapshot's profile to restore it.".into());
            return false;
        }
        let store = &self.core.disk;
        let Ok(snapshot) = SpaceSnapshot::load(store, saved.profile_id, saved.id) else {
            self.toast_as(browser_core::toast::Tone::Warning, "This snapshot could not be read.".into());
            return false;
        };
        let taken: Vec<String> = self.model.spaces.iter().filter(|s| !s.private).map(|s| s.space.name.clone()).collect();
        let name = std::iter::once(saved.name.clone())
            .chain((2..50).map(|n| format!("{} {n}", saved.name)))
            .find(|n| !taken.contains(n))
            .unwrap_or_else(|| "Snapshot".into());
        let Ok(space) = store.create_space(saved.profile_id, &name, "") else { return false };
        let last = snapshot.restore(store, space.id);
        if let Some(id) = last {
            store.touch_tab(id, browser_core::now()).ok();
        }
        self.model.reload_spaces(&self.core);
        if let Some(ix) = self.model.spaces.iter().position(|s| !s.private && s.space.id == space.id) {
            self.switch_space(ix);
        }
        if let Some(id) = last {
            self.activate(TabKey { private: false, id });
        }
        true
    }

    pub fn delete_snapshot(&mut self, saved: &Snapshot) {
        self.core.disk.delete_snapshot(saved.profile_id, saved.id).ok();
    }

    pub fn save_for_later(&mut self, now: i64) -> bool {
        let (Some(id), Some(key)) = (self.profile_id(), self.model.active) else { return false };
        let url = self.tab_url(key);
        let title = self.pages.get(&key).map(|p| p.title.clone()).unwrap_or_default();
        let store = self.store();
        let saved = Url::parse(&url).is_ok_and(|u| matches!(u.scheme(), "http" | "https"))
            && bookmarks::save_for_later(store, id, &store.bookmarks(id).unwrap_or_default(), &url, &title, now);
        let (tone, text) = browser_core::toast::reading_list(saved);
        self.toast_as(tone, text.into());
        saved
    }

    /// Opens a bookmark from the sidebar: the tab that already shows it, or a new one.
    pub fn open_bookmark(&mut self, url: &str) -> Vec<crate::shell::Effect> {
        if let Some(key) = self.model.tabs.iter().map(|t| self.model.key(t)).find(|k| self.tab_url(*k) == url) {
            self.activate(key);
            return Vec::new();
        }
        self.new_tab(None);
        self.navigate(url)
    }

    /// What changes when the profile's bookmarks change, so the sidebar reads them again only then.
    pub fn bookmarks_signature(&self) -> Option<(i64, (i64, i64))> {
        self.store().bookmarks_signature(self.profile_id()?).ok()
    }

    fn tab_host(&self, key: TabKey) -> Option<String> {
        browser_core::site::mute_host(&self.tab_url(key))
    }

    /// The profile's muted sites, saved per profile.
    pub fn muted_sites(&self) -> Vec<String> {
        self.model.profile().and_then(|(private, p)| self.core.store(private).muted_sites(p).ok()).unwrap_or_default()
    }

    pub fn tab_muted(&self, key: TabKey) -> bool {
        let Some(host) = self.tab_host(key) else { return false };
        let saved = self.model.profile_of(&self.core, key).and_then(|p| self.core.store(key.private).muted_sites(p).ok()).unwrap_or_default();
        browser_core::site::site_muted(&host, &saved, self.pages.get(&key).and_then(|p| p.muted_host.as_deref()))
    }

    /// Whether Mute Site is offered for the tab: on a web page, but not at Lockdown, where no
    /// script runs and neither engine has a page mute (docs/mobile-plan.md).
    pub fn can_mute(&self, key: TabKey) -> bool {
        self.tab_host(key).is_some() && self.model.level_for(&self.core, key, &self.tab_url(key)) != shield::ShieldLevel::Lockdown
    }

    pub fn toggle_site_muted(&mut self, key: TabKey) -> Vec<crate::shell::Effect> {
        let (Some(host), Some(profile)) = (self.tab_host(key), self.model.profile_of(&self.core, key)) else { return Vec::new() };
        let muted = !self.tab_muted(key);
        let save = browser_core::site::saves_mute(muted, self.model.level_for(&self.core, key, &self.tab_url(key)));
        let effects = self.set_site_muted(key.private, profile, &host, muted, save);
        let shown = browser_core::command::bounded_host(host.trim_start_matches("www."));
        self.toast_as(browser_core::toast::Tone::Info, if muted { format!("Muted {shown}") } else { format!("Unmuted {shown}") });
        effects
    }

    pub fn unmute_site(&mut self, host: &str) -> Vec<crate::shell::Effect> {
        let Some((private, profile)) = self.model.profile() else { return Vec::new() };
        self.set_site_muted(private, profile, host, false, true)
    }

    fn set_site_muted(&mut self, private: bool, profile: Id, host: &str, muted: bool, save: bool) -> Vec<crate::shell::Effect> {
        let keys = browser_core::site::tabs_on_host(
            self.pages.keys().copied(),
            private,
            profile,
            host,
            |k| self.model.profile_of(&self.core, k),
            |k| self.tab_host(k),
        );
        let tabs = self.pages.iter_mut().filter(|(k, _)| keys.contains(k)).map(|(_, p)| &mut p.muted_host);
        browser_core::site::set_site_muted(self.core.store(private), profile, host, muted, save, tabs);
        keys.into_iter().map(|key| crate::shell::Effect::Command(key, "mute", serde_json::json!({ "muted": muted }))).collect()
    }

    /// A finished load mutes the new page when its site is muted; a Lockdown mute ends once the
    /// tab leaves its host.
    pub(crate) fn mute_on_load(&mut self, key: TabKey) -> Option<crate::shell::Effect> {
        let url = self.tab_url(key);
        if let Some(page) = self.pages.get_mut(&key) {
            browser_core::site::keep_unsaved_mute(&mut page.muted_host, &url);
        }
        self.tab_muted(key).then(|| crate::shell::Effect::Command(key, "mute", serde_json::json!({ "muted": true })))
    }

    pub fn bookmarks(&self) -> Vec<Bookmark> {
        let Some(id) = self.profile_id() else { return Vec::new() };
        self.store().bookmarks(id).unwrap_or_default()
    }

    fn tab_page(&self, key: TabKey) -> Option<(String, String)> {
        let url = self.tab_url(key);
        Url::parse(&url).is_ok_and(|u| matches!(u.scheme(), "http" | "https")).then(|| (self.page_title(key), url))
    }

    /// Bookmarks `key`'s page, or the active tab's, at the top level; an address already bookmarked keeps its bookmark.
    pub fn bookmark_tab(&mut self, key: Option<TabKey>) -> Option<Id> {
        let (title, url) = self.tab_page(key.or(self.model.active)?)?;
        let profile = self.profile_id()?;
        bookmarks::bookmark(self.store(), profile, &self.bookmarks(), &url, &title, browser_core::now())
    }

    /// Bookmarks the space's tabs into a new folder.
    pub fn bookmark_all_tabs(&mut self) -> Option<Id> {
        let pages: Vec<(String, String)> = self.model.tabs.iter().filter_map(|t| self.tab_page(self.model.key(t))).collect();
        let profile = self.profile_id().filter(|_| !pages.is_empty())?;
        bookmarks::bookmark_all(self.store(), profile, pages.iter().map(|(t, u)| (t.as_str(), u.as_str())), browser_core::now())
    }

    pub fn new_bookmark_folder(&mut self, parent: Option<Id>) -> Option<Id> {
        let profile = self.profile_id()?;
        bookmarks::new_folder(self.store(), profile, parent, browser_core::now())
    }

    pub fn rename_bookmark(&mut self, id: Id, title: &str) {
        let title = title.trim();
        if !title.is_empty() {
            self.store().rename_bookmark(id, title).ok();
        }
    }

    pub fn move_bookmark(&mut self, id: Id, parent: Option<Id>) {
        self.store().move_bookmark(id, parent).ok();
    }

    pub fn drop_bookmark(&mut self, id: Id, target: Id, place: bookmarks::Place) {
        bookmarks::drop_bookmark(self.store(), &self.bookmarks(), id, target, place);
    }

    pub fn bookmark_to_top(&mut self, id: Id) {
        bookmarks::to_top(self.store(), &self.bookmarks(), id);
    }

    /// Move Up or Move Down: the bookmark trades places with its neighbour in its folder.
    pub fn step_bookmark(&mut self, id: Id, up: bool) {
        if let Some((target, place)) = bookmarks::step(&self.bookmarks(), id, up) {
            self.drop_bookmark(id, target, place);
        }
    }

    pub fn delete_bookmark(&mut self, id: Id) {
        self.store().delete_bookmark(id).ok();
    }

    pub fn reading_list(&self) -> Vec<Bookmark> {
        let Some(id) = self.profile_id() else { return Vec::new() };
        bookmarks::reading_list_pages(self.store().bookmarks(id).unwrap_or_default())
    }

    pub fn remove_from_reading_list(&mut self, id: Id) {
        self.store().delete_bookmark(id).ok();
    }

    pub fn site_dark(&self) -> bool {
        match (self.profile_id(), self.active_host()) {
            (Some(id), Some(host)) => self.store().site_is_dark(id, &host).unwrap_or(false),
            _ => false,
        }
    }

    pub fn site_css(&self) -> String {
        match (self.profile_id(), self.active_host()) {
            (Some(id), Some(host)) => self.store().site_css_for(id, &host).unwrap_or_default(),
            _ => String::new(),
        }
    }

    pub fn set_site_dark(&mut self, dark: bool) -> bool {
        let (Some(id), Some(host)) = (self.profile_id(), self.active_host()) else { return false };
        let saved = self.store().set_site_dark(id, &host, dark).is_ok();
        if saved {
            self.reload_host(&host);
        }
        saved
    }

    pub fn set_site_css(&mut self, css: &str) -> bool {
        let (Some(id), Some(host)) = (self.profile_id(), self.active_host()) else { return false };
        let css = css.replace(['\n', '\r'], " ");
        if css.len() > MAX_SITE_CSS || self.store().set_site_css(id, &host, css.trim()).is_err() {
            self.toast_as(browser_core::toast::Tone::Warning, "Tarn could not save this style sheet.".into());
            return false;
        }
        self.reload_host(&host);
        true
    }

    pub fn site_scripts_on(&self) -> bool {
        browser_core::settings::site_scripts(&self.core.disk)
    }

    /// The site's script; none in a private space, where scripts never run.
    pub fn site_script(&self) -> Option<store::SiteScript> {
        let (Some(id), Some(host)) = (self.profile_id().filter(|_| !self.model.private()), self.active_host()) else { return None };
        self.store().site_script_for(id, &host).ok().flatten()
    }

    pub fn save_site_script(&mut self, js: &str) -> bool {
        let (Some(id), Some(host)) = (self.profile_id().filter(|_| !self.model.private()), self.active_host()) else { return false };
        match browser_core::settings::save_site_script(self.store(), id, &host, js) {
            Ok(changes) => {
                if changes {
                    self.reload_host(&host);
                }
                true
            }
            Err(why) => {
                self.toast_as(browser_core::toast::Tone::Warning, why);
                false
            }
        }
    }

    pub fn set_site_script_enabled(&mut self, host: &str, on: bool) {
        let Some(id) = self.profile_id().filter(|_| !self.model.private()) else { return };
        if self.store().set_site_script_enabled(id, host, on).is_ok() {
            self.reload_host(host);
        }
    }

    pub fn site_zaps(&self) -> usize {
        match (self.profile_id(), self.active_host()) {
            (Some(id), Some(host)) => self.store().zapped_elements(id).unwrap_or_default().into_iter().filter(|(h, _)| *h == host).count(),
            _ => 0,
        }
    }

    pub fn clear_site_zaps(&mut self) {
        let (Some(id), Some(host)) = (self.profile_id(), self.active_host()) else { return };
        if self.store().unzap_element(id, &host, None).is_ok() {
            self.reload_host(&host);
        }
    }

    /// Forgets what the site of the active page left: its data in the tab's store (`siteCleared`
    /// answers), the elements hidden there and the certificates trusted for it.
    pub fn clear_site(&mut self) -> Vec<Effect> {
        let (Some(key), Some((private, id)), Some(host)) = (self.model.active, self.model.profile(), self.active_host()) else { return Vec::new() };
        if !private && self.core.disk.delete_cert_exceptions_of(id, &host).is_err() {
            self.notice = Some(format!("The certificate trusted for {} could not be removed.", browser_core::command::bounded_host(&host)));
            return Vec::new();
        }
        vec![Effect::Command(key, "clearSite", serde_json::json!({ "host": host }))]
    }

    pub(crate) fn site_cleared(&mut self, key: TabKey, host: &str, cleared: bool) {
        if let Some(profile) = self.model.profile_of(&self.core, key).filter(|_| cleared) {
            self.core.store(key.private).unzap_element(profile, host, None).ok();
        }
        self.notice = Some(if cleared {
            format!("Cleared stored data for {}.", browser_core::command::bounded_host(host))
        } else {
            "This version of Android System WebView cannot clear the data of one site.".into()
        });
        self.reload_host(host);
    }

    pub(crate) fn reload_host(&mut self, host: &str) {
        let keys: Vec<(TabKey, String)> = self
            .model
            .lifecycle
            .live()
            .filter(|k| self.model.tab(*k).is_some())
            .filter_map(|k| self.pages.get(&k).and_then(|p| p.committed.clone()).map(|u| (k, u)))
            .filter(|(_, u)| Url::parse(u).ok().and_then(|u| browser_core::site::site_host(&u).map(str::to_owned)).as_deref() == Some(host))
            .collect();
        for (key, url) in keys {
            self.load_in(key, &url, None);
        }
    }

    pub fn share_url(&self) -> Option<String> {
        let url = self.active_url();
        Url::parse(&url).ok().filter(|u| matches!(u.scheme(), "http" | "https")).map(|_| url)
    }

    pub fn site_shield_total(&self) -> i64 {
        match (self.model.active_profile(&self.core), Url::parse(&self.active_url())) {
            (Some((private, id)), Ok(url)) => self.core.site_stopped(private, id, &url),
            _ => 0,
        }
    }

    pub fn qr_code(&self) -> Option<(Vec<Vec<bool>>, String)> {
        let url = self.share_url()?;
        let code = engine::qr::encode(&url)?;
        Some((code, browser_core::command::display_host(&url)))
    }

    pub fn search_shortcuts(&self) -> bool {
        browser_core::settings::search_shortcuts(&self.core.disk)
    }

    pub fn suggesting(&self) -> bool {
        browser_core::settings::suggestions(&self.core.disk)
    }

    pub fn developer(&self) -> bool {
        self.setting_on(devkit::SETTING)
    }

    /// Measure is offered with the developer tools on or in the Developer profile.
    pub fn measures(&self) -> bool {
        self.developer()
            || self.model.profile().is_some_and(|(private, id)| self.core.profiles.borrow().get(&(private, id)).is_some_and(|rt| rt.profile.is_dev))
    }

    pub fn has_dev_profile(&self) -> bool {
        self.core.disk.profiles().unwrap_or_default().iter().any(|p| p.is_dev)
    }

    /// Switches to the Developer profile, creating it first when there is none.
    pub fn open_dev_profile(&mut self) {
        let Some(space) = browser_core::profiles::dev_space(&self.core.disk, &uuid::Uuid::new_v4().to_string()) else { return };
        self.model.reload_spaces(&self.core);
        if let Some(ix) = self.model.spaces.iter().position(|s| !s.private && s.space.id == space.id) {
            self.switch_space(ix);
        }
    }

    pub fn setting_on(&self, key: &str) -> bool {
        self.core.disk.setting(key).ok().flatten().is_some_and(|v| v == "on")
    }

    pub fn set_setting_on(&mut self, key: &str, on: bool) -> Vec<Effect> {
        if self.core.disk.set_setting(key, if on { "on" } else { "off" }).is_err() {
            self.toast_as(browser_core::toast::Tone::Warning, browser_core::prefs::not_saved(key));
            return Vec::new();
        }
        if key == crate::scripts::HISTORY_TEXT && !on {
            self.core.disk.clear_history_text().ok();
        }
        if key == browser_core::settings::SITE_SCRIPTS {
            browser_core::settings::enabled_site_script_hosts(&self.core.disk).iter().for_each(|host| self.reload_host(host));
        }
        if key == devkit::SETTING && !on && !self.offers_responsive() {
            self.responsive = None;
        }
        Vec::new()
    }

    pub fn tabs_on_top(&self) -> bool {
        self.tab_placement == browser_core::layout::TabPlacement::Top
    }

    pub fn new_tab_placement(&self) -> browser_core::layout::TabPlacement {
        self.tab_placement.shown(self.sidebar_layout)
    }

    pub fn switch_on(&self, switch: browser_core::prefs::Switch) -> bool {
        switch.on(&self.core.disk)
    }

    pub fn set_switch(&mut self, switch: browser_core::prefs::Switch, on: bool) {
        if !switch.set(&self.core.disk, on) {
            return self.toast_as(browser_core::toast::Tone::Warning, browser_core::prefs::not_saved(switch.key));
        }
        if switch == browser_core::prefs::ORIGINAL_LOGO && !D::private_process() {
            D::Device::set_app_icon(on);
        }
    }

    pub fn set_choice(&mut self, switch: browser_core::prefs::Switch, on: bool) {
        if !self.core.set_switch(switch, on) {
            self.toast_as(browser_core::toast::Tone::Warning, browser_core::prefs::not_saved(switch.key));
        }
        if switch.key == shield::update::SETTING {
            self.filters.updates = self.filter_updates();
        }
        if matches!(switch, browser_core::prefs::PULL_REQUEST_GROUP | browser_core::prefs::FAVORITES_EVERYWHERE) {
            self.model.reload_space(&self.core);
        }
        if switch.key == browser_core::extensions::EVERY_SITE_SETTING {
            let loaded: Vec<store::Id> = self.core.profiles.borrow().keys().filter(|(private, _)| !private).map(|(_, id)| *id).collect();
            let now = std::time::Instant::now();
            for profile in loaded {
                self.extension_level_changed(profile);
                self.push_rules(profile, now);
            }
        }
    }

    /// The profile whose latest chats the sidebar lists: its AI is on and it is not private.
    pub fn chat_profile(&self) -> Option<store::Id> {
        browser_core::sidebar::chat_profile(&self.model, &self.core)
    }

    /// Tabs on top hide the sidebar of the Mac layout; back at the side it shows as it was, or
    /// stays hidden while it hides automatically.
    pub fn toggle_tabs_on_top(&mut self) {
        self.tab_placement = self.tab_placement.toggled(&self.core.disk);
        browser_core::prompts::restart(&mut self.transfers_moved, std::time::Instant::now() + browser_core::motion::SLIDE);
        if !self.tabs_on_top() && self.sidebar_open && self.switch_on(browser_core::prefs::AUTO_HIDE_SIDEBAR) {
            self.toggle_sidebar();
        }
    }

    pub fn toggle_sidebar(&mut self) {
        if self.tabs_on_top() {
            self.toggle_tabs_on_top();
            if !self.sidebar_open {
                self.toggle_sidebar();
            }
            return;
        }
        self.sidebar_open = !self.sidebar_open;
        // The downloads pop-over hangs from the sidebar, so the slide moves its Keep button.
        browser_core::prompts::restart(&mut self.transfers_moved, std::time::Instant::now() + browser_core::motion::SLIDE);
        if let Err(e) = browser_core::layout::save_sidebar(&self.core.disk, self.sidebar_open) {
            self.toast_as(browser_core::toast::Tone::Warning, format!("The sidebar setting could not be saved: {e}"));
        }
    }

    pub fn sidebar_docked(&self) -> bool {
        self.sidebar_open && !self.tabs_on_top()
    }

    /// Whether the docked sidebar holds the address field (Design: Sidebar).
    pub fn sidebar_chrome(&self) -> bool {
        self.sidebar_docked() && self.switch_on(browser_core::prefs::SIDEBAR_TOOLBAR)
    }

    /// Turns Hide Sidebar Automatically on or off: on hides the sidebar, off shows it again.
    pub fn set_auto_hide_sidebar(&mut self, on: bool) {
        self.set_switch(browser_core::prefs::AUTO_HIDE_SIDEBAR, on);
        if self.switch_on(browser_core::prefs::AUTO_HIDE_SIDEBAR) != on || self.sidebar_open != on {
            return;
        }
        if !self.tabs_on_top() {
            return self.toggle_sidebar();
        }
        self.sidebar_open = !on;
        if let Err(e) = browser_core::layout::save_sidebar(&self.core.disk, self.sidebar_open) {
            self.toast_as(browser_core::toast::Tone::Warning, format!("The sidebar setting could not be saved: {e}"));
        }
    }

    pub fn toggle_pin(&mut self, key: TabKey) {
        if self.model.tab(key).is_some_and(|t| browser_core::tab_menu::pinnable(t.kind, self.model.burner_shown())) {
            browser_core::sidebar::toggle_pin(&mut self.model, &self.core, key);
        }
    }

    pub fn set_layout(&mut self, layout: browser_core::layout::Layout) -> Vec<Effect> {
        self.layout = layout;
        if let Err(e) = layout.save(&self.core.disk) {
            self.toast_as(browser_core::toast::Tone::Warning, format!("The layout could not be saved: {e}"));
        }
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use browser_core::prefs::NEW_TAB_START_PAGE;

    use crate::data::Memory;
    use crate::shell::Shell;

    #[test]
    fn a_sidebar_bookmark_opens_in_a_new_tab_once_then_switches_to_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut shell = Shell::<Memory>::open(dir.path());
        let first = shell.new_tab(Some("https://first.test/")).unwrap();
        shell.open_bookmark("https://a.test/");
        let opened = shell.model.active.unwrap();
        assert_ne!(opened, first);
        assert_eq!(shell.tab_url(opened), "https://a.test/");
        shell.activate(first);
        let tabs = shell.model.tabs.len();
        shell.open_bookmark("https://a.test/");
        assert_eq!((shell.model.active, shell.model.tabs.len()), (Some(opened), tabs));
    }

    #[test]
    fn a_bookmark_moves_up_down_into_a_folder_and_to_the_top() {
        use browser_core::bookmarks::Place;
        let dir = tempfile::tempdir().unwrap();
        let mut shell = Shell::<Memory>::open(dir.path());
        let profile = shell.profile_id().unwrap();
        let add = |s: &Shell<Memory>, parent, url, title| s.store().add_bookmark(profile, parent, url, title, 1).unwrap().id;
        let folder = add(&shell, None, None, "Work");
        let a = add(&shell, None, Some("https://a.test/"), "A");
        let b = add(&shell, None, Some("https://b.test/"), "B");
        let order = |s: &Shell<Memory>, parent| s.bookmarks().into_iter().filter(|m| m.parent_id == parent).map(|m| m.id).collect::<Vec<_>>();
        assert_eq!(order(&shell, None), [folder, a, b]);
        shell.step_bookmark(b, true);
        assert_eq!(order(&shell, None), [folder, b, a]);
        shell.step_bookmark(folder, false);
        assert_eq!(order(&shell, None), [b, folder, a]);
        shell.bookmark_to_top(a);
        assert_eq!(order(&shell, None), [a, b, folder]);
        shell.drop_bookmark(b, folder, Place::Into);
        assert_eq!((order(&shell, None), order(&shell, Some(folder))), (vec![a, folder], vec![b]));
    }

    #[test]
    fn a_profile_is_renamed_only_to_a_free_name_and_switched_to_by_its_first_space() {
        let dir = tempfile::tempdir().unwrap();
        let mut shell = Shell::<Memory>::open(dir.path());
        let mut draft = shell.space_draft(None);
        (draft.profile, draft.profile_name, draft.name) = (None, "Work".into(), "Desk".into());
        assert!(shell.save_space(&draft));
        let profiles = shell.profiles();
        let (home, work) = (profiles[0].id, profiles.iter().find(|p| p.name == "Work").unwrap().id);
        assert!(!shell.edit_profile(work, &profiles[0].name, "red"), "another profile has the name");
        assert!(shell.edit_profile(work, "Office", "red"));
        let edited = shell.profiles().into_iter().find(|p| p.id == work).unwrap();
        assert_eq!((edited.name.as_str(), edited.color.as_str()), ("Office", "red"));
        let space = shell.profile_space(work).unwrap();
        assert_eq!(shell.model.spaces[space].space.profile_id, work);
        assert_ne!(shell.profile_space(home), Some(space));
    }

    #[test]
    fn a_muted_site_is_saved_per_profile_and_reaches_its_tabs_and_their_next_loads() {
        use crate::shell::Effect;
        let dir = tempfile::tempdir().unwrap();
        let mut shell = Shell::<Memory>::open(dir.path());
        let key = shell.new_tab(Some("https://music.test/a")).unwrap();
        shell.pages.entry(key).or_default().committed = Some("https://music.test/a".into());
        assert!(shell.can_mute(key) && !shell.tab_muted(key));
        let effects = shell.toggle_site_muted(key);
        assert!(shell.tab_muted(key));
        assert_eq!(shell.muted_sites(), ["music.test"]);
        assert!(matches!(effects.as_slice(), [Effect::Command(k, "mute", v)] if *k == key && v["muted"] == true));
        assert!(shell.mute_on_load(key).is_some(), "the next page of the site is muted too");
        shell.unmute_site("music.test");
        assert!(!shell.tab_muted(key) && shell.muted_sites().is_empty());
        assert!(shell.mute_on_load(key).is_none());
    }

    #[test]
    fn a_switch_the_store_refuses_keeps_its_stored_value_and_warns() {
        let dir = tempfile::tempdir().unwrap();
        let mut shell = Shell::<crate::data::Memory>::open(dir.path());
        shell.notice = None;
        let writer = store::Store::open(dir.path()).unwrap();
        writer
            .batch(|s| {
                s.set_setting("held", "on")?;
                shell.set_switch(NEW_TAB_START_PAGE, false);
                Ok(())
            })
            .unwrap();
        assert!(shell.switch_on(NEW_TAB_START_PAGE));
        assert_eq!(shell.notice.as_deref(), Some("Tarn could not save this setting."));
        assert_eq!(shell.notice_tone(), browser_core::toast::Tone::Warning);
    }
}
