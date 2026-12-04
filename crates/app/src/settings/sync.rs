// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::PathBuf;

use browser_core::sync;
use gpui::{AnyElement, AppContext, Context, Entity, Focusable, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window, div};
use ui::controls::{button, empty_state, field, group, leading_icon, note, row, section, tab_stop, text_block};
use ui::icon::Icon;
use ui::text::bounded_title;
use ui::text_input::TextInput;

use super::{SettingsWindow, Snapshot, label, value, warning};

pub(super) struct Pane {
    passphrase: Entity<TextInput>,
    confirmation: Entity<TextInput>,
    folder: Option<PathBuf>,
    message: Option<String>,
}

impl Pane {
    pub(super) fn new(cx: &mut Context<SettingsWindow>) -> Pane {
        Pane {
            passphrase: cx.new(|cx| TextInput::new("Passphrase", cx).masked()),
            confirmation: cx.new(|cx| TextInput::new("Passphrase again, for a new sync set", cx).masked()),
            folder: None,
            message: None,
        }
    }
}

impl SettingsWindow {
    fn choose_sync_folder(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some("Sync Here".into()) });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            this.update(cx, |this, cx| {
                this.sync.folder = paths.into_iter().next();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn start_sync(&mut self, profile: store::Id, join: bool, cx: &mut Context<Self>) {
        if cx.global::<crate::sync::State>().running {
            return;
        }
        let Some(folder) = self.sync.folder.clone() else {
            self.sync.message = Some("Choose a folder first.".to_owned());
            return cx.notify();
        };
        let passphrase = self.sync.passphrase.read(cx).text().to_owned();
        let confirmation = self.sync.confirmation.read(cx).text().to_owned();
        let problem =
            if join { passphrase.is_empty().then_some("Type the sync set's passphrase.") } else { sync::passphrase_problem(&passphrase, &confirmation) };
        if let Some(problem) = problem {
            self.sync.message = Some(problem.to_owned());
            return cx.notify();
        }
        self.sync.passphrase.update(cx, |t, cx| t.set_text("", cx));
        self.sync.confirmation.update(cx, |t, cx| t.set_text("", cx));
        self.sync.message = None;
        let this = cx.entity().downgrade();
        crate::sync::turn_on(profile, folder, passphrase, join, cx, move |error, cx| {
            this.update(cx, |this, cx| {
                this.sync.message = error;
                cx.notify();
            })
            .ok();
        });
        cx.notify();
    }

    fn stop_sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let detail = "Everything synced so far stays on this computer, and the key is deleted from it. Other devices keep syncing with each other.";
        self.ask("Turn off sync?", Some(detail), &["Turn Off"], window, cx, |this, _, cx| {
            this.sync.message = crate::sync::turn_off(cx);
            this.sync.folder = None;
            cx.notify();
        });
    }

    pub(super) fn sync_pane(&mut self, s: &Snapshot, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let core = crate::shared::core(cx);
        let state = cx.global::<crate::sync::State>();
        let (busy, error) = (state.running, state.error.clone());
        let about = div().child(note(sync::ABOUT)).child(note(sync::NEVER));
        let page = div().pt_6();
        if let Some(config) = sync::config(&core.disk) {
            let name = s.profiles.iter().find(|p| p.id == config.profile).map_or_else(String::new, |p| bounded_title(&p.name));
            let status = if busy { "Syncing…".to_owned() } else { sync::status_line(&core.disk, browser_core::now()) };
            return page
                .child(section("Sync"))
                .child(
                    group()
                        .child(row(true).child(leading_icon(Icon::Person)).child(label("Profile")).child(value(name)))
                        .child(row(false).child(leading_icon(Icon::Folder)).child(label(config.folder)))
                        .child(
                            row(false)
                                .child(leading_icon(Icon::Reload))
                                .child(label(status))
                                .child(
                                    tab_stop(ui::controls::progress_button("sync-now", "Sync Now", false, busy, error.is_none()))
                                        .on_click(cx.listener(|_, _, _, cx| crate::sync::run(cx))),
                                )
                                .child(tab_stop(button("sync-off", "Turn Off", false)).on_click(cx.listener(|this, _, window, cx| this.stop_sync(window, cx)))),
                        ),
                )
                .children(error.or(self.sync.message.clone()).map(warning))
                .child(about)
                .into_any_element();
        }
        let Some(profile) = s.profile.as_ref().filter(|p| !s.private && !s.burner && !p.is_private) else {
            return page.child(empty_state(Icon::Lock, "A private space does not sync. Open Settings from a space of the profile to sync.")).into_any_element();
        };
        let id = profile.id;
        let home = std::env::home_dir().unwrap_or_default();
        let suggestions = sync::suggested_folders(&home).into_iter().enumerate().map(|(ix, (name, path))| {
            tab_stop(button(("sync-suggested", ix), name, false)).on_click(cx.listener(move |this, _, _, cx| {
                this.sync.folder = Some(path.clone());
                cx.notify();
            }))
        });
        let folder = self.sync.folder.as_ref().map_or_else(|| "No folder chosen".to_owned(), |p| p.display().to_string());
        let focused = |input: &Entity<TextInput>| input.focus_handle(cx).is_focused(window);
        page.child(section(format!("Sync {}", bounded_title(&profile.name))))
            .child(
                group()
                    .child(
                        row(true).child(leading_icon(Icon::Folder)).child(label(folder)).children(suggestions).child(
                            tab_stop(button("sync-folder", "Choose Folder…", false)).on_click(cx.listener(|this, _, _, cx| this.choose_sync_folder(cx))),
                        ),
                    )
                    .child(
                        row(false)
                            .child(leading_icon(Icon::KeyRound))
                            .child(div().flex_1().child(field(focused(&self.sync.passphrase)).py_0p5().child(self.sync.passphrase.clone()))),
                    )
                    .child(
                        row(false)
                            .child(leading_icon(Icon::KeyRound))
                            .child(div().flex_1().child(field(focused(&self.sync.confirmation)).py_0p5().child(self.sync.confirmation.clone()))),
                    )
                    .child(
                        row(false)
                            .child(div().flex_1().child(text_block(
                                if busy { "Making the key…" } else { "Start a new sync set, or join one" },
                                "Join a set another device made in this folder with its passphrase. Each device needs a moment to make the key.",
                            )))
                            .child(tab_stop(button("sync-join", "Join", false)).on_click(cx.listener(move |this, _, _, cx| this.start_sync(id, true, cx))))
                            .child(tab_stop(button("sync-new", "Start New", true)).on_click(cx.listener(move |this, _, _, cx| this.start_sync(id, false, cx)))),
                    ),
            )
            .children(self.sync.message.clone().or(error).map(warning))
            .child(about)
            .into_any_element()
    }
}
