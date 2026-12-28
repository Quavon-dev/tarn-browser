// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The easels of the profile in front as a panel, and the hidden view that takes live clips again
//! (S35): in the profile's own store with its Shield rules, only while the easels are open.

use browser_core::easel::{self, CLIP_WIDTH, EMPTY, EMPTY_EASEL, INTRO, KEEP_LIVE, PRIVATE, REFRESH, Refresh, STOP_LIVE};
use browser_core::toast::Tone;
use serde_json::{Value, json};
use store::{EASEL_CANVAS, Easel, EaselItem, EaselItemKind, Id};
use url::Url;

use crate::assistant::level_in;
use crate::data::Platform;
use crate::hidden::{self, Commands, Hidden, Seen};
use crate::panels::{act, danger, does};
use crate::session::{Out, Session, show};
use crate::shell::Shell;

pub(crate) const ID: &str = "easels";
/// How the hidden view's name starts, before its run's number.
pub(crate) const VIEW: &str = "live:";
/// How far a card goes for those who move it without dragging.
const STEP: f64 = 80.;

pub(crate) struct Live {
    refresh: Refresh,
    view: hidden::Run,
    /// The picture that is made small off the shell's thread.
    taken: Option<Url>,
}

/// The profile whose easels show: none in a private space or a burner tab.
fn profile<D: Platform>(s: &Shell<D>) -> Option<Id> {
    s.model.profile().filter(|(private, _)| !private).map(|(_, id)| id)
}

fn easels<D: Platform>(s: &Shell<D>, profile: Id) -> Vec<Easel> {
    s.core.disk.easels(profile).unwrap_or_default()
}

/// The easel shown: the chosen one, or the one used last.
fn shown<D: Platform>(s: &Shell<D>, profile: Id, chosen: Option<Id>) -> Option<Easel> {
    let all = easels(s, profile);
    all.iter().find(|e| Some(e.id) == chosen).or_else(|| all.first()).cloned()
}

fn item<D: Platform>(s: &Shell<D>, call: &Value) -> Option<(Id, EaselItem)> {
    let (profile, id) = (profile(s)?, call["id"].as_i64()?);
    let all = easels(s, profile).into_iter().flat_map(|e| s.core.disk.easel_items(profile, e.id).unwrap_or_default());
    all.into_iter().find(|i| i.id == id).map(|i| (profile, i))
}

fn asks(label: &str, glyph: &str, field: &str, call: Value) -> Value {
    json!({ "label": label, "glyph": glyph, "form": { "label": field, "value": "" }, "call": call })
}

pub(crate) fn part<D: Platform>(s: &Shell<D>, chosen: Option<Id>) -> Value {
    let page = |empty: Option<&str>, acts: Vec<Value>, choices: Vec<Value>, easel: Value| json!({ "id": ID, "title": "Easels", "note": INTRO, "empty": empty, "acts": acts, "easels": choices, "easel": easel });
    let Some(profile) = profile(s) else { return page(Some(PRIVATE), Vec::new(), Vec::new(), Value::Null) };
    let new = asks("New Easel", "plus", "Easel name", does("easelNew", json!({})));
    let Some(easel) = shown(s, profile, chosen) else { return page(Some(EMPTY), vec![new], Vec::new(), Value::Null) };
    let all = easels(s, profile);
    let choices =
        all.iter().filter(|_| all.len() > 1).map(|e| json!({ "label": e.title, "on": e.id == easel.id, "call": does("easelChoose", json!({ "id": e.id })) }));
    let items = s.core.disk.easel_items(profile, easel.id).unwrap_or_default();
    let refresh = items.iter().any(|i| i.live).then(|| act(REFRESH, "reload", does("easelRefresh", json!({}))));
    let delete = danger(act(&format!("Delete {}", easel.title), "trash", does("easelDelete", json!({ "id": easel.id }))));
    let note = asks("Add Note", "pencil", "Write a note", does("easelNote", json!({})));
    let board = json!({
        "title": easel.title,
        "more": format!("Actions for {}", easel.title),
        "acts": refresh.into_iter().chain([delete]).collect::<Vec<_>>(),
        "canvas": [EASEL_CANVAS.0, EASEL_CANVAS.1],
        "items": items.iter().map(|i| card(s, i)).collect::<Vec<_>>(),
    });
    page(items.is_empty().then_some(EMPTY_EASEL), vec![note, new], choices.collect(), board)
}

fn card<D: Platform>(s: &Shell<D>, item: &EaselItem) -> Value {
    let named = |name: &str, more: Value| {
        let mut call = does(name, more);
        call["id"] = json!(item.id);
        call
    };
    let clip = item.kind == EaselItemKind::Clip;
    let name = if clip { browser_core::command::display_host(&item.url) } else { "Note".to_owned() };
    let mut acts = Vec::new();
    if clip {
        let mut live = act(if item.live { STOP_LIVE } else { KEEP_LIVE }, "zap", named("easelLive", json!({ "on": !item.live })));
        live["on"] = json!(item.live);
        acts.extend([live, act("Open Page", "arrow-up-right", named("easelOpen", json!({})))]);
    }
    acts.push(act("Remove", "close", named("easelRemove", json!({}))));
    let told = if clip { name.clone() } else { format!("{name}: {}", item.text.chars().take(40).collect::<String>()) };
    for act in &mut acts {
        act["spoken"] = json!(format!("{}, {told}", act["label"].as_str().unwrap_or_default()));
    }
    let moves = [("Move Left", -STEP, 0.), ("Move Right", STEP, 0.), ("Move Up", 0., -STEP), ("Move Down", 0., STEP)];
    let (x, y, width, height) = item.frame;
    json!({
        "key": item.id.to_string(), "name": name, "frame": [x, y, width, height],
        "text": (!clip).then_some(&item.text),
        "image": clip.then(|| format!("clip:{}#{}", item.id, s.clips.get(&item.id).copied().unwrap_or_default())),
        "busy": s.live.as_ref().is_some_and(|live| live.refresh.item() == Some(item.id)),
        "acts": acts,
        "move": named("easelMove", json!({})),
        "moves": moves.map(|(label, x, y)| json!({ "label": label, "call": named("easelMove", json!({ "x": x, "y": y })) })),
    })
}

pub(crate) fn question<D: Platform>(s: &Shell<D>, call: &Value) -> Option<(String, &'static str, &'static str)> {
    let easel = easels(s, profile(s)?).into_iter().find(|e| call["id"] == e.id)?;
    Some((format!("Delete {}?", easel.title), "Its notes and clips are removed from this profile.", "Delete"))
}

/// Runs a `panelAct` of the easels; `chosen` is the easel the panel shows.
pub(crate) fn run<D: Platform>(session: &mut Session<D>, name: &str, call: &Value) -> Out {
    let Some(open) = session.panel.as_mut().filter(|open| open.id == ID) else { return Out::default() };
    let s = &mut session.shell;
    let Some(profile) = profile(s) else { return Out::default() };
    let easel = shown(s, profile, open.easel).map(|e| e.id);
    let text = call["text"].as_str().unwrap_or_default();
    let done = match name {
        "easelChoose" => {
            let next = easels(s, profile).into_iter().map(|e| e.id).find(|id| call["id"] == *id);
            open.easel = next;
            s.refresh_easel(profile, next);
            Ok(())
        }
        "easelNew" => match s.core.disk.save_easel(profile, None, text) {
            Ok(made) => {
                open.easel = Some(made.id);
                s.refresh_easel(profile, None);
                Ok(())
            }
            Err(_) if text.trim().is_empty() => Err("Name the easel.".to_owned()),
            Err(_) => Err("The easel could not be made.".to_owned()),
        },
        "easelDelete" => {
            let next = call["id"].as_i64().unwrap_or_default();
            s.live = None;
            open.easel = None;
            s.core.disk.delete_easel(profile, next).map_err(|_| "The easel could not be deleted.".to_owned())
        }
        "easelNote" => match easel {
            Some(easel) => easel::add_note(&s.core.disk, profile, easel, text).map(|_| ()),
            None => Ok(()),
        },
        "easelRefresh" => {
            s.refresh_easel(profile, easel);
            Ok(())
        }
        _ => {
            let Some((_, item)) = item(s, call) else { return Out::default() };
            match name {
                "easelLive" => easel::set_live(&s.core.disk, profile, item.id, call["on"] == true).map_err(str::to_owned),
                "easelOpen" => {
                    return session
                        .done(|s| {
                            s.new_tab(Some(&item.url));
                        })
                        .ask(show("page"));
                }
                "easelRemove" => s.core.disk.delete_easel_item(profile, item.id).map_err(|_| "The item could not be removed.".to_owned()),
                "easelMove" => {
                    let by = |name: &str| call[name].as_f64().filter(|v| v.is_finite()).unwrap_or_default() as f32;
                    let to = easel::moved(item.frame, (by("x"), by("y")));
                    s.core.disk.move_easel_item(profile, item.id, to).map_err(|_| "The item could not be moved.".to_owned())
                }
                _ => Ok(()),
            }
        }
    };
    if let Err(why) = done {
        s.toast_as(Tone::Warning, why);
    }
    Out::screen(Vec::new())
}

/// Takes the live clips of the easel just opened again.
pub(crate) fn opened<D: Platform>(session: &mut Session<D>) {
    if session.panel.as_ref().is_some_and(|open| open.id == ID)
        && let Some(profile) = profile(&session.shell)
    {
        let easel = shown(&session.shell, profile, None).map(|e| e.id);
        session.shell.refresh_easel(profile, easel);
    }
}

/// Ends a refresh with the easels, and starts the timer of a page whose load just began.
pub(crate) fn follow<D: Platform>(session: &mut Session<D>) -> Option<Value> {
    let open = session.panel.as_ref().is_some_and(|open| open.id == ID);
    let s = &mut session.shell;
    let here = profile(s).filter(|_| open);
    s.live.take_if(|live| Some(live.view.profile) != here);
    s.live.as_mut()?.view.timer(json!({ "do": "liveLate" }))
}

impl<D: Platform> Shell<D> {
    fn refresh_easel(&mut self, profile: Id, easel: Option<Id>) {
        self.live = None;
        let core = &self.core;
        let Some((refresh, url)) = easel.and_then(|easel| Refresh::start(&core.disk, profile, easel, |u| level_in(core, false, profile, u))) else { return };
        let Some(props) = self.profile_props_of(false, profile) else { return };
        let ticket = self.next_seq();
        self.live = Some(Live { refresh, view: hidden::Run::new(ticket, profile, props.profile, String::new()), taken: None });
        self.live_page(Some(url));
    }

    fn live_page(&mut self, next: Option<Url>) {
        let Some(url) = next else {
            self.live = None;
            return;
        };
        if let Some(live) = &mut self.live {
            live.view.turn();
            live.view.opener = url.to_string();
            live.taken = None;
        }
        self.live_load(&url);
    }

    fn live_load(&mut self, url: &Url) {
        let seq = self.next_seq();
        let core = &self.core;
        let Some(live) = &mut self.live else { return };
        if !Refresh::may_load(url, |u| level_in(core, false, live.view.profile, u)) {
            return self.live_skip();
        }
        live.view.load(url, seq);
    }

    fn live_skip(&mut self) {
        if let Some(next) = self.live.as_mut().map(|live| live.refresh.skipped()) {
            self.live_page(next);
        }
    }

    /// The page `call`'s timer belongs to had its time.
    pub(crate) fn live_late(&mut self, call: &Value) {
        if self.live.as_ref().is_some_and(|live| live.view.late(call)) {
            self.live_skip();
        }
    }

    pub(crate) fn live_view(&self) -> Option<Hidden> {
        let run = &self.live.as_ref()?.view;
        Some(run.view(VIEW, self.profile_props_of(false, run.profile)?))
    }

    /// What the hidden view named `name` reports; the commands it gets back.
    pub(crate) fn live_event(&mut self, name: &str, event: &str, data: &Value) -> Commands {
        if let Some(refused) = hidden::refusal(event, data) {
            return refused;
        }
        let seq = self.next_seq();
        let Some(live) = self.live.as_mut().filter(|live| live.view.is(VIEW, name)) else { return Vec::new() };
        match live.view.seen(event, data, &["snapshotRect"]) {
            Seen::Nothing => {}
            Seen::Shown(shown) => {
                live.view.ask(seq);
                live.taken = Some(shown);
                return vec![("snapshotRect", json!({ "seq": seq, "fullPage": true }))];
            }
            Seen::Answered => {
                let Some(shown) = live.taken.take() else { return Vec::new() };
                let (ticket, page, png) = (live.view.ticket, live.view.page, data["png"].as_str().map(str::to_owned));
                self.off_thread(move || {
                    let small = png.and_then(|png| engine::still::fit(&png, (2 * CLIP_WIDTH as u32, u32::MAX)));
                    move |s: &mut Shell<D>| s.live_taken((ticket, page), &shown, small.as_deref())
                });
            }
            Seen::Again(url) => self.live_load(&url),
            Seen::Failed => self.live_skip(),
        }
        Vec::new()
    }

    fn live_taken(&mut self, of: (u64, u64), shown: &Url, png: Option<&str>) {
        let core = &self.core;
        let Some(live) = self.live.as_mut().filter(|live| (live.view.ticket, live.view.page) == of) else { return };
        let item = live.refresh.item();
        let next = live.refresh.taken(&core.disk, shown, |u| level_in(core, false, live.view.profile, u), png);
        if let Some(item) = item {
            *self.clips.entry(item).or_default() += 1;
        }
        self.live_page(next);
    }

    /// The picture of a clip of the profile in front.
    pub(crate) fn clip_image(&self, id: &str) -> Option<Vec<u8>> {
        self.core.disk.easel_image(profile(self)?, id.parse().ok()?).ok()?
    }
}
