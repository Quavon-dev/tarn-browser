// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::rc::Rc;

use store::Id;
use url::Url;

use crate::command::{ENGINES, Input, classify_input, display_title};
use crate::prefs::Switch;
use crate::{Core, WebsiteData};

pub use store::MAX_QUICK_LINKS as MAX;

pub const SHOW: Switch = Switch { key: "start_quick_links", default: true };
pub const SHOW_LABEL: &str = "Show quick links on the start page";
pub const SHOW_NOTE: &str = "Sites you add under the search card of a new tab, kept in this profile on this device.";
pub const ADD: &str = "Add Quick Link";
pub const EDIT: &str = "Edit Link";
pub const NAME: &str = "Name";
pub const URL: &str = "URL";
pub const INVALID_URL: &str = "Enter a web address, such as example.com";
pub const FULL: &str = "Quick links are full; remove one first";
pub const READ_ONLY: &str = "Quick links cannot be changed in a private space";
pub const NOT_SAVED: &str = "The quick links could not be saved";

pub(crate) type Cached = (Id, bool, Rc<Vec<QuickLink>>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuickLink {
    pub title: String,
    pub url: String,
}

impl QuickLink {
    pub fn label(&self) -> String {
        display_title("", &self.title, &self.url)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    Add { title: String, url: String },
    Replace { ix: usize, title: String, url: String },
    MoveLeft(usize),
    MoveRight(usize),
    Remove(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuCommand {
    OpenInNewTab,
    Edit,
    MoveLeft,
    MoveRight,
    Remove,
    Hide,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuItem {
    Command(MenuCommand, &'static str, bool),
    Separator,
    Shown(&'static str),
}

pub fn menu(ix: usize, len: usize, editable: bool) -> Vec<MenuItem> {
    let mut items = vec![MenuItem::Command(MenuCommand::OpenInNewTab, "Open in New Tab", true), MenuItem::Separator];
    if editable {
        items.extend([
            MenuItem::Command(MenuCommand::Edit, "Edit Link\u{2026}", true),
            MenuItem::Command(MenuCommand::MoveLeft, "Move Left", ix > 0),
            MenuItem::Command(MenuCommand::MoveRight, "Move Right", ix + 1 < len),
            MenuItem::Command(MenuCommand::Remove, "Remove", true),
            MenuItem::Separator,
        ]);
    }
    items.push(MenuItem::Shown("Show Quick Links"));
    items
}

pub fn menu_edit(command: MenuCommand, ix: usize) -> Option<Edit> {
    match command {
        MenuCommand::MoveLeft => Some(Edit::MoveLeft(ix)),
        MenuCommand::MoveRight => Some(Edit::MoveRight(ix)),
        MenuCommand::Remove => Some(Edit::Remove(ix)),
        MenuCommand::OpenInNewTab | MenuCommand::Edit | MenuCommand::Hide => None,
    }
}

pub fn parse_url(raw: &str) -> Result<Url, &'static str> {
    match classify_input(raw, &ENGINES[0], false, true) {
        Some(Input::Navigate(url)) if matches!(url.scheme(), "http" | "https") && url.as_str().len() <= sync::MAX_URL_LEN => Ok(url),
        _ => Err(INVALID_URL),
    }
}

pub fn link(title: &str, url: &str) -> Result<QuickLink, &'static str> {
    Ok(QuickLink { title: crate::text::bounded_title(title), url: parse_url(url)?.into() })
}

pub fn apply(mut links: Vec<QuickLink>, edit: Edit) -> Result<Vec<QuickLink>, &'static str> {
    let len = links.len();
    match edit {
        Edit::Add { .. } if len >= MAX => return Err(FULL),
        Edit::Add { title, url } => links.push(link(&title, &url)?),
        Edit::Replace { ix, title, url } if ix < len => links[ix] = link(&title, &url)?,
        Edit::MoveLeft(ix) if ix > 0 && ix < len => links.swap(ix - 1, ix),
        Edit::MoveRight(ix) if ix + 1 < len => links.swap(ix, ix + 1),
        Edit::Remove(ix) if ix < len => {
            links.remove(ix);
        }
        Edit::Replace { .. } | Edit::MoveLeft(_) | Edit::MoveRight(_) | Edit::Remove(_) => {}
    }
    Ok(links)
}

impl<D: WebsiteData> Core<D> {
    fn cached_quick_links(&self, profile: Option<(bool, Id)>) -> Option<Cached> {
        let Some((false, id)) = profile else { return None };
        let mut cache = self.quick_links.borrow_mut();
        if let Some(cached) = cache.as_ref().filter(|c| c.0 == id) {
            return Some(cached.clone());
        }
        let editable = self.disk.profile(id).is_ok_and(|p| !p.is_private);
        let saved = if editable { self.disk.quick_links(id).ok().flatten().unwrap_or_default() } else { Vec::new() };
        let links = Rc::new(saved.iter().filter_map(|(title, url)| link(title, url).ok()).take(MAX).collect());
        *cache = Some((id, editable, links));
        cache.clone()
    }

    pub fn quick_links(&self, profile: Option<(bool, Id)>) -> Rc<Vec<QuickLink>> {
        self.cached_quick_links(profile).map(|c| c.2).unwrap_or_default()
    }

    pub fn quick_links_editable(&self, profile: Option<(bool, Id)>) -> bool {
        self.cached_quick_links(profile).is_some_and(|c| c.1)
    }

    pub fn quick_links_changed(&self) {
        self.quick_links.borrow_mut().take();
    }

    pub fn edit_quick_links(&self, profile: Option<(bool, Id)>, edit: Edit) -> Result<Rc<Vec<QuickLink>>, &'static str> {
        let Some((id, true, links)) = self.cached_quick_links(profile) else { return Err(READ_ONLY) };
        let links = apply(links.to_vec(), edit)?;
        let pairs: Vec<(String, String)> = links.iter().map(|l| (l.title.clone(), l.url.clone())).collect();
        self.disk.set_quick_links(id, &pairs).map_err(|_| NOT_SAVED)?;
        let links = Rc::new(links);
        *self.quick_links.borrow_mut() = Some((id, true, links.clone()));
        Ok(links)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn links(urls: &[&str]) -> Vec<QuickLink> {
        urls.iter().map(|u| link("", u).unwrap()).collect()
    }

    fn urls(links: &[QuickLink]) -> Vec<&str> {
        links.iter().map(|l| l.url.as_str()).collect()
    }

    #[test]
    fn urls_are_read_like_the_address_field_and_only_web_pages_pass() {
        assert_eq!(parse_url("example.com").unwrap().as_str(), "https://example.com/");
        assert_eq!(parse_url("  http://a.test/x ").unwrap().as_str(), "http://a.test/x");
        assert_eq!(parse_url("localhost:3000").unwrap().as_str(), "http://localhost:3000/");
        for bad in ["", "two words", "word", "javascript:alert(1)", "file:///etc/passwd", "mailto:a@b.test", "data:text/html,x", "about:blank", "!g"] {
            assert_eq!(parse_url(bad), Err(INVALID_URL), "{bad:?}");
        }
        assert_eq!(parse_url(&format!("https://a.test/{}", "x".repeat(sync::MAX_URL_LEN))), Err(INVALID_URL));
    }

    #[test]
    fn titles_are_bounded_and_an_empty_one_shows_the_site() {
        let l = link("Bad\u{202e}\nname", "a.test").unwrap();
        assert_eq!(l.title, "Bad name");
        assert_eq!(link("", "https://www.a.test/x").unwrap().label(), "www.a.test");
        assert!(link(&"t".repeat(500), "a.test").unwrap().title.chars().count() <= crate::text::MAX_TITLE_CHARS);
    }

    #[test]
    fn edits_add_replace_move_and_remove_within_the_cap() {
        let two = links(&["a.test", "b.test"]);
        let added = apply(two.clone(), Edit::Add { title: "C".into(), url: "c.test".into() }).unwrap();
        assert_eq!(urls(&added), ["https://a.test/", "https://b.test/", "https://c.test/"]);
        assert_eq!(added[2].title, "C");
        assert_eq!(apply(two.clone(), Edit::Add { title: "C".into(), url: "c d".into() }), Err(INVALID_URL));
        let replaced = apply(two.clone(), Edit::Replace { ix: 1, title: "D".into(), url: "d.test".into() }).unwrap();
        assert_eq!(urls(&replaced), ["https://a.test/", "https://d.test/"]);
        assert_eq!(urls(&apply(two.clone(), Edit::MoveRight(0)).unwrap()), ["https://b.test/", "https://a.test/"]);
        assert_eq!(urls(&apply(two.clone(), Edit::MoveLeft(1)).unwrap()), ["https://b.test/", "https://a.test/"]);
        assert_eq!(apply(two.clone(), Edit::MoveLeft(0)).unwrap(), two, "the first link stays first");
        assert_eq!(apply(two.clone(), Edit::MoveRight(1)).unwrap(), two, "the last link stays last");
        assert_eq!(urls(&apply(two.clone(), Edit::Remove(0)).unwrap()), ["https://b.test/"]);
        assert_eq!(apply(two.clone(), Edit::Remove(5)).unwrap(), two);
        let full = links(&["a.test"; MAX]);
        assert_eq!(apply(full, Edit::Add { title: String::new(), url: "z.test".into() }), Err(FULL));
    }

    #[test]
    fn the_menu_offers_only_moves_that_go_somewhere() {
        let enabled =
            |ix, len| menu(ix, len, true).into_iter().filter_map(|i| if let MenuItem::Command(c, _, true) = i { Some(c) } else { None }).collect::<Vec<_>>();
        assert_eq!(enabled(0, 3), [MenuCommand::OpenInNewTab, MenuCommand::Edit, MenuCommand::MoveRight, MenuCommand::Remove]);
        assert_eq!(enabled(2, 3), [MenuCommand::OpenInNewTab, MenuCommand::Edit, MenuCommand::MoveLeft, MenuCommand::Remove]);
        assert_eq!(
            menu(0, 1, false),
            [MenuItem::Command(MenuCommand::OpenInNewTab, "Open in New Tab", true), MenuItem::Separator, MenuItem::Shown("Show Quick Links")],
            "a private space only opens or hides"
        );
        assert_eq!(menu_edit(MenuCommand::Remove, 2), Some(Edit::Remove(2)));
        assert_eq!(menu_edit(MenuCommand::Edit, 2), None);
    }

    #[test]
    fn the_list_starts_empty_and_each_edit_saves_it() {
        let dir = tempfile::tempdir().unwrap();
        let core = crate::TestCore::open(dir.path(), false);
        let p = core.disk.profiles().unwrap().remove(0).id;
        let profile = Some((false, p));
        assert!(core.quick_links(profile).is_empty());
        assert_eq!(core.disk.quick_links(p).unwrap(), None, "showing saves nothing");
        core.edit_quick_links(profile, Edit::Add { title: "A".into(), url: "a.test".into() }).unwrap();
        core.edit_quick_links(profile, Edit::Add { title: String::new(), url: "b.test".into() }).unwrap();
        let shown = core.quick_links(profile);
        assert_eq!(urls(&shown), ["https://a.test/", "https://b.test/"]);
        assert_eq!((shown[0].title.as_str(), shown[1].label()), ("A", "b.test".to_owned()));
        core.edit_quick_links(profile, Edit::Remove(0)).unwrap();
        core.edit_quick_links(profile, Edit::Remove(0)).unwrap();
        assert!(core.quick_links(profile).is_empty(), "an emptied list stays empty");
        let other = Some((false, core.disk.create_profile("Q", "u-q", false).unwrap().id));
        core.edit_quick_links(profile, Edit::Add { title: String::new(), url: "c.test".into() }).unwrap();
        assert!(core.quick_links(other).is_empty(), "quick links are per profile");
    }

    #[test]
    fn a_private_space_shows_none_and_saves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let core = crate::TestCore::open(dir.path(), false);
        let p = core.disk.profiles().unwrap().remove(0).id;
        core.disk.set_quick_links(p, &[("Saved".into(), "https://saved.test/".into())]).unwrap();
        let private = Some((true, p));
        assert!(core.quick_links(private).is_empty(), "never the normal profile's list");
        assert!(core.quick_links(None).is_empty());
        assert!(!core.quick_links_editable(private) && !core.quick_links_editable(None));
        assert_eq!(core.edit_quick_links(private, Edit::Add { title: String::new(), url: "a.test".into() }), Err(READ_ONLY));
        assert_eq!(core.disk.quick_links(p).unwrap().unwrap().len(), 1);
        let flagged = core.disk.create_profile("P", "u-p", true).unwrap().id;
        assert_eq!(core.edit_quick_links(Some((false, flagged)), Edit::Remove(0)), Err(READ_ONLY));
    }

    #[test]
    fn the_list_is_read_once_until_an_edit_a_reset_or_a_change() {
        let dir = tempfile::tempdir().unwrap();
        let core = crate::TestCore::open(dir.path(), false);
        let p = core.disk.profiles().unwrap().remove(0).id;
        let profile = Some((false, p));
        assert!(core.quick_links(profile).is_empty());
        core.disk.set_quick_links(p, &[("A".into(), "https://a.test/".into())]).unwrap();
        assert!(core.quick_links(profile).is_empty(), "kept in memory");
        core.quick_links_changed();
        assert_eq!(urls(&core.quick_links(profile)), ["https://a.test/"]);
        let edited = core.edit_quick_links(profile, Edit::Add { title: String::new(), url: "b.test".into() }).unwrap();
        assert_eq!(*core.quick_links(profile), *edited, "an edit refreshes the list");
        core.reset_profile_data(false, p).unwrap();
        assert!(core.quick_links(profile).is_empty(), "a reset forgets the list");
    }

    #[test]
    fn a_saved_list_is_checked_again_as_it_is_read() {
        let dir = tempfile::tempdir().unwrap();
        let core = crate::TestCore::open(dir.path(), false);
        let p = core.disk.profiles().unwrap().remove(0).id;
        let stored: Vec<(String, String)> = [("ok", "https://a.test/"), ("bad", "javascript:alert(1)"), ("\u{202e}x", "https://b.test/")]
            .iter()
            .map(|(t, u)| ((*t).to_owned(), (*u).to_owned()))
            .collect();
        core.disk.set_quick_links(p, &stored).unwrap();
        let shown = core.quick_links(Some((false, p)));
        assert_eq!(urls(&shown), ["https://a.test/", "https://b.test/"]);
        assert_eq!(shown[1].title, "x");
    }
}
