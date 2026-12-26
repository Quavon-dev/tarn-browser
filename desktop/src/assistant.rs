//! Draws the assistant beside the page: a column on the window's backdrop with the chat and the
//! question field, or the saved chats. `state::assistant` runs it.

pub mod provider;

use std::sync::Arc;

use ai::markdown::{Block, Span};
use browser_core::ai_features::{ADD_EVENT, ADD_HISTORY, AiFeature};
use browser_core::assistant::settings::{self, Provider};
use browser_core::assistant::{self as chat, ChatView, Role, commands, links};
use browser_core::calendar;
use browser_core::library::file_size;
use rune::{Align, Drag, El, Key, KeyEvent, Link, Phase, ScrollSpec, Side, TextStyle, Tx, col, el, row, spacer, text, text_input};
use store::Id;
use url::Url;

use crate::design::{Palette, motion, radius, size, space, text as type_};
use crate::icons::glyph;
use crate::menus::{self, Entry, Item};
use crate::state::assistant::Proposal;
use crate::state::{Section, State};
use crate::tip::Tip;
use crate::views::button;

pub const WIDTH: f32 = 340.0;
const PROSE: TextStyle = TextStyle::new(13.0, 400.0).lh(20.0);
const STRONG_PROSE: TextStyle = TextStyle::new(13.0, 600.0).lh(20.0);
const HEADING: TextStyle = TextStyle::new(15.0, 600.0).lh(22.0);
const CODE: TextStyle = TextStyle::new(12.0, 400.0).lh(17.0);
/// The most of a longer proposal listed in its question; the rest is counted.
const LISTED: usize = 12;

const SLASH_KEYS: &str = if cfg!(target_os = "macos") { "Return runs · Tab completes · Esc closes" } else { "Enter runs · Tab completes · Esc closes" };

/// The column's place in the window's row; it stays mounted so its width can animate, and holds
/// Browse for Me's hidden page.
pub fn rail(s: &State, p: &Palette, trail: f32) -> El {
    let a = &s.assistant;
    let spring = if s.resizing || s.prefs.reduce_motion { motion::INSTANT } else { motion::PANEL };
    el().key("assistant-rail")
        .w(if a.open { WIDTH } else { 0.0 })
        .h_full()
        .motion(spring)
        .clip_rounded(0.0)
        .child(el().key("assistant-hidden").absolute(0.0, 0.0).size(1.0, 1.0).a11y_hidden().native_view_under(&a.slot))
        .children(a.drawn().then(|| column(s, p, trail)))
}

fn column(s: &State, p: &Palette, trail: f32) -> El {
    let a = &s.assistant;
    let allowed = s.page_origin().is_none_or(|(o, _)| chat::allowed(o));
    let view = a.view().filter(|_| allowed);
    let title = if view.is_some() && a.chats { "Chats".to_owned() } else { title(s) };
    let mut header = row()
        .h(size::HEADER)
        .pl(space::S4)
        .pr((trail - space::S4).max(0.0))
        .gap(space::S1)
        .center_y()
        .window_drag()
        .child(text(title).font(type_::STRONG).color(p.ink).truncate().grow(1.0).shrink().min_w(0.0));
    if view.is_some() {
        let on = a.chats;
        let chats = button("assistant-chats", "history", if on { "Back to the chat" } else { "Saved chats" }, p).on_press(|s: &mut State| {
            s.assistant.chats = !s.assistant.chats;
            s.assistant.renaming = None;
        });
        header = header
            .child(if on { chats.fill(p.press) } else { chats })
            .child(button("assistant-new", "square-pen", "New chat", p).on_press(|s: &mut State| s.new_chat()));
    }
    header = header.child(
        button("assistant-close", "close", "Close assistant", p).tip("Close Assistant", Some("Esc".into())).on_press(|s: &mut State| s.show_assistant(false)),
    );
    let body = match view {
        Some(_) if a.chats => chat_list(s, p),
        Some(view) => conversation(s, &view, p),
        None => unavailable(s, allowed, p),
    };
    col()
        .key("assistant")
        .role("complementary")
        .label("Assistant")
        .w(WIDTH)
        .h_full()
        .min_h(0.0)
        .pl(space::S2)
        .pr(space::S4)
        .pb(space::S4)
        .on_key(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            let escape = ev.key == Key::Escape;
            if escape {
                s.show_assistant(false);
            }
            escape
        })
        .child(header)
        .child(body)
}

fn title(s: &State) -> String {
    let saved = s.assistant.session.as_ref().and_then(|c| Some((c.profile(), c.chat()?)));
    let saved = saved.and_then(|(profile, id)| s.core.disk.chat_titles(profile).ok()?.into_iter().find(|c| c.id == id));
    saved.map_or_else(|| "Assistant".to_owned(), |c| c.title)
}

/// A symbol, a line and a quieter one, in the middle of an empty column.
fn centred(icon: &'static str, line: &str, detail: &str, p: &Palette) -> El {
    col()
        .grow(1.0)
        .min_h(0.0)
        .px(space::S6)
        .center()
        .gap(space::S4)
        .child(glyph(icon, 24.0, p.accent))
        .child(text(line.to_owned()).font(type_::STRONG).color(p.ink))
        .child(text(detail.to_owned()).font(type_::LABEL.lh(17.0)).color(p.ink_muted).wrap().align(Align::Center).max_w(260.0))
}

fn chip(key: impl Into<String>, label: &str, p: &Palette, act: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    row()
        .key(key.into())
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .h(26.0)
        .px(space::S5)
        .radius(13.0)
        .center_y()
        .fill(p.tile)
        .hover_fill(p.press)
        .on_press(act)
        .child(text(label.to_owned()).font(type_::LABEL).color(p.ink_muted))
}

fn settings_chip(key: &'static str, p: &Palette) -> El {
    chip(key, "Open AI Settings", p, |s, tx| crate::settings::show(s, Section::Ai, tx))
}

fn unavailable(s: &State, allowed: bool, p: &Palette) -> El {
    if !allowed || s.page_origin().is_none() {
        return centred("lock", "Not here", chat::NOT_HERE, p);
    }
    centred("sparkles", "The assistant is off", "Turn it on for this profile in Settings. Nothing is sent until you press Send.", p)
        .child(settings_chip("assistant-settings", p))
}

// The chat.

fn conversation(s: &State, view: &ChatView, p: &Palette) -> El {
    let rows = if view.rows.is_empty() {
        let names = commands::BUILT_IN.iter().map(|(name, _)| chip(format!("suggest-{name}"), name, p, move |s, _| s.write_command(name)));
        centred("sparkles", "Ask about this page, or anything", "Nothing leaves this computer until you press Send. Type / for commands, or start with one:", p)
            .child(row().flex_wrap().justify_center().gap(space::S3).children(names))
    } else {
        let last = view.rows.len() - 1;
        let turns = view.rows.iter().enumerate().map(|(ix, r)| turn(s, view, ix, r, ix == last, p));
        col()
            .key("assistant-rows")
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec::stick_bottom())
            .child(col().w_full().px(space::S4).pt(space::S4).pb(space::S6).gap(space::S6).selection_group(true).children(turns))
    };
    col().grow(1.0).min_h(0.0).child(rows).child(composer(s, view, p))
}

fn turn(s: &State, view: &ChatView, ix: usize, r: &chat::Row, last: bool, p: &Palette) -> El {
    let actions = (!r.streaming && !view.can_cancel).then(|| actions(ix, r, last, p)).flatten();
    let turn = col().key(format!("turn-{ix}")).w_full().gap(space::S2).hover_group();
    if r.role == Role::You {
        let words = text(r.text.clone()).font(PROSE).color(p.ink).wrap().selectable(true);
        let bubble = el().max_w(WIDTH * 0.8).px(space::S5).py(space::S4).radius(radius::float()).fill(p.selected).child(words);
        return turn.items_end().child(bubble).children(actions);
    }
    let mut answer = turn.children(s.assistant.blocks(ix, &r.text).iter().enumerate().map(|(n, b)| block(ix, n, b, p)));
    if r.streaming && r.text.is_empty() {
        answer = answer.child(text("Thinking…").font(PROSE).color(p.ink_faint));
    }
    if r.interrupted {
        answer = answer.child(text("Stopped before the end.").font(type_::LABEL).color(p.ink_faint));
    }
    let by = r.by.clone().map(|by| text(by).font(type_::LABEL).color(p.ink_faint).truncate().shrink().min_w(0.0));
    if actions.is_some() || by.is_some() {
        answer = answer.child(row().w_full().gap(space::S2).center_y().children(actions).child(spacer()).children(by));
    }
    answer
}

/// Copy on every answer; on the last turn also Retry, Edit Question and Insert into Page. Earlier
/// turns show theirs under the pointer.
fn actions(ix: usize, r: &chat::Row, last: bool, p: &Palette) -> Option<El> {
    let answer = r.role == Role::Assistant && !r.text.is_empty() && r.text != chat::FORGOTTEN;
    let small = |key: &str, icon, label| button(format!("{key}-{ix}"), icon, label, p).size(24.0, 24.0);
    let mut out = row();
    if answer {
        let words = r.text.clone();
        out = out.child(small("turn-copy", "copy", "Copy").on_press(move |s: &mut State, tx: &mut Tx| {
            tx.copy(words.clone());
            s.show_toast("Answer copied");
        }));
    }
    if last {
        out = out
            .child(small("turn-retry", "reload", "Retry").on_press(|s: &mut State| s.retry_answer()))
            .child(small("turn-edit", "pencil", "Edit question").on_press(|s: &mut State| s.edit_question()));
        if answer {
            out = out.child(small("turn-insert", "file-down", "Insert into page").on_press(|s: &mut State| s.insert_answer()));
        }
    }
    (answer || last).then(|| if last { out } else { out.group_opacity(0.0, 1.0) })
}

/// One block of an answer, drawn as text: images are their alt text, and every link shows its
/// whole address and opens only through `State::answer_link`.
fn block(turn: usize, n: usize, b: &Block, p: &Palette) -> El {
    match b {
        Block::Heading { level, spans } => prose(turn, n, spans, if *level <= 2 { HEADING } else { STRONG_PROSE }, p),
        Block::Paragraph(spans) => prose(turn, n, spans, PROSE, p),
        Block::ListItem { depth, number, spans } => row()
            .w_full()
            .pl(12.0 * f32::from(depth.saturating_sub(1)))
            .gap(space::S4)
            .items_start()
            .child(text(number.map_or("•".to_owned(), |n| format!("{n}."))).font(PROSE).color(p.ink_faint))
            .child(prose(turn, n, spans, PROSE, p).grow(1.0).shrink().min_w(0.0)),
        Block::Quote(spans) => row()
            .w_full()
            .gap(space::S4)
            .child(el().w(2.0).h_full().radius(1.0).fill(p.press))
            .child(prose(turn, n, spans, PROSE, p).color(p.ink_muted).grow(1.0).shrink().min_w(0.0)),
        Block::Code { code, .. } => {
            let code: Arc<str> = code.trim_end().into();
            let copied = code.clone();
            col()
                .key(format!("code-{turn}-{n}"))
                .w_full()
                .radius(radius::row())
                .fill(p.tile)
                .padding(space::S4)
                .child(text(code.to_string()).font(CODE.mono()).color(p.ink).wrap().selectable(true))
                .child(
                    row().child(spacer()).child(
                        button(format!("code-copy-{turn}-{n}"), "copy", "Copy code", p)
                            .size(22.0, 22.0)
                            .on_press(move |_: &mut State, tx: &mut Tx| tx.copy(copied.to_string())),
                    ),
                )
        }
        Block::Rule => el().w_full().h(1.0).fill(p.line),
    }
}

fn prose(turn: usize, n: usize, spans: &[Span], style: TextStyle, p: &Palette) -> El {
    let mut words = String::new();
    let (mut styles, mut targets, mut struck) = (Vec::new(), Vec::new(), Vec::new());
    for span in spans {
        let start = words.len();
        match &span.link {
            Some(url) => {
                words.push_str(&links::shown(&span.text, url));
                targets.push((start..words.len(), url.clone()));
            }
            None => words.push_str(&span.text),
        }
        let mut look = rune::Span::new(start, words.len());
        if span.style.bold {
            look = look.bold();
        }
        if span.style.italic {
            look = look.italic();
        }
        if span.style.code {
            look = look.mono();
            look.bg = Some(p.tile);
        }
        if span.style.strike {
            struck.push((start, words.len(), None));
        }
        if span.link.is_some() {
            look.color = Some(p.accent);
        }
        styles.push(look);
    }
    let mut out = text(words).key(format!("prose-{turn}-{n}")).font(style).color(p.ink).wrap().spans(styles).strikes(struck).selectable(true);
    for (range, url) in targets {
        // No menu of Rune's own: its Open would skip the question.
        out = out.link(Link::new(range, url)).link_menu(false);
    }
    out.on_link(|s: &mut State, url: &str, tx: &mut Tx| s.answer_link(url, tx))
}

// The question field.

fn composer(s: &State, view: &ChatView, p: &Palette) -> El {
    let a = &s.assistant;
    let field = crate::views::prose(s, text_input(&a.input, type_::BODY.lh(19.0)))
        .key("assistant-input")
        .label("Ask the assistant")
        .w_full()
        .min_h(20.0)
        .max_h(160.0)
        .color(p.ink)
        .caret_color(p.accent)
        .placeholder("Ask anything, or / for commands", p.ink_faint)
        .on_edit(|s: &mut State| &mut s.assistant.input)
        .on_input_change(|s: &mut State, _| (s.assistant.slash_ix, s.assistant.slash_closed) = (0, false))
        .on_input_key(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            let menu = s.slash_menu();
            let at = s.assistant.slash_ix.min(menu.len().saturating_sub(1));
            match ev.key {
                Key::Escape if menu.is_empty() => s.show_assistant(false),
                Key::Escape => s.assistant.slash_closed = true,
                Key::Up if !menu.is_empty() => s.assistant.slash_ix = at.saturating_sub(1),
                Key::Down if !menu.is_empty() => s.assistant.slash_ix = (at + 1).min(menu.len() - 1),
                Key::Tab if !menu.is_empty() => s.write_command(&menu[at].0.clone()),
                _ => return false,
            }
            true
        })
        .on_submit(|s: &mut State, _: &mut Tx| s.submit_question());
    let ready = view.can_cancel || (view.can_send && !a.input.text.trim().is_empty());
    let send = el()
        .key("assistant-send")
        .role("button")
        .label(if view.can_cancel { "Stop" } else { "Send" })
        .tip(if view.can_cancel { "Stop" } else { "Send" }, (!view.can_cancel).then(|| crate::keys::label("enter")))
        .focusable(true)
        .size(26.0, 26.0)
        .radius(13.0)
        .center()
        .fill(if ready { p.accent } else { p.press })
        .on_press(|s: &mut State| if s.assistant.view().is_some_and(|v| v.can_cancel) { s.cancel_answer() } else { s.submit_question() })
        .child(glyph(if view.can_cancel { "square" } else { "arrow-up" }, 14.0, if ready { p.card } else { p.ink_faint }));
    let mut tools = row()
        .w_full()
        .center_y()
        .child(button("assistant-page", "file", "Add this page", p).on_press(|s: &mut State| s.ask_page(None)))
        .child(button("assistant-tab", "app-window", "Add a tab", p).on_press(tab_menu));
    if s.chat_offers(AiFeature::History) {
        tools = tools.child(button("assistant-history", "history", ADD_HISTORY, p).on_press(|s: &mut State| s.attach_history()));
    }
    if s.chat_offers(AiFeature::Calendar) {
        tools = tools.child(button("assistant-event", "calendar", ADD_EVENT, p).on_press(|s: &mut State| s.choose_event()));
    }
    if view.can_send && s.chat_offers(AiFeature::Browse) {
        tools = tools.child(button("assistant-browse", "globe", browser_core::browse::BUTTON, p).on_press(|s: &mut State| s.browse_for_me()));
    }
    if engine::listen::AVAILABLE {
        tools = tools.child(voice(s, p));
    }
    let tools = tools.child(spacer()).child(model_chip(s, p)).child(send);
    let chips = view.chips.iter().enumerate().map(|(ix, label)| {
        row()
            .key(format!("attached-{ix}"))
            .h(26.0)
            .max_w_full()
            .pl(space::S4)
            .radius(radius::CONTROL)
            .fill(p.tile)
            .gap(space::S2)
            .center_y()
            .child(text(label.clone()).font(type_::LABEL).color(p.ink_muted).truncate().shrink().min_w(0.0))
            .child(
                button(format!("detach-{ix}"), "close", "Remove", p)
                    .label(format!("Remove {label}"))
                    .tip(format!("Remove {label}"), None)
                    .size(22.0, 22.0)
                    .on_press(move |s: &mut State| s.remove_pill(ix)),
            )
    });
    let mut out = col().w_full().pt(space::S4).gap(space::S4);
    if let Some(notice) = &view.notice {
        out = out.child(text(notice.clone()).font(type_::LABEL.lh(17.0)).color(p.danger).wrap().px(space::S4));
    }
    if let Some(connect) = a.connect {
        out = out
            .child(text(connect).font(type_::LABEL.lh(17.0)).color(p.ink_muted).wrap().px(space::S4))
            .child(row().px(space::S4).child(settings_chip("assistant-connect", p)));
    }
    if !view.chips.is_empty() {
        out = out.child(row().w_full().flex_wrap().gap(space::S2).children(chips));
    }
    if a.voice.active() {
        let left = format!("{} s", a.voice.left(std::time::Instant::now()));
        out = out.child(
            row()
                .key("assistant-listening")
                .role("status")
                .px(space::S4)
                .gap(space::S4)
                .center_y()
                .child(el().size(8.0, 8.0).radius(4.0).fill(p.danger))
                .child(text(browser_core::voice::LISTENING).font(type_::LABEL).color(p.ink_muted).grow(1.0))
                .child(text(left).font(type_::LABEL).color(p.ink_faint)),
        );
    }
    let sends = match view.will_send.as_slice() {
        [] => "Send carries your question only.".to_owned(),
        parts => {
            let parts: Vec<String> = parts.iter().map(|(label, n)| format!("{label} ({})", file_size(*n as u64))).collect();
            format!("Send carries your question and {}: {} in all.", parts.join(", "), file_size(view.will_send_bytes as u64))
        }
    };
    out.child(
        col()
            .key("assistant-composer")
            .w_full()
            .radius(radius::float())
            .fill(p.card)
            .border(1.0, p.card_edge)
            .shadow(1.0, 4.0, p.lift)
            .pt(space::S5)
            .gap(space::S3)
            .child(el().w_full().px(space::S5).child(field))
            .child(tools.px(space::S3).pb(space::S3)),
    )
    .child(text(sends).font(TextStyle::new(11.0, 400.0).lh(15.0)).color(p.ink_faint).wrap().px(space::S4))
    .children(slash_menu(s, p))
}

fn slash_menu(s: &State, p: &Palette) -> Option<El> {
    let menu = s.slash_menu();
    if menu.is_empty() {
        return None;
    }
    let at = s.assistant.slash_ix.min(menu.len() - 1);
    let rows = menu.into_iter().enumerate().map(|(i, (name, template))| {
        let r = col()
            .key(format!("command-{i}"))
            .role("option")
            .label(name.clone())
            .w_full()
            .px(space::S4)
            .py(space::S3)
            .gap(space::S1)
            .radius(radius::CONTROL)
            .child(text(format!("/{name}")).font(type_::STRONG).color(p.ink).truncate())
            .child(text(template).font(type_::LABEL).color(p.ink_faint).truncate())
            .on_press(move |s: &mut State, _: &mut Tx| s.write_command(&name));
        if i == at { r.fill(p.press) } else { r.hover_fill(p.hover) }
    });
    Some(
        col()
            .key("assistant-commands")
            .role("listbox")
            .w(WIDTH - space::S6)
            .padding(space::S2)
            .radius(radius::float())
            .fill(p.float)
            .border(1.0, p.line)
            .shadow(8.0, 28.0, p.shadow)
            .anchored("assistant-composer", Side::Top, Align::Center, space::S3)
            .anchored_round()
            .transition(menus::pop(Side::Top, Align::Center))
            .child(col().key("assistant-command-rows").w_full().max_h(280.0).scroll(ScrollSpec::default()).children(rows))
            .child(text(SLASH_KEYS).font(type_::LABEL).color(p.ink_faint).px(space::S4).py(space::S2)),
    )
}

/// Hold to talk, with the pointer or with Space or Return while focused; letting go stops.
fn voice(s: &State, p: &Palette) -> El {
    fn holds(ev: &KeyEvent) -> bool {
        matches!(&ev.key, Key::Enter) || matches!(&ev.key, Key::Text(t) if t.as_str() == " ")
    }
    let b = el()
        .key("assistant-voice")
        .role("button")
        .label(browser_core::voice::HOLD)
        .tip(browser_core::voice::HOLD, None)
        .focusable(true)
        .size(size::BUTTON, size::BUTTON)
        .radius(radius::CONTROL)
        .center()
        .on_drag(|s: &mut State, d: &mut Drag, _: &mut Tx| match d.phase {
            Phase::Down => s.voice_press(),
            Phase::Up => s.voice_release(),
            Phase::Move => {}
        })
        .on_key(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            let hold = holds(ev);
            if hold && !s.assistant.voice.active() {
                s.voice_press();
            }
            hold
        })
        .on_key_up(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            let hold = holds(ev);
            if hold {
                s.voice_release();
            }
            hold
        });
    let on = s.assistant.voice.listening();
    let b = if on { b.fill(p.danger) } else { b.hover_fill(p.hover) };
    b.child(glyph("mic", size::ICON, if on { p.card } else { p.ink_muted }))
}

/// Which provider and model answer, with the all-access mark S17 asks for.
fn model_chip(s: &State, p: &Palette) -> El {
    let disk = &s.core.disk;
    let provider = settings::provider(disk);
    let model = settings::models(provider).get(settings::model(disk, provider)).map(|(_, name)| *name);
    let name = match (provider, model) {
        (Provider::ClaudeCli, Some(model)) => format!("Claude Code: {model}"),
        (Provider::CodexCli, _) => "Codex".to_owned(),
        (_, Some(model)) => model.to_owned(),
        (provider, None) => provider.name().to_owned(),
    };
    let all = settings::all_access(disk, provider);
    let name = if all { format!("{name} · {}", settings::ALL_ACCESS) } else { name };
    row()
        .key("assistant-model")
        .role("button")
        .label(format!("Answers come from {name}"))
        .tip("Choose the provider and model", None)
        .focusable(true)
        .h(26.0)
        .shrink()
        .min_w(0.0)
        .mr(space::S2)
        .px(space::S3)
        .gap(space::S1)
        .radius(radius::CONTROL)
        .center_y()
        .hover_fill(p.hover)
        .on_press(model_menu)
        .child(text(name).font(type_::LABEL).color(if all { p.danger } else { p.ink_muted }).truncate().shrink().min_w(0.0))
        .child(glyph("chevrons-up-down", 11.0, p.ink_faint))
}

fn model_menu(s: &mut State, tx: &mut Tx) {
    let disk = &s.core.disk;
    let current = settings::provider(disk);
    let mut entries = vec![Entry::Header("Where questions go".into())];
    entries.extend(offered(current).map(|c| Entry::Item(Item::new(c.key(), c.name()).checked(c == current))));
    let models = settings::models(current);
    if !models.is_empty() {
        entries.extend([Entry::Separator, Entry::Header("Model".into())]);
        let chosen = settings::model(disk, current);
        entries.extend(models.iter().enumerate().map(|(ix, (_, name))| Entry::Item(Item::new(ix.to_string(), *name).checked(ix == chosen))));
    }
    entries.extend([Entry::Separator, Entry::Item(Item::new("settings", "AI Settings…").icon("gear"))]);
    menus::open(s, tx, "assistant-model", Side::Top, Align::End, 240.0, entries, move |s, picked, tx| {
        if picked == "settings" {
            return crate::settings::show(s, Section::Ai, tx);
        }
        match picked.parse::<usize>() {
            Ok(ix) => drop(settings::set_model(&s.core.disk, current, ix)),
            Err(_) => {
                if let Some(choice) = Provider::ALL.into_iter().find(|c| c.key() == picked) {
                    settings::set_provider(&s.core.disk, choice);
                }
            }
        }
        s.assistant.connect = None;
    });
}

/// The providers this build can run, and the one already chosen.
pub fn offered(current: Provider) -> impl Iterator<Item = Provider> {
    Provider::offered().filter(move |c| !c.is_cli() || ai::Cli::available() || *c == current)
}

fn tab_menu(s: &mut State, tx: &mut Tx) {
    let choices = s.model.assistant_tabs(&s.core, |_, t| t.url.clone());
    if choices.is_empty() {
        return s.show_toast("No other tab here can be added");
    }
    let mut entries = vec![Entry::Header("Add a tab".into())];
    entries.extend(choices.iter().enumerate().map(|(ix, c)| {
        let host = browser_core::command::history_detail(&c.url).0;
        let title = if c.awake { format!("{} — {host}", c.title) } else { format!("{} (asleep, open it to add it)", c.title) };
        Entry::Item(Item::new(ix.to_string(), title).enabled(c.awake))
    }));
    menus::open(s, tx, "assistant-tab", Side::Top, Align::Start, 280.0, entries, move |s, picked, _| {
        if let Some(c) = picked.parse::<usize>().ok().and_then(|ix| choices.get(ix)) {
            s.attach_tab(c.key);
        }
    });
}

/// The rest of today's events, one of which the user adds to the question.
pub fn event_menu(s: &mut State, profile: Id, events: &[calendar::Event], tx: &mut Tx) {
    let now = crate::state::now() / 1000;
    let events: Vec<calendar::Event> = calendar::left(events, now).into_iter().cloned().collect();
    if events.is_empty() {
        return s.show_toast(calendar::NONE_LEFT);
    }
    let mut entries = vec![Entry::Header(ADD_EVENT.into())];
    let rows = calendar::agenda(&events, now, crate::native::calendar::utc_offset);
    entries.extend(rows.into_iter().enumerate().map(|(ix, row)| Entry::Item(Item::new(ix.to_string(), format!("{}  {}", row.time, row.title)))));
    menus::open(s, tx, "assistant-event", Side::Top, Align::Start, 300.0, entries, move |s, picked, _| {
        if let Some(event) = picked.parse::<usize>().ok().and_then(|ix| events.get(ix)) {
            s.attach_event(profile, event);
        }
    });
}

// Questions before something leaves the chat or changes the tabs.

pub fn ask_link(s: &mut State, url: Url, tx: &mut Tx) {
    let host = url.host_str().unwrap_or_default().to_owned();
    let entries = vec![
        Entry::Header(format!("Open {host}?")),
        menus::more::words(url.to_string()),
        Entry::Item(Item::new("open", "Open in New Tab").icon("external-link")),
        menus::more::cancel(),
    ];
    menus::open(s, tx, "assistant-composer", Side::Top, Align::Center, WIDTH - space::S6, entries, move |s, picked, _| {
        if picked == "open" {
            s.open_answer_link(&url);
        }
    });
}

pub fn ask_proposal(s: &mut State, space: (bool, store::Id), proposal: Proposal, tx: &mut Tx) {
    let (heading, act, mut lines) = match &proposal {
        Proposal::Groups(_, groups) => {
            let line = |(name, ids): &(String, Vec<store::Id>)| format!("{name}: {} {}", ids.len(), if ids.len() == 1 { "tab" } else { "tabs" });
            ("Sort the tabs into these groups?", "Sort Tabs", groups.iter().map(line).collect::<Vec<_>>())
        }
        Proposal::Titles(renames) => {
            let lines = browser_core::sidebar::retitle_preview(&s.model.tabs, renames);
            ("Rename the pinned tabs?", "Rename", lines.into_iter().map(|(old, new)| format!("{old} → {new}")).collect())
        }
    };
    if lines.is_empty() {
        return s.show_toast("The assistant proposed no change");
    }
    let more = lines.len().saturating_sub(LISTED);
    lines.truncate(LISTED);
    if more > 0 {
        lines.push(format!("and {more} more"));
    }
    *s.toast_slot() = None;
    let entries =
        vec![Entry::Header(heading.into()), menus::more::words(lines.join("\n")), Entry::Item(Item::new("apply", act).icon("check")), menus::more::cancel()];
    menus::open(s, tx, "toolbar", Side::Bottom, Align::Center, 360.0, entries, move |s, picked, _| {
        if picked == "apply" {
            s.apply_proposal(space, &proposal);
        }
    });
}

// Saved chats.

fn chat_list(s: &State, p: &Palette) -> El {
    let a = &s.assistant;
    let (profile, open) = a.session.as_ref().map_or((0, None), |c| (c.profile(), c.chat()));
    let all = s.core.disk.chat_titles(profile).unwrap_or_default();
    if all.is_empty() {
        return centred("history", "No saved chats yet", "A chat is kept on this computer once it has an answer.", p);
    }
    let search = text_input(&a.search, type_::BODY.lh(18.0))
        .key("chat-search")
        .label("Search chats")
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(p.ink)
        .caret_color(p.accent)
        .placeholder("Search chats", p.ink_faint)
        .on_edit(|s: &mut State| &mut s.assistant.search);
    let now = crate::state::now();
    let found = chat::find_chats(&all, &a.search.text);
    let none = found.is_empty().then(|| text("No chats match.").font(type_::LABEL).color(p.ink_faint).px(space::S4));
    let rows = found.into_iter().map(|c| {
        let id = c.id;
        if let Some((_, edit)) = a.renaming.as_ref().filter(|(r, _)| *r == id) {
            let field = text_input(edit, type_::BODY.lh(18.0))
                .key("chat-title")
                .label("Title")
                .single_line()
                .grow(1.0)
                .min_w(0.0)
                .color(p.ink)
                .caret_color(p.accent)
                .on_edit_opt(|s: &mut State| s.assistant.renaming.as_mut().map(|(_, e)| e))
                .on_input_key(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
                    let escape = ev.key == Key::Escape;
                    if escape {
                        s.assistant.renaming = None;
                    }
                    escape
                })
                .on_submit(|s: &mut State, _: &mut Tx| s.rename_chat());
            return row().h(size::BUTTON + space::S4).px(space::S4).radius(radius::row()).fill(p.tile).center_y().child(field);
        }
        let anchor = format!("chat-more-{id}");
        let (title, at) = (c.title.clone(), anchor.clone());
        let r = row()
            .key(format!("chat-{id}"))
            .role("button")
            .label(title.clone())
            .focusable(true)
            .w_full()
            .pl(space::S4)
            .pr(space::S2)
            .py(space::S3)
            .radius(radius::row())
            .center_y()
            .hover_group()
            .on_press(move |s: &mut State, _: &mut Tx| s.open_chat(id))
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(space::S1)
                    .child(text(title.clone()).font(type_::BODY).color(p.ink).truncate())
                    .child(text(browser_core::library::ago(&s.core.disk, c.updated, now)).font(type_::LABEL).color(p.ink_faint)),
            )
            .child(
                button(anchor, "ellipsis", "Chat menu", p)
                    .size(24.0, 24.0)
                    .group_opacity(0.0, 1.0)
                    .on_press(move |s: &mut State, tx: &mut Tx| chat_menu(s, id, title.clone(), at.clone(), tx)),
            );
        if open == Some(id) { r.fill(p.press) } else { r.hover_fill(p.hover) }
    });
    col()
        .grow(1.0)
        .min_h(0.0)
        .gap(space::S4)
        .child(row().h(30.0).px(space::S4).gap(space::S3).radius(radius::row()).fill(p.tile).center_y().child(glyph("search", 14.0, p.ink_faint)).child(search))
        .child(col().key("chat-list").grow(1.0).min_h(0.0).gap(space::S1).scroll(ScrollSpec::default()).children(rows).children(none))
}

fn chat_menu(s: &mut State, id: store::Id, title: String, anchor: String, tx: &mut Tx) {
    let entries = vec![
        Entry::Item(Item::new("rename", "Rename").icon("pencil")),
        Entry::Separator,
        Entry::Item(Item::new("delete", "Delete Chat").icon("trash").destructive()),
    ];
    menus::open(s, tx, anchor, Side::Bottom, Align::End, 180.0, entries, move |s, picked, tx| match picked {
        "rename" => {
            let mut edit = rune::TextEdit::new(title.clone());
            edit.set_selection(0, title.len());
            s.assistant.renaming = Some((id, edit));
            tx.focus_when_shown("chat-title", false);
        }
        "delete" => s.delete_chat(id),
        _ => {}
    });
}
