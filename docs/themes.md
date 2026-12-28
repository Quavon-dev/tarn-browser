# Themes

A theme restyles the browser chrome and, if you want, the pages you visit. It is one CSS file:
`:root` custom properties set the shell's tokens and `@tarn-site` blocks style web pages. A theme
cannot run code, reach the network, or hide or fake security UI (origin chip, "Not Secure",
Shield, prompts and warnings use a fixed palette no token reaches). Parsing and all rules live in
`browser_core::theme`; the shells only apply the result.

Tarn, Tarn Light, High Contrast, Lake and Lake Light are built in, because safe mode, the fallback
for a theme that cannot be used and accessibility must work offline, and Lake keeps the blue look
Tarn had before Slate; every other theme of Tarn's is in the official catalog,
`Quavon-dev/tarn-themes`, listed at themes.tarnbrowser.com. Its Install in Tarn button opens a
confirmation in Settings › Appearance built from Tarn's own signed catalog copy, as the extension
store's does (`docs/shared-core.md` §1); Settings › Appearance links the site and checks installed
official themes for updates when asked. A pick of a theme that moved there (Graphite, Ember) becomes
its official copy, installed from the file compiled into Tarn (`theme::RETIRED`), which is byte for
byte the catalog's, so catalog updates and withdrawals reach it.

Sources: built-in themes, the official catalog (signed index), a GitHub release asset named
`theme.css`, a local file, the colour editor, your own CSS in Settings › Appearance, or the colour
step of setup, which writes one theme named Your Colours from one or two colours (rewritten in
place each time, never a second copy). Themes from
GitHub or a file are marked Unverified. Every installed theme is checked against a revocation list
shipped with the filter bundle.

## Authoring reference

A theme is one UTF-8 `.css` file of at most 256 KiB (hosts may be quoted, and must be when a label
starts with a digit, as in `"www.163.com"`; public suffixes such as `*.com` are refused):

```css
@tarn-theme { name: "Glacier"; author: "You"; version: "1.0"; scheme: dark; }
:root { --tarn-accent: #1f75b0; }
@tarn-site github.com, *.example.org { body { font-family: "Inter"; } }
```

Tokens (defaults are Tarn's dark theme; a missing or invalid one keeps its default, except that a
theme with its own backdrop, sidebar, surface or accent takes the page, panel and fog colours it
leaves out from those):

| Token | Value |
|---|---|
| `--tarn-backdrop`, `--tarn-sidebar` | colour or `linear-gradient(<angle>deg, <colour>, <colour>)` |
| `--tarn-sidebar-edge`, `--tarn-space-label`, `--tarn-surface`, `--tarn-surface-edge`, `--tarn-page`, `--tarn-panel`, `--tarn-panel-nav`, `--tarn-panel-row`, `--tarn-separator`, `--tarn-control`, `--tarn-raised`, `--tarn-group`, `--tarn-hover`, `--tarn-pressed`, `--tarn-hairline`, `--tarn-selected`, `--tarn-lit`, `--tarn-well`, `--tarn-well-edge`, `--tarn-ring`, `--tarn-text`, `--tarn-muted`, `--tarn-faint`, `--tarn-accent`, `--tarn-fog-1`, `--tarn-fog-2`, `--tarn-fog-3`, `--tarn-fog-4` | `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()`, `hsl()`, `hsla()` (numbers only), a CSS colour name or `transparent` |
| `--tarn-on-accent` | the colour of text and glyphs on the accent, such as a primary button's label or a check mark; unset means white, or dark text on a pale accent. A colour under 3:1 on the accent is replaced the same way. A switch's knob stays white |
| `--tarn-accent-hover`, `--tarn-accent-pressed` | the accent's fill on a primary button under the pointer and while pressed; unset means the accent a shade lighter and a shade darker, or the other way where the label would drop under 3:1. A colour that drops the label under 3:1 is replaced the same way, and an accent picked in Settings › Appearance takes its own shades (a theme's `--tarn-on-accent` stays while it keeps 3:1). With the Glass style on, it takes a light and a dark veil instead, so the glass still shows |
| `--tarn-radius-small`, `--tarn-radius-row`, `--tarn-radius-group`, `--tarn-radius-tile`, `--tarn-radius-panel`, `--tarn-radius-card` | `0` to `24px` |
| `--tarn-radius-control` | `pill` (the default) or `0` to `24px`: buttons, segmented controls, tabs in a bar and toasts |
| `--tarn-shadow` | `0` to `1.5` |
| `--tarn-glass` | `0` (solid) to `100`, default `80`: how much of a page shows through the chrome that floats over it (*Glass over a page*, below) |
| `--tarn-fog` | `on`, `still` or `off` |
| `--tarn-search-effect` | `none`, `glow`, `flames`, `aurora` or `sparkle`: drawn around the search field on the start page and in the command bar (one still frame with Reduce Motion); Settings › Appearance › Search Bar Effect overrides it |
| `--tarn-search-color` | a colour for the effect (its alpha is ignored); unset means the accent |
| `--tarn-effect`, `--tarn-effect-colors`, `--tarn-effect-intensity`, `--tarn-effect-speed` | the effect a theme carries, as in an effect file (below); `--tarn-effect` names the same four kinds as `--tarn-search-effect` and wins over it |
| `--tarn-font` | an installed font family |

A theme that sets `--tarn-accent` but not `--tarn-selected` marks selected rows, segments and tabs
in its accent at 32 % opacity, and the accent picked in Settings › Appearance replaces it there.
The selection fill is held to 40 % opacity so it never hides the text of what it marks.

No theme token makes the window see-through. The Glass design's See-through window switch (Settings › Appearance, under Window on
desktop; off until the user turns it on) does that for any theme, in `browser_core::theme::glass`, holding transparency back until every
text colour stays readable over a white and a black desktop.

The Glass design also puts glass under controls with `ui::glass`, from the same setting
(`browser_core::theme_library::glass_on`): Tarn's drawn glass (`browser_core::theme::drawn_glass`),
or on macOS 26 and later the system's Liquid Glass. The glass is a native view below GPUI's layer, so it shows
only where nothing GPUI draws covers it: while it is on, the fills under controls (the window's
backdrop, the sidebar, cards, the settings window) are drawn as native layers too, with their alpha
raised to what GPUI's summed alpha would show, and the theme's colours tint the glass. The system's
glass ignores clipping and transparency, so glass partly scrolled out of view shrinks to the part
that shows, glass that fades with the GPUI content above it is drawn as its plain fill while it
fades, and glass stacks above every platform fill, so a fill overlapping a control from another panel (the sidebar sliding over the
page) does not hide that control's glass.

`--tarn-danger`, `--tarn-warning` and `--tarn-success` are fixed for security and ignored.
Website styles: `@media`, `@supports` and `@keyframes` (not in `*`); selectors with `:not`, `:is`,
`:where`, `:has` (not nested, own and official themes only), `:nth-*`, `:lang`, `:dir`; values
without `url()` or any function that loads or reads something; text `color` a hex, numeric
`rgb`/`hsl` or CSS colour name at least 60 % opaque, or `currentcolor` and the CSS-wide keywords
(no system colours). Themes installed from GitHub or a file may only set colours and
fonts on sites (`color`, `background-color`, the `border-*-color` properties, `outline-color`,
`accent-color`, `caret-color`, `text-decoration-color`, `column-rule-color`, `font-family`,
`scrollbar-color`), and so may `@tarn-site *` in every theme. To publish on
GitHub, attach the file as `theme.css` to each release.

## Space themes

A space may show one of the installed themes instead of the one chosen in Settings (Edit Space ›
Theme); new spaces and private spaces show the chosen one ("Default"). A space's theme shows in
light and dark appearance alike, so Match system only chooses for spaces on Default. Website styles
(`@tarn-site`) stay those of the theme chosen in Settings, since a profile's pages share one style
script. A space whose theme is removed, withdrawn, unreadable or not on this
device shows the chosen theme again; removing the theme also resets the space to Default. Safe mode
shows the built-in theme in every space.

The theme's tokens are shared by every window of the app, so with several windows the look follows
the space of the window brought to the front or switched last; the other windows show it too until
one of them comes to the front. The look changes at once when the space switches; only the space
colour's wash slides.

## Where website styles apply

- Only the top frame of `http`/`https` pages with a host; never `about:`, `data:`, `file:`,
  internal pages or under Lockdown. Hosts are names; IP addresses and public suffixes are refused.
- Order in the injected sheet: the theme's `*` block, the theme's host blocks, dark mode, then
  your own per-site CSS, which always wins.
- Per profile, "Theme styles on websites" is on for ordinary profiles and off in private spaces
  and burner tabs.
- A theme's website styles total at most 64 KiB (`store::MAX_SITE_CSS`), on top of your own CSS
  for a site. The CSS is tokenized and re-serialised from the accepted tokens, so the engine parses
  exactly what was checked.

## Safety nets

- **Contrast:** text, muted text, placeholders (`--tarn-faint`, also the shortcuts and details in
  menus and pop-ups) and the space name are moved, lighter or darker and up to opaque, until they
  reach 4.5:1 (the space name 3:1) on every background they sit on, also under the selected, hover
  and pressed fills of the sidebar, the backdrop, pop-ups and menus (`--tarn-surface`) and
  settings rows (a row on its panel). If no colour works, text, backgrounds and those fills return
  to the defaults. Settings lists what was adjusted. When you pick an accent, a selection fill
  taken from the theme's accent follows it only while every text colour can stay readable on it;
  otherwise the theme's own fill stays.
- **Safe mode:** hold Shift while Tarn opens its first window to use the built-in theme without
  website styles for that run.
- **Bad stored theme:** a theme that no longer parses falls back to the built-in theme of the same
  scheme and shows a notice; the stored theme is kept.
- **Withdrawn themes:** a theme on the revocation list is switched to the default and cannot be
  selected again.

## Glass over a page

Where the chrome floats over the page on the system's Liquid Glass (on iPhone, and on macOS 26 over
a WebKit page), its colours come from the theme through `browser_core::floating::Floating`, so a
theme needs no tokens of its own for it. `--tarn-glass` is only a wish: the fill is made denser until the text on it keeps 4.5:1 over a
white and over a black page, and `0` draws it solid with the theme's outline, as High Contrast does.
On macOS 26 the system's regular glass evens out the page first, so the fill there is thinner and
keeps 4.5:1 over the lightest and darkest that glass becomes.
The new Mac app reckons with that glass over eight extreme page colours and with the size of the
sheet, as a small dark one lets more of a bright page through (`floating::under_sheet`).
Text, icons and warnings on it keep Tarn's fixed colours (`docs/threat-model.md` S29).

Those values hold only for the macOS versions in `MEASURED_ON`. On any other version the page counts
as it is, so the glass is denser until someone measures it, which takes about a minute:

1. On a Mac with that version, without "Reduce transparency", run `swift scripts/measure-glass.swift`
   in a terminal that may record the screen. It opens small windows of its own behind the others and
   prints a table.
2. Where a value lets text read worse than the tables in `crates/browser-core/src/floating.rs` say,
   brighter under a dark sheet or darker under a light one, take it over there. Then add the version
   to `MEASURED_ON`.
3. Run `cargo test -p browser-core floating` and the `themes` tests in `desktop/`: they fail where
   text no longer keeps 4.5:1.

Two themes of one source named "X" and "X Light" are one choice in the theme picker, which then
follows the system's appearance; over a page the chrome follows the page's own light or dark.

## Search bar effects

An effect is one UTF-8 `.css` file of at most 16 KiB, never code: it picks one of the effects drawn
into Tarn and sets its colours, strength and speed.

```css
@tarn-effect { name: "Northern Lights"; author: "You"; version: "1"; }
:root {
  --tarn-effect: aurora;
  --tarn-effect-colors: #3ddc97, #4c6fff;
  --tarn-effect-intensity: 70;
  --tarn-effect-speed: 40;
}
```

`--tarn-effect` is `glow`, `flames`, `aurora` or `sparkle` and a file without a usable one is refused.
`--tarn-effect-colors` takes one to three colours (alpha ignored) that the particles use in turn;
without it the effect takes the theme's effect colour, or the accent. `--tarn-effect-intensity` (0 to
100, default 100) scales how strongly it shows and `--tarn-effect-speed` (0 to 100, default 50) how
fast it moves. Anything else is ignored. Parsing lives in `browser_core::effect_file`, drawing in
`browser_core::effects`, the same on every client.

Settings › Appearance › Search Bar Effect chooses the theme's effect (the default), none, or an
installed effect; the command palette's Next Search Bar Effect goes through them in turn. Official
effects come from the same signed catalog as official themes (`effects` beside `themes`, installed
from themes.tarnbrowser.com or updated with Check for Updates); an effect from a file is Unverified.
Glow, Flames, Aurora and Sparkle are official effects with the catalog ids `glow`, `flames`,
`aurora` and `sparkle`; a pick of one made before effects could be installed becomes its official
copy, installed from the file compiled into Tarn (`effects::RETIRED`), which is byte for byte the
catalog's, so catalog updates and withdrawals reach it as long as those ids stay. A withdrawn effect is no longer drawn and the theme's shows instead, with a
notice; Reduce Motion draws every effect as one still frame.

## Backdrops

The start page draws the theme's own backdrop (the ASCII lake in Tarn's own themes) until the user chooses another: an installed one, none,
or a mountain lake in the theme's colours (`browser_core::floating::lake`) with the Glass style on an
iPhone, macOS 26 or Windows; a theme with `--tarn-glass: 0` keeps its own backdrop instead of the lake.
A client that draws the lake says so with `theme_library::set_lake`; the others do not offer it.
In the Rune desktop app the library's pages without a ground of their own lie on the same backdrop, as
much of it as their words can be read on (`browser_core::pages::behind_words`).

A backdrop is what the start page draws behind its card, where the ASCII fog has always been, and
never behind web content, settings or security UI. It is one UTF-8 `.css` file of at most 256 KiB,
never code: no images, no `url()`, no `var()`, nothing fetched. Tarn's own renderer draws it from up
to four declared layers.

```css
@tarn-backdrop { name: "Night Rain"; author: "You"; version: "1"; }
@tarn-layer gradient  { kind: radial; colors: #0b1022, #1b2a55; speed: 10; }
@tarn-layer particles { shape: line; count: 300; motion: fall; angle: 100; size: 1 3; colors: #8ab4ff80; react: avoid; }
```

A file needs exactly one `@tarn-backdrop` block (name, author and version, cleaned like a theme's)
and at most four `@tarn-layer <type>` blocks, drawn in order, the first at the back; a file without
the block or with more layers is refused, and one with no layers draws nothing. Every layer takes
`opacity` (0 to 100, default 100), `speed` (0 to 100, 50 is normal, 0 holds still), `colors` (one to
four colours, alpha allowed; without them the theme's fog colours) and the pointer properties below.

| Layer | Its own properties |
|---|---|
| `gradient` | `kind: linear \| radial \| conic`, `angle` 0–360 |
| `particles` | `shape: dot \| star \| square \| line \| glyph`, `glyph: "x"` (one printable ASCII character), `count` 1–400, `size: <min> <max>` 1–32 px, `motion: fall \| rise \| drift \| twinkle \| orbit`, `angle` 0–360 |
| `waves` | `count` 1–8, `amplitude` 0–100, `thickness` 1–32 |
| `blobs` | `count` 1–8, `softness` 0–100, `size` 0–100 |
| `grid` | `kind: flat \| perspective`, `spacing` 4–64 px |
| `glyphs` | the fog's cloud field: `chars` (2 to 16 printable ASCII characters, dark to bright), `density` 0–100 |
| `sprite` | `frame: "<row>" "<row>" …;` once per frame (1 to 32 frames, each at most 120 columns × 60 rows of printable ASCII), `style: ascii \| tiles`, `tile` 2–24 px, `frame-rate` 1–24, `motion: walk \| float \| bounce \| orbit \| flutter \| still`, `position` (`center`, `top`, `bottom`, `left`, `right`, `top-left`, `top-right`, `bottom-left`, `bottom-right`; for `still`), `count` 1–12, `depth` 1–3, `scale` 1–4 |

In the `tiles` style the digits `1` to `4` are tile shades, `.` and space are empty and any other
character is drawn on a faint tile; the `ascii` style draws the characters as text. Counts outside
their range are clamped; any other value Tarn cannot use, an unknown property or an unknown layer
type is ignored with a warning and keeps the default.

`react: avoid | follow | scatter` (default `none`) makes a layer move away from or towards the
pointer, or scatter from the latest click or tap for about a second and a half; `reach` is the radius
as a percentage of the shorter side and `strength` how far things move (both 0 to 100). The pointer
is read only while it is over the start page, kept in memory for the next frame and never stored
or sent. Reduce Motion draws one still frame without reactions, and the backdrop stops animating
while the window is inactive or idle, as the fog does.

Where the start page floats its search field and sites over the backdrop (iPhone, macOS 26 and Windows with the Glass
style), glass whose fill keeps its text readable lies between them, site names take the ink that reads best on the
backdrop's gradients, and the chrome turns to a theme as dark or light as an installed backdrop. Elsewhere, whatever a
backdrop file draws, what overlaps the start card is dimmed and a scrim, which fades out at its edge, is drawn
behind the card, so the card stays readable (today's fog thins around the card by itself and is left as it is). Every
client draws today's fog at half strength and any other backdrop in full; a frame has at most 6 000 primitives, the
deepest dropped first.
Parsing lives in `browser_core::backdrop_file`, drawing in `browser_core::backdrop`, the same on
every client.

A theme carries a backdrop with the same `@tarn-layer` blocks in its file. Settings › Appearance ›
Backdrop chooses the theme's (the default), none, or an installed backdrop; the command palette's
Next Backdrop goes through them in turn. The theme's backdrop is its own layers, or today's fog drawn
from its `--tarn-fog` tokens when it has none; the built-in Tarn and Tarn Light themes carry a peak
mirrored in a tarn, drawn as three still `sprite` layers and a fourth whose frames move ripples on
the water.
Official backdrops come from the same signed catalog as official themes (`backdrops` beside
`themes` and `effects`, each pinned by size, sha256, layer count and whether it reacts, installed
from themes.tarnbrowser.com or updated with Check for Updates); a backdrop from a file is
Unverified. A withdrawn backdrop is no longer drawn and the theme's shows instead, with a notice.

### Creatures

A `creature` layer describes animals that Tarn simulates and draws: a flock that crosses the start
page, each animal built from parts, painted on the cell grid and animated by formulas. At most two of
a backdrop's four layers are creatures.

```css
@tarn-layer creature {
  density: 1; cruise: 90; react: avoid;
  phase-rate: "tau * 2.6";
  --open: "0.5 + 0.5 * cos(phase)";
  @mode flap  { duration: "rand(1, 3)"; next: glide; }
  @mode glide { duration: "rand(0.5, 1.5)"; next: flap; }
  @part fan wing { from: -0.3; to: 1; reach: 0.56; squash: "max(0.08, open)"; ink: shimmer #3287ff; }
  @part ellipse body { size: 0.1 0.34; ink: body #1e1e2a; }
}
```

- **Values.** A number may also be a formula in double quotes. Names (`--name`, modes, parts) are
  `[a-z][a-z0-9_]{0,23}`, unique in the layer and never a built-in name.
- **Parts** (1 to 24, at most 16 that fill an area) are fans, ellipses, profiles, chains, polygons,
  lines, strands, dots, spots and sheds. Paint zones choose an ink per sample; strokes draw glyphs
  along the shape's angle.
- **Modes** (0 to 4) are a small state machine, such as flap and glide or sit and leap, with
  durations and weighted next modes; a formula reads a mode by its name (1 while in it).
- **The flock** has a course, wander, glides, depth that sets size, speed and fade, re-entry at the
  edges, schooling and a startle radius. It runs in fixed, seeded steps of 1/60 s in the core, so
  the same input gives the same frames, and starts over when the backdrop changes; a resize keeps
  it.
- **Reactions.** `react` works as for other layers. In a layer with a `react`, a click or tap startles the flock
  (`click: startle`, the default, with `startle` and `startle-time`); `click: food` draws the flock to it, with or
  without a `react`. A layer with neither takes no pointer or clicks.

Formulas are maths only (the `AGENTS.md` exception "Formulas in backdrops"): numbers, `+ - * / % ^`,
comparisons, `and`, `or`, `not`, a fixed set of functions (`sin`, `cos`, `atan2`, `min`, `max`,
`clamp`, `mix`, `smoothstep`, `step`, `if`, `pick`, `hash`, `noise`, `spots` and a few more; `rand`
only where a mode starts) and read-only variables such as `t`, `id`, `depth`, `heading`, `phase`,
`mt`, `alarm`, and inside a part the sample's own coordinates `u`, `v`. There are no loops,
assignments, user functions or strings, and a named value reads only values declared above it.
Each formula is at most 256 bytes and 64 nodes, a creature at most 4 096 nodes; a formula over a
limit is refused and its property keeps its default. Evaluation is counted per frame and per step:
when the count runs out, that frame stops drawing and that step leaves the creatures it cannot pay
for where they were, never the shell. A result that is not a finite number becomes 0, and every value is clamped to its property's range. Formulas never reach theme
tokens, page CSS or security UI.

Parsing lives in `browser_core::creature_file` and `browser_core::formula`, the simulation in
`browser_core::creature_flock` and painting in `browser_core::creature_paint`. The complete list of
properties and their ranges is in `creature_file.rs`; the official creature backdrops are worked
examples.
