// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Settings › Profiles: every profile with what changes or deletes it, and the shown one's data.

use store::Profile;

use super::*;

const DELETE_NOTE: &str =
    "Delete removes a profile with its spaces, tabs, history and website data. Website data another profile shares stays for that profile.";

pub fn blocks(s: &State, dark: bool, p: &Palette) -> Vec<El> {
    let saved = s.core.disk.profiles().unwrap_or_default();
    let shown = |of: &Profile| s.model.spaces.iter().any(|sp| sp.private && sp.space.profile_id == of.id);
    let private = s.core.store(true).profiles().unwrap_or_default().into_iter().filter(shown);
    let deletable = saved.len() > 1;
    let new = action_button("new-profile", "New Profile…", p, |s, tx| browsing::in_front(s, Command::NewProfile, tx));
    vec![
        row().w_full().center_y().child(heading("Profiles", p)).child(spacer()).child(new),
        group(saved.iter().chain(private.collect::<Vec<_>>().iter()).map(|of| line(s, of, deletable, dark, p)).collect(), p),
        note("deleting a profile", DELETE_NOTE, p),
        heading("This profile", p),
        group(browsing::profile(p), p),
        heading("Sites", p),
        browsing::sites(s, p),
    ]
}

fn line(s: &State, of: &Profile, deletable: bool, dark: bool, p: &Palette) -> El {
    let (id, private) = (of.id, of.is_private);
    let name = browser_core::text::bounded_title(&of.name);
    let tags: Vec<&str> = [(s.model.profile() == Some((private, id)), "This window"), (private, "Private, not saved"), (of.is_dev, "Developer")]
        .into_iter()
        .filter_map(|(on, tag)| on.then_some(tag))
        .collect();
    let tags = tags.join(" · ");
    let mark =
        if private { glyph("eye-off", 14.0, p.ink_muted) } else { el().size(12.0, 12.0).radius(6.0).fill(crate::spaces::shade(&of.color, &of.name, dark)) };
    let mut words = col().grow(1.0).shrink().min_w(0.0).gap(space::S1).child(text(name.clone()).font(TITLE).color(p.ink).truncate());
    if !tags.is_empty() {
        words = words.child(text(tags.clone()).font(type_::LABEL).color(p.ink_faint));
    }
    let act = |key: &str, label, c: Command| {
        action_button(format!("{key}-profile-{id}"), label, p, move |s, tx| browsing::ask_front(s, tx, move |s, _| s.on_profile(c, id)))
            .label(format!("{label} {name}"))
    };
    let mut r = row().key(format!("profile-{private}-{id}")).w_full().min_h(ROW_H).py(space::S3).gap(space::S4).center_y();
    r = r.child(el().size(16.0, 16.0).center().child(mark)).child(words);
    r = r.child(text(of.shield_level.label()).font(type_::LABEL).color(p.ink_faint));
    if !private {
        r = r.child(act("edit", "Edit…", Command::EditProfile));
        if deletable {
            r = r.child(act("delete", "Delete…", Command::DeleteProfile));
        }
    }
    find::note_row(&name, &tags, r, p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;

    fn page(s: State) -> rune::Runtime<State> {
        let mut rt = rune::Runtime::new(s, crate::settings::view, (900.0, 1600.0), rune::Env::new(true, 1.0));
        settle(&mut rt);
        rt
    }

    fn settle(rt: &mut rune::Runtime<State>) {
        rt.invalidate();
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
        }
    }

    #[test]
    fn every_profile_is_listed_and_one_not_shown_is_edited_and_deleted_by_its_name() {
        let mut s = fresh();
        let first = s.model.profile().unwrap().1;
        s.section = Section::Profiles;
        let mut rt = page(s);
        assert!(rt.find(&format!("edit-profile-{first}")).is_some());
        assert!(rt.find(&format!("delete-profile-{first}")).is_none(), "the only profile stays");
        rt.state.developer_profile();
        rt.state.private_space();
        let private = rt.state.model.profile().unwrap().1;
        settle(&mut rt);
        assert!(rt.find(&format!("profile-true-{private}")).is_some() && rt.find(&format!("edit-profile-{private}")).is_none() || private == first);
        rt.click(&format!("delete-profile-{first}"));
        settle(&mut rt);
        assert_eq!(rt.state.asked.len(), 1, "asked in the browser window");

        let s = &mut rt.state;
        s.on_profile(Command::EditProfile, first);
        assert_eq!(s.editor.as_ref().and_then(|e| e.draft.profile), Some(first));
        s.close_overlays();
        let name = s.core.disk.profile(first).unwrap().name;
        s.on_profile(Command::DeleteProfile, first);
        assert!(s.core.disk.profile(first).is_ok(), "nothing goes before its name is typed");
        s.submit_prompt(&name);
        assert!(s.core.disk.profile(first).is_err() && s.core.disk.profiles().unwrap().len() == 1);
    }
}
