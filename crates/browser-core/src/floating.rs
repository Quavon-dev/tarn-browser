// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The chrome that floats over a web page on Liquid Glass: how much of the page each theme lets
//! through while its text stays readable on any page, and the lake on the start page.

use crate::command::Connection;
use crate::theme::{NOT_SECURE_DARK, NOT_SECURE_LIGHT, Tokens, contrast, keeps_readable, luminance, over, secure_fill, secures, toward};

const WHITE: u32 = 0xffffffff;
const BLACK: u32 = 0x000000ff;
const NIGHT: u32 = 0x05080cff;
const READABLE: f32 = 4.5;
/// The thinnest tint over the system's glass, light and dark: the dark one greys the theme's colour.
const THINNEST: [f32; 2] = [0.12, 0.45];
/// How much of the page the clearest glass lets through, over a page of the theme's own scheme
/// and over one of the other, where thin glass turns muddy.
const CLEAREST: [f32; 2] = [0.62, 0.16];

/// The colours of a theme's chrome over a page. `bar` and `card` carry in their alpha how much of
/// the page they hide.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Floating {
    pub bar: u32,
    pub card: u32,
    pub text: u32,
    pub muted: u32,
    pub label: u32,
    pub selected: u32,
}

pub(crate) fn mix(a: u32, b: u32, share: f32) -> u32 {
    toward(b, a, share) | 0xff
}

fn alpha(c: u32, a: f32) -> u32 {
    c & !0xff | (a.clamp(0., 1.) * 255.).round() as u32
}

fn opacity(c: u32) -> f32 {
    (c & 0xff) as f32 / 255.
}

/// What macOS's regular glass makes of the darkest page under a light theme and of the brightest
/// under a dark one, measured on macOS 27 as `0x88` and `0x79`, each a sixth of the way worse. iOS 27
/// makes `0x84` of the darkest page.
const DIMMEST_ON_LIGHT: u32 = 0x707070ff;
const BRIGHTEST_ON_DARK: u32 = 0x909090ff;
/// The macOS versions the two were measured on; another one's glass may let more of a page through.
const MEASURED_ON: [(u32, u32); 1] = [(27, 0)];

/// A white, cyan, magenta, yellow, green, red, blue and black page under the regular glass of
/// macOS 27.0: a dark sheet by its shorter side in points, and a light one of any size. Every other
/// page lies between them (`scripts/measure-glass.swift`).
const UNDER_DARK: [(f32, [u32; 8]); 3] = [
    (110., [0x858585ff, 0x3f9c9fff, 0xf155faff, 0x8f8d1fff, 0x45a426ff, 0xfc4d2cff, 0x1638ffff, 0x1a1a1aff]),
    (80., [0xaaaaaaff, 0x4cbcbfff, 0xfe59ffff, 0xb2b027ff, 0x52c12cff, 0xff4f2eff, 0x1638ffff, 0x1a1a1aff]),
    (0., [0xc1c1c1ff, 0x55cfd2ff, 0xff5bffff, 0xc9c62dff, 0x5cd333ff, 0xff5131ff, 0x1638ffff, 0x1a1a1aff]),
];
const UNDER_LIGHT: [u32; 8] = [0xf3f3f3ff, 0x8ffcffff, 0xff9bffff, 0xf9f66bff, 0x96fa75ff, 0xff9c8bff, 0x8f94ffff, 0x979797ff];

/// The pages the system's glass makes of any page under a sheet whose shorter side is `side`
/// points: `ANY_PAGE` where it was not measured.
pub fn under_sheet(light: bool, macos: Option<(u32, u32)>, side: f32) -> &'static [u32] {
    if !macos.is_some_and(|version| MEASURED_ON.contains(&version)) {
        &ANY_PAGE
    } else if light {
        &UNDER_LIGHT
    } else {
        UNDER_DARK.iter().find(|(least, _)| side >= *least).map_or(&ANY_PAGE, |(_, pages)| pages)
    }
}

/// What the system's glass makes of `page`, between the first and the last of `pages`, which it makes
/// of a white and a black one.
pub fn page_under(page: u32, pages: &[u32]) -> u32 {
    let [white, .., black] = pages else { return page | 0xff };
    let page = over(page, WHITE);
    [24, 16, 8].into_iter().fold(0xff, |colour, n| {
        let part = |c: u32| c >> n & 0xff;
        colour | (part(*black) + part(page) * part(*white).saturating_sub(part(*black)) / 0xff) << n
    })
}

/// `fg`'s lowest contrast on `glass`, under the fill `on`, over a white and a black page. Every
/// other page lies between the two.
fn lowest(fg: u32, glass: u32, on: u32) -> f32 {
    lowest_over(&ANY_PAGE, fg, glass, on)
}

fn lowest_over(pages: &[u32], fg: u32, glass: u32, on: u32) -> f32 {
    pages.iter().map(|page| contrast(fg, over(on, over(glass, *page)))).fold(f32::MAX, f32::min)
}

/// Every page as it is, between white and black.
pub const ANY_PAGE: [u32; 2] = [WHITE, BLACK];

/// Every page as the system's glass of a light or dark sheet shows it on this version of macOS:
/// `ANY_PAGE` where it was not measured.
pub fn system_glass_over(light: bool, macos: Option<(u32, u32)>) -> [u32; 2] {
    if macos.is_some_and(|version| MEASURED_ON.contains(&version)) { measured(light) } else { ANY_PAGE }
}

/// Every page as the system's glass of a light or dark sheet shows it where it was measured.
pub fn measured(light: bool) -> [u32; 2] {
    if light { [WHITE, DIMMEST_ON_LIGHT] } else { [BRIGHTEST_ON_DARK, BLACK] }
}

fn steps(from: f32) -> impl Iterator<Item = f32> {
    (0..=100).map(move |n| from + n as f32 / 100.).take_while(|k| *k < 1.).chain([1.])
}

/// `fill` as clear as `wanted` allows, hiding more of the page until every one of `inks` reads on
/// it over any page. For colours that stay fixed, such as the address and its warnings.
pub fn hiding(fill: u32, wanted: f32, inks: &[u32]) -> u32 {
    let at = steps(wanted.clamp(0., 1.)).find(|k| inks.iter().all(|ink| lowest(*ink, alpha(fill, *k), 0) >= READABLE));
    alpha(fill, at.unwrap_or(1.))
}

/// `hiding` for security colours: `own`, Tarn's fill, where some ink cannot read on `fill` at all.
/// `inks` read on the bare fill and under each of the fixed `tints`, or as well as on `own`.
pub fn guarded(fill: u32, own: u32, wanted: f32, inks: &[u32], tints: &[u32]) -> u32 {
    let own = own | 0xff;
    let reads = |glass: u32| {
        let on = |tint: u32| inks.iter().all(|ink| lowest(*ink, glass, tint) >= READABLE.min(contrast(*ink, over(tint, own))));
        on(0) && tints.iter().all(|tint| on(*tint))
    };
    let fill = if reads(fill | 0xff) { fill } else { own };
    alpha(fill, steps(wanted.clamp(0., 1.)).find(|k| reads(alpha(fill, *k))).unwrap_or(1.))
}

/// `top` laid over `under`, both see-through, as one colour.
pub fn stacked(top: u32, under: u32) -> u32 {
    let (a, b) = (opacity(top), opacity(under) * (1. - opacity(top)));
    if a + b == 0. {
        return 0;
    }
    alpha(mix(top, under, a / (a + b)), a + b)
}

/// The one fill of the selected tab and of the address field (`address_pane`) on glass: `pane`, the
/// design's own, on a sheet of the see-through colour `sheet`, with as much more of that colour
/// under it as every one of the `inks` needs to read bare and under each of the `tints`, whatever
/// colour the page has; `pages` is what of it reaches the sheet, `ANY_PAGE` or `under_sheet`.
/// `None` where an ink never reads, and both take their opaque fill.
pub fn tab_pane(pane: u32, sheet: u32, pages: &[u32], inks: &[u32], tints: &[u32]) -> Option<u32> {
    let reads = |fill: u32| {
        [0].iter().chain(tints).all(|tint| {
            let grounds: Vec<u32> = pages.iter().map(|page| over(*tint, over(fill, over(sheet, *page)))).collect();
            // An ink between two of them would vanish on a page of its own brightness.
            inks.iter().all(|ink| {
                let lighter = |ground: &u32| luminance(*ink) > luminance(*ground);
                grounds.iter().all(|ground| lighter(ground) == lighter(&grounds[0]) && contrast(*ink, *ground) >= READABLE)
            })
        })
    };
    steps(0.).map(|k| if k == 0. { pane } else { stacked(pane, alpha(sheet, k)) }).find(|fill| reads(*fill))
}

/// `tab_pane` for the address field of a page with this `connection`. `None` for a page that is not
/// secure or has no site of its own, whose field is opaque.
pub fn address_pane(connection: Connection, pane: u32, sheet: u32, pages: &[u32], inks: &[u32], tints: &[u32]) -> Option<u32> {
    if connection != Connection::Secure {
        return None;
    }
    tab_pane(pane, sheet, pages, inks, tints)
}

/// The glass of the site card in a light and in a dark scheme, where no theme has a fill for it.
pub const SITE_GLASS: [u32; 2] = [0xf4f7fbff, 0x1a212cff];
/// The least the site card's glass hides of the page, whatever a theme asks for.
const SITE_HIDES: f32 = 0.8;

/// What a client knows about the site card before it draws it.
#[derive(Clone, Copy, Debug)]
pub struct SiteCard {
    pub light: bool,
    pub connection: Connection,
    /// The opaque fill of "Themed security surfaces", which the card has wherever it is not glass.
    pub opaque: u32,
    /// The colour of its glass: that of `SITE_GLASS`, or a theme's fill that passed `secure_fill`.
    pub tint: u32,
    /// The client blurs everything of the page under the card so that no text or shape shows.
    pub blurred: bool,
    pub less_transparency: bool,
    pub more_contrast: bool,
    /// The theme has no glass, or the user switched it off.
    pub solid: bool,
}

/// The fill of the site card (threat model S29): its `tint` hiding 80 % of the page, or as much more
/// as it takes for all that is `drawn` to reach 4.5:1 over every colour a page can have; `opaque`
/// where that is not enough or the card may not be glass. `drawn` is each colour of text, icons and
/// controls with the fills between it and the card, the lowest first, once for each state it can be
/// in. The scheme's text and "Not Secure" are counted whatever the client says.
pub fn site_card_pane(card: SiteCard, drawn: &[(u32, &[u32])]) -> u32 {
    let opaque = card.opaque | 0xff;
    if !card.blurred || card.less_transparency || card.more_contrast || card.solid {
        return opaque;
    }
    let (own, not_secure) = if card.light { (&Tokens::LIGHT, NOT_SECURE_LIGHT) } else { (&Tokens::DARK, NOT_SECURE_DARK) };
    let warns = (card.connection == Connection::NotSecure).then_some((not_secure, &[][..]));
    let fixed = [(own.text, &[][..]), (own.text, &[own.hover]), (own.text, &[own.pressed]), (own.muted, &[])];
    let inks: Vec<_> = fixed.into_iter().chain(warns).chain(drawn.iter().copied()).collect();
    let reads = |glass: &u32| inks.iter().all(|(ink, fills)| reads_on_every_page(*ink, *glass, fills));
    steps(SITE_HIDES).map(|k| alpha(card.tint, k)).take_while(|glass| glass & 0xff < 0xff).find(reads).unwrap_or(opaque)
}

/// `site_card_pane` for a slim notice: a pop-up was refused, the page does not answer or a link opens
/// another app. Opaque on every page that is not secure.
pub fn slim_notice_pane(notice: SiteCard, drawn: &[(u32, &[u32])]) -> u32 {
    if notice.connection == Connection::Secure { site_card_pane(notice, drawn) } else { notice.opaque | 0xff }
}

/// Whether `ink` on `fills`, on `glass`, reaches 4.5:1 over each of the 16.7 million colours of a page.
fn reads_on_every_page(ink: u32, glass: u32, fills: &[u32]) -> bool {
    // What is seen gets lighter with each channel of the page, so the two ends of a box of colours
    // bound all in it. A box they do not settle is halved; one still open after `halvings` fails.
    fn settled(low: [u32; 3], high: [u32; 3], halvings: u32, seen: &impl Fn([u32; 3]) -> [f32; 2]) -> bool {
        let ([ground_low, ink_low], [ground_high, ink_high]) = (seen(low), seen(high));
        let apart = |light: f32, dark: f32| (light + 0.05) / (dark + 0.05) >= READABLE;
        let end = |ground: f32, ink: f32| apart(ground.max(ink), ground.min(ink));
        if apart(ink_low, ground_high) || apart(ground_low, ink_high) {
            return true;
        }
        if halvings == 0 || low == high || !end(ground_low, ink_low) || !end(ground_high, ink_high) {
            return false;
        }
        let widest = (0..3).max_by_key(|n| high[*n] - low[*n]).unwrap_or(0);
        let middle = (low[widest] + high[widest]) / 2;
        let (mut below, mut above) = (high, low);
        (below[widest], above[widest]) = (middle, middle + 1);
        settled(low, below, halvings - 1, seen) && settled(above, high, halvings - 1, seen)
    }
    let seen = |[r, g, b]: [u32; 3]| {
        let ground = fills.iter().fold(over(glass, r << 24 | g << 16 | b << 8 | 0xff), |under, fill| over(*fill, under));
        [luminance(ground), luminance(over(ink, ground))]
    };
    settled([0; 3], [255; 3], 12, &seen)
}

/// The colour the system's glass, measured over `pages`, shows of a page that is `edge` there. `None`
/// where that glass was not measured.
pub fn seen_under(edge: u32, pages: &[u32]) -> Option<u32> {
    let [white, cyan, magenta, yellow, green, red, blue, black] = pages else { return None };
    let edge = over(edge, WHITE);
    let corners =
        [(0xffffff, white), (0x00ffff, cyan), (0xff00ff, magenta), (0xffff00, yellow), (0x00ff00, green), (0xff0000, red), (0x0000ff, blue), (0, black)];
    let near = |corner: u32| [16, 8, 0].iter().map(|n| ((corner >> n & 0xff) ^ (!(edge >> 8) >> n & 0xff)) as f32 / 255.).product::<f32>();
    Some([24, 16, 8].into_iter().fold(0xff, |colour, n| {
        let part: f32 = corners.iter().map(|(corner, seen)| near(*corner) * (**seen >> n & 0xff) as f32).sum();
        colour | (part.round() as u32).min(0xff) << n
    }))
}

/// The selected tab beside a page that the glass next to it shows as `seen`: the opaque colour that
/// the address field, the pane `glass` on `sheet`, has over it, so the two look the same whatever
/// else of the page is under the tab. `None` where an ink would not read, and the tab keeps the
/// see-through pane.
pub fn tab_beside(seen: u32, glass: u32, sheet: u32, inks: &[u32], tints: &[u32]) -> Option<u32> {
    let fill = over(glass, over(sheet, seen));
    let reads = |tint: &u32| inks.iter().all(|ink| contrast(*ink, over(*tint, fill)) >= READABLE);
    [0].iter().chain(tints).all(reads).then_some(fill)
}

/// A plain page of a light and of a dark scheme under the system's glass.
const PLAIN_PAGE: [u32; 2] = [0xf3f3f3ff, 0x262626ff];

/// `tab_pane` without its see-through: the opaque colour that `pane` on `sheet` shows over a plain
/// page of the scheme, whatever page there is. It passes the test of `secure_fill` and keeps `inks`
/// readable under `tints`, both against `own`, Tarn's sheet: a theme's colour that fails grows darker, or
/// lighter in a light scheme, until it does.
pub fn plain_pane(pane: u32, sheet: u32, own: u32, light: bool, inks: &[u32], tints: &[u32]) -> u32 {
    let [wished, own] = [sheet, own].map(|sheet| over(pane, over(sheet, PLAIN_PAGE[usize::from(!light)])));
    let reads = |fill: &u32| secures(*fill, own, light) && keeps_readable(*fill, own, inks, tints);
    let end = if light { WHITE } else { BLACK };
    (0..20).map(|n| mix(end, wished, n as f32 / 20.)).find(reads).unwrap_or(own)
}

/// `ink` with as much of `text`, the strongest, in it as it needs to read.
pub fn strengthened(ink: u32, text: u32, reads: impl Fn(u32) -> bool) -> u32 {
    let share = |k: f32| alpha(if k > 0. { mix(text, ink, k) } else { ink }, opacity(ink) + k);
    (0..=10).map(|n| share(n as f32 / 10.)).find(|c| reads(*c)).unwrap_or(text)
}

/// The address field's fill on glass: `bar`, as clear as the fixed `inks` drawn on it allow over
/// every page. `None` where the field keeps the opaque fill of `raised`: on a page that is not
/// `secure`, and where nothing `blurs` the page behind it, as when the system asks for less
/// transparency.
pub fn address(bar: u32, light: bool, inks: &[u32], secure: bool, blurs: bool) -> Option<u32> {
    (secure && blurs).then(|| clearest_address(bar, opacity(bar), light, ANY_PAGE, inks)).flatten()
}

/// `address` laid over the system's regular glass, which evens out the page by itself.
pub fn address_on_system_glass(bar: u32, light: bool, inks: &[u32], secure: bool, blurs: bool) -> Option<u32> {
    address(bar, light, inks, secure, blurs)?;
    clearest_address(bar, THINNEST[usize::from(!light)], light, measured(light), inks)
}

fn clearest_address(bar: u32, thinnest: f32, light: bool, pages: [u32; 2], inks: &[u32]) -> Option<u32> {
    let own = if light { Tokens::LIGHT } else { Tokens::DARK };
    let tints = [0, own.hover, own.pressed, own.control];
    let reads = |fill: u32| {
        tints.iter().all(|tint| {
            let [bright, dark] = pages.map(|page| over(*tint, over(fill, page)));
            // The ink nearest to the ground, on the ground nearest to the ink, so that no page between the two reads worse.
            let (near, ground) = if light { (bright, dark) } else { (dark, bright) };
            inks.iter().all(|ink| {
                let ink = over(*ink, near);
                contrast(ink, ground) >= READABLE && (contrast(BLACK, ink) < contrast(BLACK, ground)) == light
            })
        })
    };
    steps(thinnest).map(|k| alpha(bar, k)).take_while(|fill| fill & 0xff < 0xff).find(|fill| reads(*fill))
}

/// What lies raised where nothing is see-through: the fills of the tab in front and of the address
/// field, which falls back to the theme's card and then to Tarn's own where `secure_fill` refuses
/// it. The two differ only where the theme's text cannot be read on the field.
pub fn raised(t: &Tokens, light: bool) -> [u32; 2] {
    let f = Floating::of(&Tokens { glass: 0, ..*t }, light, true);
    let tab = over(if light { alpha(WHITE, 0.6) } else { f.selected }, f.bar);
    let field = match secure_fill(&Tokens { surface: tab, ..*t }, light, |t| t.surface) {
        fill if fill == tab => fill,
        _ => secure_fill(t, light, |t| t.surface),
    };
    [if contrast(f.text, field) >= READABLE { field } else { tab }, field]
}

/// How much of a page a theme's glass hides before readability asks for more. `matched`: the page
/// is as light or as dark as the theme.
pub fn wanted(t: &Tokens, matched: bool) -> f32 {
    1. - CLEAREST[usize::from(!matched)] * f32::from(t.glass.min(100)) / 100.
}

/// The strength at which glass is as see-through as the theme asks.
pub const NORMAL: u8 = 50;

/// `t` with glass `strength` (0 to 100) see-through. A theme without glass keeps none, and what
/// `Floating::of` and `tab_pane` ask for its text holds at every strength.
pub fn see_through(t: &Tokens, strength: u8) -> Tokens {
    if t.glass == 0 {
        return *t;
    }
    let (theme, strength, normal) = (u16::from(t.glass.min(100)), u16::from(strength.min(100)), u16::from(NORMAL));
    let glass = if strength <= normal { theme * strength / normal } else { theme + (100 - theme) * (strength - normal) / (100 - normal) };
    Tokens { glass: glass.max(1) as u8, ..*t }
}

/// The see-through colour of a sheet of the system's glass at `strength`: from the `bar` that reads
/// by itself, over `design`, the look at `NORMAL`, to a quarter of that. `Floating::on_sheet` makes
/// it denser again where its text needs that.
pub fn at_strength(bar: u32, design: u32, strength: u8) -> u32 {
    let share = f32::from(strength.min(100)) / f32::from(NORMAL);
    let (design, ends) = (opacity(design), if share <= 1. { opacity(bar) } else { opacity(design) / 4. });
    alpha(bar, design + (ends - design) * (share - 1.).abs())
}

/// How much `colour` goes into glass of the user's own colour, strongest first, and how much more
/// of the page the glass may hide for it.
const TINTS: [f32; 5] = [0.24, 0.2, 0.15, 0.1, 0.05];
const TINT_HIDES: f32 = 0.1;

/// `t` with its glass in the user's own `colour` (`0xRRGGBB`), as strongly as its text still reads
/// on it over any page and the glass stays about as see-through; else the theme's own.
pub fn tinted(t: &Tokens, colour: u32, light: bool) -> Tokens {
    if t.glass == 0 {
        return *t;
    }
    let hides = |t: &Tokens| {
        let f = Floating::of(t, light, true);
        let reads = |ink: u32, on: &[u32]| [f.bar, f.card].iter().all(|glass| on.iter().all(|on| lowest(ink, *glass, *on) >= READABLE));
        let all = reads(f.text, &[0, t.hover, t.control, f.selected]) && [f.muted, f.label].iter().all(|ink| reads(*ink, &[0, t.hover]));
        all.then(|| opacity(f.bar).max(opacity(f.card)))
    };
    let most = hides(t).unwrap_or(1.) + TINT_HIDES;
    let colour = colour << 8 | 0xff;
    let with = |share: f32| {
        let mut own = *t;
        own.sidebar.from = mix(colour, t.sidebar.from, share);
        own.surface = mix(colour, t.surface, share);
        own
    };
    TINTS.into_iter().map(with).find(|t| hides(t).is_some_and(|h| h <= most)).unwrap_or(*t)
}

/// The ends of a card filled with the theme's accent, dark enough for white words.
pub fn banner(t: &Tokens) -> [u32; 2] {
    let mut from = t.accent | 0xff;
    while contrast(WHITE, from) < READABLE {
        from = mix(BLACK, from, 0.04);
    }
    [from, mix(BLACK, from, 0.5)]
}

impl Floating {
    /// `fill`, one of these colours, laid over the system's regular glass, which evens out the
    /// page by itself: as thin as the text on it allows over `pages`, `system_glass_over`.
    pub fn over_system_glass(&self, fill: u32, t: &Tokens, pages: [u32; 2], light: bool) -> u32 {
        if fill & 0xff == 0xff {
            return fill;
        }
        steps(THINNEST[usize::from(!light)])
            .map(|k| alpha(fill, k))
            .take_while(|c| c & 0xff < fill & 0xff)
            .find(|c| self.reads_on_system_glass(*c, t, &pages))
            .unwrap_or(fill)
    }

    /// Whether the text and the marks of the chrome read on `fill` over whatever the system's glass makes of a page, one of `pages`.
    pub fn reads_on_system_glass(&self, fill: u32, t: &Tokens, pages: &[u32]) -> bool {
        let on = |ink: u32, fills: &[u32]| fills.iter().all(|over| lowest_over(pages, ink, fill, *over) >= READABLE);
        on(self.text, &[0, t.hover, t.control, self.selected]) && [self.muted, self.label].iter().all(|ink| on(*ink, &[0, t.hover]))
    }

    /// These colours on a sheet of the see-through colour `sheet`, which goes to `bar`, over glass
    /// that shows any page as one of `pages`. Every text reads bare and under each of the `tints`, on
    /// the sheet and on each of the `panes` in it: first the muted text grows stronger, then the
    /// sheet denser. Where the opaque sheet falls short, no less than there.
    pub fn on_sheet(&self, sheet: u32, pages: &[u32], panes: &[u32], tints: &[u32]) -> Floating {
        let fills: Vec<u32> = [0].iter().chain(panes).flat_map(|pane| [0].iter().chain(tints).map(|tint| stacked(*tint, *pane))).collect();
        let reads = |ink: u32, sheet: u32| fills.iter().all(|on| lowest_over(pages, ink, sheet, *on) >= READABLE.min(contrast(ink, over(*on, sheet | 0xff))));
        let bar = steps(opacity(sheet)).map(|k| alpha(sheet, k)).find(|sheet| reads(self.text, *sheet)).unwrap_or(sheet | 0xff);
        let lift = |ink: u32| strengthened(ink, self.text, |ink| reads(ink, bar));
        Floating { bar, muted: lift(self.muted), label: lift(self.label), ..*self }
    }

    /// The theme's `muted` for quiet words on this sheet itself, such as a hint or a heading, over
    /// `pages`: as soft as it reads bare and under `hover`. A pane or a pressed fill needs `muted` of
    /// `on_sheet`, which is stronger.
    pub fn quiet(&self, muted: u32, pages: &[u32], hover: u32) -> u32 {
        strengthened(muted, self.text, |ink| [0, hover].iter().all(|on| lowest_over(pages, ink, self.bar, *on) >= READABLE))
    }

    /// This sheet hiding as much more of the page as the theme's `muted`, unchanged, needs for `quiet`.
    pub fn for_quiet(&self, muted: u32, pages: &[u32], hover: u32) -> Floating {
        let reads = |bar: u32| [0, hover].iter().all(|on| lowest_over(pages, muted, bar, *on) >= READABLE);
        let bar = steps(opacity(self.bar)).map(|k| alpha(self.bar, k)).find(|bar| reads(*bar)).unwrap_or(self.bar | 0xff);
        Floating { bar, ..*self }
    }

    /// The lowest contrast of these texts on their `bar` over any of `pages`, bare and under `fills`.
    fn least(&self, pages: &[u32], fills: &[u32]) -> f32 {
        let inks = [self.text, self.muted, self.label];
        inks.iter().flat_map(|ink| [0].iter().chain(fills).map(|on| lowest_over(pages, *ink, self.bar, *on))).fold(f32::MAX, f32::min)
    }

    /// `on_sheet` for a sheet more see-through than `design`, with the user's own `colour` (`0xRRGGBB`)
    /// taking up what the clearer glass lost of it, as far as the text reads no worse and the sheet
    /// hides about as much.
    pub fn on_tinted_sheet(&self, sheet: u32, design: u32, colour: u32, pages: &[u32], panes: &[u32], tints: &[u32]) -> Floating {
        let plain = self.on_sheet(sheet, pages, panes, tints);
        let lost = 1. - opacity(sheet) / opacity(design).max(0.01);
        let fills: Vec<u32> = panes.iter().chain(tints).copied().collect();
        let least = READABLE.min(plain.least(pages, &fills));
        let with = |share: f32| self.on_sheet(alpha(mix(colour << 8 | 0xff, sheet | 0xff, share * lost), opacity(sheet)), pages, panes, tints);
        let fits = |own: &Floating| opacity(own.bar) <= opacity(plain.bar) + TINT_HIDES && own.least(pages, &fills) >= least;
        if lost <= 0. { plain } else { [1., 0.75, 0.5, 0.25].into_iter().map(with).find(fits).unwrap_or(plain) }
    }

    /// Keeps the glass as clear as the theme asks: text grows stronger first, then the marked row
    /// softer, and only then does the glass hide more of the page.
    pub fn of(t: &Tokens, light: bool, matched: bool) -> Floating {
        let wanted = wanted(t, matched);
        let solid = t.glass == 0;
        let text = if solid { t.text } else { mix(if light { NIGHT } else { WHITE }, t.text, 0.6) };
        let mut selected = if lowest(t.text, t.sidebar.from | 0xff, t.selected) < 5.5 { alpha(t.text, 0.12) } else { t.selected };
        let marked = selected;
        let mut fit = |glass: u32| {
            for k in steps(wanted) {
                let glass = alpha(glass, k);
                if [t.hover, t.control].iter().any(|on| lowest(text, glass, *on) < READABLE) {
                    continue;
                }
                let softer = (0..=9).map(|n| alpha(marked, opacity(marked) * (1. - n as f32 * 0.05)));
                if let Some(fill) = softer.into_iter().find(|fill| lowest(text, glass, *fill) >= READABLE) {
                    if fill & 0xff < selected & 0xff {
                        selected = fill;
                    }
                    return glass;
                }
            }
            glass | 0xff
        };
        let mut glass = |colour: u32, enough: f32| {
            let mut colour = colour | 0xff;
            let mut found = fit(colour);
            for _ in 0..if light || solid { 0 } else { 8 } {
                if opacity(found) <= opacity(alpha(colour, wanted)).max(enough) {
                    break;
                }
                colour = mix(t.backdrop.from, colour, 0.3);
                found = fit(colour);
            }
            found
        };
        let (bar, card) = (glass(t.sidebar.from, 0.7), glass(t.surface, 0.72));
        let reads = |c: u32| [bar, card].iter().all(|g| [0, t.hover].iter().all(|on| lowest(c, *g, *on) >= READABLE));
        let lift = |c: u32| strengthened(c, text, reads);
        Floating { bar, card, text, muted: lift(t.muted), label: lift(t.space_label), selected }
    }
}

/// The share of the start page's height at which the lake begins.
pub const SHORE: f32 = 0.58;
const LAND: (f32, f32) = (1280., 400.);
/// How much of the land's width shows on a tall page: the mountain, foot to foot, between its shores.
const FRAMED: f32 = 624.;
const PEAK: f32 = 764.;
const FAR: &str = "M0 250C80 200 140 190 200 215C270 160 330 130 400 170C470 210 520 180 590 150C660 120 740 190 800 180C880 160 940 110 1010 150C1080 190 1160 170 1280 130V400H0Z";
const MOUNTAIN: &str = "M400 400C510 330 580 240 648 150C685 98 706 66 728 66C752 66 775 98 812 152C880 250 970 340 1080 400Z";
const SHADED: &str = "M728 66C752 66 775 98 812 152C880 250 970 340 1080 400H800L764 336L806 280L762 216L782 170L742 122Z";
const SNOW: &str =
    "M728 66C752 66 772 93 796 128C784 142 774 130 762 144C750 156 742 134 728 148C714 160 706 138 694 148C684 156 674 140 664 128C688 93 706 66 728 66Z";
const NEAR: &str = "M0 400V292C120 252 230 300 330 340C420 374 500 392 580 400ZM1280 400V270C1180 252 1090 318 1000 354C930 380 880 394 820 400Z";

struct Lake {
    sky: [u32; 2],
    far: u32,
    mountain: u32,
    shaded: u32,
    snow: u32,
    near: u32,
    water: [u32; 2],
    /// How far down the lake the names of the start page's sites begin.
    names: f32,
    /// The deep water's own colour, darker, over the depths the names lie in: as much of it at
    /// `names`, and at the lake's near end, as white names need.
    shade: (u32, [f32; 2]),
}

const MIRROR: f32 = 0.42;
/// How far down the lake the names of the sites begin on a start page that sets no height of its own.
const NAMES_DEPTH: f32 = 0.35;
/// `NAMES_DEPTH` as a share of the page's height, for `lake`.
pub const NAMES: f32 = SHORE + (1. - SHORE) * NAMES_DEPTH;
/// The depth at which the lake is all deep water.
const DEEP: f32 = 0.92;

impl Lake {
    /// What lies under words `at` a share of the water's depth: the water and the land mirrored in
    /// it, both under the deep water and the shade.
    fn under_names(&self, at: f32) -> [u32; 6] {
        let water = mix(self.water[1], self.water[0], at);
        let (shade, [first, last]) = self.shade;
        let shaded = first + (last - first) * ((at - self.names) / (1. - self.names)).clamp(0., 1.);
        [water, self.mountain, self.shaded, self.far, self.snow, self.near]
            .map(|c| mix(shade, mix(self.water[1], mix(c, water, MIRROR), (at / DEEP).min(1.)), shaded))
    }

    /// The land in an SVG `LAND` wide and high, its mountain `shift` to the right.
    fn land(&self, shift: f32) -> String {
        let path = |d: &str, c: u32| format!("<path fill=\"#{:06x}\" d=\"{d}\"/>", c >> 8);
        format!(
            "{}<g transform=\"translate({shift})\">{}{}{}</g>{}",
            path(FAR, self.far),
            path(MOUNTAIN, self.mountain),
            path(SHADED, self.shaded),
            path(SNOW, self.snow),
            path(NEAR, self.near)
        )
    }

    fn names_read(&self, at: f32) -> bool {
        self.under_names(at).iter().all(|c| contrast(WHITE, *c) >= 4.6)
    }

    fn of(t: &Tokens, light: bool, names: f32) -> Lake {
        let [haze, ridge, crest, _] = t.fog.map(|c| c | 0xff);
        let (back, page, accent) = (t.backdrop.from | 0xff, t.page | 0xff, t.accent | 0xff);
        let mut lake = if light {
            Lake {
                sky: [haze, page],
                far: mix(ridge, haze, 0.6),
                mountain: mix(accent, WHITE, 0.74),
                shaded: mix(accent, crest, 0.8),
                snow: WHITE,
                near: mix(crest, BLACK, 0.72),
                water: [mix(ridge, haze, 0.6), crest],
                names,
                shade: (crest, [0.; 2]),
            }
        } else {
            Lake {
                sky: [back, haze],
                far: mix(haze, back, 0.72),
                mountain: mix(accent, haze, 0.4),
                shaded: mix(accent, back, 0.3),
                snow: mix(crest, ridge, 0.77),
                near: mix(back, BLACK, 0.86),
                water: [mix(haze, back, 0.72), t.backdrop.to | 0xff],
                names,
                shade: (t.backdrop.to | 0xff, [0.; 2]),
            }
        };
        while contrast(WHITE, lake.shade.0) < 10. {
            lake.shade.0 = mix(BLACK, lake.shade.0, 0.04);
        }
        while !lake.names_read(1.) && lake.shade.1[1] < 1. {
            lake.shade.1[1] += 0.01;
        }
        while !steps(names).all(|at| lake.names_read(at)) && lake.shade.1[0] < 1. {
            lake.shade.1[0] += 0.01;
        }
        lake
    }
}

/// Every colour of the lake.
pub fn lake_colours(t: &Tokens, light: bool) -> Vec<u32> {
    let Lake { sky, far, mountain, shaded, snow, near, water, shade: (shade, _), .. } = Lake::of(t, light, NAMES_DEPTH);
    [&sky[..], &[far, mountain, shaded, snow, near, shade], &water].concat()
}

/// What the lake has under a search field just below its shore: the feet of the land, the water and
/// the land mirrored in it. The snow and the sky lie too far above.
pub fn lake_shore(t: &Tokens, light: bool) -> Vec<u32> {
    let lake = Lake::of(t, light, NAMES_DEPTH);
    let land = [lake.far, lake.mountain, lake.shaded, lake.near];
    let mirrored = land.map(|c| mix(c, lake.water[0], MIRROR));
    let under = [NAMES_DEPTH, 2. * NAMES_DEPTH].map(|at| {
        let [water, mountain, _, far, ..] = lake.under_names(at);
        [water, mountain, far]
    });
    [&land[..], &mirrored, &lake.water, under.as_flattened()].concat()
}

/// The start page's lake in the theme's colours, as an SVG `width` by `height`. White words read on
/// it from `names` down, the height at which the names of the sites begin. `None` for a theme
/// without glass, such as High Contrast, whose start page stays plain.
pub fn lake(t: &Tokens, light: bool, width: f32, height: f32, names: f32) -> Option<String> {
    if t.glass == 0 || width <= 0. || height <= 0. {
        return None;
    }
    let at = ((names / height - SHORE) / (1. - SHORE)).clamp(0.05, 0.9);
    let look = Lake::of(t, light, at);
    let land = look.land(36.);
    let Lake { sky, water, shade: (shade, [first, last]), .. } = look;
    let hex = |c: u32| format!("#{:06x}", c >> 8);
    let shore = height * SHORE;
    let deep = height - shore;
    let scale = (height * 0.5 / LAND.1).min(width / FRAMED).max(width / LAND.0);
    let x = PEAK * (width / LAND.0 - scale);
    let gradient = |id: &str, stops: &[(f32, u32, f32)], from: f32, to: f32| {
        let stops: String = stops.iter().map(|(at, c, o)| format!("<stop offset=\"{at}\" stop-color=\"{}\" stop-opacity=\"{o}\"/>", hex(*c))).collect();
        format!("<linearGradient id=\"{id}\" gradientUnits=\"userSpaceOnUse\" x1=\"0\" y1=\"{from}\" x2=\"0\" y2=\"{to}\">{stops}</linearGradient>")
    };
    let defs = [
        gradient("sky", &[(0., sky[0], 1.), (1., sky[1], 1.)], 0., shore),
        gradient("water", &[(0., water[0], 1.), (1., water[1], 1.)], shore, height),
        gradient("deep", &[(0., water[1], 0.), (DEEP, water[1], 1.)], shore, height),
        gradient("shade", &[(0., shade, 0.), (at, shade, first), (1., shade, last)], shore, height),
    ]
    .concat();
    let lake = |fill: &str| format!("<rect y=\"{shore}\" width=\"{width}\" height=\"{deep}\" fill=\"url(#{fill})\"/>");
    let (above, mirrored) = (shore - LAND.1 * scale, shore + LAND.1 * scale);
    Some(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\"><defs>{defs}</defs>\
         <rect width=\"{width}\" height=\"{height}\" fill=\"url(#sky)\"/><g transform=\"translate({x} {above}) scale({scale})\">{land}</g>{}\
         <g opacity=\"{MIRROR}\" transform=\"translate({x} {mirrored}) scale({scale} -{scale})\">{land}</g>{}\
         {}<rect y=\"{shore}\" width=\"{width}\" height=\"1\" fill=\"#fff\" fill-opacity=\"0.3\"/></svg>",
        lake("water"),
        lake("deep"),
        lake("shade"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{
        BUILT_IN, DANGER_DARK, DANGER_LIGHT, Gradient, RETIRED, SHIELD_RAISED_DARK, SHIELD_RAISED_LIGHT, SUCCESS_LIGHT, Scheme, Source, WARNING_DARK,
        WARNING_LIGHT, parse,
    };

    fn themes() -> impl Iterator<Item = (&'static str, Tokens, bool)> {
        BUILT_IN.iter().chain(&RETIRED).map(|(id, css)| {
            let p = parse(css, Source::BuiltIn).unwrap();
            (*id, p.tokens, p.meta.scheme == Scheme::Light)
        })
    }

    fn reads_everywhere(t: &Tokens, light: bool, at: &str) {
        for matched in [true, false] {
            let f = Floating::of(t, light, matched);
            for glass in [f.bar, f.card] {
                for ink in [f.text, f.muted, f.label] {
                    for on in [0, t.hover] {
                        assert!(lowest(ink, glass, on) >= READABLE, "{at}: {ink:08x} on {glass:08x}");
                    }
                }
                assert!(lowest(f.text, glass, t.control) >= READABLE, "{at}: a button on {glass:08x}");
                assert!(lowest(f.text, glass, f.selected) >= READABLE, "{at}: the marked row on {glass:08x}");
            }
        }
    }

    const BARE: &[u32] = &[];

    fn site(light: bool) -> SiteCard {
        let tint = SITE_GLASS[usize::from(!light)];
        SiteCard { light, connection: Connection::Secure, opaque: tint, tint, blurred: true, less_transparency: false, more_contrast: false, solid: false }
    }

    fn hides(fill: u32) -> u32 {
        (opacity(fill) * 100.).round() as u32
    }

    #[test]
    fn the_site_card_is_glass_that_reads_over_every_page() {
        for (light, connection, hidden) in
            [(true, Connection::Secure, 80), (true, Connection::NotSecure, 91), (false, Connection::Secure, 83), (false, Connection::NotSecure, 83)]
        {
            let card = SiteCard { connection, ..site(light) };
            let own = if light { Tokens::LIGHT } else { Tokens::DARK };
            let plate = over(own.hover, card.opaque);
            let glass = site_card_pane(card, &[(own.muted, &[plate])]);
            assert_eq!((hides(glass), glass >> 8), (hidden, card.tint >> 8), "{light} {connection:?}");
            let not_secure = if light { NOT_SECURE_LIGHT } else { NOT_SECURE_DARK };
            let warns = (connection == Connection::NotSecure).then_some(not_secure);
            let channel = || (0..=255u32).step_by(15);
            for page in channel().flat_map(|r| channel().flat_map(move |g| channel().map(move |b| r << 24 | g << 16 | b << 8 | 0xff))) {
                let ground = over(glass, page);
                for ink in [own.text, own.muted].into_iter().chain(warns) {
                    assert!(contrast(ink, ground) >= READABLE, "{ink:08x} over {page:08x}");
                }
                for tint in [own.hover, own.pressed] {
                    assert!(contrast(own.text, over(tint, ground)) >= READABLE, "text under {tint:08x} over {page:08x}");
                }
            }
        }
    }

    #[test]
    fn the_site_card_stays_opaque_where_glass_may_not_be() {
        for light in [true, false] {
            let card = SiteCard { opaque: if light { 0xeaf0f8ff } else { 0x262e39ff }, ..site(light) };
            for (why, card) in [
                ("not blurred", SiteCard { blurred: false, ..card }),
                ("less transparency", SiteCard { less_transparency: true, ..card }),
                ("more contrast", SiteCard { more_contrast: true, ..card }),
                ("no glass", SiteCard { solid: true, ..card }),
            ] {
                assert_eq!(site_card_pane(card, &[]), card.opaque, "{why}");
            }
            assert_ne!(site_card_pane(card, &[]), card.opaque);
        }
        assert_eq!(site_card_pane(site(true), &[(SUCCESS_LIGHT, BARE)]), SITE_GLASS[0], "this green does not read even on the opaque card");
    }

    #[test]
    fn a_slim_notice_is_the_site_cards_glass_on_a_secure_page_only() {
        for light in [true, false] {
            let own = if light { Tokens::LIGHT } else { Tokens::DARK };
            let notice = SiteCard { opaque: if light { 0xeaf0f8ff } else { 0x262e39ff }, ..site(light) };
            let drawn = [(own.muted, BARE)];
            let glass = slim_notice_pane(notice, &drawn);
            assert!(glass & 0xff < 0xff && glass == site_card_pane(notice, &drawn));
            for connection in [Connection::NotSecure, Connection::Unknown] {
                assert_eq!(slim_notice_pane(SiteCard { connection, ..notice }, &drawn), notice.opaque, "{connection:?}");
            }
            assert_eq!(slim_notice_pane(SiteCard { less_transparency: true, ..notice }, &drawn), notice.opaque);
            assert_eq!(slim_notice_pane(notice, &[(0x808080ff, BARE)]), notice.opaque, "an ink that does not read");
        }
    }

    #[test]
    fn no_theme_loosens_the_site_cards_glass() {
        for light in [true, false] {
            let card = site(light);
            let normal = site_card_pane(card, &[]);
            assert_eq!(site_card_pane(SiteCard { tint: card.tint & !0xff, ..card }, &[]), normal, "a theme's own transparency counts for nothing");
            let grey = SiteCard { tint: 0x808080ff, ..card };
            assert_eq!(site_card_pane(grey, &[]), card.opaque, "a colour nothing reads on");
        }
        for (id, t, light) in themes() {
            let tint = secure_fill(&t, light, |t| t.surface);
            let glass = site_card_pane(SiteCard { tint, opaque: tint, connection: Connection::NotSecure, ..site(light) }, &[]);
            assert!(hides(glass) >= 80, "{id}");
            let own = if light { NOT_SECURE_LIGHT } else { NOT_SECURE_DARK };
            assert!(glass & 0xff == 0xff || reads_on_every_page(own, glass, &[]), "{id}");
        }
    }

    #[test]
    fn a_colour_that_only_reads_over_white_and_black_does_not_pass() {
        let grey = 0x767676ff;
        assert!(lowest(grey, 0, 0) >= READABLE);
        assert!(!reads_on_every_page(grey, 0, &[]), "it vanishes on a page of its own grey");
        assert!(reads_on_every_page(BLACK, WHITE, &[]) && reads_on_every_page(BLACK, 0, &[WHITE]), "an opaque fill hides the page");
        assert!(!reads_on_every_page(BLACK, 0, &[]));
        for light in [true, false] {
            let glass = site_card_pane(SiteCard { connection: Connection::NotSecure, ..site(light) }, &[]);
            let thinner = alpha(glass, opacity(glass) - 0.02);
            let inks = if light { [Tokens::LIGHT.muted, NOT_SECURE_LIGHT] } else { [Tokens::DARK.muted, NOT_SECURE_DARK] };
            assert!(!inks.iter().all(|ink| reads_on_every_page(*ink, thinner, &[])), "it hides no more than it has to");
        }
    }

    #[test]
    fn every_theme_reads_over_any_page() {
        for (id, t, light) in themes() {
            reads_everywhere(&t, light, id);
        }
    }

    #[test]
    fn every_theme_reads_on_the_systems_glass() {
        for (id, t, light) in themes() {
            for matched in [true, false] {
                let f = Floating::of(&t, light, matched);
                for fill in [f.bar, f.card] {
                    let thin = f.over_system_glass(fill, &t, measured(light), light);
                    assert!(thin & 0xff <= fill & 0xff && thin >> 8 == fill >> 8, "{id}");
                    let worst = if light { DIMMEST_ON_LIGHT } else { BRIGHTEST_ON_DARK };
                    for (ink, on) in [(f.text, 0), (f.text, f.selected), (f.text, t.hover), (f.muted, 0), (f.muted, t.hover), (f.label, 0)] {
                        assert!(contrast(ink, over(on, over(thin, worst))) >= READABLE, "{id}: {ink:08x} on {thin:08x}");
                    }
                    let unmeasured = f.over_system_glass(fill, &t, system_glass_over(light, Some((27, 1))), light);
                    for (ink, on) in [(f.text, 0), (f.text, f.selected), (f.text, t.hover), (f.muted, 0), (f.muted, t.hover), (f.label, 0)] {
                        assert!(lowest(ink, unmeasured, on) >= READABLE, "{id}: {ink:08x} on {unmeasured:08x} of another macOS");
                    }
                }
            }
        }
    }

    #[test]
    fn every_strength_and_colour_of_glass_reads_in_every_theme() {
        let colours = || std::iter::once(None).chain(crate::prefs::ACCENTS.iter().step_by(3).map(|(_, c)| Some(*c)));
        for (id, theme, light) in themes() {
            let own = Floating::of(if light { &Tokens::LIGHT } else { &Tokens::DARK }, light, true);
            let base = if light { Tokens::LIGHT } else { Tokens::DARK };
            for (strength, colour) in crate::theme_library::STRENGTHS.into_iter().flat_map(|(s, _)| colours().map(move |c| (s, c))) {
                let t = see_through(&theme, strength);
                let t = colour.map_or(t, |c| tinted(&t, c, light));
                let at = format!("{id} at {strength} in {colour:06x?}");
                reads_everywhere(&t, light, &at);
                let f = Floating::of(&t, light, true);
                let (panes, tints) = ([0xffffff0f, 0xffffff1f], [t.hover, base.hover, base.pressed]);
                for side in [240., 34.] {
                    for pages in [under_sheet(light, Some((27, 0)), side), &ANY_PAGE] {
                        let on = f.on_sheet(at_strength(f.bar, f.bar & !0xff | 0x80.min(f.bar & 0xff), strength), pages, &panes, &tints);
                        for ink in [on.text, on.muted, on.label] {
                            for fill in [0, panes[0], tints[0]] {
                                let least = READABLE.min(contrast(ink, over(fill, on.bar | 0xff)));
                                assert!(lowest_over(pages, ink, on.bar, fill) >= least, "{at}: {ink:08x} on {:08x}", on.bar);
                            }
                        }
                        let inks = [own.text, on.text];
                        let Some(fill) = tab_pane(panes[1], on.bar, pages, &inks, &tints) else { continue };
                        for (ink, tint, page) in
                            inks.into_iter().flat_map(|ink| [0, tints[1], tints[2]].into_iter().flat_map(move |t| pages.iter().map(move |p| (ink, t, *p))))
                        {
                            assert!(contrast(ink, over(tint, over(fill, over(on.bar, page)))) >= READABLE, "{at}: {ink:08x} in the address field");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn quiet_words_read_on_a_sheet_and_stay_softer_than_the_text() {
        for (id, t, light) in themes().filter(|(_, t, _)| t.glass > 0) {
            let f = Floating::of(&t, light, true);
            for side in [240., 82., 34.] {
                let pages = under_sheet(light, Some((27, 0)), side);
                let on = f.on_sheet(alpha(f.bar, if light { 0.25 } else { 0.5 }), pages, &[0xffffff1f], &[t.hover, t.pressed]);
                let quiet = on.quiet(t.muted, pages, t.hover);
                for tint in [0, t.hover] {
                    assert!(lowest_over(pages, quiet, on.bar, tint) >= READABLE, "{id}, {side}: {quiet:08x} on {:08x}", on.bar);
                }
                assert!(
                    lowest_over(pages, quiet, on.bar, 0) < lowest_over(pages, on.text, on.bar, 0) - 0.3,
                    "{id}, {side}: {quiet:08x} is as strong as the text"
                );
            }
        }
    }

    #[test]
    fn a_hint_on_the_lake_keeps_the_themes_muted_ink_and_the_glass_its_look() {
        for (id, t, light) in themes().filter(|(_, t, _)| t.glass > 0) {
            let (f, shore) = (Floating::of(&t, light, true), lake_shore(&t, light));
            let on = f.for_quiet(t.muted, &shore, t.hover);
            for tint in [0, t.hover] {
                assert!(lowest_over(&shore, t.muted, on.bar, tint) >= READABLE, "{id}: {:08x} on {:08x}", t.muted, on.bar);
            }
            assert!(opacity(on.bar) <= opacity(f.bar) + 0.2, "{id}: {:.2} from {:.2}", opacity(on.bar), opacity(f.bar));
        }
    }

    #[test]
    fn the_tab_beside_a_page_has_the_colour_the_address_field_shows_over_it() {
        let (glass, sheet) = (0xffffff60, 0xd8e4f080);
        let pages = under_sheet(true, Some((27, 0)), 240.);
        let tab_beside = |page, pages: &[u32], inks: &[u32], tints: &[u32]| tab_beside(seen_under(page, pages)?, glass, sheet, inks, tints);
        let corners = [WHITE, 0x00ffffff, 0xff00ffff, 0xffff00ff, 0x00ff00ff, 0xff0000ff, 0x0000ffff, BLACK];
        for (page, seen) in corners.into_iter().zip(pages) {
            assert_eq!(tab_beside(page, pages, &[], &[]), Some(over(glass, over(sheet, *seen))), "{page:08x}");
        }
        let share = |colour: u32| colour >> 24;
        let [dark, grey, light] = [BLACK, 0x808080ff, WHITE].map(|page| share(tab_beside(page, pages, &[], &[]).unwrap()));
        assert!(dark < grey && grey < light);
        assert_eq!(tab_beside(WHITE, pages, &[0xf0f0f0ff], &[]), None, "its text would not read");
        assert_eq!(tab_beside(WHITE, pages, &[BLACK], &[0x000000c0]), None, "nor under the pointer");
        assert_eq!(tab_beside(WHITE, &ANY_PAGE, &[BLACK], &[]), None, "nobody measured this glass");
    }

    #[test]
    fn a_page_under_the_glass_lies_between_a_white_and_a_black_one() {
        for pages in [&ANY_PAGE[..], under_sheet(false, Some((27, 0)), 240.), under_sheet(true, Some((27, 0)), 240.)] {
            let (white, black) = (pages[0], pages[pages.len() - 1]);
            assert_eq!([WHITE, BLACK, 0].map(|page| page_under(page, pages)), [white, black, white], "none is a white one");
            let grey = page_under(0x808080ff, pages);
            assert!(luminance(grey) < luminance(white) && luminance(grey) > luminance(black), "{grey:08x}");
        }
    }

    #[test]
    fn the_users_colour_still_shows_on_the_clearest_glass() {
        let far = |a: u32, b: u32| [24, 16, 8].map(|n| (a >> n & 0xff).abs_diff(b >> n & 0xff)).into_iter().max().unwrap();
        let (panes, colour) = ([0xffffff26, 0xffffff4d], 0x8944ab);
        let t = see_through(&Tokens::LIGHT, 100);
        let (plain, own) = (Floating::of(&t, true, true), Floating::of(&tinted(&t, colour, true), true, true));
        let pages = under_sheet(true, Some((27, 0)), 240.);
        let sheet = |f: &Floating| at_strength(f.bar, f.bar & !0xff | 0x40.min(f.bar & 0xff), 100);
        let design = own.bar & !0xff | 0x40.min(own.bar & 0xff);
        let tints = [t.hover, Tokens::LIGHT.hover, Tokens::LIGHT.pressed];
        let coloured = own.on_tinted_sheet(sheet(&own), design, colour, pages, &panes, &tints);
        let without = plain.on_sheet(sheet(&plain), pages, &panes, &tints);
        for page in pages {
            assert!(far(over(coloured.bar, *page), over(without.bar, *page)) >= 5, "{:08x} over {page:08x}", coloured.bar);
        }
        for on in [0, panes[1], tints[0]] {
            assert!(lowest_over(pages, coloured.text, coloured.bar, on) >= READABLE);
        }
        assert_eq!(
            own.on_tinted_sheet(design, design, colour, pages, &panes, &tints),
            own.on_sheet(design, pages, &panes, &tints),
            "nothing is lost at the normal strength"
        );
    }

    #[test]
    fn more_strength_shows_more_and_the_normal_one_is_the_themes_own() {
        for (id, t, light) in themes() {
            assert_eq!(see_through(&t, NORMAL), t, "{id}");
            let bars = [0, 25, NORMAL, 75, 100].map(|s| Floating::of(&see_through(&t, s), light, true).bar & 0xff);
            assert!(if t.glass == 0 { bars == [0xff; 5] } else { bars[0] > bars[2] && bars[0] > bars[4] }, "{id}: {bars:?}");
        }
        let at = |strength| at_strength(0x112233e0, 0x11223380, strength);
        assert_eq!([at(0), at(NORMAL), at(100)], [0x112233e0, 0x11223380, 0x11223320]);
    }

    #[test]
    fn glass_takes_the_users_own_colour_and_a_theme_without_glass_does_not() {
        let blue = 0x0a7aff;
        for (t, light) in [(Tokens::DARK, false), (Tokens::LIGHT, true)] {
            let own = tinted(&t, blue, light);
            assert_ne!((own.sidebar.from, own.surface), (t.sidebar.from, t.surface), "light {light}");
        }
        let (_, plain, light) = themes().find(|(id, ..)| *id == "high-contrast").unwrap();
        assert_eq!(tinted(&plain, blue, light), plain);
    }

    #[test]
    fn the_opaque_pane_hides_the_page_and_a_failing_theme_moves_only_as_far_as_it_must() {
        let pane = |light: bool| if light { 0xffffff4d } else { 0xffffff1f };
        for (id, t, light) in themes() {
            let own = Floating::of(if light { &Tokens::LIGHT } else { &Tokens::DARK }, light, true).bar;
            let sheet = Floating::of(&t, light, true).bar;
            let inks = if light { [NOT_SECURE_LIGHT, DANGER_LIGHT] } else { [NOT_SECURE_DARK, DANGER_DARK] };
            let fill = plain_pane(pane(light), sheet, own, light, &inks, &[]);
            assert!(fill & 0xff == 0xff && inks.iter().all(|ink| contrast(*ink, fill) >= READABLE), "{id}: {fill:08x}");
        }
        let own = Floating::of(&Tokens::DARK, false, true).bar;
        let shown = |sheet| plain_pane(pane(false), sheet, own, false, &[NOT_SECURE_DARK], &[]);
        let (tarns, orange) = (shown(own), shown(0xa06010ff));
        let [red, green, blue] = [24, 16, 8].map(|channel| orange >> channel & 0xff);
        assert!(orange != tarns && orange != over(pane(false), 0xa06010ff) && red > green && green > blue, "{orange:08x} is a darker orange");
        assert!(contrast(NOT_SECURE_DARK, orange) >= READABLE);
    }

    #[test]
    fn the_systems_glass_is_trusted_only_on_the_macos_it_was_measured_on() {
        for light in [true, false] {
            for macos in [None, Some((26, 0)), Some((26, 9)), Some((27, 1)), Some((28, 0))] {
                assert_eq!(system_glass_over(light, macos), ANY_PAGE, "{macos:?}");
            }
            assert_eq!(system_glass_over(light, Some((27, 0))), measured(light));
        }
    }

    #[test]
    fn a_sheet_hides_only_as_much_as_its_text_needs_over_every_page() {
        let (panes, tints) = ([0xffffff0f, 0xffffff1f], [0xb4cdeb10, 0xb4cdeb24]);
        let dark = |side| under_sheet(false, Some((27, 0)), side);
        for (id, t, _) in themes().filter(|(_, t, light)| !light && t.glass > 0) {
            let f = Floating::of(&t, false, true);
            let sheet = alpha(f.bar, 0.5);
            let on = [240., 82., 34.].map(|side| f.on_sheet(sheet, dark(side), &panes, &tints));
            assert!(on.windows(2).all(|two| two[0].bar & 0xff <= two[1].bar & 0xff), "{id}: a small sheet is brighter over a white page");
            for (side, on) in [240., 82., 34.].into_iter().zip(on) {
                assert_eq!((on.bar >> 8, on.text), (sheet >> 8, f.text), "{id}");
                for page in dark(side) {
                    for (ink, pane, tint) in [on.text, on.muted, on.label]
                        .into_iter()
                        .flat_map(|ink| [0, panes[0], panes[1]].into_iter().flat_map(move |pane| [0, tints[0], tints[1]].map(|tint| (ink, pane, tint))))
                    {
                        let ground = over(tint, over(pane, over(on.bar, *page)));
                        assert!(contrast(ink, ground) >= READABLE, "{id}, {side}: {ink:08x} on {ground:08x} over {page:08x}");
                    }
                }
            }
        }
        for light in [true, false] {
            assert_eq!(under_sheet(light, Some((27, 1)), 240.), ANY_PAGE);
        }
        assert_eq!([110., 109., 80., 79.].map(|side| dark(side)[0]), [0x858585ff, 0xaaaaaaff, 0xaaaaaaff, 0xc1c1c1ff]);
    }

    #[test]
    fn a_theme_of_any_two_colours_reads_over_any_page() {
        for a in (0..=0xff).step_by(51) {
            for b in (0..=0xff).step_by(51) {
                for (scheme, light) in [("dark", false), ("light", true)] {
                    let css = format!(
                        "@tarn-theme {{ name: \"x\"; scheme: {scheme}; }} :root {{ --tarn-sidebar: rgb({a}, {b}, 90); --tarn-surface: rgb({b}, {a}, 160); --tarn-backdrop: rgb({b}, 40, {a}); --tarn-glass: 100; }}"
                    );
                    reads_everywhere(&parse(&css, Source::Yours).unwrap().tokens, light, &css);
                }
            }
        }
    }

    #[test]
    fn glass_themes_let_the_page_through() {
        for (id, t, light) in themes().filter(|(_, t, _)| t.glass > 0) {
            let f = Floating::of(&t, light, true);
            assert!(opacity(f.bar) <= 0.8 && opacity(f.card) <= 0.85, "{id}: {:.2} {:.2}", opacity(f.bar), opacity(f.card));
            assert!(opacity(Floating::of(&t, light, false).bar) >= opacity(f.bar), "{id}: thicker over the other kind of page");
        }
    }

    #[test]
    fn high_contrast_has_no_glass_and_no_lake() {
        let (_, t, light) = themes().find(|(id, ..)| *id == "high-contrast").unwrap();
        let f = Floating::of(&t, light, true);
        assert_eq!((f.bar & 0xff, f.card & 0xff, f.text), (0xff, 0xff, t.text));
        assert_eq!(lake(&t, light, 400., 800., 600.), None);
    }

    #[test]
    fn fixed_colours_read_on_every_themes_address() {
        for (id, t, light) in themes() {
            let base = if light { Tokens::LIGHT } else { Tokens::DARK };
            let warnings = if light { [WARNING_LIGHT, DANGER_LIGHT] } else { [WARNING_DARK, DANGER_DARK] };
            let raised = if light { SHIELD_RAISED_LIGHT } else { SHIELD_RAISED_DARK };
            for inks in [vec![base.text, base.muted], vec![base.text, raised], vec![base.text, base.muted, warnings[0], warnings[1]]] {
                for matched in [true, false] {
                    let chip = hiding(secure_fill(&t, light, |t| t.panel_nav), wanted(&t, matched), &inks);
                    for ink in &inks {
                        assert!(lowest(*ink, chip, 0) >= READABLE, "{id}: {ink:08x} on {chip:08x}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_address_on_glass_reads_over_every_colour() {
        let shades = || (0..=0xff).step_by(51);
        let pages: Vec<u32> = shades().flat_map(|r| shades().flat_map(move |g| shades().map(move |b| r << 24 | g << 16 | b << 8 | 0xff))).collect();
        let hostile = [WARNING_DARK, DANGER_LIGHT, WHITE, BLACK, 0x808080ff].into_iter().flat_map(|c| [(c & !0xff | 0x20, false), (c & !0xff | 0x20, true)]);
        let bars = themes().flat_map(|(_, t, light)| [true, false].map(|matched| (Floating::of(&t, light, matched).bar, light)));
        let mut on_glass = 0;
        for (bar, light) in bars.chain(hostile) {
            let Some(fill) = address(bar, light, &[if light { Tokens::LIGHT } else { Tokens::DARK }.text], true, true) else { continue };
            on_glass += 1;
            assert!(fill >> 8 == bar >> 8 && fill & 0xff >= bar & 0xff && fill & 0xff < 0xff);
            let own = if light { Tokens::LIGHT } else { Tokens::DARK };
            for page in &pages {
                for tint in [0, own.hover, own.pressed, own.control] {
                    let ground = over(tint, over(fill, *page));
                    assert!(contrast(own.text, ground) >= READABLE, "{fill:08x} over {page:08x} under {tint:08x}");
                }
            }
            let thin = address_on_system_glass(bar, light, &[own.text], true, true).unwrap();
            assert!(thin >> 8 == bar >> 8 && thin & 0xff <= fill & 0xff);
            for page in measured(light) {
                for tint in [0, own.hover, own.pressed, own.control] {
                    assert!(contrast(own.text, over(tint, over(thin, page))) >= READABLE, "{thin:08x} over the system's {page:08x} under {tint:08x}");
                }
            }
        }
        assert!(on_glass >= themes().filter(|(_, t, _)| t.glass > 0).count(), "{on_glass}");
    }

    #[test]
    fn only_a_secure_page_behind_a_blur_puts_the_address_on_glass() {
        for (light, t) in [(false, Tokens::DARK), (true, Tokens::LIGHT)] {
            let bar = Floating::of(&t, light, true).bar;
            let inks = [t.text];
            assert!(address(bar, light, &inks, true, true).is_some());
            for decide in [address, address_on_system_glass] {
                assert_eq!([(false, true), (true, false), (false, false)].map(|(secure, blurs)| decide(bar, light, &inks, secure, blurs)), [None; 3]);
            }
            assert_eq!(address(bar | 0xff, light, &inks, true, true), None, "a theme without glass");
            assert_eq!(address(0x80808020, light, &[0x808080ff], true, true), None, "a fill on which the ink never reads");
        }
        for (id, t, light) in themes() {
            let (warning, chip) = (if light { WARNING_LIGHT } else { WARNING_DARK }, secure_fill(&t, light, |t| t.panel_nav));
            assert!(contrast(warning, chip) >= READABLE, "{id}: the warning on {chip:08x}");
        }
    }

    #[test]
    fn the_opaque_address_is_filled_like_the_tab_in_front_and_reads() {
        let hostile = [WARNING_DARK, NOT_SECURE_DARK, NOT_SECURE_LIGHT, WHITE, BLACK, 0x808080ff];
        let hostile = hostile.into_iter().flat_map(|c| {
            [(Tokens::DARK, false), (Tokens::LIGHT, true)].map(|(own, light)| {
                let sidebar = Gradient { from: c, to: c, ..own.sidebar };
                (Tokens { sidebar, selected: c, ..own }, light)
            })
        });
        for (t, light) in themes().map(|(_, t, light)| (t, light)).chain(hostile) {
            let own = if light { Tokens::LIGHT } else { Tokens::DARK };
            let ([tab, fill], mark) = (raised(&t, light), if light { NOT_SECURE_LIGHT } else { NOT_SECURE_DARK });
            assert!(fill & 0xff == 0xff && [tab, t.surface, own.surface].contains(&fill), "{tab:08x} {fill:08x}");
            for tint in [0, own.hover, own.pressed] {
                assert!([own.text, mark].iter().all(|ink| contrast(*ink, over(tint, fill)) >= READABLE), "{fill:08x} under {tint:08x}");
            }
        }
        for (id, t, light) in themes() {
            let [tab, field] = raised(&t, light);
            assert_eq!(tab, field, "{id}");
        }
    }

    #[test]
    fn fixed_colours_read_on_every_guarded_card_even_in_a_hostile_theme() {
        let hostile = [WARNING_DARK, DANGER_LIGHT, WHITE, BLACK, 0x808080ff].into_iter().flat_map(|c| {
            [(Tokens::DARK, false), (Tokens::LIGHT, true)]
                .map(|(t, light)| ("hostile", Tokens { surface: c, sidebar: crate::theme::Gradient { from: c, ..t.sidebar }, glass: 100, ..t }, light))
        });
        for (id, t, light) in themes().chain(hostile) {
            let base = if light { Tokens::LIGHT } else { Tokens::DARK };
            let [warning, danger] = if light { [WARNING_LIGHT, DANGER_LIGHT] } else { [WARNING_DARK, DANGER_DARK] };
            let inks = [base.text, base.muted, warning, danger, base.accent_text()];
            for matched in [true, false] {
                let f = Floating::of(&t, light, matched);
                let raised = if light { SHIELD_RAISED_LIGHT } else { SHIELD_RAISED_DARK };
                let chip = (secure_fill(&t, light, |t| t.panel_nav), base.panel_nav, vec![base.text, raised, warning]);
                let cards = [f.bar, f.card, secure_fill(&t, light, |t| t.surface)].map(|fill| (fill, base.surface, inks.to_vec()));
                for (fill, own, inks) in cards.into_iter().chain([chip]) {
                    let card = guarded(fill, own, wanted(&t, matched), &inks, &[base.control, base.hover, base.pressed]);
                    for (ink, on) in inks.into_iter().flat_map(|ink| [0, base.control, base.hover, base.pressed].map(|on| (ink, on))) {
                        let own = contrast(ink, over(on, own | 0xff));
                        assert!(lowest(ink, card, on) >= READABLE.min(own), "{id}: {ink:08x} on {card:08x} under {on:08x}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_address_reads_on_glass_over_a_page_of_any_colour() {
        let hostile = [WARNING_DARK, WHITE, BLACK, 0x808080ff].into_iter().flat_map(|c| {
            [(Tokens::DARK, false), (Tokens::LIGHT, true)]
                .map(|(t, light)| ("hostile", Tokens { sidebar: crate::theme::Gradient { from: c, ..t.sidebar }, glass: 100, ..t }, light))
        });
        for (id, t, light) in themes().chain(hostile) {
            let base = if light { Tokens::LIGHT } else { Tokens::DARK };
            let own = Floating::of(&base, light, true);
            let (words, tints) = ([own.text, own.muted], [base.hover, base.pressed]);
            for thin in [0., 0.12, 0.45, 1.] {
                let sheet = alpha(t.sidebar.from, thin);
                for pane in [0, if light { 0xffffff4d } else { 0xffffff1f }] {
                    for connection in [Connection::NotSecure, Connection::Unknown] {
                        assert_eq!(address_pane(connection, pane, sheet, &ANY_PAGE, &words, &tints), None, "{id}: glass only for a secure page");
                    }
                    let Some(fill) = address_pane(Connection::Secure, pane, sheet, &ANY_PAGE, &words, &tints) else {
                        assert!(!["tarn", "tarn-light"].contains(&id), "Tarn's own themes keep their glass");
                        continue;
                    };
                    for page in (0..=0xff_u32)
                        .step_by(51)
                        .flat_map(|r| (0..=0xff_u32).step_by(51).flat_map(move |g| [0, 0x80, 0xff].map(|b| r << 24 | g << 16 | b << 8 | 0xff)))
                    {
                        for (ink, on) in words.into_iter().flat_map(|ink| [0, tints[0], tints[1]].map(|on| (ink, on))) {
                            let ground = over(on, over(fill, over(sheet, page)));
                            assert!(contrast(ink, ground) >= READABLE, "{id}: {ink:08x} on {ground:08x} over {page:08x}");
                        }
                    }
                }
            }
        }
        assert_eq!(tab_pane(0xffffff4d, 0xffffffff, &ANY_PAGE, &[BLACK], &[]), Some(0xffffff4d), "no more than the design's own fill where that is enough");
        assert_eq!(tab_pane(0, 0x808080ff, &ANY_PAGE, &[0x707070ff], &[]), None);
    }

    #[test]
    fn white_words_read_on_every_themes_banner() {
        for (id, t, _) in themes() {
            for accent in std::iter::once(t.accent).chain(crate::prefs::ACCENTS.map(|(_, c)| c << 8 | 0xff)).chain([WHITE]) {
                assert!(banner(&Tokens { accent, ..t }).iter().all(|c| contrast(WHITE, *c) >= READABLE), "{id}: {accent:08x}");
            }
        }
    }

    #[test]
    fn names_on_the_water_read_in_every_theme() {
        for (id, t, light) in themes() {
            for at in [0.05, 0.2, 0.35, 0.45, 0.6, 0.9] {
                let lake = Lake::of(&t, light, at);
                for below in (0..=100).map(|n| at + (1. - at) * n as f32 / 100.) {
                    assert!(lake.under_names(below).iter().all(|c| contrast(WHITE, *c) >= READABLE), "{id} at {at}, {below}");
                }
                assert!(lake.names_read(at), "{id} at {at}");
            }
        }
    }

    #[test]
    fn the_lake_covers_a_phone_and_a_wide_window() {
        for (w, h) in [(402., 874.), (1280., 800.), (2560., 900.), (700., 1400.)] {
            let svg = lake(&Tokens::DARK, false, w, h, h * 0.77).unwrap();
            let x: f32 = svg.split("translate(").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap();
            let scale: f32 = svg.split("scale(").nth(1).unwrap().split(')').next().unwrap().parse().unwrap();
            assert!(x <= 0. && x + LAND.0 * scale >= w - 0.5, "{w}x{h}: land from {x} at {scale}");
            assert!(!svg.contains("NaN"));
        }
    }

    #[test]
    fn a_tall_page_shows_the_whole_mountain() {
        let summit = 66.;
        for (w, h) in [(402., 874.), (360., 800.), (1280., 800.)] {
            let svg = lake(&Tokens::DARK, false, w, h, h * 0.77).unwrap();
            let number = |after: &str, to: char| -> f32 { svg.split(after).nth(1).unwrap().split(to).next().unwrap().parse().unwrap() };
            let (x, scale) = (number("translate(", ' '), number("scale(", ')'));
            let across = |at: f32| (x + at * scale) / w;
            assert!((across(PEAK) - 0.597).abs() < 0.01, "{w}x{h}: peak at {}", across(PEAK));
            assert!(across(490.) > 0. && across(1010.) < 1., "{w}x{h}: feet at {} and {}", across(490.), across(1010.));
            let peak = SHORE - (LAND.1 - summit) * scale / h;
            assert!((0.15..0.36).contains(&peak), "{w}x{h}: peak at {peak}");
        }
    }
}
