// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use browser_core::settings_layout::{self, Connection, Fold, SiteSection};
use ui::controls::{empty_state, last_row, row_action};

impl SettingsWindow {
    fn site_answers(
        &self,
        permissions: Vec<browser_core::permissions::SitePermission>,
        cert_exceptions: Vec<(String, u16, String)>,
        cx: &mut Context<Self>,
    ) -> Div {
        let body = if permissions.is_empty() {
            empty_state(
                Icon::Camera,
                "No site has asked yet. When a site asks for the camera, microphone or pop-ups and you choose Remember, the answer shows here.",
            )
        } else {
            let mut list = group();
            for (ix, p) in permissions.into_iter().enumerate() {
                let set = |allow: Option<bool>, origin: String, kind: String| {
                    cx.listener(move |this: &mut Self, _, _, cx| {
                        let (origin, kind) = (origin.clone(), kind.clone());
                        this.with_browser(cx, move |b, _, cx| b.set_profile_permission(&origin, &kind, allow, cx));
                    })
                };
                list = list.child(
                    row(ix == 0)
                        .child(text_block(bounded_title(&p.site), p.label.clone()))
                        .child(
                            segmented(("site-permission", ix))
                                .child(segment(("allow", ix), "Allow", p.allowed).on_click(set(Some(true), p.origin.clone(), p.kind.clone())))
                                .child(segment(("block", ix), "Block", !p.allowed).on_click(set(Some(false), p.origin.clone(), p.kind.clone()))),
                        )
                        .child(row_action(("forget", ix), Icon::Trash, "Forget").on_click(set(None, p.origin, p.kind))),
                );
            }
            list
        };
        let certificates = (!cert_exceptions.is_empty()).then(|| {
            cert_exceptions.into_iter().enumerate().fold(group(), |list, (ix, (host, port, fingerprint))| {
                let site = if port == 443 { host.clone() } else { format!("{host}:{port}") };
                let short = format!("SHA-256 {}…", fingerprint.get(..16).unwrap_or(&fingerprint).to_ascii_uppercase());
                list.child(row(ix == 0).child(text_block(bounded_title(&site), short)).child(row_action(("forget-cert", ix), Icon::Trash, "Remove").on_click(
                    cx.listener(move |this: &mut Self, _, _, cx| {
                        let host = host.clone();
                        this.with_browser(cx, move |b, _, cx| {
                            if let Some((false, id)) = b.model.profile() {
                                b.remove_cert_exception(id, &host, port, cx);
                            }
                        });
                    }),
                )))
            })
        });
        div().child(section(SiteSection::Answers.title())).child(body).child(note(settings_layout::ANSWERS_NOTE)).when_some(certificates, |d, list| {
            d.child(section(SiteSection::Certificates.title()))
                .child(list)
                .child(note("Certificates you trusted on a certificate error page. These sites show as not secure; one you remove shows the error page again."))
        })
    }

    pub(super) fn privacy(&self, s: Snapshot, cx: &mut Context<Self>) -> AnyElement {
        let target = s.profile.as_ref().map(|p| (s.private, p.id));
        let profile_name = s.profile.as_ref().map(|p| bounded_title(&p.name)).unwrap_or_default();
        let site_count = s.overrides.len()
            + s.zooms.len()
            + s.muted.len()
            + s.zapped.len()
            + s.paused.len()
            + s.permissions.len()
            + s.cert_exceptions.len()
            + s.space_rules.len();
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
        let answers = (!self.folded(Fold::Sites)).then(|| self.site_answers(s.permissions, s.cert_exceptions, cx));

        let sites = if s.overrides.is_empty() {
            empty_state(Icon::Shield, "No site overrides. Use the Shield button in the address bar to set one for a site.")
        } else {
            let mut list = group();
            for (ix, (host, l)) in s.overrides.into_iter().enumerate() {
                list = list.child(
                    row(ix == 0).child(label(bounded_title(&host))).child(value(l.label())).child(
                        row_action(("remove-override", ix), Icon::Trash, "Remove")
                            .on_click(cx.listener(move |this, _, _, cx| this.with_browser(cx, |b, w, cx| b.remove_site_override(&host, w, cx)))),
                    ),
                );
            }
            list
        };

        let reset_zooms = (!s.zooms.is_empty()).then(|| {
            button("reset-zooms", "Reset All…", false).on_click(cx.listener(move |this, _, window, cx| {
                let Some((private, id)) = target else { return };
                this.ask("Reset every saved zoom level?", None, &["Reset All"], window, cx, move |this, _, cx| {
                    this.with_browser(cx, |b, _, cx| b.remove_site_zoom(private, id, None, cx))
                });
            }))
        });
        let zooms = if s.zooms.is_empty() {
            empty_state(
                Icon::ZoomIn,
                format!(
                    "No saved zoom levels. {} and {} remember the zoom for the site; {} forgets it.",
                    crate::shortcuts::shown(&crate::ZoomIn, cx),
                    crate::shortcuts::shown(&crate::ZoomOut, cx),
                    crate::shortcuts::shown(&crate::ZoomReset, cx)
                ),
            )
        } else {
            let mut list = group();
            for (ix, (host, zoom)) in s.zooms.into_iter().enumerate() {
                list = list.child(row(ix == 0).child(label(bounded_title(&host))).child(value(format!("{:.0} %", zoom * 100.))).child(
                    row_action(("remove-zoom", ix), Icon::Trash, "Remove").on_click(cx.listener(move |this, _, _, cx| {
                        let Some((private, id)) = target else { return };
                        this.with_browser(cx, |b, _, cx| b.remove_site_zoom(private, id, Some(&host), cx));
                    })),
                ));
            }
            list
        };

        let zapped = if s.private {
            empty_state(Icon::Lock, "A private space keeps no hidden elements.")
        } else if s.zapped.is_empty() {
            empty_state(Icon::Zap, "No hidden elements. Zap Element in the command bar hides an element on a site in this profile.")
        } else {
            let mut list = group();
            for (ix, (host, selector)) in s.zapped.into_iter().enumerate() {
                list = list.child(row(ix == 0).child(label(bounded_title(&format!("{host} — {selector}")))).child(
                    row_action(("unzap", ix), Icon::Undo, "Show Again").on_click(cx.listener(move |this, _, _, cx| {
                        let (host, selector) = (host.clone(), selector.clone());
                        this.with_browser(cx, move |b, _, cx| b.unzap(&host, Some(&selector), cx));
                    })),
                ));
            }
            list
        };

        let muted = if s.muted.is_empty() {
            empty_state(Icon::VolumeX, "No muted sites. Mute Site in the Tabs menu or a tab's menu silences a site in this profile.")
        } else {
            let mut list = group();
            for (ix, host) in s.muted.into_iter().enumerate() {
                list = list.child(row(ix == 0).child(label(bounded_title(&host))).child(row_action(("unmute", ix), Icon::Volume, "Unmute").on_click(
                    cx.listener(move |this, _, _, cx| {
                        let Some((private, id)) = target else { return };
                        this.with_browser(cx, |b, _, cx| {
                            b.set_site_muted(private, id, Some(&host), false, true);
                            cx.notify();
                        });
                    }),
                )));
            }
            list
        };

        let count = |category: &str, unit: &str| match s.filters.counts.get(category) {
            Some(n) => format!(" {} {unit}.", thousands(*n)),
            None if filters::configured() => " Lists not installed yet.".into(),
            None => " Needs the filter lists, which this build does not download.".into(),
        };
        let on = |pref| s.prefs.get(pref);
        #[cfg(target_os = "macos")]
        let passwords = {
            let enabled = on(Pref::Passwords);
            let mut list = group().child(self.pref_row(true, Pref::Passwords, "AutoFill passwords", browser_core::passwords::NOTE, enabled, cx));
            if let Some((false, id)) = target.filter(|_| s.profile.as_ref().is_some_and(|p| !p.is_dev && !p.is_private))
                && (enabled || browser_core::passwords::vault(&crate::shared::core(cx).disk, id, false).is_some())
            {
                let imports = enabled && crate::shared::core(cx).import_target(false, id).is_ok();
                let action = |import: bool| {
                    cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, _, cx| {
                        if saved_profile(&this.browser, cx) != Some(id) {
                            return;
                        }
                        let core = crate::shared::core(cx);
                        let Some(vault) = browser_core::passwords::vault(&core.disk, id, core.pref(Pref::Passwords)) else { return };
                        let allowed = move |vault: &str| core.pref(Pref::Passwords) && core.imports_logins(vault);
                        if !import {
                            engine::passwords::manage(&vault, allowed);
                        } else if allowed(&vault) {
                            engine::passwords::import(&vault, allowed);
                        }
                    })
                };
                list = list.child(last_row(
                    row(false)
                        .child(text_block("Saved passwords", profile_name.clone()))
                        .child(button("password-manage", "Manage…", false).on_click(action(false)))
                        .children(imports.then(|| button("password-import", "Import from Safari…", false).on_click(action(true)))),
                ));
            }
            Some(div().child(section("Passwords")).child(list).into_any_element())
        };
        #[cfg(windows)]
        let passwords: Option<AnyElement> = None;
        let blocking = group()
            .child(self.pref_row(
                true,
                Pref::BlockAds,
                "Block ads",
                (format!("Stops ad requests and hides ad placeholders.{}", count("ads", "rules")), "With the EasyList, AdGuard Base and uBlock filters."),
                on(Pref::BlockAds),
                cx,
            ))
            .child(self.pref_row(
                false,
                Pref::BlockTrackers,
                "Block trackers",
                (format!("Stops tracking requests.{}", count("trackers", "rules")), "With the EasyPrivacy and uBlock Privacy filters."),
                on(Pref::BlockTrackers),
                cx,
            ))
            .child(self.pref_row(
                false,
                Pref::BlockAnnoyances,
                "Block cookie banners",
                (
                    format!("Hides consent pop-ups; nothing is accepted or refused for you.{}", count("annoyances", "rules")),
                    "With the EasyList Cookie and uBlock Cookie Notices filters, which also stop the scripts that show them.",
                ),
                on(Pref::BlockAnnoyances),
                cx,
            ))
            .child(self.pref_row(
                false,
                Pref::YouTubeAds,
                "Block YouTube ads",
                (
                    "If videos stop playing, turn this off.",
                    "Removes ads from YouTube's player data before the player sees them and hides ad slots. YouTube changes often.",
                ),
                on(Pref::YouTubeAds),
                cx,
            ))
            .child(self.pref_row(
                false,
                Pref::BlockPopups,
                "Block pop-ups and ad redirects",
                (
                    format!("Pages open windows only when you click.{}", count("popups", "domains")),
                    "Never to known pop-up ad sites, and a page cannot send you to one.",
                ),
                on(Pref::BlockPopups),
                cx,
            ))
            .child(self.pref_row(
                false,
                Pref::BlockMalware,
                "Block dangerous sites",
                format!(
                    "Malware, phishing and scam lists{}.{}",
                    if cfg!(windows) {
                        ""
                    } else {
                        ", plus WebKit's fraudulent-website check, which asks Apple's Safe Browsing service about hashed addresses"
                    },
                    count("malware", "domains")
                ),
                on(Pref::BlockMalware),
                cx,
            ))
            .child(last_row(self.pref_row(
                false,
                Pref::BlockAdult,
                "Block adult content",
                format!("Pornographic and other adult websites, with no way past the warning page.{}", count("adult", "domains")),
                on(Pref::BlockAdult),
                cx,
            )));
        let paused = if s.paused.is_empty() {
            empty_state(Icon::ShieldCheck, "Blocking runs on every site. Turn it off for one site with the Shield button in the address bar.")
        } else {
            let mut list = group();
            for (ix, host) in s.paused.into_iter().enumerate() {
                list = list.child(
                    row(ix == 0).child(label(bounded_title(&host))).child(
                        row_action(("resume-blocking", ix), Icon::ShieldCheck, "Turn Blocking On")
                            .on_click(cx.listener(move |this, _, _, cx| this.with_browser(cx, |b, w, cx| b.set_site_paused(&host, false, w, cx)))),
                    ),
                );
            }
            list
        };

        let updates = s.filters.updates;
        let filter_state = s.filters.summary();
        let connection = |first: bool, name: &'static str, detail: String| row(first).child(text_block(name, detail));
        let listed = settings_layout::connections(&settings_layout::Connections {
            filters: &filter_state,
            updates: Some((s.updater, s.update_checks)),
            translation: cfg!(feature = "translation"),
        });
        let last = listed.len().saturating_sub(1);
        let connections = listed.into_iter().enumerate().fold(group(), |list, (ix, c)| {
            let first = ix == 0;
            list.child(match c.connection {
                Connection::FilterUpdates if filters::configured() => switch_row("filter-updates", first, text_block(c.name, c.detail), updates)
                    .when(ix == last, last_row)
                    .on_click(cx.listener(move |this, _, _, cx| this.with_browser(cx, |b, _, cx| b.set_filter_updates(!updates, cx))))
                    .into_any_element(),
                Connection::Downloads => {
                    let on = s.extension_downloads;
                    switch_row("extension-downloads", first, text_block(c.name, c.detail), on)
                        .when(ix == last, last_row)
                        .on_click(cx.listener(move |this, _, _, cx| this.with_browser(cx, |b, _, cx| b.set_extension_downloads(!on, cx))))
                        .into_any_element()
                }
                _ => connection(first, c.name, c.detail).into_any_element(),
            })
        });

        let mut data = group();
        if !s.private {
            data = data.child(row(true).child(label("Export this profile's data to Downloads as JSON")).child(
                button("export-profile", "Export", false).on_click(cx.listener(move |this, _, _, cx| {
                    let Some((private, id)) = target else { return };
                    this.with_browser(cx, |b, _, cx| b.export_profile(private, id, cx));
                })),
            ));
        }
        let clear_name = profile_name.clone();
        let delete_name = profile_name.clone();
        data = data
            .child(
                row(s.private)
                    .child(self.described(
                        "Clear browsing history",
                        (
                            "The last hour, today or everything.",
                            "Everything also removes site icons, zoom levels, muted sites, protected sites and hidden elements.",
                        ),
                        cx,
                    ))
                    .child(button("clear-history", "Clear…", false).on_click(cx.listener(move |this, _, window, cx| {
                        let Some((private, id)) = target else { return };
                        let ranges = HistoryRange::ALL.map(HistoryRange::label);
                        let question = format!("Clear the browsing history of \u{201C}{clear_name}\u{201D}?");
                        this.ask(&question, Some("Choose how far back to clear."), &ranges, window, cx, move |this, ix, cx| {
                            this.with_browser(cx, |b, _, cx| b.clear_history(private, id, HistoryRange::ALL[ix], cx))
                        });
                    }))),
            )
            .child(row(false).child(label(format!("Delete everything in the profile \u{201C}{profile_name}\u{201D}"))).child(
                button("delete-profile", "Delete…", false).on_click(cx.listener(move |this, _, window, cx| {
                    let Some((private, id)) = target else { return };
                    let question = format!("Delete everything in the profile \u{201C}{delete_name}\u{201D}?");
                    let detail = "This deletes spaces, tabs, history, cookies, saved passwords, site data and site settings. This cannot be undone.";
                    let shown = browser_core::profiles::identity(crate::shared::core(cx).store(private), id);
                    this.ask(&question, Some(detail), &["Delete Everything"], window, cx, move |this, _, cx| {
                        if browser_core::profiles::identity(crate::shared::core(cx).store(private), id) == shown {
                            this.with_browser(cx, |b, w, cx| b.delete_profile_data(private, id, w, cx))
                        } else {
                            this.in_main(cx, |b, _, cx| b.show_toast(browser_core::profiles::CHANGED, None, cx))
                        }
                    });
                })),
            ));
        let shield_sites = browser_core::onboarding::privacy::choice(browser_core::prefs::SHIELD_SITES)
            .map(|c| group().child(last_row(self.pref_row(true, Pref::ShieldSites, c.name, c.note, on(Pref::ShieldSites), cx))));

        let lists = [Pref::BlockAds, Pref::BlockTrackers, Pref::BlockAnnoyances, Pref::YouTubeAds, Pref::BlockPopups, Pref::BlockMalware, Pref::BlockAdult];
        let lists_on = lists.iter().filter(|p| on(**p)).count();
        let sites_summary = settings_layout::sites_summary(site_count);
        div()
            .child(section("Protection"))
            .child(self.folds(SettingsPane::Privacy, [Some(FoldRow::Fold(
                Fold::Blocking,
                Icon::ShieldCheck,
                Some(settings_layout::blocking_summary(lists_on, lists.len())),
                (!self.folded(Fold::Blocking)).then(|| {
                    div()
                        .pt_2()
                        .child(blocking)
                        .child(note("Applies to every profile. Malware, phishing and adult lists stop whole sites with a warning page; ad, tracker and cookie-banner lists act inside pages."))
                        .when_some(shield_sites, |d, list| d.child(section("Shield card")).child(list))
                        .into_any_element()
                }),
            )),
            Some(FoldRow::Fold(
                Fold::Sites,
                Icon::Globe,
                Some(sites_summary),
                (!self.folded(Fold::Sites)).then(|| {
                    div()
                        .child(group().mt_2().child(last_row(self.pref_row(
                            true,
                            Pref::SiteScripts,
                            "Site scripts",
                            browser_core::settings::SITE_SCRIPTS_NOTE,
                            on(Pref::SiteScripts),
                            cx,
                        ))))
                        .child(section(SiteSection::Overrides.title()))
                        .child(sites)
                        .child(section(SiteSection::Paused.title()))
                        .child(paused)
                        .child(heading(SiteSection::Zooms.title(), div().children(reset_zooms)))
                        .child(zooms)
                        .child(section(SiteSection::Muted.title()))
                        .child(muted)
                        .child(section(SiteSection::Hidden.title()))
                        .child(zapped)
                        .children(answers)
                        .child(section(SiteSection::SpaceRules.title()))
                        .child(rules)
                        .child(note(settings_layout::SPACE_RULES_NOTE))
                        .into_any_element()
                }),
            )),
            Some(FoldRow::Fold(
                    Fold::Passkeys,
                    Icon::KeyRound,
                    None,
                    (!self.folded(Fold::Passkeys)).then(|| {
                        group()
                            .mt_2()
                            .child(last_row(self.pref_row(true, Pref::Passkeys, "Passkeys and security keys", browser_core::settings::PASSKEYS_NOTE, on(Pref::Passkeys), cx)))
                            .into_any_element()
                    }),
            )),
            Some(FoldRow::Fold(
                Fold::Connections,
                Icon::Link,
                None,
                (!self.folded(Fold::Connections)).then(|| {
                    div()
                        .pt_2()
                        .child(connections)
                        .child(note(settings_layout::CONNECTIONS_NOTE))
                        .into_any_element()
                }),
            ))].into_iter().flatten().collect(), cx))
            .children(passwords)
            .child(section("Your data"))
            .child(data)
            .child(note(s.notice.clone().unwrap_or_else(|| {
                let shared = if s.shared_data { " Cookies and site data are shared with another profile and are deleted there too." } else { "" };
                format!("Delete everything removes spaces, tabs, history, cookies, site data and site settings of this profile.{shared} Files you downloaded stay in Downloads.")
            })))
            .into_any_element()
    }
}

impl SettingsWindow {
    pub(super) fn developer(&self, s: Snapshot, cx: &mut Context<Self>) -> AnyElement {
        let on = s.developer;
        let dev_profile = s.profiles.iter().find(|p| p.is_dev).map(|p| bounded_title(&p.name));
        let servers = match &s.local_servers {
            None => empty_state(Icon::Code, "Not checked yet."),
            Some(ports) if ports.is_empty() => empty_state(Icon::Code, "Nothing is listening on the common dev ports (3000, 5173, 8080 and others)."),
            Some(ports) => {
                let mut list = group();
                for (ix, port) in ports.iter().copied().enumerate() {
                    list = list.child(
                        row(ix == 0).child(label(format!("localhost:{port}"))).child(
                            row_action(("open-server", ix), Icon::ExternalLink, "Open")
                                .on_click(cx.listener(move |this, _, _, cx| this.in_main(cx, move |b, w, cx| b.open_local_server(port, w, cx)))),
                        ),
                    );
                }
                list
            }
        };
        let (inspector, inspect) = if cfg!(windows) { ("DevTools", "Inspect") } else { ("Web Inspector", "Inspect Element") };
        div()
            .child(section("Developer tools"))
            .child(
                group().child(
                    last_row(switch_row("developer-tools", true, label(format!("{inspector}, JSON viewer, responsive sizes and local servers")), on))
                        .on_click(cx.listener(move |this, _, _, cx| this.with_browser(cx, |b, w, cx| b.set_developer(!on, w, cx)))),
                ),
            )
            .child(note(format!(
                "Applies to every profile; open pages reload. Right-click a page and choose {inspect}; the toolbar gains responsive sizes and Clear Site Data."
            )))
            .child(group().child(last_row(self.pref_row(
                true,
                Pref::LocalDevtools,
                "Developer tools on local pages",
                "Turns the inspector on for pages on localhost, 127.0.0.1 and ::1 in any profile, never in a private space or at Lockdown.",
                s.prefs.get(Pref::LocalDevtools),
                cx,
            ))))
            .child(section("Developer profile"))
            .child(match dev_profile {
                Some(name) => group().child(row(true).child(label(name)).child(value("Created"))),
                None => group().child(
                    row(true).child(label("A separate profile for development")).child(
                        button("create-dev-profile", "Create", false)
                            .on_click(cx.listener(|this, _, _, cx| this.with_browser(cx, |b, w, cx| b.create_dev_profile(w, cx)))),
                    ),
                ),
            })
            .child(note(format!(
                "{inspector} and the other developer tools are always on there; caches are cleared after every page load and Reload bypasses the cache."
            )))
            .child(heading(
                "Local servers",
                icon_text_button("refresh-servers", Icon::Reload, "Refresh")
                    .on_click(cx.listener(|this, _, _, cx| this.with_browser(cx, |b, _, cx| b.refresh_local_servers(cx)))),
            ))
            .child(servers)
            .into_any_element()
    }
}
