// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Backdrops as files: an `@tarn-backdrop` header and up to four `@tarn-layer <type>` blocks, read
//! with the theme parser's strict tokenizer. Untrusted input, never code; rules and limits:
//! `docs/themes.md`, threat model S29.

use cssparser::{Parser, Token};

use crate::backdrop::{Flow, GradientKind, GridKind, Kind, Layer, MAX_COLORS, MAX_LAYERS, Motion, React, Scene, Shape, SpriteStyle};
use crate::creature::MAX_CREATURE_LAYERS;
use crate::theme::{self, Item, Node, Origin};
use store::{Id, InstalledBackdrop, Store};

pub const MAX_BACKDROP_BYTES: usize = store::MAX_BACKDROP_CSS;
pub const MAX_FRAMES: usize = 32;
pub const MAX_FRAME_COLS: usize = 120;
pub const MAX_FRAME_ROWS: usize = 60;

#[derive(Clone, Debug, PartialEq)]
pub struct Parsed {
    pub name: String,
    pub author: String,
    pub version: String,
    pub scene: Scene,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BackdropError {
    TooLarge,
    NoBackdrop,
    TooManyLayers,
}

impl std::fmt::Display for BackdropError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BackdropError::TooLarge => write!(f, "The backdrop is larger than {} KB.", MAX_BACKDROP_BYTES / 1024),
            BackdropError::NoBackdrop => f.write_str("The file is not a backdrop: it has no @tarn-backdrop block."),
            BackdropError::TooManyLayers => write!(f, "The backdrop has more than {MAX_LAYERS} layers."),
        }
    }
}

/// Parses a backdrop file. Unknown properties and blocks are ignored with a warning, and a value
/// Tarn cannot use keeps the default; a file without `@tarn-backdrop` or with too many layers is
/// refused.
pub fn parse(css: &str) -> Result<Parsed, BackdropError> {
    if css.len() > MAX_BACKDROP_BYTES {
        return Err(BackdropError::TooLarge);
    }
    let mut p = Parser::new(css);
    p.set_nested_block_limit(theme::MAX_DEPTH);
    let mut warnings = Vec::new();
    let nodes = theme::tree(&mut p).unwrap_or_else(|_| {
        warnings.push("The backdrop nests blocks too deeply; it was ignored.".to_owned());
        Vec::new()
    });
    let (mut meta, mut layers, mut blocks) = (None, Vec::new(), 0);
    for item in theme::items(&nodes) {
        let Item::Rule(prelude, body) = item else {
            warnings.push("Text outside a rule was ignored.".to_owned());
            continue;
        };
        match prelude.iter().find(|n| !theme::is_trivia(n)) {
            Some(Node::Tok(Token::AtKeyword(k))) if k.eq_ignore_ascii_case("tarn-backdrop") && words(prelude).len() == 1 => match meta {
                None => meta = Some(read_meta(body, &mut warnings)),
                Some(_) => warnings.push("A second @tarn-backdrop block was ignored.".to_owned()),
            },
            Some(Node::Tok(Token::AtKeyword(k))) if k.eq_ignore_ascii_case("tarn-layer") => {
                blocks += 1;
                layers.extend(layer(prelude, body, &mut warnings));
                keep_creatures(&mut layers, &mut warnings);
            }
            _ => warnings.push("Only @tarn-backdrop and @tarn-layer are read; another rule was ignored.".to_owned()),
        }
    }
    let Some([name, author, version]) = meta else { return Err(BackdropError::NoBackdrop) };
    if blocks > MAX_LAYERS {
        return Err(BackdropError::TooManyLayers);
    }
    warnings.dedup();
    Ok(Parsed { name, author, version, scene: Scene { layers }, warnings })
}

pub(crate) fn words<'a, 'i>(prelude: &'a [Node<'i>]) -> Vec<&'a Node<'i>> {
    prelude.iter().filter(|n| !theme::is_trivia(n)).collect()
}

/// One `@tarn-layer <type> { … }` block, in a backdrop or a theme; `None` when it names no layer type.
pub(crate) fn layer(prelude: &[Node], body: &[Node], warnings: &mut Vec<String>) -> Option<Layer> {
    match words(prelude).as_slice() {
        [_, Node::Tok(Token::Ident(name))] => match Kind::named(name) {
            Some(kind) => Some(read_layer(name, kind, body, warnings)),
            None => {
                warnings.push(format!("@tarn-layer {name}: not a layer type; the layer was ignored."));
                None
            }
        },
        _ => {
            warnings.push("An @tarn-layer block names no layer type; it was ignored.".to_owned());
            None
        }
    }
}

/// Leaves out creature layers after the first `MAX_CREATURE_LAYERS`.
pub(crate) fn keep_creatures(layers: &mut Vec<Layer>, warnings: &mut Vec<String>) {
    let mut seen = 0;
    let before = layers.len();
    layers.retain(|l| {
        seen += usize::from(matches!(l.kind, Kind::Creature(_)));
        !matches!(l.kind, Kind::Creature(_)) || seen <= MAX_CREATURE_LAYERS
    });
    if layers.len() < before {
        warnings.push(format!("Only {MAX_CREATURE_LAYERS} creature layers are drawn; the rest were left out."));
    }
}

/// Keeps `css` as the backdrop `id` (0 for a new one) from `source`. An existing row keeps its
/// install time, and its origin when `origin` is empty.
pub fn save(store: &Store, id: Id, source: &str, css: &str, origin: Origin, now: i64) -> Result<Id, String> {
    let parsed = parse(css).map_err(|e| e.to_string())?;
    let previous = (id != 0).then(|| store.backdrop(id).ok().flatten()).flatten();
    let origin = match &previous {
        Some(p) if origin == Origin::default() => Origin { repo_id: p.repo_id, owner_id: p.owner_id, tag: p.tag.clone(), sha256: p.sha256.clone() },
        _ => origin,
    };
    let row = InstalledBackdrop {
        id,
        source: source.to_owned(),
        repo_id: origin.repo_id,
        owner_id: origin.owner_id,
        tag: origin.tag,
        name: if parsed.name.is_empty() { "Untitled".to_owned() } else { parsed.name },
        author: parsed.author,
        version: parsed.version,
        css: css.to_owned(),
        sha256: origin.sha256,
        installed_at: previous.map_or(now, |p| p.installed_at),
        updated_at: now,
    };
    store.put_backdrop(&row).map_err(|e| e.to_string())
}

fn read_meta(body: &[Node], warnings: &mut Vec<String>) -> [String; 3] {
    let mut meta = [String::new(), String::new(), String::new()];
    for (name, value) in theme::declarations(body).into_iter().flatten() {
        let slot = ["name", "author", "version"].iter().position(|k| *k == name);
        match (slot, theme::text_value(value)) {
            (Some(i), Some(text)) => meta[i] = text,
            _ => warnings.push(format!("@tarn-backdrop: \"{name}\" was ignored.")),
        }
    }
    meta
}

pub(crate) fn quoted<'a>(value: &'a [Node]) -> Option<&'a str> {
    match value {
        [Node::Tok(Token::QuotedString(s))] => Some(s),
        _ => None,
    }
}

fn printable(s: &str) -> bool {
    s.bytes().all(|b| (0x20..0x7f).contains(&b))
}

pub(crate) fn word(value: &[Node]) -> Option<String> {
    match value {
        [Node::Tok(Token::Ident(s))] => Some(s.to_ascii_lowercase()),
        _ => None,
    }
}

pub(crate) fn within(value: &[Node], lo: f32, hi: f32) -> Option<f32> {
    theme::number(value).filter(|v| (lo..=hi).contains(v))
}

pub(crate) fn count(value: &[Node], lo: usize, hi: usize) -> Option<usize> {
    theme::number(value).map(|v| (v.round().max(0.) as usize).clamp(lo, hi))
}

pub(crate) fn numbers(value: &[Node]) -> Option<Vec<f32>> {
    value.iter().filter(|n| !theme::is_trivia(n)).map(|n| theme::number(std::slice::from_ref(n))).collect()
}

fn frame(value: &[Node]) -> Option<Vec<String>> {
    let rows: Option<Vec<String>> = value
        .iter()
        .filter(|n| !theme::is_trivia(n))
        .map(|n| match n {
            Node::Tok(Token::QuotedString(s)) if s.len() <= MAX_FRAME_COLS && printable(s) => Some(s.to_string()),
            _ => None,
        })
        .collect();
    rows.filter(|r| (1..=MAX_FRAME_ROWS).contains(&r.len()))
}

pub(crate) fn pick<T: Copy>(value: &[Node], options: &[(&str, T)]) -> Option<T> {
    let w = word(value)?;
    options.iter().find(|(n, _)| *n == w).map(|(_, v)| *v)
}

/// Reads a property every layer type has; `None` when `prop` is not one.
pub(crate) fn common(layer: &mut Layer, prop: &str, value: &[Node]) -> Option<bool> {
    Some(match prop {
        "opacity" => within(value, 0., 100.).map(|v| layer.opacity = v).is_some(),
        "speed" => within(value, 0., 100.).map(|v| layer.speed = v).is_some(),
        "reach" => within(value, 0., 100.).map(|v| layer.reach = v).is_some(),
        "strength" => within(value, 0., 100.).map(|v| layer.strength = v).is_some(),
        "react" => pick(value, &[("none", React::None), ("avoid", React::Avoid), ("follow", React::Follow), ("scatter", React::Scatter)])
            .map(|r| layer.react = r)
            .is_some(),
        "colors" => {
            let colors: Option<Vec<u32>> = theme::split(value, |t| matches!(t, Token::Comma)).into_iter().map(theme::color).collect();
            colors.filter(|c| (1..=MAX_COLORS).contains(&c.len())).map(|c| layer.colors = c).is_some()
        }
        _ => return None,
    })
}

fn read_layer(name: &str, kind: Kind, body: &[Node], warnings: &mut Vec<String>) -> Layer {
    let mut layer = Layer::new(kind);
    if matches!(layer.kind, Kind::Creature(_)) {
        crate::creature_file::read(&mut layer, body, warnings);
        return layer;
    }
    let mut frames = 0;
    for decl in theme::declarations(body) {
        let Some((prop, value)) = decl else {
            warnings.push(format!("@tarn-layer {name}: a malformed declaration was ignored."));
            continue;
        };
        let common = common(&mut layer, &prop, value);
        let ok = match (prop.as_str(), &mut layer.kind) {
            _ if common.is_some() => common == Some(true),
            ("kind", Kind::Gradient { kind, .. }) => {
                pick(value, &[("linear", GradientKind::Linear), ("radial", GradientKind::Radial), ("conic", GradientKind::Conic)]).map(|k| *kind = k).is_some()
            }
            ("angle", Kind::Gradient { angle, .. }) => within(value, 0., 360.).map(|v| *angle = v).is_some(),
            ("angle", Kind::Particles { angle, .. }) => within(value, 0., 360.).map(|v| *angle = Some(v)).is_some(),
            ("shape", Kind::Particles { shape, .. }) => {
                pick(value, &[("dot", Shape::Dot), ("star", Shape::Star), ("square", Shape::Square), ("line", Shape::Line), ("glyph", Shape::Glyph)])
                    .map(|s| *shape = s)
                    .is_some()
            }
            ("glyph", Kind::Particles { glyph, .. }) => {
                quoted(value).filter(|s| s.len() == 1 && printable(s) && *s != " ").and_then(|s| s.chars().next()).map(|c| *glyph = c).is_some()
            }
            ("count", Kind::Particles { count: n, .. }) => count(value, 1, 400).map(|v| *n = v).is_some(),
            ("size", Kind::Particles { size, .. }) => match numbers(value).as_deref() {
                Some([a]) if (1. ..=32.).contains(a) => {
                    *size = (*a, *a);
                    true
                }
                Some([a, b]) if (1. ..=32.).contains(a) && (*a..=32.).contains(b) => {
                    *size = (*a, *b);
                    true
                }
                _ => false,
            },
            ("motion", Kind::Particles { flow, .. }) => {
                pick(value, &[("fall", Flow::Fall), ("rise", Flow::Rise), ("drift", Flow::Drift), ("twinkle", Flow::Twinkle), ("orbit", Flow::Orbit)])
                    .map(|f| *flow = f)
                    .is_some()
            }
            ("count", Kind::Waves { count: n, .. } | Kind::Blobs { count: n, .. }) => count(value, 1, 8).map(|v| *n = v).is_some(),
            ("amplitude", Kind::Waves { amplitude, .. }) => within(value, 0., 100.).map(|v| *amplitude = v).is_some(),
            ("thickness", Kind::Waves { thickness, .. }) => within(value, 1., 32.).map(|v| *thickness = v).is_some(),
            ("softness", Kind::Blobs { softness, .. }) => within(value, 0., 100.).map(|v| *softness = v).is_some(),
            ("size", Kind::Blobs { size, .. }) => within(value, 0., 100.).map(|v| *size = v).is_some(),
            ("kind", Kind::Grid { kind, .. }) => pick(value, &[("flat", GridKind::Flat), ("perspective", GridKind::Perspective)]).map(|k| *kind = k).is_some(),
            ("spacing", Kind::Grid { spacing, .. }) => within(value, 4., 64.).map(|v| *spacing = v).is_some(),
            ("chars", Kind::Glyphs { chars, .. }) => {
                quoted(value).filter(|s| (2..=16).contains(&s.len()) && printable(s)).map(|s| *chars = s.to_owned()).is_some()
            }
            ("density", Kind::Glyphs { density, .. }) => within(value, 0., 100.).map(|v| *density = v).is_some(),
            ("frame", Kind::Sprite(s)) => {
                frames += 1;
                match frame(value) {
                    Some(rows) if s.frames.len() < MAX_FRAMES => {
                        s.frames.push(rows);
                        true
                    }
                    _ => false,
                }
            }
            ("style", Kind::Sprite(s)) => pick(value, &[("ascii", SpriteStyle::Ascii), ("tiles", SpriteStyle::Tiles)]).map(|v| s.style = v).is_some(),
            ("tile", Kind::Sprite(s)) => within(value, 2., 24.).map(|v| s.tile = v).is_some(),
            ("frame-rate", Kind::Sprite(s)) => within(value, 1., 24.).map(|v| s.frame_rate = v).is_some(),
            ("motion", Kind::Sprite(s)) => pick(
                value,
                &[
                    ("walk", Motion::Walk),
                    ("float", Motion::Float),
                    ("bounce", Motion::Bounce),
                    ("orbit", Motion::Orbit),
                    ("flutter", Motion::Flutter),
                    ("still", Motion::Still),
                ],
            )
            .map(|m| s.motion = m)
            .is_some(),
            ("position", Kind::Sprite(s)) => pick(
                value,
                &[
                    ("center", (0.5, 0.5)),
                    ("top", (0.5, 0.)),
                    ("bottom", (0.5, 1.)),
                    ("left", (0., 0.5)),
                    ("right", (1., 0.5)),
                    ("top-left", (0., 0.)),
                    ("top-right", (1., 0.)),
                    ("bottom-left", (0., 1.)),
                    ("bottom-right", (1., 1.)),
                ],
            )
            .map(|p| s.position = p)
            .is_some(),
            ("count", Kind::Sprite(s)) => count(value, 1, 12).map(|v| s.count = v).is_some(),
            ("depth", Kind::Sprite(s)) => count(value, 1, 3).map(|v| s.depth = v).is_some(),
            ("scale", Kind::Sprite(s)) => within(value, 1., 4.).map(|v| s.scale = v).is_some(),
            _ => {
                warnings.push(format!("@tarn-layer {name}: \"{prop}\" was ignored."));
                continue;
            }
        };
        if !ok {
            warnings.push(format!("@tarn-layer {name}: \"{prop}\" has a value Tarn cannot use; the default was kept."));
        }
    }
    if frames > MAX_FRAMES {
        warnings.push(format!("@tarn-layer {name}: frames after the first {MAX_FRAMES} were left out."));
    }
    if matches!(&layer.kind, Kind::Sprite(s) if s.frames.is_empty()) {
        warnings.push(format!("@tarn-layer {name}: the sprite has no frame and draws nothing."));
    }
    layer
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backdrop::{Input, Rect, Sprite, frame};

    const RAIN: &str = r#"@tarn-backdrop { name: "Night Rain"; author: "You"; version: "1"; }
        @tarn-layer gradient  { kind: radial; colors: #0b1022, #1b2a55; speed: 10; }
        @tarn-layer blobs     { count: 4; colors: #ff4fd8, #4f7bff; softness: 80; speed: 20; react: follow; reach: 40; strength: 30; }
        @tarn-layer particles { shape: line; count: 300; motion: fall; angle: 100; size: 1 3; colors: #8ab4ff80; speed: 70; }
        @tarn-layer sprite {
          style: tiles; tile: 6; motion: flutter; count: 12; depth: 3; frame-rate: 6;
          colors: #8ab4ff; react: avoid; reach: 30; strength: 60;
          frame: "..33..33.." ".3443.3443" "..4442444." "...3.1.3.." "..3...3...";
          frame: "....33...." "...3443..." "..4442444." "...3.1.3.." "..3...3...";
        }"#;

    #[test]
    fn a_valid_file_reads_its_header_and_layers() {
        let p = parse(RAIN).unwrap();
        assert!(p.warnings.is_empty(), "{:?}", p.warnings);
        assert_eq!((p.name.as_str(), p.author.as_str(), p.version.as_str()), ("Night Rain", "You", "1"));
        let l = &p.scene.layers;
        assert_eq!(l.len(), 4);
        assert_eq!(l[0].kind, Kind::Gradient { kind: GradientKind::Radial, angle: 180. });
        assert_eq!((l[0].colors.as_slice(), l[0].speed), (&[0x0b1022ff, 0x1b2a55ff][..], 10.));
        assert_eq!((l[1].react, l[1].reach, l[1].strength), (React::Follow, 40., 30.));
        assert_eq!(l[2].kind, Kind::Particles { shape: Shape::Line, glyph: '*', count: 300, size: (1., 3.), flow: Flow::Fall, angle: Some(100.) });
        assert_eq!(l[2].colors, [0x8ab4ff80], "alpha is kept");
        let Kind::Sprite(s) = &l[3].kind else { panic!() };
        assert_eq!((s.style, s.tile, s.motion, s.count, s.depth, s.frame_rate), (SpriteStyle::Tiles, 6., Motion::Flutter, 12, 3, 6.));
        assert_eq!((s.frames.len(), s.frames[0].len(), s.frames[1][0].as_str()), (2, 5, "....33...."));
        assert!(p.scene.reacts());
        assert!(!frame(&p.scene, (800., 600.), Rect::new(200., 250., 400., 100.), 2., &Input::default()).is_empty());
    }

    #[test]
    fn a_file_that_is_not_a_backdrop_is_refused() {
        assert_eq!(parse("").unwrap_err(), BackdropError::NoBackdrop);
        assert_eq!(parse("@tarn-layer waves { count: 2; }").unwrap_err(), BackdropError::NoBackdrop);
        assert_eq!(parse("@tarn-theme { name: T; }").unwrap_err(), BackdropError::NoBackdrop);
        let five = format!("@tarn-backdrop {{ name: A; }} {}", "@tarn-layer waves { } ".repeat(5));
        assert_eq!(parse(&five).unwrap_err(), BackdropError::TooManyLayers);
        let five = format!("@tarn-backdrop {{ name: A; }} {}@tarn-layer nope {{ }}", "@tarn-layer waves { } ".repeat(4));
        assert_eq!(parse(&five).unwrap_err(), BackdropError::TooManyLayers, "an unknown layer still counts");
        let base = "@tarn-backdrop { name: A; }";
        assert_eq!(parse(&format!("{base}{}", " ".repeat(MAX_BACKDROP_BYTES + 1 - base.len()))).unwrap_err(), BackdropError::TooLarge);
        assert!(parse(&format!("{base}{}", " ".repeat(MAX_BACKDROP_BYTES - base.len()))).is_ok(), "the limit itself is allowed");
        let empty = parse(base).unwrap();
        assert!(empty.scene.layers.is_empty() && empty.warnings.is_empty(), "no layers draws nothing");
        let deep = format!("{base} {}", "(".repeat(64));
        assert!(parse(&deep).is_err(), "too deep is ignored, so no header is left");
    }

    #[test]
    fn values_tarn_cannot_use_keep_the_default_with_a_warning() {
        let css = r#"@tarn-backdrop { name: "A"; script: "x"; }
            @import url(https://example.org/x.css);
            body { color: red }
            stray;
            @tarn-layer stars { count: 3; }
            @tarn-layer particles {
              opacity: 101; speed: -1; colors: url(x.png); react: flee; angle: 400;
              count: 9999; size: 0 3; glyph: "ab"; shape: var(--x); motion: zigzag;
              spacing: 8; color: red; broken
            }
            @tarn-layer glyphs { chars: " .:"; density: 70; }
            @tarn-layer sprite { frame: "ok" "\7"; frame: "x"; tile: 30; scale: 5; depth: 9; count: 0; position: top-left; motion: still; }"#;
        let p = parse(css).unwrap();
        let [particles, glyphs, sprite] = p.scene.layers.as_slice() else { panic!("{:?}", p.scene) };
        assert_eq!((particles.opacity, particles.speed, particles.react, particles.colors.len()), (100., 50., React::None, 0));
        let kept = Kind::Particles { shape: Shape::Dot, glyph: '*', count: 400, size: (1., 3.), flow: Flow::Drift, angle: None };
        assert_eq!(particles.kind, kept, "counts are clamped, everything else kept");
        assert_eq!(glyphs.kind, Kind::Glyphs { chars: " .:".to_owned(), density: 70. }, "the leading space is kept");
        let Kind::Sprite(s) = &sprite.kind else { panic!() };
        assert_eq!(s, &Sprite { frames: vec![vec!["x".to_owned()]], depth: 3, count: 1, position: (0., 0.), motion: Motion::Still, ..Sprite::default() });
        for expected in [
            "\"script\" was ignored",
            "another rule was ignored",
            "Text outside a rule",
            "stars: not a layer type",
            "\"opacity\" has a value",
            "\"speed\" has a value",
            "\"colors\" has a value",
            "\"react\" has a value",
            "\"angle\" has a value",
            "\"size\" has a value",
            "\"glyph\" has a value",
            "\"shape\" has a value",
            "\"motion\" has a value",
            "particles: \"spacing\" was ignored",
            "\"color\" was ignored",
            "malformed declaration",
            "\"frame\" has a value",
            "\"tile\" has a value",
            "\"scale\" has a value",
        ] {
            assert!(p.warnings.iter().any(|w| w.contains(expected)), "{expected}: {:?}", p.warnings);
        }
    }

    #[test]
    fn frames_and_colours_are_bounded() {
        let unnamed = parse("@tarn-backdrop { name: A; } @tarn-layer { count: 3; }").unwrap();
        assert!(unnamed.scene.layers.is_empty() && unnamed.warnings.iter().any(|w| w.contains("names no layer type")));
        let wide = format!("@tarn-backdrop {{ name: A; }} @tarn-layer sprite {{ frame: \"{}\"; }}", "1".repeat(MAX_FRAME_COLS + 1));
        assert!(matches!(&parse(&wide).unwrap().scene.layers[0].kind, Kind::Sprite(s) if s.frames.is_empty()));
        let tall = format!("@tarn-backdrop {{ name: A; }} @tarn-layer sprite {{ frame: {}; }}", "\"1\" ".repeat(MAX_FRAME_ROWS + 1));
        assert!(parse(&tall).unwrap().warnings.iter().any(|w| w.contains("no frame")));
        let many = format!("@tarn-backdrop {{ name: A; }} @tarn-layer sprite {{ {} }}", "frame: \"1\"; ".repeat(MAX_FRAMES + 3));
        let p = parse(&many).unwrap();
        assert!(matches!(&p.scene.layers[0].kind, Kind::Sprite(s) if s.frames.len() == MAX_FRAMES));
        assert!(p.warnings.iter().any(|w| w.contains("frames after the first")));
        let colours = parse("@tarn-backdrop { name: A; } @tarn-layer waves { colors: red, #fff, #000, blue, green; }").unwrap();
        assert!(colours.scene.layers[0].colors.is_empty());
        let header = parse(&format!("@tarn-backdrop {{ name: \"a\u{202e}b\u{7}c\"; author: \"{}\"; }}", "y".repeat(200))).unwrap();
        assert_eq!((header.name.as_str(), header.author.chars().count()), ("abc", 64));
    }

    #[test]
    fn a_theme_can_carry_a_backdrop() {
        let css = "@tarn-theme { name: T; } :root { --tarn-accent: #ff0000; } @tarn-layer waves { count: 2; } @tarn-layer blobs { }";
        let theme = theme::parse(css, theme::Source::Yours).unwrap();
        let scene = theme.backdrop.unwrap();
        assert_eq!(scene.layers.len(), 2);
        assert_eq!(scene.layers[0].kind, Kind::Waves { count: 2, amplitude: 50., thickness: 2. });
        assert!(theme.warnings.is_empty(), "{:?}", theme.warnings);
        let layers = |css: &str| theme::parse(css, theme::Source::Yours).unwrap();
        assert_eq!(layers("@tarn-theme { name: T; } :root { }").backdrop, None);
        let six = layers(&format!("@tarn-theme {{ name: T; }} {}", "@tarn-layer waves { } ".repeat(6)));
        assert_eq!(six.backdrop.unwrap().layers.len(), MAX_LAYERS);
        assert!(six.warnings.iter().any(|w| w.contains("more than 4 layers")), "{:?}", six.warnings);
        let odd = layers("@tarn-theme { name: T; } @tarn-layer waves { react: bounce; } @tarn-layer nope { }");
        assert_eq!(odd.backdrop.unwrap().layers.len(), 1);
        for expected in ["\"react\" has a value Tarn cannot use", "nope: not a layer type"] {
            assert!(odd.warnings.iter().any(|w| w.contains(expected)), "{expected}: {:?}", odd.warnings);
        }
    }
}
