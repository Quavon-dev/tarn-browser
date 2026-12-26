//! The Settings window: its own native window sharing the browser's state, so a change here
//! shows in every browser window at once. A searchable sidebar of sections on the glass, and the
//! section's settings in rounded cards beside it, as in macOS System Settings.

pub mod ai;
mod extensions;
mod find;
mod protection;
pub mod shield_face;
pub mod shield_image;

pub use find::Found;

use browser_core::shortcuts::CtrlTab;
use rune::{
    Color, Cx, El, Mods, PhysicalInput, PhysicalKeyCode, ScrollSpec, SharedWindowSpec, TextStyle, Tx, WindowOptions, col, el, row, spacer, text, text_input,
};

use crate::design::{Palette, radius, size, space, text as type_};
use crate::icons::glyph;
use crate::keys::{self, Command};
use shield::ShieldLevel;
use store::WebEngine;

use crate::state::{Layout, Section, State, Theme};

// System Settings' own sizes: 13-point text, 44-point rows, 32-point sidebar rows.
const TITLE: TextStyle = TextStyle::new(13.0, 400.0);
const STRONG: TextStyle = TextStyle::new(13.0, 600.0);
const NAV: TextStyle = TextStyle::new(13.0, 400.0);
const ROW_H: f32 = 44.0;

/// Opens Settings on `section`, or brings its window forward when it is already open.
pub fn show(s: &mut State, section: Section, tx: &mut Tx) {
    s.section = section;
    s.want_settings = false;
    s.command = None;
    s.address = None;
    if let Some(w) = s.settings_window.as_ref().filter(|w| !w.is_closed()) {
        w.raise();
        return;
    }
    let spec = SharedWindowSpec::new(crate::state::windows::SETTINGS, "Settings", (860.0, 640.0), view)
        .poll(crate::poll_settings)
        .on_focus(crate::state::windows::focused)
        .on_close(|s, _| {
            s.settings_toast = None;
            s.focused.clone_from(&s.front);
        })
        .options(WindowOptions::default().min_size((680.0, 460.0)).transparent(crate::views::GLASS))
        .titlebar(crate::design::settings_titlebar())
        .centered();
    s.settings_window = Some(tx.open_shared_window(spec));
}

macro_rules! pref_switch {
    ($s:expr, $p:expr, $field:ident) => {
        switch(stringify!($field).into(), $s.prefs.$field, $p, |s: &mut State| s.prefs.$field = !s.prefs.$field)
    };
}

// After the macro it uses.
pub mod browsing;
mod profiles;
mod themes;
pub mod welcome;

const THEMES: &[(Theme, &str)] = &[(Theme::System, "System"), (Theme::Light, "Light"), (Theme::Dark, "Dark")];
const ENGINE_CHOICES: &[(usize, &str)] = &[(0, "DuckDuckGo"), (1, "Startpage"), (2, "Brave Search"), (3, "Ecosia"), (4, "Google"), (5, "Bing")];
const LEVELS: &[(ShieldLevel, &str)] = &[(ShieldLevel::Standard, "Standard"), (ShieldLevel::Strict, "Strict"), (ShieldLevel::Lockdown, "Lockdown")];
const WEB_ENGINES: &[(WebEngine, &str)] = &[(WebEngine::WebKit, "WebKit"), (WebEngine::Chromium, "Chromium")];

fn tile(sec: Section, px: f32) -> El {
    let (icon, colour) = sec.icon();
    el().size(px, px).radius(px * 0.27).fill(rune::hex(colour).unwrap_or(Color::BLACK)).center().child(glyph(icon, px * 0.6, Color::WHITE))
}

fn nav(s: &State, dark: bool, p: &Palette, lead: f32) -> El {
    let q = s.settings_query.text.trim().to_lowercase();
    let search = row()
        .key("settings-search-box")
        .h(30.0)
        .px(space::S4)
        .gap(space::S3)
        .radius(radius::row())
        .fill(p.hover)
        .center_y()
        .child(glyph("search", 14.0, p.ink_faint))
        .child(
            text_input(&s.settings_query, NAV.lh(18.0))
                .key("settings-search")
                .label("Search settings")
                .single_line()
                .grow(1.0)
                .color(p.ink)
                .caret_color(p.accent)
                .placeholder("Search", p.ink_faint)
                .on_edit(|s: &mut State| &mut s.settings_query)
                .on_submit(|s: &mut State, tx: &mut Tx| {
                    let q = s.settings_query.text.trim().to_lowercase();
                    let first = s.settings_found.borrow().as_ref().and_then(|all| find::matching(all, &q).next().cloned());
                    if let Some(sec) = Section::ALL.into_iter().find(|sec| matches(*sec, &q)) {
                        s.section = sec;
                    } else if let Some(hit) = first {
                        find::open(s, &hit, tx);
                    }
                    tx.instant();
                }),
        );
    let mut list = col().gap(space::S1).px(space::S5).py(space::S4);
    for sec in Section::ALL.into_iter().filter(|sec| matches(*sec, &q)) {
        let on = sec == s.section;
        let r = row()
            .key(format!("nav-{}", sec.label()))
            .role("tab")
            .a11y_selected(on)
            .label(sec.label())
            .focusable(true)
            .h(32.0)
            .px(space::S3)
            .gap(space::S4)
            .radius(radius::row())
            .center_y()
            .on_press(move |s: &mut State, tx: &mut Tx| {
                s.section = sec;
                s.settings_shown = None;
                set_recording(s, None);
                tx.instant();
            })
            .child(tile(sec, 20.0))
            .child(text(sec.label()).font(NAV).color(p.ink));
        list = list.child(if on { r.fill(p.press) } else { r.hover_fill(p.hover) });
    }
    if q.is_empty() {
        s.settings_found.take();
    } else {
        list = list.children(find::rows(s, &q, dark, p));
    }
    let nav = col().key("settings-nav").w(220.0).h_full();
    let nav = nav.gradient(p.backdrop, p.backdrop_to);
    let search = row().w_full().px(space::S5).child(search.grow(1.0).min_w(0.0));
    nav.child(row().h(size::HEADER).pl(lead).window_drag())
        .child(search)
        .child(col().key("settings-nav-list").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(list))
}

fn matches(sec: Section, q: &str) -> bool {
    q.is_empty() || sec.label().to_lowercase().contains(q) || sec.keywords().contains(q)
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = s.draws_dark(cx.system_dark());
    let p = &s.palette(dark);
    crate::tip::prepare(s, cx, dark);
    cx.press_on_return();
    let lead = cx.chrome_insets().leading;
    cx.caption_color(p.ink);
    let section = s.section;
    let mut content = col().key(format!("settings-{}", section.label())).w_full().max_w(640.0).px(space::S7).pb(space::S7).gap(space::S4);
    for b in find::marking(s.settings_shown.clone(), || blocks(s, section, dark, p)) {
        content = content.child(b);
    }
    let title = row().key("settings-title").h(size::HEADER).w_full().center().window_drag().child(text(section.label()).font(STRONG).color(p.ink));
    row()
        .key("settings")
        .w_full()
        .h_full()
        .fill(p.card)
        .child(nav(s, dark, p, lead))
        .child(el().w(1.0).h_full().fill(p.line))
        .child(
            col()
                .grow(1.0)
                .h_full()
                .min_h(0.0)
                .fill(p.card)
                .child(title)
                .child(col().grow(1.0).w_full().min_h(0.0).items_center().scroll(ScrollSpec::default()).child(content)),
        )
        .children(crate::toast::view(s, s.settings_toast.as_ref()))
        .children(crate::menus::render(s, p, "settings"))
}

fn blocks(s: &State, section: Section, dark: bool, p: &Palette) -> Vec<El> {
    let mut blocks: Vec<El> = match section {
        Section::General => {
            let name = s.model.profile().and_then(|(private, id)| s.core.store(private).profile(id).ok()).map(|p| p.name).unwrap_or_else(|| "Personal".into());
            let initial = name.chars().next().unwrap_or('P').to_string();
            let profile = row()
                .min_h(60.0)
                .gap(space::S5)
                .center_y()
                .child(el().size(36.0, 36.0).radius(18.0).fill(p.accent).center().child(text(initial).font(TextStyle::new(15.0, 600.0)).color(Color::WHITE)))
                .child(
                    col()
                        .grow(1.0)
                        .gap(space::S1)
                        .child(text(format!("{name} Profile")).font(STRONG).color(p.ink))
                        .child(text(format!("Kept on {}", crate::native::DEVICE)).font(type_::LABEL).color(p.ink_faint)),
                );
            let mut general = vec![
                group(
                    vec![
                        profile,
                        link_row("go-profiles", "person", "Profiles", "", "chevron-right", p, |s| s.section = Section::Profiles),
                        link_row("go-shortcuts", "command", "Keyboard shortcuts", "", "chevron-right", p, |s| s.section = Section::Shortcuts),
                        link_row("go-privacy", "shield", "Privacy & Shield", "", "chevron-right", p, |s| s.section = Section::Privacy),
                        link_row("go-about", "info", "About Tarn", "", "chevron-right", p, |s| s.section = Section::About),
                    ],
                    p,
                ),
                heading("Default browser", p),
                group(vec![browsing::default_browser(s, p), browsing::localhost_links(s, p)], p),
                heading("Downloads", p),
                group(browsing::downloads(s, p), p),
                heading("Appearance", p),
                group(
                    [
                        setting_row("Tab mode", "", layout_picker(s.layout, p), p),
                        setting_row("Theme", "", dropdown("theme", THEMES, s.theme, p, |s, v| s.theme = v), p),
                    ]
                    .into_iter()
                    .chain(browsing::appearance(s, p))
                    .chain([link_row("go-themes", "palette", "Themes, backdrops and effects", "", "chevron-right", p, |s| s.section = Section::Themes)])
                    .chain([setting_row("Reduce motion", "", pref_switch!(s, p, reduce_motion).label("Reduce motion"), p)])
                    .chain(browsing::haptics(s, p))
                    .collect(),
                    p,
                ),
                heading("Developer", p),
                crate::dev::settings(s, p),
            ];
            if cfg!(target_os = "macos") {
                let developer = general.len() - 2;
                general.splice(
                    developer..developer,
                    [
                        heading("Web engine", p),
                        group(
                            vec![setting_row(
                                "New tabs open in",
                                if s.chromium_closed() {
                                    s.core.chromium_staleness.get().message()
                                } else {
                                    "A tab can switch engines from its menu. Private spaces and Lockdown sites always use WebKit."
                                },
                                dropdown("web-engine", WEB_ENGINES, s.default_engine(), p, |s, v| s.set_default_engine(v)),
                                p,
                            )],
                            p,
                        ),
                    ],
                );
            }
            general
        }
        Section::Privacy => vec![
            group(
                vec![setting_row(
                    "Shield level",
                    "Strict blocks trackers and upgrades to HTTPS; Lockdown also turns off JavaScript and keeps nothing.",
                    dropdown("shield", LEVELS, s.shield(), p, |s, v| s.choose_shield(v)),
                    p,
                )],
                p,
            ),
            heading("Sign-in", p),
            group(
                vec![{
                    let on = browser_core::settings::passkeys(&s.core.disk);
                    let flip = switch("passkeys".into(), on, p, move |s| {
                        s.core.disk.set_setting(browser_core::settings::PASSKEYS, if on { "off" } else { "on" }).ok();
                    });
                    setting_row("Passkeys", browser_core::settings::PASSKEYS_NOTE, flip.label("Passkeys"), p)
                }],
                p,
            ),
            heading("History", p),
            group(
                vec![
                    setting_row("Keep history", "", pref_switch!(s, p, keep_history).label("Keep history"), p),
                    setting_row(
                        "Keep Recently Closed after restart",
                        "Save closed web addresses and titles on this device when history is on.",
                        pref_switch!(s, p, keep_closed).label("Keep Recently Closed after restart"),
                        p,
                    ),
                    setting_row(
                        "Clear history",
                        "The last hour, today or everything. Everything also removes site icons, zoom levels, muted sites, protected sites and hidden elements.",
                        action_button("clear-history", "Clear…", p, |s, tx| crate::menus::more::clear_history(s, "clear-history", tx)),
                        p,
                    ),
                ],
                p,
            ),
        ],
        Section::Profiles => profiles::blocks(s, dark, p),
        Section::Tabs => browsing::tabs(s, p),
        Section::Ai => ai::pane(s, p),
        Section::Search => browsing::search(s, p),
        Section::Shortcuts => vec![shortcuts(s, p)],
        Section::Extensions => extensions::blocks(s, dark, p),
        Section::About => browsing::about(s, p),
        Section::Themes => themes::blocks(s, dark, p),
        Section::Sync => crate::folder_sync::settings(s, p),
    };
    if section == Section::Privacy {
        blocks.extend(protection::blocks(s, p));
    }
    blocks
}

/// Every shortcut, grouped, with its keys. Click the keys and press new ones; Esc keeps the old.
fn shortcuts(s: &State, p: &Palette) -> El {
    let mode = s.bindings.ctrl_tab();
    let pick = crate::safety::segments("ctrl-tab", &CtrlTab::ALL.map(|m| (m, keys::ctrl_tab_words(m).0)), mode, p, |s, v, _| {
        *s.toast_slot() = None;
        set_recording(s, None);
        s.set_ctrl_tab(v);
    });
    let ctrl_tab = setting_row(browser_core::onboarding::CTRL_TAB, keys::ctrl_tab_words(mode).1, pick, p);
    let mut out = col().w_full().gap(space::S5).child(group(vec![ctrl_tab, browsing::tips(s, p)], p));
    let mut groups: Vec<&str> = keys::specs().map(|k| k.group).collect();
    groups.sort_unstable();
    groups.dedup();
    for g in groups {
        let rows = keys::specs().filter(|k| k.group == g).map(|spec| setting_row(spec.title, "", keycap(s, spec.command, p), p)).collect();
        out = out.child(heading(g, p)).child(group(rows, p));
    }
    out
}

/// Starts or ends recording, and lets the menu bar step aside while it lasts.
fn set_recording(s: &mut State, recording: Option<Command>) {
    if s.recording != recording {
        s.recording = recording;
        crate::menubar::refresh(s);
    }
}

fn keycap(s: &State, c: Command, p: &Palette) -> El {
    let recording = s.recording == Some(c);
    let id = keys::spec(c).id;
    let current = s.bindings.get(c).map(keys::label).unwrap_or_else(|| "None".into());
    let shown = if recording { "Press keys…".to_owned() } else { current };
    let changed = s.bindings.get(c).unwrap_or_default() != keys::spec(c).default;
    let cap = row()
        .key(format!("keys-{id}"))
        .role("button")
        .label(format!("Change shortcut for {}", keys::spec(c).title))
        .focusable(true)
        .h(26.0)
        .min_w(72.0)
        .px(space::S4)
        .radius(radius::BUTTON)
        .center()
        .fill(if recording { p.accent.alpha(0.15) } else { p.tile })
        .border(1.0, if recording { p.accent } else { Color::TRANSPARENT })
        .hover_fill(p.press)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            *s.toast_slot() = None;
            set_recording(s, if s.recording == Some(c) { None } else { Some(c) });
            tx.instant();
        })
        // Physical keys, ahead of the keymap and (with the menu's `keys_first`) the menu bar, so
        // the chord being recorded never runs what it is bound to.
        .on_physical_input(move |s: &mut State, ev: &PhysicalInput, tx: &mut Tx| {
            if s.recording != Some(c) {
                return false;
            }
            match *ev {
                PhysicalInput::FocusLost => set_recording(s, None),
                PhysicalInput::Key { key, mods, pressed: true, repeat: false, .. } => {
                    if key == PhysicalKeyCode::Escape && mods == Mods::default() {
                        set_recording(s, None);
                    } else if let Some(k) = keys::from_physical(key, mods) {
                        s.bind(c, &k);
                        set_recording(s, None);
                    } else {
                        return true;
                    }
                }
                _ => return true,
            }
            tx.instant();
            true
        })
        .child(text(shown).font(type_::LABEL).color(if recording { p.accent } else { p.ink }));
    let mut r = row().gap(space::S2).center_y();
    if changed && !recording {
        r = r.child(
            el().key(format!("reset-{id}"))
                .role("button")
                .label("Reset to default")
                .size(22.0, 22.0)
                .radius(radius::CONTROL)
                .center()
                .hover_fill(p.hover)
                .on_press(move |s: &mut State| s.reset_binding(c))
                .child(glyph("reload", 12.0, p.ink_faint)),
        );
    }
    r.child(spacer()).child(cap)
}

pub fn switch(key: String, on: bool, p: &Palette, flip: impl Fn(&mut State) + 'static) -> El {
    el().key(key)
        .role("switch")
        .checked(on)
        .focusable(true)
        .size(38.0, 22.0)
        .radius(11.0)
        .fill(if on { p.accent } else { p.press })
        .on_press(move |s: &mut State| {
            s.haptic(browser_core::haptics::Event::Toggle);
            flip(s);
        })
        .child(el().size(18.0, 18.0).radius(9.0).fill(Color::WHITE).shadow(1.0, 2.0, p.lift).absolute(if on { 18.0 } else { 2.0 }, 2.0))
}

pub fn setting_row(title: &str, note: &str, control: El, p: &Palette) -> El {
    value_row(title, note, if control.label_ref().is_none() { control.label(title.to_owned()) } else { control }, p)
}

/// A row that shows a value, which a screen reader reads as it is.
pub fn value_row(title: &str, note: &str, value: El, p: &Palette) -> El {
    find::note_row(title, note, row().w_full().min_h(ROW_H).py(space::S3).gap(space::S6).center_y().child(words(title, note, p)).child(value), p)
}

fn words(title: &str, note: &str, p: &Palette) -> El {
    let title = text(title.to_owned()).font(TITLE).color(p.ink);
    let note = (!note.is_empty()).then(|| text(note.to_owned()).font(type_::NOTE).color(p.ink_faint).wrap());
    col().grow(1.0).shrink().min_w(0.0).gap(space::S1).child(title).children(note)
}

/// A rounded card of rows with hairlines between them, as in System Settings.
pub fn group(rows: Vec<El>, p: &Palette) -> El {
    let mut g = col().w_full().px(space::S5).radius(radius::card()).fill(p.hover);
    let n = rows.len();
    for (i, r) in rows.into_iter().enumerate() {
        g = g.child(r);
        if i + 1 < n {
            g = g.child(el().h(0.5).w_full().fill(p.line));
        }
    }
    g
}

/// A heading above a card.
pub fn heading(label: &str, p: &Palette) -> El {
    row().px(space::S2).pt(space::S5).child(text(label.to_owned()).font(STRONG).color(p.ink))
}

/// A plain button at a row's end.
fn action_button(key: impl Into<String>, label: &'static str, p: &Palette, act: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    row()
        .key(key.into())
        .role("button")
        .label(label)
        .focusable(true)
        .h(24.0)
        .px(space::S5)
        .radius(radius::BUTTON)
        .center_y()
        .fill(p.press)
        .hover_fill(p.line)
        .on_press(move |s: &mut State, tx: &mut Tx| act(s, tx))
        .child(text(label).font(TITLE).color(p.ink))
}

/// A row that leads somewhere: icon tile, title, chevron.
fn link_row(key: &str, icon: &'static str, title: &str, note: &str, trailing: &'static str, p: &Palette, go: fn(&mut State)) -> El {
    row()
        .key(key.to_owned())
        .role("button")
        .label(title.to_owned())
        .focusable(true)
        .min_h(ROW_H)
        .py(space::S3)
        .gap(space::S4)
        .center_y()
        .on_press(move |s: &mut State, tx: &mut Tx| {
            go(s);
            tx.instant();
        })
        .child(el().size(24.0, 24.0).radius(radius::CONTROL).fill(p.press).center().child(glyph(icon, 14.0, p.ink_muted)))
        .child(words(title, note, p))
        .child(glyph(trailing, 14.0, p.ink_faint))
}

/// A pop-up button: the current choice and the up-down mark; a click opens the system menu of
/// choices under it.
fn dropdown<T: Copy + PartialEq + 'static>(key: &'static str, options: &'static [(T, &'static str)], current: T, p: &Palette, set: fn(&mut State, T)) -> El {
    let label = options.iter().find(|(v, _)| *v == current).map_or("", |(_, l)| *l);
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .h(24.0)
        .pl(space::S4)
        .pr(space::S2)
        .gap(space::S2)
        .radius(radius::BUTTON)
        .center_y()
        .hover_fill(p.hover)
        .on_press(move |s: &mut State, tx: &mut Tx| crate::menus::choice(key, options, current, set, tx, s))
        .child(text(label).font(TITLE).color(p.ink))
        .child(glyph("chevrons-up-down", 12.0, p.ink_faint))
}

/// A small drawing of the window in each tab layout; the chosen one is outlined.
fn layout_picker(current: Layout, p: &Palette) -> El {
    let thumb = |layout: Layout, label: &'static str| {
        let on = layout == current;
        let bar = |w: f32| el().h(3.0).w(w).radius(1.5).fill(p.ink_faint.alpha(0.6));
        let dots = row()
            .gap(2.0)
            .child(el().size(4.0, 4.0).radius(2.0).fill(rune::hex("#FF5F57").unwrap_or(p.danger)))
            .child(el().size(4.0, 4.0).radius(2.0).fill(rune::hex("#FEBC2E").unwrap_or(p.ink)))
            .child(el().size(4.0, 4.0).radius(2.0).fill(rune::hex("#28C840").unwrap_or(p.accent)));
        let page = col().grow(1.0).h_full().radius(4.0).fill(p.card).padding(6.0).gap(4.0).child(bar(40.0)).child(bar(56.0)).child(bar(32.0));
        let window = match layout {
            Layout::Sidebar => row()
                .w_full()
                .h_full()
                .padding(4.0)
                .gap(4.0)
                .child(col().w(30.0).gap(4.0).child(dots).child(bar(22.0)).child(bar(18.0)).child(bar(24.0)))
                .child(page),
            Layout::TopTabs => col()
                .w_full()
                .h_full()
                .padding(4.0)
                .gap(4.0)
                .child(row().gap(4.0).center_y().child(dots).child(el().h(6.0).w(24.0).radius(2.0).fill(p.card)).child(bar(18.0)).child(bar(18.0)))
                .child(page),
            Layout::Gestures => {
                col().w_full().h_full().padding(4.0).gap(4.0).child(row().child(dots)).child(page).child(row().w_full().justify_center().child(bar(48.0)))
            }
        };
        col()
            .key(format!("layout-{label}"))
            .role("radio")
            .label(label)
            .checked(on)
            .focusable(true)
            .gap(space::S3)
            .items_center()
            .on_press(move |s: &mut State, tx: &mut Tx| {
                s.set_layout(layout);
                tx.instant();
            })
            .child(
                el().size(124.0, 78.0)
                    .radius(radius::row())
                    .fill(p.backdrop)
                    .border(if on { 2.0 } else { 1.0 }, if on { p.accent } else { p.line })
                    .clip_rounded(radius::row())
                    .child(window),
            )
            .child(text(label).font(type_::LABEL).color(if on { p.ink } else { p.ink_faint }))
    };
    row()
        .gap(space::S5)
        .py(space::S4)
        .child(thumb(Layout::Sidebar, "Sidebar"))
        .child(thumb(Layout::TopTabs, "Tabs on top"))
        .child(thumb(Layout::Gestures, "Gestures"))
}
