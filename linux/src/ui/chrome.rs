// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The sidebar's own parts: navigation at its top, with the address pill below while it holds the
//! toolbar (`Browser::sidebar_chrome`), chats and Tidy in the list, downloads, the space switcher and the
//! profile at its bottom edge.

use nsh_core::prelude::*;
use store::Id;

use super::panels::{heading, menu_row, popover};
use super::{Panel, Ui, act, assistant, extensions, show, site_tile};
use crate::browser::Browser;
use crate::controls::{self, body, group, icon_button, small, title};
use crate::icons;
use crate::theme::{SYSTEM_FONT, Secure, TOOLBAR_HEIGHT, Theme, themed};
use tarn_nsh_shared::toolbar::tool_button;

const PILL: f32 = 36.;
/// How far the shield sits from the pill's edge on every side, so their curves run parallel.
const PILL_INSET: f32 = 4.;
const SHIELD: f32 = PILL - 2. * PILL_INSET;

/// Back, Forward and Reload, their tooltips on `side`, away from the page.
pub(super) fn history(ui: Ui, side: Placement) -> View {
    view()
        .flex_row()
        .items_center()
        .gap(px(2.))
        .child(listed(ui, icons::BACK, "Back", side, true, move || !ui.snap.with(|s| s.can_back)))
        .child(listed(ui, icons::FORWARD, "Forward", side, false, move || !ui.snap.with(|s| s.can_forward)))
        .child(super::reload_button(ui))
}

/// Back (`true`) or Forward, whose long press or right-click lists that side.
fn listed(ui: Ui, icon: &str, name: &str, side: Placement, back: bool, disabled: impl Fn() -> bool + 'static) -> View {
    let press = move || act(ui, |b| if back { b.back() } else { b.forward() });
    let hold = (browser_core::page_history::heading(back), move || super::page_history::ask(ui, back));
    tarn_nsh_shared::toolbar::hold_tool_button(icon, name, side, press, hold).disabled(disabled).disabled_style(|s| s.text_color(Theme::faint()))
}

pub(super) fn header(ui: Ui) -> View {
    let top = view()
        .flex_row()
        .items_center()
        .h(px(TOOLBAR_HEIGHT - 8.))
        .pl_1()
        .child(tool_button(icons::SIDEBAR, "Hide Sidebar", Placement::Right, move || super::toggle_sidebar(ui)))
        .child(view().flex_1())
        .child(history(ui, Placement::Bottom));
    let chrome = computed(move || ui.snap.with(|s| s.chrome));
    view().flex_col().pb(px(6.)).child(themed(move || top.clone())).child(when(move || chrome.get(), move || address(ui)))
}

/// The address field as a round pill, with the extension buttons beside it.
fn address(ui: Ui) -> View {
    let hovered = signal(false);
    let host = move || {
        ui.snap.with(|s| if s.url == crate::browser::START_URL { None } else { url::Url::parse(&s.url).ok().map(|u| browser_core::command::address(&u)) })
    };
    let shown =
        controls::pressable("Address", move || super::open_palette(ui)).flex_row().flex_1().min_w(px(0.)).h_full().items_center().child(dynamic(move || {
            let Some((host, insecure)) = host() else {
                return view().flex_1().min_w(px(0.)).child(body("Search or type a URL").text_color(Secure::faint()).truncate());
            };
            let color = if insecure { Secure::warning() } else { Secure::text() };
            // "Not Secure" gives way first and keeps "Not"; the host is clipped from the start, so a
            // host too wide for the pill keeps its registrable domain.
            view()
                .flex_row()
                .flex_1()
                .min_w(px(0.))
                .gap(px(4.))
                .children(insecure.then(|| {
                    view().min_w(px(34.)).flex_shrink(1000.).overflow_hidden().child(body("Not Secure —").text_color(color).number_of_lines(1).flex_shrink(0.))
                }))
                .child(view().flex_row().flex_shrink(1.).min_w(px(0.)).overflow_hidden().justify_end().child(body(host).text_color(color).flex_shrink(0.)))
                .child(view().flex_1())
        }));
    let has_host = computed(move || !ui.snap.with(|s| s.host.is_empty()));
    let pill = view()
        .flex_row()
        .flex_1()
        .min_w(px(0.))
        .items_center()
        .gap_2()
        .h(px(PILL))
        .pl(px(PILL_INSET - 1.))
        .pr(px(4.))
        .rounded(px(PILL / 2.))
        .bg(Secure::chip)
        .shadow(tarn_nsh_shared::theme::secure_sink())
        .border_1()
        .border_color(move || if ui.editing.get() { Theme::accent_text() } else { Theme::clear() })
        .font_family(SYSTEM_FONT)
        .map(|v| tarn_nsh_shared::glass::secure(v, || PILL / 2., Secure::chip))
        .on_layout(move |_: &Bounds<Points>| tarn_nsh_shared::request::remeasure(ui.pointer))
        .on_mouse_enter(move |_: &MouseEvent| hovered.set(true))
        .on_mouse_leave(move |_: &MouseEvent| hovered.set(false))
        .on_context_menu(move |_: &ContextMenuEvent| super::address_menu(ui))
        .child(themed(move || {
            if !has_host.get() {
                view().w(px(28.)).items_center().text_color(Secure::muted()).child(icons::icon(icons::SEARCH, 16.)).into_element()
            } else {
                super::shield_chip(ui).rounded_full().h(px(SHIELD)).min_w(px(SHIELD)).px(px((SHIELD - super::CHIP_GLYPH) / 2.)).justify_center().into_element()
            }
        }))
        .child(shown)
        .child(super::request_mark(ui))
        .child(super::reader_chip(ui))
        .child(super::share_chip(ui, hovered));
    view().flex_row().items_center().gap_1().px(px(2.)).child(pill).child(themed(move || extensions::buttons(ui)))
}

/// Today's events at the top of the sidebar, while the profile has the calendar on (S36).
pub(super) fn calendar(ui: Ui) -> AnyElement {
    tarn_nsh_shared::calendar::section(
        &crate::calendar::SOURCE_EDS,
        ui.calendar,
        move || ui.snap.with(|s| s.calendar),
        move |url| {
            act(ui, |b| {
                b.open_link_tab(url.as_str(), false);
            });
        },
    )
}

/// The profile's latest assistant chats under a header that folds them and starts a new one.
pub(super) fn chats(ui: Ui) -> AnyElement {
    themed(move || {
        let rows = ui.snap.with(|s| s.chats.clone())?;
        let open = ui.chats_open.get();
        let header = controls::row("Chats", move || ui.chats_open.update(|o| *o = !*o))
            .h(move || px(Theme::tab_row()))
            .pl(px(10.))
            .pr(px(2.))
            .gap_1()
            .text_color(Theme::muted())
            .child(body("Chats").text_color(Theme::muted()))
            .child(view().text_color(Theme::faint()).child(icons::icon(if open { icons::CHEVRON_DOWN } else { icons::CHEVRON_RIGHT }, 12.)))
            .child(view().flex_1())
            .child(icon_button(icons::SQUARE_PEN, "New Chat", move || new_chat(ui)));
        let header = super::keyboard_row(ui, "chats".to_owned(), header);
        let shown = ui.assistant.get().then(|| ui.chat.saved()).flatten();
        let rows = rows.into_iter().filter(|_| open).map(|row| {
            let id = row.id;
            let button = controls::row(row.title.clone(), move || open_chat(ui, id))
                .h(move || px(Theme::tab_row()))
                .pl(px(10.))
                .gap(px(10.))
                .bg(if shown == Some(id) { Theme::selected() } else { Theme::clear() })
                .child(view().w(px(16.)).items_center().text_color(Theme::muted()).child(icons::icon(icons::MESSAGE_CIRCLE, 14.)))
                .child(body(browser_core::text::bounded_title(&row.title)).flex_1().truncate())
                .child(small(row.when).text_color(Theme::faint()));
            super::keyboard_row(ui, format!("chat-{id}"), button).into_element()
        });
        Some(
            view()
                .flex_col()
                .gap(px(2.))
                .mt_1()
                .child(view().on_context_menu(move |_: &ContextMenuEvent| show(ui, Panel::Chats)).child(header))
                .children(rows.collect::<Vec<_>>()),
        )
    })
}

pub(super) fn bookmarks(ui: Ui) -> AnyElement {
    use browser_core::bookmarks::{SidebarRow, title_or_host};
    themed(move || {
        let (rows, open) = ui.snap.with(|s| (s.bookmarks.clone(), s.bookmarks_open));
        let rows = rows?;
        let header = controls::row("Bookmarks", move || act(ui, |b| b.bookmarks_open = !b.bookmarks_open))
            .h(move || px(Theme::tab_row()))
            .pl(px(10.))
            .pr(px(2.))
            .gap_1()
            .text_color(Theme::muted())
            .child(body("Bookmarks").text_color(Theme::muted()))
            .child(view().text_color(Theme::faint()).child(icons::icon(if open { icons::CHEVRON_DOWN } else { icons::CHEVRON_RIGHT }, 12.)))
            .child(view().flex_1())
            .child(icon_button(icons::LIBRARY, "Manage Bookmarks", move || super::library::open_bookmarks(ui, None, None)));
        let header = super::keyboard_row(ui, "bookmarks".to_owned(), header);
        let header_hovered = signal(false);
        let header = view()
            .rounded(px(Theme::radius_row()))
            .bg(move || if header_hovered.get() && ui.mark_drag.with(Option::is_some) { Theme::accent_soft() } else { Theme::clear() })
            .on_mouse_enter(move |_: &MouseEvent| header_hovered.set(true))
            .on_mouse_leave(move |_: &MouseEvent| header_hovered.set(false))
            .on_mouse_up(move |_: &MouseEvent| {
                if let Some(id) = ui.mark_drag.get_untracked() {
                    super::split::release(ui);
                    act(ui, |b| b.bookmark_to_top(id));
                }
            })
            .child(header);
        let below = browser_core::bookmarks::children_below(&rows);
        let mut open_folders: Vec<(usize, Id)> = Vec::new();
        let rows = rows.into_iter().enumerate().map(|(ix, row)| {
            let mark = match &row {
                SidebarRow::Mark { bookmark, depth, .. } => {
                    open_folders.retain(|(d, _)| d < depth);
                    let inside = open_folders.iter().map(|(_, id)| *id).collect::<Vec<_>>();
                    open_folders.push((*depth, bookmark.id));
                    Some(MarkDrag { id: bookmark.id, folder: bookmark.url.is_none(), children_below: below[ix], inside })
                }
                SidebarRow::More { .. } => None,
            };
            let (depth, leading, name, key): (usize, AnyElement, String, String) = match &row {
                SidebarRow::Mark { bookmark, depth, open } => match &bookmark.url {
                    Some(url) => {
                        let host = url::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default();
                        (*depth, site_tile(ui, &host, 16.).into_element(), title_or_host(&bookmark.title, url), bookmark_key(ix, &row))
                    }
                    None => {
                        let glyph = icons::icon(if *open { icons::FOLDER_OPEN } else { icons::FOLDER }, 14.);
                        (*depth, view().text_color(Theme::muted()).child(glyph).into_element(), bookmark.title.clone(), bookmark_key(ix, &row))
                    }
                },
                SidebarRow::More { depth, hidden, .. } => {
                    let glyph = view().text_color(Theme::faint()).child(icons::icon(icons::LIBRARY, 14.)).into_element();
                    (*depth, glyph, format!("{hidden} more in the Library"), bookmark_key(ix, &row))
                }
            };
            let button = controls::row(name.clone(), move || match &row {
                SidebarRow::Mark { bookmark, .. } => match bookmark.url.clone() {
                    Some(url) => act(ui, move |b| b.open_bookmark(&url)),
                    None => {
                        let id = bookmark.id;
                        act(ui, move |b| b.toggle_bookmark_folder(id));
                    }
                },
                SidebarRow::More { folder, .. } => super::library::open_bookmarks(ui, *folder, None),
            })
            .h(move || px(Theme::tab_row()))
            .pl(px(10. + 14. * depth as f32))
            .gap(px(10.))
            .child(view().w(px(16.)).items_center().child(leading))
            .child(body(browser_core::text::bounded_title(&name)).flex_1().truncate());
            let frame = view().on_context_menu(move |_: &ContextMenuEvent| show(ui, Panel::SidebarBookmarks));
            match mark {
                Some(mark) => {
                    let id = mark.id;
                    mark_drag(ui, frame, mark).child(super::keyboard_row(ui, key, button.on_press_down(move || ui.mark_drag.set(Some(id))))).into_element()
                }
                None => frame.child(super::keyboard_row(ui, key, button)).into_element(),
            }
        });
        Some(
            view()
                .flex_col()
                .gap(px(2.))
                .mt_1()
                .child(view().on_context_menu(move |_: &ContextMenuEvent| show(ui, Panel::SidebarBookmarks)).child(header))
                .children(rows.collect::<Vec<_>>()),
        )
    })
}

struct MarkDrag {
    id: Id,
    folder: bool,
    children_below: bool,
    /// The open folders the row sits in, which a dragged one cannot drop below itself.
    inside: Vec<Id>,
}

/// A sidebar bookmark row as a drop target for the bookmark being dragged: above or below it, into
/// it when it is a folder, or as the first child of an open folder.
fn mark_drag(ui: Ui, frame: View, mark: MarkDrag) -> View {
    use browser_core::bookmarks::{Place, drop_place};
    let MarkDrag { id, folder, children_below, inside } = mark;
    let place = move || ui.mark_drop.with(|d| d.filter(|(t, _)| *t == id).map(|(_, p)| p));
    frame
        .relative()
        .rounded(px(Theme::radius_row()))
        .bg(move || if place() == Some(Place::Into) { Theme::accent_soft() } else { Theme::clear() })
        .on_mouse_move(move |e: &MouseEvent| {
            let Some(dragged) = ui.mark_drag.get_untracked() else { return };
            let target = (dragged != id && !inside.contains(&dragged)).then(|| (id, drop_place(folder, children_below, e.position.y.0 / Theme::tab_row())));
            if ui.mark_drop.get_untracked() != target {
                ui.mark_drop.set(target);
            }
        })
        .on_mouse_leave(move |_: &MouseEvent| {
            if ui.mark_drop.with_untracked(|d| d.is_some_and(|(t, _)| t == id)) {
                ui.mark_drop.set(None);
            }
        })
        .on_mouse_up(move |_: &MouseEvent| {
            let (dragged, target) = (ui.mark_drag.get_untracked(), ui.mark_drop.get_untracked());
            if let (Some(dragged), Some((_, place))) = (dragged, target.filter(|(t, _)| *t == id)) {
                super::split::release(ui);
                act(ui, |b| b.drop_bookmark(dragged, id, place));
            }
        })
        .child(dynamic(move || {
            let line = view().absolute().left(px(6.)).right(px(6.)).h(px(2.)).rounded_full().bg(Theme::accent());
            match place()? {
                Place::Into => None,
                Place::Before => Some(line.top(px(-2.))),
                Place::After | Place::First => Some(line.bottom(px(-2.))),
            }
        }))
}

pub(super) fn bookmark_key(ix: usize, row: &browser_core::bookmarks::SidebarRow) -> String {
    match row {
        browser_core::bookmarks::SidebarRow::Mark { bookmark, .. } => format!("bookmark-{}", bookmark.id),
        browser_core::bookmarks::SidebarRow::More { .. } => format!("bookmark-more-{ix}"),
    }
}

pub(super) fn bookmarks_menu(ui: Ui) -> AnyElement {
    popover()
        .child(heading(ui, title("Bookmarks")))
        .child(
            group()
                .child(menu_row("Manage Bookmarks", None, move || super::library::open_bookmarks(ui, None, None)))
                .child(menu_row("Hide Bookmarks in Sidebar", None, move || {
                    ui.panel.set(Panel::None);
                    super::set_pref(browser_core::prefs::SIDEBAR_BOOKMARKS, false);
                }))
                .child(menu_row("Customize in Settings…", None, move || super::open_settings(ui, tarn_nsh_shared::panes::Pane::Appearance))),
        )
        .into_element()
}

fn new_chat(ui: Ui) {
    ui.chat.finish(assistant::Host(ui));
    ui.chat.close();
    assistant::open(ui, false);
}

fn open_chat(ui: Ui, id: Id) {
    if ui.chat.restore(assistant::Host(ui), id) {
        assistant::open(ui, false);
    }
    // Redraws the list, which marks the chat now open.
    act(ui, |_| {});
}

pub(super) fn chats_menu(ui: Ui) -> AnyElement {
    popover()
        .child(heading(ui, title("Chats")))
        .child(
            group()
                .child(menu_row("Hide Chats in Sidebar", None, move || {
                    ui.panel.set(Panel::None);
                    super::set_pref(browser_core::prefs::SIDEBAR_CHATS, false);
                }))
                .child(menu_row("Customize in Settings…", None, move || super::open_settings(ui, tarn_nsh_shared::panes::Pane::Appearance))),
        )
        .into_element()
}

/// A rule across the list, with Tidy, which sorts the loose tabs into groups.
pub(super) fn tidy(ui: Ui) -> View {
    let enabled = move || ui.snap.with(|s| s.cleanable);
    let color = move || if enabled() { Theme::muted() } else { Theme::faint() };
    let button = controls::row("Tidy: sort loose tabs into groups", move || {
        if enabled() {
            tarn_nsh_shared::motion::resort();
            act(ui, Browser::clean_up_tabs);
        }
    })
    .h(px(22.))
    .px(px(6.))
    .gap_1()
    .text_color(color)
    .child(icons::icon(icons::BROOM_SPARKLES, 13.))
    .child(small("Tidy").text_color(color));
    let button = super::keyboard_row(ui, "tidy".to_owned(), button);
    view().flex_row().items_center().gap_2().mx_2().my_1().h(px(24.)).child(view().flex_1().h(px(1.)).bg(Theme::hairline())).child(
        view()
            .tooltip(controls::tip("Tidy: sort loose tabs into groups — right-click or Shift+F10 for more", Placement::Top))
            .on_context_menu(move |_: &ContextMenuEvent| show(ui, Panel::Organize))
            .child(button),
    )
}

/// A closed card's first site icons and how many tabs it holds.
pub(super) fn summary(ui: Ui, (hosts, count): (Vec<String>, usize)) -> View {
    view()
        .flex_row()
        .items_center()
        .gap_1()
        .children(hosts.iter().map(|h| site_tile(ui, h, 14.).into_element()).collect::<Vec<_>>())
        .children((count > 0).then(|| small(count.to_string()).pl_1().pr(px(6.))))
}

/// What waits on the user outside the page: an agent at work in this window, or its question.
pub(super) fn pills(ui: Ui) -> AnyElement {
    themed(move || {
        let (text, asking) = ui.snap.with(|s| s.agent.as_ref().map(|a| (a.text.clone(), a.asking)))?;
        let tint = if asking { Theme::warning() } else { Theme::muted() };
        Some(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .mx(px(6.))
                .mb_1()
                .h(px(40.))
                .px_3()
                .rounded(px(20.))
                .bg(Theme::raised())
                .border_1()
                .border_color(Theme::hairline())
                .accessible(true)
                .label(browser_core::text::bounded_title(&text))
                .tooltip(controls::tip(&browser_core::text::bounded_title(&text), Placement::Top))
                .child(view().text_color(tint).child(icons::icon(icons::SPARKLES, 14.)))
                .child(
                    body(if asking { "Agent needs you" } else { "Agent at work" })
                        .text_color(if asking { Theme::warning() } else { Theme::text() })
                        .flex_1()
                        .truncate(),
                ),
        )
    })
}

/// Downloads, the space switcher and the profile, under the list.
pub(super) fn footer(ui: Ui) -> View {
    view()
        .flex_row()
        .items_center()
        .gap_1()
        .h(px(44.))
        .px_1()
        .child(view().min_w(px(30.)).child(super::downloads_button(ui)))
        .child(
            view()
                .flex_row()
                .flex_1()
                .min_w(px(0.))
                .items_center()
                .justify_center()
                .child(themed(move || space_dots(ui)))
                .child(themed(move || space_switcher(ui))),
        )
        .child(view().w(px(30.)).child(avatar(ui)))
}

fn space_dots(ui: Ui) -> View {
    let (shown, spaces) = ui.snap.with(|s| (s.space_dots.clone(), s.spaces.clone()));
    let dots: Vec<_> = shown
        .dots
        .iter()
        .filter_map(|&ix| spaces.iter().find(|s| s.ix == ix))
        .map(|s| tarn_nsh_shared::sidebar::SpaceDot { ix: s.ix, name: s.name.clone(), color: s.color.clone(), private: s.private, current: s.current })
        .collect();
    let more = shown.more + shown.dots.len() - dots.len();
    let pick = move |ix| {
        tarn_nsh_shared::motion::space_switch();
        act(ui, |b| b.switch_space_by_user(ix));
    };
    let open = move || {
        if let Some(key) = ui.snap.with_untracked(|s| s.space) {
            show(ui, Panel::SpaceMenu(key));
        }
    };
    tarn_nsh_shared::sidebar::space_dots(dots, more, pick, open)
}

fn space_switcher(ui: Ui) -> nsh_base::ButtonElement {
    let name = move || ui.snap.with(|s| s.space_name.clone());
    let open = move || {
        if let Some(key) = ui.snap.with_untracked(|s| s.space) {
            show(ui, Panel::SpaceMenu(key));
        }
    };
    controls::row(move || Some(SharedString::from(format!("Space {}", name()))), open)
        .min_w(px(0.))
        .h(px(28.))
        .px_2()
        .gap_1()
        .child(dynamic(move || {
            let (private, burner) = ui.snap.with(|s| (s.private, s.burner));
            private.then(|| view().text_color(Theme::warning()).child(icons::icon(if burner { icons::FLAME } else { icons::HAND }, 14.)))
        }))
        .child(text(name).text_size(px(13.)).text_color(Theme::text()).truncate())
        .child(view().text_color(Theme::muted()).child(icons::icon(icons::CHEVRON_UP, 12.)))
}

fn avatar(ui: Ui) -> AnyElement {
    themed(move || {
        let (id, name, color) = ui.snap.with(|s| s.avatar.clone())?;
        let fill = Theme::profile_color(&color).unwrap_or(Theme::faint());
        let initial: String = name.trim().chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
        let name = browser_core::text::bounded_title(&name);
        Some(
            view().tooltip(controls::tip(&name, Placement::Top)).child(
                controls::pressable(format!("Profile {name}"), move || show(ui, Panel::Profile(id)))
                    .w(px(30.))
                    .h(px(30.))
                    .rounded_full()
                    .items_center()
                    .justify_center()
                    .child(
                        view()
                            .w(px(22.))
                            .h(px(22.))
                            .rounded_full()
                            .bg(fill)
                            .items_center()
                            .justify_center()
                            .child(text(initial).text_size(px(11.)).font_weight(FontWeight::BOLD).text_color(Theme::on_fill(fill))),
                    ),
            ),
        )
    })
}

/// `id` is `None` for a private space's profile, which is not edited from here.
pub(super) fn profile_menu(ui: Ui, id: Option<Id>) -> AnyElement {
    let run = move |command| {
        use browser_core::menus::Command as C;
        match command {
            C::Settings => show(ui, Panel::Settings),
            C::Library => show(ui, Panel::Library),
            C::NewSpace => show(ui, Panel::NewSpace),
            C::EditProfile(id) => {
                ui.panel.set(Panel::None);
                super::profiles::open_profile_card(ui, Some(id));
            }
            C::NewProfile => {
                ui.panel.set(Panel::None);
                super::profiles::open_profile_card(ui, None);
            }
            _ => {}
        }
    };
    popover()
        .child(heading(ui, title("Profile")))
        .children(super::panels::menu_rows(ui, browser_core::menus::profile(id), std::rc::Rc::new(run)))
        .into_element()
}

/// The page toolbar while the sidebar holds it: only the developer buttons stay above the page.
pub(super) fn folded_toolbar(ui: Ui) -> AnyElement {
    dynamic(move || {
        ui.snap.with(|s| s.devtools).then(|| {
            view()
                .flex_row()
                .items_center()
                .justify_end()
                .gap(px(2.))
                .h(px(TOOLBAR_HEIGHT))
                .child(super::devtools::responsive_button(ui))
                .child(super::devtools::measure_button(ui))
        })
    })
}

/// A tab dropped on an empty folder card moves into the folder.
pub(super) fn drop_into_folder(ui: Ui, id: Id) {
    if let Some(dragged) = ui.dragging.get_untracked() {
        super::split::release(ui);
        act(ui, |b: &mut Browser| b.move_to_folder(dragged, id));
    }
}

pub(super) fn bookmark_bar(ui: Ui) -> AnyElement {
    themed(move || {
        let items = ui.snap.with(|s| s.bookmark_bar.clone())?;
        let empty = items.is_empty();
        let buttons = items
            .into_iter()
            .map(|item| {
                let id = item.id;
                let leading = match &item.url {
                    Some(url) => {
                        let host = url::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default();
                        site_tile(ui, &host, 16.).into_element()
                    }
                    None => view().text_color(Theme::muted()).child(icons::icon(icons::FOLDER, 14.)).into_element(),
                };
                let button = controls::row(item.title.clone(), move || match &item.url {
                    Some(url) => act(ui, |b| b.open_bookmark(url)),
                    None => super::library::open_bookmarks(ui, Some(id), None),
                })
                .h(px(26.))
                .max_w(px(168.))
                .child(leading)
                .child(body(item.title).truncate());
                super::keyboard_row(ui, format!("bookmark-bar-{id}"), button)
            })
            .collect::<Vec<_>>();
        let mut strip = view().flex_row().items_center().children(buttons);
        if empty {
            strip = strip.child(small("Add bookmarks or create a folder").text_color(Theme::muted()).truncate());
        }
        Some(
            view()
                .flex_row()
                .items_center()
                .h(px(34.))
                .px_2()
                .gap_1()
                .child(scroll().horizontal().scrollbar(false).flex_1().min_w(px(0.)).child(strip))
                .child(icon_button(icons::PLUS, "New Bookmarks Folder", move || {
                    let mut folder = None;
                    act(ui, |b| folder = b.new_bookmark_folder(None));
                    if folder.is_some() {
                        super::library::open_bookmarks(ui, None, folder);
                    }
                }))
                .child(icon_button(icons::LIBRARY, "All Bookmarks", move || super::library::open_bookmarks(ui, None, None))),
        )
    })
}
