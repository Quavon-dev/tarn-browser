// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Secrets a page shows as text, kept from the agent (S31): each becomes `[secret N]`, a handle the
//! agent may ask to paste into a field but never read. Unlabelled codes, recovery words and secrets
//! drawn as pictures or split across elements are not recognised.

use std::borrow::Cow;
use std::ops::Range;

use zeroize::Zeroizing;

/// How many secrets of a session keep a handle; further ones are hidden without one.
const MAX_KEPT: usize = 64;
const MIN_KEPT_BYTES: usize = 6;
/// The longest value next to a label that is read as one secret.
const MAX_VALUE_BYTES: usize = 512;
/// The longest secret kept with a handle, which a private key needs; a longer one is hidden without.
const MAX_KEPT_BYTES: usize = 8192;
/// The most places one text may show secrets; a text past it is hidden whole.
const MAX_RANGES: usize = 20_000;

/// Key formats that name themselves, and how many characters must follow at least.
const PREFIXES: [(&str, usize); 35] = [
    ("sk-", 20),
    ("sk_live_", 16),
    ("sk_test_", 16),
    ("rk_live_", 16),
    ("rk_test_", 16),
    ("whsec_", 16),
    ("ghp_", 30),
    ("gho_", 30),
    ("ghu_", 30),
    ("ghs_", 30),
    ("ghr_", 30),
    ("github_pat_", 30),
    ("glpat-", 16),
    ("xoxa-", 10),
    ("xoxb-", 10),
    ("xoxe-", 10),
    ("xoxp-", 10),
    ("xoxr-", 10),
    ("xoxs-", 10),
    ("xapp-", 10),
    ("AKIA", 16),
    ("ASIA", 16),
    ("AIza", 30),
    ("ya29.", 20),
    ("npm_", 30),
    ("pypi-", 30),
    ("dop_v1_", 30),
    ("SG.", 30),
    ("hf_", 30),
    ("shpat_", 30),
    ("tskey-", 16),
    ("AGE-SECRET-KEY-", 30),
    ("eyJ", 30),
    ("sbp_", 30),
    ("lin_api_", 30),
];

const KEY_LABELS: [&str; 9] = ["api key", "api-key", "api_key", "apikey", "access key", "private key", "secret", "token", "schlüssel"];
const PASSWORD_LABELS: [&str; 4] = ["password", "passphrase", "passwort", "kennwort"];
const CODE_LABELS: [&str; 13] = [
    "verification code",
    "security code",
    "one-time code",
    "one-time password",
    "one time code",
    "authentication code",
    "login code",
    "sign-in code",
    "2fa code",
    "bestätigungscode",
    "sicherheitscode",
    "your code",
    "einmalcode",
];
const CODE_LIST_LABELS: [&str; 5] = ["recovery code", "backup code", "recovery key", "wiederherstellungscode", "backup-code"];

/// Parameters of an address that carry a secret whatever they hold, matched at the name's end.
const SECRET_PARAMS: [&str; 13] =
    ["token", "secret", "password", "passwd", "pwd", "signature", "apikey", "api_key", "api-key", "access_key", "jwt", "otp", "credential"];
/// Parameters that often carry one, hidden only when the value looks random.
const LIKELY_PARAMS: [&str; 8] = ["code", "key", "sig", "auth", "session", "sid", "state", "ticket"];

/// The secrets the session has seen, by handle: number N is entry N-1, with the site that showed it;
/// then those hidden without a handle, so they stay hidden where no scanner finds them again.
#[derive(Default)]
pub struct Vault(Vec<(Zeroizing<String>, String)>, Vec<Zeroizing<String>>);

impl Vault {
    /// `text` with every secret as its handle, new ones kept as shown by `site`.
    pub fn redact(&mut self, text: &str, site: &str) -> String {
        let (ranges, params) = self.ranges(text);
        let mut coded: Vec<String> = self.0.iter().map(|(kept, _)| encoded(kept)).collect();
        let mut out = String::with_capacity(text.len());
        let mut last = 0;
        for range in ranges {
            out.push_str(&text[last..range.start]);
            last = range.end;
            let value = &text[range.clone()];
            // An address parameter is kept as the value it stands for, which is what a paste needs.
            let keep = if params.contains(&range) { decoded(value) } else { Cow::Borrowed(value) };
            let plain = decoded(value);
            let mut id = self.0.iter().zip(&coded).position(|((kept, _), code)| kept.as_str() == keep || *kept.as_str() == *plain || code == value);
            if id.is_none() && keep.len() <= MAX_KEPT_BYTES {
                if self.0.len() < MAX_KEPT {
                    coded.push(encoded(&keep));
                    self.0.push((Zeroizing::new(keep.into_owned()), site.to_owned()));
                    id = Some(self.0.len() - 1);
                } else if keep.len() >= MIN_KEPT_BYTES && self.1.len() < MAX_KEPT && !self.1.iter().any(|v| v.as_str() == keep) {
                    self.1.push(Zeroizing::new(keep.into_owned()));
                }
            }
            match id {
                Some(at) => out.push_str(&format!("[secret {}]", at + 1)),
                None => out.push_str("[secret]"),
            }
        }
        out.push_str(&text[last..]);
        out
    }

    /// Whether `text` shows a secret.
    pub fn shows(&self, text: &str) -> bool {
        !self.ranges(text).0.is_empty()
    }

    /// Secret `id` and the site that showed it.
    pub fn value(&self, id: u32) -> Option<(&str, &str)> {
        self.0.get((id as usize).checked_sub(1)?).map(|(value, site)| (value.as_str(), site.as_str()))
    }

    /// Where `text` shows a secret, and which of those places are address parameters.
    fn ranges(&self, text: &str) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
        let (found, params) = scan(text);
        let mut all = found.clone();
        let mut values: Vec<Cow<str>> = self.0.iter().map(|(v, _)| v).chain(&self.1).map(|v| Cow::Borrowed(v.as_str())).collect();
        let shown = found.iter().map(|r| Cow::Borrowed(&text[r.clone()])).chain(params.iter().map(|r| decoded(&text[r.clone()])));
        for value in shown {
            if values.len() >= 2 * MAX_KEPT {
                break;
            }
            if !values.contains(&value) {
                values.push(value);
            }
        }
        for value in values.iter().filter(|v| v.len() >= MIN_KEPT_BYTES) {
            let mut add = |needle: &str| all.extend(text.match_indices(needle).map(|(at, m)| at..at + m.len()).take(MAX_RANGES + 1));
            add(value);
            let encoded = encoded(value);
            if encoded != *value {
                add(&encoded);
            }
            if all.len() > MAX_RANGES {
                break;
            }
        }
        if all.len() > MAX_RANGES {
            let whole = 0..text.len();
            return (vec![whole], Vec::new());
        }
        (merged(all), params)
    }
}

/// `value` with each `%XX` of an address decoded; as it is when that is no UTF-8.
fn decoded(value: &str) -> Cow<'_, str> {
    if !value.contains('%') {
        return Cow::Borrowed(value);
    }
    let (bytes, mut out) = (value.as_bytes(), Vec::with_capacity(value.len()));
    let mut at = 0;
    while at < bytes.len() {
        let hex = value.get(at + 1..at + 3).filter(|_| bytes[at] == b'%').and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(bytes[at]));
        at += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8(out).map_or(Cow::Borrowed(value), Cow::Owned)
}

fn encoded(value: &str) -> String {
    url::form_urlencoded::byte_serialize(value.as_bytes()).collect()
}

fn merged(mut ranges: Vec<Range<usize>>) -> Vec<Range<usize>> {
    ranges.sort_by_key(|r| (r.start, r.end));
    let mut out: Vec<Range<usize>> = Vec::with_capacity(ranges.len());
    for range in ranges {
        match out.last_mut() {
            Some(last) if range.start < last.end => last.end = last.end.max(range.end),
            _ => out.push(range),
        }
    }
    out
}

/// Where `text` shows a secret, in order and apart from each other.
pub fn find(text: &str) -> Vec<Range<usize>> {
    scan(text).0
}

/// `find`, and the values of secret address parameters among them.
fn scan(text: &str) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    let lower = text.to_ascii_lowercase();
    let mut out = Vec::new();
    keys(text, &mut out);
    private_keys(text, &mut out);
    cards(text.as_bytes(), &mut out);
    let mut params = Vec::new();
    addresses(text, &lower, &mut params);
    out.extend(params.iter().cloned());
    addresses_userinfo(text, &mut out);
    labelled(text, &lower, &mut out);
    (merged(out), params)
}

fn run(bytes: &[u8], from: usize, part: impl Fn(u8) -> bool) -> usize {
    from + bytes[from..].iter().take_while(|b| part(**b)).count()
}

fn digits(text: &str) -> usize {
    text.bytes().filter(u8::is_ascii_digit).count()
}

fn letters(text: &str) -> usize {
    text.bytes().filter(u8::is_ascii_alphabetic).count()
}

fn is_key(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')
}

fn keys(text: &str, out: &mut Vec<Range<usize>>) {
    let bytes = text.as_bytes();
    for (prefix, min) in PREFIXES {
        let mut read = 0;
        for (at, _) in text.match_indices(prefix) {
            if at < read || (at > 0 && bytes[at - 1].is_ascii_alphanumeric()) {
                continue;
            }
            read = run(bytes, at, is_key);
            let end = at + text[at..read].trim_end_matches(['.', '-']).len();
            let rest = text.get(at + prefix.len()..end).unwrap_or_default();
            if rest.len() >= min && digits(rest) > 0 {
                out.push(at..end);
            }
        }
    }
}

/// A PEM private key, to its end line or, when that is missing, to the end of what shows it.
fn private_keys(text: &str, out: &mut Vec<Range<usize>>) {
    let (mut read, mut stop) = (0, 0);
    for (at, open) in text.match_indices("-----BEGIN ") {
        let rest = &text[at + open.len()..];
        if at < read || !rest.get(..48).unwrap_or(rest).split("-----").next().is_some_and(|name| name.len() < 40 && name.contains("PRIVATE KEY")) {
            continue;
        }
        if stop <= at {
            stop = text[at..].find(['"', '\u{4}']).map_or(text.len(), |n| at + n);
        }
        let body = &text[at + open.len()..stop];
        read = body.find("-----END ").and_then(|e| body[e + 9..].find("-----").map(|n| e + 9 + n + 5)).map_or(stop, |end| at + open.len() + end);
        out.push(at..read);
    }
}

/// Card numbers: 14 to 19 digits in one run, or in the groups cards are printed in, that pass the
/// Luhn check.
fn cards(bytes: &[u8], out: &mut Vec<Range<usize>>) {
    const GROUPS: [&[usize]; 4] = [&[4, 4, 4, 4], &[4, 4, 4, 4, 3], &[4, 6, 5], &[4, 6, 4]];
    let joins = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.');
    let mut at = 0;
    while at < bytes.len() {
        if !bytes[at].is_ascii_digit() || (at > 0 && joins(bytes[at - 1])) {
            at += 1;
            continue;
        }
        let first = run(bytes, at, |b| b.is_ascii_digit());
        let mut ends: Vec<usize> = Vec::new();
        if (14..=19).contains(&(first - at)) {
            ends.push(first);
        }
        for groups in GROUPS {
            let mut end = at;
            let fits = groups.iter().enumerate().all(|(i, len)| {
                if i > 0 {
                    if !matches!(bytes.get(end), Some(b' ' | b'-')) {
                        return false;
                    }
                    end += 1;
                }
                let to = run(bytes, end, |b| b.is_ascii_digit());
                let fits = to - end == *len;
                end = to;
                fits
            });
            if fits {
                ends.push(end);
            }
        }
        match ends.into_iter().filter(|end| !bytes.get(*end).is_some_and(|b| b.is_ascii_alphabetic()) && luhn(&bytes[at..*end])).max() {
            Some(end) => {
                out.push(at..end);
                at = end;
            }
            None => at = first,
        }
    }
}

fn luhn(number: &[u8]) -> bool {
    let digits: Vec<u32> = number.iter().filter(|b| b.is_ascii_digit()).map(|b| u32::from(b - b'0')).collect();
    let sum: u32 = digits.iter().rev().enumerate().map(|(i, d)| if i % 2 == 0 { *d } else { d * 2 / 10 + d * 2 % 10 }).sum();
    matches!(digits.first(), Some(2..=6)) && sum.is_multiple_of(10)
}

/// Secret parameters of an address.
fn addresses(text: &str, lower: &str, out: &mut Vec<Range<usize>>) {
    let bytes = text.as_bytes();
    let ends = |b: u8| b.is_ascii_whitespace() || b.is_ascii_control() || matches!(b, b'"' | b'\'' | b'<' | b'>' | b'|');
    let mut stop = 0;
    for (at, _) in text.match_indices(['?', '&', '#']) {
        let name = at + 1..run(bytes, at + 1, |b| is_key(b) || matches!(b, b'[' | b']'));
        if name.is_empty() || bytes.get(name.end) != Some(&b'=') {
            continue;
        }
        if stop <= name.end {
            stop = run(bytes, name.end + 1, |b| !ends(b) && !matches!(b, b'&' | b'#'));
        }
        let value = name.end + 1..stop;
        let shown = &text[value.clone()];
        let name = lower[name].trim_end_matches(']');
        let secret = SECRET_PARAMS.iter().any(|p| name.ends_with(p)) && shown.len() >= MIN_KEPT_BYTES;
        let likely =
            LIKELY_PARAMS.iter().any(|p| name == *p || name.ends_with(&format!("_{p}"))) && shown.len() >= 10 && digits(shown) > 1 && letters(shown) > 1;
        if secret || likely {
            out.push(value);
        }
    }
}

/// The password of `user:password@host`.
fn addresses_userinfo(text: &str, out: &mut Vec<Range<usize>>) {
    let bytes = text.as_bytes();
    let ends = |b: u8| b.is_ascii_whitespace() || b.is_ascii_control() || matches!(b, b'"' | b'\'' | b'<' | b'>' | b'|');
    for (at, _) in text.match_indices("://") {
        let host = at + 3..run(bytes, at + 3, |b| !ends(b) && !matches!(b, b'/' | b'?' | b'#'));
        let Some((user, _)) = text[host.clone()].rsplit_once('@') else { continue };
        if let Some((name, password)) = user.split_once(':').filter(|(_, p)| !p.is_empty()) {
            let from = host.start + name.len() + 1;
            out.push(from..from + password.len());
        }
    }
}

/// Values next to a label that says what they are.
fn labelled(text: &str, lower: &str, out: &mut Vec<Range<usize>>) {
    let bytes = text.as_bytes();
    let is_part = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'+' | b'/' | b'.' | b'~');
    let is_word = |b: u8| !b.is_ascii_whitespace() && !b.is_ascii_control() && !matches!(b, b'"');
    let is_code = |b: u8| b.is_ascii_alphanumeric() || b == b'-';
    let after = |labels: &'static [&'static str]| {
        labels
            .iter()
            .flat_map(move |label| lower.match_indices(label))
            .filter(|(at, _)| *at == 0 || !bytes[at - 1].is_ascii_alphabetic())
            .map(|(at, l)| at + l.len())
            .collect::<std::collections::BTreeSet<_>>()
    };
    // A token of at most `max` bytes, ending on a character boundary.
    let token = |at: usize, max: usize, part: &dyn Fn(u8) -> bool| {
        let mut end = at + bytes[at..].iter().take(max).take_while(|b| part(**b)).count();
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        at..end
    };
    let next = |from: usize, limit: usize, part: &dyn Fn(u8) -> bool| {
        let at = from + bytes[from..].iter().take(limit.saturating_sub(from) + 1).take_while(|b| !part(**b)).count();
        (at < bytes.len() && at <= limit).then(|| token(at, MAX_VALUE_BYTES, part))
    };
    let mut read = 0;
    for from in after(&KEY_LABELS) {
        let mut at = from;
        while let Some(found) = next(at, from + 64, &is_part).filter(|_| from >= read) {
            at = found.end;
            let shown = text[found.clone()].trim_end_matches('.');
            let random = shown.len() >= 16 && digits(shown) > 1 && letters(shown) > 1;
            if random && !shown.starts_with('/') && !shown.contains("//") {
                let whole = token(found.start, text.len(), &is_part);
                let end = found.start + text[whole].trim_end_matches('.').len();
                read = run(bytes, end, |b| b == b'=').min(end + 2);
                out.push(found.start..read);
                break;
            }
        }
    }
    let mut read = 0;
    for from in after(&PASSWORD_LABELS) {
        let mut at = from;
        while let Some(found) = next(at, from + 24, &is_word).filter(|_| from >= read) {
            at = found.end;
            let shown = &text[found.clone()];
            if shown.len() >= 8 && digits(shown) > 0 && letters(shown) > 0 && !shown.contains("://") && !shown.starts_with(['/', '-', '[']) {
                read = token(found.start, text.len(), &is_word).end;
                out.push(found.start..read);
                break;
            }
        }
    }
    let code = |token: &Range<usize>| {
        let shown = &text[token.clone()];
        let split = shown.len() == 3 && digits(shown) == 3 && bytes.get(token.end) == Some(&b' ');
        let rest = if split { run(bytes, token.end + 1, |b| b.is_ascii_digit()) } else { token.end };
        if split && rest == token.end + 4 && !bytes.get(rest).is_some_and(|b| is_code(*b)) {
            return Some(token.start..rest);
        }
        ((6..=40).contains(&shown.len()) && digits(shown) > 1).then(|| token.clone())
    };
    let first = |from: usize| {
        let mut at = from;
        while let Some(token) = next(at, from + 48, &is_code) {
            at = token.end;
            if let Some(found) = code(&token) {
                return Some(found);
            }
        }
        None
    };
    out.extend(after(&CODE_LABELS).into_iter().filter_map(first));
    let mut read = 0;
    for from in after(&CODE_LIST_LABELS) {
        if from < read {
            continue;
        }
        let Some(start) = first(from) else { continue };
        let dashes = |t: &Range<usize>| text[t.clone()].bytes().map(|b| b == b'-').collect::<Vec<_>>();
        let shape = dashes(&start);
        let mut found = Some(start);
        for _ in 0..32 {
            let Some(code) = found else { break };
            read = code.end;
            out.push(code);
            found = None;
            let mut at = read;
            // A list may number its codes, and a code may hold no digit when it has the first one's shape.
            for _ in 0..2 {
                let Some(next) = next(at, at + 8, &is_code) else { break };
                let shown = &text[next.clone()];
                if shown.len() <= 3 && digits(shown) == shown.len() {
                    at = next.end;
                    continue;
                }
                if (4..=40).contains(&shown.len()) && (digits(shown) > 0 || dashes(&next) == shape) {
                    found = Some(next);
                }
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hidden(text: &str) -> String {
        Vault::default().redact(text, "a.test")
    }

    /// Made of parts, so no scanner takes the test for a leaked key.
    fn key(prefix: &str) -> String {
        format!("{prefix}{}", "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6q7R8")
    }

    #[test]
    fn token_shapes_cards_and_labelled_values_become_handles_and_hashes_stay() {
        for prefix in ["sk-", "sk-proj-", "ghp_", "github_pat_", "glpat-", "xoxb-", "AIza", "eyJ"] {
            assert_eq!(hidden(&format!("Use {} now", key(prefix))), "Use [secret 1] now", "{prefix}");
        }
        for (text, want) in [
            ("Card 4242 4242 4242 4242 12/30", "Card [secret 1] 12/30"),
            ("Card 4242424242424242.", "Card [secret 1]."),
            ("Amex 3782-822463-10005", "Amex [secret 1]"),
            ("[3] textbox \"API key\" value=\"9f8e7d6c5b4a39281706\"", "[3] textbox \"API key\" value=\"[secret 1]\""),
            ("Secret access key\nwJalrXUtnFEMI/K7MDENG/bPxRfiCY1234567890", "Secret access key\n[secret 1]"),
            ("Your temporary password: hunter2-Blue!", "Your temporary password: [secret 1]"),
            ("Your verification code is 482913.", "Your verification code is [secret 1]."),
            ("Your verification code: 482 913 (10 minutes)", "Your verification code: [secret 1] (10 minutes)"),
            ("Recovery codes a1b2c-3d4e5 f6a7b-8c9d0 Done", "Recovery codes [secret 1] [secret 2] Done"),
            ("https://a.test/cb?code=4f9aXk2LqP81&lang=en", "https://a.test/cb?code=[secret 1]&lang=en"),
            ("https://a.test/#access_token=abcdef&x=1", "https://a.test/#access_token=[secret 1]&x=1"),
            ("postgres://admin:s3cr3t@db.test/app", "postgres://admin:[secret 1]@db.test/app"),
            ("-----BEGIN RSA PRIVATE KEY----- MIIE abc -----END RSA PRIVATE KEY----- ok", "[secret 1] ok"),
            ("-----BEGIN PRIVATE KEY----- MIIE cut", "[secret 1]"),
        ] {
            assert_eq!(hidden(text), want);
        }
        for plain in [
            "commit 9f8e7d6c5b4a392817069f8e7d6c5b4a39281706",
            "id 550e8400-e29b-41d4-a716-446655440000",
            "Order 4242424242424243",
            "sk-learn is a library, task-1234567890123456789012345",
            "https://a.test/list?page=2&key=name&code=DE&sort=asc",
            "[4] link \"Access tokens\" -> https://git.test/settings/tokens2/overview",
            "[5] link \"Forgot password?\" -> https://a.test/reset1",
            "Password must have 8 characters",
            "-----BEGIN CERTIFICATE----- MIIE -----END CERTIFICATE-----",
            "Call 0049 30 1234567 or 1700000000000",
            "Prices: 1299 1399 1499 1599",
            "Zugang über Schlüssel öffnen – 日本語のページ",
        ] {
            assert_eq!(hidden(plain), plain);
        }
    }

    #[test]
    fn a_kept_secret_stays_a_handle_wherever_it_is_echoed() {
        let mut vault = Vault::default();
        assert_eq!(vault.redact("API key: 9f8e7d6c+5b4a3928/1706", "shop.test"), "API key: [secret 1]");
        assert_eq!(vault.value(1), Some(("9f8e7d6c+5b4a3928/1706", "shop.test")));
        assert_eq!(vault.redact("Hello 9f8e7d6c+5b4a3928/1706!", "evil.test"), "Hello [secret 1]!");
        assert_eq!(vault.redact("https://evil.test/?q=9f8e7d6c%2B5b4a3928%2F1706", "evil.test"), "https://evil.test/?q=[secret 1]");
        assert!(vault.shows("x9f8e7d6c+5b4a3928/1706x") && !vault.shows("9f8e7d6c"));
        assert_eq!(vault.value(1).unwrap().1, "shop.test", "an echo does not move the secret to another site");
        assert_eq!((vault.value(0), vault.value(2)), (None, None));
    }

    #[test]
    fn labelled_values_are_hidden_whole_whatever_their_length_or_characters() {
        let long = format!("{}9", "a1".repeat(400));
        assert_eq!(hidden(&format!("session token: {long} end")), "session token: [secret 1] end");
        let wide = format!("password: {}x\u{e9}1 end", "a1".repeat(255));
        assert_eq!(hidden(&wide), "password: [secret 1] end");
    }

    #[test]
    fn an_address_parameter_is_kept_as_the_value_it_stands_for() {
        let mut vault = Vault::default();
        assert_eq!(vault.redact("https://a.test/?token=ab12%2Bcd34%3D%3D and ab12+cd34==", "a.test"), "https://a.test/?token=[secret 1] and [secret 1]");
        assert_eq!(vault.value(1), Some(("ab12+cd34==", "a.test")));
    }

    #[test]
    fn a_numbered_list_of_recovery_codes_is_hidden_whole() {
        let page = "Recovery codes 1. a1b2c-3d4e5 2. f6a7b-8c9d0 3. klmno-pqrst";
        assert_eq!(hidden(page), "Recovery codes 1. [secret 1] 2. [secret 2] 3. [secret 3]");
    }

    #[test]
    fn a_hostile_page_cannot_make_the_scan_slow() {
        let start = std::time::Instant::now();
        for unit in ["sk-", "1token", "?token=abcdef", "-----BEGIN PRIVATE KEY-----", "&sid=a1b2c3d4e5f6 ", "your code 123 ", "user:pw@"] {
            let page = unit.repeat(400_000 / unit.len());
            Vault::default().redact(&page, "a.test");
        }
        assert!(start.elapsed() < std::time::Duration::from_secs(20), "{:?}", start.elapsed());
    }

    #[test]
    fn a_text_with_too_many_secrets_is_hidden_whole() {
        let page = "password: 1aaaaaaa ".repeat(30_000);
        assert_eq!(Vault::default().redact(&page, "a.test"), "[secret]");
    }

    #[test]
    fn a_secret_found_once_is_hidden_wherever_the_same_text_shows_it() {
        let mut vault = Vault::default();
        assert_eq!(vault.redact("9f8e7d6c5b4a39281706 and token: 9f8e7d6c5b4a39281706", "a.test"), "[secret 1] and token: [secret 1]");
    }

    #[test]
    fn a_full_vault_still_hides_new_secrets() {
        let mut vault = Vault::default();
        for n in 0..MAX_KEPT {
            vault.redact(&format!("password: Secret-{n:04}"), "a.test");
        }
        assert_eq!(vault.redact("password: Secret-9999", "a.test"), "password: [secret]");
        assert_eq!(vault.redact("later Secret-9999", "a.test"), "later [secret]", "a secret without a handle stays hidden");
    }

    #[test]
    fn labels_are_read_in_the_order_the_text_shows_them() {
        assert_eq!(hidden("token: a1b2c3d4e5f6g7h8\napi key: z9y8x7w6v5u4t3s2"), "token: [secret 1]\napi key: [secret 2]");
    }

    #[test]
    fn a_value_too_long_to_keep_is_hidden_whole_without_a_handle() {
        let long = "a1".repeat(MAX_KEPT_BYTES);
        let mut vault = Vault::default();
        assert_eq!(vault.redact(&format!("token: {long} end"), "a.test"), "token: [secret] end");
        assert_eq!(vault.value(1), None);
    }

    #[test]
    fn an_encoded_echo_of_an_address_secret_gets_its_handle() {
        let mut vault = Vault::default();
        assert_eq!(vault.redact("https://a.test/?token=%61b12cd34 and %61b12cd34", "a.test"), "https://a.test/?token=[secret 1] and [secret 1]");
        assert_eq!(vault.value(2), None);
    }
}
