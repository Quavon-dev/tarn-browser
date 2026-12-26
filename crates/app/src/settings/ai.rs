// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::ai_features::AiFeature;
use browser_core::assistant::commands::BUILT_IN;
use std::collections::HashMap;

use browser_core::assistant::settings::{self as ai_settings, Provider};
use gpui::{
    AnyElement, AppContext, Context, Entity, Focusable, IntoElement, ParentElement, PromptLevel, StatefulInteractiveElement, Styled, Subscription, Window, div,
    px,
};
use shield::ShieldLevel;
use store::{AiCommand, Id};
use ui::controls::{
    button, empty_state, field, group, icon_text_button, last_row, leading_icon, note, row, row_action, section, segment, segmented, switch_row, tab_stop,
    text_block, text_lines, wide_row,
};
use ui::icon::Icon;
use ui::text::bounded_title;
use ui::text_input::{TextInput, TextInputEvent};
use ui::theme::{TEXT_SMALL, Theme};

use crate::prefs::Pref;

use super::{FoldRow, SettingsPane, SettingsWindow, Snapshot, editor_actions, editor_row, label, value, warning};
use browser_core::settings_layout::Fold;

pub(super) struct Pane {
    token: Entity<TextInput>,
    model: Entity<TextInput>,
    cli: Entity<TextInput>,
    /// Whether the secret store holds each API's key, by account; missing until a background read answers.
    connected: HashMap<&'static str, bool>,
    /// The API whose key field is on screen: Connect stores the typed key under its account only.
    shown_api: Option<Provider>,
    message: Option<String>,
    command_name: Entity<TextInput>,
    command_template: Entity<TextInput>,
    editing: Option<Id>,
    /// The profile the command being edited belongs to.
    editing_in: Option<Id>,
    /// The editor for a new command is open.
    adding: bool,
    command_error: Option<String>,
    chats_error: Option<String>,
    _subscriptions: [Subscription; 5],
}

fn placeholders() -> String {
    format!(
        "In a command's text, {{page}} stands for the page, {{selection}} for the selected text and {{question}} for what you type after it. A selection's menu lists the first {} commands.",
        engine::view_policy::MAX_MENU_COMMANDS
    )
}

impl Pane {
    pub(super) fn new(cx: &mut Context<SettingsWindow>) -> Pane {
        let token = cx.new(|cx| TextInput::new("API key", cx).tab_stop().masked());
        let model = cx.new(|cx| TextInput::new(ai_settings::DEFAULT_OLLAMA_MODEL, cx).tab_stop());
        let cli = cx.new(|cx| {
            TextInput::new(
                if cfg!(windows) { r"Full path, such as C:\Users\you\.local\bin\claude.exe" } else { "Full path, such as /opt/homebrew/bin/claude" },
                cx,
            )
            .tab_stop()
        });
        let command_name = cx.new(|cx| TextInput::new("Name", cx).tab_stop());
        let command_template = cx.new(|cx| TextInput::new("Rewrite {selection} as a haiku. {question}", cx).tab_stop());
        let submit = |this: &mut SettingsWindow, _: Entity<TextInput>, event: &TextInputEvent, cx: &mut Context<SettingsWindow>| match event {
            TextInputEvent::Submit => this.save_command(cx),
            TextInputEvent::Cancel => {
                this.clear_command_editor(cx);
                cx.notify();
            }
            _ => {}
        };
        let subscriptions = [
            cx.subscribe(&token, |this: &mut SettingsWindow, _, event, cx| {
                if matches!(event, TextInputEvent::Submit) {
                    this.connect(cx);
                }
            }),
            cx.subscribe(&model, |this: &mut SettingsWindow, _, event, cx| {
                if matches!(event, TextInputEvent::Submit) {
                    this.save_model(cx);
                }
            }),
            cx.subscribe(&cli, |this: &mut SettingsWindow, _, event, cx| {
                if matches!(event, TextInputEvent::Submit) {
                    let cli = this.browser.upgrade().map(|b| ai_settings::provider(&b.read(cx).core.disk));
                    if let Some(cli) = cli {
                        this.save_cli(cli, cx);
                    }
                }
            }),
            cx.subscribe(&command_name, submit),
            cx.subscribe(&command_template, submit),
        ];
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async {
                    Provider::ALL
                        .iter()
                        .filter_map(|p| p.key_account())
                        .map(|account| (account, ai::secrets::load_token(&ai::secrets::Keyring, account).ok().flatten().is_some()))
                        .collect::<Vec<_>>()
                })
                .await;
            this.update(cx, |this, cx| {
                for (account, found) in found {
                    this.ai.connected.entry(account).or_insert(found);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        Pane {
            token,
            model,
            cli,
            connected: HashMap::new(),
            shown_api: None,
            message: None,
            command_name,
            command_template,
            editing: None,
            editing_in: None,
            adding: false,
            command_error: None,
            chats_error: None,
            _subscriptions: subscriptions,
        }
    }
}

impl SettingsWindow {
    /// Stores the key in the platform's secret store only, never in settings, the database or a log.
    fn connect(&mut self, cx: &mut Context<Self>) {
        let key = self.ai.token.read(cx).text().trim().to_owned();
        let Some(account) = self.ai.shown_api.and_then(Provider::key_account).filter(|_| !key.is_empty()) else {
            return;
        };
        self.ai.token.update(cx, |t, cx| t.set_text("", cx));
        let token = ai::ApiToken::new(key);
        cx.spawn(async move |this, cx| {
            let stored = cx.background_spawn(async move { ai::secrets::store_token(&ai::secrets::Keyring, account, &token).map_err(|e| e.to_string()) }).await;
            this.update(cx, |this, cx| {
                this.ai.message = stored.as_ref().err().map(|e| format!("Could not store the key: {e}."));
                this.ai.connected.insert(account, stored.is_ok());
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn disconnect(&mut self, cx: &mut Context<Self>) {
        let Some(account) = self.ai.shown_api.and_then(Provider::key_account) else { return };
        let deleted = ai::secrets::delete_token(&ai::secrets::Keyring, account);
        self.ai.message = deleted.as_ref().err().map(|e| format!("Could not delete the key: {e}."));
        self.ai.connected.insert(account, deleted.is_err());
        cx.notify();
    }

    fn save_model(&mut self, cx: &mut Context<Self>) {
        let model = self.ai.model.read(cx).text().trim().to_owned();
        let mut saved = false;
        self.with_browser(cx, |b, _, _| saved = ai_settings::set_ollama_model(&b.core.disk, &model));
        self.ai.message = (!saved).then(|| "Model names use letters, digits and . _ - : / only, at most 128 characters.".to_owned());
        cx.notify();
    }

    fn save_cli(&mut self, cli: Provider, cx: &mut Context<Self>) {
        let path = self.ai.cli.read(cx).text().trim().to_owned();
        let mut saved = false;
        self.with_browser(cx, |b, _, _| saved = ai_settings::set_cli_path(&b.core.disk, cli, &path));
        if saved {
            self.ai.cli.update(cx, |t, cx| t.set_text("", cx));
        }
        self.ai.message = (!saved).then(|| ai_settings::BAD_CLI_PATH.to_owned());
        cx.notify();
    }

    /// Off at once; on only after both questions (`AGENTS.md` hard rule 7).
    fn toggle_all_access(&mut self, cli: Provider, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !on {
            self.with_browser(cx, |b, _, cx| {
                ai_settings::set_all_access(&b.core.disk, None);
                cx.notify();
            });
            return cx.notify();
        }
        let (title, detail) = ai_settings::all_access_first(cli);
        let first = crate::dialog::ask(PromptLevel::Critical, &title, Some(&detail), &["Cancel", "Continue"], window, cx);
        cx.spawn_in(window, async move |this, cx| {
            if first.await != Ok(1) {
                return;
            }
            let (title, detail) = ai_settings::ALL_ACCESS_SECOND;
            let Ok(second) = this
                .update_in(cx, |_, window, cx| crate::dialog::ask(PromptLevel::Critical, title, Some(detail), &["Cancel", "Turn On All Access"], window, cx))
            else {
                return;
            };
            if second.await == Ok(1) {
                this.update(cx, |this, cx| {
                    this.with_browser(cx, |b, _, cx| {
                        ai_settings::set_all_access(&b.core.disk, Some(cli));
                        cx.notify();
                    });
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    fn save_command(&mut self, cx: &mut Context<Self>) {
        let Some(profile) = super::saved_profile(&self.browser, cx) else { return };
        if self.ai.editing_in.is_some_and(|p| p != profile) {
            self.ai.command_error = Some("This command belongs to another profile. Open Settings from one of its spaces to save it.".to_owned());
            return cx.notify();
        }
        let pane = &self.ai;
        let (name, template) = (pane.command_name.read(cx).text().trim().to_owned(), pane.command_template.read(cx).text().to_owned());
        let core = crate::shared::core(cx);
        let customs = core.disk.ai_commands(profile).unwrap_or_default();
        if let Err(problem) = browser_core::assistant::commands::check(&name, &template, &customs, pane.editing) {
            self.ai.command_error = Some(problem);
            return cx.notify();
        }
        let saved = match pane.editing {
            Some(id) => core.disk.update_ai_command(profile, id, &name, &template),
            None => core.disk.create_ai_command(profile, &name, &template).map(drop),
        };
        match saved {
            Ok(()) => {
                self.clear_command_editor(cx);
                commands_changed(cx);
            }
            Err(e) => self.ai.command_error = Some(e.to_string()),
        }
        cx.notify();
    }

    fn clear_command_editor(&mut self, cx: &mut Context<Self>) {
        self.ai.editing = None;
        self.ai.editing_in = None;
        self.ai.adding = false;
        self.ai.command_error = None;
        self.ai.command_name.update(cx, |i, cx| i.set_text("", cx));
        self.ai.command_template.update(cx, |i, cx| i.set_text("", cx));
    }

    fn edit_command(&mut self, command: AiCommand, window: &mut Window, cx: &mut Context<Self>) {
        self.ai.command_name.update(cx, |i, cx| i.set_text(command.name.clone(), cx));
        self.ai.command_template.update(cx, |i, cx| i.set_text(command.template.clone(), cx));
        window.focus(&self.ai.command_template.focus_handle(cx));
        self.ai.editing = Some(command.id);
        self.ai.editing_in = Some(command.profile_id);
        self.ai.command_error = None;
        cx.notify();
    }

    fn delete_command(&mut self, profile: Id, id: Id, cx: &mut Context<Self>) {
        if crate::shared::core(cx).disk.delete_ai_command(profile, id).is_ok() {
            if self.ai.editing == Some(id) {
                self.clear_command_editor(cx);
            }
            commands_changed(cx);
        }
        cx.notify();
    }

    fn delete_chats(&mut self, profile: Id, window: &mut Window, cx: &mut Context<Self>) {
        let detail = "Every chat saved for this profile is deleted from this computer. This cannot be undone.";
        self.ask("Delete all chats?", Some(detail), &["Delete All Chats"], window, cx, move |this, _, cx| {
            match crate::shared::core(cx).disk.delete_chats(profile) {
                Ok(()) => {
                    this.ai.chats_error = None;
                    crate::shared::each(cx, |b, _, cx| b.forget_chats(profile, cx));
                }
                Err(e) => this.ai.chats_error = Some(format!("Could not delete the chats: {e}.")),
            }
            cx.notify();
        });
    }

    fn add_command(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_command_editor(cx);
        self.ai.adding = true;
        window.focus(&self.ai.command_name.focus_handle(cx));
        cx.notify();
    }

    fn commands(&self, s: &Snapshot, profile: Id, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let tag = || div().flex_none().text_size(px(TEXT_SMALL)).text_color(Theme::muted()).child("Built in");
        let built_in = BUILT_IN.iter().enumerate().map(|(ix, (name, template))| row(ix == 0).child(text_lines(*name, *template)).child(tag()));
        let custom = s.ai_commands.iter().enumerate().map(|(ix, command)| {
            let (id, edit) = (command.id, command.clone());
            let question = format!("Delete {}?", command.name);
            row(false)
                .child(text_lines(command.name.clone(), command.template.clone()))
                .child(
                    row_action(("command-edit", ix), Icon::Pencil, "Edit")
                        .on_click(cx.listener(move |this, _, window, cx| this.edit_command(edit.clone(), window, cx))),
                )
                .child(row_action(("command-delete", ix), Icon::Trash, "Delete\u{2026}").on_click(cx.listener(move |this, _, window, cx| {
                    this.ask(&question, Some("The command is removed from this profile."), &["Delete"], window, cx, move |this, _, cx| {
                        this.delete_command(profile, id, cx)
                    });
                })))
        });
        let pane = &self.ai;
        let editing = pane.editing.is_some();
        let open = editing || pane.adding;
        let add = (!open)
            .then(|| icon_text_button("command-add", Icon::Plus, "Add Command").on_click(cx.listener(|this, _, window, cx| this.add_command(window, cx))));
        let page = div().child(div().flex().justify_end().pt_2().children(add)).child(group().children(built_in).children(custom));
        if !open {
            return page;
        }
        let focused = |input: &Entity<TextInput>| input.focus_handle(cx).is_focused(window);
        let actions = editor_actions(
            "command-editor",
            editing,
            Box::new(cx.listener(|this, _, _, cx| {
                this.clear_command_editor(cx);
                cx.notify();
            })),
            Box::new(cx.listener(|this, _, _, cx| this.save_command(cx))),
        );
        page.child(section(if editing { "Edit command" } else { "New command" }))
            .child(group().child(editor_row(true, "Name", &pane.command_name, focused(&pane.command_name))).child(editor_row(
                false,
                "Text",
                &pane.command_template,
                focused(&pane.command_template),
            )))
            .child(note(placeholders()))
            .children(pane.command_error.clone().map(warning))
            .child(actions)
    }

    pub(super) fn ai(&mut self, s: &Snapshot, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let profile = s.profile.as_ref().filter(|_| !s.private && !s.burner);
        let chats = profile.map(|p| p.id);
        let commands = profile.filter(|p| p.ai_enabled && p.shield_level != ShieldLevel::Lockdown).map(|p| p.id);
        let commands = commands.map(|id| {
            let open = !self.folded(Fold::Commands);
            FoldRow::Fold(Fold::Commands, Icon::Command, None, open.then(|| self.commands(s, id, window, cx).into_any_element()))
        });
        let chats = chats.map(|id| {
            let open = !self.folded(Fold::Chats);
            FoldRow::Fold(Fold::Chats, Icon::History, Some(chat_count(s.chats)), open.then(|| self.chats(s, id, cx).into_any_element()))
        });
        let agent_open = !self.folded(Fold::AgentControl);
        let agent = FoldRow::Fold(Fold::AgentControl, Icon::Code, None, agent_open.then(|| self.agent_control(s, cx).into_any_element()));
        div()
            .child(self.full_access(s, cx))
            .child(self.ai_features(s, window, cx))
            .child(section("More"))
            .child(self.folds(SettingsPane::Ai, commands.into_iter().chain(chats).chain([agent]).collect(), cx))
            .into_any_element()
    }

    /// One switch for every AI feature this window can turn on; the questions Tarn asks stay.
    fn full_access(&self, s: &Snapshot, cx: &mut Context<Self>) -> gpui::Div {
        let assistant = s.profile.as_ref().filter(|p| !s.private && !s.burner && p.shield_level != ShieldLevel::Lockdown).map(|p| (p.id, p.ai_enabled));
        let full = s.prefs.get(Pref::AgentControl) && assistant.is_none_or(|(_, ai)| ai);
        let full_row = last_row(switch_row(
            "ai-full-access",
            true,
            div()
                .flex_1()
                .flex_basis(px(0.))
                .min_w_0()
                .flex()
                .items_center()
                .gap_3()
                .child(leading_icon(Icon::Sparkles))
                .child(text_block(browser_core::agent::FULL_ACCESS, browser_core::agent::DETAIL_FULL_ACCESS)),
            full,
        ))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.with_browser(cx, |b, _, cx| {
                if let Some((id, _)) = assistant {
                    b.set_profile_ai(id, !full, cx);
                }
                b.set_pref(Pref::AgentControl, !full, cx);
            })
        }));
        div().child(section("AI")).child(group().child(full_row))
    }

    fn ai_features(&mut self, s: &Snapshot, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(profile) = s.profile.clone() else {
            return div().pt_6().child(empty_state(Icon::Person, "No profile is open.")).into_any_element();
        };
        if s.private || s.burner {
            return div().pt_6().child(empty_state(Icon::Lock, browser_core::assistant::NOT_HERE)).into_any_element();
        }
        if profile.shield_level == ShieldLevel::Lockdown {
            return div().pt_6().child(empty_state(Icon::Lock, browser_core::assistant::NOT_HERE)).into_any_element();
        }
        let provider = s.ai_provider;
        let on = profile.ai_enabled;
        let id = profile.id;
        let mut page =
            div()
                .child(section("Assistant"))
                .child(
                    group().child(
                        last_row(switch_row(
                            "ai-enabled",
                            true,
                            div().flex_1().flex_basis(px(0.)).min_w_0().flex().items_center().gap_3().child(leading_icon(Icon::Sparkles)).child(text_block(
                                format!("Assistant for {}", bounded_title(&profile.name)),
                                "Each profile has its own switch; it starts off.",
                            )),
                            on,
                        ))
                        .on_click(cx.listener(move |this, _, _, cx| this.with_browser(cx, |b, _, cx| b.set_profile_ai(id, !on, cx)))),
                    ),
                )
                .child(note(browser_core::assistant::SENT));
        if !on {
            return page.into_any_element();
        }
        let features = AiFeature::ALL.into_iter().zip(s.ai_features).filter(|(f, _)| !f.needs_calendar()).enumerate().map(|(ix, (feature, on))| {
            let row = switch_row(
                ("ai-feature", ix),
                ix == 0,
                div()
                    .flex_1()
                    .flex_basis(px(0.))
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(leading_icon(Icon::Sparkles))
                    .child(text_block(feature.label(), feature.detail())),
                on,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.with_browser(cx, |b, _, cx| {
                    feature.set(&b.core.disk, id, !on);
                    cx.notify();
                    crate::shared::others(cx, |_, _, cx| cx.notify());
                });
                cx.notify();
            }));
            if feature == AiFeature::Browse { last_row(row) } else { row }
        });
        page = page.child(section("Features")).child(group().children(features));
        let providers = wide_row(
            true,
            text_block("Where questions go", "Only after you press Send."),
            segmented("ai-provider").children(Provider::offered().filter(|p| !p.is_cli() || ai::Cli::available() || *p == provider).enumerate().map(
                |(ix, choice)| {
                    tab_stop(segment(("ai-provider", ix), choice.name(), provider == choice)).on_click(cx.listener(move |this, _, _, cx| {
                        this.with_browser(cx, |b, _, _| {
                            ai_settings::set_provider(&b.core.disk, choice);
                        });
                        this.ai.cli.update(cx, |t, cx| t.set_text("", cx));
                        cx.notify();
                    }))
                },
            )),
        );
        page = page.child(section("Provider"));
        page = match provider {
            api @ (Provider::ClaudeApi | Provider::OpenAiApi) => {
                if self.ai.shown_api != Some(api) {
                    self.ai.shown_api = Some(api);
                    self.ai.token.update(cx, |t, cx| t.set_text("", cx));
                }
                let connected = api.key_account().and_then(|a| self.ai.connected.get(a)).copied().unwrap_or(false);
                let account = if connected {
                    row(false)
                        .child(leading_icon(Icon::KeyRound))
                        .child(label(format!("{} key", api.name())))
                        .child(value("Connected"))
                        .child(tab_stop(button("ai-disconnect", "Disconnect", false)).on_click(cx.listener(|this, _, _, cx| this.disconnect(cx))))
                } else {
                    let focused = self.ai.token.focus_handle(cx).is_focused(window);
                    row(false)
                        .child(leading_icon(Icon::KeyRound))
                        .child(div().flex_1().child(field(focused).py_0p5().child(self.ai.token.clone())))
                        .child(tab_stop(button("ai-connect", "Connect", true)).on_click(cx.listener(|this, _, _, cx| this.connect(cx))))
                };
                let models = self.models(api, s, "Used for the questions you send.", cx);
                let kept = if cfg!(windows) { "Windows Credential Manager" } else { "the Keychain" };
                page.child(group().child(providers).child(account).child(models)).child(note(format!(
                    "The key is kept in {kept}, never in Tarn's settings or database. {} Disconnect deletes the key.",
                    api.api_about().unwrap_or_default()
                )))
            }
            cli @ (Provider::ClaudeCli | Provider::CodexCli) => {
                let focused = self.ai.cli.focus_handle(cx).is_focused(window);
                let path = row(false)
                    .child(leading_icon(Icon::Code))
                    .child(div().flex_1().child(field(focused).py_0p5().child(self.ai.cli.clone())))
                    .child(tab_stop(button("ai-cli", "Save", false)).on_click(cx.listener(move |this, _, _, cx| this.save_cli(cli, cx))));
                let all_access = s.all_access;
                let access = last_row(switch_row(
                    "ai-all-access",
                    false,
                    div().flex_1().min_w_0().child(text_block(ai_settings::ALL_ACCESS_TITLE, ai_settings::ALL_ACCESS_DETAIL)),
                    all_access,
                ))
                .on_click(cx.listener(move |this, _, window, cx| this.toggle_all_access(cli, !all_access, window, cx)));
                let mut cli_group = group().child(providers).child(path);
                if cli == Provider::ClaudeCli {
                    cli_group = cli_group.child(self.models(cli, s, "Passed to the CLI with --model.", cx));
                }
                let using = match &s.cli_path {
                    Some(path) => format!("Using {path}. "),
                    None if cfg!(windows) => "No CLI chosen yet: enter the full path of its .exe, as `where claude` or `where codex` prints it. ".to_owned(),
                    None => "No CLI chosen yet: enter its full path, as `which claude` or `which codex` prints it. ".to_owned(),
                };
                page.children((!ai::Cli::available()).then(|| warning(ai::cli::NO_HELPER)))
                    .children(all_access.then(|| warning(ai_settings::cli_about(cli, true))))
                    .child(cli_group.children(s.cli_path.is_some().then_some(access)))
                    .child(note(format!("{using}{}", if all_access { "" } else { ai_settings::cli_about(cli, false) }).trim_end().to_owned()))
            }
            Provider::Ollama => {
                let focused = self.ai.model.focus_handle(cx).is_focused(window);
                let current = &s.ollama_model;
                page.child(
                    group().child(providers).child(
                        row(false)
                            .child(label("Model"))
                            .child(div().w(gpui::px(220.)).child(field(focused).py_0p5().child(self.ai.model.clone())))
                            .child(tab_stop(button("ai-model", "Save", false)).on_click(cx.listener(|this, _, _, cx| this.save_model(cx)))),
                    ),
                )
                .child(note(format!("Using {current}. Tarn talks to Ollama at 127.0.0.1:11434 only; nothing leaves this computer.")))
            }
        };
        page = page.children(self.ai.message.clone().map(warning));
        page.into_any_element()
    }

    fn models(&self, provider: Provider, s: &Snapshot, detail: &'static str, cx: &mut Context<Self>) -> gpui::Div {
        wide_row(
            false,
            text_block("Model", detail),
            segmented("ai-model").children(ai_settings::models(provider).iter().enumerate().map(|(ix, (_, name))| {
                tab_stop(segment(("ai-model", ix), *name, ix == s.model)).on_click(cx.listener(move |this, _, _, cx| {
                    this.with_browser(cx, |b, _, cx| {
                        ai_settings::set_model(&b.core.disk, provider, ix);
                        cx.notify();
                    });
                    cx.notify();
                }))
            })),
        )
    }

    /// Agent control (S31), for every profile: the switch, how to connect an agent and what it did.
    fn agent_control(&self, s: &Snapshot, cx: &mut Context<Self>) -> gpui::Div {
        let on = s.prefs.get(Pref::AgentControl);
        let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "tarn".into());
        let mut out = div().pt_2().child(group().child(last_row(self.pref_row(
            true,
            Pref::AgentControl,
            "Let AI agents control Tarn",
            browser_core::agent::DETAIL,
            on,
            cx,
        ))));
        if on && crate::agent::SIGNED_IN {
            let (profile, tabs) = (s.prefs.get(Pref::AgentProfile), s.prefs.get(Pref::AgentTabs));
            out = out.child(
                group()
                    .child(self.pref_row(true, Pref::AgentProfile, "Let agents use your profile", browser_core::agent::DETAIL_PROFILE, profile, cx))
                    .child(last_row(self.pref_row(false, Pref::AgentTabs, "Let agents use your tabs", browser_core::agent::DETAIL_TABS, tabs, cx))),
            );
        }
        if on {
            let steps = browser_core::agent::setup_steps(&exe).into_iter().enumerate().map(|(ix, (agent, place, text))| {
                row(ix == 0).flex_col().items_start().gap_2().py_2p5().child(text_block(agent, place)).child(ui::controls::code_block(
                    ("agent-setup", ix),
                    text,
                    "Copy",
                ))
            });
            out = out.child(section("Connect an agent")).child(group().children(steps));
            let entries = crate::agent::log(cx);
            if !entries.is_empty() {
                let rows = entries.into_iter().take(20).enumerate().map(|(ix, e)| {
                    let site = e.site.map(|s| format!(" · {}", ui::text::bounded_origin(&s))).unwrap_or_default();
                    row(ix == 0).child(label(format!("{}{site}", e.tool))).child(value(e.outcome))
                });
                out = out.child(section("This session")).child(group().children(rows));
            }
        }
        out
    }

    /// The profile's saved chats, which can be deleted whether or not the assistant is on.
    fn chats(&self, s: &Snapshot, id: Id, cx: &mut Context<Self>) -> gpui::Div {
        let delete = (s.chats > 0).then(|| {
            tab_stop(button("ai-delete-chats", "Delete All Chats", false)).on_click(cx.listener(move |this, _, window, cx| this.delete_chats(id, window, cx)))
        });
        div()
            .pt_2()
            .child(group().child(row(true).child(label(chat_count(s.chats))).children(delete)))
            .child(note("Chats are kept on this computer for this profile, and reopened from the chat list in the assistant."))
            .children(self.ai.chats_error.clone().map(warning))
    }
}

fn chat_count(chats: usize) -> String {
    match chats {
        0 => "No saved chats".to_owned(),
        1 => "1 saved chat".to_owned(),
        n => format!("{n} saved chats"),
    }
}

/// Every window's selection menus list the commands again.
fn commands_changed(cx: &mut gpui::App) {
    crate::shared::each(cx, |b, _, cx| {
        b.sync_assistant_menus();
        cx.notify();
    });
}
