// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use browser_core::shield_card::{Card, H, Label, W, back, day_totals, engraving_svg, face, front, front_svg, stamps_text, thousands};
use browser_core::space_card::{NEW_SPACE_NOTE, SEPARATE, SEPARATE_NOTE, SpaceDraft, share_question};
use browser_core::tabs::TabKey;
use browser_core::theme::ThemeRef;
use browser_core::theme_library::space_choice;
use engine::reader::Block;
use nsh_base::button;
use nsh_core::prelude::*;
use store::Schedule;
use tarn_nsh_shared::card::{Words, day_chart, day_summary, picture, share_bar};
use tarn_nsh_shared::controls::{group, icon_pill, pill_grid};

use super::{
    Screen, Ui, accent_pill, address_caption, caption, detail_row, framed, icon_button, icons, label, pill, section, segmented, small, surface, switch_row,
    text_field,
};
use crate::scripts::{FindRow, Transfer, TransferState};
use tarn_nsh_shared::controls::glyph_tile;
use tarn_nsh_shared::icons as glyphs;

use crate::theme::{ICON, PROFILE_COLORS, Secure, TEXT_HEADING, TEXT_TITLE, TOUCH_TARGET, Theme, themed};
use tarn_nsh_shared::icons::SPACE_ICONS;

const FILE_TILE: f32 = 28.;
const CARD_FILE: &str = "Tarn Shield card.svg";

const QR_SIZE: f32 = 240.;
const SWATCH: f32 = 28.;
const HERO_GAP: f32 = 24.;
const HERO_COLUMN: f32 = 240.;
const NUMBER_WIDTH: f32 = 72.;
const STATS_WIDTH: f32 = 280.;
const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

fn row_button(name: String, detail: Option<String>, press: impl Fn() + 'static) -> nsh_base::ButtonElement {
    detail_row(None, name, detail.map(|d| caption(d).number_of_lines(2).into_element()), press)
}

/// Opens Insert Snippet, unless the page is one no snippet can be typed into.
pub fn open_insert_snippet(ui: Ui) {
    let mut target = None;
    ui.act_on_screen(|s| {
        target = s.snippet_target();
        Vec::new()
    });
    ui.show(if target.is_some() { Screen::Snippets } else { Screen::Browse });
}

/// Insert Snippet's list, filtered as the user types; a choice types the snippet into the page.
pub fn insert_snippet(ui: Ui) -> impl IntoElement {
    let query = signal(String::new());
    let all = ui.read(|s| s.snippets());
    let rows = dynamic(move || {
        if all.is_empty() {
            return Some(caption(browser_core::snippets::EMPTY).into_element());
        }
        let rows: Vec<AnyElement> = query
            .with(|q| browser_core::snippets::matching(q, &all).into_iter().cloned().collect::<Vec<_>>())
            .into_iter()
            .map(|s| {
                let body = s.body.clone();
                row_button(format!(";{}", s.name), Some(browser_core::snippets::preview(&s.body)), move || {
                    let body = body.clone();
                    ui.show(Screen::Browse);
                    ui.act_on_screen(|s| s.insert_snippet(&body));
                })
                .into_element()
            })
            .collect();
        Some(framed(view().children(rows)).into_element())
    });
    view()
        .gap_2()
        .child(text_field("Filter snippets", "Filter snippets").auto_focus(true).value(move || query.get()).on_change(move |v: &str| query.set(v.to_owned())))
        .child(rows)
}

pub fn source(ui: Ui) -> impl IntoElement {
    dynamic(move || {
        let markup = ui.read(|s| s.source.as_ref().map(|(_, t)| t.clone()))?;
        let mono = if cfg!(target_os = "ios") { "Menlo" } else { "monospace" };
        Some(text(markup).font_family(mono).text_size(px(crate::theme::TEXT_SMALL)).text_color(Theme::text).selectable(true).px_1())
    })
}

pub fn reader(ui: Ui) -> impl IntoElement {
    let size = signal(TEXT_TITLE);
    let speaking = signal(false);
    let paused = signal(false);
    cleanup(crate::platform::stop_speaking);
    let article = move || ui.read(|s| s.reader.clone());
    view()
        .gap_3()
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap_2()
                .child(pill("A−", move || size.update(|s| *s = (*s - 2.).max(TEXT_TITLE - 4.))).accessibility_label("Smaller Text"))
                .child(pill("A+", move || size.update(|s| *s = (*s + 2.).min(TEXT_TITLE + 10.))).accessibility_label("Larger Text"))
                .child(dynamic(move || {
                    speaking.get().then(|| {
                        pill(if paused.get() { "Resume" } else { "Pause" }, move || {
                            if paused.get_untracked() {
                                crate::platform::resume_speaking();
                            } else {
                                crate::platform::pause_speaking();
                            }
                            paused.update(|p| *p = !*p);
                        })
                    })
                }))
                .child(dynamic(move || {
                    if speaking.get() {
                        accent_pill("Stop Reading", move || {
                            crate::platform::stop_speaking();
                            speaking.set(false);
                            paused.set(false);
                        })
                    } else {
                        pill("Read Aloud", move || {
                            if let Some(reader) = article() {
                                spawn(async move {
                                    let started = crate::platform::speak(reader.spoken()).await;
                                    speaking.set(started);
                                    if !started {
                                        ui.act(|s| {
                                            s.toast_as(browser_core::toast::Tone::Warning, "Read Aloud needs an on-device voice for this language.".into());
                                            Vec::new()
                                        });
                                    }
                                });
                            }
                        })
                    }
                }))
                .child(pill("Save for Later", move || {
                    ui.act(|s| {
                        s.save_for_later(browser_core::now());
                        Vec::new()
                    })
                })),
        )
        .child(dynamic(move || {
            article().map(|reader| {
                let body = size.get();
                view()
                    .gap_3()
                    .px_1()
                    .child(text(reader.article.title.clone()).text_size(px(TEXT_HEADING + 4.)).font_weight(FontWeight::BOLD).text_color(Theme::text))
                    .child((!reader.article.byline.is_empty()).then(|| caption(reader.article.byline.clone())))
                    .children(
                        reader
                            .article
                            .blocks
                            .iter()
                            .map(|b| match b {
                                Block::Heading(t) => {
                                    text(t.clone()).text_size(px(body + 3.)).font_weight(FontWeight::SEMIBOLD).text_color(Theme::text).into_element()
                                }
                                Block::Paragraph(t) => text(t.clone()).text_size(px(body)).line_height(px(body * 1.5)).text_color(Theme::text).into_element(),
                            })
                            .collect::<Vec<_>>(),
                    )
            })
        }))
}

pub fn find_tabs(ui: Ui) -> impl IntoElement {
    let query = signal(ui.read(|s| s.find_tabs.query.clone()));
    let rows = move || ui.read(|s| s.find_tabs.rows.clone());
    view()
        .gap_2()
        .child(
            text_field("Find in this space's tabs", "Find in Tabs")
                .auto_focus(true)
                .value(move || query.get())
                .on_change(move |v: &str| {
                    let typed = v.to_owned();
                    query.set(typed.clone());
                    set_timeout(browser_core::find::TYPING_DELAY, move || {
                        if query.get_untracked() == typed {
                            ui.act(|s| s.find_in_tabs(&typed));
                        }
                    });
                })
                .return_key_type(ReturnKeyType::Search)
                .test_id("find-tabs"),
        )
        .child(framed(view().child(each(
            rows,
            |r: &FindRow| (r.key, r.snippet.clone()),
            move |r, _| {
                let row = r.get_untracked();
                let key = row.key;
                let detail = Some(row.snippet.clone().unwrap_or_else(|| "Title or address".into()));
                row_button(row.title, detail, move || {
                    let q = query.get_untracked();
                    ui.act(|s| {
                        s.activate(key);
                        s.found = None;
                        s.active_command("find", serde_json::json!({ "text": q, "backwards": false }))
                    });
                    ui.show(Screen::Find);
                })
            },
        ))))
}

fn qr_painter(code: &[Vec<bool>]) -> Painter {
    let module = QR_SIZE / code.len().max(1) as f32;
    let mut painter = Painter::new().fill_color(Theme::text()).fill_rect(0., 0., QR_SIZE, QR_SIZE).fill_color(Theme::page());
    for (y, row) in code.iter().enumerate() {
        for (x, dark) in row.iter().enumerate() {
            if *dark {
                painter = painter.fill_rect(x as f32 * module, y as f32 * module, module + 0.5, module + 0.5);
            }
        }
    }
    painter
}

pub fn qr(ui: Ui) -> impl IntoElement {
    let code = ui.read(|s| s.qr_code());
    view().gap_3().items_center().child(match code {
        Some((code, host)) => view()
            .gap_3()
            .items_center()
            .child(
                view()
                    .p_3()
                    .rounded(px(Theme::radius_panel()))
                    .bg(Theme::text)
                    .accessible(true)
                    .label("QR code")
                    .child(canvas(qr_painter(&code)).w(px(QR_SIZE)).h(px(QR_SIZE))),
            )
            .child(label(host).number_of_lines(1))
            .child(caption("Scan with another device's camera to open this page."))
            .into_element(),
        None => caption("Open a web page to show its QR code.").into_element(),
    })
}

pub fn reading_list(ui: Ui) -> impl IntoElement {
    let rows = computed(move || ui.read_data(|s| s.reading_list()));
    view().gap_2().child(caption("Pages you saved for later, kept as bookmarks in the Reading List folder.")).child(
        when(
            move || rows.with(Vec::is_empty),
            || framed(group().child(tarn_nsh_shared::controls::empty(glyphs::BOOKMARK, "Nothing saved yet. Pages you save for later show here.", None))),
        )
        .otherwise(move || {
            framed(view().child(each(
                move || rows.get(),
                |b: &store::Bookmark| b.id,
                move |b, _| {
                    let b = b.get_untracked();
                    let (id, url) = (b.id, b.url.clone().unwrap_or_default());
                    let title = browser_core::text::bounded_title(&b.title);
                    view()
                        .flex_row()
                        .items_center()
                        .child(
                            detail_row(None, browser_core::command::display_title("", &b.title, &url), Some(address_caption(&url, 2, true)), move || {
                                ui.show(Screen::Browse);
                                ui.act(|s| s.navigate(&url));
                            })
                            .flex_1(),
                        )
                        .child(icon_button(icons::TRASH, "Remove", move || {
                            super::panels::confirm(
                                format!("Remove \u{201C}{title}\u{201D} from the Reading List?"),
                                "The page is no longer saved for later.",
                                "Remove",
                                move || {
                                    ui.act(|s| {
                                        s.remove_from_reading_list(id);
                                        Vec::new()
                                    })
                                },
                            )
                        }))
                },
            )))
        }),
    )
}

/// The site's own script (S34): its editor, and a switch that asks before turning it on.
fn site_script(ui: Ui) -> View {
    let js = signal(untracked(|| ui.read(|s| s.site_script().map(|s| s.js).unwrap_or_default())));
    let shown = std::cell::RefCell::new(untracked(|| ui.read(|s| (s.model.profile(), s.active_host()))));
    effect(move || {
        let site = ui.read(|s| (s.model.profile(), s.active_host()));
        if site.1.is_some() && *shown.borrow() != site {
            shown.replace(site);
            js.set(untracked(|| ui.read(|s| s.site_script().map(|s| s.js).unwrap_or_default())));
        }
    });
    let note =
        move || ui.read(|s| browser_core::settings::site_script_note(s.site_scripts_on(), s.site_script().as_ref(), &s.active_host().unwrap_or_default()));
    let toggle = move || {
        let Some((on, host)) = ui.read(|s| s.site_script().map(|script| (script.enabled, s.active_host().unwrap_or_default()))) else { return };
        if on {
            return ui.act(|s| {
                s.set_site_script_enabled(&host, false);
                Vec::new()
            });
        }
        let warning = browser_core::settings::site_script_warning(&host);
        tarn_nsh_shared::controls::secure_confirm(format!("Turn on the script for {host}?"), warning, "Turn On", move || {
            ui.act(|s| {
                s.set_site_script_enabled(&host, true);
                Vec::new()
            })
        });
    };
    view()
        .gap_2()
        .child(section("Site script"))
        .child(dynamic(move || {
            ui.read(|s| s.site_script().is_some())
                .then(|| framed(view().child(switch_row("Run this site's script", move || ui.read(|s| s.site_script().is_some_and(|s| s.enabled)), toggle))))
        }))
        .child(
            text_field("Site script", "Site script")
                .value(move || js.get())
                .on_change(move |v: &str| js.set(v.to_owned()))
                .auto_capitalize(AutoCapitalize::None)
                .auto_correct(false)
                .multiline(true)
                .h(px(120.))
                .py_2()
                .test_id("Site script"),
        )
        .child(caption(note))
        .child(view().flex_row().gap_2().child(pill("Save Script", move || {
            let value = js.get_untracked();
            ui.act(|s| {
                if s.save_site_script(&value) {
                    s.toast_as(browser_core::toast::Tone::Success, "Site script saved".into());
                }
                Vec::new()
            })
        })))
}

pub fn site(ui: Ui) -> impl IntoElement {
    let css = signal(untracked(|| ui.read(|s| s.site_css())));
    let css_site = std::cell::RefCell::new(untracked(|| ui.read(|s| (s.model.profile(), s.active_host()))));
    effect(move || {
        let site = ui.read(|s| (s.model.profile(), s.active_host()));
        if site.1.is_some() && *css_site.borrow() != site {
            css_site.replace(site);
            css.set(untracked(|| ui.read(|s| s.site_css())));
        }
    });
    let has_site = move || ui.read(|s| s.active_host().is_some());
    view().gap_2().child(when(has_site, move || {
        view()
            .gap_2()
            .child(section("Appearance"))
            .child(framed(view().child(switch_row(
                "Dark mode for this site",
                move || ui.read(|s| s.site_dark()),
                move || {
                    ui.act(|s| {
                        s.set_site_dark(!s.site_dark());
                        Vec::new()
                    })
                },
            ))))
            .child(caption("Inverts the page's colours for sites without a dark mode of their own. Off under Lockdown."))
            .child(section("Site CSS"))
            .child(
                text_field("Site CSS", "Site CSS")
                    .value(move || css.get())
                    .on_change(move |v: &str| css.set(v.to_owned()))
                    .auto_capitalize(AutoCapitalize::None)
                    .auto_correct(false)
                    .multiline(true)
                    .h(px(96.))
                    .py_2()
                    .test_id("Site CSS"),
            )
            .child(view().flex_row().gap_2().child(pill("Save CSS", move || {
                let value = css.get_untracked();
                ui.act(|s| {
                    if s.set_site_css(&value) {
                        s.toast_as(browser_core::toast::Tone::Success, "Site CSS saved".into());
                    }
                    Vec::new()
                })
            })))
            .child(dynamic(move || (!ui.read(|s| s.model.private())).then(|| site_script(ui))))
            .child(section("Hidden elements"))
            .child(caption(move || match ui.read(|s| s.site_zaps()) {
                0 => "No hidden elements on this site.".to_owned(),
                1 => "1 element hidden on this site.".to_owned(),
                n => format!("{n} elements hidden on this site."),
            }))
            .child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .gap_2()
                    .child(pill("Zap Element", move || {
                        ui.show(Screen::Browse);
                        ui.act(|s| s.pick());
                    }))
                    .child(dynamic(move || {
                        (ui.read(|s| s.site_zaps()) > 0).then(|| {
                            pill("Show All", move || {
                                ui.act(|s| {
                                    s.clear_site_zaps();
                                    Vec::new()
                                })
                            })
                        })
                    })),
            )
            .child(dynamic(move || {
                ui.read(|s| s.site_rule()).map(|rule| {
                    let mut options: Vec<tarn_nsh_shared::controls::Segment> = vec![(
                        "Any space".to_owned(),
                        Box::new(move || ui.read(|s| s.site_rule().and_then(|r| r.space).is_none())),
                        Box::new(move || {
                            ui.act(|s| {
                                s.set_site_rule(None);
                                Vec::new()
                            })
                        }),
                    )];
                    options.extend(rule.choices.into_iter().map(|(ix, name)| {
                        (
                            name,
                            Box::new(move || ui.read(|s| s.site_rule().and_then(|r| r.space) == Some(ix))) as Box<dyn Fn() -> bool>,
                            Box::new(move || {
                                ui.act(|s| {
                                    s.set_site_rule(Some(ix));
                                    Vec::new()
                                })
                            }) as Box<dyn Fn()>,
                        )
                    }));
                    view().gap_2().child(section("Open new tabs of this site in")).child(segmented("site-route", options))
                })
            }))
            .child(dynamic(move || {
                let rows = ui.read(|s| s.site_permissions());
                (!rows.is_empty()).then(|| view().gap_2().child(section("Permissions")).children(rows.into_iter().map(|row| site_permission(ui, row))))
            }))
    }))
}

/// A remembered answer of the site or a frame in it, with Allow, Ask, Deny and Remove.
fn site_permission(ui: Ui, row: browser_core::permissions::PermissionRow) -> View {
    let id = format!("permission-{}-{}", row.origin, row.kind);
    let options = browser_core::permissions::DECISIONS
        .iter()
        .map(|&(decision, name)| {
            let (origin, kind) = (row.origin.clone(), row.kind.clone());
            let chosen = row.decision == decision;
            let set = move || {
                let (origin, kind) = (origin.clone(), kind.clone());
                ui.act(move |s| {
                    s.set_site_permission(&origin, &kind, Some(decision));
                    Vec::new()
                })
            };
            (name.to_owned(), Box::new(move || chosen) as Box<dyn Fn() -> bool>, Box::new(set) as Box<dyn Fn()>)
        })
        .collect();
    let (origin, kind) = (row.origin, row.kind);
    let remove = icon_button(icons::TRASH, "Remove", move || {
        let (origin, kind) = (origin.clone(), kind.clone());
        ui.act(move |s| {
            s.set_site_permission(&origin, &kind, None);
            Vec::new()
        })
    });
    view().gap_1().child(view().flex_row().items_center().child(label(row.label).flex_1()).child(remove)).child(segmented(id, options))
}

pub fn move_tab(ui: Ui, key: TabKey) -> impl IntoElement {
    let targets = ui.read(|s| s.move_targets(key));
    view()
        .gap_2()
        .child(caption(if targets.is_empty() { "No other space of this profile. Add one under Spaces and Profiles." } else { "Move this tab to:" }))
        .child(framed(
            view().children(
                targets
                    .into_iter()
                    .map(|(ix, name)| {
                        row_button(name, None, move || {
                            ui.act(|s| {
                                s.move_tab(key, ix);
                                Vec::new()
                            });
                            ui.show(Screen::Tabs);
                        })
                        .into_element()
                    })
                    .collect::<Vec<_>>(),
            ),
        ))
}

fn hour_name(hour: u8) -> String {
    format!("{hour:02}:00")
}

fn swatches(chosen: impl Fn() -> String + Copy + 'static, pick: impl Fn(&'static str) + Copy + 'static, none: bool, custom: Option<AnyElement>) -> View {
    let options = none.then_some("").into_iter().chain(PROFILE_COLORS.iter().map(|(name, _)| *name));
    view().flex_row().flex_wrap().gap_1().children(
        options
            .map(|name| {
                button()
                    .accessibility_label(if name.is_empty() { "No Color" } else { name })
                    .w(px(TOUCH_TARGET))
                    .h(px(TOUCH_TARGET))
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .border_2()
                    .border_color(move || if chosen() == name { Theme::accent() } else { Theme::clear() })
                    .selected(move || chosen() == name)
                    .on_press(move || pick(name))
                    .child(
                        view()
                            .w(px(SWATCH))
                            .h(px(SWATCH))
                            .rounded_full()
                            .border_1()
                            .border_color(Theme::hairline)
                            .bg(move || Theme::profile_color(name).unwrap_or_else(Theme::control)),
                    )
                    .into_element()
            })
            .chain(custom)
            .collect::<Vec<_>>(),
    )
}

/// The Custom swatch after the palette: shows the typed colour once it parses.
fn custom_swatch(on: Signal<bool>, typed: Signal<String>, pick: impl Fn() + 'static) -> AnyElement {
    let colour = move || browser_core::space_card::custom_color(&typed.get()).and_then(|c| Theme::profile_color(&c));
    button()
        .accessibility_label("Custom Color")
        .w(px(TOUCH_TARGET))
        .h(px(TOUCH_TARGET))
        .items_center()
        .justify_center()
        .rounded_full()
        .border_2()
        .border_color(move || if on.get() { Theme::accent() } else { Theme::clear() })
        .selected(move || on.get())
        .on_press(pick)
        .child(
            view()
                .w(px(SWATCH))
                .h(px(SWATCH))
                .rounded_full()
                .border_1()
                .border_color(Theme::hairline)
                .items_center()
                .justify_center()
                .bg(move || colour().unwrap_or_else(Theme::control))
                .child(dynamic(move || colour().is_none().then(|| caption("#")))),
        )
        .into_element()
}

pub fn space_card(ui: Ui, editing: Option<usize>) -> impl IntoElement {
    let (body, footer) = space_card_parts(ui, editing);
    view().gap_2().child(body).child(footer)
}

pub fn space_card_parts(ui: Ui, editing: Option<usize>) -> (View, View) {
    let draft = signal(ui.read(|s| s.space_draft(editing)));
    let profiles = ui.read_data(|s| s.profiles());
    let known = signal(profiles.clone());
    let custom_on = signal(draft.get_untracked().color.starts_with('#'));
    let typed = signal(if custom_on.get_untracked() { draft.get_untracked().color } else { String::new() });
    let custom_ok = move || !custom_on.get() || browser_core::space_card::custom_color(&typed.get()).is_some();
    let ready = move || custom_ok() && ui.read_data(|s| known.with(|p| draft.get().ready(&s.model.spaces, p).is_some()));
    let back = move || ui.show(if ui.mac.get_untracked() { Screen::Browse } else { Screen::Spaces });
    on_key_with("escape", KeyOptions { when: nsh_core::keymap::When::Always, ..KeyOptions::default() }, move |_| back());
    let save = move || {
        let d = draft.get_untracked();
        let saved = std::cell::Cell::new(false);
        ui.act(|s| {
            saved.set(s.save_space(&d));
            Vec::new()
        });
        if saved.get() {
            ui.show(if d.editing.is_none() || ui.mac.get_untracked() { Screen::Browse } else { Screen::Spaces });
        }
    };
    let confirm = move || {
        if !ready() {
            return;
        }
        let d = draft.get_untracked();
        if ui.read(|s| d.separation(&s.model.spaces)) != Some(false) {
            return save();
        }
        super::panels::confirm("Share the profile's sign-ins again?", share_question(&d.name), "Delete", save);
    };
    let private = draft.get_untracked().private;
    let new = editing.is_none();
    let field = move |name: &'static str, value: fn(&SpaceDraft) -> String, set: fn(&mut SpaceDraft, String)| {
        text_field(name, name)
            .test_id(name)
            .value(move || value(&draft.get()))
            .on_change(move |v: &str| draft.update(|d| set(d, v.to_owned())))
            .on_submit(move |_: &str| if ui.mac.get_untracked() { confirm() } else { dismiss_keyboard() })
    };
    let names: Vec<String> = profiles.iter().map(|p| p.name.clone()).collect();
    let profile_rows = profiles
        .iter()
        .map(|p| (Some(p.id), p.name.clone(), Some(p.color.clone())))
        .chain([(None, "New Profile…".to_owned(), None)])
        .map(|(id, name, color)| {
            button()
                .accessibility_label(SharedString::from(name.clone()))
                .flex_row()
                .items_center()
                .gap_3()
                .min_h(px(TOUCH_TARGET))
                .px_3()
                .border_b_1()
                .border_color(Theme::separator)
                .bg(move || if draft.get().profile == id { Theme::selected() } else { Theme::clear() })
                .selected(move || draft.get().profile == id)
                .active(|s| tarn_nsh_shared::motion::pressed(s.bg(Theme::pressed)))
                .on_press(move || {
                    let spaces = ui.read(|s| s.model.spaces.clone());
                    draft.update(|d| d.pick_profile(id, &spaces));
                })
                .child(match color {
                    Some(color) => view()
                        .w(px(ICON))
                        .h(px(ICON))
                        .items_center()
                        .justify_center()
                        .child(view().w(px(10.)).h(px(10.)).rounded_full().bg(move || Theme::profile_color(&color).unwrap_or_else(Theme::muted)))
                        .into_element(),
                    None => super::controls::icon(icons::PLUS, Theme::muted).into_element(),
                })
                .child(label(name).flex_1())
                .into_element()
        })
        .collect::<Vec<_>>();
    let icons_grid = SPACE_ICONS
        .iter()
        .enumerate()
        .map(|(ix, (name, source))| {
            let chosen = move || {
                let icon = draft.get().icon;
                icon == *name || (icon.is_empty() && ix == 0)
            };
            button()
                .accessibility_label(*name)
                .w(px(TOUCH_TARGET))
                .h(px(TOUCH_TARGET))
                .items_center()
                .justify_center()
                .rounded(px(Theme::radius_row()))
                .bg(move || if chosen() { Theme::selected() } else { Theme::clear() })
                .text_color(move || if chosen() { Theme::profile_color(&draft.get().color).unwrap_or_else(Theme::text) } else { Theme::muted() })
                .selected(chosen)
                .active(|s| tarn_nsh_shared::motion::pressed(s.bg(Theme::pressed)))
                .on_press(move || draft.update(|d| d.icon = (*name).to_owned()))
                .child(glyphs::icon(source, ICON))
                .into_element()
        })
        .collect::<Vec<_>>();
    let body = view()
        .gap_2()
        .child(caption(if new { NEW_SPACE_NOTE } else { "Rename the space, give it another colour, icon or theme, or schedule it." }))
        .child(new.then(|| view().gap_2().child(section("Profile")).child(framed(view().children(profile_rows)))))
        .child(dynamic(move || {
            (draft.get().profile.is_none()).then(|| {
                view()
                    .gap_2()
                    .child(caption("Starts empty, with its own logins, cookies, site data, history and bookmarks."))
                    .child(section("Profile Name"))
                    .child(field("Profile Name", |d| d.profile_name.clone(), |d, v| d.name_profile(v)))
                    .child(dynamic({
                        let names = names.clone();
                        move || {
                            browser_core::space_card::profile_name_note(&draft.get().profile_name, names.iter().map(String::as_str))
                                .map(|note| caption(note).text_color(Secure::warning))
                        }
                    }))
                    .child(section("Profile Color"))
                    .child(swatches(move || draft.get().profile_color, move |c| draft.update(|d| d.profile_color = c.to_owned()), false, None))
            })
        }))
        .child(section(if new { "Space Name" } else { "Name" }))
        .child(field(if new { "Space Name" } else { "Name" }, |d| d.name.clone(), |d, v| d.name = v))
        .child((!private).then(|| {
            let pick = move |c: &'static str| {
                custom_on.set(false);
                draft.update(|d| d.color = c.to_owned());
            };
            let chosen = move || if custom_on.get() { String::from("#") } else { draft.get().color };
            let custom = custom_swatch(custom_on, typed, move || {
                custom_on.set(true);
                if let Some(c) = browser_core::space_card::custom_color(&typed.get_untracked()) {
                    draft.update(|d| d.color = c);
                }
            });
            view().gap_2().child(section("Color")).child(swatches(chosen, pick, true, Some(custom))).child(dynamic(move || {
                custom_on.get().then(|| {
                    text_field("Custom Color", "#3a7bd5")
                        .test_id("Custom Color")
                        .value(move || typed.get())
                        .on_change(move |v: &str| {
                            typed.set(v.to_owned());
                            if let Some(c) = browser_core::space_card::custom_color(v) {
                                draft.update(|d| d.color = c);
                            }
                        })
                        .on_submit(move |_: &str| dismiss_keyboard())
                })
            }))
        }))
        .child(section("Icon"))
        .child(view().flex_row().flex_wrap().gap_1().children(icons_grid))
        .child((!private).then(|| theme(draft, ui.read_data(|s| browser_core::theme_library::space_choices(&s.core.disk)))))
        .child((!private).then(|| {
            let toggle = move || draft.update(|d| d.separate = !d.separate);
            view().gap_1().child(super::switch_row(SEPARATE, move || draft.get().separate, toggle)).child(small(SEPARATE_NOTE))
        }))
        .child((!new && !private).then(|| schedule(draft)));
    let manage = editing.filter(|_| !private).map(|ix| {
        let (hidden, hideable, deletable, key, sign_ins) = ui.read(|s| {
            let space = s.model.spaces.get(ix);
            let deletable = s.model.can_delete_space(ix).then(|| s.model.profile_deleted_with(ix));
            let sign_ins = space.map_or("", |sp| browser_core::space_card::delete_note(&sp.space));
            (space.is_some_and(|sp| sp.space.hidden), s.model.can_hide_space(ix), deletable, space.map(|sp| (sp.private, sp.space.id)), sign_ins)
        });
        let hide = key.filter(|_| hidden || hideable).map(|(private, id)| {
            pill(if hidden { "Show Space" } else { "Hide Space" }, move || {
                ui.act(|s| {
                    s.set_space_hidden(private, id, !hidden);
                    Vec::new()
                });
                back();
            })
        });
        let delete = key.zip(deletable).map(|((private, id), profile)| {
            pill("Delete Space…", move || {
                let (question, detail) = match profile {
                    Some(_) => (
                        "Delete this space and its profile?",
                        "The last space of its profile: deletes the profile too, with its spaces, tabs and history, and its cookies and website data unless another profile shares them.",
                    ),
                    None => ("Delete this space?", "The space and all its tabs are deleted."),
                };
                super::panels::confirm(question, format!("{detail}{sign_ins}"), "Delete", move || {
                    ui.act(|s| {
                        s.delete_space_or_profile(private, id, profile);
                        Vec::new()
                    });
                    back();
                })
            })
        });
        let share = pill("Share Space\u{2026}", move || super::space_share::share(ui, ix));
        view().flex_row().flex_wrap().gap_2().child(share).children(hide).children(delete)
    });
    let footer = view()
        .flex_row()
        .flex_wrap()
        .justify_end()
        .gap_2()
        .pt_2()
        .children(manage)
        .child(view().flex_1())
        .child(pill("Cancel", back))
        .child(accent_pill(if new { "Create Space" } else { "Save" }, confirm).disabled(move || !ready()).disabled_style(|s| s.opacity(0.35)));
    (body, footer)
}

/// Edit Profile: the profile's name and colour, and Delete Profile while another profile is left.
pub fn profile_card(ui: Ui, id: store::Id) -> View {
    let profiles = ui.read_data(|s| s.profiles());
    let Some(profile) = profiles.iter().find(|p| p.id == id).cloned() else { return view() };
    let others: Vec<String> = profiles.into_iter().filter(|p| p.id != id).map(|p| p.name).collect();
    let deletable = !others.is_empty();
    let (name, color) = (signal(profile.name), signal(profile.color));
    let back = move || ui.show(Screen::Settings);
    let save = move || {
        let saved = std::cell::Cell::new(false);
        ui.act(|s| {
            saved.set(s.edit_profile(id, &name.get_untracked(), &color.get_untracked()));
            Vec::new()
        });
        if saved.get() {
            back();
        }
    };
    let ready = {
        let others = others.clone();
        move || browser_core::space_card::valid_name(&name.get(), others.iter().map(String::as_str)).is_some()
    };
    let delete = deletable.then(|| {
        pill("Delete Profile…", move || {
            let detail = "Its spaces, tabs and history are deleted, and its cookies and website data unless another profile shares them.";
            super::panels::confirm("Delete this profile?", detail, "Delete", move || {
                ui.act(|s| {
                    s.delete_profile(id);
                    Vec::new()
                });
                back();
            })
        })
    });
    view()
        .gap_2()
        .child(caption("Rename the profile or give it another colour."))
        .child(section("Name"))
        .child(
            text_field("Name", "Profile name")
                .value(move || name.get())
                .on_change(move |v: &str| name.set(v.to_owned()))
                .on_submit(move |_: &str| if ui.mac.get_untracked() { save() } else { dismiss_keyboard() }),
        )
        .child(dynamic(move || {
            browser_core::space_card::profile_name_note(&name.get(), others.iter().map(String::as_str)).map(|note| caption(note).text_color(Secure::warning))
        }))
        .child(section("Color"))
        .child(swatches(move || color.get(), move |c| color.set(c.to_owned()), false, None))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap_2()
                .pt_2()
                .children(delete)
                .child(view().flex_1())
                .child(pill("Cancel", back))
                .child(accent_pill("Save", save).disabled(move || !ready()).disabled_style(|s| s.opacity(0.35))),
        )
}

fn theme(draft: Signal<SpaceDraft>, choices: Vec<(Option<ThemeRef>, String)>) -> View {
    let choices = std::rc::Rc::new(choices);
    let step = |by: isize| {
        let choices = choices.clone();
        move || {
            let next = space_choice(&choices, draft.get_untracked().theme.as_ref(), by).and_then(|(id, _)| id.clone());
            draft.update(|d| d.theme = next);
        }
    };
    let name = {
        let choices = choices.clone();
        move || space_choice(&choices, draft.get().theme.as_ref(), 0).map(|(_, name)| name.clone()).unwrap_or_default()
    };
    view().gap_2().child(section("Theme")).child(
        view()
            .flex_row()
            .items_center()
            .gap_2()
            .child(pill("‹", step(-1)).accessibility_label("Previous Theme"))
            .child(label(name).flex_1().text_center())
            .child(pill("›", step(1)).accessibility_label("Next Theme")),
    )
}

fn schedule(draft: Signal<SpaceDraft>) -> View {
    let schedule = move || draft.get().schedule;
    let save = move |next: Schedule| draft.update(|d| d.schedule = next);
    let days: Vec<tarn_nsh_shared::controls::Segment> = [1u8, 2, 3, 4, 5, 6, 0]
        .into_iter()
        .map(|day| {
            let bit = 1u8 << day;
            (
                WEEKDAYS[day as usize].to_owned(),
                Box::new(move || schedule().days & bit != 0) as Box<dyn Fn() -> bool>,
                Box::new(move || {
                    let s = draft.get_untracked().schedule;
                    save(Schedule { days: s.days ^ bit, ..s });
                }) as Box<dyn Fn()>,
            )
        })
        .collect();
    let stepper = move |name: &'static str, start: bool| {
        let value = move || {
            let s = schedule();
            if start { s.start } else { s.end }
        };
        let step = move |delta: i8| {
            let s = draft.get_untracked().schedule;
            let next = |h: u8| (h as i8 + delta).rem_euclid(24) as u8;
            save(if start { Schedule { start: next(s.start), ..s } } else { Schedule { end: next(s.end), ..s } });
        };
        view()
            .flex_row()
            .items_center()
            .gap_2()
            .child(label(name).w(px(56.)))
            .child(pill("‹", move || step(-1)).accessibility_label(format!("Earlier {name}")))
            .child(label(move || hour_name(value())).w(px(64.)))
            .child(pill("›", move || step(1)).accessibility_label(format!("Later {name}")))
            .child(caption(move || if !start && schedule().end <= schedule().start { "next day" } else { "" }))
    };
    view()
        .gap_2()
        .child(section("Schedule"))
        .child(segmented("schedule-days", days))
        .child(stepper("From", true))
        .child(stepper("To", false))
        .child(caption("On these days and hours each window switches to this space, unless you changed space in the last hour. No days, no schedule."))
}

pub fn snapshots(ui: Ui) -> impl IntoElement {
    let name = signal(String::new());
    let rows = move || ui.read_data(|s| s.snapshots());
    let none = move || rows().is_empty();
    view()
        .gap_2()
        .child(section("Snapshots"))
        .child(text_field("Snapshot Name", "Snapshot Name").value(move || name.get()).on_change(move |v: &str| name.set(v.to_owned())).test_id("Snapshot Name"))
        .child(pill("Save Snapshot of This Space", move || {
            let n = name.get_untracked();
            let n =
                if n.trim().is_empty() { ui.read(|s| s.model.current_space().map(|c| c.space.name.clone()).unwrap_or_default()) } else { n.trim().to_owned() };
            ui.act(|s| {
                s.save_snapshot(&n, browser_core::now());
                Vec::new()
            });
            name.set(String::new());
        }))
        .child(
            framed(view().child(each(
                rows,
                |s: &store::Snapshot| s.id,
                move |snap, _| {
                    let snap = snap.get_untracked();
                    let restore = snap.clone();
                    let remove = snap.clone();
                    view()
                        .flex_row()
                        .items_center()
                        .child(
                            row_button(snap.name.clone(), Some("Restore in a new space".into()), move || {
                                ui.act(|s| {
                                    s.restore_snapshot(&restore);
                                    Vec::new()
                                });
                                ui.show(Screen::Browse);
                            })
                            .flex_1(),
                        )
                        .child(icon_button(icons::TRASH, "Delete Snapshot", move || {
                            let remove = remove.clone();
                            super::panels::confirm("Delete this snapshot?", "Its saved tabs cannot be restored afterwards.", "Delete", move || {
                                ui.act(|s| {
                                    s.delete_snapshot(&remove);
                                    Vec::new()
                                })
                            })
                        }))
                },
            )))
            .style_when(none, |s| s.hidden()),
        )
}

pub fn transfers(ui: Ui) -> impl IntoElement {
    let rows = move || ui.read(|s| s.transfers.clone());
    framed(view().child(each(
        rows,
        |t: &Transfer| (t.id.clone(), t.state.clone(), t.done),
        move |t, _| {
            let t = t.get_untracked();
            let id = t.id.clone();
            let progress = match (&t.state, t.total) {
                (TransferState::Flagged(host), _) => engine::downloads::flagged_note(host),
                (TransferState::Paused, _) => format!("Paused at {}", browser_core::library::file_size(t.done)),
                (TransferState::Saving, Some(total)) => format!("{} of {}", browser_core::library::file_size(t.done), browser_core::library::file_size(total)),
                (TransferState::Saving, None) => browser_core::library::file_size(t.done),
            };
            let command = move |name: &'static str, keep: bool| {
                let id = id.clone();
                move || ui.act(|s| s.transfer_command(&id, name, keep))
            };
            let buttons: AnyElement = match t.state {
                TransferState::Flagged(_) => view()
                    .flex_row()
                    .gap_1()
                    .child(pill("Keep", command("downloadKeep", true)))
                    .child(pill("Delete", command("downloadKeep", false)))
                    .into_element(),
                TransferState::Paused => view()
                    .flex_row()
                    .child(icon_button(icons::PLAY, "Resume", command("downloadResume", false)))
                    .child(icon_button(icons::CLOSE, "Cancel Download", command("downloadCancel", false)))
                    .into_element(),
                TransferState::Saving if t.pausable => view()
                    .flex_row()
                    .child(icon_button(icons::PAUSE, "Pause", command("downloadPause", false)))
                    .child(icon_button(icons::CLOSE, "Cancel Download", command("downloadCancel", false)))
                    .into_element(),
                TransferState::Saving => icon_button(icons::CLOSE, "Cancel Download", command("downloadCancel", false)).into_element(),
            };
            let flagged = matches!(t.state, TransferState::Flagged(_));
            let share = t.total.filter(|total| *total > 0 && !flagged).map(|total| (t.done as f32 / total as f32).clamp(0., 1.));
            view()
                .border_b_1()
                .border_color(Theme::separator)
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .min_h(px(TOUCH_TARGET))
                        .pl_3()
                        .py_1()
                        .child(file_tile(&t.name, flagged))
                        .child(
                            view()
                                .flex_1()
                                .child(label(t.name.clone()).number_of_lines(1))
                                .child(caption(progress).number_of_lines(2).style_when(move || flagged, |s| s.text_color(Secure::warning()))),
                        )
                        .child(buttons),
                )
                .child(share.map(|share| {
                    view()
                        .h(px(3.))
                        .mx_3()
                        .mb_2()
                        .rounded_full()
                        .bg(Theme::separator)
                        .overflow_hidden()
                        .child(view().h_full().w(relative(share)).bg(Theme::accent))
                }))
        },
    )))
}

pub fn file_tile(name: &str, flagged: bool) -> View {
    let source = if flagged { glyphs::TRIANGLE_ALERT } else { glyphs::named(browser_core::glyphs::file_glyph(name)).unwrap_or(glyphs::FILE_PLAIN) };
    glyph_tile(
        source,
        FILE_TILE,
        move || if flagged { Secure::control() } else { Theme::control() },
        move || if flagged { Secure::warning() } else { Theme::muted() },
    )
}

fn shield_words(labels: &[Label]) -> Vec<Words<'_>> {
    labels.iter().map(|l| Words { x: l.x, y: l.y, anchor: l.anchor, size: l.size, weight: l.weight, fill: l.fill, opacity: l.opacity, text: &l.text }).collect()
}

fn numbers(card: &Card) -> View {
    let cells = card.counters.iter().zip(browser_core::shield_card::NUMBERS).map(|((_, n), caption)| {
        view()
            .flex_1()
            .min_w(px(NUMBER_WIDTH))
            .test_id("profile-number")
            .child(text(thousands((*n).max(0) as u64)).text_size(px(TEXT_HEADING)).font_weight(FontWeight::BOLD).text_color(Theme::text))
            .child(small(caption).number_of_lines(2).max_font_size_multiplier(1.6))
            .into_element()
    });
    view().flex_row().flex_wrap().gap_x(px(20.)).gap_y(px(8.)).children(cells)
}

fn since(card: &Card, private: bool) -> String {
    match (card.days, &card.since) {
        (Some(days), Some(since)) => format!("Protected for {} · since {since}", browser_core::shield_card::days_text(days)),
        _ if private => "Counts stay in memory until the private space closes.".to_owned(),
        _ => "Counting starts with the first thing Shield stops.".to_owned(),
    }
}

fn card_room(ui: Ui) -> f32 {
    if ui.mac.get() { super::mac::pane_width() } else { window().width.0.min(crate::theme::SHEET_WIDTH) - 56. }
}

fn last_week(card: &Card) -> View {
    let days = day_totals(&card.week);
    let total: i64 = days.iter().map(|(_, n)| n).sum();
    group()
        .p_3()
        .gap_2()
        .accessible(true)
        .label(format!("Last 7 days: {} protected. {}", thousands(total as u64), day_summary(&days)))
        .child(
            view()
                .flex_row()
                .items_center()
                .child(label("Last 7 days").font_weight(FontWeight::SEMIBOLD).flex_1())
                .child(caption(format!("{} protected", thousands(total as u64)))),
        )
        .child(day_chart(&days))
}

fn top_sites(ui: Ui, card: &Card) -> View {
    let most = card.sites.iter().map(|(_, n)| *n).max().unwrap_or(0);
    let rows: Vec<AnyElement> = card
        .sites
        .iter()
        .map(|(host, n)| {
            view()
                .flex_row()
                .items_center()
                .gap_3()
                .min_h(px(32.))
                .child(label(browser_core::command::host_tail(&engine::view_policy::title(host), 40)).flex_1().number_of_lines(1))
                .child(view().w(relative(0.3)).child(share_bar(*n, most)))
                .child(label(thousands((*n).max(0) as u64)).w(px(48.)).text_right())
                .into_element()
        })
        .collect();
    let empty = rows.is_empty().then(|| caption(ui.read_data(|s| browser_core::shield_card::sites_empty(&s.core.disk))).number_of_lines(0));
    group().p_3().gap_1().child(label("Most protected sites").font_weight(FontWeight::SEMIBOLD)).children(rows).children(empty)
}

fn share_card(ui: Ui, card: &Card) {
    let drawing = front_svg(card, true);
    spawn(async move {
        let shared = browser_core::shield_card::export_path(CARD_FILE);
        if let Some(shared) = shared.ok().filter(|path| std::fs::write(path, &drawing).is_ok())
            && crate::platform::share_file(shared).await
        {
            return;
        }
        ui.act(|s| {
            s.notice = Some("Tarn could not share the card.".to_owned());
            Vec::new()
        });
    });
}

fn read_card(ui: Ui) -> Option<(Card, bool)> {
    ui.read(|s| {
        let (private, id) = s.model.profile()?;
        let store = s.core.store(private);
        let name = if private { "Private".to_owned() } else { engine::view_policy::title(&store.profile(id).ok()?.name) };
        browser_core::shield_card::read(store, id, private, name, browser_core::now()).map(|c| (c, private))
    })
}

pub fn shield_week(ui: Ui) -> impl IntoElement {
    let card = computed(move || read_card(ui));
    themed(move || {
        dynamic(move || {
            let (card, private) = card.get()?;
            let kept = if private {
                "Counts stay in memory and are gone once the private space closes."
            } else {
                "Counted on this device only and never sent anywhere."
            };
            let stats = if ui.mac.get() {
                view()
                    .flex_row()
                    .flex_wrap()
                    .gap_3()
                    .child(last_week(&card).flex_1().min_w(px(STATS_WIDTH)).test_id("profile-week"))
                    .child(top_sites(ui, &card).flex_1().min_w(px(STATS_WIDTH)).test_id("profile-sites"))
            } else {
                view()
                    .gap_3()
                    .child(last_week(&card))
                    .children((!card.sites.is_empty() || !ui.read_data(|s| browser_core::prefs::SHIELD_SITES.on(&s.core.disk))).then(|| top_sites(ui, &card)))
            };
            Some(view().gap_3().child(stats).child((!ui.mac.get()).then(|| caption(kept).number_of_lines(0))).into_element())
        })
    })
}

/// How far the card leans at its edge, in degrees, as under the pointer on the desktop.
const LEAN: f32 = 11.5;
/// How far the engraved mark floats above the card, in card points, as on the desktop (`TILT_LIFT`).
const RIDGE_LIFT: f32 = 11.;

/// The card leans towards a finger dragged over it, as far as it leans under the pointer on the
/// desktop (`ui::tilt`), and springs back when it lifts.
fn leaning(face: View, (across, down): (AnimatedValue, AnimatedValue), half_w: f32, half_h: f32) -> View {
    face.bind_transform(nsh_core::TransformKind::RotateY, &across.interpolate(&[-half_w, half_w], &[-LEAN, LEAN]))
        .bind_transform(nsh_core::TransformKind::RotateX, &down.interpolate(&[-half_h, half_h], &[LEAN, -LEAN]))
        .claim_touches(TouchClaim::on_pan(PanActivation::default()))
        .pan_values(Some(&across), Some(&down))
        .on_pan_end(move |_: &PanEvent| {
            let spring = Spring::new(420.).damping_ratio(0.8);
            drop(across.spring(0., spring));
            drop(down.spring(0., spring));
        })
}

/// The engraved mark, floating above the face: it slides towards the side the card leans to, as
/// its near ridges rise off the face on the desktop's tilted frame.
fn ridges(card: &Card, (across, down): (AnimatedValue, AnimatedValue), scale: f32) -> View {
    let (half_w, half_h, rise) = (W as f32 * scale / 2., H as f32 * scale / 2., RIDGE_LIFT * LEAN.to_radians().sin() * scale);
    view()
        .absolute()
        .left(px(0.))
        .top(px(0.))
        .child(picture(&engraving_svg(card), W as f32, H as f32, &[], scale))
        .bind_transform(nsh_core::TransformKind::TranslateX, &across.interpolate(&[-half_w, half_w], &[-rise, rise]))
        .bind_transform(nsh_core::TransformKind::TranslateY, &down.interpolate(&[-half_h, half_h], &[-rise, rise]))
}

pub fn shield_card(ui: Ui) -> impl IntoElement {
    let flipped = signal(false);
    let lean = (animated_value(0.), animated_value(0.));
    let card = computed(move || read_card(ui));
    // The face fades in when it shows and when it turns, not when its counts or the room change.
    let shown_side = stored(None::<bool>);
    themed(move || {
        dynamic(move || {
            let (card, private) = card.get()?;
            let turned = flipped.get();
            let fade = if shown_side.with(|s| s.replace(turned)) == Some(turned) { motion() } else { tarn_nsh_shared::motion::fade_in() };
            let room = card_room(ui);
            let wide = room >= W as f32 + HERO_GAP + HERO_COLUMN;
            let scale = (room / W as f32).min(1.);
            let still = tarn_nsh_shared::motion::reduced();
            let (base, shapes, labels) = if turned { back(&card) } else { front(&card, still) };
            let counts = card.counters.iter().map(|(name, n)| format!("{name}: {}", thousands((*n).max(0) as u64))).collect::<Vec<_>>().join(", ");
            let name = if turned {
                format!("Shield card, stamps side: {}. Tap to turn.", stamps_text(&card.stamps))
            } else {
                format!("Shield card of {}: {counts}. Tap to turn.", card.name)
            };
            let flip = move || flipped.update(|b| *b = !*b);
            let shared = card.clone();
            let face = button()
                .accessibility_label(SharedString::from(name))
                .on_press(flip)
                .flex_none()
                .rounded(px(Theme::radius_card() * scale))
                .overflow_hidden()
                .shadow(Theme::elevation(6., 18.))
                .active(|s| tarn_nsh_shared::motion::pressed(s.opacity(0.85)))
                .bind_motion(&fade)
                .child(picture(&face(base, &shapes), W as f32, H as f32, &shield_words(&labels), scale))
                .children((!turned && !still).then(|| ridges(&card, lean, scale)));
            let face = view().flex_none().child(face);
            let face = if still { face } else { leaning(face, lean, W as f32 * scale / 2., H as f32 * scale / 2.) };
            let design = move || {
                ui.act(|s| {
                    if let Some((private, id)) = s.model.profile() {
                        s.core.store(private).new_shield_design(id).ok();
                    }
                    Vec::new()
                })
            };
            let actions = view()
                .gap_2()
                .child(pill_grid(vec![icon_pill(glyphs::RELOAD, "Flip", flip), icon_pill(glyphs::PALETTE, "Change Design", design)]))
                .child((!private).then(|| icon_pill(glyphs::SHARE, "Share Card", move || share_card(ui, &shared))));
            let column = view()
                .flex_1()
                .min_w(px(0.))
                .gap_3()
                .child(
                    view()
                        .child(label(card.name.clone()).text_size(px(TEXT_HEADING)).font_weight(FontWeight::BOLD).number_of_lines(1))
                        .child(small(since(&card, private))),
                )
                .child(numbers(&card))
                .child(
                    view()
                        .gap_1()
                        .child(
                            view()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(label("Shield level"))
                                .child(super::panels::default_levels(ui).flex_none().test_id("profile-levels")),
                        )
                        .child(small(browser_core::shield_card::motto(card.level).1)),
                )
                .child(actions);
            let hero = if wide {
                view().flex_row().items_start().gap(px(HERO_GAP)).child(face).child(column)
            } else {
                view().gap_3().child(view().items_center().child(face)).child(column)
            };
            Some(hero.test_id("profile-hero").into_element())
        })
    })
}

pub fn picking_banner(ui: Ui) -> impl IntoElement {
    dynamic(move || {
        let hint = ui.read(|s| match (s.picking, s.capturing) {
            (Some(_), _) => Some("Tap an element to hide it on this site."),
            (None, Some(_)) => Some(browser_core::capture::ELEMENT_HINT_TOUCH),
            (None, None) => None,
        });
        hint.map(|hint| {
            surface(Theme::radius_panel())
                .flex_row()
                .items_center()
                .gap_2()
                .mx_3()
                .my_1()
                .pl_4()
                .pr_2()
                .py_2()
                .shadow(Theme::elevation(4., 14.))
                .child(label(hint).flex_1())
                .child(pill("Cancel", move || ui.act(|s| s.cancel_pick())))
        })
    })
}

#[cfg(target_os = "android")]
const LICENCES_TEXT: &str = include_str!("../../../../packaging/third-party-licenses-android.txt");
#[cfg(not(target_os = "android"))]
const LICENCES_TEXT: &str = include_str!("../../../../packaging/third-party-licenses-ios.txt");

fn licence_sections() -> &'static [browser_core::licences::Section] {
    static SECTIONS: std::sync::LazyLock<Vec<browser_core::licences::Section>> = std::sync::LazyLock::new(|| browser_core::licences::sections(LICENCES_TEXT));
    &SECTIONS
}

pub fn licences(ui: Ui) -> impl IntoElement {
    let query = signal(String::new());
    let rows = move || browser_core::licences::matching(licence_sections(), &query.get()).into_iter().map(|(ix, _)| ix).collect::<Vec<_>>();
    view()
        .gap_2()
        .child(caption("The software Tarn is built from and its licences, as shipped with this version."))
        .child(
            text_field("Search licences", "Search licences")
                .value(move || query.get())
                .on_change(move |v: &str| query.set(v.to_owned()))
                .auto_capitalize(AutoCapitalize::None),
        )
        .child(framed(view().child(each(
            rows,
            |ix: &usize| *ix,
            move |ix, _| {
                let ix = ix.get_untracked();
                row_button(licence_sections()[ix].title.clone(), None, move || ui.show(Screen::Licence(ix)))
            },
        ))))
}

pub fn licence(ix: usize) -> impl IntoElement {
    let section = licence_sections().get(ix);
    view().gap_3().px_1().children(section.map(|s| {
        view()
            .gap_3()
            .child(text(s.title.clone()).text_size(px(TEXT_HEADING)).font_weight(FontWeight::BOLD).text_color(Theme::text))
            .child(text(s.body.clone()).text_color(Theme::text).selectable(true))
    }))
}

pub fn heading_for(screen: Screen) -> Option<&'static str> {
    Some(match screen {
        Screen::Reader => "Reader",
        Screen::Source => "Page Source",
        Screen::FindTabs => "Find in Tabs",
        Screen::Qr => "QR Code",
        Screen::Snippets => "Insert Snippet",
        Screen::Assistant => "Assistant",
        Screen::ReadingList => "Reading List",
        Screen::Bookmarks(_) => "Bookmarks",
        Screen::Move(_) => "Move Tab",
        Screen::SpaceNew => "New Space",
        Screen::SpaceEdit(_) => "Edit Space",
        Screen::ProfileEdit(_) => "Edit Profile",
        Screen::QuickLink(None) => browser_core::quick_links::ADD,
        Screen::QuickLink(Some(_)) => browser_core::quick_links::EDIT,
        Screen::Licences => "Open-Source Licences",
        Screen::Licence(_) => "Licence",
        _ => return None,
    })
}
