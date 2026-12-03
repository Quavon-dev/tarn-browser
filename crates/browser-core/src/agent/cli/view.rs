// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Shaping Tarn's answers for a shell: element lookup, filters and pages of long text.

use super::Target;
use crate::agent::{UNTRUSTED, page_answer};

/// The most text one command prints; `--page` reads on.
pub const PAGE_CHARS: usize = 12_000;
const MAX_MATCHES: usize = 60;

/// `line` split into words as a POSIX shell would quote them.
pub fn words(line: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut word: Option<String> = None;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                let w = word.get_or_insert_default();
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(c) => w.push(c),
                        None => return Err("unclosed '".into()),
                    }
                }
            }
            '"' => {
                let w = word.get_or_insert_default();
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => match chars.next() {
                            Some(c @ ('"' | '\\' | '$' | '`')) => w.push(c),
                            Some('\n') => {}
                            Some(c) => w.extend(['\\', c]),
                            None => return Err("unclosed \"".into()),
                        },
                        Some(c) => w.push(c),
                        None => return Err("unclosed \"".into()),
                    }
                }
            }
            '\\' => word.get_or_insert_default().push(chars.next().unwrap_or('\\')),
            c if c.is_whitespace() => out.extend(word.take()),
            c => word.get_or_insert_default().push(c),
        }
    }
    out.extend(word);
    Ok(out)
}

/// A `do` script as its commands: lines, or parts split by `;` outside quotes.
pub fn script(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut part = String::new();
    let mut quote = None;
    let mut escaped = false;
    for c in text.chars() {
        match (quote, c) {
            _ if escaped => escaped = false,
            (None | Some('"'), '\\') => escaped = true,
            (None, '\'' | '"') => quote = Some(c),
            (Some(q), c) if c == q => quote = None,
            (None, ';' | '\n') => {
                out.push(std::mem::take(&mut part));
                continue;
            }
            _ => {}
        }
        part.push(c);
    }
    out.push(part);
    out.into_iter().map(|p| p.trim().to_owned()).filter(|p| !p.is_empty() && !p.starts_with('#')).collect()
}

/// The content inside `page_answer`'s marking.
pub fn content(answer: &str) -> &str {
    let inner = answer.strip_prefix(UNTRUSTED).and_then(|a| a.strip_prefix("\n<page>\n")).unwrap_or(answer);
    inner.strip_suffix("\n</page>").unwrap_or(inner)
}

/// A snapshot's element lines, as their number and the line.
pub fn elements(snapshot: &str) -> Vec<(u32, &str)> {
    content(snapshot)
        .lines()
        .filter_map(|line| {
            let n = line.strip_prefix('[')?.split_once(']')?.0.parse().ok()?;
            Some((n, line))
        })
        .collect()
}

/// The element a name or role:name means in `snapshot`: an exact name first (the first on screen
/// wins), else a single element whose name contains it.
pub fn resolve(target: &Target, snapshot: &str) -> Result<u32, String> {
    let (role, name) = match target {
        Target::Number(n) => return Ok(*n),
        Target::Name { role, name } => (role.as_deref(), name.to_lowercase()),
    };
    let parts = |line: &str| -> Option<(String, String)> {
        let rest = line.split_once("] ")?.1;
        let (r, rest) = rest.split_once(" \"")?;
        Some((r.to_owned(), rest.split('"').next().unwrap_or_default().to_lowercase()))
    };
    let all: Vec<(u32, &str, String)> = elements(snapshot)
        .into_iter()
        .filter_map(|(n, line)| parts(line).filter(|(r, _)| role.is_none_or(|want| want == r)).map(|(_, nm)| (n, line, nm)))
        .collect();
    if let Some((n, ..)) = all.iter().find(|(.., nm)| *nm == name) {
        return Ok(*n);
    }
    let near: Vec<&(u32, &str, String)> = all.iter().filter(|(.., nm)| nm.contains(&name)).collect();
    match near[..] {
        [(n, ..)] => Ok(*n),
        [] => Err(format!("No element named “{name}” on the page; run tarn snap.")),
        _ => Err(format!(
            "Several elements match “{name}”; use a number:\n{}",
            page_answer(&near.iter().take(8).map(|(_, line, _)| *line).collect::<Vec<_>>().join("\n"))
        )),
    }
}

/// The lines of page `answer` that contain `needle` in any case, marked as untrusted again.
pub fn matching(answer: &str, needle: &str) -> String {
    let needle = needle.to_lowercase();
    let lines: Vec<String> = content(answer).lines().flat_map(|l| snippets(l, &needle)).collect();
    if lines.is_empty() {
        return format!("Nothing on the page contains “{needle}”.");
    }
    let more = lines.len().saturating_sub(MAX_MATCHES);
    let mut text = lines[..lines.len().min(MAX_MATCHES)].join("\n");
    if more > 0 {
        text.push_str(&format!("\n[{more} more lines match]"));
    }
    page_answer(&text)
}

/// `line` when it contains `needle` (lowercase), or for a long line the text around each match.
fn snippets(line: &str, needle: &str) -> Vec<String> {
    const AROUND: usize = 120;
    let lower = line.to_lowercase();
    if lower.len() != line.len() || line.len() <= AROUND * 3 {
        return if lower.contains(needle) { vec![line.to_owned()] } else { Vec::new() };
    }
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (at, _) in lower.match_indices(needle) {
        let mut start = at.saturating_sub(AROUND);
        let mut end = (at + needle.len() + AROUND).min(line.len());
        while !line.is_char_boundary(start) {
            start -= 1;
        }
        while !line.is_char_boundary(end) {
            end += 1;
        }
        match out.last_mut() {
            Some(last) if start <= last.1 => last.1 = end,
            _ => out.push((start, end)),
        }
    }
    let dots = |on: bool| if on { "…" } else { "" };
    out.into_iter().map(|(s, e)| format!("{}{}{}", dots(s > 0), &line[s..e], dots(e < line.len()))).collect()
}

/// The link lines of a snapshot, optionally only those containing `needle`, as `[n] name -> url`.
pub fn links(snapshot: &str, needle: Option<&str>, skip_site: Option<&str>) -> String {
    let needle = needle.map(str::to_lowercase);
    let mut seen = Vec::new();
    let lines: Vec<String> = elements(snapshot)
        .into_iter()
        .filter_map(|(n, line)| {
            let (head, url) = line.split_once(" -> ")?;
            let name = head.split_once(" \"").map_or(head, |(_, rest)| rest.trim_end_matches('"'));
            let parsed = url::Url::parse(url.split(' ').next()?).ok()?;
            if (skip_site.is_some() && crate::agent::site_of(&parsed).as_deref() == skip_site) || seen.contains(&parsed) {
                return None;
            }
            let line = format!("[{n}] {name} -> {parsed}");
            if needle.as_ref().is_some_and(|w| !line.to_lowercase().contains(w)) {
                return None;
            }
            seen.push(parsed);
            Some(line)
        })
        .take(MAX_MATCHES)
        .collect();
    if lines.is_empty() { "No links found.".to_owned() } else { page_answer(&lines.join("\n")) }
}

/// Page `n` (from 1) of `answer` at `PAGE_CHARS` a page, with a line on how to read on.
pub fn page(answer: &str, n: usize, command: &str) -> String {
    let text = content(answer);
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= PAGE_CHARS && n == 1 {
        return answer.to_owned();
    }
    let pages = chars.len().div_ceil(PAGE_CHARS).max(1);
    let at = (n - 1).min(pages - 1) * PAGE_CHARS;
    let part: String = chars[at..(at + PAGE_CHARS).min(chars.len())].iter().collect();
    let shown = n.min(pages);
    let next = if shown < pages { format!(" Next: {command} --page {}.", shown + 1) } else { String::new() };
    format!("{}\n[page {shown} of {pages}.{next}]", page_answer(&part))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SNAP: &str = "Address: https://shop.test/\nTitle: Shop\nScrolled: 0 of 0\nElements:\n[3] link \"Home\" -> https://shop.test/\n[4] button \"Sign in\"\n[5] link \"Sign in help\" -> https://help.test/a\n[6] button \"Save draft\"\n[7] button \"Save\"\n[8] link \"Rust\" -> https://www.rust-lang.org/";

    #[test]
    fn words_follow_shell_quoting() {
        assert_eq!(words(r#"type 4 "say \"hi\"" 'it''s' a\ b"#).unwrap(), ["type", "4", "say \"hi\"", "its", "a b"]);
        assert_eq!(words(r#"upload 3 "C:\Users\me\cv.pdf" 'C:\x'"#).unwrap(), ["upload", "3", r"C:\Users\me\cv.pdf", r"C:\x"]);
        assert!(words("click 'open").is_err());
        assert_eq!(words("").unwrap(), Vec::<String>::new());
    }

    #[test]
    fn a_script_splits_on_semicolons_and_lines_outside_quotes() {
        assert_eq!(script("open a.test; type 3 'x; y'\n# note\nclick \"a;b\" ;"), ["open a.test", "type 3 'x; y'", "click \"a;b\""]);
    }

    #[test]
    fn names_resolve_exactly_first_then_by_a_single_partial_match() {
        let snap = page_answer(SNAP);
        let name = |n: &str| Target::Name { role: None, name: n.into() };
        assert_eq!(resolve(&name("sign in"), &snap), Ok(4));
        assert_eq!(resolve(&name("Save"), &snap), Ok(7));
        assert_eq!(resolve(&name("draft"), &snap), Ok(6));
        assert_eq!(resolve(&Target::Name { role: Some("link".into()), name: "Sign in".into() }, &snap), Ok(5));
        let err = resolve(&name("sa"), &snap).unwrap_err();
        assert!(err.contains("[6]") && err.contains("[7]") && err.contains(UNTRUSTED), "page text stays marked: {err}");
        assert!(resolve(&name("nothing"), &snap).is_err());
        assert_eq!(resolve(&Target::Number(9), &snap), Ok(9));
    }

    #[test]
    fn links_skip_the_engines_own_site_and_repeats() {
        let snap = page_answer(&format!("{SNAP}\n[9] link \"Rust again\" -> https://www.rust-lang.org/"));
        let text = links(&snap, None, Some("shop.test"));
        assert!(text.starts_with(UNTRUSTED), "{text}");
        assert_eq!(content(&text), "[5] Sign in help -> https://help.test/a\n[8] Rust -> https://www.rust-lang.org/");
        assert_eq!(content(&links(&snap, Some("RUST"), None)), "[8] Rust -> https://www.rust-lang.org/");
    }

    #[test]
    fn matching_keeps_the_untrusted_marking() {
        let text = matching(&page_answer("Price: 4 €\nShipping: free\nprice drops"), "price");
        assert_eq!(content(&text), "Price: 4 €\nprice drops");
        assert!(text.starts_with(UNTRUSTED));
        assert!(matching(&page_answer("x"), "y").starts_with("Nothing"));
        let long = format!("{} Price: 4 € {}", "a ".repeat(200), "b ".repeat(200));
        let snippet = content(&matching(&page_answer(&long), "price")).to_owned();
        assert!(snippet.starts_with('…') && snippet.ends_with('…') && snippet.contains("Price: 4 €") && snippet.len() < 300, "{snippet}");
    }

    #[test]
    fn long_text_comes_in_pages_that_say_how_to_read_on() {
        let long = page_answer(&"a".repeat(PAGE_CHARS * 2 + 5));
        let first = page(&long, 1, "tarn read");
        assert!(first.ends_with("[page 1 of 3. Next: tarn read --page 2.]"), "{}", &first[first.len() - 60..]);
        assert!(page(&long, 3, "tarn read").ends_with("[page 3 of 3.]"));
        assert!(page(&long, 9, "tarn read").contains("[page 3 of 3.]"));
        let short = page_answer("short");
        assert_eq!(page(&short, 1, "tarn read"), short);
    }
}
