// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a detail step shows beside its question: the window in small, drawn from the choices and
//! the active theme.

use browser_core::layout::TabPlacement;
use browser_core::onboarding::{APPS, CTRL_TAB, Client, SAMPLE_TABS, app_brand, archive_label, habits, new_tab_label, privacy};
use browser_core::prefs::{COMPACT, DIM_SLEEPING, Switch, UNREAD_DOTS};
use browser_core::shortcuts::CtrlTab;
use browser_core::theme_library;

use super::details::{Draw, app_tile, engine_tile, floats, frame_name, privacy_rows};
use super::scenes::{card_face, mark, shadow};
use super::*;

const WINDOW: (f32, f32) = (470.0, 320.0);
const POPOVER: (f32, f32) = (2.0, 5.0);
const FLOATING: (f32, f32) = (4.0, 14.0);
const PAGE: (f32, f32) = (6.0, 24.0);
/// What stands under the preview, and the room the stage keeps around both.
const UNDER: f32 = 48.0;
const AROUND: f32 = 24.0;
const HOSTS: [&str; 3] = ["mail.google.com", "docs.google.com", "linear.app"];

impl Draw<'_> {
    fn small(&self, words: &str) -> El {
        self.words(words, 10.0, 400.0).truncate().shrink().min_w(0.0)
    }

    fn tool(&self, name: &'static str, size: f32) -> El {
        glyph(name, size, self.muted())
    }

    fn habit(&self, switch: Switch) -> bool {
        let on = &self.setup.flow.choices.habits;
        browser_core::onboarding::HABITS.iter().position(|h| h.switch == switch).is_some_and(|ix| on[ix])
    }

    fn colour(&self, colour: u32) -> Color {
        Color::srgba(colour)
    }
}

fn over() -> El {
    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
}

fn line(colour: u32) -> El {
    el().w_full().h(1.0).fill(Color::srgb(colour))
}

/// A bar of text `share` as wide as what it stands in.
fn bar_of(colour: u32, share: f32) -> El {
    let bar = el().grow(share).w(0.0).h(4.0).radius(2.0).fill(Color::srgb(colour));
    row().w_full().child(bar).child(el().grow(1.0 - share).w(0.0))
}

fn window_dots() -> El {
    row().gap(4.0).children([0xff5f57, 0xfebc2e, 0x28c840].map(|c| el().size(7.0, 7.0).radius(3.5).fill(Color::srgb(c))))
}

fn sample_logo(tab: usize, size: f32) -> El {
    let ix = SAMPLE_TABS[tab].1;
    let (name, _, colour) = APPS[ix];
    logo(None, app_brand(ix), (name.chars().next().unwrap_or_default(), colour), size)
}

/// A sample tab row; the last one sleeps and the first has news, as the habits show them.
fn sample_tab(ix: usize, active: bool, d: &Draw) -> El {
    let dim = !active && ix + 1 == SAMPLE_TABS.len() && d.habit(DIM_SLEEPING);
    let unread = !active && ix == 0 && d.habit(UNREAD_DOTS);
    let title = d.small(SAMPLE_TABS[ix].0);
    let tab = row().h(if d.habit(COMPACT) { 16.0 } else { 20.0 }).px(6.0).gap(6.0).radius(5.0).center_y().opacity(if dim { 0.4 } else { 1.0 });
    let tab = if active { tab.fill(d.colour(d.t.selected)) } else { tab };
    let tab = tab.child(sample_logo(ix, 12.0)).child(if active { title } else { title.color(d.muted()) });
    let news = unread.then(|| [spacer(), el().size(5.0, 5.0).radius(2.5).fill(d.accent())]);
    tab.children(news.into_iter().flatten())
}

/// The page of sample tab `tab` in its site's own colours: an inbox, a document, an issue list.
fn site(tab: usize, d: &Draw) -> El {
    let head = |fill: u32, ink: u32| {
        let name = d.words(SAMPLE_TABS[tab].0, 10.0, 600.0).color(Color::srgb(ink));
        row().w_full().h(26.0).px(12.0).gap(8.0).center_y().fill(Color::srgb(fill)).child(sample_logo(tab, 14.0)).child(name)
    };
    let sheet = |fill: u32| col().w_full().h_full().fill(Color::srgb(fill));
    match tab {
        0 => {
            let mails = [
                ("Mia Chen", 0x1a73e8, true),
                ("Flights", 0x188038, true),
                ("Jonas", 0xe37400, false),
                ("Team lunch", 0x9334e6, false),
                ("Receipts", 0x5f6368, false),
            ];
            sheet(0xffffff).child(head(0xf6f8fc, 0x202124)).children(mails.into_iter().map(|(from, colour, unread)| {
                let from = d.words(from, 9.0, if unread { 700.0 } else { 400.0 }).color(Color::srgb(0x202124));
                let mail = row().w_full().h(25.0).px(12.0).gap(8.0).center_y().child(el().size(14.0, 14.0).radius(7.0).fill(Color::srgb(colour)));
                let mail = mail.child(row().w(64.0).child(from)).child(row().grow(1.0).w(0.0).child(bar_of(if unread { 0x5f6368 } else { 0xdadce0 }, 0.8)));
                col().w_full().child(mail).child(line(0xf1f3f4))
            }))
        }
        2 => {
            let issues = [(0xf2c94c, 0.7), (0x5e6ad2, 0.55), (0x5e6ad2, 0.8), (0x4cb782, 0.6), (0x95a2b3, 0.5)];
            sheet(0x191a23).child(head(0x1f2028, 0xe6e6eb)).children(issues.into_iter().enumerate().map(|(ix, (status, share))| {
                let name = d.words(format!("TRN-{}", 12 + ix), 8.0, 400.0).color(Color::srgb(0x858699));
                let issue = row().w_full().h(23.0).px(12.0).gap(8.0).center_y().child(name);
                let issue = issue.child(el().size(9.0, 9.0).radius(4.5).border(2.0, Color::srgb(status)));
                col().w_full().child(issue.child(row().grow(1.0).w(0.0).child(bar_of(0x3c3d4a, share)))).child(line(0x262733))
            }))
        }
        _ => {
            let title = d.words(SAMPLE_TABS[1].0, 14.0, 700.0).color(Color::srgb(0x202124));
            let when = d.words("Saturday · Lake Tarn", 9.0, 400.0).color(Color::srgb(0x5f6368));
            let paper = floats(col().grow(0.78).w(0.0).h_full().padding(16.0).gap(8.0).fill(Color::srgb(0xffffff)), POPOVER, d);
            let paper = paper.child(title).child(when).children([0.95, 0.85, 0.9, 0.6].map(|share| bar_of(0xdadce0, share)));
            let desk = row().w_full().grow(1.0).pt(12.0).child(el().grow(0.11).w(0.0)).child(paper).child(el().grow(0.11).w(0.0));
            sheet(0xf1f3f4).child(head(0xffffff, 0x202124)).child(desk)
        }
    }
}

/// Pinned apps the preview shows: the picked ones, else a few Tarn suggests.
fn shown_pins(d: &Draw) -> Vec<usize> {
    let picked: Vec<usize> = d.setup.flow.choices.apps.iter().copied().filter(|ix| *ix < APPS.len()).collect();
    if picked.is_empty() { vec![0, 1, 5] } else { picked }
}

fn pin(ix: usize, h: f32, side: f32, d: &Draw) -> El {
    let tile = row().h(h).radius(d.t.radius[3] * 0.6).fill(d.colour(d.t.raised)).border(1.0, d.colour(d.t.hairline)).center();
    tile.child(app_tile(d.s, ix, side))
}

/// The start page in small: the mark, the pinned apps and recent pages.
fn start(d: &Draw) -> El {
    let tiles = shown_pins(d).into_iter().take(8).map(|ix| pin(ix, 34.0, 18.0, d).w(34.0));
    let recent = (0..SAMPLE_TABS.len()).map(|ix| row().gap(6.0).center_y().child(sample_logo(ix, 10.0)).child(d.small(SAMPLE_TABS[ix].0).color(d.muted())));
    let page = col().w_full().h_full().center().gap(12.0).fill(d.colour(d.t.page)).child(mark(d.setup, 28.0));
    let page = page.child(row().flex_wrap().justify_center().gap(8.0).max_w(180.0).children(tiles));
    page.child(col().w(160.0).gap(4.0).children(recent))
}

/// Tarn's window in small, with the page of tab `active` or else the start page.
fn window(active: Option<usize>, over: Option<El>, d: &Draw) -> El {
    let c = &d.setup.flow.choices;
    let margin = f32::from(c.margin) * 0.8;
    let corner = browser_core::frame::page_radius(c.margin, d.t.radius[2]) * 0.7;
    let page = el().grow(1.0).w(0.0).h_full().radius(corner).clip_rounded(corner).child(active.map_or_else(|| start(d), |ix| site(ix, d)));
    let page = if margin > 0.0 { page.border(1.0, d.colour(d.t.hairline)) } else { page };
    let pins = shown_pins(d);
    let field = || {
        let words = d.small(active.map_or("Search or enter address", |ix| HOSTS[ix])).color(d.muted());
        let field = row().h(22.0).px(8.0).gap(6.0).radius(11.0).center_y().fill(d.colour(d.t.control)).border(1.0, d.colour(d.t.hairline));
        field.child(glyph("shield", 10.0, d.accent_text())).child(words)
    };
    let toolbar = || {
        let tools = ["chevron-left", "chevron-right", "reload"].map(|name| d.tool(name, 11.0));
        row().w_full().px(8.0).gap(8.0).center_y().children(tools).child(field().grow(1.0).w(0.0))
    };
    let mac = || cfg!(target_os = "macos").then(window_dots);
    let body = if c.tabs == TabPlacement::Top {
        let strip = row().grow(1.0).w(0.0).gap(4.0).children(pins.iter().take(4).map(|ix| pin(*ix, 22.0, 14.0, d).w(28.0)));
        let strip = strip.children((0..SAMPLE_TABS.len()).map(|ix| sample_tab(ix, Some(ix) == active, d).w(92.0)));
        let top = row().w_full().px(8.0).gap(8.0).center_y().children(mac()).child(strip);
        let page = row().w_full().grow(1.0).h(0.0).px(margin).pb(margin).child(page);
        col().w_full().grow(1.0).h(0.0).gap(6.0).child(top).child(toolbar()).child(page)
    } else {
        let beside = c.address_in_sidebar;
        let tools = beside.then(|| ["chevron-left", "chevron-right", "reload"].map(|name| d.tool(name, 11.0)));
        let head = row().w_full().gap(8.0).center_y().children(mac()).child(d.tool("sidebar", 11.0)).child(spacer()).children(tools.into_iter().flatten());
        let apps: Vec<El> = pins.iter().take(6).map(|ix| pin(*ix, 26.0, 14.0, d).grow(1.0).w(0.0)).collect();
        let mut apps = apps.into_iter();
        let apps = (0..pins.len().min(6).div_ceil(3)).map(|_| {
            let line: Vec<El> = apps.by_ref().take(3).collect();
            let free = 3 - line.len();
            row().w_full().gap(4.0).children(line).children((0..free).map(|_| el().grow(1.0).w(0.0)))
        });
        let new = row().w_full().h(20.0).px(6.0).gap(6.0).center_y().child(d.tool("plus", 10.0)).child(d.small("New tab").color(d.muted()));
        let person = el().size(14.0, 14.0).radius(7.0).fill(d.colour(d.t.control)).center().child(d.words("P", 8.0, 400.0));
        let foot = row().w_full().px(4.0).center_y().child(d.tool("circle-arrow-down", 10.0)).child(spacer());
        let foot = foot.child(d.words("Home", 10.0, 600.0)).child(spacer()).child(person);
        let side = col().w(140.0).h_full().padding(8.0).gap(6.0).child(head).children(beside.then(field));
        let side = side.child(col().w_full().gap(4.0).pt(4.0).children(apps)).child(new);
        let side = side.children((0..SAMPLE_TABS.len()).map(|ix| sample_tab(ix, Some(ix) == active, d).w_full())).child(spacer()).child(foot);
        let page = row().w_full().grow(1.0).h(0.0).pl(margin.min(4.0)).pr(margin).pb(margin).pt(if beside { margin } else { 0.0 }).child(page);
        let main = col().grow(1.0).w(0.0).h_full().gap(6.0).children((!beside).then(|| toolbar().pl(0.0).pr(margin.max(8.0)))).child(page);
        row().w_full().grow(1.0).h(0.0).child(side).child(main)
    };
    let corner = d.t.radius[5];
    let black = |a: f32| Color::BLACK.alpha(a);
    let under = el().size(WINDOW.0, WINDOW.1).radius(corner);
    let under = if d.light {
        under.box_shadow(shadow(22.0, 44.0, -10.0, Color::srgb(0x142846).alpha(0.22)))
    } else {
        under.box_shadow(shadow(22.0, 48.0, -10.0, black(0.55))).box_shadow(shadow(2.0, 6.0, 0.0, black(0.18)))
    };
    let ground = d.t.backdrop;
    let window = col().w_full().h_full().pt(8.0).clip_rounded(corner);
    let window = window.linear_gradient(ground.angle.to_radians(), [(0.0, d.colour(ground.from)), (1.0, d.colour(ground.to))]);
    under.child(d.raised(window, corner).child(body).children(over))
}

fn dimmed() -> El {
    over().fill(Color::BLACK.alpha(0.35))
}

/// The command bar over the page, ready for a search or an address.
fn command_bar(d: &Draw) -> El {
    let entry = |name: &'static str, words: &'static str, on: bool| {
        let entry = row().w_full().h(22.0).px(8.0).gap(8.0).radius(5.0).center_y().child(d.tool(name, 11.0)).child(d.small(words));
        if on { entry.fill(d.colour(d.t.selected)) } else { entry }
    };
    let caret = el().size(1.5, 13.0).fill(d.accent());
    let field = row().w_full().h(28.0).px(8.0).gap(8.0).center_y().child(d.tool("search", 12.0)).child(caret);
    let field = field.child(d.small("Search or enter address").color(d.muted()));
    let card =
        col().w(300.0).h(108.0).padding(8.0).gap(4.0).radius(d.t.radius[4]).fill(d.colour(d.t.panel).alpha(0.96)).border(1.0, d.colour(d.t.surface_edge));
    let card = floats(card, FLOATING, d).child(field).child(el().w_full().h(1.0).fill(d.colour(d.t.separator)));
    let card = card.child(entry("search", "weekend trip ideas", true)).child(entry("globe", "docs.google.com", false));
    dimmed().child(col().w_full().h_full().items_center().pt(64.0).child(card))
}

/// The recent-tabs switcher: a still of each tab with its icon, the chosen one ringed.
fn switcher(d: &Draw) -> El {
    let cards = (0..SAMPLE_TABS.len()).map(|ix| {
        let on = ix == 1;
        let badge = el().pin(Some(5.0), None, None, Some(5.0)).padding(2.0).radius(5.0).fill(d.colour(d.t.surface)).child(sample_logo(ix, 14.0));
        let still = el().size(112.0, 72.0).radius(8.0).clip_rounded(8.0).border(1.0, d.ink().alpha(0.12)).child(site(ix, d)).child(badge);
        let ring = el().padding(5.0).radius(11.0).border(2.0, if on { d.accent() } else { Color::TRANSPARENT }).child(still);
        let name = d.words(SAMPLE_TABS[ix].0, 10.0, if on { 600.0 } else { 400.0 });
        col().gap(4.0).items_center().opacity(if on { 1.0 } else { 0.8 }).child(ring).child(name)
    });
    let panel = row().padding(12.0).gap(8.0).radius(d.t.radius[4]).fill(d.colour(d.t.panel).alpha(0.92)).border(1.0, d.colour(d.t.surface_edge));
    dimmed().center().child(floats(panel, FLOATING, d).children(cards))
}

fn pill(words: String, d: &Draw) -> El {
    row().px(12.0).py(4.0).radius(20.0).fill(d.colour(d.t.control)).child(d.words(words, 12.0, 500.0))
}

fn caption(words: &str, d: &Draw) -> El {
    d.words(words, 12.0, 400.0).color(d.muted())
}

/// What the preview beside the questions shows on a stage `w` by `h`.
pub(super) fn preview(w: f32, h: f32, d: &Draw) -> El {
    let (c, step) = (&d.setup.flow.choices, d.setup.flow.step());
    let tall = |subject: El, size: (f32, f32), under: Option<El>| {
        let k = ((w - 2.0 * AROUND) / size.0).min((h - 2.0 * AROUND - UNDER) / size.1).clamp(0.3, 1.0);
        let at = (size.0 * (k - 1.0) / 2.0, size.1 * (k - 1.0) / 2.0);
        let subject = el().absolute(at.0, at.1).size(size.0, size.1).scale(k).scale_motion(Anim::INSTANT).child(subject);
        col().items_center().gap(16.0).a11y_hidden().child(el().size(size.0 * k, size.1 * k).child(subject)).children(under)
    };
    let shown = |active: Option<usize>, over: Option<El>, label: String| tall(window(active, over, d), WINDOW, Some(pill(label, d)));
    let since = d.age.min(d.setup.chosen.elapsed().as_secs_f32());
    match step {
        Step::Address => shown(Some(1), None, if c.address_in_sidebar { "Address in the sidebar" } else { "Address above the page" }.into()),
        Step::NewTab => {
            let (active, over) = if c.start_page { (None, None) } else { (Some(1), Some(command_bar(d))) };
            shown(active, over, format!("New tab · {}", new_tab_label(c.start_page)))
        }
        Step::Archive => {
            let label = match c.archive {
                0 => "Tabs stay until you close them".to_owned(),
                ix => format!("Unused for {} · then Archived Tabs", archive_label(ix)),
            };
            let label = row().gap(8.0).center_y().child(glyph("archive", 14.0, d.accent_text())).child(pill(label, d));
            tall(window(Some(1), None, d), WINDOW, Some(label))
        }
        Step::Habits => {
            let of = habits(Client::Desktop).map(|(ix, _)| c.habits[ix]).collect::<Vec<_>>();
            shown(Some(1), None, format!("{} of {} on", of.iter().filter(|on| **on).count(), of.len()))
        }
        Step::CtrlTab => {
            let (over, active) = match c.ctrl_tab {
                CtrlTab::Recent => (switcher(d), 0),
                CtrlTab::Step => {
                    let cap = row().px(8.0).py(2.0).radius(6.0).fill(d.colour(d.t.panel)).border(1.0, d.colour(d.t.surface_edge));
                    let cap = floats(cap, POPOVER, d).child(d.words(CTRL_TAB, 12.0, 600.0));
                    (row().pin(None, None, Some(12.0), Some(12.0)).gap(8.0).center_y().child(cap).child(caption("next tab", d)), 1)
                }
            };
            shown(Some(active), Some(over), format!("{CTRL_TAB} · {}", c.ctrl_tab.label()))
        }
        Step::Search => {
            let engine = browser_core::command::ENGINES.get(c.engine).unwrap_or(&browser_core::command::ENGINES[0]).name;
            let field = row().w(420.0).h(52.0).px(16.0).gap(12.0).radius(26.0).center_y().fill(d.colour(d.t.panel_row)).border(1.0, d.colour(d.t.surface_edge));
            let field =
                floats(field, PAGE, d).child(engine_tile(d.s, c.engine, 22.0)).child(d.words(format!("Search with {engine}"), 13.0, 400.0).color(d.muted()));
            let field = d.pops(field.child(spacer()).child(glyph("search", 16.0, d.faint())), since);
            tall(field, (420.0, 52.0), Some(caption("Nothing is sent until you search", d)))
        }
        Step::Privacy => {
            let rows: Vec<(&str, bool)> =
                privacy::Group::ALL.into_iter().flat_map(|g| privacy_rows(d.s, g)).map(|(ix, what)| (what.name, c.privacy[ix])).collect();
            let on = rows.iter().filter(|(_, on)| *on).count();
            let (count, tallest) = (rows.len(), rows.len() as f32 * 28.0 + 18.0);
            let rows = rows.into_iter().map(|(name, on)| {
                let mark = if on { glyph("check", 14.0, d.accent_text()) } else { row().w(14.0).child(caption("–", d).color(d.faint())) };
                row().h(20.0).gap(8.0).center_y().child(mark).child(d.words(name, 12.0, 400.0).color(if on { d.ink() } else { d.faint() }).truncate())
            });
            let list = col().w(340.0).padding(13.0).gap(8.0);
            let liquid = theme_library::system_glass() && theme_library::glass_on(&d.s.core.disk);
            let list = if liquid { list } else { d.raised(list.fill(d.colour(d.t.panel_row)), d.t.radius[2]) };
            tall(list.children(rows), (340.0, tallest), Some(pill(format!("{on} of {count} on"), d)))
        }
        Step::Apps => {
            let label = match c.apps.len() {
                0 => "Pick apps to pin".to_owned(),
                n => format!("{n} pinned · asleep until you open them"),
            };
            shown(Some(0), None, label)
        }
        Step::Ready => {
            let words = row().gap(12.0).center_y().child(mark(d.setup, 28.0)).child(d.words("Ready when you are", 20.0, 500.0));
            // The card keeps its size: it answers the pointer where it stands.
            col().items_center().gap(24.0).children(card_face(d.s)).child(words)
        }
        Step::Design => shown(Some(1), None, theme_library::style_name(c.glass).to_owned()),
        Step::Frame => shown(Some(1), None, frame_name(d)),
        Step::Colour => shown(Some(1), None, c.tint.as_ref().map_or("Theme colours", |_| theme_library::YOUR_COLOURS_NAME).to_owned()),
        Step::Source | Step::Import | Step::Tabs | Step::Shield => el(),
    }
}
