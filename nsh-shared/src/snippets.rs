// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::snippets::{Draft, EXPAND, EXPAND_NOTE, NAME_RULE, NO_MATCH, NOTE, PRIVATE, matching, preview};
use nsh_core::prelude::*;
use store::{Id, Store};

use crate::controls::{
    add_button, confirm, described, editor, editor_actions, empty, field, group, hint, list_row, row_action, section_with, signal_field, switch_row,
};
use crate::icons;
use crate::theme::Theme;

/// What the Snippets pane edits: the current profile's snippets in the disk store.
pub trait Host: Copy + 'static {
    /// The current profile, or none in a private space.
    fn profile(self) -> Option<Id>;
    fn with_store<R>(self, f: impl FnOnce(&Store) -> R) -> R;
    /// The profile's snippets changed; shells reload what their fields expand.
    fn changed(self);
    fn warn(self, text: String);
}

/// The Snippets page of the Library: the current profile's snippets, each with its name and first line, and
/// a form to add or edit one.
pub fn pane<H: Host>(host: H) -> AnyElement {
    let rev = signal(0u64);
    let query = signal(String::new());
    let draft: Signal<Option<Draft>> = signal(None);
    let error: Signal<Option<String>> = signal(None);
    let editing = computed(move || draft.with(Option::is_some));
    let heading =
        computed(move || draft.with(|d| d.as_ref().map(|d| d.was.as_ref().map_or_else(|| "New Snippet".to_owned(), |(_, name)| format!("Edit ;{name}")))));
    let edit = move |next: Option<Draft>| {
        error.set(None);
        draft.set(next);
    };
    let add = move || add_button("Add Snippet", move || edit(Some(Draft::default())));
    dynamic(move || {
        rev.get();
        let Some(profile) = host.profile() else {
            return Some(view().gap_2().child(section_with("Your snippets", NOTE)).child(group().child(empty(icons::LOCK, PRIVATE, None))));
        };
        let list = host.with_store(|s| s.snippets(profile).unwrap_or_default());
        let has_snippets = !list.is_empty();
        let expands = host.with_store(|s| EXPAND.on(s));
        let toggle = move || {
            if !host.with_store(|s| EXPAND.set(s, !expands)) {
                host.warn(browser_core::prefs::not_saved(EXPAND.key));
            }
            host.changed();
            rev.update(|r| *r += 1);
        };
        let rows = dynamic(move || {
            if list.is_empty() {
                return Some(group().child(empty(icons::FILE_TEXT, "No snippets yet.", (!editing.get()).then(add))));
            }
            let shown = matching(&query.get(), &list);
            if shown.is_empty() {
                return Some(group().child(empty(icons::SEARCH, NO_MATCH, None)));
            }
            Some(group().children(shown.into_iter().enumerate().map(|(ix, s)| {
                let (id, name, body) = (s.id, s.name.clone(), s.body.clone());
                let open = Draft { was: Some((id, name.clone())), name: name.clone(), body: body.clone() };
                let gone = name.clone();
                list_row(ix, format!(";{name}"), preview(&body))
                    .child(row_action(icons::PENCIL, format!("Edit {name}"), move || edit(Some(open.clone()))))
                    .child(row_action(icons::TRASH, format!("Delete {name}"), move || {
                        confirm(format!("Delete ;{gone}?"), "The snippet is removed from this profile.", "Delete", move || {
                            host.with_store(|s| s.delete_snippet(profile, id).ok());
                            host.changed();
                            rev.update(|r| *r += 1);
                        })
                    }))
                    .into_element()
            })))
        });
        let editor = dynamic(move || {
            let title = heading.get()?;
            let save = move || {
                let Some(d) = draft.get_untracked() else { return };
                let existing = host.with_store(|s| s.snippets(profile).unwrap_or_default());
                match host.with_store(|s| d.save(s, profile, &existing)) {
                    Ok(()) => {
                        edit(None);
                        host.changed();
                        rev.update(|r| *r += 1);
                    }
                    Err(message) => error.set(Some(message)),
                }
            };
            let set = move |f: &dyn Fn(&mut Draft)| draft.update(|d| d.iter_mut().for_each(f));
            Some(
                editor(title)
                    .child(
                        field("Name", move || draft.with(|d| d.as_ref().map(|d| d.name.clone()).unwrap_or_default()), move |v| set(&|d| d.name = v.to_owned()))
                            .auto_focus(true)
                            .auto_capitalize(AutoCapitalize::None)
                            .auto_correct(false),
                    )
                    .child(hint(NAME_RULE))
                    .child(
                        field("Text", move || draft.with(|d| d.as_ref().map(|d| d.body.clone()).unwrap_or_default()), move |v| set(&|d| d.body = v.to_owned()))
                            .multiline(true)
                            .min_h(px(88.)),
                    )
                    .child(dynamic(move || error.get().map(|e| hint(e).text_color(Theme::accent_text))))
                    .child(editor_actions(save, move || edit(None))),
            )
        });
        Some(
            view()
                .gap_2()
                .child(group().child(described(switch_row("Expand ;name in the address bar", move || expands, toggle), EXPAND_NOTE)))
                .child(section_with("Your snippets", NOTE))
                .when(has_snippets, |v| v.child(signal_field("Search snippets", query)))
                .child(rows)
                .child(dynamic(move || (has_snippets && !editing.get()).then(|| view().flex_row().child(add()))))
                .child(editor),
        )
    })
    .into_element()
}
