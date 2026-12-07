// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashSet;

use serde::Deserialize;

use crate::grouping::MAX_OUTPUT_BYTES;

const MAX_TITLE_CHARS: usize = 40;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rename {
    id: i64,
    title: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Proposal {
    titles: Vec<Rename>,
}

/// Validates a model's new tab titles against the tab ids that were sent.
/// The caller still asks the user before applying them.
pub fn parse(output: &str, sent: &HashSet<i64>) -> Result<Vec<(i64, String)>, String> {
    if output.len() > MAX_OUTPUT_BYTES {
        return Err("proposal too large".into());
    }
    let json = match (output.find('{'), output.rfind('}')) {
        (Some(start), Some(end)) if start < end => &output[start..=end],
        _ => return Err("no JSON object".into()),
    };
    let titles = serde_json::from_str::<Proposal>(json).map_err(|e| e.to_string())?.titles;
    if titles.is_empty() || titles.len() > sent.len() {
        return Err("wrong number of titles".into());
    }
    let mut seen = HashSet::new();
    titles
        .into_iter()
        .map(|r| {
            let title = r.title.chars().filter(|c| !c.is_control() && !crate::page_context::is_bidi(*c)).collect::<String>().trim().to_string();
            if title.is_empty() || title.chars().count() > MAX_TITLE_CHARS {
                return Err("invalid title".into());
            }
            if !sent.contains(&r.id) {
                return Err(format!("unknown tab id {}", r.id));
            }
            if !seen.insert(r.id) {
                return Err(format!("duplicate tab id {}", r.id));
            }
            Ok((r.id, title))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent() -> HashSet<i64> {
        [1, 2].into()
    }

    #[test]
    fn accepts_titles_for_sent_tabs_without_invisible_characters() {
        let out = "```json\n{\"titles\":[{\"id\":1,\"title\":\" In\u{202e}box \"},{\"id\":2,\"title\":\"Docs\"}]}\n```";
        assert_eq!(parse(out, &sent()).unwrap(), [(1, "Inbox".to_owned()), (2, "Docs".to_owned())]);
    }

    #[test]
    fn rejects_bad_titles() {
        let long = format!(r#"{{"titles":[{{"id":1,"title":"{}"}}]}}"#, "a".repeat(41));
        for bad in [
            r#"{"titles":[{"id":9,"title":"A"}]}"#,
            r#"{"titles":[{"id":1,"title":"A"},{"id":1,"title":"B"}]}"#,
            "{\"titles\":[{\"id\":1,\"title\":\"\u{200b} \"}]}",
            r#"{"titles":[]}"#,
            r#"{"titles":[{"id":1,"title":"A","url":"https://evil"}]}"#,
            long.as_str(),
            "no json",
        ] {
            assert!(parse(bad, &sent()).is_err(), "{bad}");
        }
    }
}
