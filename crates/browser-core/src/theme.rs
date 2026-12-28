// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Themes: one CSS file whose `:root` custom properties set the shell's tokens and whose
//! `@tarn-site` blocks style web pages. Pure and shared; the shells only apply the result.
//! Rules and limits: `docs/themes.md`, threat model S29.

use cssparser::{ParseError, Parser, ToCss, Token};
use store::{Id, InstalledTheme, Store};

use crate::effects::Effect;

pub const MAX_THEME_BYTES: usize = 256 * 1024;
pub const MAX_ANY_SITE_BYTES: usize = 16 * 1024;
pub const MAX_RULES: usize = 2_000;
pub(crate) const MAX_DEPTH: u8 = 12;
const MAX_TEXT: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    Dark,
    Light,
}

/// Who wrote the CSS, which decides how much its page CSS may do (`docs/themes.md`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Yours,
    BuiltIn,
    Official,
    Unverified,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fog {
    On,
    Still,
    Off,
}

/// A two-stop gradient; a plain colour has `from == to`. Colours are `0xRRGGBBAA`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gradient {
    pub angle: f32,
    pub from: u32,
    pub to: u32,
}

/// The shell's themable values. Colours are `0xRRGGBBAA`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tokens {
    pub backdrop: Gradient,
    pub sidebar: Gradient,
    pub sidebar_edge: u32,
    pub space_label: u32,
    pub surface: u32,
    pub surface_edge: u32,
    pub page: u32,
    pub panel: u32,
    pub panel_nav: u32,
    pub panel_row: u32,
    pub separator: u32,
    pub control: u32,
    pub raised: u32,
    pub group: u32,
    pub hover: u32,
    pub pressed: u32,
    pub hairline: u32,
    /// The fill of a selected row, segment or tab.
    pub selected: u32,
    /// The light along the top edge of a raised control or card.
    pub lit: u32,
    /// The fill of a sunken control: a text field, a segmented track, an off switch.
    pub well: u32,
    /// The shade along the top inside edge of a sunken control.
    pub well_edge: u32,
    /// The thin outer edge of a raised control or card, in place of an outline.
    pub ring: u32,
    pub text: u32,
    pub muted: u32,
    pub faint: u32,
    pub accent: u32,
    /// Text and glyphs on the accent, and the accent's fill under the pointer and while pressed;
    /// `None` derives them from the accent (`Tokens::on_accent`, `Tokens::accent_hover`).
    pub on_accent: Option<u32>,
    pub accent_hover: Option<u32>,
    pub accent_pressed: Option<u32>,
    pub fog: [u32; 4],
    /// small, row, group, tile, panel, card.
    pub radius: [f32; 6],
    /// Buttons, segmented controls, tabs in a bar and toasts: `PILL` for a capsule, else 0 to 24.
    pub control_radius: f32,
    pub shadow: f32,
    /// How clear the chrome that floats over a page is, 0 (solid) to 100 (`crate::floating`).
    pub glass: u8,
    pub fog_mode: Fog,
    /// The decoration around the search field (`crate::effects`) and its colour; `None` means the
    /// accent. `search_colors` adds up to two more colours.
    pub search_effect: Effect,
    pub search_color: Option<u32>,
    pub search_colors: [Option<u32>; 2],
    /// Percentages; 100 and 50 are the effect's original look.
    pub search_intensity: u8,
    pub search_speed: u8,
    /// Set by `glass` only: the backgrounds above are translucent and sit over the desktop.
    pub see_through: bool,
}

impl Tokens {
    pub const DARK: Tokens = Tokens {
        backdrop: Gradient { angle: 160., from: 0x0f141bff, to: 0x0c1117ff },
        sidebar: Gradient { angle: 180., from: 0x131a24ff, to: 0x10161fff },
        sidebar_edge: 0xb4cdeb14,
        space_label: 0x9fb0c4ff,
        surface: 0x262e39ff,
        surface_edge: 0xb4cdeb1a,
        page: 0x0d1218ff,
        panel: 0x121820ff,
        panel_nav: 0x212833ff,
        panel_row: 0x1a222dff,
        separator: 0xb4cdeb14,
        control: 0xb4cdeb17,
        raised: 0xb4cdeb0f,
        group: 0xb4cdeb0d,
        hover: 0xb4cdeb10,
        pressed: 0xb4cdeb24,
        hairline: 0xb4cdeb17,
        selected: 0xb4cdeb21,
        lit: 0xffffff17,
        well: 0x0000003d,
        well_edge: 0x00000073,
        ring: 0x00000059,
        text: 0xe8eef5ff,
        muted: 0xc8d3e0cc,
        faint: 0xc8d3e0c2,
        accent: 0x336ccdff,
        on_accent: None,
        accent_hover: None,
        accent_pressed: None,
        fog: [0x22344aff, 0x46678cff, 0xdfe8f2ff, 0x8fb3dfff],
        radius: [6., 9., 12., 14., 12., 16.],
        control_radius: PILL,
        shadow: 1.,
        glass: GLASS,
        fog_mode: Fog::On,
        search_effect: Effect::None,
        search_color: None,
        search_colors: [None; 2],
        search_intensity: 100,
        search_speed: 50,
        see_through: false,
    };

    pub const LIGHT: Tokens = Tokens {
        backdrop: Gradient { angle: 160., from: 0xf1f4f7ff, to: 0xe9edf2ff },
        sidebar: Gradient { angle: 180., from: 0xf5f7faff, to: 0xeef1f5ff },
        sidebar_edge: 0x14284617,
        space_label: 0x4a5868ff,
        surface: 0xffffffff,
        surface_edge: 0x1428461f,
        page: 0xf8f9fbff,
        panel: 0xf4f6f9ff,
        panel_nav: 0xedf0f4ff,
        panel_row: 0xffffffff,
        separator: 0x14284617,
        control: 0x1428460d,
        raised: 0xffffffb3,
        group: 0x1428460a,
        hover: 0x1428460d,
        pressed: 0x1428461f,
        hairline: 0x1428461a,
        selected: 0x14284614,
        lit: 0xffffffe6,
        well: 0x1428460e,
        well_edge: 0x1428461f,
        ring: 0x1428461a,
        text: 0x0f1b28ff,
        muted: 0x17263acc,
        faint: 0x17263ab3,
        accent: 0x2563c4ff,
        on_accent: None,
        accent_hover: None,
        accent_pressed: None,
        fog: [0xdde4ecff, 0xb5c4d6ff, 0x56708fff, 0x2563c4ff],
        radius: [6., 9., 12., 14., 12., 16.],
        control_radius: PILL,
        shadow: 0.6,
        glass: GLASS,
        fog_mode: Fog::On,
        search_effect: Effect::None,
        search_color: None,
        search_colors: [None; 2],
        search_intensity: 100,
        search_speed: 50,
        see_through: false,
    };

    /// The search effect's colour: the theme's, else the accent.
    pub fn search_color(&self) -> u32 {
        self.search_color.unwrap_or(self.accent)
    }

    pub fn of(scheme: Scheme) -> Tokens {
        match scheme {
            Scheme::Dark => Self::DARK,
            Scheme::Light => Self::LIGHT,
        }
    }
}

/// `--tarn-glass` of a theme that sets none.
const GLASS: u8 = 80;

type Slot = fn(&mut Tokens) -> &mut u32;

const COLORS: [(&str, Slot); 28] = [
    ("sidebar-edge", |t| &mut t.sidebar_edge),
    ("space-label", |t| &mut t.space_label),
    ("surface", |t| &mut t.surface),
    ("surface-edge", |t| &mut t.surface_edge),
    ("page", |t| &mut t.page),
    ("panel", |t| &mut t.panel),
    ("panel-nav", |t| &mut t.panel_nav),
    ("panel-row", |t| &mut t.panel_row),
    ("separator", |t| &mut t.separator),
    ("control", |t| &mut t.control),
    ("raised", |t| &mut t.raised),
    ("group", |t| &mut t.group),
    ("hover", |t| &mut t.hover),
    ("pressed", |t| &mut t.pressed),
    ("hairline", |t| &mut t.hairline),
    ("selected", |t| &mut t.selected),
    ("lit", |t| &mut t.lit),
    ("well", |t| &mut t.well),
    ("well-edge", |t| &mut t.well_edge),
    ("ring", |t| &mut t.ring),
    ("text", |t| &mut t.text),
    ("muted", |t| &mut t.muted),
    ("faint", |t| &mut t.faint),
    ("accent", |t| &mut t.accent),
    ("fog-1", |t| &mut t.fog[0]),
    ("fog-2", |t| &mut t.fog[1]),
    ("fog-3", |t| &mut t.fog[2]),
    ("fog-4", |t| &mut t.fog[3]),
];

type OptionalSlot = fn(&mut Tokens) -> &mut Option<u32>;

const ACCENT_COLORS: [(&str, OptionalSlot); 3] =
    [("on-accent", |t| &mut t.on_accent), ("accent-hover", |t| &mut t.accent_hover), ("accent-pressed", |t| &mut t.accent_pressed)];

const RADII: [&str; 6] = ["small", "row", "group", "tile", "panel", "card"];

/// A control radius that makes a capsule of any height.
pub const PILL: f32 = f32::INFINITY;

/// Security colours and anything else no theme may set (`ui::theme::Secure`).
const FIXED: [&str; 3] = ["danger", "warning", "success"];

#[derive(Clone, Debug, PartialEq)]
pub struct Meta {
    pub name: String,
    pub author: String,
    pub version: String,
    pub scheme: Scheme,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostPattern {
    Any,
    Exact(String),
    /// The host and its subdomains.
    Suffix(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct SiteSheet {
    pub hosts: Vec<HostPattern>,
    pub css: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Parsed {
    pub meta: Meta,
    pub tokens: Tokens,
    pub font: Option<String>,
    /// Token names whose colour was changed to reach the contrast floor.
    pub adjusted: Vec<String>,
    pub warnings: Vec<String>,
    pub sites: Vec<SiteSheet>,
    /// The backdrop in its `@tarn-layer` blocks, if it has any.
    pub backdrop: Option<crate::backdrop::Scene>,
    pub layers_css: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThemeError {
    TooLarge,
}

impl std::fmt::Display for ThemeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ThemeError::TooLarge => write!(f, "The theme is larger than {} KB.", MAX_THEME_BYTES / 1024),
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) enum Node<'i> {
    Tok(Token<'i>),
    Block(Token<'i>, Vec<Node<'i>>),
}

pub(crate) fn tree<'i>(p: &mut Parser<'i>) -> Result<Vec<Node<'i>>, ParseError<()>> {
    let mut out = Vec::new();
    while let Ok(token) = p.next_including_whitespace_and_comments() {
        let token = token.clone();
        match token {
            Token::Function(_) | Token::ParenthesisBlock | Token::SquareBracketBlock | Token::CurlyBracketBlock => {
                let inner = p.parse_nested_block(tree)?;
                out.push(Node::Block(token, inner));
            }
            _ => out.push(Node::Tok(token)),
        }
    }
    Ok(out)
}

pub(crate) fn is_trivia(n: &Node) -> bool {
    matches!(n, Node::Tok(Token::WhiteSpace(_) | Token::Comment(_)))
}

fn trim<'a, 'i>(mut nodes: &'a [Node<'i>]) -> &'a [Node<'i>] {
    while nodes.first().is_some_and(is_trivia) {
        nodes = &nodes[1..];
    }
    while nodes.last().is_some_and(is_trivia) {
        nodes = &nodes[..nodes.len() - 1];
    }
    nodes
}

pub(crate) fn split<'a, 'i>(nodes: &'a [Node<'i>], at: fn(&Token) -> bool) -> Vec<&'a [Node<'i>]> {
    nodes.split(|n| matches!(n, Node::Tok(t) if at(t))).map(trim).collect()
}

pub(crate) enum Item<'a, 'i> {
    Rule(&'a [Node<'i>], &'a [Node<'i>]),
    Stray,
}

/// Rules (`prelude { body }`) and anything else ended by `;` or the input.
pub(crate) fn items<'a, 'i>(nodes: &'a [Node<'i>]) -> Vec<Item<'a, 'i>> {
    let (mut out, mut start) = (Vec::new(), 0);
    for (i, n) in nodes.iter().enumerate() {
        match n {
            Node::Block(Token::CurlyBracketBlock, body) => {
                out.push(Item::Rule(trim(&nodes[start..i]), body));
                start = i + 1;
            }
            Node::Tok(Token::Semicolon) => {
                if !trim(&nodes[start..i]).is_empty() {
                    out.push(Item::Stray);
                }
                start = i + 1;
            }
            _ => {}
        }
    }
    if !trim(&nodes[start..]).is_empty() {
        out.push(Item::Stray);
    }
    out
}

/// `name: value` pairs of a declaration block; nested rules and malformed parts are `None`.
pub(crate) fn declarations<'a, 'i>(body: &'a [Node<'i>]) -> Vec<Option<(String, &'a [Node<'i>])>> {
    split(body, |t| matches!(t, Token::Semicolon))
        .into_iter()
        .filter(|d| !d.is_empty())
        .map(|d| if d.iter().any(|n| matches!(n, Node::Block(Token::CurlyBracketBlock, _))) { None } else { declaration(d) })
        .collect()
}

fn declaration<'a, 'i>(d: &'a [Node<'i>]) -> Option<(String, &'a [Node<'i>])> {
    let Some(Node::Tok(Token::Ident(name))) = d.first() else { return None };
    let rest = trim(&d[1..]);
    let Some(Node::Tok(Token::Colon)) = rest.first() else { return None };
    Some((name.to_ascii_lowercase(), trim(&rest[1..])))
}

pub(crate) enum Entry<'a, 'i> {
    Decl(Option<(String, &'a [Node<'i>])>),
    Rule(&'a [Node<'i>], &'a [Node<'i>]),
}

/// Declarations and nested rules of a block, in order; a malformed declaration is `Decl(None)`.
pub(crate) fn entries<'a, 'i>(body: &'a [Node<'i>]) -> Vec<Entry<'a, 'i>> {
    let (mut out, mut start) = (Vec::new(), 0);
    let end = |out: &mut Vec<Entry<'a, 'i>>, d: &'a [Node<'i>]| {
        let d = trim(d);
        if !d.is_empty() {
            out.push(Entry::Decl(declaration(d)));
        }
    };
    for (i, n) in body.iter().enumerate() {
        match n {
            Node::Block(Token::CurlyBracketBlock, inner) => {
                out.push(Entry::Rule(trim(&body[start..i]), inner));
                start = i + 1;
            }
            Node::Tok(Token::Semicolon) => {
                end(&mut out, &body[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    end(&mut out, &body[start..]);
    out
}

fn write(nodes: &[Node], out: &mut String) {
    for n in nodes {
        match n {
            Node::Tok(Token::WhiteSpace(_)) => out.push(' '),
            // An empty comment keeps the two tokens around it apart, as the input had them.
            Node::Tok(Token::Comment(_)) => out.push_str("/**/"),
            Node::Tok(t) => {
                let _ = t.to_css(out);
            }
            Node::Block(open, inner) => {
                let _ = open.to_css(out);
                write(inner, out);
                out.push(match open {
                    Token::SquareBracketBlock => ']',
                    Token::CurlyBracketBlock => '}',
                    _ => ')',
                });
            }
        }
    }
}

/// Parses a theme. Invalid values fall back and are listed in `warnings`; refused page CSS is
/// left out. Only an oversized file fails.
pub fn parse(css: &str, source: Source) -> Result<Parsed, ThemeError> {
    parse_inner(css, source, true)
}

/// `parse` without the contrast floor, for editing: the colours as the file states them.
pub fn parse_as_written(css: &str, source: Source) -> Result<Parsed, ThemeError> {
    parse_inner(css, source, false)
}

/// Whether `css` holds a theme at all, so that any other text adds none.
pub fn held(css: &str) -> Result<(), String> {
    if css.len() > MAX_THEME_BYTES {
        return Err(ThemeError::TooLarge.to_string());
    }
    let mut p = Parser::new(css);
    p.set_nested_block_limit(MAX_DEPTH);
    let nodes = tree(&mut p).unwrap_or_default();
    let token = |node: &Node| matches!(node, Node::Tok(Token::Ident(name)) if name.starts_with("--tarn-"));
    let found = items(&nodes).into_iter().any(|item| match item {
        Item::Rule([Node::Tok(Token::AtKeyword(k)), ..], _) => ["tarn-theme", "tarn-site", "tarn-layer"].iter().any(|own| k.eq_ignore_ascii_case(own)),
        Item::Rule([Node::Tok(Token::Colon), Node::Tok(Token::Ident(r))], body) => r.eq_ignore_ascii_case("root") && body.iter().any(token),
        _ => false,
    });
    if found { Ok(()) } else { Err("This text holds no theme, so nothing was added.".to_owned()) }
}

fn parse_inner(css: &str, source: Source, readable: bool) -> Result<Parsed, ThemeError> {
    if css.len() > MAX_THEME_BYTES {
        return Err(ThemeError::TooLarge);
    }
    let mut p = Parser::new(css);
    p.set_nested_block_limit(MAX_DEPTH);
    let mut warnings = Vec::new();
    let nodes = tree(&mut p).unwrap_or_else(|_| {
        warnings.push("The theme nests blocks too deeply; it was ignored.".to_owned());
        Vec::new()
    });
    let mut meta = Meta { name: String::new(), author: String::new(), version: String::new(), scheme: Scheme::Dark };
    let (mut root, mut sites, mut layers, mut layer_blocks, mut layers_css) = (Vec::new(), Vec::new(), Vec::new(), 0, String::new());
    for item in items(&nodes) {
        let Item::Rule(prelude, body) = item else {
            warnings.push("Text outside a rule was ignored.".to_owned());
            continue;
        };
        match prelude {
            [Node::Tok(Token::AtKeyword(k))] if k.eq_ignore_ascii_case("tarn-theme") => read_meta(body, &mut meta, &mut warnings),
            [Node::Tok(Token::Colon), Node::Tok(Token::Ident(r))] if r.eq_ignore_ascii_case("root") => root.push(body),
            [Node::Tok(Token::AtKeyword(k)), hosts @ ..] if k.eq_ignore_ascii_case("tarn-site") => sites.push((hosts, body)),
            [Node::Tok(Token::AtKeyword(k)), ..] if k.eq_ignore_ascii_case("tarn-layer") => {
                layer_blocks += 1;
                if layer_blocks <= crate::backdrop::MAX_LAYERS {
                    layers.extend(crate::backdrop_file::layer(prelude, body, &mut warnings));
                    crate::backdrop_file::keep_creatures(&mut layers, &mut warnings);
                    layers_css.push('\n');
                    write(prelude, &mut layers_css);
                    layers_css.push_str(" {");
                    write(body, &mut layers_css);
                    layers_css.push_str("}\n");
                }
            }
            _ => warnings.push("Only :root, @tarn-theme, @tarn-site and @tarn-layer are read; another rule was ignored.".to_owned()),
        }
    }
    let base = Tokens::of(meta.scheme);
    let mut tokens = Tokens { selected: 0, page: 0, panel: 0, panel_nav: 0, panel_row: 0, fog: [0; 4], ..base };
    let (mut font, mut named) = (None, EffectNamed::default());
    for body in root {
        read_tokens(body, &mut tokens, &mut font, &mut named, &mut warnings);
    }
    tokens.selected = match tokens.selected {
        0 if tokens.accent == base.accent => base.selected,
        0 => accent_selection(tokens.accent),
        s => s & 0xffffff00 | (s & 0xff).min(MAX_SELECTED_ALPHA),
    };
    follow_own_colours(&mut tokens, &base, meta.scheme);
    let mut adjusted = if readable { enforce_contrast(&mut tokens, meta.scheme) } else { Vec::new() };
    let used = [tokens.on_accent(), tokens.accent_hover(), tokens.accent_pressed()];
    for ((name, slot), used) in ACCENT_COLORS.into_iter().zip(used) {
        if readable && slot(&mut tokens).is_some_and(|own| own != used) {
            adjusted.push(name.to_owned());
        }
    }
    let mut sheets = Vec::new();
    let (mut rules, mut any_bytes) = (0, 0);
    for (hosts, body) in sites {
        let Some(hosts) = host_patterns(hosts) else {
            warnings.push("An @tarn-site block names no valid host; it was ignored.".to_owned());
            continue;
        };
        let any = hosts.contains(&HostPattern::Any);
        let tier = if any || source == Source::Unverified { Tier::Cosmetic } else { Tier::Full };
        let mut s = Sanitizer { tier, any, rules: &mut rules, warnings: &mut warnings };
        let mut css = String::new();
        s.rules(body, &mut css, 0);
        if any {
            any_bytes += css.len();
            if any_bytes > MAX_ANY_SITE_BYTES {
                warnings.push(format!("The styles for every site are larger than {} KB in all; the rest were left out.", MAX_ANY_SITE_BYTES / 1024));
                continue;
            }
        }
        if !css.is_empty() {
            sheets.push(SiteSheet { hosts, css });
        }
    }
    if layer_blocks > crate::backdrop::MAX_LAYERS {
        warnings.push(format!("The theme has more than {} layers; the rest were left out.", crate::backdrop::MAX_LAYERS));
    }
    let backdrop = (!layers.is_empty()).then_some(crate::backdrop::Scene { layers });
    warnings.dedup();
    Ok(Parsed { meta, tokens, font, adjusted, warnings, sites: sheets, backdrop, layers_css })
}

/// Fills the page, the panels and the backdrop's colours a theme leaves out (0) from the ones it
/// sets, so a short theme is of one piece; one that sets none of those either keeps the defaults.
fn follow_own_colours(t: &mut Tokens, base: &Tokens, scheme: Scheme) {
    let ground = t.backdrop.from | 0xff;
    let of_scheme = |c: u32| reads_light(c) == reads_light(base.page);
    let own = |changed: bool, own: u32, default: u32| if changed && of_scheme(own) { own | 0xff } else { default };
    let raised = toward(ground, t.text, 0.12);
    let grounded = t.backdrop != base.backdrop && of_scheme(ground);
    if grounded && contrast(t.text, raised) >= 7. && scheme == Scheme::Dark {
        if t.sidebar == base.sidebar {
            t.sidebar = Gradient { angle: base.sidebar.angle, from: toward(ground, t.text, 0.06), to: toward(ground, t.text, 0.03) };
        }
        if t.surface == base.surface {
            t.surface = raised;
        }
    }
    let tinted = t.accent != base.accent || t.backdrop != base.backdrop;
    let (haze, ridge) = if scheme == Scheme::Light { (0.1, 0.3) } else { (0.18, 0.42) };
    let crest = if scheme == Scheme::Light { toward(t.accent, t.text, 0.4) } else { toward(t.text, t.accent, 0.08) };
    let fog =
        [toward(ground, t.accent, haze), toward(ground, t.accent, ridge), crest, toward(t.accent, t.text, if scheme == Scheme::Light { 0. } else { 0.4 })];
    for (slot, colour) in [
        (&mut t.page, own(t.backdrop != base.backdrop, ground, base.page)),
        (&mut t.panel, own(t.backdrop != base.backdrop, ground, base.panel)),
        (&mut t.panel_nav, if grounded { toward(ground, t.text, 0.03) } else { own(t.sidebar != base.sidebar, t.sidebar.from, base.panel_nav) }),
        (&mut t.panel_row, own(t.surface != base.surface, t.surface, base.panel_row)),
    ]
    .into_iter()
    .chain(t.fog.iter_mut().zip(fog).zip(base.fog).map(|((slot, mine), default)| (slot, if tinted { mine } else { default })))
    {
        if *slot == 0 {
            *slot = colour;
        }
    }
}

/// `t` with every colour `follow_own_colours` can fill in filled in.
pub(crate) fn following(mut t: Tokens, scheme: Scheme) -> Tokens {
    (t.page, t.panel, t.panel_nav, t.panel_row, t.fog) = (0, 0, 0, 0, [0; 4]);
    follow_own_colours(&mut t, &Tokens::of(scheme), scheme);
    t
}

pub(crate) fn text_value(value: &[Node]) -> Option<String> {
    let [Node::Tok(Token::QuotedString(s) | Token::Ident(s))] = value else { return None };
    let clean: String = s.chars().filter(|c| !c.is_control() && !crate::text::is_bidi(*c)).take(MAX_TEXT).collect();
    let clean = clean.trim().to_owned();
    (!clean.is_empty()).then_some(clean)
}

fn read_meta(body: &[Node], meta: &mut Meta, warnings: &mut Vec<String>) {
    for (name, value) in declarations(body).into_iter().flatten() {
        let text = text_value(value);
        match (name.as_str(), text) {
            ("name", Some(t)) => meta.name = t,
            ("author", Some(t)) => meta.author = t,
            ("version", Some(t)) => meta.version = t,
            ("scheme", Some(t)) if t.eq_ignore_ascii_case("light") => meta.scheme = Scheme::Light,
            ("scheme", Some(t)) if t.eq_ignore_ascii_case("dark") => meta.scheme = Scheme::Dark,
            _ => warnings.push(format!("@tarn-theme: \"{name}\" was ignored.")),
        }
    }
}

fn read_tokens(body: &[Node], tokens: &mut Tokens, font: &mut Option<String>, named: &mut EffectNamed, warnings: &mut Vec<String>) {
    for decl in declarations(body) {
        let Some((name, value)) = decl else {
            warnings.push(":root: a malformed declaration was ignored.".to_owned());
            continue;
        };
        let Some(key) = name.strip_prefix("--tarn-") else { continue };
        let ok = if let Some((_, slot)) = COLORS.iter().find(|(n, _)| *n == key) {
            color(value).is_some_and(|c| {
                let floor = matches!(key, "text" | "muted") && (c & 0xff) < 153;
                if !floor {
                    // 0 marks a colour the theme leaves out.
                    *slot(tokens) = c.max(1);
                }
                !floor
            })
        } else if let Some((_, slot)) = ACCENT_COLORS.iter().find(|(n, _)| *n == key) {
            color(value).map(|c| *slot(tokens) = Some(c)).is_some()
        } else if key == "backdrop" || key == "sidebar" {
            gradient(value).map(|g| *if key == "backdrop" { &mut tokens.backdrop } else { &mut tokens.sidebar } = g).is_some()
        } else if key == "radius-control" {
            match text_value(value).as_deref() {
                Some("pill") => Some(PILL),
                _ => px(value).map(|v| v.clamp(0., 24.)),
            }
            .map(|v| tokens.control_radius = v)
            .is_some()
        } else if let Some(i) = key.strip_prefix("radius-").and_then(|r| RADII.iter().position(|n| *n == r)) {
            px(value).map(|v| tokens.radius[i] = v.clamp(0., 24.)).is_some()
        } else if key == "shadow" {
            number(value).map(|v| tokens.shadow = v.clamp(0., 1.5)).is_some()
        } else if key == "glass" {
            number(value).map(|v| tokens.glass = v.clamp(0., 100.).round() as u8).is_some()
        } else if key == "fog" {
            match text_value(value).as_deref() {
                Some("on") => Some(Fog::On),
                Some("still") => Some(Fog::Still),
                Some("off") => Some(Fog::Off),
                _ => None,
            }
            .map(|f| tokens.fog_mode = f)
            .is_some()
        } else if let Some(ok) = read_effect_token(key, value, tokens, named) {
            ok
        } else if key == "font" {
            text_value(value).filter(|f| f.chars().all(|c| c.is_ascii_alphanumeric() || " -_".contains(c))).map(|f| *font = Some(f)).is_some()
        } else if FIXED.contains(&key) {
            warnings.push(format!("--tarn-{key} is fixed for security and cannot be themed."));
            continue;
        } else {
            warnings.push(format!("--tarn-{key} is not a theme token."));
            continue;
        };
        if !ok {
            warnings.push(format!("--tarn-{key} has a value Tarn cannot use; the default was kept."));
        }
    }
}

/// Which of the newer effect tokens a file named, so the legacy ones never override them.
#[derive(Default)]
pub(crate) struct EffectNamed {
    effect: bool,
    colors: bool,
}

/// Reads one of the search effect's tokens into `tokens`: `None` when `key` is not one, else
/// whether its value could be used. Colours lose their alpha; `--tarn-effect` and
/// `--tarn-effect-colors` win over `--tarn-search-effect` and `--tarn-search-color` in any order.
pub(crate) fn read_effect_token(key: &str, value: &[Node], tokens: &mut Tokens, named: &mut EffectNamed) -> Option<bool> {
    let percent = |value: &[Node]| number(value).filter(|v| (0. ..=100.).contains(v)).map(|v| v.round() as u8);
    let effect = |value: &[Node]| text_value(value).and_then(|e| Effect::parse(&e));
    Some(match key {
        "search-color" => color(value)
            .map(|c| {
                if !named.colors {
                    tokens.search_color = Some(c | 0xff)
                }
            })
            .is_some(),
        "search-effect" => effect(value)
            .map(|e| {
                if !named.effect {
                    tokens.search_effect = e
                }
            })
            .is_some(),
        "effect" => effect(value)
            .map(|e| {
                tokens.search_effect = e;
                named.effect = true;
            })
            .is_some(),
        "effect-colors" => {
            let colors: Option<Vec<u32>> = split(value, |t| matches!(t, Token::Comma)).into_iter().map(|c| color(c).map(|c| c | 0xff)).collect();
            match colors.as_deref() {
                Some([first, rest @ ..]) if rest.len() < crate::effects::MAX_COLORS => {
                    named.colors = true;
                    tokens.search_color = Some(*first);
                    tokens.search_colors = [rest.first().copied(), rest.get(1).copied()];
                    true
                }
                _ => false,
            }
        }
        "effect-intensity" => percent(value).map(|v| tokens.search_intensity = v).is_some(),
        "effect-speed" => percent(value).map(|v| tokens.search_speed = v).is_some(),
        _ => return None,
    })
}

pub(crate) fn number(value: &[Node]) -> Option<f32> {
    match value {
        [Node::Tok(Token::Number { value, .. })] => Some(*value).filter(|v| v.is_finite()),
        _ => None,
    }
}

fn px(value: &[Node]) -> Option<f32> {
    match value {
        [Node::Tok(Token::Dimension { value, unit, .. })] if unit.eq_ignore_ascii_case("px") && value.is_finite() => Some(*value),
        [Node::Tok(Token::Number { value, .. })] if *value == 0. => Some(0.),
        _ => None,
    }
}

fn args<'a, 'i>(inner: &'a [Node<'i>]) -> Vec<f32> {
    inner
        .iter()
        .filter_map(|n| match n {
            Node::Tok(Token::Number { value, .. }) => Some(*value),
            Node::Tok(Token::Percentage { unit_value, .. }) => Some(*unit_value * 100.),
            Node::Tok(Token::Dimension { value, unit, .. }) if unit.eq_ignore_ascii_case("deg") => Some(*value),
            _ => None,
        })
        .collect()
}

/// A colour as `0xRRGGBBAA`: hex, `rgb[a]()`, `hsl[a]()`, a CSS colour name or `transparent`.
pub(crate) fn color(value: &[Node]) -> Option<u32> {
    let pack = |r: f32, g: f32, b: f32, a: f32| {
        let c = |v: f32| v.clamp(0., 255.).round() as u32;
        (c(r) << 24) | (c(g) << 16) | (c(b) << 8) | c(a * 255.)
    };
    let alpha = |inner: &[Node], v: &[f32]| match v.get(3) {
        None => Some(1.),
        Some(a) => {
            let percent = inner.iter().filter(|n| !is_trivia(n) && !matches!(n, Node::Tok(Token::Comma | Token::Delim('/')))).nth(3);
            Some(if matches!(percent, Some(Node::Tok(Token::Percentage { .. }))) { a / 100. } else { *a }.clamp(0., 1.))
        }
    };
    match value {
        [Node::Tok(Token::Hash(h) | Token::IDHash(h))] => {
            let digits: Vec<u32> = h.chars().map(|c| c.to_digit(16)).collect::<Option<_>>()?;
            let full: Vec<u32> = match digits.len() {
                3 | 4 => digits.iter().map(|d| d * 17).collect(),
                6 | 8 => digits.chunks(2).map(|p| p[0] * 16 + p[1]).collect(),
                _ => return None,
            };
            Some((full[0] << 24) | (full[1] << 16) | (full[2] << 8) | full.get(3).copied().unwrap_or(255))
        }
        [Node::Tok(Token::Ident(i))] if i.eq_ignore_ascii_case("transparent") => Some(0),
        [Node::Tok(Token::Ident(i))] => {
            cssparser::color::parse_named_color(i).ok().map(|(r, g, b)| (u32::from(r) << 24) | (u32::from(g) << 16) | (u32::from(b) << 8) | 0xff)
        }
        // Only numbers, separators and `/`: a keyword such as `none` or `from` would change the
        // colour or its alpha in ways the numbers here do not show.
        [Node::Block(_, inner)]
            if !inner.iter().all(|n| {
                is_trivia(n)
                    || matches!(n, Node::Tok(Token::Number { .. } | Token::Percentage { .. } | Token::Comma | Token::Delim('/')))
                    || matches!(n, Node::Tok(Token::Dimension { unit, .. }) if unit.eq_ignore_ascii_case("deg"))
            }) =>
        {
            None
        }
        [Node::Block(Token::Function(f), inner)] if f.eq_ignore_ascii_case("rgb") || f.eq_ignore_ascii_case("rgba") => {
            let v = args(inner);
            if !(3..=4).contains(&v.len()) || inner.iter().any(|n| matches!(n, Node::Tok(Token::Dimension { .. }))) {
                return None;
            }
            let channel = |i: usize| {
                let n = inner.iter().filter(|n| !is_trivia(n) && !matches!(n, Node::Tok(Token::Comma | Token::Delim('/')))).nth(i);
                if matches!(n, Some(Node::Tok(Token::Percentage { .. }))) { v[i] * 2.55 } else { v[i] }
            };
            Some(pack(channel(0), channel(1), channel(2), alpha(inner, &v)?))
        }
        [Node::Block(Token::Function(f), inner)] if f.eq_ignore_ascii_case("hsl") || f.eq_ignore_ascii_case("hsla") => {
            let v = args(inner);
            let values = inner.iter().filter(|n| !is_trivia(n) && !matches!(n, Node::Tok(Token::Comma | Token::Delim('/'))));
            if !(3..=4).contains(&v.len()) || values.skip(1).any(|n| matches!(n, Node::Tok(Token::Dimension { .. }))) {
                return None;
            }
            let (h, s, l) = (v[0].rem_euclid(360.) / 60., (v[1] / 100.).clamp(0., 1.), (v[2] / 100.).clamp(0., 1.));
            let c = (1. - (2. * l - 1.).abs()) * s;
            let x = c * (1. - (h % 2. - 1.).abs());
            let (r, g, b) = match h as u32 {
                0 => (c, x, 0.),
                1 => (x, c, 0.),
                2 => (0., c, x),
                3 => (0., x, c),
                4 => (x, 0., c),
                _ => (c, 0., x),
            };
            let m = l - c / 2.;
            Some(pack((r + m) * 255., (g + m) * 255., (b + m) * 255., alpha(inner, &v)?))
        }
        _ => None,
    }
}

fn gradient(value: &[Node]) -> Option<Gradient> {
    if let Some(c) = color(value) {
        return Some(Gradient { angle: 180., from: c, to: c });
    }
    let [Node::Block(Token::Function(f), inner)] = value else { return None };
    if !f.eq_ignore_ascii_case("linear-gradient") {
        return None;
    }
    match split(inner, |t| matches!(t, Token::Comma)).as_slice() {
        [angle, from, to] => Some(Gradient { angle: deg(angle)?, from: color(from)?, to: color(to)? }),
        [from, to] => Some(Gradient { angle: 180., from: color(from)?, to: color(to)? }),
        _ => None,
    }
}

fn deg(value: &[Node]) -> Option<f32> {
    match value {
        [Node::Tok(Token::Dimension { value, unit, .. })] if unit.eq_ignore_ascii_case("deg") && value.is_finite() => Some(value.rem_euclid(360.)),
        _ => None,
    }
}

fn host_patterns(prelude: &[Node]) -> Option<Vec<HostPattern>> {
    let mut out = Vec::new();
    for part in split(prelude, |t| matches!(t, Token::Comma)) {
        let mut raw = String::new();
        for n in part {
            match n {
                Node::Tok(Token::QuotedString(s)) if part.len() == 1 => raw.push_str(s),
                Node::Tok(Token::Ident(s)) => raw.push_str(s),
                Node::Tok(Token::Number { int_value: Some(i), has_sign: false, .. }) => raw.push_str(&i.to_string()),
                Node::Tok(Token::Dimension { int_value: Some(i), has_sign: false, unit, .. }) => {
                    raw.push_str(&i.to_string());
                    raw.push_str(unit);
                }
                Node::Tok(Token::Delim(c @ ('.' | '*' | '-'))) => raw.push(*c),
                _ => return None,
            }
        }
        let raw = raw.to_ascii_lowercase();
        let valid = |h: &str| {
            !h.is_empty()
                && h.len() <= 253
                && h.split('.').all(|l| {
                    !l.is_empty() && l.len() <= 63 && !l.starts_with('-') && !l.ends_with('-') && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                })
        };
        // A public suffix (`com`, `co.uk`, `github.io`) would reach countless sites without the
        // limits of `*`.
        let site = |h: &str| valid(h) && psl::suffix_str(h) != Some(h);
        out.push(match raw.strip_prefix("*.") {
            _ if raw == "*" => HostPattern::Any,
            Some(h) if site(h) => HostPattern::Suffix(h.to_owned()),
            None if site(&raw) => HostPattern::Exact(raw),
            _ => return None,
        });
    }
    (!out.is_empty()).then_some(out)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tier {
    Cosmetic,
    Full,
}

const COSMETIC: [&str; 14] = [
    "color",
    "background-color",
    "border-color",
    "border-top-color",
    "border-right-color",
    "border-bottom-color",
    "border-left-color",
    "outline-color",
    "accent-color",
    "caret-color",
    "text-decoration-color",
    "font-family",
    "scrollbar-color",
    "column-rule-color",
];

/// Value functions that compute a value from their arguments and fetch nothing.
const VALUE_FUNCTIONS: [&str; 19] = [
    "rgb",
    "rgba",
    "hsl",
    "hsla",
    "hwb",
    "lab",
    "lch",
    "oklab",
    "oklch",
    "color",
    "color-mix",
    "calc",
    "min",
    "max",
    "clamp",
    "var",
    "linear-gradient",
    "radial-gradient",
    "conic-gradient",
];

const SELECTOR_FUNCTIONS: [&str; 10] = ["not", "is", "where", "has", "nth-child", "nth-last-child", "nth-of-type", "nth-last-of-type", "lang", "dir"];

struct Sanitizer<'w> {
    tier: Tier,
    any: bool,
    rules: &'w mut usize,
    warnings: &'w mut Vec<String>,
}

impl Sanitizer<'_> {
    fn refuse(&mut self, what: &str) {
        self.warnings.push(format!("Page styles: {what} was left out."));
    }

    fn rules(&mut self, nodes: &[Node], out: &mut String, depth: u8) {
        for item in items(nodes) {
            let Item::Rule(prelude, body) = item else {
                self.refuse("a statement such as @import");
                continue;
            };
            if *self.rules >= MAX_RULES {
                self.refuse(&format!("everything after {MAX_RULES} rules"));
                return;
            }
            match prelude.first() {
                Some(Node::Tok(Token::AtKeyword(k))) => self.at_rule(&k.to_ascii_lowercase(), trim(&prelude[1..]), body, out, depth),
                _ => self.style_rule(prelude, body, out),
            }
        }
    }

    fn at_rule(&mut self, name: &str, prelude: &[Node], body: &[Node], out: &mut String, depth: u8) {
        let ok = match name {
            "media" | "supports" => depth < 3 && self.condition(prelude),
            "keyframes" => !self.any && matches!(prelude, [Node::Tok(Token::Ident(_) | Token::QuotedString(_))]),
            _ => false,
        };
        if !ok {
            self.refuse(&format!("@{name}"));
            return;
        }
        let mut inner = String::new();
        if name == "keyframes" {
            for item in items(body) {
                match item {
                    Item::Rule(stops, decls) if self.keyframe_selector(stops) => self.block(stops, decls, &mut inner),
                    _ => self.refuse("a keyframe"),
                }
            }
        } else {
            self.rules(body, &mut inner, depth + 1);
        }
        if inner.is_empty() {
            return;
        }
        *self.rules += 1;
        out.push('@');
        out.push_str(name);
        out.push(' ');
        write(prelude, out);
        out.push('{');
        out.push_str(&inner);
        out.push('}');
    }

    fn condition(&self, nodes: &[Node]) -> bool {
        nodes.iter().all(|n| match n {
            Node::Tok(t) => matches!(
                t,
                Token::Ident(_)
                    | Token::Number { .. }
                    | Token::Dimension { .. }
                    | Token::Percentage { .. }
                    | Token::Colon
                    | Token::Comma
                    | Token::WhiteSpace(_)
                    | Token::Comment(_)
                    | Token::Delim('<' | '>' | '=' | '/')
            ),
            Node::Block(Token::ParenthesisBlock, inner) => self.condition(inner),
            _ => false,
        })
    }

    fn keyframe_selector(&self, nodes: &[Node]) -> bool {
        !nodes.is_empty() && nodes.iter().all(|n| matches!(n, Node::Tok(Token::Percentage { .. } | Token::Ident(_) | Token::Comma | Token::WhiteSpace(_))))
    }

    fn style_rule(&mut self, prelude: &[Node], body: &[Node], out: &mut String) {
        if prelude.is_empty() || !self.selector(prelude, 0) {
            self.refuse("a rule with a selector Tarn does not allow");
            return;
        }
        self.block(prelude, body, out);
    }

    fn block(&mut self, prelude: &[Node], body: &[Node], out: &mut String) {
        let mut decls = String::new();
        for decl in declarations(body) {
            match decl {
                Some((name, value)) if self.declaration(&name, value) => {
                    let _ = cssparser::serialize_identifier(&name, &mut decls);
                    decls.push(':');
                    write(value, &mut decls);
                    decls.push(';');
                }
                Some((name, _)) => self.refuse(&format!("\"{name}\"")),
                None => self.refuse("a nested rule or malformed declaration"),
            }
        }
        if decls.is_empty() {
            return;
        }
        *self.rules += 1;
        write(prelude, out);
        out.push('{');
        out.push_str(&decls);
        out.push('}');
    }

    fn selector(&mut self, nodes: &[Node], has_depth: u8) -> bool {
        nodes.iter().all(|n| match n {
            Node::Tok(t) => matches!(
                t,
                Token::Ident(_)
                    | Token::Hash(_)
                    | Token::IDHash(_)
                    | Token::Colon
                    | Token::Comma
                    | Token::WhiteSpace(_)
                    | Token::Comment(_)
                    | Token::Number { .. }
                    | Token::Dimension { .. }
                    | Token::Delim('.' | '*' | '>' | '+' | '~' | '|' | '-')
            ),
            Node::Block(Token::SquareBracketBlock, inner) => inner.iter().all(|n| {
                matches!(
                    n,
                    Node::Tok(
                        Token::Ident(_)
                            | Token::QuotedString(_)
                            | Token::WhiteSpace(_)
                            | Token::Delim('=' | '|')
                            | Token::IncludeMatch
                            | Token::DashMatch
                            | Token::PrefixMatch
                            | Token::SuffixMatch
                            | Token::SubstringMatch
                    )
                )
            }),
            Node::Block(Token::Function(f), inner) => {
                let f = f.to_ascii_lowercase();
                let depth = has_depth + u8::from(f == "has");
                // `:has` makes a style recalculation costly; limited sheets may run on every site.
                let allowed = f != "has" || self.tier == Tier::Full;
                SELECTOR_FUNCTIONS.contains(&f.as_str()) && allowed && depth <= 1 && self.selector(inner, depth)
            }
            _ => false,
        })
    }

    fn declaration(&self, name: &str, value: &[Node]) -> bool {
        let property_ok = match self.tier {
            Tier::Full => !name.starts_with("-webkit-binding") && name != "behavior",
            Tier::Cosmetic => COSMETIC.contains(&name),
        };
        property_ok && visible_text(name, strip_important(value)) && !value.is_empty() && self.value(value)
    }

    fn value(&self, nodes: &[Node]) -> bool {
        nodes.iter().all(|n| match n {
            Node::Tok(t) => matches!(
                t,
                Token::Ident(_)
                    | Token::Number { .. }
                    | Token::Percentage { .. }
                    | Token::Dimension { .. }
                    | Token::Hash(_)
                    | Token::IDHash(_)
                    | Token::QuotedString(_)
                    | Token::Comma
                    | Token::WhiteSpace(_)
                    | Token::Comment(_)
                    | Token::Delim('/' | '+' | '-' | '*' | '!' | '.' | '%')
            ),
            Node::Block(Token::Function(f), inner) => {
                let f = f.to_ascii_lowercase();
                VALUE_FUNCTIONS.contains(&f.as_str()) && !(self.tier == Tier::Cosmetic && f == "var") && self.value(inner)
            }
            Node::Block(Token::ParenthesisBlock, inner) => self.value(inner),
            _ => false,
        })
    }
}

/// A text colour must be one Tarn can read and at least 60 % opaque (a hex, numeric `rgb`/`hsl` or
/// CSS colour name), or `currentcolor` / a CSS-wide keyword. Anything else (system colours,
/// `var()`, `color-mix()`, `oklch()` and the like, whose alpha cannot be checked) is refused.
fn visible_text(name: &str, value: &[Node]) -> bool {
    if name != "color" && name != "-webkit-text-fill-color" {
        return true;
    }
    const KEYWORDS: [&str; 6] = ["currentcolor", "inherit", "initial", "unset", "revert", "revert-layer"];
    match value {
        // System colours (`-apple-system-*`, `Canvas`) can be translucent or match the page.
        [Node::Tok(Token::Ident(i))] if KEYWORDS.iter().any(|k| i.eq_ignore_ascii_case(k)) => true,
        _ => color(value).is_some_and(|c| (c & 0xff) >= 153),
    }
}

fn strip_important<'a, 'i>(value: &'a [Node<'i>]) -> &'a [Node<'i>] {
    match value.iter().position(|n| matches!(n, Node::Tok(Token::Delim('!')))) {
        Some(i) => trim(&value[..i]),
        None => value,
    }
}

fn channel(v: u32) -> f32 {
    let c = v as f32 / 255.;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// How bright a colour is, from 0 to 1.
pub fn luminance(rgb: u32) -> f32 {
    0.2126 * channel(rgb >> 24 & 0xff) + 0.7152 * channel(rgb >> 16 & 0xff) + 0.0722 * channel(rgb >> 8 & 0xff)
}

/// The colour `share` of the way from `a` to `b`, its opacity included.
pub fn blend(a: u32, b: u32, share: f32) -> u32 {
    let mix = |shift: u32| ((a >> shift & 0xff) as f32 * (1. - share) + (b >> shift & 0xff) as f32 * share).round() as u32;
    (mix(24) << 24) | (mix(16) << 16) | (mix(8) << 8) | mix(0)
}

/// `fg` drawn over `bg`, both `0xRRGGBBAA`; the result is opaque.
pub fn over(fg: u32, bg: u32) -> u32 {
    let a = (fg & 0xff) as f32 / 255.;
    let mix = |shift: u32| ((fg >> shift & 0xff) as f32 * a + (bg >> shift & 0xff) as f32 * (1. - a)).round() as u32;
    (mix(24) << 24) | (mix(16) << 16) | (mix(8) << 8) | 0xff
}

/// The fixed colours of security UI in each scheme, which no theme reaches: "Not Secure", danger,
/// success and the Shield at Strict or Lockdown.
pub const WARNING_DARK: u32 = 0xffb340ff;
pub const WARNING_LIGHT: u32 = 0xa05a00ff;
/// The shield and the host in the address field of a page that is not secure, and nothing else there.
pub const NOT_SECURE_DARK: u32 = 0xf2c14bff;
pub const NOT_SECURE_LIGHT: u32 = 0x845d00ff;
pub const DANGER_DARK: u32 = 0xff9a92ff;
pub const DANGER_LIGHT: u32 = 0xd70015ff;
pub const SUCCESS_DARK: u32 = 0x30d158ff;
pub const SUCCESS_LIGHT: u32 = 0x248a3dff;
pub const SHIELD_RAISED_DARK: u32 = 0x5aaee0ff;
pub const SHIELD_RAISED_LIGHT: u32 = 0x1567a3ff;

/// The fill of a piece of security UI, such as the address field (`|t| t.panel_nav`) or a prompt
/// (`|t| t.surface`): the theme's own only while it is opaque and every fixed colour drawn on it
/// stays at least as readable, also under the fixed well, hover, pressed and button tints, as on Tarn's
/// own fill (4.5:1 suffices), so a theme can recolour security UI but never hide what it says
/// (threat model S29).
pub fn secure_fill(tokens: &Tokens, light: bool, slot: fn(&Tokens) -> u32) -> u32 {
    let (fill, own) = (slot(tokens), slot(if light { &Tokens::LIGHT } else { &Tokens::DARK }));
    if secures(fill, own, light) { fill } else { own }
}

/// The test of `secure_fill` for a fill made of several of the theme's colours, against `own`, the
/// one made alike of Tarn's.
pub fn secures(fill: u32, own: u32, light: bool) -> bool {
    let (base, fixed) = if light {
        (&Tokens::LIGHT, [WARNING_LIGHT, DANGER_LIGHT, SUCCESS_LIGHT, SHIELD_RAISED_LIGHT])
    } else {
        (&Tokens::DARK, [WARNING_DARK, DANGER_DARK, SUCCESS_DARK, SHIELD_RAISED_DARK])
    };
    let inks: Vec<u32> = [base.text, base.muted, base.faint, base.accent].into_iter().chain(fixed).collect();
    keeps_readable(fill, own, &inks, &[base.well, base.hover, base.pressed, base.control])
}

/// Whether every one of the `inks` drawn on `fill` stays at least as readable as on `own`, or
/// reaches 4.5:1, also under each of the `tints`; false for a fill that is not opaque.
pub fn keeps_readable(fill: u32, own: u32, inks: &[u32], tints: &[u32]) -> bool {
    let states = |fill: u32| std::iter::once(fill).chain(tints.iter().map(move |t| over(*t, fill)));
    fill & 0xff == 0xff && inks.iter().all(|&ink| states(fill).zip(states(own)).all(|(on, own)| contrast(ink, on) >= contrast(ink, own).min(4.5)))
}

/// White, as on macOS: a switch's knob in every theme, and the label `on_fill` prefers on a fill.
pub const ON_ACCENT: u32 = 0xf4f9fdff;

/// The fill of a row the keyboard is on: the surface in a light scheme, the pressed tint in a dark one.
pub fn lifted(tokens: &Tokens, light: bool) -> u32 {
    if light { tokens.surface } else { tokens.pressed }
}

/// An off switch's track: the faint colour, a quarter as strong in a light scheme, where faint
/// text's dark grey would read as a dark, switched-on track, made as opaque as it needs to keep
/// 3:1 on every background a switch sits on (the surface or panel, a card on it, its row hovered,
/// pressed or lifted), or else the blend towards white or black closest to 3:1 on all of them
/// and against the knob.
pub fn switch_off(tokens: &Tokens, light: bool) -> u32 {
    let surface = tokens.surface | 0xff;
    let backgrounds: Vec<u32> = [surface, over(tokens.panel, surface)]
        .into_iter()
        .flat_map(|base| {
            let card = over(tokens.panel_row, base);
            let rows = [tokens.hover, tokens.pressed, lifted(tokens, light)].map(|fill| over(fill, card));
            [base, card].into_iter().chain(rows)
        })
        .collect();
    let rgb = tokens.faint & !0xff;
    let start = if light { (tokens.faint & 0xff) / 4 } else { tokens.faint & 0xff };
    (start..=0xff).map(|a| rgb | a).find(|&c| backgrounds.iter().all(|&bg| contrast(c, bg) >= 3.)).unwrap_or_else(|| {
        let score = |c: u32| backgrounds.iter().map(|&bg| contrast(c, bg).min(contrast(ON_ACCENT, over(c, bg)))).fold(3., f32::min);
        (0..=0xff)
            .step_by(4)
            .flat_map(|a| [over(0xffffff00 | a, rgb | 0xff), over(a, rgb | 0xff)])
            .map(|c| (c, score(c)))
            .fold((rgb | 0xff, f32::MIN), |best, next| if next.1 > best.1 { next } else { best })
            .0
    })
}

/// Whether a page in `colour` (`0xRRGGBBAA`) reads as light, so that light glass fits over it.
pub fn reads_light(colour: u32) -> bool {
    luminance(colour) > 0.3
}

/// The colour a page shows under forced dark mode, which inverts the light ones.
pub fn forced_dark(colour: u32) -> u32 {
    if reads_light(colour) { !colour | 0xff } else { colour }
}

/// WCAG contrast ratio of two colours; `fg`'s alpha is composited over `bg`.
pub fn contrast(fg: u32, bg: u32) -> f32 {
    let bg = bg | 0xff;
    let (a, b) = (luminance(over(fg, bg)), luminance(bg));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The label colour on `fill` (`0xRRGGBBAA`) drawn over `behind`, such as a primary button in a
/// theme's accent, which may be translucent: white as on macOS while it keeps 3:1 there,
/// otherwise the light scheme's text.
pub fn on_fill(fill: u32, behind: u32) -> u32 {
    let fill = over(fill, behind | 0xff);
    if contrast(ON_ACCENT, fill) >= 3. { ON_ACCENT } else { Tokens::LIGHT.text }
}

const MONOGRAM: [u32; 10] = [0xff453a, 0xff9f0a, 0xe6b800, 0x30d158, 0x40c8e0, 0x0a84ff, 0x5e5ce6, 0xbf5af2, 0xff375f, 0x8e8e93];

/// The fill, `0xRRGGBB`, behind the initial of a site that shows no icon. A host keeps its colour
/// on every client and in every session.
pub fn monogram(host: &str) -> u32 {
    let hash = host.bytes().fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
    MONOGRAM[hash as usize % MONOGRAM.len()]
}

/// Text colours and the contrast each needs on every background: body text, secondary text, the
/// space name and placeholders.
const FLOORS: [(&str, f32); 4] = [("text", 4.5), ("muted", 4.5), ("space-label", 3.), ("faint", 4.5)];

/// The accent's contrast floor where it is drawn as text or a focus ring (`Tokens::accent_text`).
pub const ACCENT_TEXT_FLOOR: f32 = 4.5;

pub const WASH_ANGLE: f32 = 155.;

/// The opacity of the wash's stops: 38, 20, 10, 7, 10, 18 and 28 percent, a curve without a fold in the middle.
const WASH: [u32; 7] = [0x61, 0x33, 0x1a, 0x12, 0x1a, 0x2e, 0x47];

/// The contrast a mark that is not text needs on every background (`Tokens::mark`).
pub const MARK_FLOOR: f32 = 3.;

/// How far a primary control's fill moves towards white or black when hovered or pressed.
const ACCENT_SHADE: f32 = 0.15;

fn text_slot<'a>(t: &'a mut Tokens, name: &str) -> &'a mut u32 {
    match name {
        "text" => &mut t.text,
        "muted" => &mut t.muted,
        "space-label" => &mut t.space_label,
        _ => &mut t.faint,
    }
}

/// `fg` itself when it reaches `floor` on every one of `backgrounds`, else the first step towards
/// white, then towards black, that does; text alpha starts at least 0.6 and moves to opaque with
/// the colour.
pub fn readable(fg: u32, backgrounds: &[u32], floor: f32) -> Option<u32> {
    let passes = |c: u32| backgrounds.iter().all(|bg| contrast(c, *bg) >= floor);
    let alpha = (fg & 0xff).max(153);
    let toward = |target: u32| {
        (1..=20).map(move |step| {
            let k = step as f32 / 20.;
            let mix = |shift: u32| ((fg >> shift & 0xff) as f32 * (1. - k) + (target >> shift & 0xff) as f32 * k).round() as u32;
            (mix(24) << 24) | (mix(16) << 16) | (mix(8) << 8) | (alpha as f32 + (255 - alpha) as f32 * k).round() as u32
        })
    };
    std::iter::once(fg).chain(toward(0xffffff00)).chain(toward(0)).find(|c| passes(*c))
}

const MAX_SELECTED_ALPHA: u32 = 0x66;

/// The selection fill of a theme that sets none: its accent, as before `--tarn-selected` existed.
pub(crate) fn accent_selection(accent: u32) -> u32 {
    accent & 0xffffff00 | 0x52
}

impl Tokens {
    /// The theme's tokens with `rgb` (`0xRRGGBB`), the user's pick, as the accent. A selection
    /// fill taken from the theme's accent follows it while the row text, moved as the contrast
    /// check moves it, stays readable on it; otherwise the selection and text stay the theme's.
    pub fn with_accent(&self, rgb: u32) -> Tokens {
        let accent = rgb << 8 | 0xff;
        let mut t = *self;
        t.replace_accent(accent);
        (t.accent_hover, t.accent_pressed) = (None, None);
        let rows = FLOORS.into_iter().try_for_each(|(name, floor)| {
            let backgrounds = t.backgrounds_for();
            let slot = text_slot(&mut t, name);
            readable(*slot, &backgrounds, floor).map(|c| *slot = c)
        });
        if rows.is_some() { t } else { Tokens { accent, accent_hover: None, accent_pressed: None, ..*self } }
    }

    fn replace_accent(&mut self, accent: u32) {
        if self.selected == accent_selection(self.accent) {
            self.selected = accent_selection(accent);
        }
        self.accent = accent;
    }

    /// Every background text sits on: opaque over the backdrop, or, in the Glass design, over the
    /// backdrop over a white and a black desktop.
    fn text_backgrounds(&self) -> Vec<u32> {
        let plain = self.plain_backgrounds(&self.layers());
        let wells: Vec<u32> = plain.iter().map(|bg| over(self.well, *bg)).collect();
        [plain, wells].concat()
    }

    /// The colours `share` of the way from this theme to `to`, for a swipe from one space to the
    /// next; everything that is no colour is the nearer one's. Where text would read worse on the
    /// way than 4.5:1 and than at both ends, the nearer theme shows instead.
    pub fn blend(&self, to: &Tokens, share: f32) -> Tokens {
        let share = if share.is_finite() { share.clamp(0., 1.) } else { 0. };
        let (mut from, mut to) = (*self, *to);
        let near = if share < 0.5 { from } else { to };
        if share == 0. || share == 1. {
            return near;
        }
        let mut out = near;
        for (_, slot) in COLORS {
            *slot(&mut out) = blend(*slot(&mut from), *slot(&mut to), share);
        }
        for (_, slot) in ACCENT_COLORS {
            *slot(&mut out) = slot(&mut from).zip(*slot(&mut to)).map(|(a, b)| blend(a, b, share));
        }
        let gradients: [fn(&mut Tokens) -> &mut Gradient; 2] = [|t| &mut t.backdrop, |t| &mut t.sidebar];
        for part in gradients {
            let (a, b) = (*part(&mut from), *part(&mut to));
            (part(&mut out).from, part(&mut out).to) = (blend(a.from, b.from, share), blend(a.to, b.to, share));
        }
        let worst = |t: &Tokens, ink: u32| t.backgrounds_for().iter().map(|bg| contrast(ink, *bg)).fold(f32::INFINITY, f32::min);
        let inks: [fn(&Tokens) -> u32; 3] = [|t| t.text, |t| t.muted, |t| t.faint];
        let reads = inks.iter().all(|ink| worst(&out, ink(&out)) >= worst(&from, ink(&from)).min(worst(&to, ink(&to))).min(4.5));
        if reads { out } else { near }
    }

    /// The backgrounds text sits on, also under the selected, hover and pressed fills of the
    /// sidebar, the backdrop, pop-ups (`surface`) and settings rows (`panel_row` on `panel`).
    fn backgrounds_for(&self) -> Vec<u32> {
        let all = self.text_backgrounds();
        let rows = self.row_backgrounds();
        let filled = [self.selected, self.hover, self.pressed].into_iter().flat_map(|f| rows.iter().map(move |bg| over(f, *bg)));
        all.into_iter().chain(filled).collect()
    }

    fn row_backgrounds(&self) -> Vec<u32> {
        let panels = self.plain_backgrounds(&[self.panel]);
        let settings = panels.iter().map(|p| over(self.panel_row, *p));
        self.plain_backgrounds(&[self.panel, self.surface, self.sidebar.from, self.sidebar.to, self.backdrop.from, self.backdrop.to])
            .into_iter()
            .chain(settings)
            .collect()
    }

    fn plain_backgrounds(&self, layers: &[u32]) -> Vec<u32> {
        if self.see_through {
            self.text_backgrounds_over_desktops(layers)
        } else {
            let base = self.backdrop.from | 0xff;
            layers.iter().map(|bg| over(*bg, base)).collect()
        }
    }

    /// The sidebar as Classic draws it, for a card over the page, where nothing may show through.
    pub fn sidebar_card(&self) -> Gradient {
        let s = self.sidebar;
        if self.see_through { Gradient { from: s.from | 0xff, to: s.to | 0xff, ..s } } else { s }
    }

    fn layers(&self) -> [u32; 9] {
        [self.page, self.panel, self.panel_nav, self.panel_row, self.surface, self.sidebar.from, self.sidebar.to, self.backdrop.from, self.backdrop.to]
    }

    /// Over a desktop, plus the opaque sidebar a card over the page paints.
    fn text_backgrounds_over_desktops(&self, layers: &[u32]) -> Vec<u32> {
        let desktops = [0xffffffff, 0x000000ff];
        let ends = [self.backdrop.from, self.backdrop.to];
        let mut bases: Vec<u32> = ends.iter().map(|e| e | 0xff).chain(ends.iter().flat_map(|e| desktops.iter().map(move |d| over(*e, *d)))).collect();
        bases.sort_unstable();
        bases.dedup();
        let card = self.sidebar_card();
        let cards = [card.from, card.to];
        bases.iter().copied().chain(bases.iter().flat_map(|base| layers.iter().map(|bg| over(*bg, *base)))).chain(cards).collect()
    }

    /// Whether the edge of a raised card or control is an outline in its own right, at least 3:1
    /// against the rows it frames (`panel_row` on `panel`, over a white and a black desktop), as
    /// in High Contrast; Glass keeps such edges as they are. It reads no colour `glass` changes,
    /// so the answer is the same before and after it.
    pub fn outlined(&self) -> bool {
        [0xffffffff, 0x000000ff].into_iter().all(|desktop| contrast(self.ring, over(self.panel_row, over(self.panel, desktop))) >= 3.)
    }

    /// The accent a phone lays over the backdrop of its start page and tab overview: even stops along `WASH_ANGLE`.
    pub fn wash(&self) -> [u32; WASH.len()] {
        WASH.map(|alpha| self.accent & 0xffffff00 | alpha)
    }

    /// Every colour the wash makes of the backdrop beneath it.
    pub fn washed(&self) -> Vec<u32> {
        let ground = self.backdrop;
        [ground.from, ground.to].map(|c| over(c, self.page | 0xff)).iter().flat_map(|bg| self.wash().map(|w| over(w, *bg))).collect()
    }

    /// The accent where it is text or a focus ring: the accent itself while it keeps
    /// `ACCENT_TEXT_FLOOR` on every background, otherwise lightened or darkened until it does.
    pub fn accent_text(&self) -> u32 {
        readable(self.accent | 0xff, &self.text_backgrounds(), ACCENT_TEXT_FLOOR).unwrap_or(self.text)
    }

    /// Text and glyphs on the accent, such as a primary button's label: the theme's
    /// `--tarn-on-accent` while it keeps `MARK_FLOOR` on the accent, else what `on_fill` picks.
    pub fn on_accent(&self) -> u32 {
        let fill = over(self.accent, self.surface | 0xff);
        self.on_accent.filter(|&c| contrast(c, fill) >= MARK_FLOOR).unwrap_or_else(|| on_fill(self.accent, self.surface))
    }

    /// The accent's fill under the pointer: the theme's while the label keeps `MARK_FLOOR` on it,
    /// drawn over the surface or over the accent, else the accent a shade lighter, or darker where lighter would not keep it.
    pub fn accent_hover(&self) -> u32 {
        self.accent_state(self.accent_hover, [0xffffffff, 0x000000ff])
    }

    /// The accent's fill while pressed: as `accent_hover`, a shade darker before lighter.
    pub fn accent_pressed(&self) -> u32 {
        self.accent_state(self.accent_pressed, [0x000000ff, 0xffffffff])
    }

    fn accent_state(&self, own: Option<u32>, towards: [u32; 2]) -> u32 {
        let label = self.on_accent();
        let surface = self.surface | 0xff;
        let keeps = |fill: u32| [surface, over(self.accent, surface)].into_iter().all(|bg| contrast(label, over(fill, bg)) >= MARK_FLOOR);
        own.into_iter().chain(towards.map(|t| toward(self.accent, t, ACCENT_SHADE))).find(|&c| keeps(c)).unwrap_or(self.accent)
    }

    /// A small mark in `color` (`0xRRGGBBAA`), such as the current space's dot: the colour itself
    /// while it keeps `MARK_FLOOR` on every background, otherwise lightened or darkened until it does.
    pub fn mark(&self, color: u32) -> u32 {
        readable(color | 0xff, &self.text_backgrounds(), MARK_FLOOR).unwrap_or(self.space_label)
    }

    /// A space's dot where it stands out: the private space's warning colour, the space's own
    /// colour (`0xRRGGBB`), or the space label's colour, each kept readable as a `mark`.
    pub fn space_mark(&self, color: Option<u32>, private: bool, light: bool) -> u32 {
        match (private, color) {
            (true, _) => self.mark(if light { WARNING_LIGHT } else { WARNING_DARK }),
            (false, Some(rgb)) => self.mark(rgb << 8 | 0xff),
            (false, None) => self.space_label,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Corners {
    Square,
    Theme,
    #[default]
    Round,
    Rounder,
}

impl Corners {
    pub const ALL: [Corners; 4] = [Corners::Square, Corners::Theme, Corners::Round, Corners::Rounder];

    pub fn label(self) -> &'static str {
        match self {
            Corners::Square => "Square",
            Corners::Theme => "Theme",
            Corners::Round => "Round",
            Corners::Rounder => "Rounder",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Corners::Square => "square",
            Corners::Theme => "theme",
            Corners::Round => "round",
            Corners::Rounder => "rounder",
        }
    }

    pub fn parse(s: &str) -> Option<Corners> {
        Corners::ALL.into_iter().find(|c| c.name() == s)
    }

    fn radii(self) -> Option<[f32; 6]> {
        match self {
            Corners::Theme => None,
            Corners::Square => Some([2., 3., 4., 5., 6., 8.]),
            Corners::Round => Some([8., 11., 14., 18., 20., 24.]),
            Corners::Rounder => Some([10., 13., 16., 20., 22., 24.]),
        }
    }

    /// `radius` with these corners: Square sets its own small radii, Round and Rounder never make
    /// a theme's corners less round, and none go past 24.
    pub fn apply(self, radius: [f32; 6]) -> [f32; 6] {
        match (self, self.radii()) {
            (_, None) => radius,
            (Corners::Square, Some(table)) => table,
            (_, Some(table)) => std::array::from_fn(|i| radius[i].max(table[i]).min(24.)),
        }
    }

    /// One corner of a shell whose own radius there is `own`: a `theme` that sets another than
    /// Tarn's at this `slot` of `Tokens::radius` goes first, then these corners apply.
    pub fn shape(self, slot: usize, own: f32, theme: [f32; 6]) -> f32 {
        let mut radius = theme;
        if theme[slot] == Tokens::DARK.radius[slot] {
            radius[slot] = own;
        }
        self.apply(radius)[slot]
    }
}

/// The Glass design's settings: how see-through the window is (0 to 100), whether the desktop
/// behind it is blurred, and how round its corners are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Glass {
    pub transparency: u8,
    pub blur: bool,
    pub corners: Corners,
}

impl Default for Glass {
    fn default() -> Self {
        Glass { transparency: 60, blur: true, corners: Corners::default() }
    }
}

/// What a window can be drawn over: nothing (opaque), the desktop, or the blurred desktop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backing {
    Opaque,
    Clear,
    Blurred,
}

/// `c` as Classic draws it over `under`, made `alpha` opaque.
fn fade(c: u32, under: u32, alpha: f32) -> u32 {
    (over(c, under) & !0xff) | (alpha * 255.).round() as u32
}

fn soften(c: u32) -> u32 {
    (c & !0xff) | ((c & 0xff) as f32 * 0.6).round() as u32
}

/// `a` moved `k` of the way to `b`, keeping `a`'s alpha; colours are `0xRRGGBBAA`.
pub fn toward(a: u32, b: u32, k: f32) -> u32 {
    let k = k.clamp(0., 1.);
    let mix = |shift: u32| ((a >> shift & 0xff) as f32 * (1. - k) + (b >> shift & 0xff) as f32 * k).round() as u32;
    (mix(24) << 24) | (mix(16) << 16) | (mix(8) << 8) | (a & 0xff)
}

/// `base` tinted with up to two colours (`0xRRGGBB`): the backdrop and sidebar run from the first
/// to the second at `angle`, and the panels take a little of the first. `intensity` (0 to 100) is
/// how strong the tint is. The theme parser still lifts text to its contrast floor.
pub fn tinted(base: &Tokens, colours: [u32; 2], intensity: u8, angle: f32, scheme: Scheme) -> Tokens {
    let k = f32::from(intensity.min(100)) / 100.;
    let shade = |rgb: u32| match scheme {
        Scheme::Dark => toward(rgb << 8 | 0xff, 0x000000ff, 0.62),
        Scheme::Light => toward(rgb << 8 | 0xff, 0xffffffff, 0.72),
    };
    let (a, b) = (shade(colours[0]), shade(colours[1]));
    let glow = toward(colours[0] << 8 | 0xff, 0xffffffff, 0.45);
    let follows_accent = base.selected == accent_selection(base.accent);
    let mut t = Tokens { accent: colours[0] << 8 | 0xff, accent_hover: None, accent_pressed: None, ..*base };
    t.backdrop = Gradient { angle, from: toward(base.backdrop.from, a, k), to: toward(base.backdrop.to, b, k) };
    t.sidebar = Gradient { angle, from: toward(base.sidebar.from, a, k * 0.9), to: toward(base.sidebar.to, b, k * 0.9) };
    for slot in [&mut t.surface, &mut t.page, &mut t.panel, &mut t.panel_nav, &mut t.panel_row] {
        *slot = toward(*slot, a, k * 0.5);
    }
    for slot in [
        &mut t.sidebar_edge,
        &mut t.surface_edge,
        &mut t.separator,
        &mut t.raised,
        &mut t.group,
        &mut t.hover,
        &mut t.pressed,
        &mut t.hairline,
        &mut t.selected,
    ] {
        *slot = toward(*slot, glow, k * 0.6);
    }
    if follows_accent {
        t.selected = accent_selection(t.accent);
    }
    t.space_label = toward(t.space_label, glow, k * 0.5);
    t.fog = [toward(t.fog[0], a, k), toward(t.fog[1], b, k), t.fog[2], toward(t.fog[3], glow, k)];
    t
}

/// `tokens` in the Glass design: rounder corners, softer edges and, where `can` allows, a window
/// that shows the desktop. Returns the tokens, how the window is backed and the transparency
/// reached, which is the requested one unless text could not stay readable on a light and a dark
/// desktop at once, when it steps down until it can.
pub fn glass(tokens: &Tokens, glass: Glass, can: Backing) -> (Tokens, Backing, u8) {
    let mut t = *tokens;
    t.radius = glass.corners.apply(t.radius);
    if glass.corners == Corners::Square {
        t.control_radius = t.control_radius.min(t.radius[0]);
    }
    if !t.outlined() {
        for edge in [&mut t.sidebar_edge, &mut t.surface_edge, &mut t.hairline, &mut t.separator] {
            *edge = soften(*edge);
        }
    }
    t.shadow = (t.shadow * 1.15).min(1.5);
    if can == Backing::Opaque {
        return (t, Backing::Opaque, 0);
    }
    let mut percent = glass.transparency.min(100);
    while percent > 0 {
        let f = percent as f32 / 100.;
        let mut c = t;
        c.see_through = true;
        let (backdrop, sidebar) = (1. - 0.70 * f, 1. - 0.75 * f);
        let (from, to) = (over(t.backdrop.from, 0x000000ff), over(t.backdrop.to, 0x000000ff));
        c.backdrop = Gradient { from: fade(from, from, backdrop), to: fade(to, to, backdrop), ..t.backdrop };
        c.sidebar = Gradient { from: fade(t.sidebar.from, from, sidebar), to: fade(t.sidebar.to, to, sidebar), ..t.sidebar };
        let readable_text = FLOORS.iter().try_for_each(|(name, floor)| {
            let backgrounds = c.backgrounds_for();
            let slot = text_slot(&mut c, name);
            readable(*slot, &backgrounds, *floor).map(|r| *slot = r)
        });
        if readable_text.is_some() && readable(c.accent | 0xff, &c.text_backgrounds(), ACCENT_TEXT_FLOOR).is_some() {
            let backing = if glass.blur && can == Backing::Blurred { Backing::Blurred } else { Backing::Clear };
            return (c, backing, percent);
        }
        percent = percent.saturating_sub(5);
    }
    (t, Backing::Opaque, 0)
}

/// Liquid Glass where the system draws none: what the shell paints under a glass control.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrawnGlass {
    pub tint: u32,
    pub rim: u32,
    pub rim_low: u32,
    pub sheen: u32,
}

const DRAWN_GLASS_MOST_CLEAR: f32 = 0.45;

/// What a drawn glass control lies over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Behind {
    /// The window's own backdrop and sidebar, such as a toolbar button.
    Window,
    /// A web page of any colour, such as a pop-up or the command bar.
    Page,
}

/// The surface as glass letting `clearness` percent of the most a drawn glass may show through,
/// held back until every text colour stays readable on what lies `behind`: Tarn's backdrop and
/// sidebar, also over a white and a black desktop while the window is see-through, or a white
/// and a black page.
pub fn drawn_glass(t: &Tokens, clearness: u8, behind: Behind) -> DrawnGlass {
    let light = luminance(t.surface) > 0.5;
    let mut opacity = 1. - f32::from(clearness.min(100)) / 100. * DRAWN_GLASS_MOST_CLEAR;
    let tint = |opacity: f32| t.surface & 0xffffff00 | (opacity * 255.).round() as u32;
    let desktops = [0xffffffff, 0x000000ff];
    let unders: Vec<u32> = match behind {
        Behind::Window if t.see_through => {
            let windows: Vec<u32> = [t.backdrop.from, t.backdrop.to].iter().flat_map(|e| desktops.map(|d| over(*e, d))).collect();
            let sidebars = windows.iter().flat_map(|w| [t.sidebar.from, t.sidebar.to].map(|s| over(s, *w)));
            windows.iter().copied().chain(sidebars).collect()
        }
        Behind::Window => [t.backdrop.from, t.backdrop.to, t.sidebar.from, t.sidebar.to].iter().map(|c| over(*c, t.backdrop.from | 0xff)).collect(),
        Behind::Page => desktops.to_vec(),
    };
    let readable_on = |tint: u32| {
        let backgrounds: Vec<u32> = unders.iter().map(|u| over(tint, *u)).collect();
        [t.text, t.muted, t.faint].iter().all(|fg| readable(*fg, &backgrounds, 4.5) == Some(*fg))
    };
    while opacity < 1. && !readable_on(tint(opacity)) {
        opacity = (opacity + 0.02).min(1.);
    }
    let (rim, rim_low, sheen) = if light { (0xffffffe6, 0x14284614, 0xffffff99) } else { (0xffffff33, 0xffffff0d, 0xffffff1a) };
    DrawnGlass { tint: tint(opacity), rim, rim_low, sheen }
}

/// The system's Liquid Glass under a Tarn pop-up over a grey page, as measured on screen on
/// macOS 26 with Tarn's own surface as the tint: by kind of pop-up (`GlassPopup`), scheme (dark,
/// light) and style (frosted, clear), at clearness 0, 30, 70 and 100, the grey of the glass over a
/// page of grey 17, 128 and 255. The system does not blend the tint over the page, and draws a
/// large or focused pop-up's glass differently from a small one's, so this is measured rather than
/// derived; another theme's tint is not modelled.
const SYSTEM_GLASS: [[[[[u8; 3]; 4]; 2]; 2]; 3] = [
    [
        [[[61, 150, 203], [54, 143, 195], [45, 134, 186], [38, 127, 180]], [[28, 42, 58], [31, 64, 102], [34, 94, 162], [37, 116, 207]]],
        [[[117, 165, 218], [124, 171, 223], [133, 181, 233], [140, 188, 240]], [[246, 255, 255], [198, 232, 255], [133, 190, 253], [83, 158, 244]]],
    ],
    [
        [[[60, 134, 138], [53, 127, 130], [44, 118, 121], [37, 111, 114]], [[28, 42, 58], [31, 64, 102], [34, 94, 162], [37, 116, 207]]],
        [[[117, 165, 218], [124, 171, 223], [133, 181, 233], [140, 188, 240]], [[246, 255, 255], [198, 232, 255], [133, 190, 253], [83, 158, 244]]],
    ],
    [
        [[[48, 57, 57], [47, 73, 76], [46, 97, 101], [46, 115, 120]], [[31, 50, 68], [36, 81, 124], [43, 122, 198], [48, 154, 255]]],
        [[[255, 255, 255], [228, 249, 255], [182, 224, 255], [146, 204, 253]], [[234, 255, 255], [178, 231, 255], [104, 187, 255], [48, 154, 255]]],
    ],
];
const SYSTEM_GLASS_CLEARNESS: [f32; 4] = [0., 30., 70., 100.];
const SYSTEM_GLASS_UNDER: [f32; 3] = [17., 128., 255.];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SystemGlass {
    pub popup: GlassPopup,
    pub light: bool,
    pub clear: bool,
    pub clearness: u8,
}

/// The kind of pop-up window the glass is in, which the system draws differently.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlassPopup {
    /// A small one that does not take the keyboard, such as a toast or a tooltip.
    Small,
    /// A large one that does not take the keyboard, such as the command bar or the tab hover card.
    Large,
    /// One that takes the keyboard, such as the site or downloads popover.
    Focused,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlassInk {
    pub text: u32,
    pub muted: u32,
    pub faint: u32,
    pub accent_text: u32,
    pub hairline: u32,
    pub ring: u32,
    pub warning: u32,
    pub danger: u32,
    pub success: u32,
    pub shield_raised: u32,
    /// The card is drawn on the theme's opaque fill instead of the glass, in the theme's and the
    /// scheme's own colours: on this glass the security colours could not be told apart.
    pub opaque: bool,
}

/// The fixed security colours, dark then light: warning, danger, success, raised Shield.
const TONES: [[u32; 2]; 4] =
    [[WARNING_DARK, WARNING_LIGHT], [DANGER_DARK, DANGER_LIGHT], [SUCCESS_DARK, SUCCESS_LIGHT], [SHIELD_RAISED_DARK, SHIELD_RAISED_LIGHT]];
const TONE_FLOOR: f32 = 4.5;
/// Below this contrast of black or white on the glass, the security colours that reach
/// `TONE_FLOOR` there come closer than 0.04 in OKLab, so the card turns opaque.
const GLASS_ROOM: f32 = 5.5;

fn srgb(l: f32) -> f32 {
    255. * if l <= 0.003_130_8 { l * 12.92 } else { 1.055 * l.powf(1. / 2.4) - 0.055 }
}

fn between(xs: &[f32], x: f32) -> (usize, f32) {
    let i = xs.windows(2).position(|w| x <= w[1]).unwrap_or(xs.len() - 2);
    (i, (x - xs[i]) / (xs[i + 1] - xs[i]))
}

/// The glass over a page in `under`; a translucent page colour shows over the white an engine
/// draws beneath a page.
pub fn system_glass(glass: SystemGlass, under: u32) -> u32 {
    let table = SYSTEM_GLASS[glass.popup as usize][usize::from(glass.light)][usize::from(glass.clear)];
    let (u, ku) = between(&SYSTEM_GLASS_UNDER, srgb(luminance(over(under, 0xffffffff))));
    let at = |row: [u8; 3]| f32::from(row[u]) + (f32::from(row[u + 1]) - f32::from(row[u])) * ku;
    let (c, kc) = between(&SYSTEM_GLASS_CLEARNESS, f32::from(glass.clearness.min(100)));
    let grey = (at(table[c]) + (at(table[c + 1]) - at(table[c])) * kc).round().clamp(0., 255.) as u32;
    grey << 24 | grey << 16 | grey << 8 | 0xff
}

/// `fg` on `glass`, moved towards black or white, whichever reads better there, and made opaque
/// step by step until it reaches `floor`; one of the two reaches 4.5:1 on any colour.
fn on_glass(fg: u32, glass: u32, floor: f32) -> u32 {
    let target = if contrast(0x000000ff, glass) >= contrast(0xffffffff, glass) { 0x000000ff } else { 0xffffffff };
    let mix = |k: f32| {
        let at = |shift: u32| ((fg >> shift & 0xff) as f32 * (1. - k) + (target >> shift & 0xff) as f32 * k).round() as u32;
        at(24) << 24 | at(16) << 16 | at(8) << 8 | at(0)
    };
    (0..=20).map(|step| mix(step as f32 / 20.)).find(|c| contrast(*c, glass) >= floor).unwrap_or(target)
}

fn oklab(c: u32) -> [f32; 3] {
    let [r, g, b] = [24, 16, 8].map(|shift| channel(c >> shift & 0xff));
    let [l, m, s] = [
        0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b,
        0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b,
        0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b,
    ]
    .map(f32::cbrt);
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

/// The most saturated colour of OKLCH `hue` at OKLab lightness `l` that sRGB can show.
fn oklch_in_gamut(l: f32, hue: f32) -> u32 {
    let linear = |chroma: f32| {
        let (a, b) = (chroma * hue.cos(), chroma * hue.sin());
        let [l, m, s] =
            [l + 0.396_337_78 * a + 0.215_803_76 * b, l - 0.105_561_346 * a - 0.063_854_17 * b, l - 0.089_484_18 * a - 1.291_485_5 * b].map(|v| v * v * v);
        [
            4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
            -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
            -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
        ]
    };
    let (mut inside, mut outside) = (0., 0.4);
    for _ in 0..16 {
        let mid = (inside + outside) / 2.;
        if linear(mid).iter().all(|v| (0. ..=1.).contains(v)) { inside = mid } else { outside = mid }
    }
    let [r, g, b] = linear(inside).map(|v| srgb(v.clamp(0., 1.)).round() as u32);
    r << 24 | g << 16 | b << 8 | 0xff
}

/// `fg`'s hue on `glass` at the lightness, darker or lighter, whichever reads better there, that
/// reaches `floor` (at most 4.5:1, which black or white reaches on any colour), as saturated as
/// sRGB allows, so colours of different hues stay apart wherever the glass leaves room.
fn keep_hue_on_glass(fg: u32, glass: u32, floor: f32) -> u32 {
    let [l, a, b] = oklab(fg);
    let hue = b.atan2(a);
    let (mut short, mut reads) = (l, if contrast(0x000000ff, glass) >= contrast(0xffffffff, glass) { 0. } else { 1. });
    for _ in 0..16 {
        let mid = (short + reads) / 2.;
        if contrast(oklch_in_gamut(mid, hue), glass) >= floor { reads = mid } else { short = mid }
    }
    oklch_in_gamut(reads, hue)
}

/// A fixed security colour on `glass`: the scheme's own where it reaches `TONE_FLOOR`, else the other
/// scheme's, else the hue of the better of the two at a lightness that does (`keep_hue_on_glass`).
/// No theme or page picks it.
fn tone_on_glass([dark, light]: [u32; 2], light_scheme: bool, glass: u32) -> u32 {
    let (own, other) = if light_scheme { (light, dark) } else { (dark, light) };
    let best = if contrast(own, glass) >= contrast(other, glass) { own } else { other };
    [own, other].into_iter().find(|c| contrast(*c, glass) >= TONE_FLOOR).unwrap_or_else(|| keep_hue_on_glass(best, glass, TONE_FLOOR))
}

/// The text and security colours of a control on the system's Liquid Glass over a page in
/// `under`, when the theme's own would not reach their floors there: the built-in scheme that
/// reads best on the glass, each colour moved further only where it still falls short, and the
/// security colours by `tone_on_glass`. `None` keeps the theme's and the scheme's.
pub fn glass_ink(t: &Tokens, style: SystemGlass, under: u32) -> Option<GlassInk> {
    let glass = system_glass(style, under);
    let opaque = contrast(0x000000ff, glass).max(contrast(0xffffffff, glass)) < GLASS_ROOM;
    let tones = TONES.map(|pair| tone_on_glass(pair, style.light, glass));
    let own_tones = TONES.map(|[dark, light]| if style.light { light } else { dark });
    let floor = |name: &str| FLOORS.iter().find(|(n, _)| *n == name).map_or(4.5, |(_, f)| *f);
    let (text, muted, faint) = (floor("text"), floor("muted"), floor("faint"));
    let reads = |c: &Tokens| contrast(c.text, glass) >= text && contrast(c.muted, glass) >= muted && contrast(c.faint, glass) >= faint;
    let accent = t.accent_text();
    if !opaque && reads(t) && contrast(accent, glass) >= ACCENT_TEXT_FLOOR && tones == own_tones {
        return None;
    }
    let ink =
        if reads(t) { *t } else { [Tokens::LIGHT, Tokens::DARK].into_iter().max_by(|a, b| contrast(a.text, glass).total_cmp(&contrast(b.text, glass)))? };
    Some(GlassInk {
        text: on_glass(ink.text, glass, text),
        muted: on_glass(ink.muted, glass, muted),
        faint: on_glass(ink.faint, glass, faint),
        accent_text: on_glass(accent, glass, ACCENT_TEXT_FLOOR),
        hairline: ink.hairline,
        ring: ink.ring,
        warning: tones[0],
        danger: tones[1],
        success: tones[2],
        shield_raised: tones[3],
        opaque,
    })
}

/// Moves each text colour towards white or black until it reaches its floor on every background
/// it sits on. When no colour can (light and dark backgrounds mixed), the text and background
/// colours go back to the scheme's defaults. Returns what it changed.
fn enforce_contrast(t: &mut Tokens, scheme: Scheme) -> Vec<String> {
    let mut adjusted = Vec::new();
    for (name, floor) in FLOORS {
        let backgrounds = t.backgrounds_for();
        let slot = text_slot(t, name);
        let original = *slot;
        match readable(original, &backgrounds, floor) {
            Some(c) if c == original => {}
            Some(c) => {
                *slot = c;
                adjusted.push(name.to_owned());
            }
            None => {
                let d = Tokens::of(scheme);
                (t.page, t.panel, t.panel_nav, t.panel_row, t.surface, t.sidebar, t.backdrop) =
                    (d.page, d.panel, d.panel_nav, d.panel_row, d.surface, d.sidebar, d.backdrop);
                (t.text, t.muted, t.space_label, t.faint) = (d.text, d.muted, d.space_label, d.faint);
                (t.well, t.well_edge, t.selected, t.hover, t.pressed) = (d.well, d.well_edge, d.selected, d.hover, d.pressed);
                return vec!["text and backgrounds".to_owned()];
            }
        }
    }
    adjusted
}

impl std::fmt::Display for HostPattern {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HostPattern::Any => f.write_str("*"),
            HostPattern::Exact(h) => f.write_str(h),
            HostPattern::Suffix(h) => write!(f, "*.{h}"),
        }
    }
}

/// A theme file for `parsed`: the `@tarn-theme` header, the `:root` tokens and the page styles as
/// they were accepted. The colour editor writes through it, so a theme's text is regenerated.
pub fn to_css(parsed: &Parsed) -> String {
    let mut out = tokens_css(&parsed.meta, &parsed.tokens, parsed.font.as_deref());
    for sheet in &parsed.sites {
        let hosts: Vec<String> = sheet.hosts.iter().map(ToString::to_string).collect();
        out.push_str(&format!("\n@tarn-site {} {{\n  {}\n}}\n", hosts.join(", "), sheet.css));
    }
    out.push_str(&parsed.layers_css);
    out
}

fn tokens_css(meta: &Meta, tokens: &Tokens, font: Option<&str>) -> String {
    let mut out = String::from("@tarn-theme {");
    for (k, v) in [("name", &meta.name), ("author", &meta.author), ("version", &meta.version)] {
        if !v.is_empty() {
            out.push_str(&format!(" {k}: "));
            let _ = cssparser::serialize_string(v, &mut out);
            out.push(';');
        }
    }
    out.push_str(&format!(" scheme: {}; }}\n\n:root {{\n", if meta.scheme == Scheme::Light { "light" } else { "dark" }));
    let hex = |c: u32| if c & 0xff == 0xff { format!("#{:06x}", c >> 8) } else { format!("#{c:08x}") };
    for (name, g) in [("backdrop", tokens.backdrop), ("sidebar", tokens.sidebar)] {
        out.push_str(&format!("  --tarn-{name}: linear-gradient({}deg, {}, {});\n", g.angle, hex(g.from), hex(g.to)));
    }
    let mut copy = *tokens;
    for (name, slot) in COLORS {
        out.push_str(&format!("  --tarn-{name}: {};\n", hex(*slot(&mut copy))));
    }
    for (name, slot) in ACCENT_COLORS {
        if let Some(c) = *slot(&mut copy) {
            out.push_str(&format!("  --tarn-{name}: {};\n", hex(c)));
        }
    }
    for (name, r) in RADII.iter().zip(tokens.radius) {
        out.push_str(&format!("  --tarn-radius-{name}: {r}px;\n"));
    }
    match tokens.control_radius {
        PILL => out.push_str("  --tarn-radius-control: pill;\n"),
        r => out.push_str(&format!("  --tarn-radius-control: {r}px;\n")),
    }
    out.push_str(&format!("  --tarn-shadow: {};\n", tokens.shadow));
    if tokens.glass != GLASS {
        out.push_str(&format!("  --tarn-glass: {};\n", tokens.glass));
    }
    let fog = match tokens.fog_mode {
        Fog::On => "on",
        Fog::Still => "still",
        Fog::Off => "off",
    };
    out.push_str(&format!("  --tarn-fog: {fog};\n"));
    out.push_str(&format!("  --tarn-search-effect: {};\n", tokens.search_effect.name()));
    if tokens.search_colors.iter().any(Option::is_some) {
        let colors: Vec<String> = std::iter::once(tokens.search_color()).chain(tokens.search_colors.iter().flatten().copied()).map(hex).collect();
        out.push_str(&format!("  --tarn-effect-colors: {};\n", colors.join(", ")));
    } else if let Some(c) = tokens.search_color {
        out.push_str(&format!("  --tarn-search-color: {};\n", hex(c)));
    }
    for (name, value, default) in [("intensity", tokens.search_intensity, 100), ("speed", tokens.search_speed, 50)] {
        if value != default {
            out.push_str(&format!("  --tarn-effect-{name}: {value};\n"));
        }
    }
    if let Some(f) = font {
        out.push_str("  --tarn-font: ");
        let _ = cssparser::serialize_string(f, &mut out);
        out.push_str(";\n");
    }
    out.push_str("}\n");
    out
}

/// Themes compiled into the app: id, CSS. The first is the default dark theme, the second the
/// default light one.
pub const BUILT_IN: [(&str, &str); 5] = [
    ("tarn", include_str!("../themes/tarn.css")),
    ("tarn-light", include_str!("../themes/tarn-light.css")),
    ("high-contrast", include_str!("../themes/high-contrast.css")),
    ("lake", include_str!("../themes/lake.css")),
    ("lake-light", include_str!("../themes/lake-light.css")),
];

/// Themes that moved to the official catalog, byte for byte as published there, so a pick of one
/// becomes its official copy without a download. Graphite is also the base of tinted dark themes.
pub const RETIRED: [(&str, &str); 2] = [("graphite", include_str!("../themes/graphite.css")), ("ember", include_str!("../themes/ember.css"))];

pub const DARK_SETTING: &str = "theme.dark";
pub const LIGHT_SETTING: &str = "theme.light";
pub const MATCH_SYSTEM_SETTING: &str = "theme.match_system";

/// A theme the user can pick: compiled in, or a row of the `themes` table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThemeRef {
    BuiltIn(&'static str),
    Stored(Id),
}

impl ThemeRef {
    pub const DARK: ThemeRef = ThemeRef::BuiltIn(BUILT_IN[0].0);
    pub const LIGHT: ThemeRef = ThemeRef::BuiltIn(BUILT_IN[1].0);

    pub fn parse(s: &str) -> Option<ThemeRef> {
        match s.split_once(':')? {
            ("builtin", id) => BUILT_IN.iter().find(|(b, _)| *b == id).map(|(b, _)| ThemeRef::BuiltIn(b)),
            ("theme", id) => id.parse().ok().map(ThemeRef::Stored),
            _ => None,
        }
    }

    pub fn key(&self) -> String {
        match self {
            ThemeRef::BuiltIn(id) => format!("builtin:{id}"),
            ThemeRef::Stored(id) => format!("theme:{id}"),
        }
    }

    fn fallback(scheme: &str) -> ThemeRef {
        if scheme == "light" { ThemeRef::LIGHT } else { ThemeRef::DARK }
    }
}

/// Which theme shows in dark and in light appearance, and whether macOS's appearance picks
/// between them. A new install and Reset Appearance turn it on; unset, it is off and the dark
/// theme always shows, so an install from before keeps its look.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    pub dark: ThemeRef,
    pub light: ThemeRef,
    pub match_system: bool,
}

impl Selection {
    pub fn load(store: &Store) -> Selection {
        let get = |key: &str, default: ThemeRef| {
            store.setting(key).ok().flatten().and_then(|v| ThemeRef::parse(&v).or_else(|| adopt_retired(store, key, &v))).unwrap_or(default)
        };
        Selection {
            dark: get(DARK_SETTING, ThemeRef::DARK),
            light: get(LIGHT_SETTING, ThemeRef::LIGHT),
            match_system: store.setting(MATCH_SYSTEM_SETTING).ok().flatten().as_deref() == Some("on"),
        }
    }

    pub fn save(&self, store: &Store) -> Result<(), store::Error> {
        store.set_setting(DARK_SETTING, &self.dark.key())?;
        store.set_setting(LIGHT_SETTING, &self.light.key())?;
        store.set_setting(MATCH_SYSTEM_SETTING, if self.match_system { "on" } else { "off" })
    }

    /// Turns Match system on or off. With it off every pick lands in the dark slot, so turning it
    /// on moves a light theme found there, whose scheme is `dark_scheme`, to the light slot.
    pub fn set_match_system(&mut self, on: bool, dark_scheme: Scheme) {
        if on && !self.match_system && dark_scheme == Scheme::Light {
            self.light = std::mem::replace(&mut self.dark, ThemeRef::DARK);
        }
        self.match_system = on;
    }

    /// The theme to show, given whether macOS is in light appearance.
    pub fn active(&self, system_light: bool) -> &ThemeRef {
        if self.match_system && system_light { &self.light } else { &self.dark }
    }
}

/// Points the setting `key`, set to the retired built-in `value`, at that theme's official copy,
/// installing it from the compiled-in file when it is not installed yet.
fn adopt_retired(store: &Store, key: &str, value: &str) -> Option<ThemeRef> {
    let (name, css) = RETIRED.iter().find(|(name, _)| value.strip_prefix("builtin:") == Some(name))?;
    let source = format!("official:{name}");
    let installed = store.themes().ok()?.into_iter().find(|t| t.source == source).map(|t| t.id);
    let origin = Origin { sha256: crate::theme_library::sha256(css.as_bytes()), ..Default::default() };
    let id = match installed {
        Some(id) => id,
        None => save(store, 0, &source, css, origin, crate::now()).ok()?,
    };
    let adopted = ThemeRef::Stored(id);
    store.set_setting(key, &adopted.key()).ok()?;
    Some(adopted)
}

/// How much a stored theme's `source` is trusted.
pub fn source_of(stored: &str) -> Source {
    match stored {
        "yours" => Source::Yours,
        s if s.starts_with("official:") => Source::Official,
        _ => Source::Unverified,
    }
}

/// The theme in use and why it may differ from the one chosen.
#[derive(Clone, Debug, PartialEq)]
pub struct Active {
    pub id: ThemeRef,
    pub parsed: Parsed,
    pub source: Source,
    /// Whether its page styles may apply at all (per-profile switches come on top).
    pub page_css: bool,
    /// Set when the chosen theme could not be used and a built-in one shows instead.
    pub notice: Option<String>,
}

fn built_in(id: &ThemeRef) -> Option<Active> {
    let ThemeRef::BuiltIn(name) = id else { return None };
    let css = BUILT_IN.iter().find(|(b, _)| b == name)?.1;
    let parsed = parse(css, Source::BuiltIn).ok()?;
    Some(Active { id: id.clone(), parsed, source: Source::BuiltIn, page_css: true, notice: None })
}

/// Loads `wanted`. A missing, unreadable or revoked stored theme falls back to the built-in theme
/// of its scheme with a notice, and its row is kept.
/// `withdrawn` gets a stored theme's file hash and GitHub repository id (0 for none).
pub fn resolve(store: &Store, wanted: &ThemeRef, withdrawn: &dyn Fn(&str, i64) -> bool) -> Active {
    let fallback = |scheme: &str, notice: String| Active { notice: Some(notice), ..built_in(&ThemeRef::fallback(scheme)).expect("built-in themes parse") };
    match wanted {
        ThemeRef::BuiltIn(_) => built_in(wanted).unwrap_or_else(|| fallback("dark", "The chosen theme is not part of this version of Tarn.".to_owned())),
        ThemeRef::Stored(id) => match store.theme(*id) {
            Ok(Some(row)) => load_row(&row).unwrap_or_else(|why| fallback(&row.scheme, why)).revoked_if(withdrawn(&row.sha256, row.repo_id), || {
                fallback(&row.scheme, format!("\u{201C}{}\u{201D} was withdrawn as unsafe and is no longer used.", row.name))
            }),
            _ => fallback("dark", "The chosen theme was removed.".to_owned()),
        },
    }
}

fn load_row(row: &InstalledTheme) -> Result<Active, String> {
    let parsed = parse(&row.css, source_of(&row.source)).map_err(|e| format!("\u{201C}{}\u{201D} could not be used: {e}", row.name))?;
    Ok(Active { id: ThemeRef::Stored(row.id), parsed, source: source_of(&row.source), page_css: row.page_css, notice: None })
}

/// The setting that turns theme styles on websites off for one profile (`"off"`).
pub fn pages_setting(profile_id: Id) -> String {
    format!("theme_pages.{profile_id}")
}

/// The website sheets of `active` for the style script, as (host patterns joined by `,`, CSS):
/// every-site sheets first, each sheet once, in total at most `store::MAX_SITE_CSS`. Empty unless
/// `allowed`: the caller passes false in safe mode, in private profiles and when the profile
/// turned theme styles off.
pub fn page_sheets(active: &Active, allowed: bool) -> Vec<(String, String)> {
    if !allowed || !active.page_css {
        return Vec::new();
    }
    let (any, hosts): (Vec<_>, Vec<_>) = active.parsed.sites.iter().partition(|s| s.hosts.contains(&HostPattern::Any));
    let mut total = 0;
    let mut out = Vec::new();
    for sheet in any.into_iter().chain(hosts) {
        total += sheet.css.len();
        if total > store::MAX_SITE_CSS {
            break;
        }
        let patterns: Vec<String> = sheet.hosts.iter().map(ToString::to_string).collect();
        out.push((patterns.join(","), sheet.css.clone()));
    }
    out
}

/// A theme's text, as stored or compiled in.
pub fn css_of(store: &Store, id: &ThemeRef) -> Option<String> {
    match id {
        ThemeRef::BuiltIn(name) => BUILT_IN.iter().find(|(b, _)| b == name).map(|(_, css)| (*css).to_owned()),
        ThemeRef::Stored(id) => store.theme(*id).ok().flatten().map(|t| t.css),
    }
}

/// Where a downloaded theme came from; zero and empty for other sources.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Origin {
    pub repo_id: i64,
    pub owner_id: i64,
    pub tag: String,
    pub sha256: String,
}

/// Keeps `css` as the theme `id` (0 for a new one) from `source`. Page styles start on unless the
/// source is unverified; an existing row keeps its choice, and its origin when `origin` is empty
/// (an edit), so a copy stays tied to the file it came from.
pub fn save(store: &Store, id: Id, source: &str, css: &str, origin: Origin, now: i64) -> Result<Id, String> {
    let parsed = parse(css, source_of(source)).map_err(|e| e.to_string())?;
    let previous = (id != 0).then(|| store.theme(id).ok().flatten()).flatten();
    let origin = match &previous {
        Some(p) if origin == Origin::default() => Origin { repo_id: p.repo_id, owner_id: p.owner_id, tag: p.tag.clone(), sha256: p.sha256.clone() },
        _ => origin,
    };
    let row = InstalledTheme {
        id,
        source: source.to_owned(),
        repo_id: origin.repo_id,
        owner_id: origin.owner_id,
        tag: origin.tag,
        name: if parsed.meta.name.is_empty() { "Untitled".to_owned() } else { parsed.meta.name },
        version: parsed.meta.version,
        scheme: if parsed.meta.scheme == Scheme::Light { "light" } else { "dark" }.to_owned(),
        css: css.to_owned(),
        sha256: origin.sha256,
        page_css: previous.map_or(source_of(source) != Source::Unverified, |p| p.page_css),
        installed_at: now,
    };
    store.put_theme(&row).map_err(|e| e.to_string())
}

/// A copy of `id` the user may edit. An unverified theme's page styles are left out, since the
/// copy would be trusted as the user's own. The copy keeps the original's origin (repository and
/// file hash), so withdrawing the original withdraws the copy, and its website-styles choice.
pub fn duplicate(store: &Store, id: &ThemeRef, now: i64) -> Result<Id, String> {
    let css = css_of(store, id).ok_or("The theme is gone.")?;
    let original = match id {
        ThemeRef::BuiltIn(_) => None,
        ThemeRef::Stored(id) => store.theme(*id).ok().flatten(),
    };
    let source = match (id, &original) {
        (ThemeRef::BuiltIn(_), _) => Source::BuiltIn,
        (_, Some(t)) => source_of(&t.source),
        (_, None) => Source::Unverified,
    };
    let mut parsed = parse_as_written(&css, source).map_err(|e| e.to_string())?;
    if source == Source::Unverified {
        parsed.sites.clear();
    }
    parsed.meta.name = format!("{} Copy", if parsed.meta.name.is_empty() { "Theme" } else { &parsed.meta.name });
    parsed.meta.name.truncate(parsed.meta.name.char_indices().nth(MAX_TEXT).map_or(parsed.meta.name.len(), |(i, _)| i));
    let origin =
        original.as_ref().map_or_else(Origin::default, |t| Origin { repo_id: t.repo_id, owner_id: t.owner_id, tag: t.tag.clone(), sha256: t.sha256.clone() });
    let copy = save(store, 0, "yours", &to_css(&parsed), origin, now)?;
    if let (Some(original), Ok(Some(mut row))) = (&original, store.theme(copy)) {
        row.page_css = original.page_css;
        store.put_theme(&row).map_err(|e| e.to_string())?;
    }
    Ok(copy)
}

/// Deletes a stored theme; a dark or light choice or a space that named it goes back to the default.
pub fn remove(store: &Store, id: Id) -> Result<(), store::Error> {
    store.batch(|store| {
        store.delete_theme(id)?;
        store.clear_space_theme(&ThemeRef::Stored(id).key())?;
        let mut selection = Selection::load(store);
        if selection.dark == ThemeRef::Stored(id) {
            selection.dark = ThemeRef::DARK;
        }
        if selection.light == ThemeRef::Stored(id) {
            selection.light = ThemeRef::LIGHT;
        }
        selection.save(store)
    })
}

/// Sets one colour token of the user's theme `id` and rewrites its file.
pub fn set_color(store: &Store, id: Id, token: &str, value: &str, now: i64) -> Result<(), String> {
    let row = store.theme(id).ok().flatten().filter(|t| t.source == "yours").ok_or("Only your own themes can be edited.")?;
    let mut parsed = parse_as_written(&row.css, Source::Yours).map_err(|e| e.to_string())?;
    let mut p = Parser::new(value.trim());
    let nodes = tree(&mut p).map_err(|_| "Not a colour.")?;
    let color = color(trim(&nodes)).ok_or("Use a colour such as #1f75b0 or #1f75b080.")?;
    match token {
        "backdrop-from" => parsed.tokens.backdrop.from = color,
        "backdrop-to" => parsed.tokens.backdrop.to = color,
        "sidebar-from" => parsed.tokens.sidebar.from = color,
        "sidebar-to" => parsed.tokens.sidebar.to = color,
        "search-color" => parsed.tokens.search_color = Some(color),
        "accent" => parsed.tokens.replace_accent(color),
        name => *COLORS.iter().find(|(n, _)| *n == name).ok_or("Not a theme colour.")?.1(&mut parsed.tokens) = color,
    }
    save(store, id, "yours", &to_css(&parsed), Origin::default(), now).map(drop)
}

/// The colours the colour editor lists: name and `0xRRGGBBAA`.
pub fn editable_colors(tokens: &Tokens) -> Vec<(&'static str, u32)> {
    let mut copy = *tokens;
    let mut out = vec![
        ("backdrop-from", tokens.backdrop.from),
        ("backdrop-to", tokens.backdrop.to),
        ("sidebar-from", tokens.sidebar.from),
        ("sidebar-to", tokens.sidebar.to),
    ];
    out.extend(COLORS.iter().map(|(name, slot)| (*name, *slot(&mut copy))));
    out.push(("search-color", tokens.search_color()));
    out
}

/// `editable_colors` as the colour editor shows them: in groups, each with its name in words.
pub const COLOR_GROUPS: [(&str, &[(&str, &str)]); 6] = [
    ("Window", &[("backdrop-from", "Background, top"), ("backdrop-to", "Background, bottom"), ("page", "Tarn's own pages")]),
    (
        "Sidebar",
        &[("sidebar-from", "Sidebar, top"), ("sidebar-to", "Sidebar, bottom"), ("sidebar-edge", "Edge of the sidebar"), ("space-label", "Name of the space")],
    ),
    (
        "Cards and panels",
        &[
            ("surface", "Cards and menus"),
            ("surface-edge", "Edge of cards"),
            ("panel", "Panels"),
            ("panel-nav", "List beside a panel"),
            ("panel-row", "Rows in a panel"),
            ("group", "Groups"),
            ("well", "Fields"),
            ("well-edge", "Edge of fields"),
        ],
    ),
    (
        "Buttons and rows",
        &[
            ("accent", "Accent"),
            ("selected", "Selected"),
            ("control", "Buttons and tiles"),
            ("raised", "Raised buttons"),
            ("hover", "Under the pointer"),
            ("pressed", "While pressed"),
            ("lit", "Light on the top edge"),
            ("ring", "Keyboard focus"),
        ],
    ),
    (
        "Text and lines",
        &[("text", "Text"), ("muted", "Quiet text"), ("faint", "Quietest text"), ("separator", "Lines between rows"), ("hairline", "Fine lines")],
    ),
    (
        "Start page",
        &[
            ("search-color", "Search bar effect"),
            ("fog-1", "Backdrop, faintest"),
            ("fog-2", "Backdrop, faint"),
            ("fog-3", "Backdrop, strong"),
            ("fog-4", "Backdrop, strongest"),
        ],
    ),
];

impl Active {
    fn revoked_if(self, revoked: bool, fallback: impl FnOnce() -> Active) -> Active {
        if revoked { fallback() } else { self }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_colour_editor_names_every_colour_once() {
        let sorted = |mut names: Vec<&'static str>| {
            names.sort_unstable();
            names
        };
        let grouped = COLOR_GROUPS.iter().flat_map(|(_, of)| of.iter().map(|(name, _)| *name)).collect();
        assert_eq!(sorted(grouped), sorted(editable_colors(&Tokens::DARK).into_iter().map(|(name, _)| name).collect()));
    }

    #[test]
    fn text_reads_all_the_way_between_the_themes_of_two_spaces() {
        let all: Vec<_> = BUILT_IN.iter().map(|(name, css)| (*name, parse(css, Source::BuiltIn).unwrap())).collect();
        for (a_name, a) in &all {
            for (b_name, b) in all.iter().filter(|(_, b)| b.meta.scheme == a.meta.scheme) {
                let (a, b) = (a.tokens, b.tokens);
                assert!(a.blend(&b, 0.) == a && a.blend(&b, 1.) == b && a.blend(&b, f32::NAN) == a);
                let worst = |t: &Tokens, ink: u32| t.backgrounds_for().iter().map(|bg| contrast(ink, *bg)).fold(f32::INFINITY, f32::min);
                for step in 0..=20 {
                    let share = step as f32 / 20.;
                    let mid = a.blend(&b, share);
                    for (ink, ends) in [(mid.text, [worst(&a, a.text), worst(&b, b.text)]), (mid.muted, [worst(&a, a.muted), worst(&b, b.muted)])] {
                        assert!(worst(&mid, ink) >= ends[0].min(ends[1]).min(4.5), "{a_name} to {b_name} at {share}");
                    }
                }
            }
        }
        assert_eq!(blend(0x000000ff, 0xffffff00, 0.5), 0x80808080);
    }

    #[test]
    fn a_host_keeps_its_tile_colour_and_the_initial_reads_on_every_one() {
        assert_eq!(monogram("a.test"), 0xff9f0a);
        assert_ne!(monogram("a.test"), monogram("b.test"));
        for fill in MONOGRAM.map(|c| c << 8 | 0xff) {
            assert!(contrast(on_fill(fill, fill), fill) >= 3., "{fill:08x}");
        }
    }

    #[test]
    fn forced_dark_mode_turns_only_light_pages_dark() {
        assert_eq!(forced_dark(0xffffffff), 0x000000ff);
        assert_eq!(forced_dark(0x101418ff), 0x101418ff);
        assert!(!reads_light(forced_dark(0xf4f1eaff)));
    }

    #[test]
    fn an_off_switch_is_a_light_track_in_a_light_scheme() {
        fn drawn_on(t: &Tokens, light: bool) -> Vec<u32> {
            let surface = t.surface | 0xff;
            [surface, over(t.panel, surface)]
                .into_iter()
                .flat_map(|base| {
                    let card = over(t.panel_row, base);
                    let rows = [t.hover, t.pressed, lifted(t, light)].map(|fill| over(fill, card));
                    [base, card].into_iter().chain(rows)
                })
                .collect()
        }
        let worst = |track: u32, t: &Tokens, light: bool| drawn_on(t, light).into_iter().map(|bg| contrast(track, bg)).fold(f32::INFINITY, f32::min);
        let knob =
            |track: u32, t: &Tokens, light: bool| drawn_on(t, light).into_iter().map(|bg| contrast(ON_ACCENT, over(track, bg))).fold(f32::INFINITY, f32::min);
        assert_eq!(switch_off(&Tokens::DARK, false), Tokens::DARK.faint);
        for (id, css) in BUILT_IN.iter().chain(&RETIRED) {
            let p = parse(css, Source::BuiltIn).unwrap();
            let light = p.meta.scheme == Scheme::Light;
            let track = switch_off(&p.tokens, light);
            assert!(worst(track, &p.tokens, light) >= 3., "{id}: {}", worst(track, &p.tokens, light));
            assert!(!light || track & 0xff < p.tokens.faint & 0xff, "{id}: lighter than faint text");
        }
        let faint = Tokens { faint: Tokens::LIGHT.faint & !0xff | 0x08, ..Tokens::LIGHT };
        assert!(worst(switch_off(&faint, true), &faint, true) >= 3., "a custom theme's faint colour cannot hide the track");
        let close = Tokens { faint: Tokens::LIGHT.surface | 0xff, ..Tokens::LIGHT };
        assert!(worst(switch_off(&close, true), &close, true) >= 3., "nor can a faint colour as light as the surface");
        let pressed = Tokens { pressed: 0xffffff59, ..Tokens::DARK };
        assert!(worst(switch_off(&pressed, false), &pressed, false) >= 3., "nor a row held or raised under the keyboard");
        let grey = Tokens { surface: 0x909090ff, panel: 0x90909000, panel_row: 0, hover: 0, pressed: 0, faint: 0xc0c0c080, ..Tokens::DARK };
        let track = switch_off(&grey, false);
        assert!(worst(track, &grey, false) >= 3. && knob(track, &grey, false) >= 3., "white would hide the knob: {track:08x}");
        let split = Tokens { surface: 0x000000ff, panel: 0x777777ff, panel_row: 0xffffffff, hover: 0, pressed: 0, faint: 0x30303080, ..Tokens::DARK };
        let track = switch_off(&split, false);
        let score = |c: u32| worst(c, &split, false).min(knob(c, &split, false));
        let best = (0..=0xffu32).map(|v| score(v << 24 | v << 16 | v << 8 | 0xff)).fold(0., f32::max);
        assert!(score(track) >= best - 0.15, "no colour keeps 3:1, so the closest that the knob still stands out on: {track:08x} {} < {best}", score(track));
    }

    #[test]
    fn labels_on_a_fill_keep_three_to_one() {
        for fill in [0x1f75b0ff, 0x0a7affff, 0xa550a7ff, 0xf74f9eff, 0xff5257ff, 0xf7821bff, 0xd9a400ff, 0x62ba46ff, 0x8c8c8cff, 0xd9ecfaff, 0xffffffff] {
            assert!(contrast(on_fill(fill, 0), fill) >= 3., "{fill:08x}");
        }
        assert_eq!(on_fill(0x1f75b0ff, 0), 0xf4f9fdff, "the default accent keeps white");
        assert_eq!(on_fill(0xd9a400ff, 0), Tokens::LIGHT.text);
        assert_eq!(on_fill(0xffffff00, Tokens::DARK.surface), 0xf4f9fdff, "a clear fill shows the surface behind it");
        assert_eq!(on_fill(0xffffff00, Tokens::LIGHT.surface), Tokens::LIGHT.text);
    }

    #[test]
    fn a_theme_sets_the_label_and_states_of_the_accent() {
        let css = ":root { --tarn-accent: #ffd60a; --tarn-on-accent: #3a2a00; --tarn-accent-hover: #ffe04a; --tarn-accent-pressed: rgb(224, 184, 0); }";
        let p = parse(css, Source::Unverified).unwrap();
        assert!(p.warnings.is_empty() && !p.adjusted.iter().any(|a| a.contains("accent")), "{:?} {:?}", p.warnings, p.adjusted);
        let t = p.tokens;
        assert_eq!((t.on_accent, t.accent_hover, t.accent_pressed), (Some(0x3a2a00ff), Some(0xffe04aff), Some(0xe0b800ff)));
        assert_eq!((t.on_accent(), t.accent_hover(), t.accent_pressed()), (0x3a2a00ff, 0xffe04aff, 0xe0b800ff));
        assert_eq!(parse(&to_css(&p), Source::Yours).unwrap().tokens, t, "a copy keeps them");
        assert!(parse(":root { --tarn-on-accent: url(x) }", Source::Yours).unwrap().warnings.iter().any(|w| w.contains("--tarn-on-accent")));
    }

    #[test]
    fn the_accent_label_and_states_default_to_todays_look() {
        for t in [Tokens::DARK, Tokens::LIGHT] {
            assert_eq!((t.on_accent, t.accent_hover, t.accent_pressed), (None, None, None));
            assert_eq!(t.on_accent(), on_fill(t.accent, t.surface));
            assert_eq!(t.on_accent(), ON_ACCENT, "white on Tarn's accent");
            assert_eq!(t.accent_hover(), toward(t.accent, 0xffffffff, ACCENT_SHADE), "a shade lighter under the pointer");
            assert_eq!(t.accent_pressed(), toward(t.accent, 0x000000ff, ACCENT_SHADE), "a shade darker while pressed");
        }
        let yellow = Tokens { accent: 0xffd60aff, ..Tokens::DARK };
        assert_eq!(yellow.on_accent(), Tokens::LIGHT.text, "a pale accent takes a dark label");
        assert_eq!(yellow.accent_hover(), toward(yellow.accent, 0xffffffff, ACCENT_SHADE));
    }

    #[test]
    fn an_unreadable_accent_label_or_state_falls_back() {
        let p = parse(":root { --tarn-on-accent: #3a6fd0; --tarn-accent-hover: #ffffff; --tarn-accent-pressed: #f0f4f8 }", Source::Unverified).unwrap();
        assert_eq!(p.adjusted, ["on-accent", "accent-hover", "accent-pressed"]);
        let t = p.tokens;
        assert_eq!(t.on_accent(), on_fill(t.accent, t.surface), "a label under 3:1 on the accent gives way");
        assert_eq!((t.accent_hover(), t.accent_pressed()), (toward(t.accent, 0xffffffff, ACCENT_SHADE), toward(t.accent, 0x000000ff, ACCENT_SHADE)));
        let veil = parse(":root { --tarn-accent-hover: #ffffff80 }", Source::Unverified).unwrap();
        assert_eq!(veil.adjusted, ["accent-hover"], "a translucent fill is checked over the accent too");
        let dark_label = Tokens { accent: 0x8ab4f8ff, on_accent: Some(0x0f1b28ff), ..Tokens::DARK };
        assert_eq!(dark_label.on_accent(), 0x0f1b28ff);
        let picked = Tokens { accent_hover: Some(0x123456ff), accent_pressed: Some(0x123456ff), ..Tokens::DARK }.with_accent(0xd9a400);
        assert_eq!((picked.accent_hover, picked.accent_pressed), (None, None), "a picked accent derives its own states");
    }

    #[test]
    fn every_accent_keeps_its_label_readable_when_hovered_and_pressed() {
        let themes = BUILT_IN.iter().chain(&RETIRED).map(|(_, css)| parse(css, Source::BuiltIn).unwrap().tokens);
        for tokens in themes {
            let accents = std::iter::once(tokens.accent).chain(crate::prefs::ACCENTS.map(|(_, c)| c << 8 | 0xff)).chain([0xffd60aff, 0xffffffff, 0x000000ff]);
            for accent in accents {
                let t = Tokens { accent, ..tokens };
                for fill in [t.accent, t.accent_hover(), t.accent_pressed()] {
                    assert!(contrast(t.on_accent(), over(fill, t.surface | 0xff)) >= MARK_FLOOR, "{accent:08x}: {fill:08x}");
                }
            }
        }
    }

    #[test]
    fn the_authoring_reference_lists_every_token() {
        let reference = include_str!("../../../docs/themes.md");
        let reference = &reference[reference.find("## Authoring reference").unwrap()..];
        let names = COLORS
            .iter()
            .map(|(n, _)| (*n).to_owned())
            .chain(ACCENT_COLORS.iter().map(|(n, _)| (*n).to_owned()))
            .chain(RADII.iter().map(|r| format!("radius-{r}")))
            .chain(
                [
                    "radius-control",
                    "backdrop",
                    "sidebar",
                    "shadow",
                    "glass",
                    "fog",
                    "font",
                    "search-effect",
                    "search-color",
                    "effect",
                    "effect-colors",
                    "effect-intensity",
                    "effect-speed",
                ]
                .map(String::from),
            );
        for name in names {
            assert!(reference.contains(&format!("`--tarn-{name}`")), "--tarn-{name} is missing from the authoring reference");
        }
        for name in FIXED {
            assert!(reference.contains(&format!("`--tarn-{name}`")));
        }
    }

    #[test]
    fn built_in_themes_parse_cleanly_and_tarn_is_todays_look() {
        for (id, css) in BUILT_IN.iter().chain(&RETIRED) {
            let p = parse(css, Source::BuiltIn).unwrap();
            let lifted: &[&str] = if RETIRED.iter().any(|(r, _)| r == id) { &["faint"] } else { &[] };
            assert!(p.warnings.is_empty() && p.adjusted == lifted, "{id}: {:?} {:?}", p.warnings, p.adjusted);
            assert!(!p.meta.name.is_empty(), "{id}");
            assert!(contrast(0xf4f9fdff, p.tokens.accent) >= 4.5, "white on the accent of {id}");
        }
        let dark = parse(BUILT_IN[0].1, Source::BuiltIn).unwrap();
        assert_eq!(dark.tokens, Tokens::DARK);
        assert_eq!(dark.backdrop.map(|s| s.layers.len()), Some(4), "Tarn draws its peak over the tarn");
        let light = parse(BUILT_IN[1].1, Source::BuiltIn).unwrap();
        assert_eq!((light.tokens, light.meta.scheme), (Tokens::LIGHT, Scheme::Light));
        assert_eq!(light.backdrop.map(|s| s.layers.len()), Some(4), "Tarn Light draws the same peak");
    }

    fn built_in_tokens(id: &str) -> Tokens {
        parse(BUILT_IN.iter().chain(&RETIRED).find(|(b, _)| *b == id).unwrap().1, Source::BuiltIn).unwrap().tokens
    }

    #[test]
    fn glass_keeps_text_readable_over_any_desktop_at_every_transparency() {
        for (id, _) in BUILT_IN.iter().chain(&RETIRED) {
            assert_glass_readable(&built_in_tokens(id), id);
        }
    }

    #[test]
    fn a_theme_that_sets_few_colours_is_of_one_piece() {
        let read = |css: &str| parse(css, Source::Unverified).unwrap().tokens;
        let gold = read(":root { --tarn-backdrop: #1a1408; --tarn-sidebar: #2a210d; --tarn-surface: #30260f; --tarn-accent: #d49a1e; --tarn-text: #fff6e0; }");
        assert_eq!((gold.page, gold.panel, gold.panel_nav, gold.panel_row), (0x1a1408ff, 0x1a1408ff, 0x211b0eff, 0x30260fff));
        let bare = read(":root { --tarn-backdrop: #0d1b24; --tarn-accent: #2f8fb0; }");
        assert!(bare.sidebar != Tokens::DARK.sidebar && bare.surface != Tokens::DARK.surface, "the panels take the backdrop's colour");
        assert_eq!(secure_fill(&bare, false, |t| t.panel_nav), bare.panel_nav, "and the address field does");
        for c in gold.fog {
            assert!(c >> 24 > c >> 8 & 0xff, "{c:08x} is a warm colour, as the theme's are");
        }
        let named = read(":root { --tarn-backdrop: #1a1408; --tarn-fog-2: #46678c; --tarn-page: #0d1218; }");
        assert_eq!((named.fog[1], named.page), (0x46678cff, 0x0d1218ff), "what a theme sets stays, a default of Tarn's too");
        let clear = read(":root { --tarn-backdrop: #1a1408; --tarn-fog-2: #00000000; }");
        assert_eq!(clear.fog[1] & 0xff, 1, "clear black is a colour a theme sets");
        let text = read(":root { --tarn-text: #ffffff; }");
        assert_eq!((text.fog, text.page), (Tokens::DARK.fog, Tokens::DARK.page));
    }

    #[test]
    fn a_theme_without_a_selection_fill_keeps_its_accent_tint() {
        let red = parse(":root { --tarn-accent: #c0392b; }", Source::Unverified).unwrap().tokens;
        assert_eq!(red.selected, 0xc0392b52);
        let picked = red.with_accent(0x0a7aff);
        assert_eq!((picked.accent, picked.selected), (0x0a7affff, 0x0a7aff52));
        let slate = Tokens::DARK.with_accent(0x0a7aff);
        assert_eq!(slate.selected, Tokens::DARK.selected);
        for (id, css) in RETIRED {
            let t = parse(css, Source::Official).unwrap().tokens;
            assert_eq!(t.selected, t.accent & 0xffffff00 | 0x52, "{id}");
        }
    }

    #[test]
    fn a_mark_keeps_three_to_one_on_every_background_in_every_built_in_theme_and_glass() {
        let colours = [0x8e8e93ff, 0x30d158ff, 0x0a84ffff, 0x5e5ce6ff, 0xff9f0aff, 0xff375fff, 0x101010ff, 0xf8f8f8ff, 0xffff00ff];
        for (id, _) in BUILT_IN {
            let solid = built_in_tokens(id);
            let see_through = glass(&solid, Glass { transparency: 100, ..Glass::default() }, Backing::Clear).0;
            for t in [solid, see_through] {
                let backgrounds = t.text_backgrounds();
                for c in colours {
                    let m = t.mark(c);
                    assert!(backgrounds.iter().all(|bg| contrast(m, *bg) >= MARK_FLOOR), "{id} {c:08x} -> {m:08x}");
                }
            }
        }
        assert_eq!(Tokens::DARK.mark(0x0a84ffff), 0x0a84ffff, "a colour that already reads stays as it is");
        assert_eq!(Tokens::DARK.space_mark(None, false, false), Tokens::DARK.space_label);
        assert_eq!(Tokens::DARK.space_mark(Some(0x0a84ff), true, false), WARNING_DARK, "the private space keeps its warning colour");
        assert_eq!(Tokens::LIGHT.space_mark(Some(0x5e5ce6), false, true), Tokens::LIGHT.mark(0x5e5ce6ff));
    }

    #[test]
    fn a_sunken_fill_never_hides_the_text_typed_into_it() {
        let t = parse(":root { --tarn-well: #e8eef5; }", Source::Unverified).unwrap();
        assert!(!t.adjusted.is_empty());
        for bg in [t.tokens.panel_row, t.tokens.surface] {
            assert!(contrast(t.tokens.text, over(t.tokens.well, over(bg, t.tokens.backdrop.from | 0xff))) >= 4.5);
        }
    }

    #[test]
    fn system_glass_matches_what_was_measured_and_follows_the_page_between() {
        let frosted = |light, clearness| SystemGlass { popup: GlassPopup::Small, light, clear: false, clearness };
        assert_eq!(system_glass(frosted(false, 70), 0xffffffff), 0xbababaff);
        assert_eq!(system_glass(frosted(true, 0), 0x111111ff), 0x757575ff);
        assert_eq!(system_glass(SystemGlass { popup: GlassPopup::Small, light: true, clear: true, clearness: 100 }, 0x808080ff), 0x9e9e9eff);
        assert_eq!(system_glass(SystemGlass { popup: GlassPopup::Large, ..frosted(false, 70) }, 0xffffffff), 0x797979ff);
        assert_eq!(system_glass(SystemGlass { popup: GlassPopup::Focused, ..frosted(false, 0) }, 0xffffffff), 0x393939ff);
        let at = |grey: u32, clearness| system_glass(frosted(false, clearness), grey << 24 | grey << 16 | grey << 8 | 0xff) >> 24;
        assert!((0..255).all(|g| at(g, 50) <= at(g + 1, 50)));
        assert!(at(200, 50) < at(200, 30) && at(200, 50) > at(200, 70));
    }

    #[test]
    fn text_on_liquid_glass_turns_dark_over_a_bright_page_and_light_over_a_dark_one() {
        let (dark, light) = (Tokens::DARK, Tokens::LIGHT);
        let frosted = |light, clearness| SystemGlass { popup: GlassPopup::Small, light, clear: false, clearness };
        let over_dark = glass_ink(&dark, frosted(false, 70), 0x111111ff);
        assert!(over_dark.is_none_or(|i| (i.text, i.hairline) == (dark.text, dark.hairline)), "the theme's own scheme where its text reads");
        let ink = glass_ink(&dark, frosted(false, 70), 0xffffffff).unwrap();
        assert_eq!((ink.text, ink.hairline, ink.ring), (light.text, light.hairline, light.ring));
        assert!(glass_ink(&light, frosted(true, 70), 0xffffffff).is_none_or(|i| (i.text, i.hairline) == (light.text, light.hairline)));
    }

    #[test]
    fn warning_and_status_colours_on_liquid_glass_over_a_bright_page_stay_readable() {
        let style = SystemGlass { popup: GlassPopup::Small, light: false, clear: false, clearness: 70 };
        let glass = system_glass(style, 0xffffffff);
        assert!(contrast(WARNING_DARK, glass) < 1.5 && contrast(WARNING_LIGHT, glass) < TONE_FLOOR, "the case this covers");
        let ink = glass_ink(&Tokens::DARK, style, 0xffffffff).unwrap();
        for (tone, [dark, light]) in [ink.warning, ink.danger, ink.success, ink.shield_raised].into_iter().zip(TONES) {
            assert!(contrast(tone, glass) >= TONE_FLOOR, "{tone:08x}");
            let hue = |c: u32| {
                let (r, g, b) = ((c >> 24 & 0xff) as f32, (c >> 16 & 0xff) as f32, (c >> 8 & 0xff) as f32);
                if r >= g && r >= b {
                    0
                } else if g >= b {
                    1
                } else {
                    2
                }
            };
            assert_eq!(hue(tone), hue(light), "{tone:08x} keeps the hue of {dark:08x}/{light:08x}");
        }
        let over_dark = glass_ink(&Tokens::DARK, style, 0x111111ff);
        assert!(over_dark.is_none_or(|i| [i.warning, i.danger, i.success] == [WARNING_DARK, DANGER_DARK, SUCCESS_DARK]));
    }

    #[test]
    fn a_translucent_page_colour_is_seen_over_white_under_the_glass() {
        let style = SystemGlass { popup: GlassPopup::Focused, light: false, clear: false, clearness: 70 };
        assert_eq!(system_glass(style, 0x00000000), system_glass(style, 0xffffffff));
        assert_eq!(system_glass(style, 0x00000080), system_glass(style, 0x7f7f7fff));
    }

    #[test]
    fn warning_and_status_colours_on_liquid_glass_stay_apart_wherever_black_or_white_reaches_6_to_1() {
        let apart = |x: u32, y: u32| oklab(x).into_iter().zip(oklab(y)).map(|(a, b)| (a - b).powi(2)).sum::<f32>().sqrt();
        let mut checked = std::collections::HashSet::new();
        for (id, css) in BUILT_IN.iter().chain(&RETIRED) {
            let parsed = parse(css, Source::BuiltIn).unwrap();
            let (t, light) = (parsed.tokens, parsed.meta.scheme == Scheme::Light);
            for (popup, clear) in [GlassPopup::Small, GlassPopup::Large, GlassPopup::Focused].into_iter().flat_map(|p| [(p, false), (p, true)]) {
                for clearness in (0..=100).step_by(5) {
                    for grey in 0..=255 {
                        let under = grey << 24 | grey << 16 | grey << 8 | 0xff;
                        let style = SystemGlass { popup, light, clear, clearness };
                        let glass = system_glass(style, under);
                        if !checked.insert((*id, glass)) {
                            continue;
                        }
                        let tones = glass_ink(&t, style, under)
                            .map_or(TONES.map(|pair| pair[usize::from(light)]), |i| [i.warning, i.danger, i.success, i.shield_raised]);
                        let room = contrast(0x000000ff, glass).max(contrast(0xffffffff, glass)) >= 6.;
                        for (ix, x) in tones.iter().enumerate() {
                            assert!(contrast(*x, glass) >= TONE_FLOOR, "{x:08x}: {id} on {glass:08x}");
                            for y in &tones[ix + 1..] {
                                let d = apart(*x, *y);
                                assert!(if room { d >= 0.04 } else { d > 0. }, "{x:08x} and {y:08x} {d}: {id} on {glass:08x}");
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_card_over_glass_where_warning_and_status_colours_would_blur_turns_opaque() {
        let apart = |x: u32, y: u32| oklab(x).into_iter().zip(oklab(y)).map(|(a, b)| (a - b).powi(2)).sum::<f32>().sqrt();
        let mut checked = std::collections::HashSet::new();
        for (id, css) in BUILT_IN.iter().chain(&RETIRED) {
            let parsed = parse(css, Source::BuiltIn).unwrap();
            let (t, light) = (parsed.tokens, parsed.meta.scheme == Scheme::Light);
            for (popup, clear) in [GlassPopup::Small, GlassPopup::Large, GlassPopup::Focused].into_iter().flat_map(|p| [(p, false), (p, true)]) {
                for clearness in 0..=100 {
                    for grey in 0..=255 {
                        let under = grey << 24 | grey << 16 | grey << 8 | 0xff;
                        let style = SystemGlass { popup, light, clear, clearness };
                        let glass = system_glass(style, under);
                        if !checked.insert((*id, glass)) {
                            continue;
                        }
                        let tones = match glass_ink(&t, style, under) {
                            Some(ink) if ink.opaque => continue,
                            Some(ink) => [ink.warning, ink.danger, ink.success, ink.shield_raised],
                            None => TONES.map(|pair| pair[usize::from(light)]),
                        };
                        for (ix, x) in tones.iter().enumerate() {
                            assert!(contrast(*x, glass) >= TONE_FLOOR, "{x:08x}: {id} on {glass:08x}");
                            for y in &tones[ix + 1..] {
                                assert!(apart(*x, *y) >= 0.04, "{x:08x} and {y:08x}: {id} on {glass:08x}");
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn every_text_colour_on_liquid_glass_reaches_its_floor_over_any_grey_at_any_clearness() {
        for (id, css) in BUILT_IN.iter().chain(&RETIRED) {
            let parsed = parse(css, Source::BuiltIn).unwrap();
            let (t, light) = (parsed.tokens, parsed.meta.scheme == Scheme::Light);
            for (popup, clear) in [GlassPopup::Small, GlassPopup::Large, GlassPopup::Focused].into_iter().flat_map(|p| [(p, false), (p, true)]) {
                for clearness in (0..=100).step_by(5) {
                    for grey in (0..=255).step_by(5) {
                        let under = grey << 24 | grey << 16 | grey << 8 | 0xff;
                        let style = SystemGlass { popup, light, clear, clearness };
                        let glass = system_glass(style, under);
                        let [warning, danger, success, shield_raised] = TONES.map(|pair| pair[usize::from(light)]);
                        let ink = glass_ink(&t, style, under).unwrap_or(GlassInk {
                            text: t.text,
                            muted: t.muted,
                            faint: t.faint,
                            accent_text: t.accent_text(),
                            hairline: t.hairline,
                            ring: t.ring,
                            warning,
                            danger,
                            success,
                            shield_raised,
                            opaque: false,
                        });
                        let at = format!("{id} {popup:?} clear {clear} at {clearness} over {under:08x}");
                        for (name, colour) in [("text", ink.text), ("muted", ink.muted), ("faint", ink.faint)] {
                            let floor = FLOORS.iter().find(|(n, _)| *n == name).unwrap().1;
                            assert!(contrast(colour, glass) >= floor, "{name}: {at}");
                        }
                        assert!(contrast(ink.accent_text, glass) >= ACCENT_TEXT_FLOOR, "accent: {at}");
                        for (name, tone) in [("warning", ink.warning), ("danger", ink.danger), ("success", ink.success), ("shield", ink.shield_raised)] {
                            assert!(contrast(tone, glass) >= TONE_FLOOR, "{name}: {at}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn drawn_glass_shows_what_is_behind_but_keeps_text_readable() {
        for t in [Tokens::DARK, Tokens::LIGHT] {
            assert_eq!(drawn_glass(&t, 0, Behind::Window).tint & 0xff, 0xff);
            let window = drawn_glass(&t, 70, Behind::Window);
            assert!((0xa8..0xc0).contains(&(window.tint & 0xff)), "{:08x}", window.tint);
            let page = drawn_glass(&t, 100, Behind::Page);
            for under in [0xffffffff, 0x000000ff] {
                for fg in [t.text, t.muted, t.faint] {
                    assert!(contrast(fg, over(page.tint, under)) >= 4.5, "{fg:08x} over {under:08x}");
                }
            }
        }
        let pale = Tokens { surface: 0xf4f9fdff, text: 0xffffffff, ..Tokens::DARK };
        assert_eq!(drawn_glass(&pale, 100, Behind::Window).tint & 0xff, 0xff, "glass that cannot keep text readable stays opaque");
    }

    #[test]
    fn drawn_glass_on_a_see_through_window_keeps_text_readable_over_any_desktop() {
        let clear = |g: Gradient| Gradient { from: g.from & 0xffffff00 | 0x20, to: g.to & 0xffffff00 | 0x20, ..g };
        let glassy = glass(&Tokens::DARK, Glass { transparency: 100, ..Glass::default() }, Backing::Clear).0;
        let thin = Tokens { see_through: true, backdrop: clear(Tokens::DARK.backdrop), sidebar: clear(Tokens::DARK.sidebar), ..Tokens::DARK };
        for t in [glassy, thin] {
            assert!(t.see_through);
            let g = drawn_glass(&t, 100, Behind::Window);
            for desktop in [0xffffffff, 0x000000ff] {
                for end in [t.backdrop.from, t.backdrop.to] {
                    let window = over(end, desktop);
                    for under in [window, over(t.sidebar.from, window), over(t.sidebar.to, window)] {
                        for fg in [t.text, t.muted, t.faint] {
                            assert!(contrast(fg, over(g.tint, under)) >= 4.5, "{fg:08x} on {:08x} over {under:08x}", g.tint);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_selection_fill_never_hides_the_row_it_marks() {
        let t = parse(":root { --tarn-surface: #121820; --tarn-selected: #e8eef5; }", Source::Unverified).unwrap().tokens;
        assert_eq!(t.selected, 0xe8eef566);
        let t = parse(":root { --tarn-surface: #121820; --tarn-selected: #e8eef533; }", Source::Unverified).unwrap().tokens;
        assert_eq!(t.selected, 0xe8eef533);
    }

    #[test]
    fn a_tint_reaches_the_selection_fill() {
        let t = tinted(&Tokens::DARK, [0xc0392b, 0x8e44ad], 100, 160., Scheme::Dark);
        assert_ne!(t.selected, Tokens::DARK.selected);
        assert_eq!(t.accent, 0xc0392bff);
        let lake = parse(BUILT_IN[3].1, Source::BuiltIn).unwrap().tokens;
        let t = tinted(&lake, [0xc0392b, 0x8e44ad], 100, 160., Scheme::Dark);
        assert_eq!(t.selected, 0xc0392b52);
        assert_eq!(t.with_accent(0x0a7aff).selected, 0x0a7aff52, "a tinted theme selecting in its accent follows a picked one");
    }

    #[test]
    fn tinted_themes_stay_readable_once_parsed() {
        let base = built_in_tokens("graphite");
        assert_eq!(tinted(&base, [0x8c8c8c, 0x8c8c8c], 0, 135., Scheme::Dark).backdrop.from, base.backdrop.from, "no tint is the base");
        let mut seed = 0x2545f4914f6cdd1du64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed as u32
        };
        for ix in 0..120 {
            let (scheme, name) = if ix % 3 == 0 { (Scheme::Light, "tarn-light") } else { (Scheme::Dark, "graphite") };
            let t = tinted(&built_in_tokens(name), [next() & 0xffffff, next() & 0xffffff], (next() % 101) as u8, (next() % 360) as f32, scheme);
            let meta = Meta { name: "t".into(), author: String::new(), version: String::new(), scheme };
            let css =
                to_css(&Parsed { meta, tokens: t, font: None, adjusted: vec![], warnings: vec![], sites: vec![], backdrop: None, layers_css: String::new() });
            let parsed = parse(&css, Source::Yours).unwrap().tokens;
            for bg in parsed.text_backgrounds() {
                assert!(contrast(parsed.text, bg) >= 4.5, "tint {ix}");
            }
            assert_glass_readable(&parsed, &format!("tint {ix}"));
        }
    }

    #[test]
    fn glass_keeps_text_readable_for_generated_themes() {
        let mut seed = 0x9e3779b97f4a7c15u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed as u32) | 0xff
        };
        for ix in 0..300 {
            let mut t = if ix % 2 == 0 { Tokens::DARK } else { Tokens::LIGHT };
            for slot in [&mut t.text, &mut t.muted, &mut t.faint, &mut t.space_label, &mut t.accent, &mut t.page, &mut t.panel, &mut t.surface] {
                *slot = next();
            }
            t.backdrop = Gradient { from: next(), to: next() & 0xffffff80 | 0x40, ..t.backdrop };
            t.sidebar = Gradient { from: next() & 0xffffff00 | 0x90, to: next(), ..t.sidebar };
            enforce_contrast(&mut t, if ix % 2 == 0 { Scheme::Dark } else { Scheme::Light });
            assert_glass_readable(&t, &format!("generated {ix}"));
        }
    }

    #[test]
    fn glass_checks_text_on_the_bare_backdrop_over_a_light_desktop() {
        let black = Gradient { from: 0x000000ff, to: 0x000000ff, ..Tokens::DARK.backdrop };
        let classic = Tokens { backdrop: black, sidebar: black, text: 0xffffffff, ..Tokens::DARK };
        let (t, _, effective) = glass(&classic, Glass { transparency: 100, ..Glass::default() }, Backing::Blurred);
        assert!(effective > 0);
        assert!(contrast(t.text, over(t.backdrop.from, 0xffffffff)) >= 4.5, "white text on the backdrop over a white desktop at {effective}");
    }

    fn assert_glass_readable(classic: &Tokens, id: &str) {
        for transparency in [0, 50, 100] {
            for blur in [false, true] {
                for can in [Backing::Clear, Backing::Blurred] {
                    let (mut t, backing, effective) = glass(classic, Glass { transparency, blur, corners: Corners::Round }, can);
                    assert!(effective <= transparency, "{id}");
                    assert_eq!((t.panel, t.surface), (classic.panel, classic.surface), "{id}: pop-up cards stay as Classic draws them");
                    if effective == 0 {
                        assert!(backing == Backing::Opaque && !t.see_through, "{id}");
                        assert_eq!((t.text, t.backdrop), (classic.text, classic.backdrop), "{id}");
                        continue;
                    }
                    assert!(t.see_through, "{id}");
                    assert_eq!(backing, if blur && can == Backing::Blurred { Backing::Blurred } else { Backing::Clear });
                    for (name, floor) in FLOORS {
                        let backgrounds = t.backgrounds_for();
                        let text = *text_slot(&mut t, name);
                        for bg in &backgrounds {
                            assert!(contrast(text, *bg) >= floor, "{id} {name} on {bg:08x} at {effective}");
                        }
                    }
                    let backgrounds = t.text_backgrounds();
                    for bg in &backgrounds {
                        assert!(contrast(t.accent_text(), *bg) >= ACCENT_TEXT_FLOOR, "{id} accent on {bg:08x}");
                    }
                }
            }
        }
    }

    #[test]
    fn glass_keeps_high_contrast_outlines() {
        let outlined: Vec<&str> = BUILT_IN.iter().filter(|(_, css)| parse(css, Source::BuiltIn).unwrap().tokens.outlined()).map(|(id, _)| *id).collect();
        assert_eq!(outlined, ["high-contrast"]);
        let hc = parse(BUILT_IN.iter().find(|(id, _)| *id == "high-contrast").unwrap().1, Source::BuiltIn).unwrap().tokens;
        for can in [Backing::Opaque, Backing::Clear, Backing::Blurred] {
            let (t, ..) = glass(&hc, Glass::default(), can);
            assert_eq!(
                (t.ring, t.hairline, t.separator, t.surface_edge, t.sidebar_edge),
                (hc.ring, hc.hairline, hc.separator, hc.surface_edge, hc.sidebar_edge)
            );
            assert!(t.outlined());
        }
    }

    #[test]
    fn outlines_are_decided_the_same_before_and_after_glass() {
        let translucent = ":root { --tarn-backdrop: #30303040; --tarn-panel-row: #ffffff20; --tarn-ring: #808080; }";
        let themes = BUILT_IN.iter().map(|(_, css)| *css).chain([translucent]);
        for css in themes {
            let t = parse(css, Source::Yours).unwrap().tokens;
            for can in [Backing::Opaque, Backing::Clear, Backing::Blurred] {
                assert_eq!(glass(&t, Glass::default(), can).0.outlined(), t.outlined(), "{css}");
            }
        }
    }

    #[test]
    fn a_picked_accent_keeps_the_selected_row_readable() {
        let theme = parse(":root { --tarn-accent: #3070c0; --tarn-text: #b0b0b0; }", Source::Yours).unwrap().tokens;
        assert_eq!(theme.selected, accent_selection(theme.accent));
        let mut t = theme.with_accent(0xffffff);
        assert_eq!(t.selected, accent_selection(0xffffffff));
        for (name, floor) in FLOORS {
            let backgrounds = t.backgrounds_for();
            let text = *text_slot(&mut t, name);
            assert!(backgrounds.iter().all(|bg| contrast(text, *bg) >= floor), "{name} {text:08x}");
        }
    }

    #[test]
    fn an_opaque_window_gets_corners_and_soft_edges_only() {
        let classic = Tokens::DARK;
        let (t, backing, effective) = glass(&classic, Glass { transparency: 100, blur: true, corners: Corners::Rounder }, Backing::Opaque);
        assert_eq!((backing, effective, t.see_through), (Backing::Opaque, 0, false));
        assert_eq!((t.backdrop, t.text, t.panel), (classic.backdrop, classic.text, classic.panel));
        assert_eq!(t.radius, [10., 13., 16., 20., 22., 24.]);
        assert_eq!(t.hairline & 0xff, ((classic.hairline & 0xff) as f32 * 0.6).round() as u32);
        assert_eq!(t.shadow, 1.15);
        let (theme_corners, ..) = glass(&classic, Glass { corners: Corners::Theme, ..Glass::default() }, Backing::Opaque);
        assert_eq!(theme_corners.radius, classic.radius);
    }

    #[test]
    fn corners_never_shrink_a_themes_radii_and_stop_at_24() {
        let hostile = Tokens { radius: [0., 40., 12., 14., 12., 16.], shadow: 1.5, ..Tokens::DARK };
        let (t, ..) = glass(&hostile, Glass::default(), Backing::Opaque);
        assert_eq!(t.radius, [8., 24., 14., 18., 20., 24.]);
        assert_eq!(t.shadow, 1.5);
        assert_eq!(Corners::Square.apply(hostile.radius), [2., 3., 4., 5., 6., 8.], "Square is the one choice that sharpens a theme");
        assert_eq!(Corners::Theme.apply(hostile.radius), hostile.radius);
    }

    #[test]
    fn controls_are_pills_until_a_theme_or_square_corners_say_otherwise() {
        assert_eq!((Tokens::DARK.control_radius, Tokens::LIGHT.control_radius), (PILL, PILL));
        let theme = |value: &str| parse(&format!("@tarn-theme {{ name: R; }} :root {{ --tarn-radius-control: {value}; }}"), Source::Yours).unwrap().tokens;
        assert_eq!((theme("8px").control_radius, theme("90px").control_radius, theme("0").control_radius), (8., 24., 0.));
        assert_eq!((theme("pill").control_radius, theme("round").control_radius), (PILL, PILL), "an unknown value keeps the default");
        let squared = |t: &Tokens| glass(t, Glass { corners: Corners::Square, ..Glass::default() }, Backing::Opaque).0.control_radius;
        assert_eq!((squared(&Tokens::DARK), squared(&theme("1px"))), (2., 1.));
        let rounder = glass(&theme("8px"), Glass { corners: Corners::Rounder, ..Glass::default() }, Backing::Opaque).0;
        assert_eq!(rounder.control_radius, 8.);
    }

    #[test]
    fn tarn_dark_stays_see_through_at_full_transparency() {
        let (_, backing, effective) = glass(&Tokens::DARK, Glass { transparency: 100, blur: true, corners: Corners::Round }, Backing::Blurred);
        assert_eq!(backing, Backing::Blurred);
        assert!(effective >= 20, "{effective}");
    }

    #[test]
    fn a_hostile_theme_falls_back_to_opaque_rather_than_unreadable() {
        let mixed = Tokens {
            backdrop: Gradient { angle: 0., from: 0xffffffff, to: 0x000000ff },
            sidebar: Gradient { angle: 0., from: 0xffffffff, to: 0x000000ff },
            ..Tokens::DARK
        };
        let (t, backing, effective) = glass(&mixed, Glass { transparency: 100, blur: true, corners: Corners::Round }, Backing::Blurred);
        if backing == Backing::Opaque {
            assert_eq!((effective, t.see_through), (0, false));
        } else {
            let backgrounds = t.text_backgrounds();
            assert!(backgrounds.iter().all(|bg| contrast(t.text, *bg) >= 4.5));
        }
    }

    #[test]
    fn parsing_never_makes_a_theme_see_through() {
        for (id, _) in BUILT_IN.iter().chain(&RETIRED) {
            assert!(!built_in_tokens(id).see_through, "{id}");
        }
        let p = parse("@tarn-theme { scheme: dark; } :root { --tarn-backdrop: #00000000; --tarn-see-through: true }", Source::Yours).unwrap();
        assert!(!p.tokens.see_through);
    }

    #[test]
    fn accent_text_is_readable_on_every_background_with_any_accent() {
        for (id, css) in BUILT_IN.iter().chain(&RETIRED) {
            let tokens = parse(css, Source::BuiltIn).unwrap().tokens;
            for accent in std::iter::once(tokens.accent).chain(crate::prefs::ACCENTS.map(|(_, c)| c << 8 | 0xff)) {
                let t = Tokens { accent, ..tokens };
                let text = t.accent_text();
                for bg in t.text_backgrounds() {
                    assert!(contrast(text, bg) >= ACCENT_TEXT_FLOOR, "{id}: {accent:08x} as {text:08x} on {bg:08x}");
                }
            }
        }
        let t = Tokens { accent: 0xf4f9fdff, ..Tokens::DARK };
        assert_eq!(t.accent_text(), 0xf4f9fdff, "an accent that already reads stays as it is");
    }

    #[test]
    fn the_wash_is_the_accent_at_falling_and_rising_strength() {
        assert_eq!(Tokens { accent: 0x2563c4ff, ..Tokens::DARK }.wash(), [0x2563c461, 0x2563c433, 0x2563c41a, 0x2563c412, 0x2563c41a, 0x2563c42e, 0x2563c447]);
    }

    #[test]
    fn match_system_moves_a_light_pick_to_the_light_slot() {
        let mut s = Selection { dark: ThemeRef::Stored(3), light: ThemeRef::LIGHT, match_system: false };
        s.set_match_system(true, Scheme::Light);
        assert_eq!(s, Selection { dark: ThemeRef::DARK, light: ThemeRef::Stored(3), match_system: true });
        let mut s = Selection { dark: ThemeRef::Stored(4), light: ThemeRef::LIGHT, match_system: false };
        s.set_match_system(true, Scheme::Dark);
        assert_eq!(s, Selection { dark: ThemeRef::Stored(4), light: ThemeRef::LIGHT, match_system: true });
        s.set_match_system(false, Scheme::Light);
        assert_eq!(s.dark, ThemeRef::Stored(4));
        assert!(!s.match_system);
    }

    #[test]
    fn selection_defaults_to_tarn_and_follows_the_system_only_when_asked() {
        let store = Store::open_in_memory().unwrap();
        let mut s = Selection::load(&store);
        assert_eq!(s, Selection { dark: ThemeRef::DARK, light: ThemeRef::LIGHT, match_system: false });
        assert_eq!(s.active(true), &ThemeRef::DARK, "Match system is off by default");
        s.match_system = true;
        s.dark = ThemeRef::Stored(7);
        s.save(&store).unwrap();
        let s = Selection::load(&store);
        assert_eq!((s.active(false), s.active(true)), (&ThemeRef::Stored(7), &ThemeRef::LIGHT));
        store.set_setting(DARK_SETTING, "builtin:nope").unwrap();
        assert_eq!(Selection::load(&store).dark, ThemeRef::DARK, "an unknown id falls back");
        for r in [ThemeRef::DARK, ThemeRef::BuiltIn("high-contrast"), ThemeRef::Stored(3)] {
            assert_eq!(ThemeRef::parse(&r.key()), Some(r));
        }
        assert_eq!(ThemeRef::parse("theme:x"), None);
    }

    #[test]
    fn a_retired_built_in_pick_becomes_its_official_copy_once() {
        let store = Store::open_in_memory().unwrap();
        store.set_setting(DARK_SETTING, "builtin:graphite").unwrap();
        store.set_setting(LIGHT_SETTING, "builtin:ember").unwrap();
        let s = Selection::load(&store);
        let rows = store.themes().unwrap();
        let row = |r: &ThemeRef| rows.iter().find(|t| ThemeRef::Stored(t.id) == *r).unwrap().clone();
        let (graphite, ember) = (row(&s.dark), row(&s.light));
        assert_eq!((graphite.source.as_str(), ember.source.as_str()), ("official:graphite", "official:ember"));
        assert_eq!((graphite.css.as_str(), graphite.sha256), (RETIRED[0].1, crate::theme_library::sha256(RETIRED[0].1.as_bytes())));
        assert_eq!(store.setting(DARK_SETTING).unwrap(), Some(s.dark.key()));
        assert_eq!(Selection::load(&store), s, "it runs once");
        store.set_setting(DARK_SETTING, "builtin:graphite").unwrap();
        assert_eq!(Selection::load(&store).dark, s.dark, "an installed copy is reused");
        assert_eq!(store.themes().unwrap().len(), 2);
        assert_eq!(ThemeRef::parse("builtin:graphite"), None, "no longer built in");
    }

    #[test]
    fn a_theme_fill_stays_readable_under_the_well_security_chips_draw_at_rest() {
        for (light, base, fixed) in [
            (false, Tokens::DARK, [WARNING_DARK, DANGER_DARK, SUCCESS_DARK, SHIELD_RAISED_DARK]),
            (true, Tokens::LIGHT, [WARNING_LIGHT, DANGER_LIGHT, SUCCESS_LIGHT, SHIELD_RAISED_LIGHT]),
        ] {
            let own = over(base.well, base.panel_nav);
            for v in 0..52u32 * 52 * 52 {
                let c = |i: u32| (v / 52u32.pow(i) % 52) * 5;
                let fill = c(0) << 24 | c(1) << 16 | c(2) << 8 | 0xff;
                if secure_fill(&Tokens { panel_nav: fill, ..base }, light, |t| t.panel_nav) != fill {
                    continue;
                }
                for fg in [base.text, base.muted, base.faint, base.accent].into_iter().chain(fixed) {
                    let floor = contrast(fg, own).min(4.5);
                    assert!(contrast(fg, over(base.well, fill)) >= floor, "{fill:08x} accepted, but {fg:08x} fades under the well");
                }
            }
        }
    }

    #[test]
    fn security_ui_takes_a_theme_fill_only_where_its_fixed_colours_stay_readable() {
        let field = |t: &Tokens, light| secure_fill(t, light, |t| t.panel_nav);
        let card = |t: &Tokens, light| secure_fill(t, light, |t| t.surface);
        let graphite = built_in_tokens("graphite");
        assert_eq!(field(&graphite, false), graphite.panel_nav);
        assert_eq!(card(&graphite, false), graphite.surface);
        assert_eq!(field(&Tokens::DARK, false), Tokens::DARK.panel_nav);
        assert_eq!(card(&Tokens::DARK, false), Tokens::DARK.surface);
        for (hostile, why) in [
            (0xffffffff, "white text on white"),
            (WARNING_DARK, "Not Secure on its own colour"),
            (DANGER_DARK, "danger on its own colour"),
            (SHIELD_RAISED_DARK, "the raised Shield on its own colour"),
            (graphite.panel_nav & 0xffffff00 | 0x80, "see-through"),
        ] {
            assert_eq!(field(&Tokens { panel_nav: hostile, ..graphite }, false), Tokens::DARK.panel_nav, "{why}");
            assert_eq!(card(&Tokens { surface: hostile, ..graphite }, false), Tokens::DARK.surface, "{why}");
        }
        let lightest = |slot: fn(&mut Tokens) -> &mut u32, read: fn(&Tokens) -> u32| {
            (0..=255u32)
                .map(|v| v << 24 | v << 16 | v << 8 | 0xff)
                .filter(|&f| {
                    let mut t = graphite;
                    *slot(&mut t) = f;
                    secure_fill(&t, false, read) == f
                })
                .max()
                .unwrap()
        };
        let edges =
            [(lightest(|t| &mut t.panel_nav, |t| t.panel_nav), Tokens::DARK.panel_nav), (lightest(|t| &mut t.surface, |t| t.surface), Tokens::DARK.surface)];
        for (edge, own) in edges {
            for tint in [Tokens::DARK.hover, Tokens::DARK.pressed, Tokens::DARK.control] {
                for fg in [Tokens::DARK.text, WARNING_DARK, DANGER_DARK, SHIELD_RAISED_DARK] {
                    let floor = contrast(fg, over(tint, own)).min(4.5);
                    assert!(contrast(fg, over(tint, edge)) >= floor, "the lightest grey accepted still reads under every tint");
                }
            }
        }
        let light = built_in_tokens("tarn-light");
        assert_eq!(field(&light, true), light.panel_nav);
        for black in [0x000000ff, DANGER_LIGHT, SUCCESS_LIGHT] {
            assert_eq!(field(&Tokens { panel_nav: black, ..light }, true), Tokens::LIGHT.panel_nav);
            assert_eq!(card(&Tokens { surface: black, ..light }, true), Tokens::LIGHT.surface);
        }
        for (id, css) in BUILT_IN.iter().chain(&RETIRED) {
            let p = parse(css, Source::BuiltIn).unwrap();
            let light = p.meta.scheme == Scheme::Light;
            assert_eq!(field(&p.tokens, light), p.tokens.panel_nav, "{id} keeps its own field");
            assert_eq!(card(&p.tokens, light), p.tokens.surface, "{id} keeps its own cards");
        }
    }

    #[test]
    fn duplicates_edits_and_removal() {
        let store = Store::open_in_memory().unwrap();
        let copy = duplicate(&store, &ThemeRef::BuiltIn("high-contrast"), 1).unwrap();
        let row = store.theme(copy).unwrap().unwrap();
        assert_eq!((row.source.as_str(), row.name.as_str(), row.page_css), ("yours", "High Contrast Copy", true));
        assert_eq!(parse(&row.css, Source::Yours).unwrap().tokens, parse(BUILT_IN[2].1, Source::BuiltIn).unwrap().tokens);
        set_color(&store, copy, "accent", "#123456", 2).unwrap();
        set_color(&store, copy, "sidebar-to", "#000000aa", 2).unwrap();
        let t = parse(&store.theme(copy).unwrap().unwrap().css, Source::Yours).unwrap().tokens;
        assert_eq!((t.accent, t.sidebar.to), (0x123456ff, 0x000000aa));
        set_color(&store, copy, "page", "#ffffff", 2).unwrap();
        let css = store.theme(copy).unwrap().unwrap().css.replace(":root {", ":root {\n  --tarn-accent-hover: #345678;\n  --tarn-accent-pressed: #123456;");
        save(&store, copy, "yours", &css, Origin::default(), 2).unwrap();
        set_color(&store, copy, "accent", "#654321", 2).unwrap();
        let written = parse_as_written(&store.theme(copy).unwrap().unwrap().css, Source::Yours).unwrap().tokens;
        assert_eq!(
            (written.page, written.accent, written.sidebar.to),
            (0xffffffff, 0x654321ff, 0x000000aa),
            "edits keep the colours as written, not the readable fallback"
        );
        assert_eq!(written.selected, 0x65432152, "a selection taken from the accent follows an edited accent");
        assert_eq!(
            (written.accent_hover, written.accent_pressed),
            (Some(0x345678ff), Some(0x123456ff)),
            "editing the accent keeps the states written in the file"
        );
        assert!(set_color(&store, copy, "accent", "url(x)", 2).is_err());
        assert!(set_color(&store, copy, "danger", "#000", 2).is_err());

        let css = "@tarn-theme { name: Got; } :root { --tarn-accent: #222 } @tarn-site a.test { a { content: 'x'; color: red } }";
        let got = save(&store, 0, "github:1:a/b", css, Origin { repo_id: 1, sha256: "s".into(), ..Default::default() }, 3).unwrap();
        assert!(!store.theme(got).unwrap().unwrap().page_css, "unverified page styles start off");
        assert!(set_color(&store, got, "accent", "#000", 3).is_err(), "only your own themes are edited");
        let copy = store.theme(duplicate(&store, &ThemeRef::Stored(got), 4).unwrap()).unwrap().unwrap();
        let copied = parse(&copy.css, Source::Yours).unwrap();
        assert!(copied.sites.is_empty(), "a copy of an unverified theme drops its page styles");
        assert_eq!(copied.tokens.accent, 0x222222ff);
        assert_eq!((copy.repo_id, copy.sha256.as_str(), copy.page_css), (1, "s", false), "a copy keeps its origin and choice");
        set_color(&store, copy.id, "accent", "#111", 5).unwrap();
        assert_eq!(store.theme(copy.id).unwrap().unwrap().sha256, "s", "an edit keeps the origin");
        assert!(resolve(&store, &ThemeRef::Stored(copy.id), &|sha, _| sha == "s").notice.is_some(), "withdrawing the original withdraws the copy");

        Selection { dark: ThemeRef::Stored(got), light: ThemeRef::Stored(got), match_system: true }.save(&store).unwrap();
        remove(&store, got).unwrap();
        assert_eq!(Selection::load(&store), Selection { dark: ThemeRef::DARK, light: ThemeRef::LIGHT, match_system: true });
        assert!(editable_colors(&Tokens::DARK).iter().any(|(n, c)| *n == "accent" && *c == Tokens::DARK.accent));
    }

    #[test]
    fn stored_themes_fall_back_by_scheme_and_keep_their_row() {
        let store = Store::open_in_memory().unwrap();
        let none = |_: &str, _: i64| false;
        let row = |source: &str, css: &str, scheme: &str| InstalledTheme {
            source: source.into(),
            name: "T".into(),
            scheme: scheme.into(),
            css: css.into(),
            sha256: "abc".into(),
            installed_at: 1,
            ..Default::default()
        };
        let good = store.put_theme(&InstalledTheme { repo_id: 1, ..row("github:1:a/b", ":root { --tarn-accent: #123456 }", "dark") }).unwrap();
        let a = resolve(&store, &ThemeRef::Stored(good), &none);
        assert_eq!((a.parsed.tokens.accent, a.source, a.notice), (0x123456ff, Source::Unverified, None));
        let withdrawn = resolve(&store, &ThemeRef::Stored(good), &|sha, _| sha == "abc");
        assert_eq!(resolve(&store, &ThemeRef::Stored(good), &|_, repo| repo == 1).id, ThemeRef::DARK, "a withdrawn repository");
        assert_eq!(withdrawn.id, ThemeRef::DARK);
        assert!(withdrawn.notice.unwrap().contains("withdrawn"));
        let full = store.put_theme(&row("yours", &" ".repeat(MAX_THEME_BYTES), "light")).unwrap();
        assert_eq!(resolve(&store, &ThemeRef::Stored(full), &none).source, Source::Yours, "the store's cap is the parser's");
        let gone = resolve(&store, &ThemeRef::Stored(999), &none);
        assert_eq!((gone.id, gone.notice.is_some()), (ThemeRef::DARK, true));
        assert_eq!(source_of("official:x"), Source::Official);
        assert!(store.theme(good).unwrap().is_some(), "the row is kept");
    }

    fn page(css: &str, source: Source) -> String {
        parse(&format!("@tarn-site a.test {{ {css} }}"), source).unwrap().sites.into_iter().map(|s| s.css).collect()
    }

    #[test]
    fn an_empty_theme_is_the_dark_default() {
        let p = parse("", Source::Yours).unwrap();
        assert_eq!(p.tokens, Tokens::DARK);
        assert!(p.warnings.is_empty() && p.adjusted.is_empty() && p.sites.is_empty());
        assert_eq!(parse("@tarn-theme { scheme: light; }", Source::Yours).unwrap().tokens, Tokens::LIGHT);
    }

    #[test]
    fn the_defaults_pass_the_contrast_floor_untouched() {
        for (t, scheme) in [(Tokens::DARK, Scheme::Dark), (Tokens::LIGHT, Scheme::Light)] {
            let mut copy = t;
            assert!(enforce_contrast(&mut copy, scheme).is_empty());
        }
    }

    #[test]
    fn every_token_kind_is_read() {
        let p = parse(
            r#"@tarn-theme { name: "Glacier"; author: Quavon; version: "1.2"; }
            :root {
              --tarn-accent: #abc; --tarn-surface: rgb(10 20 30 / 50%); --tarn-page: hsl(0, 100%, 25%);
              --tarn-hover: #11223344; --tarn-backdrop: linear-gradient(90deg, #000, #111111);
              --tarn-sidebar: #222; --tarn-radius-card: 99px; --tarn-radius-small: 0;
              --tarn-shadow: 3; --tarn-fog: still; --tarn-font: "SF Pro"; --tarn-search-effect: aurora; --tarn-search-color: #00ff88;
            }"#,
            Source::Yours,
        )
        .unwrap();
        assert_eq!((p.meta.name.as_str(), p.meta.author.as_str(), p.meta.version.as_str()), ("Glacier", "Quavon", "1.2"));
        let t = p.tokens;
        assert_eq!(t.accent, 0xaabbccff);
        assert_eq!(t.surface, 0x0a141e80);
        assert_eq!(t.page, 0x800000ff);
        assert_eq!(t.hover, 0x11223344);
        assert_eq!(t.backdrop, Gradient { angle: 90., from: 0x000000ff, to: 0x111111ff });
        assert_eq!(t.sidebar, Gradient { angle: 180., from: 0x222222ff, to: 0x222222ff });
        assert_eq!((t.radius[5], t.radius[0], t.shadow, t.fog_mode), (24., 0., 1.5, Fog::Still));
        assert_eq!((t.search_effect, t.search_color), (Effect::Aurora, Some(0x00ff88ff)));
        assert_eq!(p.font.as_deref(), Some("SF Pro"));
    }

    #[test]
    fn newer_effect_tokens_win_across_root_rules() {
        let css = ":root { --tarn-effect: aurora; --tarn-effect-colors: #112233 } :root { --tarn-search-effect: glow; --tarn-search-color: #ff0000 }";
        let t = parse(css, Source::BuiltIn).unwrap().tokens;
        assert_eq!((t.search_effect, t.search_color), (Effect::Aurora, Some(0x112233ff)));
    }

    #[test]
    fn bad_unknown_and_fixed_tokens_warn_and_keep_the_default() {
        let p = parse(":root { --tarn-accent: url(x); --tarn-nope: 1; --tarn-danger: #000; --tarn-text: #fff8; --other: 1 }", Source::Yours).unwrap();
        assert_eq!(p.tokens.accent, Tokens::DARK.accent);
        assert_eq!(p.tokens.text, Tokens::DARK.text, "text below the alpha floor is refused");
        assert_eq!(p.warnings.len(), 4, "{:?}", p.warnings);
        assert!(p.warnings.iter().any(|w| w.contains("fixed for security")));
    }

    #[test]
    fn unreadable_text_is_lifted_on_every_background_and_gradient_stop() {
        let p = parse(":root { --tarn-text: #173350; --tarn-muted: #112d48; --tarn-sidebar: linear-gradient(0deg, #000, #1a1a1a) }", Source::Yours).unwrap();
        assert_eq!(p.adjusted, ["text", "muted"]);
        let t = p.tokens;
        for bg in [t.page, t.panel, t.surface, t.sidebar.from, t.sidebar.to, t.backdrop.from, t.backdrop.to] {
            assert!(contrast(t.text, bg) >= 4.5 && contrast(t.muted, bg) >= 3.);
        }
        let light = parse("@tarn-theme { scheme: light } :root { --tarn-text: #eeeeee }", Source::Yours).unwrap();
        assert!(contrast(light.tokens.text, light.tokens.page) >= 4.5 && luminance(light.tokens.text) < 0.2, "darkened on light");
    }

    #[test]
    fn text_stays_readable_on_the_selected_and_hover_fills() {
        let css = ":root { --tarn-sidebar: #4a1670; --tarn-backdrop: #4a1670; --tarn-text: #523070; --tarn-muted: #4d2a6a; }";
        let t = parse(css, Source::Yours).unwrap().tokens;
        for fill in [t.selected, t.hover] {
            for bg in [t.sidebar.from, t.sidebar.to, t.backdrop.from, t.panel, over(t.panel_row, t.panel | 0xff)] {
                let under = over(fill, bg);
                assert!(contrast(t.text, under) >= 4.5 && contrast(t.space_label, under) >= 3., "{:08x} on {under:08x}", t.text);
            }
        }
    }

    fn row_misses(t: &Tokens) -> Vec<String> {
        let base = t.backdrop.from | 0xff;
        let plain = [t.sidebar.from, t.sidebar.to, t.backdrop.from, t.backdrop.to, t.panel, t.surface].map(|bg| over(bg, base));
        let rows = plain.into_iter().chain([over(t.panel_row, over(t.panel, base))]);
        let under: Vec<u32> = rows.flat_map(|bg| [bg, over(t.selected, bg), over(t.hover, bg), over(t.pressed, bg)]).collect();
        let roles = [("text", t.text, 4.5), ("muted", t.muted, 4.5), ("placeholder", t.faint, 4.5), ("space-label", t.space_label, 3.)];
        roles
            .into_iter()
            .flat_map(|(name, fg, floor)| {
                under.iter().filter(move |bg| contrast(fg, **bg) < floor).map(move |bg| format!("{name} {:.2} on {bg:08x}", contrast(fg, *bg)))
            })
            .collect()
    }

    #[test]
    fn every_built_in_theme_as_written_reads_on_every_row_and_pop_up() {
        let misses: Vec<String> = BUILT_IN
            .iter()
            .flat_map(|(id, css)| row_misses(&parse_as_written(css, Source::BuiltIn).unwrap().tokens).into_iter().map(move |m| format!("{id}: {m}")))
            .collect();
        assert_eq!(misses, Vec::<String>::new());
    }

    #[test]
    fn muted_and_placeholder_text_stay_readable_on_row_fills_and_pop_ups() {
        let css = ":root { --tarn-surface: #3a3a3a; --tarn-selected: #ffffff40; --tarn-hover: #ffffff30; --tarn-pressed: #ffffff40; \
                   --tarn-text: #ffffff; --tarn-space-label: #ffffff; --tarn-muted: #b0b0b0; --tarn-faint: #a8a8a8; }";
        let p = parse(css, Source::Yours).unwrap();
        assert_eq!(p.adjusted, ["muted", "faint"]);
        assert_eq!(row_misses(&p.tokens), Vec::<String>::new());
    }

    #[test]
    fn text_stays_readable_on_a_pressed_row() {
        let css = ":root { --tarn-panel: #202020; --tarn-panel-row: #303030; --tarn-pressed: #ffffff40; --tarn-text: #c0c0c0; --tarn-space-label: #909090; }";
        let p = parse(css, Source::Yours).unwrap();
        let t = p.tokens;
        assert_eq!(t.pressed, 0xffffff40);
        for bg in [t.sidebar.from, t.backdrop.from, over(t.panel_row, t.panel | 0xff)] {
            let row = over(t.pressed, bg);
            assert!(contrast(t.text, row) >= 4.5 && contrast(t.space_label, row) >= 3., "{:08x} on {row:08x}", t.text);
        }
    }

    #[test]
    fn the_fallback_also_resets_the_pressed_fill() {
        let p = parse(":root { --tarn-panel-row: #303030; --tarn-pressed: #ffffff59; }", Source::Yours).unwrap();
        assert_eq!(p.adjusted, ["text and backgrounds"]);
        let t = p.tokens;
        let row = over(t.pressed, over(t.panel_row, t.panel | 0xff));
        assert!(contrast(t.text, row) >= 4.5, "{:08x} on {row:08x}", t.text);
    }

    const REFUSES_PALE: &str = ":root { --tarn-accent: #202020; --tarn-sidebar: #626262; --tarn-backdrop: #626262; --tarn-text: #ffffff; \
                                --tarn-space-label: #ffffff; --tarn-muted: #ffffff; --tarn-faint: #ffffff; }";

    #[test]
    fn a_refused_accent_leaves_the_selection_following_later_picks() {
        let theme = parse(REFUSES_PALE, Source::Yours).unwrap().tokens;
        assert_eq!(theme.selected, accent_selection(theme.accent));
        let refused = theme.with_accent(0xffffff);
        assert_eq!(refused, Tokens { accent: 0xffffffff, ..theme }, "white text cannot be read on a white selection here");
        assert_eq!(theme.with_accent(0x0a7aff).selected, accent_selection(0x0a7affff));
        let tint = tinted(&theme, [0xffffff, 0xffffff], 0, 160., Scheme::Dark);
        assert_eq!(tint.selected, accent_selection(0xffffffff), "a tint selects in its colour; parsing it checks what is drawn");
    }

    #[test]
    fn text_moved_for_one_accent_returns_for_the_next() {
        let theme =
            parse(":root { --tarn-accent: #202020; --tarn-sidebar: #4a4a4a; --tarn-backdrop: #4a4a4a; --tarn-text: #d8d8d8; }", Source::Yours).unwrap().tokens;
        let moved = theme.with_accent(0x8c8c8c);
        assert_ne!(moved.text, theme.text);
        assert_eq!(theme.with_accent(0x202020).text, theme.text);
    }

    #[test]
    fn text_stays_readable_on_a_hovered_settings_row() {
        let css = ":root { --tarn-panel: #202020; --tarn-panel-row: #6e6e6e; --tarn-hover: #ffffff4d; --tarn-text: #ffffff; --tarn-muted: #ffffff; --tarn-faint: #ffffff; --tarn-space-label: #ffffff; }";
        let t = parse(css, Source::Yours).unwrap().tokens;
        let row = over(t.hover, over(t.panel_row, t.panel | 0xff));
        assert!(contrast(t.text, row) >= 4.5, "{:08x} on {row:08x}", t.text);
    }

    #[test]
    fn mixed_light_and_dark_backgrounds_fall_back_to_the_defaults() {
        let p = parse(
            ":root { --tarn-backdrop: #ffb340; --tarn-sidebar: #ffb340; --tarn-panel-nav: #f4f9fd; --tarn-text: #ffb341; --tarn-space-label: #ffb342 }",
            Source::Unverified,
        )
        .unwrap();
        assert_eq!(p.adjusted, ["text and backgrounds"]);
        let (t, d) = (p.tokens, Tokens::DARK);
        assert_eq!((t.text, t.backdrop, t.panel_nav, t.space_label), (d.text, d.backdrop, d.panel_nav, d.space_label));
        let label = parse(":root { --tarn-space-label: #10243a }", Source::Yours).unwrap();
        assert_eq!(label.adjusted, ["space-label"]);
        assert!(contrast(label.tokens.space_label, Tokens::DARK.sidebar.to) >= 3.);
    }

    #[test]
    fn meta_text_is_bounded_and_stripped_of_bidi_and_controls() {
        let p = parse("@tarn-theme { name: \"Tarn\u{202e}lanoiciffO\u{7}\"; author: \"".to_owned().as_str(), Source::Yours).unwrap();
        assert!(!p.meta.name.contains('\u{202e}') && !p.meta.name.contains('\u{7}'));
        let long = format!("@tarn-theme {{ name: \"{}\" }}", "x".repeat(500));
        assert_eq!(parse(&long, Source::Yours).unwrap().meta.name.len(), MAX_TEXT);
    }

    #[test]
    fn oversized_themes_fail_and_deep_nesting_is_ignored() {
        assert_eq!(parse(&" ".repeat(MAX_THEME_BYTES + 1), Source::Yours), Err(ThemeError::TooLarge));
        assert!(parse(&" ".repeat(MAX_THEME_BYTES), Source::Yours).is_ok());
        let deep = format!("@tarn-site a.test {{ a {{ color: {}red{} }} }}", "calc(".repeat(40), ")".repeat(40));
        let p = parse(&deep, Source::Yours).unwrap();
        assert!(p.sites.is_empty() && !p.warnings.is_empty());
    }

    #[test]
    fn hosts_are_exact_suffix_or_any() {
        let p = parse("@tarn-site github.com, *.example.org, 1password.com { a { color: red } } @tarn-site * { a { color: red } }", Source::Yours).unwrap();
        assert_eq!(
            p.sites[0].hosts,
            [HostPattern::Exact("github.com".into()), HostPattern::Suffix("example.org".into()), HostPattern::Exact("1password.com".into())]
        );
        assert_eq!(p.sites[1].hosts, [HostPattern::Any]);
        let quoted = parse("@tarn-site \"www.163.com\", \"*.4chan.org\", 1password.com { a { color: red } }", Source::Yours).unwrap();
        assert_eq!(
            quoted.sites[0].hosts,
            [HostPattern::Exact("www.163.com".into()), HostPattern::Suffix("4chan.org".into()), HostPattern::Exact("1password.com".into())],
            "labels starting with a digit are written in quotes"
        );
        for bad in ["a..b", "-a.test", "a_b.test", "*.", "**.a", "a test", "\"a test\"", "\"a.test\" b", "127.0.0.1", "*.com", "*.co.uk", "*.github.io", "com"]
        {
            assert!(parse(&format!("@tarn-site {bad} {{ a {{ color: red }} }}"), Source::Yours).unwrap().sites.is_empty(), "{bad}");
        }
    }

    #[test]
    fn page_css_cannot_reach_the_network() {
        for value in [
            "url(https://x.test/a)",
            "url('https://x.test/a')",
            "URL(x)",
            "\\75rl(x)",
            "u\\72l(x)",
            "image-set('a.png' 1x)",
            "-webkit-image-set(url(a) 1x)",
            "cross-fade(url(a), url(b))",
            "-webkit-cross-fade(url(a), url(b), 50%)",
            "element(#a)",
            "src('a')",
            "attr(data-x url)",
            "image(a.png)",
        ] {
            let css = page(&format!("a {{ background: {value} }}"), Source::Yours);
            assert!(css.is_empty(), "{value}: {css}");
        }
        for at in [
            "@import 'x';",
            "@\\69mport 'x';",
            "@font-face { src: local(a) }",
            "@namespace x url(y);",
            "@property --x { syntax: '*' }",
            "@counter-style x { symbols: a }",
            "@page { color: red }",
        ] {
            assert!(page(at, Source::Yours).is_empty(), "{at}");
        }
    }

    #[test]
    fn output_is_rebuilt_from_accepted_tokens_only() {
        let css = page("a/**/b, .c { color: red; background: url(x) } d { color: blue } @media (min-width: 1px) { e { color: red } }", Source::Yours);
        assert_eq!(css, "a/**/b, .c{color:red;}d{color:blue;}@media (min-width: 1px){e{color:red;}}");
        let again = parse(&format!("@tarn-site a.test {{ {css} }}"), Source::Yours).unwrap();
        assert_eq!(again.sites[0].css, css, "re-parsing the output changes nothing");
        assert!(page("a { color: red; } } b { color: red }", Source::Yours).ends_with('}'));
        assert!(page("a { content: \"\\\"}</style>\" }", Source::Yours).contains("\\\""));
    }

    #[test]
    fn tiers_limit_what_unverified_and_every_site_css_may_do() {
        let defacing = "a { content: \"x\"; display: none; color: red; position: fixed }";
        assert_eq!(page(defacing, Source::Unverified), "a{color:red;}");
        assert!(page(defacing, Source::Yours).contains("display:none"));
        assert!(page(defacing, Source::Official).contains("content:"));
        for source in [Source::Yours, Source::BuiltIn, Source::Official, Source::Unverified] {
            let any = parse(&format!("@tarn-site * {{ {defacing} }}"), source).unwrap();
            assert_eq!(any.sites[0].css, "a{color:red;}");
            assert!(parse("@tarn-site * { @keyframes k { from { color: red } } }", source).unwrap().sites.is_empty());
        }
        assert_eq!(page("a { background-color: var(--x) }", Source::Unverified), "", "no var() in cosmetic CSS");
        assert_eq!(page("a { --x: red }", Source::Unverified), "");
        assert_eq!(page("a { background-color: var(--x) }", Source::Yours), "a{background-color:var(--x);}");
    }

    #[test]
    fn see_through_text_is_refused_in_every_tier() {
        for source in [Source::Yours, Source::Unverified] {
            for v in ["transparent", "#0000", "rgba(0, 0, 0, 0.5)", "rgb(0 0 0 / 10%) !important"] {
                assert!(page(&format!("a {{ color: {v} }}"), source).is_empty(), "{v}");
            }
            assert!(!page("a { color: rgba(0, 0, 0, 0.7) }", source).is_empty());
        }
    }

    #[test]
    fn hidden_text_and_costly_selectors_are_refused() {
        for source in [Source::Yours, Source::Unverified] {
            for v in [
                "rgb(0 0 0 / calc(0))",
                "rgb(0 0 0 / none)",
                "hsl(0.5turn 0% 0% / 0)",
                "hsl(1rad 0% 0% / 0)",
                "rgb(20deg 0 0)",
                "rgb(from transparent 0 0 0)",
                "hsl(from transparent 0 0% 0%)",
                "oklch(0 0 0 / 0)",
                "color-mix(in srgb, red 0%, transparent)",
                "var(--x)",
                "TRANSPARENT",
                "-apple-system-quaternary-label",
                "-webkit-link",
                "Canvas",
                "GrayText",
            ] {
                assert!(page(&format!("a {{ color: {v} }}"), source).is_empty(), "{v}");
            }
            assert!(page("a { color: red; } b { color: currentcolor } c { color: rebeccapurple }", source).contains("currentcolor"));
            assert!(!page("a { color-scheme: dark !important; color: red }", Source::Unverified).contains("color-scheme"));
            assert!(page("a { color: rebeccapurple }", source).contains("rebeccapurple"));
            let angles = page("a { color: rgb(20 0 0) } b { color: hsl(20deg 100% 50%) }", source);
            assert!(angles.contains("rgb(") && angles.contains("hsl("), "{angles}");
        }
        assert!(page("a { -webkit-text-fill-color: transparent }", Source::Yours).is_empty());
        assert!(page(":has(a) { color: red }", Source::Unverified).is_empty(), ":has only in full sheets");
        assert!(parse("@tarn-site * { *:has(*) { color: red } }", Source::Yours).unwrap().sites.is_empty());
    }

    #[test]
    fn every_site_styles_share_one_budget() {
        let block = format!("@tarn-site * {{ {} }}\n", "a { color: red } ".repeat(900));
        let p = parse(&block.repeat(4), Source::Yours).unwrap();
        let total: usize = p.sites.iter().map(|s| s.css.len()).sum();
        assert!(total <= MAX_ANY_SITE_BYTES && p.sites.len() == 1, "{} sheets, {total} bytes", p.sites.len());
    }

    #[test]
    fn page_sheets_come_once_each_every_site_first_and_capped() {
        let sheet = |hosts: Vec<HostPattern>, css: &str| SiteSheet { hosts, css: css.into() };
        let mut active = built_in(&ThemeRef::DARK).unwrap();
        active.parsed.sites =
            vec![sheet(vec![HostPattern::Exact("a.test".into()), HostPattern::Suffix("b.test".into())], "a{}"), sheet(vec![HostPattern::Any], "b{}")];
        assert_eq!(page_sheets(&active, true), [("*".to_owned(), "b{}".to_owned()), ("a.test,*.b.test".into(), "a{}".into())]);
        assert!(page_sheets(&active, false).is_empty());
        active.page_css = false;
        assert!(page_sheets(&active, true).is_empty(), "the theme's website styles are off");
        active.page_css = true;
        let big = "x".repeat(store::MAX_SITE_CSS / 2 + 1);
        active.parsed.sites = vec![sheet(vec![HostPattern::Exact("a.test".into())], &big), sheet(vec![HostPattern::Exact("b.test".into())], &big)];
        assert_eq!(page_sheets(&active, true).len(), 1, "the sheet that would pass the cap is left out");
        assert_eq!(pages_setting(4), "theme_pages.4");
    }

    #[test]
    fn selectors_are_limited() {
        assert!(!page(":has(a) b { color: red }", Source::Yours).is_empty());
        assert!(page(":has(:has(a)) { color: red }", Source::Yours).is_empty());
        assert!(page(":is(:has(:has(a))) { color: red }", Source::Yours).is_empty());
        assert!(!page("input[type=\"password\" i], a:nth-child(2n+1)::selection { color: red }", Source::Yours).is_empty());
        assert!(page(":host-context(x) { color: red }", Source::Yours).is_empty());
        assert!(page("a { b { color: red } }", Source::Yours).is_empty(), "no nested rules");
    }

    #[test]
    fn the_rule_count_is_capped() {
        let many = "a { color: red } ".repeat(MAX_RULES + 5);
        let p = parse(&format!("@tarn-site a.test {{ {many} }}"), Source::Yours).unwrap();
        assert_eq!(p.sites[0].css.matches('{').count(), MAX_RULES);
        assert!(p.warnings.iter().any(|w| w.contains("rules")));
    }

    #[test]
    fn styles_for_every_site_are_capped() {
        let big = "a { color: red } ".repeat(1_500);
        assert!(parse(&format!("@tarn-site * {{ {big} }}"), Source::Yours).unwrap().sites.is_empty());
        assert!(!parse(&format!("@tarn-site a.test {{ {big} }}"), Source::Yours).unwrap().sites.is_empty());
    }

    #[test]
    fn to_css_round_trips() {
        let meta = Meta { name: "Mine \"x\"".into(), author: String::new(), version: "1".into(), scheme: Scheme::Light };
        let mut tokens = Tokens::LIGHT;
        tokens.accent = 0x12345678;
        tokens.radius[2] = 3.5;
        tokens.fog_mode = Fog::Off;
        tokens.search_effect = Effect::Flames;
        tokens.search_color = Some(0x3e95cbff);
        let sites = vec![
            SiteSheet { hosts: vec![HostPattern::Any], css: "a{color:red;}".into() },
            SiteSheet { hosts: vec![HostPattern::Exact("a.test".into()), HostPattern::Suffix("b.test".into())], css: "b{display:none;}".into() },
        ];
        let original =
            Parsed { meta, tokens, font: Some("Inter".into()), adjusted: vec![], warnings: vec![], sites, backdrop: None, layers_css: String::new() };
        let p = parse(&to_css(&original), Source::Yours).unwrap();
        assert_eq!(p, original);
    }

    #[test]
    fn only_unknown_layers_leave_the_fog() {
        let parsed = parse(":root { --tarn-accent: #123456 } @tarn-layer nothing { }", Source::Unverified).unwrap();
        assert!(parsed.backdrop.is_none());
    }

    #[test]
    fn to_css_keeps_the_backdrop_layers() {
        let css = "@tarn-theme { name: \"L\"; }\n@tarn-layer gradient { colors: #102030, #405060; speed: 20; }\n@tarn-layer particles { count: 40; }";
        let original = parse(css, Source::Yours).unwrap();
        assert!(original.backdrop.as_ref().is_some_and(|s| s.layers.len() == 2));
        let again = parse(&to_css(&original), Source::Yours).unwrap();
        assert_eq!((again.backdrop, again.layers_css), (original.backdrop, original.layers_css));
        let blocks = (1..=5).map(|n| format!("@tarn-layer particles {{ count: {n}; }}\n")).collect::<String>();
        let original = parse(&format!("@tarn-layer nothing {{ }}\n{blocks}"), Source::Yours).unwrap();
        let counts = |p: &Parsed| {
            p.backdrop
                .iter()
                .flat_map(|s| &s.layers)
                .map(|l| if let crate::backdrop::Kind::Particles { count, .. } = l.kind { count } else { 0 })
                .collect::<Vec<_>>()
        };
        assert_eq!(counts(&original), [1, 2, 3], "only the first four blocks are read");
        assert_eq!(counts(&parse(&to_css(&original), Source::Yours).unwrap()), [1, 2, 3], "and written back");
    }

    #[test]
    fn never_panics_and_output_is_stable() {
        const PIECES: [&str; 32] = [
            "{",
            "}",
            "(",
            ")",
            "[",
            "]",
            ";",
            ":",
            ",",
            "\"",
            "'",
            "\\",
            "/*",
            "*/",
            "@",
            "#",
            "-",
            "url(",
            "@tarn-site",
            "*",
            "a",
            ".b",
            "color",
            "red",
            " ",
            "\n",
            "\u{0}",
            "é",
            "!important",
            "rgb(",
            "calc(",
            "--tarn-text",
        ];
        let mut seed = 0x2545f4914f6cdd1du64;
        for _ in 0..10_000 {
            let mut s = String::new();
            for _ in 0..(seed % 64) {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                s.push_str(PIECES[(seed % PIECES.len() as u64) as usize]);
            }
            for source in [Source::Yours, Source::Unverified] {
                let p = parse(&s, source).unwrap();
                for sheet in &p.sites {
                    let again = parse(&format!("@tarn-site a.test {{ {} }}", sheet.css), Source::Yours).unwrap();
                    assert_eq!(again.sites.first().map(|x| x.css.as_str()), Some(sheet.css.as_str()), "input {s:?}");
                }
            }
        }
    }

    #[test]
    fn a_full_size_theme_parses_within_budget() {
        let rule = "a.b > c:hover, d[e=\"f\"] { color: rgb(1 2 3); background-color: #123456; } ";
        let css = format!("@tarn-site a.test {{ {} }}", rule.repeat((MAX_THEME_BYTES - 64) / rule.len()));
        let start = std::time::Instant::now();
        parse(&css, Source::Yours).unwrap();
        // Timed only in release: debug builds on a loaded CI runner are too slow to judge.
        if !cfg!(debug_assertions) {
            assert!(start.elapsed().as_millis() <= 10, "{:?}", start.elapsed());
        }
    }
}
