// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use browser_core::shield_card::{Card, H, SHORT, W, back, day_totals, face, front, front_svg, stamps_text, thousands};
use nsh_core::file_dialog::{FileDialog, FileFilter};
use nsh_core::prelude::*;
use shield::{Category, ShieldLevel};
use tarn_nsh_shared::controls::{described, described_more, empty, list_row, row_action, section_with};
use tarn_nsh_shared::motion::Smooth;
use tarn_nsh_shared::panes::{self, Fold, Folds, Hit, Pane, TABS};

use super::panels::levels;
use super::tools::note;
use super::{Panel, Ui, WINDOWS, act, confirmed, in_other_windows, read};
use crate::browser::pages::{HISTORY_TEXT, SORT_DOWNLOADS};
use crate::browser::{Browser, Notice};
use crate::controls::{accent_pill, choices, group, group_row, icon_pill, label, pill, pill_grid, segmented, small, switch};
use crate::icons;
use crate::theme::{Paint, Theme};
use crate::webview;
use browser_core::closed::ARCHIVE_AFTER;
use browser_core::command::ENGINES;
use browser_core::incoming::LOCALHOST_FROM_APPS;
use browser_core::prefs::{
    CLOSE_SELECTS_PREVIOUS, GESTURES, MINI_WINDOW, MINI_WINDOW_CHOICES, MINI_WINDOW_NOTE, NEW_TAB_START_PAGE, SHIELD_SITES, TEAR_OFF_TEMPORARY,
};
use browser_core::settings::{self as prefs, LIVE_TABS, LIVE_TABS_KEY, SEARCH_SHORTCUTS, SLEEP_AFTER_DEFAULT, SLEEP_AFTER_KEY, SUGGESTIONS};
use browser_core::settings_layout::{self, Connection, SiteSection};
use browser_core::theme_fetch::DOWNLOADS_SETTING;

const SEARCH_WIDTH: f32 = 180.;
const CONTENT_WIDTH: f32 = 720.;
const TAB_HEIGHT: f32 = 52.;
const CARD_SCALE: u32 = 3;
const CARD_MARGIN: f32 = 120.;

fn profile_name(b: &Browser) -> Option<String> {
    let space = b.model.current_space()?;
    let store = b.core.store(space.private);
    Some(if space.private { "Private".to_owned() } else { engine::view_policy::title(&store.profile(space.space.profile_id).ok()?.name) })
}

fn card_of(b: &Browser) -> Option<(Card, bool)> {
    let space = b.model.current_space()?;
    let name = profile_name(b)?;
    Some((browser_core::shield_card::read(b.core.store(space.private), space.space.profile_id, space.private, name, browser_core::now())?, space.private))
}

fn words(labels: &[browser_core::shield_card::Label]) -> Vec<tarn_nsh_shared::card::Words<'_>> {
    labels
        .iter()
        .map(|l| tarn_nsh_shared::card::Words {
            x: l.x,
            y: l.y,
            anchor: l.anchor,
            size: l.size,
            weight: l.weight,
            fill: l.fill,
            opacity: l.opacity,
            text: &l.text,
        })
        .collect()
}

fn flip(ui: Ui) {
    ui.card_back.update(|b| *b = !*b);
    act(ui, |_| {});
}

fn shield_card(ui: Ui, card: Card) -> AnyElement {
    super::themed(move || {
        let flipped = ui.card_back.get_untracked();
        let (base, shapes, labels) = if flipped { back(&card) } else { front(&card, true) };
        let counts = card.counters.iter().map(|(name, n)| format!("{name}: {}", thousands((*n).max(0) as u64))).collect::<Vec<_>>().join(", ");
        let name = if flipped { format!("Shield card, stamps side: {}", stamps_text(&card.stamps)) } else { format!("Shield card of {}: {counts}", card.name) };
        let scale = ((ui.size.get().0 - CARD_MARGIN) / W as f32).clamp(0.5, 1.);
        let fade = if ui.card_shown.get_untracked() { motion() } else { tarn_nsh_shared::motion::fade_in() };
        if !ui.card_shown.get_untracked() {
            ui.card_shown.set(true);
        }
        let tilt = Tilt::new(ui, card.clone());
        let margin = TILT_MARGIN as f32 * scale;
        let card = crate::controls::pressable(name, move || flip(ui))
            .w(px(W as f32 * scale))
            .h(px(H as f32 * scale))
            .relative()
            .rounded(px(Theme::radius_card()))
            .shadow(Theme::elevation(10., 30.))
            .bind_motion(&fade)
            .child(view().opacity(move || if tilt.shot.with(Option::is_some) { 0_f32 } else { 1. }).child(tarn_nsh_shared::card::picture(
                &face(base, &shapes),
                W as f32,
                H as f32,
                &words(&labels),
                scale,
            )))
            .child(dynamic(move || {
                tilt.shot.get().map(|png| {
                    image(png)
                        .absolute()
                        .left(px(-margin))
                        .top(px(-margin))
                        .w(px((W + 2 * TILT_MARGIN) as f32 * scale))
                        .h(px((H + 2 * TILT_MARGIN) as f32 * scale))
                        .pointer_events(PointerEvents::None)
                })
            }));
        view()
            .flex_none()
            .on_mouse_move(move |e: &MouseEvent| tilt.aim((e.position.x.0 / (W as f32 * scale) * 2. - 1., e.position.y.0 / (H as f32 * scale) * 2. - 1.)))
            .on_mouse_leave(move |_: &MouseEvent| tilt.leave())
            .child(card)
    })
}

/// Room around the tilted card in its frame, so its near edge is not cut off.
const TILT_MARGIN: u32 = 14;
/// How far the engraved mark floats above the card under the pointer, in texture pixels.
const TILT_LIFT: f32 = 22.;

/// A face of the card at twice its size, as GDK draws it: premultiplied BGRA, which the tilted
/// frame turns into straight RGBA.
struct Raster {
    pixels: Vec<u8>,
    width: u32,
    height: u32,
}

impl Raster {
    fn of(svg: &str) -> Option<Raster> {
        use webkit6::prelude::*;
        use webkit6::{gdk, glib};
        let size = format!(r#"width="{W}" height="{H}""#);
        let large = svg.replacen(&size, &format!(r#"width="{}" height="{}""#, W * 2, H * 2), 1);
        let texture = gdk::Texture::from_bytes(&glib::Bytes::from_owned(large.into_bytes())).ok()?;
        let (width, height) = (u32::try_from(texture.width()).ok()?, u32::try_from(texture.height()).ok()?);
        let mut pixels = vec![0; width as usize * height as usize * 4];
        texture.download(&mut pixels, width as usize * 4);
        Some(Raster { pixels, width, height })
    }

    fn texture(&self) -> browser_core::tilt::Texture<'_> {
        browser_core::tilt::Texture { rgba: &self.pixels, width: self.width, height: self.height }
    }
}

/// The front, the engraved mark that floats above it, and the back.
struct Faces([Raster; 3]);

impl Faces {
    fn of(card: &Card) -> Option<Faces> {
        use browser_core::shield_card::{back_svg, engraving_svg};
        Some(Faces([Raster::of(&front_svg(card, false))?, Raster::of(&engraving_svg(card))?, Raster::of(&back_svg(card))?]))
    }

    fn png(&self, at: [f32; 5]) -> String {
        use webkit6::prelude::*;
        use webkit6::{gdk, glib};
        let [front, engraving, back] = &self.0;
        let pixels = browser_core::tilt::frame(
            &front.texture(),
            &back.texture(),
            (&engraving.texture(), 0., 0., TILT_LIFT),
            TILT_MARGIN * 2,
            &browser_core::tilt::Pose::at(at),
        );
        let (width, height) = (front.width + 4 * TILT_MARGIN, front.height + 4 * TILT_MARGIN);
        let frame = gdk::MemoryTexture::new(width as i32, height as i32, gdk::MemoryFormat::R8g8b8a8, &glib::Bytes::from_owned(pixels), width as usize * 4);
        format!("data:image/png;base64,{}", glib::base64_encode(&frame.save_to_png_bytes()))
    }
}

/// The card leaning towards the pointer while it is over it, drawn frame by frame until it lies
/// flat again; Reduce Motion keeps the flat card.
#[derive(Clone, Copy)]
struct Tilt {
    aim: Signal<Option<(f32, f32)>>,
    shot: Signal<Option<String>>,
    step: Stored<Option<Rc<dyn Fn() -> bool>>>,
    running: Stored<Option<Spawned<()>>>,
}

impl Tilt {
    fn new(ui: Ui, card: Card) -> Tilt {
        let tilt = Tilt { aim: signal(None), shot: signal(None), step: stored(None), running: stored(None) };
        let faces: RefCell<Option<Option<Faces>>> = RefCell::default();
        let flat = move || browser_core::tilt::goal(None, ui.card_back.get_untracked(), false);
        let at = Cell::new(flat());
        let last = Cell::new(Instant::now());
        // One step towards the pointer, or back to flat; false once the card lies flat again.
        let step = move || {
            let aim = tilt.aim.get_untracked();
            let goal = browser_core::tilt::goal(aim, ui.card_back.get_untracked(), false);
            let next = browser_core::tilt::eased(at.get(), goal, last.replace(Instant::now()).elapsed().as_secs_f32());
            if aim.is_none() && next == flat() {
                at.set(next);
                tilt.shot.set(None);
                return false;
            }
            let mut faces = faces.borrow_mut();
            let Some(faces) = faces.get_or_insert_with(|| Faces::of(&card)) else { return false };
            if next != at.get() || tilt.shot.with_untracked(Option::is_none) {
                at.set(next);
                tilt.shot.set(Some(faces.png(next)));
            }
            true
        };
        tilt.step.replace(Some(Rc::new(step)));
        tilt
    }

    fn run(self) {
        if self.running.with(|r| r.is_some()) || tarn_nsh_shared::motion::reduced() {
            return;
        }
        let Some(step) = self.step.with(|s| s.clone()) else { return };
        self.running.replace(Some(tarn_nsh_shared::motion::paced(Duration::from_millis(16), move || {
            if !step()
                && let Some(running) = self.running.try_with(Option::take).flatten()
            {
                running.cancel();
            }
        })));
    }

    fn aim(self, (across, down): (f32, f32)) {
        let aim = Some((across.clamp(-1., 1.), down.clamp(-1., 1.)));
        if self.aim.get_untracked() != aim {
            self.aim.set(aim);
            self.run();
        }
    }

    fn leave(self) {
        self.aim.set(None);
        self.run();
    }
}

fn save_card(ui: Ui, card: Card) {
    let svg = front_svg(&card, true);
    let dialog =
        FileDialog::new().file_name("Tarn Shield card.png").filter(FileFilter::new("PNG image", ["png"])).directory(crate::webview::session::downloads_dir());
    ui.root.run(|| {
        drop(spawn(async move {
            let Ok(Some(png)) = run_on_main_thread(move || card_png(&svg)).await else {
                return act(ui, |b| b.show_toast("The card could not be drawn as an image", None));
            };
            let Ok(Some(path)) = dialog.save_file().await else { return };
            let saved = std::fs::write(&path, png);
            act(ui, |b| b.show_toast(if saved.is_ok() { "Card saved" } else { "The card could not be saved" }, None));
        }))
    });
}

fn card_png(svg: &str) -> Option<Vec<u8>> {
    use webkit6::prelude::*;
    use webkit6::{gdk, glib};
    let size = format!(r#"width="{W}" height="{H}""#);
    let large = svg.replacen(&size, &format!(r#"width="{}" height="{}""#, W * CARD_SCALE, H * CARD_SCALE), 1);
    let texture = gdk::Texture::from_bytes(&glib::Bytes::from_owned(large.into_bytes())).ok()?;
    Some(texture.save_to_png_bytes().to_vec())
}

fn number(n: i64, name: &str) -> View {
    view()
        .flex_col()
        .flex_1()
        .child(text(thousands(n.max(0) as u64)).text_size(px(20.)).font_weight(FontWeight::BOLD).text_color(Theme::text()))
        .child(small(name.to_owned()))
}

fn hero(ui: Ui, card: Card, level: ShieldLevel, private: bool) -> View {
    let protected = match (card.days, card.since.as_deref()) {
        (Some(days), Some(since)) => browser_core::shield_card::protected_text(days, since),
        _ => "Counting starts with the first page".to_owned(),
    };
    let numbers: Vec<AnyElement> = card
        .counters
        .iter()
        .zip(SHORT)
        .map(|((_, n), (a, b))| {
            let first = if a.chars().all(|c| c.is_uppercase()) { a.to_owned() } else { a.to_lowercase() };
            number(*n, &format!("{first} {b}")).into_element()
        })
        .collect();
    let level_name = if private { "Shield level (private space)" } else { "Shield level" };
    let shared = card.clone();
    let mut actions =
        vec![icon_pill(icons::RELOAD, "Flip", move || flip(ui)), icon_pill(icons::PALETTE, "Change Design", move || act(ui, Browser::new_shield_design))];
    actions.extend((!private).then(|| icon_pill(icons::FILE_IMAGE, "Save as Image", move || save_card(ui, shared.clone()))));
    let actions = pill_grid(actions);
    view().flex_row().flex_wrap().items_start().gap_5().child(shield_card(ui, card.clone())).child(
        view()
            .flex_col()
            .flex_1()
            .min_w(px(260.))
            .gap_3()
            .child(
                view()
                    .flex_col()
                    .child(text(card.name.clone()).text_size(px(22.)).font_weight(FontWeight::BOLD).text_color(Theme::text()))
                    .child(small(protected)),
            )
            .child(view().flex_row().gap_3().children(numbers))
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(label(level_name).flex_1())
                    .child(segmented("default-shield", levels(), level, move |l| super::pick_level(ui, l))),
            )
            .child(super::lockdown_confirm(ui))
            .child(actions),
    )
}

fn boxed(name: &str, aside: Option<String>) -> View {
    let head = view().flex_row().items_baseline().child(label(name.to_owned()).font_weight(FontWeight::SEMIBOLD).flex_1()).children(aside.map(small));
    group().gap_3().p_4().flex_1().min_w(px(260.)).child(head)
}

fn week(ui: Ui, card: &Card) -> View {
    let days = day_totals(&card.week);
    let total: i64 = days.iter().map(|(_, n)| *n).sum();
    let chart = boxed("Last 7 days", Some(format!("{} protected", thousands(total.max(0) as u64)))).child(tarn_nsh_shared::card::day_chart(&days));
    let most = card.sites.iter().map(|(_, n)| *n).max().unwrap_or(0);
    let sites: Vec<AnyElement> = card
        .sites
        .iter()
        .map(|(host, n)| {
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .min_h(px(24.))
                .child(super::site_tile(ui, host, 16.))
                .child(label(browser_core::command::host_tail(&engine::view_policy::title(host), 28)).w(px(130.)).truncate())
                .child(tarn_nsh_shared::card::share_bar(*n, most).flex_1())
                .child(small(thousands((*n).max(0) as u64)).w(px(44.)).text_right())
                .into_element()
        })
        .collect();
    let empty = sites.is_empty().then(|| note(read(ui, |b| browser_core::shield_card::sites_empty(&b.core.disk)).unwrap_or_default()));
    let sites = boxed("Most protected sites", None).gap_2().children(sites).children(empty);
    view().flex_row().flex_wrap().gap_3().child(chart).child(sites)
}

fn profiles(ui: Ui) -> View {
    view()
        .flex_col()
        .child(captioned("Profiles", ""))
        .child(view().flex_row().gap_2().pb_2().child(pill("Memory", move || super::show(ui, Panel::Memory))).child(accent_pill(
            "Open Private Space",
            move || {
                ui.panel.set(Panel::None);
                act(ui, |b| b.private_space());
            },
        )))
        .child(super::profiles::profiles_pane(ui))
}

/// Every site with a setting of the profile, once each; a row opens Protection › Sites.
fn sites(ui: Ui, private: bool) -> View {
    let entries = read(ui, |b| {
        let zaps = if private { Vec::new() } else { b.zapped(None) };
        b.site_overrides()
            .into_iter()
            .map(|(h, _)| (SiteSection::Overrides, h))
            .chain(b.paused_sites().into_iter().map(|h| (SiteSection::Paused, h)))
            .chain(b.site_zooms().into_iter().map(|(h, _)| (SiteSection::Zooms, h)))
            .chain(b.muted_sites().into_iter().map(|h| (SiteSection::Muted, h)))
            .chain(zaps.into_iter().map(|(h, _)| (SiteSection::Hidden, h)))
            .chain(b.permissions().into_iter().map(|p| (SiteSection::Answers, p.site)))
            .chain(b.space_rule_rows().into_iter().map(|(_, h, _)| (SiteSection::SpaceRules, h)))
            .collect::<Vec<_>>()
    })
    .unwrap_or_default();
    view().flex_col().child(captioned("Sites", "")).child(panes::sites(panes::site_rows(entries), move || {
        ui.settings_hit.set(None);
        open_hit(ui, Hit { pane: Pane::Privacy, fold: Some(Fold::Sites) });
    }))
}

fn rules(ui: Ui) -> View {
    let rows = read(ui, Browser::space_rule_rows).unwrap_or_default();
    if rows.is_empty() {
        return group().child(empty(icons::FOLDER, "No rules. “Always open in” in a site's settings sends its new tabs to a space.", None));
    }
    group().children(rows.into_iter().enumerate().map(|(ix, (id, host, space))| {
        list_row(ix, host.clone(), format!("Opens in {space}"))
            .child(row_action(icons::TRASH, format!("Remove the rule for {host}"), move || act(ui, |b| b.delete_space_rule(id))))
            .into_element()
    }))
}

fn hidden(ui: Ui, private: bool) -> View {
    if private {
        return group().child(empty(icons::LOCK, "A private space keeps no hidden elements.", None));
    }
    let zaps = read(ui, |b| b.zapped(None)).unwrap_or_default();
    if zaps.is_empty() {
        return group().child(empty(icons::ZAP, "No hidden elements. Zap Element in the command bar hides one.", None));
    }
    group().children(zaps.into_iter().enumerate().map(|(ix, (host, selector))| {
        let (h, s) = (host.clone(), selector.clone());
        list_row(ix, engine::view_policy::title(&host), selector.clone())
            .child(row_action(icons::UNDO_2, format!("Show {selector} on {host} again"), move || act(ui, |b| b.unzap(&h, Some(&s)))))
            .into_element()
    }))
}

fn site_list(ui: Ui, hosts: Vec<String>, empty_line: &'static str, glyph: &'static str, button: &'static str, run: fn(&mut Browser, &str)) -> View {
    if hosts.is_empty() {
        return group().child(empty(icons::CIRCLE_CHECK, empty_line, None));
    }
    group().children(hosts.into_iter().enumerate().map(|(ix, host)| {
        let shown = browser_core::text::bounded_title(&host);
        list_row(ix, shown.clone(), "")
            .child(row_action(glyph, format!("{button} {shown}"), move || {
                let host = host.clone();
                act(ui, move |b| run(b, &host))
            }))
            .into_element()
    }))
}

fn permissions(ui: Ui) -> View {
    let rows = read(ui, |b| b.permissions()).unwrap_or_default();
    if rows.is_empty() {
        return group().child(empty(icons::CAMERA, "No site has asked yet. Answers you remember show here.", None));
    }
    group().children(rows.into_iter().enumerate().map(|(ix, p)| {
        let (origin, kind) = (p.origin.clone(), p.kind.clone());
        let set = move |allow: Option<bool>| {
            let (origin, kind) = (origin.clone(), kind.clone());
            act(ui, move |b| b.set_permission(&origin, &kind, allow))
        };
        let forget = set.clone();
        list_row(ix, p.site.clone(), p.label.clone())
            .child(segmented(
                format!("permission-{}-{}", p.origin, p.kind),
                vec![(true, "Allow".to_owned()), (false, "Block".to_owned())],
                p.allowed,
                move |allow| set(Some(allow)),
            ))
            .child(row_action(icons::TRASH, format!("Forget {} for {}", p.label, p.site), move || forget(None)))
            .into_element()
    }))
}

fn overrides(ui: Ui) -> View {
    let rows = read(ui, Browser::site_overrides).unwrap_or_default();
    if rows.is_empty() {
        return group().child(empty(icons::SHIELD, "No site overrides. Set one with the Shield button in the address bar.", None));
    }
    group().children(rows.into_iter().enumerate().map(|(ix, (host, level))| {
        let name = engine::view_policy::title(&host);
        list_row(ix, name.clone(), level.label())
            .child(row_action(icons::TRASH, format!("Remove the override for {name}"), move || remove_override(ui, host.clone())))
            .into_element()
    }))
}

fn remove_override(ui: Ui, host: String) {
    let Some(Some((private, profile))) = read(ui, |b| b.model.profile()) else { return };
    act(ui, |b| b.remove_site_override(&host));
    in_other_windows(ui, move |b| b.reload_level(private, profile, &host));
}

fn zooms(ui: Ui, rows: Vec<(String, f64)>) -> View {
    if rows.is_empty() {
        return group().child(empty(icons::ZOOM_IN, "No saved zoom levels. Zooming remembers the zoom for the site; Actual Size forgets it.", None));
    }
    group().children(rows.into_iter().enumerate().map(|(ix, (host, zoom))| {
        let name = engine::view_policy::title(&host);
        list_row(ix, name.clone(), format!("{:.0} %", zoom * 100.))
            .child(row_action(icons::TRASH, format!("Forget the zoom of {name}"), move || remove_zoom(ui, Some(host.clone()))))
            .into_element()
    }))
}

fn remove_zoom(ui: Ui, host: Option<String>) {
    let Some(Some((private, profile))) = read(ui, |b| b.model.profile()) else { return };
    act(ui, |b| b.remove_site_zoom(host.as_deref()));
    in_other_windows(ui, move |b| b.reset_zooms(private, profile, host.as_deref()));
}

fn export_profile(ui: Ui) {
    let (name, json) = match read(ui, Browser::export_profile) {
        Some(Ok(export)) => export,
        Some(Err(e)) => return act(ui, |b| b.notice = Some(Notice::Message(format!("Export failed: {e}.")))),
        None => return,
    };
    let dialog = FileDialog::new().file_name(name).filter(FileFilter::new("JSON", ["json"])).directory(crate::webview::session::downloads_dir());
    ui.root.run(|| {
        drop(spawn(async move {
            let Ok(Some(path)) = dialog.save_file().await else { return };
            let message = match write_private(&path, &json) {
                Ok(()) => format!("Exported to {}.", path.display()),
                Err(e) => format!("Export failed: {e}."),
            };
            act(ui, |b| b.notice = Some(Notice::Message(message)));
        }))
    });
}

fn write_private(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    use std::os::unix::fs::PermissionsExt;
    let mut file = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path)?;
    file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    file.write_all(text.as_bytes())
}

fn delete_profile_data(ui: Ui) {
    let Some(Some((private, profile))) = read(ui, |b| b.model.profile()) else { return };
    let mut wipes = Vec::new();
    act(ui, |b| wipes = b.delete_profile_data());
    super::sync::forget_stale_key(ui);
    in_other_windows(ui, move |b| b.forget_profile(private, profile));
    super::forget_chats();
    for window in WINDOWS.with_borrow(Vec::clone) {
        window.history.set(Default::default());
    }
    if !wipes.is_empty() {
        run_on_main_thread(move || wipes.into_iter().for_each(webview::session::wipe));
    }
}

fn data_row(name: &str, detail: &str, action: AnyElement) -> View {
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_3()
        .px_3()
        .py_2()
        .min_h(px(40.))
        .relative()
        .child(tarn_nsh_shared::grouped::rule())
        .child(view().flex_1().min_w(px(200.)).child(label(name.to_owned())).when(!detail.is_empty(), |v| v.child(small(detail.to_owned()))))
        .child(action)
}

fn overview(ui: Ui) -> View {
    let overrides = match read(ui, |b| b.site_overrides().len()).unwrap_or(0) {
        0 => "None".to_owned(),
        1 => "1 site".to_owned(),
        n => format!("{n} sites"),
    };
    let mut out = view().flex_col();
    if crate::desktop::is_default_browser() == Some(false) {
        let text = view().flex_col().flex_1().child(label("Tarn isn't your default browser")).child(small("Links from other apps open in another browser."));
        out = out
            .child(section_with("Default browser", ""))
            .child(group().child(group_row().child(text).child(accent_pill("Make Default", move || make_default(ui)))));
    }
    let change = pill("Change…", move || open_hit(ui, Hit { pane: Pane::Privacy, fold: Some(Fold::Sites) }));
    out.child(section_with("Shield", "")).child(group().child(list_row(0, "Site overrides", overrides).child(change)).children(
        browser_core::import::available().then(|| {
            list_row(1, "Import browser data", "Sign-ins, history and bookmarks from Chrome, Edge, Brave, Chromium or Firefox")
                .child(pill("Import\u{2026}", move || super::import::open(ui)))
        }),
    ))
}

fn make_default(ui: Ui) {
    let made = crate::desktop::make_default_browser();
    act(ui, |b| {
        if let Err(e) = made {
            b.notice = Some(Notice::Message(format!("Tarn could not be made the default browser ({e}).")));
        }
    });
}

fn nav_row(name: String, glyph: &'static str, selected: bool, dimmed: bool, open: impl Fn() + 'static) -> nsh_base::ButtonElement {
    let tint = if selected { Theme::text() } else { Theme::muted() };
    crate::controls::row(name.clone(), open)
        .h(px(30.))
        .px(px(10.))
        .rounded(px(Theme::radius_row()))
        .bg(if selected { Theme::selected() } else { rgba(0) })
        .smooth()
        .hover(|s| s.bg(Theme::hover()))
        .when(dimmed, |r| r.opacity(0.4))
        .text_color(tint)
        .child(crate::icons::icon(glyph, 14.))
        .child(label(name).text_color(tint).truncate())
}

fn open_pane(ui: Ui, pane: Pane) {
    if pane == Pane::Developer {
        super::devtools::refresh_servers(ui);
    }
    ui.settings_pane.set(pane);
    act(ui, |_| {});
}

fn open_hit(ui: Ui, hit: Hit) {
    ui.settings_hit.set(Some(hit));
    ui.settings_refocus.set(true);
    if let Some(earlier) = ui.settings_search_fold.get_untracked().filter(|f| hit.fold != Some(*f)) {
        ui.settings_folds.update(|open| open.retain(|f| *f != earlier));
        ui.settings_search_fold.set(None);
    }
    if let Some(fold) = hit.fold.filter(|f| !ui.settings_folds.with_untracked(|open| open.contains(f))) {
        ui.settings_folds.update(|open| open.push(fold));
        ui.settings_search_fold.set(Some(fold));
    }
    open_pane(ui, hit.pane);
}

/// The position of the result shown now, or of the pane on screen.
fn hit_at(ui: Ui, found: &[Hit]) -> Option<usize> {
    let pane = ui.settings_pane.get_untracked();
    ui.settings_hit.get_untracked().and_then(|h| found.iter().position(|f| *f == h)).or_else(|| found.iter().position(|h| h.pane == pane && h.fold.is_none()))
}

fn step_hit(ui: Ui, down: bool) {
    let query = ui.library_query.get_untracked();
    if query.trim().is_empty() {
        return;
    }
    let found = found(ui, &query);
    let at = hit_at(ui, &found);
    let next = if down { at.map_or(Some(0), |ix| Some(ix + 1)) } else { at.and_then(|ix| ix.checked_sub(1)) };
    if let Some(hit) = next.and_then(|ix| found.get(ix)) {
        open_hit(ui, *hit);
    }
}

fn search_changed(ui: Ui, query: String) {
    if query.trim().is_empty() {
        ui.settings_hit.set(None);
        ui.settings_search_fold.set(None);
    }
    ui.library_query.set(query);
}

/// Groups other clients fold that Linux has no settings for.
const ABSENT: [Fold; 2] = [Fold::Passkeys, Fold::Engine];

/// What Settings search finds for `query`; AI only where `assistant::offered`.
fn found(ui: Ui, query: &str) -> Vec<Hit> {
    let ai = tarn_nsh_shared::assistant::offered(super::assistant::Host(ui));
    let shown = |f: Fold| !ABSENT.contains(&f) && (f != Fold::OfficialExtensions || browser_core::extensions::install::catalog_configured());
    panes::search(query).into_iter().filter(|h| (ai || h.pane != Pane::Ai) && h.fold.is_none_or(shown)).collect()
}

fn tab_button(name: String, glyph: &'static str, selected: bool, dimmed: bool, open: impl Fn() + 'static) -> nsh_base::ButtonElement {
    let tint = if selected { Theme::accent_text() } else { Theme::muted() };
    crate::controls::pressable(name.clone(), open)
        .flex_col()
        .items_center()
        .gap_1()
        .justify_center()
        .min_w(px(76.))
        .max_w(px(140.))
        .h(px(TAB_HEIGHT))
        .px(px(12.))
        .rounded(px(Theme::radius_control(TAB_HEIGHT)))
        .bg(if selected { Theme::lifted() } else { rgba(0) })
        .when(selected, |r| r.raised())
        .smooth()
        .hover(|s| s.bg(Theme::hover()))
        .when(dimmed, |r| r.opacity(0.4))
        .text_color(tint)
        .child(crate::icons::icon(glyph, 20.))
        .child(small(name).text_color(tint).truncate())
}

fn bar(ui: Ui, current: Pane) -> View {
    let focused = signal(false);
    let field_ref = element_ref();
    if ui.settings_refocus.get_untracked() {
        ui.settings_refocus.set(false);
        focused.set(true);
        super::peek::later(ui, std::time::Duration::ZERO, move || field_ref.focus());
    }
    let field = super::bound_field(move || ui.library_query.get(), move |q| search_changed(ui, q), "Search", SEARCH_WIDTH)
        .element_ref(&field_ref)
        .on_focus(move |_: &()| focused.set(true))
        .on_blur(move |_: &()| focused.set(false))
        .on_submit(move |q: &str| {
            let found = found(ui, q);
            if let Some(hit) = found.get(hit_at(ui, &found).unwrap_or(0)) {
                open_hit(ui, *hit);
            } else if let Some(away) = panes::elsewhere(q).first() {
                super::tools::run_palette(ui, away.command);
            }
        });
    for key in ["up", "down"] {
        let options = KeyOptions { when: nsh_core::keymap::When::Always, repeat: true, pass_through: true, ..KeyOptions::default() };
        on_key_with(key, options, move |_| {
            if focused.get_untracked() {
                step_hit(ui, key == "down");
            }
        });
    }
    let always = KeyOptions { when: nsh_core::keymap::When::Always, ..KeyOptions::default() };
    for ix in 0..TABS.len() {
        on_key_with(&format!("mod+{}", ix + 1), always, move |_| {
            ui.settings_hit.set(None);
            ui.settings_search_fold.set(None);
            open_pane(ui, panes::first(ix));
        });
    }
    on_key_with("mod+f", always, move |_| field_ref.focus());
    let profile = read(ui, profile_name).flatten().unwrap_or_else(|| "You".to_owned());
    let tabs = dynamic(move || {
        let query = ui.library_query.get();
        let found = found(ui, &query);
        let searching = !query.trim().is_empty();
        let buttons = TABS.iter().enumerate().map(|(ix, tab)| {
            let name = if ix == 0 { profile.clone() } else { tab.name.to_owned() };
            let dimmed = searching && !found.iter().any(|h| panes::tab_of(h.pane) == ix);
            tab_button(name, panes::TAB_ICONS[ix], panes::tab_of(current) == ix, dimmed, move || {
                ui.settings_hit.set(None);
                ui.settings_search_fold.set(None);
                open_pane(ui, panes::first(ix));
            })
        });
        Some(view().flex_row().flex_wrap().justify_center().w_full().gap_1().children(buttons.collect::<Vec<_>>()))
    });
    view()
        .flex_col()
        .gap_1()
        .pb_2()
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_end()
                .gap_2()
                .child(field)
                .child(crate::controls::icon_button(icons::CLOSE, "Close", move || super::show(ui, Panel::None))),
        )
        .child(tabs)
}

/// The search results, listed above the tab's settings while the field holds a query.
fn results(ui: Ui, current: Pane) -> AnyElement {
    dynamic(move || {
        let query = ui.library_query.get();
        if query.trim().is_empty() {
            return None;
        }
        let found = found(ui, &query);
        let away = panes::elsewhere(&query);
        if found.is_empty() && away.is_empty() {
            return Some(view().pt_4().child(note("No settings match.")));
        }
        let away = away.into_iter().map(|e| {
            let command = e.command;
            nav_row(e.name.to_owned(), icons::EXTERNAL_LINK, false, false, move || super::tools::run_palette(ui, command))
        });
        let rows = found.into_iter().map(|hit| {
            let name = hit.fold.map_or_else(|| panes::name(hit.pane), |f| panes::fold_info(f).title);
            let selected = ui
                .settings_hit
                .get()
                .map_or_else(|| hit.pane == current && hit.fold.is_none_or(|f| ui.settings_folds.with(|open| open.contains(&f))), |chosen| chosen == hit);
            nav_row(name.to_owned(), panes::icon(hit.pane), selected, false, move || open_hit(ui, hit))
        });
        Some(
            view()
                .flex_col()
                .gap(px(2.))
                .pt_4()
                .pb_4()
                .child(tarn_nsh_shared::controls::small_label("Found"))
                .child(group().p_1().children(rows.chain(away).collect::<Vec<_>>())),
        )
    })
    .into_element()
}

fn disclosure(name: &'static str, glyph: &'static str, summary: String, open: bool, toggle: impl Fn() + 'static) -> nsh_base::ButtonElement {
    crate::controls::pressable(name, toggle)
        .flex_row()
        .items_center()
        .gap_3()
        .px_3()
        .py_2()
        .min_h(px(48.))
        .relative()
        .smooth()
        .hover(|s| s.bg(Theme::hover()))
        .child(tarn_nsh_shared::grouped::rule())
        .child(crate::icons::icon(glyph, 16.))
        .child(view().flex_col().flex_1().min_w(px(0.)).child(label(name)).child(small(summary)))
        .child(crate::icons::icon(if open { icons::CHEVRON_DOWN } else { icons::CHEVRON_RIGHT }, 14.))
}

fn more_row(ui: Ui, pane: Pane, current: Pane) -> nsh_base::ButtonElement {
    let info = panes::info(pane);
    let open = pane == current;
    let main = panes::first(panes::tab_of(pane));
    disclosure(info.name, panes::icon(pane), info.summary.to_owned(), open, move || {
        ui.settings_hit.set(None);
        ui.settings_search_fold.set(None);
        open_pane(ui, if open { main } else { pane })
    })
}

/// The More heading over `folds`, joined by the tab's More panes when `pane` is its last main pane.
fn more(ui: Ui, pane: Pane, folds: Folds) -> View {
    let tab = &TABS[panes::tab_of(pane)];
    let current = ui.settings_pane.get_untracked();
    let panes = if tab.main.last() == Some(&pane) { tab.more } else { &[] };
    view().flex_col().child(section_with("More", "")).child(panes.iter().fold(folds, |f, &p| f.row(more_row(ui, p, current))).view())
}

pub fn settings_panel(ui: Ui) -> AnyElement {
    effect(move || {
        let open = ui.settings_folds.get();
        if ui.settings_search_fold.get_untracked().is_some_and(|f| !open.contains(&f)) {
            ui.settings_search_fold.set(None);
        }
    });
    let current = ui.settings_pane.get_untracked();
    let tab = &TABS[panes::tab_of(current)];
    let ai = tarn_nsh_shared::assistant::offered(super::assistant::Host(ui));
    let mut body = view().flex_col().child(results(ui, current));
    for (ix, &pane) in tab.main.iter().filter(|p| ai || **p != Pane::Ai).enumerate() {
        let head = if ix == 0 { view() } else { captioned(panes::name(pane), "").pt_5() };
        body = body.children(pane_body(ui, pane, head));
    }
    if tab.more.contains(&current) {
        body = body.children(pane_body(ui, current, view().flex_col()).map(|b| b.pl_3()));
    }
    view()
        .flex_col()
        .flex_1()
        .gap_2()
        .p_4()
        .rounded(px(Theme::radius_card()))
        .bg(Theme::panel())
        .shadow(Theme::raise().into_iter().chain(Theme::elevation(18., 48.)).collect::<Vec<_>>())
        .child(bar(ui, current))
        .child(
            scroll().flex_1().child(
                view().flex_row().justify_center().px_4().child(view().flex_col().flex_1().max_w(px(CONTENT_WIDTH)).child(body.child(view().h(px(12.))))),
            ),
        )
        .into_element()
}

fn pane_body(ui: Ui, pane: Pane, head: View) -> Option<View> {
    let (level, engine, lists, private, card, history_text, sort, archive, youtube) = read(ui, |b| {
        (
            b.default_level(),
            b.search_engine(),
            b.lists(),
            b.model.private(),
            card_of(b),
            !b.setting_off(HISTORY_TEXT),
            !b.setting_off(SORT_DOWNLOADS),
            b.archive_after_index(),
            b.setting_on(shield::groups::YOUTUBE_SETTING),
        )
    })?;
    let (suggestions, shortcuts, live_tabs, sleep_after) = read(ui, |b| {
        let disk = &b.core.disk;
        let sleep_options = prefs::sleep_after_options();
        (
            b.suggestions(),
            b.search_shortcuts(),
            prefs::choice(disk, LIVE_TABS_KEY, &LIVE_TABS, prefs::LIVE_TABS_DEFAULT),
            prefs::choice(disk, SLEEP_AFTER_KEY, &sleep_options, SLEEP_AFTER_DEFAULT),
        )
    })?;
    let (start_page, previous, gestures, tear_off, screenshots) = read(ui, |b| {
        (
            b.pref(NEW_TAB_START_PAGE),
            b.pref(CLOSE_SELECTS_PREVIOUS),
            b.pref(GESTURES),
            b.pref(TEAR_OFF_TEMPORARY),
            b.pref(browser_core::system_screenshots::SHOW),
        )
    })?;
    let (sets, paused, muted) = read(ui, |b| (b.set_categories(), b.paused_sites(), b.muted_sites()))?;
    let on = |group: &str| lists.iter().any(|l| l == group);
    let toggle = move |setting: &'static str| move || act(ui, move |b| b.toggle_setting(setting));
    let toggle_off = move |setting: &'static str| move || act(ui, move |b| b.toggle_off_setting(setting));
    let toggle_set = move |category: Category| move || act(ui, move |b| b.toggle_set(category));
    let body = view().flex_col().child(head);
    Some(match pane {
        Pane::Profile => match card {
            Some((card, private)) => {
                let kept = if private { "Kept in memory only" } else { "Counted on this computer only" };
                let chip = view()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .h(px(24.))
                    .px_2()
                    .rounded(px(Theme::radius_control(24.)))
                    .sunken()
                    .text_color(Theme::muted())
                    .child(crate::icons::icon(crate::icons::LOCK, 11.))
                    .child(small(kept));
                view()
                    .flex_col()
                    .gap_4()
                    .child(view().flex_row().child(view().flex_1()).child(chip))
                    .child(hero(ui, card.clone(), level, private))
                    .child(overview(ui))
                    .child(profiles(ui))
                    .child(sites(ui, private))
                    .child(more(ui, pane, Folds::default().fold(ui.settings_folds, Fold::Week, icons::GAUGE, None, move || week(ui, &card))))
            }
            None => body.child(note("No profile is open.")).child(profiles(ui)).child(more(ui, pane, Folds::default())),
        },
        Pane::General => body
            .child(
                group().child(list_row(0, "Tarn version", browser_core::VERSION)).child(
                    list_row(1, "Set up Tarn again", "The first-run choices: tabs, colours, frame, search, Shield and apps")
                        .child(pill("Start\u{2026}", move || super::onboarding::reopen(ui))),
                ),
            )
            .child(more(
                ui,
                pane,
                Folds::default().fold(ui.settings_folds, Fold::About, icons::INFO, None, move || {
                    view()
                        .flex_row()
                        .flex_wrap()
                        .gap_2()
                        .child(link_pill(ui, browser_core::LICENCE, browser_core::LICENCE_URL))
                        .child(link_pill(ui, "Source code", browser_core::SOURCE_URL))
                        .child(link_pill(ui, "Privacy notice", browser_core::PRIVACY_URL))
                        .child(link_pill(ui, "Imprint", browser_core::IMPRINT_URL))
                        .child(link_pill(ui, "Open-source licences", browser_core::LINUX_LICENCES_URL))
                }),
            )),
        Pane::Appearance => body.child(view().pt_3().child(super::appearance::pane(ui))),
        Pane::Tabs => {
            let archive_options: Vec<(usize, String)> = ARCHIVE_AFTER.iter().enumerate().map(|(ix, (name, _))| (ix, (*name).to_owned())).collect();
            let choice = |name: &str, note: &str, more: Option<&str>, control: View| {
                let row = setting_row(name, control);
                match more {
                    Some(more) => described_more(row, note.to_owned(), more.to_owned()),
                    None => described(row, note.to_owned()),
                }
            };
            body.child(captioned("Memory", "Sleeping tabs reload when you return; pinned tabs and tabs playing media stay awake."))
                .child(
                    group()
                        .child(choice(
                            "Tabs kept awake",
                            "Fewer saves memory.",
                            None,
                            choices("Tabs kept awake", options(&LIVE_TABS), live_tabs, move |ix| {
                                set_tab_choice(ui, |b| {
                                    b.set_live_tabs(ix);
                                    false
                                })
                            }),
                        ))
                        .child(choice(
                            "Sleep background tabs after",
                            "After five minutes while memory is short.",
                            None,
                            choices("Sleep background tabs after", options(&prefs::sleep_after_options()), sleep_after, move |ix| {
                                set_tab_choice(ui, |b| b.set_sleep_after(ix))
                            }),
                        ))
                        .child(choice(
                            "Close unused tabs after",
                            "Unpinned tabs move to History › Archived Tabs.",
                            None,
                            choices("Close unused tabs after", archive_options, archive, move |ix| act(ui, move |b| b.set_archive_after(ix))),
                        )),
                )
                .child(section_with("Opening and closing", ""))
                .child(
                    group()
                        .child(choice(
                            "New tab opens",
                            "The command card with the search field, or the start page.",
                            None,
                            choices("New tab opens", vec![(false, "Command card".to_owned()), (true, "Start page".to_owned())], start_page, move |on| {
                                act(ui, move |b| {
                                    b.set_pref(NEW_TAB_START_PAGE, on);
                                })
                            }),
                        ))
                        .child(choice(
                            "After closing a tab",
                            "Which neighbour becomes active.",
                            None,
                            choices("After closing a tab", vec![(false, "Next".to_owned()), (true, "Previous".to_owned())], previous, move |on| {
                                act(ui, move |b| {
                                    b.set_pref(CLOSE_SELECTS_PREVIOUS, on);
                                })
                            }),
                        ))
                        .child(choice(
                            "A tab dragged out of the window opens",
                            prefs::TEAR_OFF_NOTE,
                            Some(prefs::TEAR_OFF_MORE),
                            choices(
                                "A tab dragged out of the window opens",
                                vec![(true, "Temporary window".to_owned()), (false, "Full window".to_owned())],
                                tear_off,
                                move |on| {
                                    act(ui, move |b| {
                                        b.set_pref(TEAR_OFF_TEMPORARY, on);
                                    })
                                },
                            ),
                        ))
                        .child(described(
                            switch(gestures, "Touchpad gestures", move || {
                                act(ui, |b| {
                                    b.set_pref(GESTURES, !b.pref(GESTURES));
                                })
                            }),
                            "Swipe with two fingers over the sidebar to switch spaces.",
                        )),
                )
        }
        Pane::Search => {
            let engines: Vec<(usize, String)> = ENGINES.iter().enumerate().map(|(ix, e)| (ix, e.name.to_owned())).collect();
            let localhost = read(ui, |b| b.setting_on(LOCALHOST_FROM_APPS)).unwrap_or(true);
            body.child(section_with("Search engine", ""))
                .child(
                    group().child(setting_row("Search engine", choices("Search engine", engines, engine, move |ix| act(ui, move |b| b.set_search_engine(ix))))),
                )
                .child(section_with("Suggestions", ""))
                .child(group().child(described(switch(suggestions, "Suggest open tabs and history", toggle(SUGGESTIONS)), prefs::SUGGESTIONS_NOTE)))
                .child(more(
                    ui,
                    pane,
                    Folds::default()
                        .fold(ui.settings_folds, Fold::SearchMore, icons::ZAP, None, move || {
                            group().child(described(switch(shortcuts, "Search shortcuts", toggle_off(SEARCH_SHORTCUTS)), prefs::SEARCH_SHORTCUTS_NOTE)).child(
                                described_more(
                                    switch(history_text, "Search the text of visited pages", toggle_off(HISTORY_TEXT)),
                                    "Keeps up to 4 KB of each page's text on this computer.",
                                    prefs::HISTORY_TEXT_MORE,
                                ),
                            )
                        })
                        .fold(ui.settings_folds, Fold::Links, icons::LINK, None, move || {
                            group()
                                .child(described_more(
                                    setting_row(
                                        "Open links from other apps in",
                                        choices(
                                            "Open links from other apps in",
                                            vec![(true, MINI_WINDOW_CHOICES[0].to_owned()), (false, MINI_WINDOW_CHOICES[1].to_owned())],
                                            read(ui, |b| b.pref(MINI_WINDOW)).unwrap_or(MINI_WINDOW.default),
                                            move |on| {
                                                act(ui, move |b| {
                                                    b.set_pref(MINI_WINDOW, on);
                                                })
                                            },
                                        ),
                                    ),
                                    MINI_WINDOW_NOTE.0,
                                    MINI_WINDOW_NOTE.1,
                                ))
                                .child(described_more(
                                    switch(localhost, "Open localhost links from other apps", toggle(LOCALHOST_FROM_APPS)),
                                    "A link to this computer opens like a typed address and may lead elsewhere on your network. Off: Tarn refuses it.",
                                    format!("{} Applies to every profile.", prefs::LOCALHOST_MORE),
                                ))
                        })
                        .fold(ui.settings_folds, Fold::Downloads, icons::FILE_DOWN, None, move || {
                            let ytdlp_on = read(ui, |b| b.pref(browser_core::ytdlp::ENABLED)).unwrap_or(browser_core::ytdlp::ENABLED.default);
                            let ytdlp_audio = read(ui, |b| b.pref(browser_core::ytdlp::AUDIO_ONLY)).unwrap_or(browser_core::ytdlp::AUDIO_ONLY.default);
                            let ytdlp_current = read(ui, |b| browser_core::ytdlp::binary_path(&b.core.disk)).flatten();
                            let save_ytdlp = move || {
                                let value = ui.ytdlp_path.get_untracked();
                                let mut saved = false;
                                act(ui, |b| {
                                    saved = browser_core::ytdlp::set_binary_path(&b.core.disk, &value);
                                    if !saved {
                                        b.show_toast_as(browser_core::toast::Tone::Warning, browser_core::ytdlp::BAD_PATH_MESSAGE, None);
                                    }
                                });
                                if saved {
                                    ui.ytdlp_path.set(String::new());
                                }
                            };
                            group()
                                .child(described(
                                    switch(sort, "Sort downloads into folders", toggle_off(SORT_DOWNLOADS)),
                                    "Images, Videos, Audio, Documents, Archives and Installers inside Downloads.",
                                ))
                                .child(described(
                                    switch(screenshots, "Show system screenshots in the Library", move || {
                                        act(ui, move |b| {
                                            b.set_pref(browser_core::system_screenshots::SHOW, !screenshots);
                                        });
                                        super::panels::refresh_screenshots(ui);
                                    }),
                                    "Lists the files in Pictures/Screenshots named like a screenshot on the Downloads page, newest first. Tarn reads only their names and dates and never opens or changes them.",
                                ))
                                .child(described_more(
                                    switch(ytdlp_on, "Enable yt-dlp downloads", move || {
                                        act(ui, move |b| {
                                            b.set_pref(browser_core::ytdlp::ENABLED, !ytdlp_on);
                                        });
                                    }),
                                    "Uses your own yt-dlp program without cookies. Off by default.",
                                    "yt-dlp contacts the target site outside Tarn's Shield rules. Unavailable in private spaces, burner tabs and Lockdown pages.",
                                ))
                                .child(described(
                                    switch(ytdlp_audio, "Download audio only with yt-dlp", move || {
                                        act(ui, move |b| {
                                            b.set_pref(browser_core::ytdlp::AUDIO_ONLY, !ytdlp_audio);
                                        });
                                    }),
                                    "Saves an audio stream (m4a when available) instead of video.",
                                ))
                                .child(described(
                                    setting_row(
                                        "yt-dlp path",
                                        view()
                                            .flex_row()
                                            .items_center()
                                            .gap_2()
                                            .child(super::text_field(ui.ytdlp_path, "/usr/bin/yt-dlp", 220.).on_submit(move |_: &str| save_ytdlp()))
                                            .child(pill("Save", save_ytdlp)),
                                    ),
                                    match ytdlp_current {
                                        Some(path) => format!("Using {path}"),
                                        None => "Enter the full path to the yt-dlp program you installed.".to_owned(),
                                    },
                                ))
                        }),
                ))
        }
        Pane::Privacy => {
            let (shield_sites, zoom_rows, sites) = read(ui, |b| {
                let zaps = if private { 0 } else { b.zapped(None).len() };
                (b.pref(SHIELD_SITES), b.site_zooms(), b.site_overrides().len() + b.permissions().len() + zaps)
            })
            .unwrap_or((true, Vec::new(), 0));
            let has_zooms = !zoom_rows.is_empty();
            let sites = sites + zoom_rows.len() + paused.len() + muted.len() + read(ui, |b| b.space_rule_rows().len()).unwrap_or_default();
            let clear_data = move || {
                let keys = read(ui, |b| b.store_keys()).unwrap_or_default();
                if !keys.is_empty() {
                    run_on_main_thread(move || keys.iter().for_each(webview::session::clear));
                    act(ui, |b| b.notice = Some(Notice::Message("Website data of this profile was cleared.".into())));
                }
            };
            let (filter_updates, filter_status) = read(ui, Browser::filter_updates).unwrap_or_default();
            let downloads = read(ui, |b| b.setting_on(DOWNLOADS_SETTING)).unwrap_or(true);
            let filter = |on: bool, name: &str, note: &str, toggle: Box<dyn Fn()>| described(switch(on, name, toggle), note.to_owned());
            let lists = [
                on("ads"),
                on("trackers"),
                on("annoyances"),
                youtube,
                sets.contains(&Category::Popups),
                sets.contains(&Category::Malware),
                sets.contains(&Category::Adult),
            ];
            let blocking = settings_layout::blocking_summary(lists.iter().filter(|on| **on).count(), lists.len());
            let [ads, trackers, annoyances, youtube, popups, malware, adult] = lists;
            body.child(
                Folds::default()
                    .fold(ui.settings_folds, Fold::Blocking, icons::SHIELD_CHECK, blocking, move || {
                        view()
                            .flex_col()
                            .child(
                                group()
                                    .child(switch(ads, "Block ads", toggle("block_ads")))
                                    .child(switch(trackers, "Block trackers", toggle("block_trackers")))
                                    .child(filter(
                                        annoyances,
                                        "Block cookie banners",
                                        "EasyList Cookie and uBlock Cookie Notices hide consent pop-ups. Nothing is accepted or refused for you.",
                                        Box::new(toggle("block_annoyances")),
                                    ))
                                    .child(filter(
                                        youtube,
                                        "Block YouTube ads",
                                        "Removes ads from YouTube's player data and hides ad slots. If videos stop playing, turn this off.",
                                        Box::new(toggle(shield::groups::YOUTUBE_SETTING)),
                                    ))
                                    .child(filter(
                                        popups,
                                        "Block pop-ups and ad redirects",
                                        "Pages open windows only when you click, never to known pop-up ad sites, and cannot send you to one.",
                                        Box::new(toggle_set(Category::Popups)),
                                    ))
                                    .child(filter(
                                        malware,
                                        "Block dangerous sites",
                                        "Malware, phishing and scam sites get a warning page.",
                                        Box::new(toggle_set(Category::Malware)),
                                    ))
                                    .child(filter(
                                        adult,
                                        "Block adult content",
                                        "Adult sites get a warning page with no way past it.",
                                        Box::new(toggle_set(Category::Adult)),
                                    )),
                            )
                            .child(note("Filter lists apply to pages loaded after a change; they need the signed list bundle.").pt_1())
                            .children(browser_core::onboarding::privacy::choice(SHIELD_SITES).map(|c| {
                                view().flex_col().child(section_with("Shield card", "")).child(group().child(described(
                                    switch(shield_sites, c.name, move || act(ui, |b| b.set_choice(SHIELD_SITES, !b.pref(SHIELD_SITES)))),
                                    c.note,
                                )))
                            }))
                    })
                    .fold(ui.settings_folds, Fold::Sites, icons::GLOBE, settings_layout::sites_summary(sites), move || {
                        let site_scripts = read(ui, Browser::site_scripts_on).unwrap_or(false);
                        view()
                            .flex_col()
                            .child(
                                group().child(described(
                                    switch(site_scripts, "Site scripts", toggle_off(prefs::SITE_SCRIPTS)),
                                    prefs::SITE_SCRIPTS_NOTE.to_owned(),
                                )),
                            )
                            .child(captioned(SiteSection::Overrides.title(), "Shield levels you set for single sites."))
                            .child(overrides(ui))
                            .child(section_with(SiteSection::Paused.title(), ""))
                            .child(site_list(
                                ui,
                                paused.clone(),
                                "Blocking runs on every site. Turn it off for one with the Shield button in the address bar.",
                                icons::SHIELD_CHECK,
                                "Turn blocking on for",
                                |b, host| b.set_site_paused(host, false),
                            ))
                            .child(
                                view()
                                    .flex_row()
                                    .items_end()
                                    .child(section_with(SiteSection::Zooms.title(), "").flex_1())
                                    .children(has_zooms.then(|| confirmed(ui, "zooms".to_owned(), "Reset All", move || remove_zoom(ui, None)))),
                            )
                            .child(zooms(ui, zoom_rows.clone()))
                            .child(section_with(SiteSection::Muted.title(), ""))
                            .child(site_list(
                                ui,
                                muted.clone(),
                                "No muted sites. Mute Site in a tab's panel or the command bar silences one.",
                                icons::VOLUME_2,
                                "Unmute",
                                |b, host| b.unmute_site(host),
                            ))
                            .child(section_with(SiteSection::Hidden.title(), ""))
                            .child(hidden(ui, private))
                            .child(captioned(SiteSection::Answers.title(), settings_layout::ANSWERS_NOTE))
                            .child(permissions(ui))
                            .child(captioned(SiteSection::SpaceRules.title(), settings_layout::SPACE_RULES_NOTE))
                            .child(rules(ui))
                    })
                    .fold(ui.settings_folds, Fold::Connections, icons::LINK, None, move || {
                        let rows = settings_layout::connections(&settings_layout::Connections { filters: &filter_status, updates: None, translation: false });
                        let rows = rows.into_iter().map(|c| match c.connection {
                            Connection::FilterUpdates if filter_updates.is_some() => {
                                described(switch(filter_updates == Some(true), c.name, toggle(shield::update::SETTING)), c.detail)
                            }
                            Connection::Downloads => described(switch(downloads, c.name, toggle(DOWNLOADS_SETTING)), c.detail),
                            _ => described(setting_row(c.name, view()), c.detail),
                        });
                        view().flex_col().child(group().children(rows)).child(note(settings_layout::CONNECTIONS_NOTE).pt_1())
                    })
                    .view(),
            )
            .child(captioned("Your data", "Files you downloaded stay in Downloads."))
            .child(
                group()
                    .children((!private).then(|| data_row("Export this profile's data", "As JSON", pill("Export…", move || export_profile(ui)).into_element())))
                    .child(data_row(
                        "Clear browsing history",
                        "Also site icons, zoom levels, protected sites and hidden elements",
                        super::clear_history_choice(ui, "Clear…"),
                    ))
                    .child(data_row(
                        "Clear the download list",
                        "",
                        confirmed(ui, "download list".to_owned(), "Clear", move || act(ui, |b| b.clear_downloads())),
                    ))
                    .child(data_row("Clear cookies and website data", "", confirmed(ui, "data".to_owned(), "Clear", clear_data)))
                    .child(data_row(
                        "Delete everything in this profile",
                        "Spaces, tabs, history, cookies, site data and site settings. Cookies and site data shared with another profile are deleted there too.",
                        confirmed(ui, "delete".to_owned(), "Delete", move || delete_profile_data(ui)),
                    )),
            )
        }
        Pane::Ai => body.child(view().pt_3().child(super::agent::full_access(ui))).child(view().pt_3().child(tarn_nsh_shared::assistant::settings_pane(
            super::assistant::Host(ui),
            ui.chat,
            ui.settings_folds,
            move |more| more.fold(ui.settings_folds, Fold::AgentControl, icons::CODE, None, move || super::agent::settings(ui)),
        ))),
        Pane::Extensions => body.child(view().pt_3().child(super::extensions::pane(ui))),
        Pane::Developer => super::devtools::pane(ui, body),
        Pane::Sync => body.child(view().pt_3().child(super::sync::pane(ui))),
    })
}

fn captioned(name: &str, caption: impl Into<String>) -> View {
    section_with(name, caption).pb_2()
}

pub(super) fn setting_row(name: &str, control: View) -> View {
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_x_3()
        .gap_y_1()
        .px_3()
        .py_2()
        .min_h(px(40.))
        .child(label(name.to_owned()).flex_1().min_w(px(160.)))
        .child(control)
}

fn options(names: &[&str]) -> Vec<(usize, String)> {
    names.iter().map(|n| n.to_string()).enumerate().collect()
}

fn set_tab_choice(ui: Ui, set: impl FnOnce(&mut Browser) -> bool) {
    let mut restart = false;
    act(ui, |b| restart = set(b));
    let windows = super::WINDOWS.with_borrow(Vec::clone);
    let count = windows.len();
    for window in windows {
        act(window, |b| b.apply_tab_choices(restart, count));
    }
}

fn link_pill(ui: Ui, name: &'static str, url: &'static str) -> impl IntoElement {
    pill(name, move || {
        ui.panel.set(Panel::None);
        act(ui, |b| {
            b.new_tab(url);
        });
    })
}
