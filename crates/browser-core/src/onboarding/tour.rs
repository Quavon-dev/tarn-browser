// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The first-run tour: five scenes that ask what most people set once, then either start
//! browsing or open every detail. Its Shield scene draws a sample page built into Tarn, so
//! nothing here makes a request.

use shield::ShieldLevel;
use store::Store;

use super::glide;
use super::import_step::{self, Kind};
use super::{Choices, Client, Flow, Follow, Source, Step, TabKeys, Target};
use crate::layout::TabPlacement;
use crate::theme::{Scheme, Selection, ThemeRef};
use crate::theme_library::{self, Tint};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scene {
    Hello,
    Bring,
    Look,
    Shield,
    Card,
}

/// Where the Bring scene's import stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bring {
    Unasked,
    /// The user cancelled the question, so Continue moves on without importing.
    Declined,
    Running,
    Done,
}

/// What Continue does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Proceed {
    Next,
    /// An import runs; Continue waits for it.
    Wait,
    /// Ask to import from this profile, then import.
    Ask(import::Source),
}

/// What the device is called in the tour's text.
pub const DEVICE: &str = if cfg!(target_os = "macos") {
    "Mac"
} else if cfg!(windows) {
    "PC"
} else {
    "device"
};

/// Each app's data stays in its own sandbox here, so the Bring scene imports nothing.
const SANDBOXED: bool = cfg!(any(target_os = "ios", target_os = "android"));

pub const WORDMARK: &str = "Tarn";
pub const SKIP: &str = "Skip";
pub const START_FRESH: &str = "Start fresh instead";
pub const EVERY_DETAIL: &str = "Set up every detail";
pub const SAMPLE_LABEL: &str = "trackers stopped on this sample page";

impl Scene {
    pub const ALL: [Scene; 5] = [Scene::Hello, Scene::Bring, Scene::Look, Scene::Shield, Scene::Card];

    pub fn index(self) -> usize {
        self as usize
    }

    /// Whether the brand, Skip and the progress dots show; the opening scene stands alone.
    pub fn chrome(self) -> bool {
        self != Scene::Hello
    }

    pub fn heading(self) -> &'static str {
        match self {
            Scene::Hello => WORDMARK,
            Scene::Bring => "Bring your things along.",
            Scene::Look => "Pick a look.",
            Scene::Shield => "Protection is already on.",
            Scene::Card => "Everything Tarn stops, kept in one place.",
        }
    }

    pub fn body(self) -> String {
        match self {
            Scene::Hello => "The calm, private browser.".to_owned(),
            Scene::Bring if SANDBOXED => {
                format!(
                    "Other apps keep their bookmarks and history to themselves on this {DEVICE}, so nothing is copied over. Pick the browser you know and Tarn sets itself up like it."
                )
            }
            Scene::Bring => format!("Tarn reads bookmarks, history and sign-ins straight from this {DEVICE}. Nothing is uploaded, ever."),
            Scene::Look => "You can change it any time, along with everything else, in Settings.".to_owned(),
            Scene::Shield => {
                format!("Trackers and ads stop before the page even loads. This sample page is built into Tarn, so nothing leaves your {DEVICE}.")
            }
            Scene::Card => String::new(),
        }
    }

    /// The primary button, which Return presses on desktop.
    pub fn primary(self) -> &'static str {
        match self {
            Scene::Hello => "Get Started",
            Scene::Bring | Scene::Look | Scene::Shield => "Continue",
            Scene::Card => "Start Browsing",
        }
    }
}

pub fn card_hint(client: Client) -> &'static str {
    if client == Client::Desktop { "Click the card to turn it over." } else { "Tap the card to turn it over." }
}

pub fn tabs_label(tabs: TabPlacement) -> &'static str {
    match tabs {
        TabPlacement::Side => "Tabs on the side",
        TabPlacement::Top => "Tabs on top",
        TabPlacement::Gestures => "Tabs behind the gestures bar",
    }
}

/// The trackers the sample page shows stopped at `level`; fixed, as the page is.
pub fn sample_stopped(level: ShieldLevel) -> u32 {
    match level {
        ShieldLevel::Standard => 47,
        ShieldLevel::Strict => 61,
        ShieldLevel::Lockdown => 74,
    }
}

/// What has the keyboard in the tour: nothing, the look card at an index of `Look::ALL`, or
/// another control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TourFocus {
    Nothing,
    Look(usize),
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArrowKey {
    Look(usize),
    Back,
}

/// What a plain Left or Right does in the tour while `scene` shows `Look::ALL[look]`.
pub fn arrow_key(key: &str, scene: Scene, focus: TourFocus, look: usize) -> Option<ArrowKey> {
    let at = match focus {
        TourFocus::Nothing => look,
        TourFocus::Look(ix) => ix,
        TourFocus::Other => return None,
    };
    if scene == Scene::Look
        && matches!(key, "left" | "right")
        && let Some(to) = crate::focus::arrow_choice(key, at, Look::ALL.len())
    {
        return Some(ArrowKey::Look(to));
    }
    (key == "left" && (scene != Scene::Look || at == 0)).then_some(ArrowKey::Back)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Look {
    Night,
    Daylight,
    Dusk,
}

/// The colours a look paints the tour with and its preview with, as `0xRRGGBB`, or
/// `0xRRGGBBAA` where a field says so.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LookColours {
    /// The stage's gradient, top to bottom.
    pub stage: [u32; 2],
    /// The two drifting lights behind the stage, then the low one.
    pub glow: [u32; 2],
    pub low_glow: u32,
    /// The three lights' opacity.
    pub lights: [f32; 3],
    /// The vignette's edge (RRGGBBAA).
    pub vignette: u32,
    pub text: u32,
    /// Secondary text (RRGGBBAA).
    pub muted: u32,
    /// Hairlines and borders (RRGGBBAA).
    pub line: u32,
    /// Glass panels' fill (RRGGBBAA).
    pub glass: u32,
    /// The primary button's fill and label.
    pub button: [u32; 2],
    /// The progress dots other than the current one, which takes `text` (RRGGBBAA).
    pub dots: u32,
    /// The preview window's gradient, top to bottom, its sidebar and its text.
    pub window: [u32; 2],
    pub side: u32,
    pub window_text: u32,
    /// The preview's lake from far to near.
    pub lake: [u32; 4],
}

/// The low light of the dark stages.
pub const DEEP_GLOW: u32 = 0x0e3a6e;

const DARK_STAGE: LookColours = LookColours {
    stage: [0x0b1a2e, 0x050b16],
    glow: [0x2f7fd6, 0x5aa8f0],
    low_glow: DEEP_GLOW,
    lights: [0.55, 0.28, 0.6],
    vignette: 0x00000059,
    text: 0xf3f7fc,
    muted: 0xe1ecfa9e,
    line: 0xffffff1a,
    glass: 0xffffff0e,
    button: [0xf3f7fc, 0x0b1a2e],
    dots: 0xffffff38,
    window: [0x0f1f35, 0x0a1626],
    side: 0x162a44,
    window_text: 0xe6eef8,
    lake: [0x2a5478, 0x4f8bb8, 0xe3f3fd, 0x8ed1f7],
};

const DUSK: [u32; 2] = [0x7a4fd6, 0xf08a6a];

impl Look {
    pub const ALL: [Look; 3] = [Look::Night, Look::Daylight, Look::Dusk];

    pub fn label(self) -> &'static str {
        match self {
            Look::Night => "Night",
            Look::Daylight => "Daylight",
            Look::Dusk => "Dusk",
        }
    }

    pub fn colours(self) -> LookColours {
        match self {
            Look::Night => DARK_STAGE,
            Look::Daylight => LookColours {
                stage: [0xf4f6f9, 0xe6ecf3],
                glow: [0x9cc4ee, 0xc9ddf3],
                low_glow: 0xb9d3ef,
                lights: [0.45; 3],
                vignette: 0x28466e1a,
                text: 0x14233a,
                muted: 0x14233a99,
                line: 0x14233a1a,
                glass: 0xffffff99,
                button: [0x14233a, 0xf6f8fb],
                dots: 0x14233a2e,
                window: [0xf6f1ec, 0xe9eef4],
                side: 0xefe9e3,
                window_text: 0x1d2a3a,
                lake: [0x9fb4c9, 0x6f93b8, 0x2b5b8c, 0x4f8bb8],
            },
            Look::Dusk => LookColours {
                stage: [0x1d1530, 0x0c0816],
                glow: DUSK,
                text: 0xf7f1fa,
                button: [0xf7f1fa, 0x0b1a2e],
                window: [0x2a2244, 0x4a2f4f],
                side: 0x2c2440,
                window_text: 0xf2e9f3,
                lake: [0x5d4a80, 0x8f72a6, 0xffd9c2, 0xf2a98a],
                ..DARK_STAGE
            },
        }
    }

    /// The glide's palette on a system whose appearance shows this look: Daylight's is light.
    pub fn glide_palette(self) -> glide::Palette {
        glide::Palette::of(self == Look::Daylight)
    }

    /// Whether the stage and the preview show stars.
    pub fn stars(self) -> bool {
        self != Look::Daylight
    }

    /// The Your Colours tint the look sets; Night and Daylight are built-in themes with none.
    pub fn tint(self) -> Option<Tint> {
        (self == Look::Dusk).then(|| Tint { colours: DUSK.to_vec(), light: false, ..Tint::default() })
    }

    /// The look the store shows now, if it is one of the three.
    pub fn current(store: &Store) -> Option<Look> {
        let selection = Selection::load(store);
        if selection.match_system {
            return None;
        }
        match selection.dark {
            ThemeRef::BuiltIn(_) if selection.dark == ThemeRef::DARK => Some(Look::Night),
            ThemeRef::BuiltIn(_) if selection.dark == ThemeRef::LIGHT => Some(Look::Daylight),
            ThemeRef::Stored(_) if theme_library::your_colours_active(store) && theme_library::your_colours(store) == Look::Dusk.tint() => Some(Look::Dusk),
            _ => None,
        }
    }

    /// Fixes the look: Match system off, the look's theme with its own accent.
    pub fn write(self, store: &Store, now: i64) -> Result<(), String> {
        theme_library::set_match_system(store, false)?;
        match self.tint() {
            Some(tint) => drop(theme_library::set_your_colours(store, &tint, now)?),
            None if self == Look::Daylight => theme_library::select(store, ThemeRef::LIGHT, Scheme::Light)?,
            None => theme_library::select(store, ThemeRef::DARK, Scheme::Dark)?,
        }
        crate::prefs::set_accent_choice(store, 0);
        Ok(())
    }
}

impl Choices {
    pub fn pick_look(&mut self, look: Look) {
        self.look = Some(look);
        self.tint = look.tint();
        self.light = look == Look::Daylight;
    }
}

/// A block of the sample article, top to bottom; heights in points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    Picture {
        height: u16,
    },
    Title(&'static str),
    Paragraph(&'static str),
    /// What Shield removes: its marker and height.
    Blocked {
        marker: &'static str,
        height: u16,
    },
}

pub const SAMPLE_HOST: &str = "themorningledger.example";

/// The picture's gradient, top to bottom: stops from 0 to 1 and `0xRRGGBB` colours.
pub const SAMPLE_PICTURE: [(f32, u32); 4] = [(0., 0x9cc9ec), (0.45, 0xd9ecf7), (0.46, 0x7aa7c9), (1., 0x3f6f99)];

pub const SAMPLE_PAGE: [Block; 8] = [
    Block::Picture { height: 96 },
    Block::Title("The clearest lakes in the Alps, measured"),
    Block::Paragraph("Visibility of up to fourteen metres this autumn, and a reason as simple as it is surprising."),
    Block::Blocked { marker: "ADVERTISEMENT", height: 64 },
    Block::Paragraph("The survey ran for three summers and compared samples from twenty-six lakes against records going back to the 1970s."),
    Block::Blocked { marker: "SPONSORED", height: 90 },
    Block::Paragraph("Along the shore, fishermen noticed it first. The water, they said, had turned the colour of glass."),
    Block::Paragraph("Scientists credit stricter rules on run-off, and a decade of quieter summers."),
];

/// The sample page's sides, as `article_svg` draws it.
pub const ARTICLE: (u32, u32) = (420, 400);

/// The sample article as SVG at `gone`, how far each blocked block has left, from 0 to 1.
pub fn article_svg(gone: [f32; 2]) -> String {
    let (w, h) = ARTICLE;
    let esc = |t: &str| t.replace('&', "&amp;").replace('<', "&lt;");
    let mut out = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}"><defs><clipPath id="page"><rect width="{w}" height="{h}" rx="14"/></clipPath><pattern id="stripes" width="16" height="16" patternUnits="userSpaceOnUse" patternTransform="rotate(45)"><rect width="8" height="16" fill="#eceae6"/><rect x="8" width="8" height="16" fill="#e6e3de"/></pattern><linearGradient id="sky" x1="0" y1="0" x2="0" y2="1">{}</linearGradient></defs><g clip-path="url(#page)"><rect width="{w}" height="{h}" fill="#fbfaf8"/><rect y="33" width="{w}" height="1" fill="#eeeeee"/>"##,
        SAMPLE_PICTURE.iter().map(|(at, c)| format!(r##"<stop offset="{at}" stop-color="#{c:06x}"/>"##)).collect::<String>()
    );
    for ix in 0..3 {
        out += &format!(r##"<circle cx="{}" cy="17" r="3.5" fill="#e3e1dd"/>"##, 15.5 + ix as f32 * 13.);
    }
    let host_w = SAMPLE_HOST.len() as f32 * 5.6 + 20.;
    out += &format!(
        r##"<rect x="61" y="7.5" width="{host_w}" height="19" rx="6" fill="#f1efeb"/><text x="71" y="21" font-family="SF Pro Text, Helvetica Neue, sans-serif" font-size="11" fill="#8a93a0">{}</text>"##,
        SAMPLE_HOST
    );
    let wrap = |text: &str, per_line: usize| {
        let mut lines: Vec<String> = vec![String::new()];
        for word in text.split(' ') {
            let line = lines.last_mut().expect("one line at least");
            if !line.is_empty() && line.len() + 1 + word.len() > per_line {
                lines.push(word.to_owned());
            } else {
                if !line.is_empty() {
                    line.push(' ');
                }
                line.push_str(word);
            }
        }
        lines
    };
    let serif = "New York, Georgia, serif";
    let (mut y, mut gap, mut blocked) = (54., 0., 0);
    for block in SAMPLE_PAGE {
        match block {
            Block::Picture { height } => {
                out += &format!(r##"<rect x="24" y="{y}" width="372" height="{height}" rx="8" fill="url(#sky)"/>"##);
                y += f32::from(height);
                gap = 14.;
            }
            Block::Title(text) => {
                y += gap;
                for line in wrap(text, 31) {
                    out += &format!(
                        r##"<text x="24" y="{}" font-family="{serif}" font-size="22" font-weight="bold" fill="#1d2430">{}</text>"##,
                        y + 20.,
                        esc(&line)
                    );
                    y += 26.4;
                }
                gap = 10.;
            }
            Block::Paragraph(text) => {
                y += gap;
                for line in wrap(text, 62) {
                    out += &format!(r##"<text x="24" y="{}" font-family="{serif}" font-size="12.5" fill="#4a5260">{}</text>"##, y + 14.5, esc(&line));
                    y += 20.;
                }
                gap = 9.;
            }
            Block::Blocked { marker, height } => {
                let t = gone[blocked.min(1)];
                blocked += 1;
                let eased = glide::ease_in_out(t);
                let margin = 12. * (1. - eased);
                y += gap.max(margin);
                let shown = f32::from(height) * (1. - eased);
                let opacity = (1. - t / (0.5 / 0.7)).max(0.);
                if shown > 0.5 {
                    out += &format!(
                        r##"<g opacity="{opacity}"><svg x="24" y="{y}" width="372" height="{shown}"><rect width="372" height="{shown}" rx="8" fill="url(#stripes)"/><text x="186" y="{}" text-anchor="middle" font-family="SF Pro Text, Helvetica Neue, sans-serif" font-size="10" font-weight="bold" letter-spacing="1.2" fill="#000000" fill-opacity="0.35">{marker}</text></svg></g>"##,
                        f32::from(height) / 2. + 3.5 - (f32::from(height) - shown) / 2.
                    );
                }
                y += shown;
                gap = margin;
            }
        }
    }
    out + "</g></svg>"
}

impl Flow {
    /// The tour scene showing; `None` once setup shows every detail.
    pub fn scene(&self) -> Option<Scene> {
        self.scene
    }

    /// The look the Look scene shows chosen: the one picked, else the one matching the system's
    /// appearance, which is written only once picked.
    pub fn shown_look(&self, system_light: bool) -> Look {
        self.choices.look.unwrap_or(if system_light { Look::Daylight } else { Look::Night })
    }

    /// Jumps to `scene`, as a progress dot does.
    pub fn go<K: TabKeys>(&mut self, t: &Target<K>, scene: Scene) {
        self.sync_shield(t);
        self.scene = Some(scene);
        self.moved(t, 0);
    }

    /// Picks the browser to come from; another one asks again. While an import runs the pick
    /// stays, so the counts shown are the picked browser's.
    pub fn pick_source<K: TabKeys>(&mut self, t: &Target<K>, source: Source) -> Follow {
        self.pick_browser(t, source, None)
    }

    /// Picks `source`, and of the browsers it stands for `only` this one.
    pub fn pick_browser<K: TabKeys>(&mut self, t: &Target<K>, source: Source, only: Option<import::Browser>) -> Follow {
        if !self.can_pick_source() {
            return Follow::default();
        }
        if !self.picked(source, only) {
            self.bring = Bring::Unasked;
        }
        self.only = only;
        self.choose(t, |c| c.pick_source(source))
    }

    /// "Match system" beside the looks: the themes chosen before the scene, taking turns with the
    /// system's appearance.
    pub fn match_system<K: TabKeys>(&mut self, t: &Target<K>) -> Follow {
        let tint = self.entered.tint.clone();
        let mut follow = self.choose(t, |c| (c.look, c.tint) = (None, tint));
        if follow.error.is_none() && !Selection::load(t.store).match_system {
            follow.theme = true;
            follow.error = theme_library::set_match_system(t.store, true).err();
        }
        follow
    }

    pub fn picked(&self, source: Source, only: Option<import::Browser>) -> bool {
        (self.choices.source, self.only) == (Some(source), only)
    }

    fn can_pick_source(&self) -> bool {
        self.bring != Bring::Running
    }

    pub fn bring(&self) -> Bring {
        self.bring
    }

    pub fn set_bring(&mut self, bring: Bring) {
        self.bring = bring;
    }

    /// An import that ended shows its counts and Continue moves on; one that failed asks again.
    pub fn import_ended(&mut self, imported: bool) {
        self.bring = if imported { Bring::Done } else { Bring::Unasked };
    }

    /// On the Bring scene the first Continue asks to import from the picked browser; once the
    /// question is answered, Cancel included, Continue moves on.
    pub fn proceed(&self) -> Proceed {
        match (self.scene, self.bring) {
            (Some(Scene::Bring), Bring::Running) => Proceed::Wait,
            (Some(Scene::Bring), Bring::Unasked) => self.import_from().cloned().map_or(Proceed::Next, Proceed::Ask),
            _ => Proceed::Next,
        }
    }

    /// "Start fresh instead": Tarn's own layout, nothing imported, on to the looks.
    pub fn start_fresh<K: TabKeys>(&mut self, t: &Target<K>) -> Follow {
        if !self.can_pick_source() {
            return Follow::default();
        }
        let follow = self.pick_source(t, Source::Fresh);
        if follow.error.is_none() {
            self.go(t, Scene::Look);
        }
        follow
    }

    /// The profile Continue imports from on the Bring scene, where the picked browser has one here.
    pub fn import_from(&self) -> Option<&import::Source> {
        let source = self.choices.source.filter(|_| self.importable && self.client != Client::Phone)?;
        self.found.iter().find(|found| source.browsers().contains(&found.browser) && self.only.is_none_or(|only| only == found.browser))
    }

    /// What the Bring scene says when the browser picked has nothing Continue could import here,
    /// so picking it only takes its layout.
    pub fn bring_note(&self) -> Option<String> {
        let source = self.choices.source.filter(|s| *s != Source::Fresh && self.importable && self.client != Client::Phone)?;
        if self.import_from().is_some() {
            return None;
        }
        Some(if source.browsers().is_empty() {
            format!("Tarn can't import from {} yet, so Continue only takes its layout.", source.label())
        } else {
            format!("No {} profile was found on this {DEVICE}, so Continue only takes its layout.", self.only.map_or(source.label(), import::Browser::name))
        })
    }

    /// What the Bring scene's sheet lists; empty, and the sheet hidden, where nothing can be imported.
    pub fn bring_kinds(&self) -> Vec<Kind> {
        match (self.import_from(), self.choices.source) {
            (Some(_), Some(source)) => import_step::kinds(source),
            _ => Vec::new(),
        }
    }

    /// Whether the Look scene offers tabs on the side or on top; a phone has no such choice.
    pub fn offers_tabs(&self) -> bool {
        super::applies(Step::Tabs, self.client, true)
    }

    /// Ends setup with every choice kept; each scene wrote its own as it was picked.
    pub fn start_browsing<K: TabKeys>(&mut self, t: &Target<K>) -> Follow {
        self.sync_shield(t);
        self.close(t)
    }

    /// Leaves the tour for the step setup, which asks only what the tour did not.
    pub fn every_detail<K: TabKeys>(&mut self, t: &Target<K>) {
        self.sync_shield(t);
        self.scene = None;
        self.rebuild_steps();
        self.moved(t, 0);
    }

    pub(super) fn next_scene<K: TabKeys>(&mut self, t: &Target<K>, scene: Scene) -> Follow {
        match Scene::ALL.get(scene.index() + 1) {
            Some(next) => {
                self.go(t, *next);
                Follow::default()
            }
            None => self.start_browsing(t),
        }
    }

    /// Writes what the scene changed since `before`. Shield is left to the shell, whose path asks
    /// before Lockdown wipes site data.
    fn write_scene<K: TabKeys>(&self, t: &Target<K>, before: &Choices) -> Follow {
        let mut follow = Follow::default();
        let c = &self.choices;
        let mut written = Ok(());
        if c.source != before.source {
            written = written.and(c.write(t, Step::Source, self.client, &mut follow));
        } else if c.tabs != before.tabs && self.offers_tabs() {
            written = written.and(c.write(t, Step::Tabs, self.client, &mut follow));
        }
        if c.look != before.look {
            follow.theme = true;
            written = written.and(match c.look {
                Some(look) => look.write(t.store, t.now),
                None => {
                    let (selection, accent) = &self.colours_before;
                    crate::prefs::set_accent_choice(t.store, *accent);
                    selection.save(t.store).map_err(|e| e.to_string())
                }
            });
        }
        if c.engine != before.engine {
            written = written.and(c.write(t, Step::Search, self.client, &mut follow));
        }
        if c.shield != before.shield {
            written = written.and(c.write(t, Step::Shield, self.client, &mut follow));
        }
        if let Err(e) = written {
            follow.error = Some(e);
        }
        follow
    }

    pub(super) fn choose_in_scene<K: TabKeys>(&mut self, t: &Target<K>, before: &Choices) -> Follow {
        let follow = self.write_scene(t, before);
        if follow.error.is_some() {
            self.reload(t);
        }
        self.rebuild_steps();
        follow
    }

    /// Skip (Esc): the scene goes back to how it was when it opened, then setup ends.
    pub(super) fn skip_tour<K: TabKeys>(&mut self, t: &Target<K>) -> Follow {
        self.sync_shield(t);
        self.entered.shield = self.choices.shield;
        let staged = std::mem::replace(&mut self.choices, self.entered.clone());
        let picked = staged.look != self.entered.look || Selection::load(t.store) != self.colours_before.0;
        self.choices.look = staged.look;
        let mut follow = self.write_scene(t, &staged);
        self.choices.look = self.entered.look;
        if picked && follow.error.is_none() {
            follow.theme = true;
            let (selection, accent) = &self.colours_before;
            crate::prefs::set_accent_choice(t.store, *accent);
            if let Err(e) = selection.save(t.store) {
                follow.error = Some(e.to_string());
            }
        }
        if follow.error.is_some() {
            self.choices = staged;
            return follow;
        }
        self.rebuild_steps();
        follow.merge(self.close(t));
        follow
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::onboarding::tests::{Keys, target};
    use crate::onboarding::{begin, needed, take_intro};

    #[test]
    fn left_goes_back_only_from_the_first_look_or_no_control() {
        use TourFocus::*;
        assert_eq!(arrow_key("left", Scene::Look, Nothing, 0), Some(ArrowKey::Back));
        assert_eq!(arrow_key("left", Scene::Look, Nothing, 1), Some(ArrowKey::Look(0)));
        assert_eq!(arrow_key("right", Scene::Look, Nothing, 0), Some(ArrowKey::Look(1)));
        assert_eq!(arrow_key("right", Scene::Look, Nothing, 2), None);
        assert_eq!(arrow_key("left", Scene::Look, Look(0), 1), Some(ArrowKey::Back));
        assert_eq!(arrow_key("left", Scene::Look, Look(1), 0), Some(ArrowKey::Look(0)));
        assert_eq!(arrow_key("right", Scene::Look, Look(2), 2), None);
        assert_eq!(arrow_key("left", Scene::Look, Other, 0), None);
        assert_eq!(arrow_key("left", Scene::Shield, Nothing, 0), Some(ArrowKey::Back));
        assert_eq!(arrow_key("left", Scene::Shield, Other, 0), None);
        assert_eq!(arrow_key("right", Scene::Shield, Nothing, 0), None);
        assert_eq!(arrow_key("up", Scene::Look, Nothing, 1), None);
    }

    fn tour(store: &Store, client: Client) -> (Target<'_, Keys>, Flow) {
        let t = target(store);
        crate::onboarding::FRESH.iter().for_each(|(key, value)| store.set_setting(key, value).unwrap());
        assert!(take_intro(store), "a new install plays the glide before Hello");
        let brave = import::Source { browser: import::Browser::Brave, label: String::new(), dir: "/b".into() };
        let flow = Flow::new(&t, client, vec![brave], true);
        (t, flow)
    }

    #[test]
    fn scenes_run_in_order_within_their_bounds() {
        let store = Store::open_in_memory().unwrap();
        let (t, mut f) = tour(&store, Client::Desktop);
        assert_eq!(f.scene(), Some(Scene::Hello));
        begin(&store).unwrap();
        assert!(!take_intro(&store), "Set Up Tarn Again starts at Hello without the glide");
        assert_eq!(Flow::new(&t, Client::Desktop, Vec::new(), false).scene(), Some(Scene::Hello));
        f.back(&t);
        assert_eq!(f.scene(), Some(Scene::Hello), "Back stops at the first scene");
        for scene in &Scene::ALL[1..] {
            assert_eq!(f.next(&t), Follow::default());
            assert_eq!(f.scene(), Some(*scene));
        }
        f.back(&t);
        assert_eq!(f.scene(), Some(Scene::Shield));
        f.go(&t, Scene::Bring);
        assert_eq!(f.scene(), Some(Scene::Bring));
        f.go(&t, Scene::Card);
        assert!(f.next(&t).finished && !needed(&store), "Return on the card starts browsing");
        assert_eq!(Scene::ALL.map(Scene::primary), ["Get Started", "Continue", "Continue", "Continue", "Start Browsing"]);
        assert!(Scene::Shield.body().ends_with(&format!("leaves your {DEVICE}.")));
        assert_eq!(Scene::Bring.body().contains("nothing is copied over"), SANDBOXED, "the Bring scene promises an import only where one can run");
        assert!(!Scene::Hello.chrome() && Scene::Card.chrome());
    }

    #[test]
    fn no_pick_keeps_following_the_system() {
        let store = Store::open_in_memory().unwrap();
        let (t, mut f) = tour(&store, Client::Desktop);
        f.go(&t, Scene::Look);
        assert_eq!(f.choices.look, None);
        assert_eq!((f.shown_look(true), f.shown_look(false)), (Look::Daylight, Look::Night));
        f.next(&t);
        f.go(&t, Scene::Card);
        assert!(f.start_browsing(&t).finished);
        assert!(Selection::load(&store).match_system, "Continue and Start Browsing without a pick write nothing");
    }

    #[test]
    fn each_pick_fixes_its_look() {
        let store = Store::open_in_memory().unwrap();
        let (t, mut f) = tour(&store, Client::Desktop);
        f.go(&t, Scene::Look);
        crate::prefs::set_accent_choice(&store, 3);
        let shows = |store: &Store, theme: &ThemeRef| {
            let s = Selection::load(store);
            !s.match_system && s.active(true) == theme && s.active(false) == theme
        };
        let follow = f.choose(&t, |c| c.pick_look(Look::Dusk));
        assert!(follow.theme && follow.error.is_none());
        assert_eq!(theme_library::your_colours(&store), Some(Tint { colours: vec![0x7a4fd6, 0xf08a6a], intensity: 60, angle: 135, light: false }));
        let dusk = Selection::load(&store).dark;
        assert!(theme_library::your_colours_active(&store) && shows(&store, &dusk) && crate::prefs::accent_choice(&store) == 0);
        assert_eq!((Look::current(&store), f.shown_look(true)), (Some(Look::Dusk), Look::Dusk));
        f.choose(&t, |c| c.pick_look(Look::Daylight));
        assert!(shows(&store, &ThemeRef::LIGHT) && f.choices.tint.is_none());
        assert_eq!(Look::current(&store), Some(Look::Daylight));
        theme_library::set_match_system(&store, true).unwrap();
        f.choose(&t, |c| c.pick_look(Look::Night));
        assert!(shows(&store, &ThemeRef::DARK) && !theme_library::your_colours_active(&store), "Night is Tarn dark with no tint");
        assert_eq!(Look::Dusk.colours().glow, [0x7a4fd6, 0xf08a6a]);
        f.choose(&t, |c| c.tabs = TabPlacement::Top);
        assert_eq!(TabPlacement::load(&store), TabPlacement::Top);
        let mut phone = Flow::new(&t, Client::Phone, Vec::new(), false);
        assert!(!phone.offers_tabs());
        phone.go(&t, Scene::Look);
        assert!(!phone.choose(&t, |c| c.tabs = TabPlacement::Side).tabs, "a phone writes no tab placement");
    }

    #[test]
    fn every_detail_asks_only_what_the_tour_did_not() {
        let answered = [Step::Source, Step::Import, Step::Tabs, Step::Shield];
        for client in [Client::Desktop, Client::Tablet, Client::Phone] {
            let store = Store::open_in_memory().unwrap();
            let (t, mut f) = tour(&store, client);
            f.go(&t, Scene::Card);
            f.every_detail(&t);
            assert_eq!(f.scene(), None);
            assert!(!f.steps.iter().any(|s| answered.contains(s)), "{client:?}");
            assert_eq!(f.steps.last(), Some(&Step::Ready));
            assert_eq!(f.steps.contains(&Step::CtrlTab), client == Client::Desktop);
            assert_eq!(f.steps.contains(&Step::Frame), client != Client::Phone);
            f.back(&t);
            assert_eq!(f.scene(), Some(Scene::Card), "Back from the first step returns to the card");
        }
        let store = Store::open_in_memory().unwrap();
        let (t, mut f) = tour(&store, Client::Desktop);
        f.go(&t, Scene::Look);
        f.choose(&t, |c| c.tabs = TabPlacement::Top);
        f.every_detail(&t);
        assert!(!f.steps.contains(&Step::Address), "the address field moves only beside side tabs");
    }

    #[test]
    fn continue_asks_once_and_the_pick_holds_while_importing() {
        let store = Store::open_in_memory().unwrap();
        let (t, mut f) = tour(&store, Client::Desktop);
        assert_eq!(f.proceed(), Proceed::Next, "Hello has nothing to import");
        f.next(&t);
        assert_eq!(f.proceed(), Proceed::Next, "nothing picked");
        f.pick_source(&t, Source::BraveOrEdge);
        let brave = f.import_from().cloned().unwrap();
        assert_eq!(f.proceed(), Proceed::Ask(brave.clone()));
        f.set_bring(Bring::Declined);
        assert_eq!(f.proceed(), Proceed::Next, "after Cancel, Continue moves on");
        f.pick_source(&t, Source::BraveOrEdge);
        assert_eq!(f.proceed(), Proceed::Next, "the same browser does not ask again");
        f.pick_source(&t, Source::Chrome);
        f.pick_source(&t, Source::BraveOrEdge);
        assert_eq!(f.proceed(), Proceed::Ask(brave), "another browser asks again");
        f.set_bring(Bring::Running);
        assert_eq!(f.proceed(), Proceed::Wait);
        assert!(!f.can_pick_source());
        f.pick_source(&t, Source::Chrome);
        assert!(f.start_fresh(&t).error.is_none());
        assert_eq!((f.choices.source, f.scene()), (Some(Source::BraveOrEdge), Some(Scene::Bring)), "no other browser while importing");
        f.import_ended(false);
        assert_eq!(f.proceed(), Proceed::Ask(f.import_from().cloned().unwrap()), "a failed import asks again");
        f.import_ended(true);
        assert_eq!(f.proceed(), Proceed::Next);
        f.pick_source(&t, Source::Chrome);
        assert_eq!(f.bring(), Bring::Unasked);
    }

    #[test]
    fn bring_says_when_the_browser_picked_has_nothing_to_import() {
        let store = Store::open_in_memory().unwrap();
        let (t, mut f) = tour(&store, Client::Desktop);
        f.next(&t);
        assert_eq!(f.bring_note(), None, "nothing picked");
        f.pick_source(&t, Source::Firefox);
        assert!(f.import_from().is_none());
        assert_eq!(f.bring_note().as_deref(), Some(format!("No Firefox profile was found on this {DEVICE}, so Continue only takes its layout.").as_str()));
        f.pick_source(&t, Source::Zen);
        assert_eq!(f.bring_note().as_deref(), Some("Tarn can't import from Zen yet, so Continue only takes its layout."));
        f.pick_source(&t, Source::BraveOrEdge);
        assert_eq!(f.bring_note(), None, "a Brave profile was found, so Continue asks before importing");
        let mut phone = Flow::new(&t, Client::Phone, Vec::new(), true);
        phone.go(&t, Scene::Bring);
        phone.pick_source(&t, Source::Chrome);
        assert_eq!(phone.bring_note(), None, "a phone offers no import, so picking is only a layout");
        let mut sandboxed = Flow::new(&t, Client::Desktop, Vec::new(), false);
        sandboxed.go(&t, Scene::Bring);
        sandboxed.pick_source(&t, Source::Chrome);
        assert_eq!(sandboxed.bring_note(), None, "where import is not offered the scene never promised one");
    }

    #[test]
    fn brave_and_edge_are_picked_apart() {
        use import::Browser;
        let store = Store::open_in_memory().unwrap();
        let (t, mut f) = tour(&store, Client::Desktop);
        f.next(&t);
        f.pick_browser(&t, Source::BraveOrEdge, Some(Browser::Brave));
        assert_eq!(f.import_from().map(|s| s.browser), Some(Browser::Brave));
        f.set_bring(Bring::Declined);
        f.pick_browser(&t, Source::BraveOrEdge, Some(Browser::Edge));
        assert_eq!((f.bring(), f.picked(Source::BraveOrEdge, Some(Browser::Brave))), (Bring::Unasked, false));
        assert!(f.import_from().is_none(), "Brave's profile is not Edge's");
        assert_eq!(f.bring_note().as_deref(), Some(format!("No Edge profile was found on this {DEVICE}, so Continue only takes its layout.").as_str()));
        f.pick_source(&t, Source::BraveOrEdge);
        assert_eq!(f.import_from().map(|s| s.browser), Some(Browser::Brave), "the plain pick takes either");
    }

    #[test]
    fn start_browsing_keeps_every_choice() {
        let store = Store::open_in_memory().unwrap();
        let (t, mut f) = tour(&store, Client::Desktop);
        f.next(&t);
        assert!(f.bring_kinds().is_empty() && f.import_from().is_none(), "nothing picked, nothing to import");
        assert!(f.pick_source(&t, Source::Chrome).tabs);
        assert!(f.bring_kinds().is_empty(), "no Chrome profile was found");
        f.pick_source(&t, Source::BraveOrEdge);
        assert_eq!(f.import_from().map(|s| s.browser), Some(import::Browser::Brave));
        assert_eq!(f.bring_kinds()[..2], [Kind::Bookmarks, Kind::History]);
        f.next(&t);
        f.choose(&t, |c| c.pick_look(Look::Daylight));
        f.next(&t);
        let follow = f.choose(&t, |c| c.shield = ShieldLevel::Strict);
        assert_eq!(follow.shield, Some(ShieldLevel::Strict), "the shell sets the level through its own path");
        store.set_profile_shield_level(t.profile, ShieldLevel::Strict).unwrap();
        f.next(&t);
        assert!(f.start_browsing(&t).finished && !needed(&store));
        let now = Choices::current(&t);
        assert_eq!((now.tabs, now.look, now.shield), (TabPlacement::Top, Some(Look::Daylight), ShieldLevel::Strict));
        assert!(!Selection::load(&store).match_system);
        let store = Store::open_in_memory().unwrap();
        let (t, mut f) = tour(&store, Client::Desktop);
        f.next(&t);
        f.start_fresh(&t);
        assert_eq!((f.scene(), f.choices.source, TabPlacement::load(&store)), (Some(Scene::Look), Some(Source::Fresh), TabPlacement::Side));
    }

    #[test]
    fn daylight_is_the_light_stage() {
        let day = Look::Daylight.colours();
        assert_eq!((day.stage, day.text, day.button), ([0xf4f6f9, 0xe6ecf3], 0x14233a, [0x14233a, 0xf6f8fb]));
        assert_eq!((day.low_glow, day.muted, day.dots), (0xb9d3ef, 0x14233a99, 0x14233a2e));
        assert_eq!(Look::Daylight.glide_palette(), glide::DAY);
        for look in [Look::Night, Look::Dusk] {
            let c = look.colours();
            assert_eq!((c.low_glow, c.muted, c.button[1], c.lights), (DEEP_GLOW, 0xe1ecfa9e, 0x0b1a2e, [0.55, 0.28, 0.6]), "{look:?}");
            assert_eq!(c.button[0], c.text, "{look:?}");
            assert_eq!(look.glide_palette(), glide::NIGHT);
            assert!(look.stars() && !Look::Daylight.stars());
        }
    }

    #[test]
    fn the_sample_article_loses_its_blocks() {
        let (before, after) = (article_svg([0.; 2]), article_svg([1.; 2]));
        assert!(before.contains("ADVERTISEMENT") && before.contains("SPONSORED"));
        assert!(!after.contains("ADVERTISEMENT") && !after.contains("SPONSORED"));
        assert!(after.contains(SAMPLE_HOST));
    }

    #[test]
    fn the_sample_page_stops_a_fixed_count_per_level() {
        assert_eq!([ShieldLevel::Standard, ShieldLevel::Strict, ShieldLevel::Lockdown].map(sample_stopped), [47, 61, 74]);
        assert_eq!(SAMPLE_PAGE.iter().filter(|b| matches!(b, Block::Blocked { .. })).count(), 2);
        assert_eq!(SAMPLE_LABEL, "trackers stopped on this sample page");
    }

    #[test]
    fn match_system_follows_it_again_and_skip_undoes_that_and_the_engine() {
        let store = Store::open_in_memory().unwrap();
        let (t, mut f) = tour(&store, Client::Desktop);
        f.go(&t, Scene::Look);
        f.choose(&t, |c| c.pick_look(Look::Dusk));
        assert!(!Selection::load(&store).match_system && theme_library::your_colours_active(&store));
        assert!(f.match_system(&t).theme);
        assert_eq!(Selection::load(&store), Selection { dark: ThemeRef::DARK, light: ThemeRef::LIGHT, match_system: true });
        assert_eq!((f.choices.look, f.choices.tint.clone()), (None, None));

        f.choose(&t, |c| c.pick_look(Look::Daylight));
        f.go(&t, Scene::Look);
        assert!(f.match_system(&t).theme);
        assert_eq!(Selection::load(&store), Selection { dark: ThemeRef::DARK, light: ThemeRef::LIGHT, match_system: true });
        f.go(&t, Scene::Shield);
        assert_eq!(f.choose(&t, |c| c.engine = 3), Follow::default());
        let engine = || store.setting(&crate::command::engine_key(false, t.profile)).unwrap();
        assert_eq!(engine().as_deref(), Some(crate::command::ENGINES[3].name));
        f.skip(&t);
        assert_eq!(engine().as_deref(), Some(crate::command::ENGINES[0].name));

        theme_library::set_match_system(&store, false).unwrap();
        let mut f = Flow::new(&t, Client::Desktop, Vec::new(), false);
        f.go(&t, Scene::Look);
        f.match_system(&t);
        assert!(f.skip(&t).theme && !Selection::load(&store).match_system);
    }

    #[test]
    fn skip_after_a_pick_puts_back_an_older_install_s_look_and_accent() {
        let store = Store::open_in_memory().unwrap();
        let t = target(&store);
        crate::prefs::set_accent_choice(&store, 3);
        begin(&store).unwrap();
        let selection = Selection::load(&store);
        assert!(!selection.match_system, "an install from before keeps Match system off");
        let mut f = Flow::new(&t, Client::Desktop, Vec::new(), false);
        f.go(&t, Scene::Look);
        f.choose(&t, |c| c.pick_look(Look::Dusk));
        assert!(f.skip(&t).finished);
        assert_eq!(Selection::load(&store), selection);
        assert_eq!(crate::prefs::accent_choice(&store), 3, "Skip keeps the accent picked before setup");
    }

    #[test]
    fn skip_from_any_scene_ends_setup_with_the_defaults() {
        for scene in Scene::ALL {
            let store = Store::open_in_memory().unwrap();
            let (t, mut f) = tour(&store, Client::Desktop);
            let before = Choices::current(&t);
            let selection = Selection::load(&store);
            f.go(&t, scene);
            match scene {
                Scene::Bring => drop(f.pick_source(&t, Source::Chrome)),
                Scene::Look => drop(f.choose(&t, |c| c.pick_look(Look::Dusk))),
                Scene::Shield => drop(f.choose(&t, |c| c.shield = ShieldLevel::Lockdown)),
                _ => {}
            }
            let follow = f.skip(&t);
            assert!(follow.finished && follow.error.is_none() && follow.shield.is_none(), "{scene:?}");
            assert!(!needed(&store));
            assert_eq!(Choices::current(&t), before, "{scene:?}");
            assert_eq!(Selection::load(&store), selection, "{scene:?}");
            assert!(selection.match_system, "Skip leaves Match system on");
        }
    }
}
