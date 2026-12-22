// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A tab's snapshot as only what changed since the agent's last snapshot of the same document.

pub(crate) const DOCUMENT: &str = "Document: ";
const ELEMENTS: &str = "Elements:";

/// The document token the snapshot script puts on its first line, and the snapshot without it.
pub fn split(raw: &str) -> (&str, &str) {
    match raw.strip_prefix(DOCUMENT).and_then(|rest| rest.split_once('\n')) {
        Some((doc, body)) => (doc, body),
        None => ("", raw),
    }
}

/// `text` with each piece the snapshot script handed over whole, `\u{2}limit\u{3}piece\u{4}`, cut to
/// its limit; the script replaces those characters in what a page shows. Runs once secrets are
/// hidden, so no cut leaves part of one.
pub fn clip(text: &str) -> String {
    let mut parts = text.split('\u{2}');
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let Some((limit, rest)) = part.split_once('\u{3}') else {
            out.push_str(part);
            continue;
        };
        let (piece, after) = rest.split_once('\u{4}').unwrap_or((rest, ""));
        let limit = limit.parse().unwrap_or(0);
        let cut = piece.char_indices().nth(limit).map_or(piece, |(end, _)| &piece[..end]);
        out.push_str(whole_handles(cut));
        out.push_str(after);
    }
    out
}

/// `cut` without a `[secret N]` handle its end splits, which could read as another number.
pub fn whole_handles(cut: &str) -> &str {
    cut.rfind("[secret").filter(|at| !cut[*at..].contains(']')).map_or(cut, |at| &cut[..at])
}

/// `now` as its header and the element lines added (`+`), changed (`~`) or gone (`-`) since
/// `before`; `None` when that is no shorter than `now` itself.
pub fn changes(before: &str, now: &str) -> Option<String> {
    let (head, elements) = parts(now);
    let (_, old) = parts(before);
    let id = |line: &str| line.strip_prefix('[').and_then(|l| l.split_once(']')).and_then(|(n, _)| n.parse::<u32>().ok());
    let mut out: Vec<String> = Vec::new();
    for line in &elements {
        match id(line).and_then(|n| old.iter().find(|o| id(o) == Some(n))) {
            Some(o) if o == line => {}
            Some(_) => out.push(format!("~ {line}")),
            None if id(line).is_none() && old.contains(line) => {}
            None => out.push(format!("+ {line}")),
        }
    }
    for line in &old {
        match id(line) {
            Some(n) if !elements.iter().any(|l| id(l) == Some(n)) => out.push(format!("- [{n}]")),
            None if !elements.contains(line) => out.push(format!("- {line}")),
            _ => {}
        }
    }
    let changed = if out.is_empty() {
        "No element changed since the last snapshot.".to_owned()
    } else {
        format!("Changes since the last snapshot (elements not listed are unchanged):\n{}", out.join("\n"))
    };
    let text = format!("{head}\n{changed}");
    (text.len() < now.len()).then_some(text)
}

fn parts(snapshot: &str) -> (&str, Vec<&str>) {
    match snapshot.split_once(&format!("\n{ELEMENTS}\n")) {
        Some((head, rest)) => (head, rest.lines().collect()),
        None => (snapshot.strip_suffix(&format!("\n{ELEMENTS}")).unwrap_or(snapshot), Vec::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "Address: https://a.test/\nTitle: A\nScrolled: 0 of 900\nElements:";

    fn snap(lines: &[&str]) -> String {
        format!("{HEAD}\n{}", lines.join("\n"))
    }

    #[test]
    fn the_document_token_is_split_off_the_first_line() {
        assert_eq!(split("Document: abc\nAddress: x"), ("abc", "Address: x"));
        assert_eq!(split("Address: x"), ("", "Address: x"));
    }

    #[test]
    fn long_pieces_are_cut_to_their_limit_and_never_inside_a_handle() {
        assert_eq!(clip("[1] link \"\u{2}4\u{3}abcdefgh\u{4}\" -> x"), "[1] link \"abcd\" -> x");
        assert_eq!(clip("\u{2}12\u{3}key [secret 12] more\u{4}!"), "key !");
        assert_eq!(clip("\u{2}3\u{3}äöüß\u{4} \u{2}9\u{3}ab"), "äöü ab");
        assert_eq!(clip("plain"), "plain");
    }

    #[test]
    fn only_added_changed_and_gone_elements_are_listed() {
        let many: Vec<String> = (10..40).map(|n| format!("[{n}] link \"Item {n}\" -> https://a.test/{n}")).collect();
        let mut before: Vec<&str> = vec!["[1] button \"Save\"", "[2] textbox \"Email\" value=\"\"", "[3] link \"Old\" -> https://a.test/old"];
        before.extend(many.iter().map(String::as_str));
        before.push("[more elements not listed; scroll and snapshot again]");
        let mut now: Vec<&str> = vec!["[1] button \"Save\"", "[2] textbox \"Email\" value=\"me\"", "[4] button \"New\""];
        now.extend(many.iter().map(String::as_str));
        now.push("Note: a password or payment field holds a value; Tarn asks the user before any click, submit or Enter here.");
        let text = changes(&snap(&before), &snap(&now)).unwrap();
        assert!(text.starts_with("Address: https://a.test/\nTitle: A\nScrolled: 0 of 900\nChanges since"), "{text}");
        let listed: Vec<&str> = text.lines().skip(4).collect();
        assert_eq!(
            listed,
            [
                "~ [2] textbox \"Email\" value=\"me\"",
                "+ [4] button \"New\"",
                "+ Note: a password or payment field holds a value; Tarn asks the user before any click, submit or Enter here.",
                "- [3]",
                "- [more elements not listed; scroll and snapshot again]"
            ]
        );
    }

    #[test]
    fn an_unchanged_page_says_so_and_a_larger_diff_gives_way_to_the_page() {
        let lines: Vec<String> = (1..30).map(|n| format!("[{n}] link \"Item {n}\"")).collect();
        let page = snap(&lines.iter().map(String::as_str).collect::<Vec<_>>());
        assert!(changes(&page, &page).unwrap().ends_with("\nNo element changed since the last snapshot."));
        assert_eq!(changes(&snap(&["[1] button \"A\""]), &snap(&["[2] button \"B\""])), None);
    }
}
