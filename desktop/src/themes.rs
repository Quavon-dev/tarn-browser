//! The theme in use: which one shows, what its tokens become on this shell's surfaces, and what
//! security surfaces may take from it (threat model S29). Which theme applies, whether its text
//! reads and which fill is safe are the core's decisions; the views only ask for a `Palette`.

pub mod library;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use browser_core::backdrop::Scene;
use browser_core::effects::Style;
use browser_core::theme::{self, Active, Backing, Glass, Scheme, ThemeRef, Tokens};
use browser_core::theme_library as core_library;
use rune::{Color, El};

use crate::design::{self, Palette};
use crate::state::{State, Theme};

/// How see-through the glass is, in the core's percent; it steps down where text would not read.
const FROSTED: u8 = 35;
const CLEAR: u8 = 75;

/// One theme as drawn.
pub struct Shown {
    pub active: Active,
    pub scene: Scene,
    pub effect: Style,
    pub effect_notice: Option<String>,
    /// Tarn's own theme, which this shell draws in its own design tokens.
    pub plain: bool,
}

type Key = (Scheme, Option<ThemeRef>);

#[derive(Default)]
pub struct Themes {
    /// Shift was held at launch: Tarn's own theme shows, without website styles, until it quits.
    pub safe: bool,
    shown: RefCell<Vec<(Key, Rc<Shown>)>>,
    /// The appearance chosen or taken from the system, whatever a space shows, and the one the
    /// profiles' website styles were last read for.
    dark: Cell<bool>,
    styled: Cell<Option<bool>>,
    pub pane: library::Pane,
}

fn scheme(dark: bool) -> Scheme {
    if dark { Scheme::Dark } else { Scheme::Light }
}

/// The appearance a profile from Tarn's earlier shell starts in: the one of its theme when that
/// theme showed whatever the system's appearance was.
pub fn first_appearance(disk: &store::Store) -> Theme {
    if disk.setting(theme::MATCH_SYSTEM_SETTING).ok().flatten().as_deref() != Some("off") {
        return Theme::System;
    }
    match core_library::current(disk, false, false).parsed.meta.scheme {
        Scheme::Dark => Theme::Dark,
        Scheme::Light => Theme::Light,
    }
}

impl State {
    /// Whether the window draws dark: the user's choice, else the system's; a space with a theme of
    /// its own shows in that theme's appearance.
    pub fn draws_dark(&self, system: bool) -> bool {
        let chosen = match self.theme {
            Theme::Light => false,
            Theme::Dark => true,
            Theme::System => self.dark.unwrap_or(system),
        };
        self.themes.dark.set(chosen);
        match self.space_theme() {
            Some(_) => self.shown_theme(chosen).active.parsed.meta.scheme == Scheme::Dark,
            None => chosen,
        }
    }

    fn space_theme(&self) -> Option<ThemeRef> {
        core_library::space_pick(self.model.current_space()).filter(|_| !self.themes.safe)
    }

    /// The theme for one appearance, read once and kept until `theme_changed`.
    pub fn shown_theme(&self, dark: bool) -> Rc<Shown> {
        let key = (scheme(dark), self.space_theme());
        if let Some((_, shown)) = self.themes.shown.borrow().iter().find(|(k, _)| *k == key) {
            return shown.clone();
        }
        let (disk, safe) = (&self.core.disk, self.themes.safe);
        let active = core_library::for_space(disk, key.1.as_ref(), safe).unwrap_or_else(|| core_library::for_scheme(disk, key.0, safe));
        let effect = core_library::search_effect(disk, &active);
        let plain = [ThemeRef::DARK, ThemeRef::LIGHT].contains(&active.id);
        // The start page of this shell's own design is bare; the other themes bring theirs.
        let bare = plain && core_library::backdrop_choice(disk) == core_library::BackdropChoice::Theme;
        let shown = Rc::new(Shown {
            scene: if bare { Scene::default() } else { core_library::scene(disk, &active) },
            plain,
            effect: effect.style,
            effect_notice: effect.notice,
            active,
        });
        self.themes.shown.borrow_mut().push((key, shown.clone()));
        shown
    }

    fn tokens(&self, shown: &Shown) -> Tokens {
        browser_core::prefs::accented(shown.active.parsed.tokens, &self.core.disk)
    }

    /// The window's colours in the theme in use, with the user's accent.
    pub fn palette(&self, dark: bool) -> Palette {
        let shown = self.shown_theme(dark);
        if shown.plain {
            return design::palette(dark).accented(browser_core::prefs::accent(&self.core.disk));
        }
        design::themed(&self.tokens(&shown), dark)
    }

    /// `palette` for what sits on the window's glass.
    pub fn glass_palette(&self, dark: bool, glass: bool) -> Palette {
        self.palette(dark).on_glass(glass && self.shown_theme(dark).plain)
    }

    /// The colours of security UI (S29): Tarn's own for the appearance, which no theme, space or
    /// accent reaches, on the theme's fill where `browser_core::theme` finds it safe.
    pub fn secure_palette(&self) -> Palette {
        self.secure_palette_in(self.drawn_dark.get())
    }

    pub fn secure_palette_in(&self, dark: bool) -> Palette {
        self.secured(dark, |t| t.surface, |p| p.float)
    }

    /// `secure_palette` for the address field and the chips beside it.
    pub fn chip_palette(&self) -> Palette {
        self.secured(self.drawn_dark.get(), |t| t.panel_nav, |p| p.card)
    }

    fn secured(&self, dark: bool, slot: fn(&Tokens) -> u32, own: fn(&Palette) -> Color) -> Palette {
        let shown = self.shown_theme(dark);
        let mut p = design::palette(dark).secured();
        if !shown.plain {
            p.float = secure_fill(&shown.active.parsed.tokens, dark, slot, own(&p));
        }
        p
    }

    /// Whether the address and its chips need a fill of their own: on Tarn's own theme the card
    /// they sit on already is theirs.
    pub fn chips_filled(&self) -> bool {
        !self.shown_theme(self.drawn_dark.get()).plain
    }

    /// What a page Tarn shows in a site's place is drawn on.
    pub fn secure_ground(&self) -> Color {
        let p = self.secure_palette();
        if self.chips_filled() { p.float } else { p.card }
    }

    /// Puts the window's ground behind `el`: the glass with its tint, or the theme's own colours.
    pub fn grounded(&self, el: El, p: &Palette, dark: bool, glass: bool) -> El {
        if !glass {
            return el.fill(p.backdrop).gradient(p.backdrop, p.backdrop_to);
        }
        let clear = core_library::LIQUID_CLEAR.on(&self.core.disk);
        let shown = self.shown_theme(dark);
        let (top, bottom) = if shown.plain {
            let tint = design::glass_tint(dark, clear);
            (tint, tint)
        } else {
            let glass = Glass { transparency: if clear { CLEAR } else { FROSTED }, ..Glass::default() };
            let side = theme::glass(&self.tokens(&shown), glass, Backing::Blurred).0.sidebar;
            (Color::srgba(side.from), Color::srgba(side.to))
        };
        el.system_material(design::GLASS_MATERIAL).child(design::glass_layer(top, bottom))
    }

    /// Reads the themes again and hands the profiles their website styles, after a choice, a theme
    /// or a file of one changed.
    pub fn theme_changed(&mut self) {
        self.themes.shown.take();
        self.themes.styled.set(None);
        self.themes.pane.cards.take();
        self.follow_theme();
    }

    /// The website styles of the theme shown, for every open profile; a page takes them as it loads.
    /// A space's own theme changes the shell only.
    pub fn follow_theme(&mut self) {
        let dark = self.themes.dark.get();
        if self.themes.styled.replace(Some(dark)) == Some(dark) {
            return;
        }
        let active = core_library::for_scheme(&self.core.disk, scheme(dark), self.themes.safe);
        PAGES.set(Some((active, self.themes.safe)));
        for (&(private, profile), rt) in self.core.profiles.borrow().iter() {
            crate::web::apply_styles(&self.core, private, profile, &rt.data);
        }
    }
}

thread_local! {
    /// The theme whose website styles pages get, and whether safe mode keeps them off.
    static PAGES: RefCell<Option<(Active, bool)>> = const { RefCell::new(None) };
}

/// The website sheets of the theme in use for one profile, which go ahead of the user's own.
pub fn page_sheets(disk: &store::Store, private: bool, profile: store::Id) -> Vec<(String, String)> {
    PAGES.with_borrow(|theme| theme.as_ref().map(|(active, safe)| core_library::profile_sheets(disk, active, *safe, private, profile)).unwrap_or_default())
}

/// The theme's fill for a security surface, or `own`. The core judges it for the fixed colours every
/// client shares; this shell's own fixed colours have to pass the same test on it.
fn secure_fill(tokens: &Tokens, dark: bool, slot: fn(&Tokens) -> u32, own: Color) -> Color {
    let (fill, p) = (slot(tokens), design::palette(dark).secured());
    let inks = [p.ink, p.ink_muted, p.ink_faint, p.accent, p.danger].map(design::packed);
    let tints = [p.hover, p.press, p.tile].map(design::packed);
    let safe = theme::secure_fill(tokens, !dark, slot) == fill && theme::keeps_readable(fill, design::packed(own), &inks, &tints);
    if safe { Color::srgba(fill) } else { own }
}

impl State {
    /// The accent of the theme itself, for the first swatch.
    pub fn theme_accent(&self, dark: bool) -> Color {
        let shown = self.shown_theme(dark);
        if shown.plain { design::palette(dark).accent } else { Color::srgba(shown.active.parsed.tokens.accent_text()) }
    }
}

impl State {
    /// A look for the headless `--snap` scenes.
    pub fn demo_look(&mut self, theme: &'static str, light: bool) {
        self.demo_tabs();
        let scheme = if light { Scheme::Light } else { Scheme::Dark };
        core_library::choose(&self.core.disk, ThemeRef::BuiltIn(theme), scheme).ok();
        self.theme = if light { Theme::Light } else { Theme::Dark };
        self.theme_changed();
    }

    /// The start page with a backdrop and a search bar effect of the core's own.
    pub fn demo_backdrop(&mut self, backdrop: &str, effect: &str) {
        self.demo_look("lake", false);
        self.model.active = None;
        let effect = browser_core::effects::RETIRED.iter().find(|(name, _)| *name == effect);
        if let Some((_, css)) = effect {
            core_library::add_effect(&self.core.disk, css, crate::state::now()).ok();
        }
        if !backdrop.is_empty() {
            core_library::add_backdrop(&self.core.disk, backdrop, crate::state::now()).ok();
        }
        self.theme_changed();
        self.sync();
        self.focus_start();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::fresh;

    const MINE: &str = "@tarn-theme { name: \"Mine\"; scheme: dark; }\n:root { --tarn-page: #102030; --tarn-surface: #18283a; --tarn-panel-nav: #172739; }";
    const HOSTILE: &str = "@tarn-theme { name: \"Hostile\"; scheme: dark; }\n:root { --tarn-page: #ffb340; --tarn-surface: #ffb340; --tarn-panel-nav: #ff9a92; --tarn-text: #000000; }";

    fn dark(css: &str) -> State {
        let mut s = fresh();
        s.theme = Theme::Dark;
        s.drawn_dark.set(true);
        if !css.is_empty() {
            s.add_css(library::Kind::Theme, Ok(css.into()));
            assert!(s.themes.pane.message.as_ref().is_some_and(|(error, _)| !error));
        }
        s
    }

    #[test]
    fn tarns_own_theme_is_this_shells_design_and_another_recolours_it() {
        let s = dark("");
        assert_eq!(s.palette(true).card, design::palette(true).card);
        assert!(!s.has_backdrop(), "the start page stays bare");
        let s = dark(MINE);
        assert_eq!(design::packed(s.palette(true).card), 0x102030ff);
        assert_eq!(s.palette(false).card, design::palette(false).card, "the light appearance keeps its own theme");
    }

    #[test]
    fn security_surfaces_take_only_a_theme_fill_their_own_colours_read_on() {
        let own = design::palette(true);
        let s = dark(MINE);
        let p = s.secure_palette();
        assert_eq!(design::packed(p.float), 0x18283aff);
        assert_eq!(design::packed(s.chip_palette().float), 0x172739ff);
        assert_eq!(
            [p.ink, p.ink_muted, p.accent, p.danger, p.hover, p.press, p.line],
            [own.ink, own.ink_muted, own.accent, own.danger, own.hover, own.press, own.line]
        );
        let s = dark(HOSTILE);
        assert_eq!((s.secure_palette().float, s.chip_palette().float), (own.float, own.card), "a warning would vanish on its own colour");
    }

    #[test]
    fn the_users_accent_never_reaches_security_surfaces() {
        let s = dark(MINE);
        browser_core::prefs::set_accent_choice(&s.core.disk, 5);
        assert_ne!(s.palette(true).accent, design::palette(true).accent);
        assert_eq!(s.secure_palette().accent, design::palette(true).accent);
    }

    #[test]
    fn safe_mode_shows_tarns_own_theme() {
        let mut s = dark(MINE);
        s.themes.safe = true;
        s.theme_changed();
        assert_eq!(s.palette(true).card, design::palette(true).card);
        assert!(page_sheets(&s.core.disk, false, 1).is_empty());
    }

    #[test]
    fn choosing_a_light_theme_shows_the_light_appearance_unless_the_system_decides() {
        let mut s = dark("");
        s.choose_theme(ThemeRef::BuiltIn("lake-light"), Scheme::Light);
        assert_eq!(s.theme, Theme::Light);
        s.theme = Theme::System;
        s.choose_theme(ThemeRef::BuiltIn("lake-light"), Scheme::Light);
        assert_eq!(s.theme, Theme::System);
        assert!(s.themes.pane.message.is_some(), "it says when the theme shows");
        s.reset_look();
        assert!(s.shown_theme(false).plain && s.shown_theme(true).plain);
    }

    #[test]
    fn a_copy_is_edited_by_colour_and_a_bad_colour_is_refused() {
        let mut s = dark("");
        s.duplicate_theme(&ThemeRef::BuiltIn("lake"));
        let id = s.themes.pane.editing.unwrap();
        let ix = s.themes.pane.colours.iter().position(|(n, _)| *n == "page").unwrap();
        s.themes.pane.colours[ix].1.text = "#203040".into();
        s.save_colour(ix);
        assert_eq!(s.own_colours(id).iter().find(|(n, _)| *n == "page").unwrap().1, 0x203040ff);
        s.themes.pane.colours[ix].1.text = "url(x)".into();
        s.save_colour(ix);
        assert!(s.themes.pane.message.as_ref().is_some_and(|(error, _)| *error));
        s.remove_theme(id);
        assert!(s.shown_theme(true).plain || s.shown_theme(true).active.notice.is_some());
        assert!(s.themes.pane.editing.is_none());
    }

    #[test]
    fn nothing_is_asked_of_github_while_downloads_are_off() {
        let mut s = dark("");
        s.core.disk.set_setting(browser_core::theme_fetch::DOWNLOADS_SETTING, "off").unwrap();
        s.themes.pane.repo = rune::TextEdit::new("owner/theme");
        s.fetch_repo();
        s.fetch_theme_catalog();
        assert!(s.themes.pane.asking.is_none());
        assert!(s.themes.pane.message.as_ref().is_some_and(|(error, _)| *error));
    }
}
