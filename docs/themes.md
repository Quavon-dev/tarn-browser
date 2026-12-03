# Themes

A theme restyles the browser chrome and, if you want, the pages you visit. It is one CSS file:
`:root` custom properties set the shell's tokens and `@tarn-site` blocks style web pages. A theme
cannot run code, reach the network, or hide or fake security UI (origin chip, "Not Secure",
Shield, prompts and warnings use a fixed palette no token reaches). Parsing and all rules live in
`browser_core::theme`; the shells only apply the result.

Tarn, Tarn Light and High Contrast are built in, because safe mode, the fallback for a theme that
cannot be used and accessibility must work offline; every other theme of Tarn's is in the official
catalog, `Quavon-dev/tarn-themes`, listed at themes.tarnbrowser.com. Its Install in Tarn button
opens a confirmation in Settings › Appearance built from Tarn's own signed catalog copy, as the
extension store's does (`docs/shared-core.md` §1); Settings › Appearance links the site and checks
installed official themes for updates when asked. A pick of a theme that moved
there (Graphite, Ember) becomes its official copy, installed from the file compiled into Tarn
(`theme::RETIRED`), which is byte for byte the catalog's, so catalog updates and withdrawals reach it.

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

Tokens (defaults are Tarn's dark theme; a missing or invalid one keeps its default):

| Token | Value |
|---|---|
| `--tarn-backdrop`, `--tarn-sidebar` | colour or `linear-gradient(<angle>deg, <colour>, <colour>)` |
| `--tarn-sidebar-edge`, `--tarn-space-label`, `--tarn-surface`, `--tarn-surface-edge`, `--tarn-page`, `--tarn-panel`, `--tarn-panel-nav`, `--tarn-panel-row`, `--tarn-separator`, `--tarn-control`, `--tarn-raised`, `--tarn-group`, `--tarn-hover`, `--tarn-pressed`, `--tarn-hairline`, `--tarn-text`, `--tarn-muted`, `--tarn-faint`, `--tarn-accent`, `--tarn-fog-1`, `--tarn-fog-2`, `--tarn-fog-3`, `--tarn-fog-4` | `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()`, `hsl()`, `hsla()` (numbers only), a CSS colour name or `transparent` |
| `--tarn-radius-small`, `--tarn-radius-row`, `--tarn-radius-group`, `--tarn-radius-tile`, `--tarn-radius-panel`, `--tarn-radius-card` | `0` to `24px` |
| `--tarn-shadow` | `0` to `1.5` |
| `--tarn-fog` | `on`, `still` or `off` |
| `--tarn-search-effect` | `none`, `glow`, `flames`, `aurora` or `sparkle`: drawn around the search field on the start page and in the command bar (one still frame with Reduce Motion); Settings › Appearance › Search Bar Effect overrides it |
| `--tarn-search-color` | a colour for the effect (its alpha is ignored); unset means the accent |
| `--tarn-effect`, `--tarn-effect-colors`, `--tarn-effect-intensity`, `--tarn-effect-speed` | the effect a theme carries, as in an effect file (below); `--tarn-effect` names the same four kinds as `--tarn-search-effect` and wins over it |
| `--tarn-font` | an installed font family |

No theme token makes the window see-through. The Glass design (Settings › Appearance › Window)
does that for any theme, in `browser_core::theme::glass`, holding transparency back until every
text colour stays readable over a white and a black desktop.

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

- **Contrast:** text, muted text, the space name and placeholders are moved until they are
  readable on every background they sit on; if no colour works, text and backgrounds return to the
  defaults. Settings lists what was adjusted.
- **Safe mode:** hold Shift while Tarn opens its first window to use the built-in theme without
  website styles for that run.
- **Bad stored theme:** a theme that no longer parses falls back to the built-in theme of the same
  scheme and shows a notice; the stored theme is kept.
- **Withdrawn themes:** a theme on the revocation list is switched to the default and cannot be
  selected again.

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
