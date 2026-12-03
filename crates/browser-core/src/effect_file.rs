// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Search bar effects as files: an `@tarn-effect` header and the effect tokens in `:root`, read with
//! the theme parser's strict tokenizer. Untrusted input, never code; rules and limits:
//! `docs/themes.md`, threat model S29.

use cssparser::{Parser, Token};
use store::{Id, InstalledEffect, Store};

use crate::effects::{Effect, Style};
use crate::theme::{self, Item, Node, Origin, Tokens};

pub const MAX_EFFECT_BYTES: usize = store::MAX_EFFECT_CSS;

/// A readable effect file. Its style has no colours when the file names none: it is then drawn in
/// the theme's effect colours, which default to the accent.
#[derive(Clone, Debug, PartialEq)]
pub struct Parsed {
    pub name: String,
    pub author: String,
    pub version: String,
    pub style: Style,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EffectError {
    TooLarge,
    TooDeep,
    NoEffect,
}

impl std::fmt::Display for EffectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EffectError::TooLarge => write!(f, "The effect is larger than {} KB.", MAX_EFFECT_BYTES / 1024),
            EffectError::TooDeep => write!(f, "The effect nests blocks more than {} deep.", theme::MAX_DEPTH),
            EffectError::NoEffect => f.write_str("The file sets no effect: --tarn-effect must be glow, flames, aurora or sparkle."),
        }
    }
}

/// Parses an effect file. Anything but the header and the effect tokens is ignored with a warning;
/// a file without a usable `--tarn-effect` is refused.
pub fn parse(css: &str) -> Result<Parsed, EffectError> {
    if css.len() > MAX_EFFECT_BYTES {
        return Err(EffectError::TooLarge);
    }
    let mut p = Parser::new(css);
    p.set_nested_block_limit(theme::MAX_DEPTH);
    let nodes = theme::tree(&mut p).map_err(|_| EffectError::TooDeep)?;
    let mut warnings = Vec::new();
    let mut meta = [String::new(), String::new(), String::new()];
    let (mut tokens, mut named) = (Tokens::DARK, theme::EffectNamed::default());
    for item in theme::items(&nodes) {
        let Item::Rule(prelude, body) = item else {
            warnings.push("Text outside a rule was ignored.".to_owned());
            continue;
        };
        match prelude {
            [Node::Tok(Token::AtKeyword(k))] if k.eq_ignore_ascii_case("tarn-effect") => read_meta(body, &mut meta, &mut warnings),
            [Node::Tok(Token::Colon), Node::Tok(Token::Ident(r))] if r.eq_ignore_ascii_case("root") => {
                read_tokens(body, &mut tokens, &mut named, &mut warnings)
            }
            _ => warnings.push("Only :root and @tarn-effect are read; another rule was ignored.".to_owned()),
        }
    }
    if tokens.search_effect == Effect::None {
        return Err(EffectError::NoEffect);
    }
    let colors: Vec<u32> = tokens.search_color.into_iter().chain(tokens.search_colors.iter().flatten().copied()).collect();
    warnings.dedup();
    let [name, author, version] = meta;
    Ok(Parsed { name, author, version, style: Style::new(tokens.search_effect, &colors, tokens.search_intensity, tokens.search_speed), warnings })
}

fn read_meta(body: &[Node], meta: &mut [String; 3], warnings: &mut Vec<String>) {
    for decl in theme::declarations(body) {
        let Some((name, value)) = decl else {
            warnings.push("@tarn-effect: a malformed declaration was ignored.".to_owned());
            continue;
        };
        let slot = ["name", "author", "version"].iter().position(|k| *k == name);
        match (slot, theme::text_value(value)) {
            (Some(i), Some(text)) => meta[i] = text,
            _ => warnings.push(format!("@tarn-effect: \"{name}\" was ignored.")),
        }
    }
}

fn read_tokens(body: &[Node], tokens: &mut Tokens, named: &mut theme::EffectNamed, warnings: &mut Vec<String>) {
    for decl in theme::declarations(body) {
        let Some((name, value)) = decl else {
            warnings.push(":root: a malformed declaration was ignored.".to_owned());
            continue;
        };
        let Some(key) = name.strip_prefix("--tarn-") else {
            warnings.push(":root: a declaration that is not an effect token was ignored.".to_owned());
            continue;
        };
        match theme::read_effect_token(key, value, tokens, named) {
            Some(true) => {}
            Some(false) => warnings.push(format!("--tarn-{key} has a value Tarn cannot use; the default was kept.")),
            None => warnings.push(format!("--tarn-{key} is not an effect token.")),
        }
    }
}

/// Keeps `css` as the effect `id` (0 for a new one) from `source`. An existing row keeps its
/// install time, and its origin when `origin` is empty.
pub fn save(store: &Store, id: Id, source: &str, css: &str, origin: Origin, now: i64) -> Result<Id, String> {
    let parsed = parse(css).map_err(|e| e.to_string())?;
    let previous = (id != 0).then(|| store.effect(id).ok().flatten()).flatten();
    let origin = match &previous {
        Some(p) if origin == Origin::default() => Origin { repo_id: p.repo_id, owner_id: p.owner_id, tag: p.tag.clone(), sha256: p.sha256.clone() },
        _ => origin,
    };
    let row = InstalledEffect {
        id,
        source: source.to_owned(),
        repo_id: origin.repo_id,
        owner_id: origin.owner_id,
        tag: origin.tag,
        name: if parsed.name.is_empty() { "Untitled".to_owned() } else { parsed.name },
        author: parsed.author,
        version: parsed.version,
        kind: parsed.style.kind.name().to_owned(),
        css: css.to_owned(),
        sha256: origin.sha256,
        installed_at: previous.map_or(now, |p| p.installed_at),
        updated_at: now,
    };
    store.put_effect(&row).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const NORTHERN: &str = r#"@tarn-effect { name: "Northern Lights"; author: "Tarn"; version: "1"; }
        :root {
          --tarn-effect: aurora;
          --tarn-effect-colors: #3ddc97, rgb(76 111 255 / 50%), hsl(0 100% 50%);
          --tarn-effect-intensity: 70;
          --tarn-effect-speed: 40;
        }"#;

    #[test]
    fn the_newer_tokens_win_over_the_legacy_ones_and_colours_lose_their_alpha() {
        let both = ":root { --tarn-effect: aurora; --tarn-search-effect: glow; --tarn-effect-colors: #112233; --tarn-search-color: #ff000000 }";
        let style = parse(&format!("@tarn-effect {{ name: A; }} {both}")).unwrap().style;
        assert_eq!((style.kind, style.colors()), (crate::effects::Effect::Aurora, &[0x112233ff][..]));
        let legacy = parse("@tarn-effect { name: A; } :root { --tarn-search-effect: glow; --tarn-search-color: #ff000000 }").unwrap().style;
        assert_eq!((legacy.kind, legacy.colors()), (crate::effects::Effect::Glow, &[0xff0000ff][..]), "alpha is ignored");
        let split = parse(":root { --tarn-effect: aurora; --tarn-effect-colors: #112233 } :root { --tarn-search-effect: glow; --tarn-search-color: #ff0000 }")
            .unwrap()
            .style;
        assert_eq!((split.kind, split.colors()), (crate::effects::Effect::Aurora, &[0x112233ff][..]), "across :root rules too");
    }

    #[test]
    fn a_valid_file_reads_its_header_and_tokens() {
        let p = parse(NORTHERN).unwrap();
        assert_eq!((p.name.as_str(), p.author.as_str(), p.version.as_str()), ("Northern Lights", "Tarn", "1"));
        assert_eq!(p.style.kind, Effect::Aurora);
        assert_eq!(p.style.colors(), [0x3ddc97ff, 0x4c6fffff, 0xff0000ff], "alpha is ignored");
        assert_eq!((p.style.intensity, p.style.speed), (0.7, 0.4));
        assert!(p.warnings.is_empty(), "{:?}", p.warnings);
    }

    #[test]
    fn no_colours_means_the_themes_and_defaults_are_the_original_look() {
        let p = parse(":root { --tarn-effect: GLOW }").unwrap();
        assert_eq!((p.style.kind, p.style.colors().len(), p.style.intensity, p.style.speed), (Effect::Glow, 0, 1., 0.5));
        let theme = Style::from_theme(&Tokens { search_color: Some(0x123456ff), ..Tokens::DARK });
        assert_eq!(p.style.or_colors(&theme).colors(), [0x123456ff]);
        assert_eq!(Style::from_theme(&Tokens::DARK).colors(), [Tokens::DARK.accent], "a theme without effect colours gives its accent");
        assert_eq!(p.name, "");
    }

    #[test]
    fn a_file_without_a_usable_effect_is_refused() {
        for css in [
            "",
            "@tarn-effect { name: X; }",
            ":root { --tarn-effect: none }",
            ":root { --tarn-effect: fire }",
            ":root { --tarn-effect: var(--x) }",
            ":root { --tarn-effect: url(glow) }",
            "@tarn-site * { :root { --tarn-effect: glow } }",
            ":root { --tarn-effect-colors: red }",
        ] {
            assert_eq!(parse(css).unwrap_err(), EffectError::NoEffect, "{css}");
        }
        assert_eq!(parse(&format!(":root {{ --tarn-effect: glow }} /*{}*/", "x".repeat(MAX_EFFECT_BYTES))).unwrap_err(), EffectError::TooLarge);
        let base = ":root { --tarn-effect: glow }";
        assert!(parse(&format!("{base}{}", " ".repeat(MAX_EFFECT_BYTES - base.len()))).is_ok(), "the limit itself is allowed");
    }

    #[test]
    fn everything_else_is_ignored_with_a_warning() {
        let css = r#"@tarn-effect { name: "A"; scheme: dark; script: "x"; }
            @import url(https://example.org/x.css);
            body { color: red }
            stray;
            :root {
              --tarn-effect: sparkle;
              --tarn-effect-colors: url(x.png);
              --tarn-effect-intensity: 101;
              --tarn-effect-speed: -1;
              --tarn-accent: #fff;
              color: red;
              --tarn-effect-colors: #f00, #0f0, #00f, #fff;
              broken
            }"#;
        let p = parse(css).unwrap();
        assert_eq!((p.style.kind, p.style.colors().len(), p.style.intensity, p.style.speed), (Effect::Sparkle, 0, 1., 0.5));
        for expected in [
            "\"scheme\" was ignored",
            "\"script\" was ignored",
            "another rule was ignored",
            "Text outside a rule",
            "--tarn-effect-colors has a value",
            "--tarn-effect-intensity has a value",
            "--tarn-effect-speed has a value",
            "--tarn-accent is not an effect token",
            "not an effect token was ignored",
            "malformed declaration",
        ] {
            assert!(p.warnings.iter().any(|w| w.contains(expected)), "{expected}: {:?}", p.warnings);
        }
        let deep = format!(":root {{ --tarn-effect: glow }} {}", "(".repeat(64));
        assert_eq!(parse(&deep), Err(EffectError::TooDeep));
        assert!(EffectError::TooDeep.to_string().contains("deep"));
        let p = parse(r#"@tarn-effect { name "Aurora"; } :root { --tarn-effect: aurora }"#).unwrap();
        assert!(p.name.is_empty() && p.warnings.iter().any(|w| w == "@tarn-effect: a malformed declaration was ignored."), "{:?}", p.warnings);
        assert!(parse("@tarn-effect { author: A; } :root { --tarn-effect: glow }").unwrap().warnings.is_empty(), "a header may leave out the name");
    }

    #[test]
    fn angles_are_read_only_as_an_hsl_hue() {
        let colors = |list: &str| {
            parse(&format!(":root {{ --tarn-effect: glow; --tarn-effect-colors: #010203; --tarn-effect-colors: {list} }}")).unwrap().style.colors().to_vec()
        };
        assert_eq!(colors("rgb(20 0 0), hsl(20deg 100% 50%)"), [0x140000ff, 0xff5500ff]);
        assert_eq!(colors("rgb(20deg 0 0)"), [0x010203ff]);
        assert_eq!(colors("#fff, rgb(0 20deg 0)"), [0x010203ff], "one bad colour keeps the whole palette");
        assert_eq!(colors("hsl(0 20deg 50%)"), [0x010203ff], "deg only for the hue");
    }

    #[test]
    fn the_header_is_one_clean_line_and_names_are_bounded() {
        let p = parse(&format!("@tarn-effect {{ name: \"a\u{202e}b\u{7}c\"; author: \"{}\"; }} :root {{ --tarn-effect: flames }}", "y".repeat(200))).unwrap();
        assert_eq!(p.name, "abc");
        assert_eq!(p.author.chars().count(), 64);
    }

    #[test]
    fn the_legacy_theme_tokens_work_in_an_effect_file_too() {
        let p = parse(":root { --tarn-search-effect: flames; --tarn-search-color: #ff6a00 }").unwrap();
        assert_eq!((p.style.kind, p.style.colors()), (Effect::Flames, &[0xff6a00ff][..]));
        assert!(p.warnings.is_empty());
    }

    #[test]
    fn themes_take_the_effect_tokens_and_write_them_back() {
        let css = "@tarn-theme { name: T; } :root { --tarn-effect: aurora; --tarn-effect-colors: #010203, #040506; --tarn-effect-intensity: 30; --tarn-effect-speed: 90 }";
        let p = theme::parse(css, theme::Source::Yours).unwrap();
        assert!(p.warnings.is_empty(), "{:?}", p.warnings);
        let style = Style::from_theme(&p.tokens);
        assert_eq!((style.kind, style.colors(), style.intensity, style.speed), (Effect::Aurora, &[0x010203ff, 0x040506ff][..], 0.3, 0.9));
        let again = theme::parse(&theme::to_css(&p), theme::Source::Yours).unwrap();
        assert_eq!(again.tokens, p.tokens, "{}", theme::to_css(&p));
        let legacy = theme::parse(":root { --tarn-search-effect: glow; --tarn-search-color: #00ff88 }", theme::Source::Yours).unwrap();
        assert_eq!(Style::from_theme(&legacy.tokens), Style::new(Effect::Glow, &[0x00ff88ff], 100, 50));
        let plain = theme::to_css(&theme::parse(":root { --tarn-search-effect: glow }", theme::Source::Yours).unwrap());
        assert!(!plain.contains("--tarn-effect-"), "default effect tokens are not written: {plain}");
    }

    #[test]
    fn the_compiled_in_official_effects_parse_cleanly_as_todays_look() {
        for (id, css) in crate::effects::RETIRED {
            let p = parse(css).unwrap();
            assert!(p.warnings.is_empty(), "{id}: {:?}", p.warnings);
            assert_eq!((p.style.kind.name(), p.author.as_str(), p.version.as_str()), (id, "Tarn", "1"));
            assert_eq!(p.style, Style::from(p.style.kind), "{id}");
        }
    }
}
