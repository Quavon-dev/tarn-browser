// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use browser_core::settings_layout::Fold;
use ui::controls::{empty_state, last_row, leading_icon, row_action};

const OFF: &str = "Extension downloads are off in Protection › Connections Tarn makes.";

impl SettingsWindow {
    pub(super) fn extensions(&self, s: Snapshot, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if !s.extensions_allowed {
            return div().pt_6().child(empty_state(Icon::Lock, "Extensions are off in private and Lockdown profiles.")).into_any_element();
        }
        let mut page = div();
        if cfg!(windows) {
            page = page.child(note("Windows runs Chrome Manifest V3 extensions that stay within the subset Tarn supports; an extension that asks for more is refused when you add it, and Safari extensions are not available here."));
        }
        page = self.extension_notices(page, &s, cx);
        if let Some(sheet) = s.store_sheet {
            return self.store_confirm(page, sheet, cx);
        }
        if let Some(c) = s.consent {
            return self.consent_confirm(page, c, cx);
        }
        page = self.extension_progress(page, &s, cx);
        let access = self.extension_access(&s, cx);
        let installed = self.installed_extensions(s.extensions, window, cx);
        let downloads = s.extension_downloads;
        let add = self.add_extension(downloads, window, cx);
        page = page.child(section("Installed")).child(installed).child(section("Add")).child(add);
        if !downloads {
            page = page.child(note("Extension downloads are off in Protection › Connections Tarn makes; installing from a file still works."));
        }
        let official = (crate::extensions::catalog_configured() && !self.folded(Fold::OfficialExtensions))
            .then(|| self.official_extensions(s.catalog, downloads, cx).into_any_element());
        page = page
            .child(section("More"))
            .child(self.folds(
                SettingsPane::Extensions,
                crate::extensions::catalog_configured()
                    .then(|| FoldRow::Fold(Fold::OfficialExtensions, Icon::ShieldCheck, None, official))
                    .into_iter()
                    .chain([FoldRow::Fold(
                Fold::ExtensionAccess,
                Icon::Lock,
                None,
                (!self.folded(Fold::ExtensionAccess)).then(|| div().pt_2().child(access).child(note("Extensions run in tabs of this profile only (on macOS, one that needs more than Tarn's own extension support, or was added with an earlier version of Tarn, runs in WebKit tabs only; removing and adding it again moves an earlier one that Tarn's support covers, without its data, and leaves one that needs more in WebKit tabs), never in the private space or in Lockdown profiles, and never on sites set to Lockdown. An extension that may not use every site asks for each site when it first meets it. Open pages reload when an extension is turned on or off.")).into_any_element()),
                    )])
                    .collect(),
                cx,
            ));
        page.into_any_element()
    }

    fn extension_notices(&self, mut page: Div, s: &Snapshot, cx: &mut Context<Self>) -> Div {
        if s.all_sites_notice {
            page = page.child(
                group().child(
                    row(true)
                        .child(text_block(
                            "Extensions you had turned on keep access to every site they list",
                            "Their \u{201C}Allow on every site\u{201D} switch is on. Turn it off to be asked per site instead.",
                        ))
                        .child(
                            button("all-sites-notice", "OK", false)
                                .on_click(cx.listener(|this, _, _, cx| this.with_browser(cx, |b, _, cx| b.dismiss_all_sites_notice(cx)))),
                        ),
                ),
            );
        }
        if !s.extension_notices.is_empty() {
            let mut list = group();
            for (ix, n) in s.extension_notices.iter().enumerate() {
                list = list.child(row(ix == 0).child(div().flex_1().text_color(Theme::warning()).child(n.clone())));
            }
            page = page.child(
                list.child(
                    row(false).child(div().flex_1()).child(
                        button("extension-notices", "Dismiss", false)
                            .on_click(cx.listener(|this, _, _, cx| this.with_browser(cx, |b, _, cx| b.dismiss_extension_notices(cx)))),
                    ),
                ),
            );
        }
        page
    }

    fn store_confirm(&self, page: Div, sheet: (crate::extensions::StoreToken, String, Vec<String>), cx: &mut Context<Self>) -> AnyElement {
        let (token, title, lines) = sheet;
        let card = group()
            .child(row(true).child(text_block(title, "From Tarn's signed official catalog.")))
            .children(lines.into_iter().map(|l| row(false).child(div().flex_1().child(l))))
            .child(
                row(false)
                    .child(div().flex_1())
                    .child(
                        button("store-cancel", "Cancel", true)
                            .on_click(cx.listener(|this, _, _, cx| this.with_browser(cx, |b, _, cx| b.cancel_store_offer(cx)))),
                    )
                    .child(button("store-install", "Install", false).on_click(cx.listener(move |this, _, _, cx| {
                        let token = token.clone();
                        this.with_browser(cx, move |b, _, cx| b.confirm_store_offer(&token, cx))
                    }))),
            );
        page.child(section("Confirm")).child(card).into_any_element()
    }

    fn consent_confirm(&self, page: Div, c: crate::extensions::Consent, cx: &mut Context<Self>) -> AnyElement {
        let list = |title: &'static str, items: &[String]| {
            (!items.is_empty()).then(|| text_block(title, items.iter().map(|i| crate::extensions::shown(i)).collect::<Vec<_>>().join(", ")))
        };
        let mut card = group()
            .child(row(true).child(text_block(format!("Install {} {}?", c.name, c.version), format!("The extension's own words. Source: {}", c.badge))))
            .children(list("Permissions", &c.apis).map(|d| row(false).child(d)))
            .children(list("Optional permissions", &c.optional_apis).map(|d| row(false).child(d)))
            .children(list("Sites it asks for (you are asked per site)", &c.hosts).map(|d| row(false).child(d)))
            .children(list("Optional sites", &c.optional_hosts).map(|d| row(false).child(d)))
            .children(list("Lists as optional, which Tarn never grants", &c.ungranted).map(|d| row(false).child(d)))
            .children(list("Changes", &c.changes).map(|d| row(false).child(d)));
        if c.active_tab {
            card = card.child(row(false).child(note("Clicking its toolbar button gives it the page you are on, in that tab.").p_0()));
        }
        if c.switches {
            card = card.child(row(false).child(note(browser_core::tarn_ext::SWITCH_NOTE).p_0()));
        }
        if c.unreviewed {
            card = card.child(row(false).child(div().flex_1().text_color(Theme::warning()).child(crate::extensions::UNREVIEWED)));
        }
        card = card.child(
            row(false)
                .child(div().flex_1())
                .child(
                    button("consent-cancel", "Cancel", true)
                        .on_click(cx.listener(|this, _, _, cx| this.with_browser(cx, |b, _, cx| b.cancel_extension_install(cx)))),
                )
                .child(
                    button("consent-install", "Install", false)
                        .on_click(cx.listener(|this, _, _, cx| this.with_browser(cx, |b, _, cx| b.confirm_extension_install(cx)))),
                ),
        );
        page.child(section("Confirm")).child(card).into_any_element()
    }

    fn extension_progress(&self, mut page: Div, s: &Snapshot, cx: &mut Context<Self>) -> Div {
        if !s.extension_choice.is_empty() {
            let mut list = group().child(row(true).child(label("The release offers several packages. Pick the one for Chromium or Safari:")));
            for (ix, name) in s.extension_choice.iter().enumerate() {
                list = list.child(
                    row(false).child(label(name.clone())).child(
                        button(("extension-asset", ix), "Install", false)
                            .on_click(cx.listener(move |this, _, _, cx| this.with_browser(cx, move |b, _, cx| b.choose_extension_asset(ix, cx)))),
                    ),
                );
            }
            list = list.child(
                row(false).child(div().flex_1()).child(
                    button("extension-asset-cancel", "Cancel", true)
                        .on_click(cx.listener(|this, _, _, cx| this.with_browser(cx, |b, _, cx| b.cancel_extension_install(cx)))),
                ),
            );
            page = page.child(list);
        }
        if let Some(busy) = s.extension_busy.clone() {
            page = page.child(
                group().child(
                    row(true).child(label(busy)).child(
                        button("install-cancel", "Cancel", false)
                            .on_click(cx.listener(|this, _, _, cx| this.with_browser(cx, |b, _, cx| b.cancel_extension_install(cx)))),
                    ),
                ),
            );
        }
        page
    }

    fn extension_access(&self, s: &Snapshot, cx: &mut Context<Self>) -> Div {
        group()
            .child(self.pref_row(
                true,
                Pref::ExtensionsEverySite,
                "Allow extensions on every site",
                if cfg!(windows) {
                    "Official extensions read and change every site they list without asking. Unverified extensions always ask per site."
                } else {
                    "App and official extensions read and change every site they list without asking. Unverified extensions always ask per site."
                },
                s.prefs.get(Pref::ExtensionsEverySite),
                cx,
            ).when(!cfg!(target_os = "macos"), last_row))
            .when(cfg!(target_os = "macos"), |g| {
                g.child(last_row(self.pref_row(
                    false,
                    Pref::ExtensionsBitwarden,
                    "Bitwarden integration",
                    "Lets Bitwarden's app extension unlock with Touch ID through the Bitwarden app, use the clipboard and offer passkeys on sites. Off, it runs like any other app extension.",
                    s.prefs.get(Pref::ExtensionsBitwarden),
                    cx,
                )))
            })
    }

    /// The servers an install's own pages may reach, each with Remove, and the controls that add one.
    fn extension_servers(&self, ix: usize, id: &str, name: &str, (granted, every): (Vec<String>, bool), window: &Window, cx: &mut Context<Self>) -> Div {
        use browser_core::tarn_ext::servers::{self, EVERY};
        let small = || div().text_size(px(TEXT_SMALL)).text_color(Theme::muted());
        let mut list = div().flex().flex_col().gap_1().child(small().child(if granted.is_empty() {
            "Its own pages reach no server beyond what sites allow them."
        } else {
            "Servers its own pages may reach:"
        }));
        for (j, server) in granted.iter().enumerate() {
            let shown = if server == EVERY { "Every server, including those on your network".to_owned() } else { server.clone() };
            let (id, server) = (id.to_owned(), server.clone());
            list = list.child(div().flex().items_center().gap_2().child(div().flex_1().min_w_0().text_size(px(TEXT_SMALL)).child(shown)).child(
                row_action(gpui::ElementId::Name(format!("extension-server-remove-{ix}-{j}").into()), Icon::Close, "Remove").on_click(cx.listener(
                    move |this, _, _, cx| {
                        let (id, server) = (id.clone(), server.clone());
                        this.with_browser(cx, move |b, _, cx| b.set_extension_server(&id, &server, false, cx))
                    },
                )),
            ));
        }
        let mut controls = div().flex().items_center().gap_2();
        let open = self.server_for.as_deref() == Some(id);
        if open {
            let focused = self.server_input.focus_handle(cx).is_focused(window);
            controls = controls
                .child(field(focused).flex_1().py_0p5().child(self.server_input.clone()))
                .child(button(("extension-server-add", ix), "Add", false).on_click(cx.listener(|this, _, _, cx| this.add_server(cx))))
                .child(button(("extension-server-cancel", ix), "Cancel", true).on_click(cx.listener(|this, _, _, cx| this.close_server_field(cx))));
        } else {
            let install = id.to_owned();
            controls = controls.child(
                row_action(("extension-server-new", ix), Icon::Plus, "Add Server\u{2026}")
                    .on_click(cx.listener(move |this, _, window, cx| this.show_server_field(install.clone(), window, cx))),
            );
        }
        if every && !open && !granted.iter().any(|s| s == EVERY) {
            let (question, detail) = servers::question(name, &[EVERY.to_owned()]);
            let install = id.to_owned();
            controls = controls.child(row_action(("extension-server-every", ix), Icon::Globe, "Allow Every Server\u{2026}").on_click(cx.listener(
                move |this, _, window, cx| {
                    let install = install.clone();
                    this.ask(&question, Some(&detail), &["Allow"], window, cx, move |this, _, cx| {
                        this.with_browser(cx, move |b, _, cx| b.set_extension_server(&install, EVERY, true, cx))
                    });
                },
            )));
        }
        list.child(controls)
    }

    pub(crate) fn show_server_field(&mut self, install: String, window: &mut Window, cx: &mut Context<Self>) {
        self.server_for = Some(install);
        self.server_input.update(cx, |input, cx| input.set_text("", cx));
        window.focus(&self.server_input.focus_handle(cx));
        cx.notify();
    }

    pub(super) fn close_server_field(&mut self, cx: &mut Context<Self>) {
        self.server_for = None;
        cx.notify();
    }

    pub(super) fn add_server(&mut self, cx: &mut Context<Self>) {
        let server = self.server_input.read(cx).text().trim().to_owned();
        if server.is_empty() {
            return;
        }
        let Some(install) = self.server_for.take() else { return };
        self.with_browser(cx, move |b, _, cx| b.set_extension_server(&install, &server, true, cx));
    }

    fn installed_extensions(&self, extensions: Vec<crate::extensions::Row>, window: &Window, cx: &mut Context<Self>) -> Div {
        if extensions.is_empty() {
            let text = if cfg!(windows) {
                "No extensions yet. Add one below from GitHub, the Chrome Web Store, a file or the official list."
            } else {
                "No extensions yet. Apps with a Safari web extension, such as Bitwarden from the Mac App Store, appear here."
            };
            empty_state(Icon::Braces, text)
        } else {
            let mut list = group();
            for (ix, e) in extensions.into_iter().enumerate() {
                let on = e.enabled;
                let (install_id, app_path) = (e.install_id.clone(), e.app_path.clone());
                let mut actions = div().flex().flex_wrap().items_center().gap_2();
                if let (Some(all), Some(id)) = (e.all_sites, e.install_id.clone()) {
                    actions = actions.child(
                        tab_stop(div().id(("extension-all", ix)))
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .cursor_pointer()
                            .text_size(px(TEXT_SMALL))
                            .child(switch(all))
                            .child("Every site")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let id = id.clone();
                                this.with_browser(cx, move |b, w, cx| b.set_extension_all_sites(&id, !all, w, cx))
                            })),
                    );
                }
                for (api_ix, (api, api_on)) in e.apis.iter().copied().enumerate() {
                    let Some(id) = e.install_id.clone() else { break };
                    actions = actions.child(
                        tab_stop(div().id(("extension-api", ix * 16 + api_ix)))
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .cursor_pointer()
                            .text_size(px(TEXT_SMALL))
                            .child(switch(api_on))
                            .child(api)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let id = id.clone();
                                this.with_browser(cx, move |b, w, cx| b.set_extension_api(&id, api, !api_on, w, cx))
                            })),
                    );
                }
                if let (true, Some(id)) = (e.options, e.install_id.clone()) {
                    actions = actions.child(row_action(("extension-options", ix), Icon::Gear, "Options").on_click(cx.listener(move |this, _, _, cx| {
                        let id = id.clone();
                        this.with_browser(cx, move |b, _, _| b.open_extension_options(id))
                    })));
                }
                if let Some(id) = e.install_id.clone() {
                    actions =
                        actions.child(row_action(("extension-forget", ix), Icon::Undo, "Forget Site Answers").on_click(cx.listener(move |this, _, _, cx| {
                            let id = id.clone();
                            this.with_browser(cx, move |b, w, cx| b.forget_extension_answers(&id, w, cx))
                        })));
                }
                if let Some(id) = e.install_id.clone() {
                    let question = format!("Remove the extension \u{201C}{}\u{201D}?", bounded_title(&e.name));
                    actions =
                        actions.child(row_action(("extension-remove", ix), Icon::Trash, "Remove\u{2026}").on_click(cx.listener(move |this, _, window, cx| {
                            let id = id.clone();
                            this.ask(&question, Some("Its files and the data it stored are deleted."), &["Remove"], window, cx, move |this, _, cx| {
                                this.with_browser(cx, move |b, _, cx| b.remove_extension(&id, cx))
                            });
                        })));
                }
                let servers = match (e.servers, e.install_id) {
                    (Some((granted, every)), Some(id)) => Some(self.extension_servers(ix, &id, &e.name, (granted, every), window, cx)),
                    _ => None,
                };
                let r = row(ix == 0)
                    .child(leading_icon(Icon::Braces))
                    .child(
                        div()
                            .flex_1()
                            .flex_basis(px(0.))
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1p5()
                            .child(text_block(format!("{} \u{00B7} {}", e.name, e.badge), e.permissions).flex_initial())
                            .child(actions)
                            .children(servers),
                    )
                    .child(tab_stop(div().id(("extension-switch", ix))).cursor_pointer().child(switch(on)).on_click(cx.listener(move |this, _, _, cx| {
                        let (install_id, app_path) = (install_id.clone(), app_path.clone());
                        this.with_browser(cx, move |b, w, cx| match (install_id, app_path) {
                            (Some(id), _) => b.set_extension(&id, !on, w, cx),
                            (None, Some(path)) => b.enable_app_extension(path, w, cx),
                            _ => {}
                        })
                    })));
                list = list.child(r);
            }
            list
        }
    }

    fn add_extension(&self, downloads: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let input = self.repo_input.clone();
        let focused = input.focus_handle(cx).is_focused(window);
        group()
            .child(self.link_row(
                true,
                "extension-store",
                "Tarn's extension store",
                "Official extensions with screenshots and search; Install in Tarn asks here first.",
                browser_core::extensions::STORE_URL,
                cx,
            ))
            .child(row(false).child(leading_icon(Icon::Code)).child(field(focused).flex_1().py_0p5().child(input)).child(available(
                button("install-github", "Install", false).when(downloads, |d| d.on_click(cx.listener(|this, _, _, cx| this.install_from_github(cx)))),
                downloads,
                OFF,
            )))
            .child(row(false).child(leading_icon(Icon::FileArchive)).child(label("A folder, .zip or .crx file")).child({
                let mixed = cx.can_select_mixed_files_and_dirs();
                let buttons = div().flex().gap_2().child(choose_package("install-file", "Choose File\u{2026}", false, cx));
                buttons.when(!mixed, |d| d.child(choose_package("install-folder", "Choose Folder\u{2026}", true, cx)))
            }))
            .child(
                row(false).child(leading_icon(Icon::Reload)).child(label("Installed from GitHub or the catalog")).child(available(
                    button("extension-updates", "Check for Updates", false)
                        .when(downloads, |d| d.on_click(cx.listener(|this, _, _, cx| this.with_browser(cx, |b, _, cx| b.check_extension_updates(cx))))),
                    downloads,
                    OFF,
                )),
            )
    }

    fn official_extensions(&self, catalog: (Vec<crate::extensions::CatalogRow>, bool), downloads: bool, cx: &mut Context<Self>) -> Div {
        let (rows, old) = catalog;
        let mut official = group().child(
            row(true).child(leading_icon(Icon::ShieldCheck)).child(label("Reviewed and signed by Tarn")).child(available(
                button("catalog", "Show Official Extensions", false)
                    .when(downloads, |d| d.on_click(cx.listener(|this, _, _, cx| this.with_browser(cx, |b, _, cx| b.fetch_catalog(cx))))),
                downloads,
                OFF,
            )),
        );
        for (ix, e) in rows.into_iter().enumerate() {
            let id = e.id.clone();
            official = official.child(row(false).child(text_block(format!("{} {}", e.name, e.version), e.description)).child(if e.installed {
                value("Installed").into_any_element()
            } else {
                available(
                    button(("catalog-install", ix), "Install", false).when(downloads, |d| {
                        d.on_click(cx.listener(move |this, _, _, cx| {
                            let id = id.clone();
                            this.with_browser(cx, move |b, _, cx| b.install_official(&id, cx))
                        }))
                    }),
                    downloads,
                    OFF,
                )
                .into_any_element()
            }));
        }
        let mut page = div().pt_2().child(official);
        if old {
            page = page.child(note("This list is more than 30 days old. Show official extensions to get the current one."));
        }
        page
    }

    fn profile_row(&self, s: &Snapshot, ix: usize, p: &Profile, deletable: bool, cx: &mut Context<Self>) -> gpui::Div {
        let id = p.id;
        let current = s.profile.as_ref().is_some_and(|c| c.id == id && c.is_private == p.is_private);
        row(ix == 0)
            .child(if p.is_private { icon(Icon::Person, 14., Theme::warning()).into_any_element() } else { profile_dot(&p.color, 12.).into_any_element() })
            .child(label(bounded_title(&p.name)))
            .when(current, |d| d.child(value("This window")))
            .when(p.is_private, |d| d.child(value("Private, not saved")))
            .when(p.is_dev, |d| d.child(value("Developer")))
            .child(value(p.shield_level.label()))
            .when(!p.is_private, |d| {
                d.child(
                    row_action(("edit-profile", ix), Icon::Pencil, "Edit…")
                        .on_click(cx.listener(move |this, _, _, cx| this.with_browser(cx, |b, w, cx| b.open_profile_editor(Some(id), w, cx)))),
                )
            })
            .when(!p.is_private && deletable, |d| {
                let question = format!("Delete the profile \u{201C}{}\u{201D}?", bounded_title(&p.name));
                d.child(row_action(("delete-profile", ix), Icon::Trash, "Delete…").on_click(cx.listener(move |this, _, window, cx| {
                    let detail = "Its spaces, tabs, history and website data are deleted. Website data another profile shares stays for that profile.";
                    this.ask(&question, Some(detail), &["Delete Profile"], window, cx, move |this, _, cx| {
                        this.with_browser(cx, |b, w, cx| b.delete_profile(id, w, cx))
                    });
                })))
            })
    }

    pub(super) fn profiles(&self, s: &Snapshot, cx: &mut Context<Self>) -> AnyElement {
        let deletable = s.profiles.iter().filter(|p| !p.is_private).count() > 1;
        let list = s.profiles.iter().enumerate().fold(group(), |list, (ix, p)| list.child(self.profile_row(s, ix, p, deletable, cx)));
        let rules = if s.space_rules.is_empty() {
            empty_state(Icon::Folder, "No rules. \u{201c}Always open in\u{201d} in a site's settings opens its new tabs in the space you pick.")
        } else {
            let mut list = group();
            for (ix, (id, pattern, space)) in s.space_rules.iter().cloned().enumerate() {
                list = list.child(
                    row(ix == 0).child(label(bounded_title(&pattern))).child(value(space)).child(
                        row_action(("delete-space-rule", ix), Icon::Trash, "Remove")
                            .on_click(cx.listener(move |this, _, _, cx| this.with_browser(cx, |b, _, cx| b.delete_space_rule(id, cx)))),
                    ),
                );
            }
            list
        };
        div()
            .child(heading(
                "Profiles",
                icon_text_button("new-profile", Icon::Plus, "New Profile…")
                    .on_click(cx.listener(|this, _, _, cx| this.with_browser(cx, |b, w, cx| b.open_profile_editor(None, w, cx)))),
            ))
            .child(list)
            .child(note(
                "Delete removes a profile with its spaces, tabs, history and website data. Website data another profile shares stays for that profile.",
            ))
            .child(section("Space Rules"))
            .child(rules)
            .into_any_element()
    }
}

fn choose_package(id: &'static str, label: &'static str, folders_only: bool, cx: &mut Context<SettingsWindow>) -> impl IntoElement {
    button(id, label, false).on_click(cx.listener(move |this, _, _, cx| this.with_browser(cx, move |b, _, cx| b.choose_extension_package(folders_only, cx))))
}
