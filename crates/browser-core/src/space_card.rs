// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use store::{Id, Profile, Schedule, Store};

use shield::ShieldLevel;

use crate::profiles::NewProfile;
use crate::tabs::SpaceRef;
use crate::text::is_bidi;
use crate::theme::ThemeRef;

pub const MAX_NAME: usize = 48;
/// Profile colours, stored by name in `Profile.color`.
pub const PROFILE_COLORS: [(&str, u32); 8] = [
    ("graphite", 0x8e8e93),
    ("green", 0x30d158),
    ("blue", 0x0a84ff),
    ("indigo", 0x5e5ce6),
    ("orange", 0xff9f0a),
    ("pink", 0xff375f),
    ("red", 0xff453a),
    ("vermilion", 0xff6a3d),
];
pub const DEFAULT_PROFILE_COLOR: &str = "blue";
pub const DEFAULT_SPACE_ICON: &str = "house";
/// The switch that gives a space cookies and site data of its own, and what it says under itself.
pub const SEPARATE: &str = "Keep this space's sign-ins separate";
pub const SEPARATE_NOTE: &str = if cfg!(target_os = "macos") {
    "Sites here start signed out and keep cookies and site data of their own, so you can use another account. Permissions, certificate exceptions, hidden elements and Shield choices stay the profile's, and extensions use the profile's sign-ins; pages open in WebKit and Safari extensions do not run."
} else {
    SEPARATE_ONE_ENGINE
};
/// The same on a client with one engine.
pub const SEPARATE_ONE_ENGINE: &str = "Sites here start signed out and keep cookies and site data of their own, so you can use another account. Permissions, certificate exceptions, hidden elements and Shield choices stay the profile's, and extensions use the profile's sign-ins.";
pub const NEW_SPACE_NOTE: &str =
    "A space keeps its own tabs, pinned tabs and folders; spaces of one profile share its history and, unless you keep them separate, its logins and cookies.";
/// What the mark beside such a space's name says.
pub const SEPARATE_MARK: &str = "This space keeps its own sign-ins";
pub const DEFAULT_SCHEDULE: Schedule = Schedule { days: 0, start: 9, end: 17 };

/// What the question before deleting a space says about its sign-ins; empty when it shares its profile's.
pub fn delete_note(space: &store::Space) -> &'static str {
    if space.data_store_uuid.is_some() { " The space's own sign-ins and site data are deleted too, once no space, page or download uses them." } else { "" }
}

/// The question before a space goes back to its profile's sign-ins.
pub fn share_question(space: &str) -> String {
    format!(
        "Stop keeping the sign-ins of “{}” separate? The cookies and site data kept for it are deleted, and its pages use the profile's sign-ins again. This cannot be undone.",
        crate::text::bounded_title(space)
    )
}

pub fn valid_name<'a>(raw: &str, taken: impl IntoIterator<Item = &'a str>) -> Option<String> {
    let name: String = name_chars(raw).take(MAX_NAME).collect();
    let name = name.trim_end().to_owned();
    let free = taken.into_iter().all(|t| !t.trim().eq_ignore_ascii_case(&name));
    (!name.is_empty() && free).then_some(name)
}

/// Whether a typed name is longer than `MAX_NAME`, so saving it would cut it.
pub fn name_too_long(raw: &str) -> bool {
    name_chars(raw).count() > MAX_NAME
}

/// What a new profile's name field warns: a name too long to save whole, or another profile's.
pub fn profile_name_note<'a>(raw: &str, taken: impl IntoIterator<Item = &'a str>) -> Option<String> {
    if name_too_long(raw) {
        return Some(format!("Use at most {MAX_NAME} characters."));
    }
    crate::profiles::name_taken(raw, taken).then(|| "Another profile has this name.".to_owned())
}

fn name_chars(raw: &str) -> impl Iterator<Item = char> + '_ {
    raw.trim().chars().filter(|c| !c.is_control() && !is_bidi(*c))
}

/// A colour the user typed for a space, as `#rrggbb` in lower case; `#` and the short `#rgb`
/// form are accepted.
pub fn custom_color(raw: &str) -> Option<String> {
    let digits = raw.trim().trim_start_matches('#');
    let digits: String = match digits.len() {
        3 => digits.chars().flat_map(|c| [c, c]).collect(),
        6 => digits.to_owned(),
        _ => return None,
    };
    digits.chars().all(|c| c.is_ascii_hexdigit()).then(|| format!("#{}", digits.to_ascii_lowercase()))
}

/// The RGB value of a stored colour: a name from `palette`, or a custom `#rrggbb`.
pub fn color_rgb(stored: &str, palette: &[(&str, u32)]) -> Option<u32> {
    if let Some((_, rgb)) = palette.iter().find(|(name, _)| *name == stored) {
        return Some(*rgb);
    }
    let hex = custom_color(stored).filter(|_| stored.starts_with('#'))?;
    u32::from_str_radix(&hex[1..], 16).ok()
}

pub fn profile_color_index(stored: Option<&str>, palette: &[(&str, u32)]) -> Option<usize> {
    palette.iter().position(|(name, _)| *name == stored.unwrap_or(DEFAULT_PROFILE_COLOR))
}

pub fn profile_color_name<'a>(index: Option<usize>, palette: &[(&'a str, u32)]) -> &'a str {
    index.and_then(|ix| palette.get(ix)).map_or("", |(name, _)| name)
}

pub fn step_profile_color(current: Option<usize>, step: isize, none: bool, len: usize) -> Option<usize> {
    let none = usize::from(none);
    let ix = current.map_or(0, |c| c + none) as isize + step;
    (ix.rem_euclid((len + none) as isize) as usize).checked_sub(none)
}

pub fn space_name(raw: &str, spaces: &[SpaceRef], private: bool, profile: Option<Id>, editing: Option<Id>) -> Option<String> {
    let taken = spaces.iter().filter(|s| s.private == private && Some(s.space.profile_id) == profile && Some(s.space.id) != editing);
    valid_name(raw, taken.map(|s| s.space.name.as_str()))
}

pub fn next_space_name(spaces: &[SpaceRef], profile: Option<Id>) -> String {
    let count = spaces.iter().filter(|s| !s.private && Some(s.space.profile_id) == profile).count();
    (count + 1..).map(|n| format!("Space {n}")).find(|n| space_name(n, spaces, false, profile, None).is_some()).unwrap_or_default()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpaceDraft {
    pub editing: Option<Id>,
    pub private: bool,
    pub profile: Option<Id>,
    pub name: String,
    pub color: String,
    pub icon: String,
    pub schedule: Schedule,
    /// `None` shows the theme chosen in Settings; a private space never has its own.
    pub theme: Option<ThemeRef>,
    /// The space keeps cookies and site data of its own; a private space already keeps none.
    pub separate: bool,
    /// The store the edited space kept for itself when the draft was made: switching `separate` off
    /// deletes this one, never one another window gave the space since.
    pub store: Option<String>,
    pub profile_name: String,
    pub profile_color: String,
    /// What a new profile starts with: its Shield level, its search engine as an index into
    /// `ENGINES`, and the profile whose website data it uses, `None` for its own.
    pub level: ShieldLevel,
    pub engine: usize,
    pub share: Option<Id>,
}

#[derive(Debug)]
pub enum Unsaved {
    Invalid,
    Failed(store::Error),
}

impl SpaceDraft {
    pub fn new(spaces: &[SpaceRef], current: Option<&SpaceRef>, profiles: &[Profile]) -> Self {
        let profile = current.filter(|s| !s.private).map(|s| s.space.profile_id).or_else(|| profiles.first().map(|p| p.id));
        SpaceDraft {
            editing: None,
            private: false,
            profile,
            name: next_space_name(spaces, profile),
            color: String::new(),
            icon: DEFAULT_SPACE_ICON.into(),
            schedule: DEFAULT_SCHEDULE,
            theme: None,
            separate: false,
            store: None,
            profile_name: String::new(),
            profile_color: DEFAULT_PROFILE_COLOR.into(),
            level: ShieldLevel::Standard,
            engine: 0,
            share: None,
        }
    }

    pub fn edit(space: &SpaceRef) -> Self {
        SpaceDraft {
            editing: Some(space.space.id),
            private: space.private,
            profile: Some(space.space.profile_id),
            name: space.space.name.clone(),
            color: space.space.color.clone(),
            icon: space.space.icon.clone(),
            schedule: Some(space.space.schedule).filter(|s| s.days != 0).unwrap_or(DEFAULT_SCHEDULE),
            theme: crate::theme_library::space_pick(Some(space)),
            separate: space.space.data_store_uuid.is_some(),
            store: space.space.data_store_uuid.clone(),
            profile_name: String::new(),
            profile_color: String::new(),
            level: ShieldLevel::Standard,
            engine: 0,
            share: None,
        }
    }

    /// Whether `save` separates the space's sign-ins or shares them again, if either; before sharing
    /// them the shell asks `share_question`.
    pub fn separation(&self) -> Option<bool> {
        (!self.private && self.separate != self.store.is_some()).then_some(self.separate)
    }

    fn save_separation(&self, store: &Store, space: Id) -> Result<(), store::Error> {
        match (self.separation(), &self.store) {
            (Some(true), _) => store.set_space_store(space, &uuid::Uuid::new_v4().to_string()),
            (Some(false), Some(asked)) => store.clear_space_store(asked),
            _ => Ok(()),
        }
    }

    /// Picks the profile a new space goes to. A new profile's first space takes the profile's name
    /// as it is typed (`name_profile`), so its spaces are not called after another profile's.
    pub fn pick_profile(&mut self, profile: Option<Id>, spaces: &[SpaceRef]) {
        let following = self.profile.is_none() && self.name == self.profile_name;
        let numbered = self.profile.is_some() && self.name == next_space_name(spaces, self.profile);
        self.profile = profile;
        match profile {
            None if numbered => self.name.clone_from(&self.profile_name),
            Some(_) if following => self.name = next_space_name(spaces, profile),
            _ => {}
        }
    }

    /// Types the new profile's name; its first space follows until it is given a name of its own.
    pub fn name_profile(&mut self, name: String) {
        if self.name == self.profile_name {
            self.name.clone_from(&name);
        }
        self.profile_name = name;
    }

    pub fn ready(&self, spaces: &[SpaceRef], profiles: &[Profile]) -> Option<(String, Option<String>)> {
        if let Some(id) = self.editing {
            spaces.iter().find(|s| s.private == self.private && s.space.id == id)?;
        }
        if self.color.starts_with('#') && custom_color(&self.color).is_none() {
            return None;
        }
        let name = space_name(&self.name, spaces, self.private, self.profile, self.editing)?;
        let profile_name = match self.profile {
            Some(_) => None,
            None if name_too_long(&self.profile_name) => return None,
            None => Some(valid_name(&self.profile_name, profiles.iter().map(|p| p.name.as_str()))?),
        };
        Some((name, profile_name))
    }

    /// The theme to store: a theme the space could not show is saved as Default, the choice the
    /// card showed.
    pub fn theme_key(&self, disk: &Store) -> Option<String> {
        self.theme.as_ref().filter(|t| !self.private && crate::theme_library::for_space(disk, Some(t), false).is_some()).map(ThemeRef::key)
    }

    /// Stores the draft, all or nothing; `Core::save_space` also opens the store a separated space got.
    pub fn save(&self, disk: &Store, store: &Store, spaces: &[SpaceRef], profiles: &[Profile]) -> Result<Id, Unsaved> {
        let (name, profile_name) = self.ready(spaces, profiles).ok_or(Unsaved::Invalid)?;
        let theme = self.theme_key(disk);
        let theme = theme.as_deref();
        let color = custom_color(&self.color).filter(|_| self.color.starts_with('#')).unwrap_or_else(|| self.color.clone());
        let written = match (self.editing, self.profile, profile_name) {
            (Some(id), _, _) => store.batch(|store| {
                store.update_space(id, &name, &color, &self.icon)?;
                if !self.private {
                    store.set_space_schedule(id, self.schedule)?;
                }
                store.set_space_theme(id, theme)?;
                self.save_separation(store, id)?;
                Ok(id)
            }),
            (None, Some(profile), _) => store.batch(|store| {
                let id = store.create_space(profile, &name, &self.icon)?.id;
                store.update_space(id, &name, &color, &self.icon)?;
                store.set_space_theme(id, theme)?;
                self.save_separation(store, id)?;
                Ok(id)
            }),
            (None, None, Some(profile_name)) => {
                let profile = NewProfile {
                    name: &profile_name,
                    color: &self.profile_color,
                    level: self.level,
                    engine: crate::command::ENGINES.get(self.engine).unwrap_or(&crate::command::ENGINES[0]).name,
                    share: self.share,
                    space: [&name, &color, &self.icon],
                };
                disk.batch(|disk| {
                    let (_, id) = crate::profiles::create_in(disk, &profile, &uuid::Uuid::new_v4().to_string())?;
                    disk.set_space_theme(id, theme)?;
                    self.save_separation(disk, id)?;
                    Ok(id)
                })
            }
            (None, None, None) => return Err(Unsaved::Invalid),
        };
        written.map_err(Unsaved::Failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use store::Space;

    #[test]
    fn a_typed_colour_is_kept_only_as_a_full_hex_value() {
        assert_eq!(custom_color(" #3A7BD5 "), Some("#3a7bd5".into()));
        assert_eq!(custom_color("f80"), Some("#ff8800".into()));
        for bad in ["", "#12", "#12345", "#gggggg", "red", "#1234567", "url(x)"] {
            assert_eq!(custom_color(bad), None, "{bad}");
        }
        let palette = [("blue", 0x0a84ff)];
        assert_eq!(color_rgb("blue", &palette), Some(0x0a84ff));
        assert_eq!(color_rgb("#ff8800", &palette), Some(0xff8800));
        assert_eq!(color_rgb("ff8800", &palette), None, "a stored custom colour starts with #");
        assert_eq!(color_rgb("", &palette), None);
    }

    #[test]
    fn a_draft_changes_the_sign_ins_only_where_its_switch_moved() {
        let mut home = space(1, 1, "Home", false);
        let mut draft = SpaceDraft::edit(&home);
        assert_eq!(draft.separation(), None);
        draft.separate = true;
        assert_eq!(draft.separation(), Some(true));
        home.space.data_store_uuid = Some("uuid-s".into());
        let mut draft = SpaceDraft::edit(&home);
        assert_eq!(draft.separation(), None);
        draft.separate = false;
        assert_eq!(draft.separation(), Some(false));
        draft.private = true;
        assert_eq!(draft.separation(), None);
    }

    #[test]
    fn saving_separates_the_sign_ins_or_deletes_only_those_the_draft_was_made_with() {
        let disk = Store::open_in_memory().unwrap();
        let home = disk.create_profile("Personal", "uuid", false).unwrap();
        disk.create_space(home.id, "Home", "").unwrap();
        let profiles = disk.profiles().unwrap();
        let save = |draft: &SpaceDraft| draft.save(&disk, &disk, &refs(&disk), &profiles).unwrap();
        let own = |id| refs(&disk).into_iter().find(|s| s.space.id == id).unwrap();

        let id = save(&SpaceDraft { separate: true, ..SpaceDraft::new(&refs(&disk), None, &profiles) });
        let asked = SpaceDraft { separate: false, ..SpaceDraft::edit(&own(id)) };
        assert!(asked.store.is_some());
        save(&SpaceDraft::edit(&own(id)));
        assert_eq!(own(id).space.data_store_uuid, asked.store, "an unmoved switch keeps the store");

        disk.clear_space_store(asked.store.as_deref().unwrap()).unwrap();
        let (one, two) = (SpaceDraft { separate: true, ..SpaceDraft::edit(&own(id)) }, SpaceDraft { separate: true, ..SpaceDraft::edit(&own(id)) });
        save(&one);
        let since = own(id).space.data_store_uuid;
        assert!(since.is_some() && since != asked.store);
        save(&two);
        assert_eq!(own(id).space.data_store_uuid, since, "a second window's switch does not replace it");
        save(&asked);
        assert_eq!(own(id).space.data_store_uuid, since, "an answer about the old store leaves the new one");
        save(&SpaceDraft { separate: false, ..SpaceDraft::edit(&own(id)) });
        assert_eq!(own(id).space.data_store_uuid, None);

        let work = SpaceDraft { profile: None, profile_name: "Work".into(), separate: true, ..SpaceDraft::new(&refs(&disk), None, &profiles) };
        assert!(own(save(&work)).space.data_store_uuid.is_some());
    }

    #[test]
    fn the_profile_editor_starts_on_the_profiles_own_colour() {
        let palette = [("red", 1), ("blue", 2)];
        assert_eq!(profile_color_index(None, &palette), Some(1), "a new profile starts on the default colour");
        assert_eq!(profile_color_index(Some("red"), &palette), Some(0));
        assert_eq!(profile_color_index(Some(""), &palette), None, "a profile without a colour keeps none");
        assert_eq!(profile_color_name(None, &palette), "");
        assert_eq!(profile_color_name(Some(0), &palette), "red");
        assert_eq!(step_profile_color(None, 1, true, 2), Some(0));
        assert_eq!(step_profile_color(Some(0), -1, true, 2), None);
        assert_eq!(step_profile_color(None, -1, true, 2), Some(1));
        assert_eq!(step_profile_color(Some(1), 1, false, 2), Some(0));
        assert_eq!(step_profile_color(Some(0), -1, false, 2), Some(1));
    }

    fn space(id: Id, profile_id: Id, name: &str, private: bool) -> SpaceRef {
        SpaceRef {
            private,
            space: Space {
                id,
                profile_id,
                name: name.into(),
                icon: String::new(),
                position: 0,
                color: String::new(),
                schedule: Schedule::default(),
                hidden: false,
                theme_id: None,
                data_store_uuid: None,
            },
        }
    }

    fn refs(store: &Store) -> Vec<SpaceRef> {
        store.profiles().unwrap().iter().flat_map(|p| store.spaces(p.id).unwrap()).map(|space| SpaceRef { private: false, space }).collect()
    }

    #[test]
    fn a_new_profiles_first_space_takes_its_name_until_named_itself() {
        let spaces = [space(1, 1, "Space 1", false)];
        let mut draft = SpaceDraft::new(&spaces, spaces.first(), &[]);
        assert_eq!(draft.name, "Space 2");
        draft.pick_profile(None, &spaces);
        draft.name_profile("Work".into());
        assert_eq!((draft.profile_name.as_str(), draft.name.as_str()), ("Work", "Work"));
        draft.pick_profile(Some(1), &spaces);
        assert_eq!(draft.name, "Space 2", "back on an existing profile the space is numbered again");
        draft.pick_profile(None, &spaces);
        draft.name = "Desk".into();
        draft.name_profile("Office".into());
        assert_eq!(draft.name, "Desk", "a space named on its own keeps its name");
        draft.pick_profile(Some(1), &spaces);
        draft.name = "Garden".into();
        draft.pick_profile(None, &spaces);
        assert_eq!(draft.name, "Garden", "a name typed before picking a new profile stays");
    }

    #[test]
    fn names_are_trimmed_cleaned_and_unique() {
        assert_eq!(valid_name("  Work  ", []), Some("Work".into()));
        assert_eq!(valid_name("   ", []), None);
        assert_eq!(valid_name("Wo\u{202e}rk\n", []), Some("Work".into()));
        assert_eq!(valid_name("work", ["Personal", " Work"]), None);
        assert_eq!(valid_name(&"x".repeat(200), []).map(|n| n.chars().count()), Some(MAX_NAME));
        assert!(name_too_long(&"x".repeat(MAX_NAME + 1)));
        assert!(!name_too_long(&format!("  {}\u{202e}  ", "x".repeat(MAX_NAME))));
        for wide in ['ü', '\u{1F600}', '\u{6F22}'] {
            let at_limit = format!("{}{wide}", "x".repeat(MAX_NAME - 1));
            assert!(!name_too_long(&at_limit) && valid_name(&at_limit, []) == Some(at_limit.clone()));
            let over = format!("{}{wide}{wide}{wide}", "x".repeat(MAX_NAME - 2));
            assert!(name_too_long(&over));
            assert_eq!(valid_name(&over, []).map(|n| n.chars().count()), Some(MAX_NAME));
        }
        assert!(name_too_long(&"\u{6F22}".repeat(200)));
    }

    #[test]
    fn a_new_profile_name_warns_when_too_long_or_taken() {
        assert_eq!(profile_name_note(&"x".repeat(MAX_NAME + 1), ["Work"]), Some(format!("Use at most {MAX_NAME} characters.")));
        assert_eq!(profile_name_note(" work ", ["Work"]), Some("Another profile has this name.".into()));
        assert_eq!(profile_name_note(&"x".repeat(MAX_NAME), ["Work"]), None);
        assert_eq!(profile_name_note("", ["Work"]), None);
    }

    #[test]
    fn a_custom_colour_saves_only_once_it_is_a_hex_colour() {
        let disk = Store::open_in_memory().unwrap();
        let home = disk.create_profile("Personal", "uuid", false).unwrap();
        disk.create_space(home.id, "Home", "").unwrap();
        let profiles = disk.profiles().unwrap();
        let mut draft = SpaceDraft::new(&refs(&disk), None, &profiles);
        draft.name = "Work".into();
        draft.color = "#3a".into();
        assert_eq!(draft.ready(&refs(&disk), &profiles), None, "a colour still being typed");
        draft.color = "#3A7".into();
        let id = draft.save(&disk, &disk, &refs(&disk), &profiles).unwrap();
        assert_eq!(disk.spaces(home.id).unwrap().into_iter().find(|s| s.id == id).unwrap().color, "#33aa77");
    }

    #[test]
    fn a_new_profile_name_too_long_is_not_cut_on_save() {
        let disk = Store::open_in_memory().unwrap();
        let home = disk.create_profile("Personal", "uuid", false).unwrap();
        disk.create_space(home.id, "Home", "").unwrap();
        let profiles = disk.profiles().unwrap();
        let mut draft = SpaceDraft::new(&refs(&disk), None, &profiles);
        draft.profile = None;
        draft.profile_name = "x".repeat(MAX_NAME + 1);
        assert_eq!(draft.ready(&refs(&disk), &profiles), None);
        draft.profile_name = "x".repeat(MAX_NAME);
        assert!(draft.ready(&refs(&disk), &profiles).is_some_and(|(_, p)| p == Some("x".repeat(MAX_NAME))));
    }

    #[test]
    fn space_names_are_unique_within_their_profile_only() {
        let spaces = [space(1, 1, "Work", false), space(2, 2, "Home", false), space(1, 9, "Private", true)];
        assert_eq!(space_name(" work ", &spaces, false, Some(1), None), None);
        assert_eq!(space_name("Work", &spaces, false, Some(1), Some(1)), Some("Work".into()));
        assert_eq!(space_name("Work", &spaces, false, Some(2), None), Some("Work".into()));
        assert_eq!(space_name("Work", &spaces, false, None, None), Some("Work".into()));
        assert_eq!(space_name("private", &spaces, false, Some(9), None), Some("private".into()));
        assert_eq!(space_name("private", &spaces, true, Some(9), None), None);
        assert_eq!(space_name("  ", &spaces, false, Some(1), None), None);
    }

    #[test]
    fn a_new_space_takes_the_next_free_name_of_the_current_profile() {
        let spaces = [space(1, 1, "Home", false), space(2, 1, "Space 3", false), space(3, 2, "Home", false), space(4, 9, "Private", true)];
        let profiles =
            Store::open_in_memory().unwrap().create_profile("Personal", "uuid", false).into_iter().map(|p| Profile { id: 1, ..p }).collect::<Vec<_>>();
        let draft = SpaceDraft::new(&spaces, spaces.get(2), &profiles);
        assert_eq!((draft.profile, draft.name.as_str(), draft.profile_color.as_str()), (Some(2), "Space 2", DEFAULT_PROFILE_COLOR));
        let draft = SpaceDraft::new(&spaces, spaces.get(3), &profiles);
        assert_eq!((draft.profile, draft.name.as_str()), (Some(1), "Space 4"));
        assert_eq!(next_space_name(&spaces, Some(3)), "Space 1");
    }

    #[test]
    fn saving_creates_edits_and_creates_with_a_new_profile() {
        let disk = Store::open_in_memory().unwrap();
        let home = disk.create_profile("Personal", "uuid", false).unwrap();
        disk.create_space(home.id, "Home", "").unwrap();
        let profiles = disk.profiles().unwrap();

        let mut draft = SpaceDraft::new(&refs(&disk), None, &profiles);
        draft.color = "blue".into();
        draft.icon = "code".into();
        let id = draft.save(&disk, &disk, &refs(&disk), &profiles).unwrap();
        let made = refs(&disk).into_iter().find(|s| s.space.id == id).unwrap();
        assert_eq!((made.space.name.as_str(), made.space.color.as_str(), made.space.icon.as_str()), ("Space 2", "blue", "code"));

        let mut edit = SpaceDraft::edit(&made);
        edit.name = "Home".into();
        assert!(matches!(edit.save(&disk, &disk, &refs(&disk), &profiles), Err(Unsaved::Invalid)));
        edit.name = "Code".into();
        assert!(matches!(SpaceDraft { editing: Some(999), ..edit.clone() }.save(&disk, &disk, &refs(&disk), &profiles), Err(Unsaved::Invalid)));
        (edit.color, edit.icon) = (String::new(), "star".into());
        edit.schedule.days = 0b011_1110;
        edit.theme = Some(ThemeRef::BuiltIn("high-contrast"));
        edit.save(&disk, &disk, &refs(&disk), &profiles).unwrap();
        let saved = refs(&disk).into_iter().find(|s| s.space.id == id).unwrap();
        assert_eq!(SpaceDraft::edit(&saved).theme, Some(ThemeRef::BuiltIn("high-contrast")));
        edit.theme = Some(ThemeRef::Stored(999));
        edit.save(&disk, &disk, &refs(&disk), &profiles).unwrap();
        let saved = refs(&disk).into_iter().find(|s| s.space.id == id).unwrap();
        assert_eq!(saved.space.theme_id, None, "a theme the space could not show is saved as Default");
        edit.theme = Some(ThemeRef::BuiltIn("high-contrast"));
        edit.save(&disk, &disk, &refs(&disk), &profiles).unwrap();
        edit.theme = None;
        edit.save(&disk, &disk, &refs(&disk), &profiles).unwrap();
        let saved = refs(&disk).into_iter().find(|s| s.space.id == id).unwrap();
        assert_eq!(saved.space.theme_id, None);
        assert_eq!(
            (saved.space.name.as_str(), saved.space.color.as_str(), saved.space.icon.as_str(), saved.space.schedule),
            ("Code", "", "star", Schedule { days: 0b011_1110, start: 9, end: 17 })
        );

        let mut fresh = SpaceDraft::new(&refs(&disk), None, &profiles);
        fresh.profile = None;
        fresh.profile_name = "personal".into();
        assert!(matches!(fresh.save(&disk, &disk, &refs(&disk), &profiles), Err(Unsaved::Invalid)));
        fresh.profile_name = "Work".into();
        fresh.profile_color = "green".into();
        fresh.theme = Some(ThemeRef::BuiltIn("tarn-light"));
        let id = fresh.save(&disk, &disk, &refs(&disk), &profiles).unwrap();
        assert_eq!(refs(&disk).into_iter().find(|s| s.space.id == id).unwrap().space.theme_id.as_deref(), Some("builtin:tarn-light"));
        let work = disk.profiles().unwrap().into_iter().find(|p| p.name == "Work").unwrap();
        assert_eq!(work.color, "green");
        assert_eq!(disk.spaces(work.id).unwrap().iter().map(|s| s.id).collect::<Vec<_>>(), [id]);
        assert_eq!(work.shield_level, shield::ShieldLevel::Standard);
        assert_eq!(disk.setting(&crate::command::engine_key(false, work.id)).unwrap().as_deref(), Some(crate::command::ENGINES[0].name));
        assert_eq!(disk.setting(&crate::shared_key(work.id)).unwrap().as_deref(), Some(""), "a new profile keeps its own website data, as on macOS");

        let profiles = disk.profiles().unwrap();
        let mut both = SpaceDraft { profile: None, profile_name: "Both".into(), name: "Both".into(), ..SpaceDraft::new(&refs(&disk), None, &profiles) };
        (both.level, both.engine, both.share) = (shield::ShieldLevel::Strict, 2, Some(home.id));
        both.save(&disk, &disk, &refs(&disk), &profiles).unwrap();
        let mut both = disk.profiles().unwrap().into_iter().find(|p| p.name == "Both").unwrap();
        assert_eq!(both.shield_level, shield::ShieldLevel::Strict);
        assert_eq!(disk.setting(&crate::command::engine_key(false, both.id)).unwrap().as_deref(), Some(crate::command::ENGINES[2].name));
        crate::share_store(&disk, &mut both);
        assert_eq!(both.data_store_uuid, "uuid", "it uses the website data of the profile picked");
    }

    #[test]
    fn deleting_a_space_names_its_own_sign_ins_only_when_it_keeps_some() {
        let disk = Store::open_in_memory().unwrap();
        let home = disk.create_profile("Personal", "uuid", false).unwrap();
        let mut space = disk.create_space(home.id, "Home", "").unwrap();
        assert_eq!(delete_note(&space), "");
        space.data_store_uuid = Some("own".into());
        assert!(delete_note(&space).contains("own sign-ins"));
    }

    #[test]
    fn a_new_space_starts_with_the_first_space_icon() {
        let disk = Store::open_in_memory().unwrap();
        disk.create_profile("Personal", "uuid", false).unwrap();
        let draft = SpaceDraft::new(&refs(&disk), None, &disk.profiles().unwrap());
        assert_eq!(draft.icon, DEFAULT_SPACE_ICON);
    }
}
