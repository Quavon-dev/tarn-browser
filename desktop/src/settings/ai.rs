// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Settings › AI: the profile's assistant, who answers it, its commands and saved chats, and
//! agent control.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, channel};

use browser_core::ai_features::AiFeature;
use browser_core::assistant::settings::{self as core_ai, Provider};
use browser_core::assistant::{self as chat, commands};
use rune::{Align, KeyEvent, Side, TextEdit};
use store::Id;

use super::*;
use crate::menus::{Entry, Item, more, open};
use crate::views::prose;

/// What the pane's fields hold, and which API keys the secret store has.
pub struct Pane {
    /// A typed key, and the API it is for; it goes to the secret store and nowhere else.
    token: TextEdit,
    token_for: Option<Provider>,
    model: TextEdit,
    cli: TextEdit,
    connected: HashMap<&'static str, bool>,
    looked_up: Option<Receiver<(&'static str, bool)>>,
    /// The command being written: which one, none for a new one, and the profile it belongs to.
    command: Option<(Option<Id>, Id)>,
    name: TextEdit,
    template: TextEdit,
    message: Option<String>,
}

impl Default for Pane {
    fn default() -> Self {
        let empty = || TextEdit::new("");
        Pane {
            token: empty(),
            token_for: None,
            model: empty(),
            cli: empty(),
            connected: HashMap::new(),
            looked_up: None,
            command: None,
            name: empty(),
            template: empty(),
            message: None,
        }
    }
}

impl State {
    /// Asks the secret store which keys it has, off the shell's thread, once the pane shows; true
    /// when an answer arrived.
    pub fn poll_ai_settings(&mut self) -> bool {
        if self.section != Section::Ai {
            return false;
        }
        let pane = &mut self.ai;
        let found = pane.looked_up.get_or_insert_with(|| {
            let (tell, found) = channel();
            std::thread::spawn(move || {
                for account in Provider::ALL.iter().filter_map(|p| p.key_account()) {
                    let has = ::ai::secrets::load_token(&crate::own::Keyring, account).ok().flatten().is_some();
                    tell.send((account, has)).ok();
                }
            });
            found
        });
        let found: Vec<_> = found.try_iter().collect();
        for (account, has) in &found {
            pane.connected.entry(account).or_insert(*has);
        }
        !found.is_empty()
    }

    fn connect_key(&mut self, api: Provider) {
        let key = std::mem::replace(&mut self.ai.token, TextEdit::new("")).text.trim().to_owned();
        let Some(account) = api.key_account().filter(|_| !key.is_empty() && self.ai.token_for == Some(api)) else { return };
        let stored = ::ai::secrets::store_token(&crate::own::Keyring, account, &::ai::ApiToken::new(key));
        self.ai.message = stored.as_ref().err().map(|e| format!("The key could not be stored: {e}."));
        self.ai.connected.insert(account, stored.is_ok());
        self.assistant.connect = None;
    }

    fn disconnect_key(&mut self, api: Provider) {
        let Some(account) = api.key_account() else { return };
        let deleted = ::ai::secrets::delete_token(&crate::own::Keyring, account);
        self.ai.message = deleted.as_ref().err().map(|e| format!("The key could not be deleted: {e}."));
        self.ai.connected.insert(account, deleted.is_err());
    }

    fn save_cli(&mut self, cli: Provider) {
        let saved = core_ai::set_cli_path(&self.core.disk, cli, self.ai.cli.text.trim());
        if saved {
            self.ai.cli = TextEdit::new("");
            self.assistant.connect = None;
        }
        self.ai.message = (!saved).then(|| core_ai::BAD_CLI_PATH.to_owned());
    }

    /// The profile whose assistant the switch for everything turns on, and whether it is on.
    fn assistant_here(&self) -> Option<(Id, bool)> {
        self.chat_origin().filter(|(o, _)| chat::allowed(*o)).map(|(o, on)| (o.profile, on))
    }

    fn full_access(&self) -> bool {
        self.agent.on && self.assistant_here().is_none_or(|(_, on)| on)
    }

    fn set_full_access(&mut self, on: bool) {
        if let Some((profile, _)) = self.assistant_here() {
            self.set_profile_ai(profile, on);
        }
        self.set_agent_switch(browser_core::agent::SETTING, on);
    }

    fn save_ollama(&mut self) {
        let saved = core_ai::set_ollama_model(&self.core.disk, self.ai.model.text.trim());
        self.ai.message = (!saved).then(|| "Model names use letters, digits and . _ - : / only, at most 128 characters.".to_owned());
    }

    fn write_ai_command(&mut self, command: Option<&store::AiCommand>, profile: Id) {
        self.ai.command = Some((command.map(|c| c.id), profile));
        self.ai.name = TextEdit::new(command.map_or("", |c| &c.name).to_owned());
        self.ai.template = TextEdit::new(command.map_or("", |c| &c.template).to_owned());
        self.ai.message = None;
    }

    fn save_ai_command(&mut self) {
        let Some((editing, profile)) = self.ai.command else { return };
        let (name, template) = (self.ai.name.text.trim().to_owned(), self.ai.template.text.to_string());
        let disk = &self.core.disk;
        let saved = commands::check(&name, &template, &disk.ai_commands(profile).unwrap_or_default(), editing).and_then(|()| {
            match editing {
                Some(id) => disk.update_ai_command(profile, id, &name, &template),
                None => disk.create_ai_command(profile, &name, &template).map(drop),
            }
            .map_err(|e| e.to_string())
        });
        self.ai.message = saved.err();
        if self.ai.message.is_none() {
            self.ai.command = None;
            self.each_window(|s| s.sync_page_menus());
        }
    }
}

fn input(edit: &TextEdit, key: &'static str, label: &'static str, hint: &str, p: &Palette, of: fn(&mut State) -> &mut TextEdit, done: fn(&mut State)) -> El {
    text_input(edit, TITLE.lh(18.0))
        .key(key)
        .label(label)
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(p.ink)
        .caret_color(p.accent)
        .placeholder(hint.to_owned(), p.ink_faint)
        .on_edit(of)
        .on_submit(move |s: &mut State, _: &mut Tx| done(s))
}

fn boxed(input: El, p: &Palette) -> El {
    row().h(28.0).grow(1.0).min_w(0.0).px(space::S4).radius(radius::CONTROL).fill(p.card).border(1.0, p.line).center_y().child(input)
}

fn plain(words: impl Into<String>, p: &Palette) -> El {
    text(words.into()).font(type_::NOTE.lh(17.0)).color(p.ink_faint).wrap().px(space::S2)
}

pub fn pane(s: &State, p: &Palette) -> Vec<El> {
    let mut out = vec![group(vec![full_access(s, p)], p)];
    match s.assistant_here() {
        Some((profile, _)) => out.extend(assistant(s, profile, p)),
        None => out.push(group(vec![value_row("Assistant", chat::NOT_HERE, el(), p)], p)),
    }
    out.extend(crate::agent::settings(s, p));
    out
}

/// One switch for the assistant and agent control; the questions Tarn asks stay.
fn full_access(s: &State, p: &Palette) -> El {
    use browser_core::agent::{DETAIL_FULL_ACCESS, FULL_ACCESS};
    let on = s.full_access();
    setting_row(FULL_ACCESS, DETAIL_FULL_ACCESS, switch("ai-full-access".into(), on, p, move |s| s.set_full_access(!on)), p)
}

fn assistant(s: &State, profile: Id, p: &Palette) -> Vec<El> {
    let disk = &s.core.disk;
    let Ok(row_) = disk.profile(profile) else { return Vec::new() };
    let on = row_.ai_enabled;
    let title = format!("Assistant for {}", browser_core::text::bounded_title(&row_.name));
    let flip = switch("ai-enabled".into(), on, p, move |s| s.set_profile_ai(profile, !on));
    let sent =
        format!("Nothing is sent until you press Send or a command; then your question and what you attached go to the provider you chose.\n{}", chat::SENT);
    let mut out =
        vec![group(vec![setting_row(&title, "Each profile has its own switch; it starts off.", flip, p)], p), note("what the assistant sends", &sent, p)];
    if on {
        out.extend(provider(s, p));
        let calendar = platform::calendar::available();
        let features = AiFeature::ALL.into_iter().filter(|f| calendar || !f.needs_calendar()).map(|f| {
            let on = disk.ai_feature(profile, f.key());
            let flip = switch(format!("ai-{}", f.key()), on, p, move |s| {
                f.set(&s.core.disk, profile, !on);
            });
            setting_row(f.label(), f.detail(), flip, p)
        });
        out.extend([heading("Features", p), group(features.collect(), p)]);
        out.extend(folded(s, "commands", "Commands", "Prompts you run on a page with one click.", p, || custom_commands(s, profile, p)));
    }
    let chats = disk.chat_titles(profile).map_or(0, |c| c.len());
    let count = match chats {
        0 => "No saved chats".to_owned(),
        1 => "1 saved chat".to_owned(),
        n => format!("{n} saved chats"),
    };
    let delete = if chats > 0 { action_button("ai-delete-chats", "Delete All…", p, move |s, tx| delete_chats(s, profile, tx)) } else { el() };
    out.extend([heading("Chats", p), group(vec![setting_row(&count, "Kept on this computer for this profile.", delete, p)], p)]);
    out
}

fn provider(s: &State, p: &Palette) -> Vec<El> {
    let disk = &s.core.disk;
    let current = core_ai::provider(disk);
    let mut rows = vec![setting_row("Questions go to", "Only after you press Send.", picker("ai-provider", current.name(), p, provider_menu), p)];
    let models = core_ai::models(current);
    if let Some((_, model)) = models.get(core_ai::model(disk, current)) {
        rows.push(setting_row("Model", "", picker("ai-model", model, p, model_menu), p));
    }
    let mut after = Vec::new();
    match current {
        Provider::ClaudeApi | Provider::OpenAiApi => {
            let connected = current.key_account().and_then(|a| s.ai.connected.get(a)).copied().unwrap_or(false);
            rows.push(if connected {
                setting_row(
                    &format!("{} key", current.name()),
                    "Connected",
                    action_button("ai-disconnect", "Disconnect", p, move |s, _| s.disconnect_key(current)),
                    p,
                )
            } else {
                // The field follows the API shown, so a key never goes to the other one's account.
                let empty = TextEdit::new("");
                let edit = if s.ai.token_for == Some(current) { &s.ai.token } else { &empty };
                let field = input(
                    edit,
                    "ai-key",
                    "API key",
                    "API key",
                    p,
                    |s| {
                        let api = Some(core_ai::provider(&s.core.disk));
                        if s.ai.token_for != api {
                            (s.ai.token_for, s.ai.token) = (api, TextEdit::new(""));
                        }
                        &mut s.ai.token
                    },
                    |s| s.connect_key(core_ai::provider(&s.core.disk)),
                );
                row()
                    .min_h(ROW_H)
                    .gap(space::S4)
                    .center_y()
                    .child(boxed(field.secure(), p))
                    .child(action_button("ai-connect", "Connect", p, move |s, _| s.connect_key(current)))
            });
            let kept = match () {
                () if cfg!(windows) => "Windows Credential Manager",
                () if cfg!(target_os = "linux") => "the Secret Service keyring",
                () => "the Keychain",
            };
            after.push(plain(
                format!(
                    "The key is kept in {kept}, never in Tarn's settings or database. {} Disconnect deletes the key.",
                    current.api_about().unwrap_or_default()
                ),
                p,
            ));
        }
        Provider::ClaudeCli | Provider::CodexCli => {
            let hint = match (current == Provider::CodexCli, cfg!(windows)) {
                (true, false) => "Full path, such as /opt/homebrew/bin/codex",
                (false, false) => "Full path, such as /opt/homebrew/bin/claude",
                (true, true) => r"Full path, such as C:\Users\you\.local\bin\codex.exe",
                (false, true) => r"Full path, such as C:\Users\you\.local\bin\claude.exe",
            };
            let field = input(&s.ai.cli, "ai-cli-path", "Path of the CLI", hint, p, |s| &mut s.ai.cli, |s| s.save_cli(core_ai::provider(&s.core.disk)));
            rows.push(
                row()
                    .min_h(ROW_H)
                    .gap(space::S4)
                    .center_y()
                    .child(boxed(field, p))
                    .child(action_button("ai-cli-save", "Save", p, move |s, _| s.save_cli(current))),
            );
            let all = core_ai::all_access(disk, current);
            let path = core_ai::cli_path(disk, current);
            if path.is_some() {
                let flip = switch("ai-all-access".into(), all, p, |_| {}).on_press(move |s: &mut State, tx: &mut Tx| all_access(s, current, !all, tx));
                rows.push(setting_row(core_ai::ALL_ACCESS_TITLE, core_ai::ALL_ACCESS_DETAIL, flip, p));
            }
            if !::ai::Cli::available() {
                after.push(plain(::ai::cli::NO_HELPER, p).color(p.danger));
            }
            let using = path.map_or_else(
                || {
                    let find = if cfg!(windows) { "where" } else { "which" };
                    format!("No CLI chosen yet: enter its full path, as `{find} claude` or `{find} codex` prints it.")
                },
                |path| format!("Using {path}."),
            );
            after.push(plain(using, p));
            let about = plain(core_ai::cli_about(current, all), p);
            // While all access is on, its warning stands above the switch (hard rule 7).
            if all { rows.insert(0, about.color(p.danger).py(space::S4)) } else { after.push(about) }
        }
        Provider::Ollama => {
            let model = core_ai::ollama_model(disk);
            let field = input(&s.ai.model, "ai-ollama", "Ollama model", &model, p, |s| &mut s.ai.model, State::save_ollama);
            rows.push(
                row().min_h(ROW_H).gap(space::S4).center_y().child(boxed(field, p)).child(action_button("ai-ollama-save", "Save", p, |s, _| s.save_ollama())),
            );
            after.push(plain(format!("Using {model}. Tarn talks to Ollama at 127.0.0.1:11434 only; nothing leaves this computer."), p));
        }
    }
    let mut out = vec![heading("Provider", p), group(rows, p)];
    out.extend(after);
    out.extend(s.ai.message.clone().map(|m| plain(m, p).color(p.danger)));
    out
}

/// A pop-up button over choices only known while running.
fn picker(key: &'static str, label: &str, p: &Palette, menu: fn(&mut State, &mut Tx)) -> El {
    row()
        .key(key)
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .h(24.0)
        .pl(space::S4)
        .pr(space::S2)
        .gap(space::S2)
        .radius(radius::BUTTON)
        .center_y()
        .hover_fill(p.hover)
        .on_press(menu)
        .child(text(label.to_owned()).font(TITLE).color(p.ink))
        .child(glyph("chevrons-up-down", 12.0, p.ink_faint))
}

fn provider_menu(s: &mut State, tx: &mut Tx) {
    let current = core_ai::provider(&s.core.disk);
    let entries = crate::assistant::offered(current).map(|c| Entry::Item(Item::new(c.key(), c.name()).checked(c == current))).collect();
    open(s, tx, "ai-provider", Side::Bottom, Align::End, 220.0, entries, |s, picked, _| {
        if let Some(choice) = Provider::ALL.into_iter().find(|c| c.key() == picked) {
            core_ai::set_provider(&s.core.disk, choice);
            (s.ai.message, s.assistant.connect) = (None, None);
            s.ai.cli = TextEdit::new("");
        }
    });
}

fn model_menu(s: &mut State, tx: &mut Tx) {
    let provider = core_ai::provider(&s.core.disk);
    let chosen = core_ai::model(&s.core.disk, provider);
    let entries =
        core_ai::models(provider).iter().enumerate().map(|(ix, (_, name))| Entry::Item(Item::new(ix.to_string(), *name).checked(ix == chosen))).collect();
    open(s, tx, "ai-model", Side::Bottom, Align::End, 200.0, entries, move |s, picked, _| {
        if let Ok(ix) = picked.parse() {
            core_ai::set_model(&s.core.disk, provider, ix);
        }
    });
}

type Then = Box<dyn Fn(&mut State, &mut Tx)>;

/// Off at once; on only after both questions (hard rule 7, S17).
fn all_access(s: &mut State, cli: Provider, on: bool, tx: &mut Tx) {
    if !on {
        core_ai::set_all_access(&s.core.disk, None);
        return;
    }
    let ask = |s: &mut State, tx: &mut Tx, title: String, detail: String, yes: &'static str, then: Then| {
        let entries = vec![Entry::Header(title), more::words(detail), more::danger(Item::new("yes", yes)), more::cancel()];
        // The second question opens where the first was: a double click must not answer both.
        let asked = std::time::Instant::now();
        open(s, tx, "ai-all-access", Side::Bottom, Align::End, 380.0, entries, move |s, picked, tx| {
            if picked == "yes" && !s.waits(asked) {
                then(s, tx);
            }
        });
    };
    let (title, detail) = core_ai::all_access_first(cli);
    ask(
        s,
        tx,
        title,
        detail,
        "Continue",
        Box::new(move |s, tx| {
            let (title, detail) = core_ai::ALL_ACCESS_SECOND;
            ask(
                s,
                tx,
                title.into(),
                detail.into(),
                "Turn On All Access",
                Box::new(move |s, _| {
                    // The CLI asked about must still be the one chosen.
                    if core_ai::provider(&s.core.disk) == cli {
                        core_ai::set_all_access(&s.core.disk, Some(cli));
                    }
                }),
            );
        }),
    );
}

fn custom_commands(s: &State, profile: Id, p: &Palette) -> Vec<El> {
    let built_in = commands::BUILT_IN.iter().map(|(name, template)| value_row(name, template, text("Built in").font(type_::LABEL).color(p.ink_faint), p));
    let own = s.core.disk.ai_commands(profile).unwrap_or_default().into_iter().map(|c| {
        let (id, name, template) = (c.id, c.name.clone(), c.template.clone());
        let anchor = format!("ai-command-{id}");
        let more_ = action_button(anchor.clone(), "Edit…", p, move |s, tx| {
            let c = c.clone();
            let entries =
                vec![Entry::Item(Item::new("edit", "Edit").icon("pencil")), Entry::Item(Item::new("delete", "Delete Command").icon("trash").destructive())];
            let at = anchor.clone();
            open(s, tx, anchor.clone(), Side::Bottom, Align::End, 200.0, entries, move |s, picked, tx| {
                if picked == "edit" {
                    s.write_ai_command(Some(&c), profile);
                } else {
                    delete_command(s, at.clone(), profile, &c, tx);
                }
            });
        });
        setting_row(&name, &template, more_, p)
    });
    let mut out = vec![group(built_in.chain(own).collect(), p)];
    let Some((editing, _)) = s.ai.command.filter(|(_, of)| *of == profile) else {
        out.push(row().child(action_button("ai-command-add", "Add Command…", p, move |s, _| s.write_ai_command(None, profile))));
        return out;
    };
    let name = input(&s.ai.name, "ai-command-name", "Name", "Name", p, |s| &mut s.ai.name, State::save_ai_command);
    let template = prose(s, text_input(&s.ai.template, TITLE.lh(18.0)))
        .key("ai-command-text")
        .label("Text")
        .w_full()
        .min_h(56.0)
        .max_h(180.0)
        .color(p.ink)
        .caret_color(p.accent)
        .placeholder("Rewrite {selection} as a haiku. {question}", p.ink_faint)
        .on_edit(|s: &mut State| &mut s.ai.template)
        .on_input_key(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            let escape = ev.key == rune::Key::Escape;
            if escape {
                s.ai.command = None;
            }
            escape
        });
    out.push(
        col()
            .key("ai-command-editor")
            .w_full()
            .padding(space::S5)
            .gap(space::S4)
            .radius(radius::card())
            .fill(p.hover)
            .child(text(if editing.is_some() { "Edit command" } else { "New command" }).font(STRONG).color(p.ink))
            .child(row().child(boxed(name, p)))
            .child(el().w_full().padding(space::S4).radius(radius::CONTROL).fill(p.card).border(1.0, p.line).child(template))
            .child(
                row()
                    .gap(space::S3)
                    .child(spacer())
                    .child(action_button("ai-command-cancel", "Cancel", p, |s, _| (s.ai.command, s.ai.message) = (None, None)))
                    .child(action_button("ai-command-save", "Save", p, |s, _| s.save_ai_command())),
            ),
    );
    out.push(plain(
        format!(
            "In a command's text, {{page}} stands for the page, {{selection}} for the selected text and {{question}} for what you type after it. A selection's menu lists the first {} commands.",
            engine::view_policy::MAX_MENU_COMMANDS
        ),
        p,
    ));
    out
}

fn delete_command(s: &mut State, anchor: String, profile: Id, command: &store::AiCommand, tx: &mut Tx) {
    let id = command.id;
    let entries = vec![
        Entry::Header(format!("Delete {}?", command.name)),
        more::words("The command is removed from this profile.".into()),
        more::danger(Item::new("delete", "Delete Command")),
        more::cancel(),
    ];
    open(s, tx, anchor, Side::Bottom, Align::End, 280.0, entries, move |s, picked, _| {
        if picked == "delete" && s.core.disk.delete_ai_command(profile, id).is_ok() {
            s.ai.command = s.ai.command.filter(|(editing, _)| *editing != Some(id));
            s.each_window(|s| s.sync_page_menus());
        }
    });
}

fn delete_chats(s: &mut State, profile: Id, tx: &mut Tx) {
    let entries = vec![
        Entry::Header("Delete all chats?".into()),
        more::words("Every chat saved for this profile is deleted from this computer. This cannot be undone.".into()),
        more::danger(Item::new("delete", "Delete All Chats")),
        more::cancel(),
    ];
    open(s, tx, "ai-delete-chats", Side::Bottom, Align::End, 280.0, entries, move |s, picked, _| {
        if picked == "delete" {
            s.delete_chats(profile);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;

    #[test]
    fn all_access_needs_both_answers_and_a_double_click_gives_only_one() {
        let mut s = fresh();
        let tx = &mut Tx::default();
        let wait = || std::thread::sleep(browser_core::prompts::BYPASS_DELAY);
        let on = |s: &State| core_ai::all_access(&s.core.disk, Provider::ClaudeCli);
        core_ai::set_provider(&s.core.disk, Provider::ClaudeCli);
        assert!(core_ai::set_cli_path(&s.core.disk, Provider::ClaudeCli, if cfg!(windows) { "C:/bin/ls" } else { "/bin/ls" }) && !on(&s));
        all_access(&mut s, Provider::ClaudeCli, true, tx);
        wait();
        crate::menus::pick(&mut s, "yes", tx);
        assert!(s.menu.is_some() && !on(&s), "it asks a second time");
        crate::menus::pick(&mut s, "yes", tx);
        assert!(s.menu.is_none() && !on(&s), "the click's echo is no answer");
        all_access(&mut s, Provider::ClaudeCli, true, tx);
        for _ in 0..2 {
            wait();
            crate::menus::pick(&mut s, "yes", tx);
        }
        assert!(on(&s));
        all_access(&mut s, Provider::ClaudeCli, false, tx);
        assert!(!on(&s), "off at once");
    }

    #[test]
    fn full_access_turns_on_the_assistant_and_agent_control_and_nothing_more() {
        let mut s = fresh();
        let (_, profile) = s.model.profile().unwrap();
        let ai = |s: &State| s.core.disk.profile(profile).unwrap().ai_enabled;
        assert!(!s.full_access());
        s.set_full_access(true);
        assert!(s.full_access() && s.agent.on && ai(&s));
        assert!(!s.agent.profile_on && !s.agent.tabs_on, "the user's own profile and tabs have switches of their own");
        s.set_profile_ai(profile, false);
        assert!(!s.full_access());
        s.set_full_access(false);
        assert!(!s.agent.on && !ai(&s));
        s.private_space();
        s.set_full_access(true);
        assert!(s.agent.on && !ai(&s), "a private space has no assistant to turn on");
    }

    #[test]
    fn a_command_is_deleted_only_after_a_question() {
        let mut s = fresh();
        let (_, profile) = s.model.profile().unwrap();
        s.core.disk.create_ai_command(profile, "Haiku", "Write {page} as a haiku").unwrap();
        let commands = |s: &State| s.core.disk.ai_commands(profile).unwrap();
        let tx = &mut Tx::default();
        let command = commands(&s).remove(0);
        for (answer, left) in [("cancel", 1), ("delete", 0)] {
            delete_command(&mut s, "ai-command-1".into(), profile, &command, tx);
            crate::menus::pick(&mut s, answer, tx);
            assert_eq!(commands(&s).len(), left);
        }
    }
}
