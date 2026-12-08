// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

use browser_core::extensions::install::access_title;
use browser_core::tabs::TabKey;
use browser_core::tarn_ext::runtime::Reason;
use engine::tarn_ext::PageKind;
use nsh_base::button;
use nsh_core::prelude::*;
use serde_json::{Value, json};
use shield::ShieldLevel;
use store::{Id, Store};
use tarn_nsh_shared::controls::{secure_button, secure_surface};
use tarn_nsh_shared::extensions::{CommandRow, Host, extensions};
use tarn_nsh_shared::motion::Grows;
use tarn_nsh_shared::theme::Secure;

use super::{SHELL, Screen, Ui, glyph_row, label};
use crate::extensions::{MESSAGE, PAGE_FAILED, POPUP_SIZE, POST, PageView, SERVERS, TICK};
use crate::platform::{ext, folders};
use crate::theme::{TEXT_TITLE, TOUCH_TARGET, Theme};

const POPUP_SIZE_DEFAULT: (f32, f32) = (360., 480.);
pub const NO_WORLDS: &str = "Content scripts are not supported by this Android System WebView. Extensions' network rules, pages and storage still work.";

thread_local! {
    static PAGES: RefCell<HashMap<(String, PageKind), ElementRef>> = RefCell::new(HashMap::new());
}

pub(super) fn post(install_id: String, kind: PageKind, json: String) {
    PAGES.with(|p| {
        if let Some(view) = p.borrow().get(&(install_id.clone(), kind)) {
            view.command(POST, json!({ "world": crate::extensions::world(&install_id), "frame": Value::Null, "json": json }));
        }
    });
}

pub(super) fn servers(install_id: &str, servers: Value) {
    PAGES.with(|p| {
        let pages = p.borrow();
        let reached = pages.iter().filter(|((i, kind), _)| i == install_id && browser_core::tarn_ext::servers::reaches_servers(*kind));
        reached.for_each(|(_, view)| view.command(SERVERS, servers.clone()));
    });
}

#[derive(Clone, Copy)]
struct Exts(Ui);

impl Host for Exts {
    type Transport = crate::platform::Transport;
    fn transport() -> crate::platform::Transport {
        crate::platform::Transport
    }
    fn with_store<R>(self, f: impl FnOnce(&Store) -> R) -> R {
        SHELL.with(|s| f(&s.borrow().as_ref().expect("the shell opens with the app").core.disk))
    }
    fn profile(self) -> Option<(Id, String)> {
        self.0.read(|s| {
            let (private, id) = s.model.profile()?;
            let level = s.core.disk.profile(id).ok()?.shield_level;
            browser_core::extensions::may_use(private, s.model.burner_shown(), level).then_some(())?;
            Some((id, s.core.profiles.borrow().get(&(false, id))?.own_store.clone()))
        })
    }
    fn root(self) -> PathBuf {
        self.0.read(|s| s.ext.root.clone())
    }
    fn catalog_dir(self) -> PathBuf {
        self.0.read(|s| s.ext.root.with_file_name("catalog-extensions"))
    }
    fn new_id(self) -> String {
        uuid::Uuid::new_v4().simple().to_string()
    }
    fn ui_locales(self) -> Vec<String> {
        vec![locale().to_string()]
    }
    fn installed(self, profile: Id, install_id: &str, update: bool) {
        self.0.act(|s| {
            s.ext.rt.expect(profile, install_id, if update { Reason::Update } else { Reason::Install });
            Vec::new()
        });
    }
    fn changed(self, profile: Option<Id>) {
        self.0.act(|s| {
            if let Some(profile) = profile {
                s.load_extensions(profile);
            }
            Vec::new()
        });
    }
    fn forget_answers(self, profile: Id, install_id: &str) -> Result<(), String> {
        let mut result = Ok(());
        self.0.act(|s| {
            result = s.forget_site_answers(profile, install_id);
            Vec::new()
        });
        result
    }
    fn has_options(self, profile: Id, install_id: &str) -> bool {
        self.0.read(|s| s.ext.rt.has_options(profile, install_id))
    }
    fn open_options(self, profile: Id, install_id: &str) {
        self.0.act(|s| s.open_options(profile, install_id, PageKind::Options, Instant::now()));
        if self.0.read(|s| s.popup().is_some()) {
            self.0.show(Screen::ExtensionPopup);
        }
    }
    fn notice(self) -> Option<String> {
        (!ext::worlds_supported()).then(|| NO_WORLDS.to_owned())
    }
    fn store_link_allowed(self, tab: TabKey, store_url: &str) -> bool {
        self.0.read(|s| s.store_link_allowed(tab, store_url))
    }
    fn commands(self, profile: Id) -> Vec<(String, String, browser_core::tarn_ext::manifest::Command)> {
        self.0.read(|s| s.ext.rt.commands(profile))
    }
    fn server_grants(self, profile: Id, install_id: &str) -> Option<(Vec<String>, bool)> {
        self.0.read(|s| s.server_grants(profile, install_id))
    }
    fn set_server(self, profile: Id, install_id: &str, server: &str, grant: bool) -> Result<(), String> {
        let mut result = Ok(());
        self.0.act(|s| match s.set_extension_server(profile, install_id, server, grant) {
            Ok(effects) => effects,
            Err(why) => {
                result = Err(why);
                Vec::new()
            }
        });
        result
    }
    const PACKS_FOLDERS: bool = true;
    async fn pick_packed_folder(self) -> Result<Option<Vec<u8>>, String> {
        let Some(grant) = crate::platform::pick_folder().await else { return Ok(None) };
        let synced = super::sync::picked(&grant) || self.0.read_data(|s| browser_core::sync::config(&s.core.disk)).is_some_and(|c| c.folder == grant);
        let packed = blocking(move || {
            let packed = folders::Dir::new(&grant).and_then(|d| d.packed());
            if !synced {
                folders::release(&grant);
            }
            packed
        })
        .await;
        packed.map_err(|e| e.to_string())?.map(Some).map_err(|e| e.to_string())
    }
    fn open_link(self, url: &str) {
        let url = url.to_owned();
        self.0.act(move |s| {
            s.new_tab(Some(&url));
            Vec::new()
        });
        self.0.show(Screen::Browse);
    }
}

pub(super) fn store_link(ui: Ui, key: TabKey, payload: &str) {
    if !ui.read(|s| s.core.admit_store_link(Instant::now())) {
        return;
    }
    let id = match browser_core::extensions::StoreLink::parse(payload) {
        Some(browser_core::extensions::StoreLink::Extension(id)) => id,
        Some(browser_core::extensions::StoreLink::Theme(id)) => return super::appearance::store_link(ui, key, &id),
        None => return,
    };
    match tarn_nsh_shared::extensions::store_link(Exts(ui), key, &id) {
        Ok(()) => ui.show(Screen::Extensions),
        Err(why) => ui.act_on_screen(|s| {
            s.notice = Some(why);
            Vec::new()
        }),
    }
}

pub(super) fn command_rows(ui: Ui) -> Vec<(String, CommandRow)> {
    tarn_nsh_shared::extensions::command_rows(Exts(ui))
}

/// Runs a command bar extension row: an install's options page or command, or the package
/// picker beside the Extensions pane.
pub(super) fn run_row(ui: Ui, row: CommandRow) {
    match row {
        CommandRow::Options(profile, install) => Exts(ui).open_options(profile, &install),
        CommandRow::Command(_, install, name) if name == "_execute_action" => {
            ui.act(|s| s.click_action(&install, Instant::now()));
            let opened = ui.read(|s| s.popup().is_some());
            ui.show(if opened { Screen::ExtensionPopup } else { Screen::Browse });
        }
        CommandRow::Command(_, install, name) => ui.act(|s| s.run_command(&install, &name, Instant::now())),
        CommandRow::Install => {
            ui.show(Screen::Extensions);
            tarn_nsh_shared::extensions::choose_file(Exts(ui));
        }
        CommandRow::Server(_, install) => {
            ui.show(Screen::Extensions);
            tarn_nsh_shared::extensions::add_server_for(Exts(ui), &install);
        }
    }
}

pub(super) fn pane(ui: Ui) -> AnyElement {
    extensions(Exts(ui), ui.settings_folds)
}

/// Registers the frame gate, the UI locale and the timer that stops idle background pages.
pub(super) fn start(ui: Ui) {
    let locale = locale().to_string();
    ui.act(|s| {
        s.ext.locales = vec![locale];
        if let Some(profile) = s.extension_profile() {
            s.load_extensions(profile);
        }
        Vec::new()
    });
    ext::set_gate(Rc::new(move |tab: &str, store: &str, world: &engine::tarn_ext::World, nav: &engine::tarn_ext::FrameNav<'_>| {
        let gated = SHELL.with(|s| {
            let mut shell = s.try_borrow_mut().ok()?;
            let shell = shell.as_mut()?;
            let asked = shell.ext.asks.len();
            let run = shell.gate(tab, store, world, nav, Instant::now());
            Some((run, shell.ext.asks.len() != asked))
        });
        let Some((run, asked)) = gated else { return Vec::new() };
        if asked {
            set_timeout(std::time::Duration::ZERO, move || ui.act(|_| Vec::new()));
        }
        run
    }));
    drop(set_interval(TICK, move || {
        if ui.read(|s| s.has_extensions()) {
            ui.act(|s| s.extensions_tick(Instant::now()));
        }
    }));
}

fn page_view(ui: Ui, page: PageView, hidden: bool) -> impl IntoElement {
    let handle = element_ref();
    PAGES.with(|p| p.borrow_mut().insert((page.install_id.clone(), page.kind), handle));
    let (profile, install_id, kind) = (page.profile, page.install_id.clone(), page.kind);
    let servers_of = install_id.clone();
    let size = signal(POPUP_SIZE_DEFAULT);
    native("tarn.extpage")
        .element_ref(&handle)
        .prop("profile", json!(page.store_id))
        .prop(
            "kind",
            json!(match page.kind {
                PageKind::Background => "background",
                PageKind::Popup => "popup",
                PageKind::Options => "options",
                PageKind::SidePanel => "side panel",
                PageKind::Offscreen => "offscreen",
            }),
        )
        .prop("world", json!(page.world))
        .prop("bootstrap", json!(page.bootstrap))
        .prop("level", json!(page.level))
        .prop("lists", move || json!(ui.read_data(|s| shield::groups::switched_on(|k| s.core.disk.setting(k).ok().flatten()))))
        .prop(SERVERS, move || ui.read_data(|s| s.page_servers_prop(profile, &servers_of, kind)))
        .prop("url", json!(page.url))
        .on_native_event(move |e: &NativeEvent| match &*e.name {
            MESSAGE => ui.act(|s| s.page_message(profile, &install_id, kind, &e.data, Instant::now())),
            PAGE_FAILED => ui.act(|s| s.extension_page_failed(profile, &install_id, kind, Instant::now())),
            POPUP_SIZE if kind == PageKind::Popup => {
                if let Some((w, h)) = e.data.get("text").and_then(serde_json::Value::as_str).and_then(engine::page_scripts::popup_size) {
                    size.set((w as f32, h as f32));
                }
            }
            _ => {}
        })
        .style_with(move |s| match hidden {
            true => s.hidden(),
            false if ui.wide() => s.h(px(size.get().1)).w(px(size.get().0)),
            false => s.h(px(size.get().1)).w_full(),
        })
}

/// The hidden background pages and offscreen documents of the running extensions.
pub(super) fn backgrounds(ui: Ui) -> impl IntoElement {
    let pages = move || ui.read(|s| s.page_views());
    view().hidden().child(each(
        pages,
        |p: &PageView| (p.profile, p.install_id.clone(), p.url.clone()),
        move |item, _| page_view(ui, item.get_untracked(), true),
    ))
}

/// Asks whether an extension's own pages may reach the servers they asked for, one request at a
/// time; dismissing the question answers no.
pub(super) fn servers_prompt(ui: Ui) -> impl IntoElement {
    let asked = computed(move || ui.read(|s| s.servers_ask().cloned()));
    let shown = std::cell::Cell::new(None);
    effect(move || {
        let Some(ask) = asked.get() else { return };
        if shown.replace(Some((ask.profile, ask.request))) == Some((ask.profile, ask.request)) {
            return;
        }
        let options = nsh_base::alert_dialog()
            .title(ask.title)
            .description(ask.detail)
            .cancel("deny", "Don\u{2019}t Allow")
            .action("allow", "Allow")
            .close_on_escape(true);
        tarn_nsh_shared::confirm::ask_in(Some(ui.confirmations), options, true, move |answer| {
            let allow = answer.as_deref() == Some("allow");
            ui.act(|s| s.answer_servers(ask.profile, ask.request, allow, Instant::now()));
        });
    });
    view().hidden()
}

/// The action popup, in a sheet with its title and Done.
pub(super) fn popup(ui: Ui) -> impl IntoElement {
    let shown = computed(move || ui.read(|s| s.popup()).filter(|_| ui.screen.get() == Screen::ExtensionPopup));
    tarn_nsh_shared::motion::presence_with(
        move || shown.get(),
        move |_| ui.read(|s| s.model.private()),
        move |current, fade| {
            let leaving = move || shown.with(Option::is_none);
            view()
                .flex_1()
                .flex_col()
                .style_when(leaving, |s| s.absolute().inset_0())
                .pointer_events(move || if leaving() { PointerEvents::None } else { PointerEvents::Auto })
                .bind_motion(&fade)
                .child(dynamic(move || {
                    let page = current.get();
                    untracked(|| {
                        crate::ui::surface(Theme::radius_card())
                            .flex_1()
                            .mx_2()
                            .mt_1()
                            .mb_2()
                            .overflow_hidden()
                            .grows(tarn_nsh_shared::motion::Grow::from_press())
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .pl_4()
                                    .pr_2()
                                    .pt_2()
                                    .child(label(page.title.clone()).flex_1().font_weight(FontWeight::BOLD))
                                    .child(
                                        button()
                                            .accessibility_label("Done")
                                            .h(px(TOUCH_TARGET))
                                            .px_3()
                                            .justify_center()
                                            .on_press(move || close(ui))
                                            .child(text("Done").text_size(px(TEXT_TITLE)).font_weight(FontWeight::SEMIBOLD).text_color(Theme::accent_text)),
                                    ),
                            )
                            .child(page_view(ui, page, false))
                    })
                }))
        },
    )
}

/// An extension's sign-in sheet over the window: the page's site and title with Cancel, and the
/// page in a view of the extension's profile that stops at its redirect without loading it.
pub(super) fn sign_in(ui: Ui) -> impl IntoElement {
    let open = computed(move || ui.read(|s| s.ext.auth.as_ref().map(|a| (a.profile, a.request))));
    dynamic(move || open.get().map(|(profile, _)| untracked(|| sign_in_sheet(ui, profile))))
}

fn sign_in_sheet(ui: Ui, profile: Id) -> View {
    let auth = computed(move || ui.read(|s| s.ext.auth.clone()));
    let props = computed(move || ui.read_data(|s| s.profile_props_of(false, profile)));
    let handle = element_ref();
    let site = move || {
        let url = auth.get().and_then(|a| url::Url::parse(&a.url).ok());
        let (host, insecure) = url.map(|u| browser_core::command::address(&u)).unwrap_or_default();
        if insecure { format!("Not Secure \u{2014} {host}") } else { host }
    };
    let title = move || auth.get().map(|a| browser_core::text::bounded_title(&a.title)).unwrap_or_default();
    let page = native("tarn.webview")
        .element_ref(&handle)
        .prop("tab", json!("signIn"))
        .prop("profile", move || json!(props.get().map(|p| p.profile)))
        .prop("level", move || json!(props.get().map_or(ShieldLevel::Lockdown, |p| p.level).as_str()))
        .prop("levels", move || json!(props.get().map(|p| p.levels)))
        .prop("lists", move || json!(props.get().map(|p| p.lists).unwrap_or_default()))
        .prop("safeBrowsing", move || json!(props.get().is_none_or(|p| p.safe_browsing)))
        .prop("dark", move || json!(!Theme::is_light()))
        .prop("authRedirect", move || json!(auth.get().map(|a| a.redirect)))
        .prop("load", move || auth.get().map_or(Value::Null, |a| json!({ "url": a.load.url, "seq": a.load.seq, "opener": a.load.opener })))
        .prop("active", json!(true))
        .on_native_event(move |e: &NativeEvent| match (&*e.name, e.data.get("id").and_then(Value::as_u64)) {
            ("prompt", Some(id)) => handle.command("answer", json!({ "id": id, "accept": false })),
            _ => ui.act(|s| s.auth_event(&e.name, &e.data, Instant::now())),
        })
        .flex_1();
    view()
        .test_id("sign-in")
        .absolute()
        .inset_0()
        .z_index(4)
        .pt_safe_area()
        .pb_safe_area()
        .bg(Theme::surface)
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .pl_4()
                .pr_2()
                .min_h(px(TOUCH_TARGET))
                .child(
                    view()
                        .flex_1()
                        .child(
                            label(site)
                                .font_weight(FontWeight::SEMIBOLD)
                                .number_of_lines(1)
                                .text_color(move || if site().starts_with("Not Secure") { Secure::warning() } else { Secure::text() }),
                        )
                        .child(super::caption(title).number_of_lines(1)),
                )
                .child(
                    button()
                        .accessibility_label("Cancel")
                        .h(px(TOUCH_TARGET))
                        .px_3()
                        .justify_center()
                        .on_press(move || ui.act(|s| s.finish_auth(None, Instant::now())))
                        .child(text("Cancel").text_size(px(TEXT_TITLE)).text_color(Theme::accent_text)),
                ),
        )
        .child(page)
}

pub(super) fn close(ui: Ui) {
    ui.act(|s| s.close_popup());
    ui.show(Screen::Browse);
}

/// The menu entries of the extensions with an action, with their badge.
pub(super) fn actions(ui: Ui) -> impl IntoElement {
    dynamic(move || {
        let items = ui.read(|s| s.action_items());
        (!items.is_empty()).then(|| {
            let rows = items.into_iter().map(|item| {
                let id = item.install_id.clone();
                let badge = item.state.badge_text.clone();
                glyph_row(tarn_nsh_shared::icons::BRACES, item.state.title.clone(), move || {
                    ui.act(|s| s.click_action(&id, Instant::now()));
                    let opened = ui.read(|s| s.popup().is_some());
                    ui.show(if opened { Screen::ExtensionPopup } else { Screen::Browse });
                })
                .child((!badge.is_empty()).then(|| {
                    let color = item.state.badge_color.map_or_else(Theme::accent, |[r, g, b, a]| Rgba {
                        r: f32::from(r) / 255.,
                        g: f32::from(g) / 255.,
                        b: f32::from(b) / 255.,
                        a: f32::from(a) / 255.,
                    });
                    view().px_2().rounded_full().bg(color).child(text(badge).text_size(px(12.)).text_color(Theme::on_fill(color)))
                }))
                .into_element()
            });
            tarn_nsh_shared::controls::group().overflow_hidden().child(view().mb(px(-1.)).children(rows)).into_element()
        })
    })
}

/// The per-site question over its tab: Allow Once, Always Allow, Deny, Never.
pub(super) fn ask(ui: Ui) -> Option<View> {
    let ask = ui.read(|s| s.active_ask().cloned())?;
    let answer = move |allow: bool, remember: bool| move || ui.act(|s| s.answer_ask(allow, remember, Instant::now()));
    Some(
        secure_surface(Theme::radius_panel())
            .flex_col()
            .gap_3()
            .p_4()
            .m_3()
            .shadow(Theme::elevation(4., 14.))
            .child(text(access_title(&ask.name, &ask.badge, &ask.host)).font_weight(FontWeight::SEMIBOLD).text_color(Secure::text))
            .child(text("Allow Once lasts an hour or until you close this tab.").text_color(Secure::muted))
            .child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .gap_2()
                    .child(secure_button("Allow Once", answer(true, false), true))
                    .child(secure_button("Always Allow", answer(true, true), false))
                    .child(secure_button("Deny", answer(false, false), false))
                    .child(secure_button("Never", answer(false, true), false)),
            ),
    )
}
