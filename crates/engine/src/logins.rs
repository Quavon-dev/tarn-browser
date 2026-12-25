// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which site a saved login belongs to and how a Safari or Passwords export is read, the same for
//! every client's password store. No type here prints a login.

use std::iter::Peekable;
use std::str::Chars;

use shield::ShieldLevel;
use url::Url;
use zeroize::Zeroizing;

use crate::downloads::is_bidi_or_control;

pub const MAX_PASSWORD: usize = 4096;
pub const MAX_EXPORT: usize = 16 * 1024 * 1024;
const MAX_ADDRESS: usize = 8192;
const MAX_USERNAME: usize = 512;
const MAX_HOST: usize = 253;
const MAX_ROWS: usize = 10_000;
const MAX_COLUMNS: usize = 64;
const MAX_CELL: usize = 256 * 1024;

/// The names of the site, username and password columns.
const COLUMNS: [&[&str]; 3] =
    [&["url", "website", "сайт", "веб-сайт", "адрес сайта"], &["username", "user name", "имя пользователя", "логин"], &["password", "пароль"]];
/// Where Apple's exports keep them, whatever language names them.
const APPLE_ORDER: [usize; 3] = [1, 2, 3];

/// The HTTPS origin a login at `address` belongs to; `None` where none may be saved or filled.
pub fn origin(address: &str) -> Option<String> {
    if address.len() > MAX_ADDRESS || address.contains('\\') || address.chars().any(is_bidi_or_control) {
        return None;
    }
    let url = Url::parse(address).ok()?;
    let host = url.host_str()?;
    let plain = url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port() != Some(0)
        && (1..=MAX_HOST).contains(&host.len())
        && !host.ends_with('.')
        && host.bytes().all(|b| b.is_ascii_alphanumeric() || b"-.:[]".contains(&b));
    plain.then(|| url.origin().ascii_serialization())
}

/// What a web view knows of the page a login would go to.
pub struct Page<'a> {
    /// The address its navigation committed, and the one it shows.
    pub committed: &'a str,
    pub live: &'a str,
    /// A navigation has begun and not committed yet.
    pub leaving: bool,
    pub agent: bool,
    /// The view's Shield level and the site's.
    pub levels: [ShieldLevel; 2],
    pub cert_exception: bool,
}

impl Page<'_> {
    pub fn takes_logins(&self) -> bool {
        same_origin(self.committed, self.live) && !self.leaving && !self.agent && !self.levels.contains(&ShieldLevel::Lockdown) && !self.cert_exception
    }
}

fn same_origin(committed: &str, live: &str) -> bool {
    origin(committed).is_some_and(|o| origin(live) == Some(o))
}

/// The account a login is stored under: its origin, a space and its username.
pub fn account(site: &str, username: &str) -> Option<String> {
    let clean = username.len() <= MAX_USERNAME && !username.chars().any(is_bidi_or_control);
    clean.then(|| Some(format!("{} {username}", origin(site)?)))?
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportError {
    Invalid,
    TooLarge,
}

/// The logins of an export as `account` and password, and how many rows held none Tarn can keep.
pub struct Export {
    pub logins: Vec<(String, Zeroizing<String>)>,
    pub skipped: usize,
}

/// Reads the CSV that Safari and Passwords write. One malformed row refuses the whole file.
pub fn export(bytes: &[u8]) -> Result<Export, ExportError> {
    if bytes.len() > MAX_EXPORT {
        return Err(ExportError::TooLarge);
    }
    let text = std::str::from_utf8(bytes).ok().filter(|t| !t.contains('\0')).ok_or(ExportError::Invalid)?;
    let mut rest = text.strip_prefix('\u{feff}').unwrap_or(text).chars().peekable();
    let (mut delimiter, mut layout, mut rows) = (None, None::<(usize, [usize; 3])>, 0);
    let mut found = Export { logins: Vec::new(), skipped: 0 };
    while rest.peek().is_some() {
        let row = record(&mut rest, &mut delimiter)?;
        if matches!(row.as_slice(), [only] if only.is_empty()) {
            continue;
        }
        let Some((width, [site, username, password])) = layout else {
            layout = Some((row.len(), columns(&row).ok_or(ExportError::Invalid)?));
            continue;
        };
        rows += 1;
        if rows > MAX_ROWS {
            return Err(ExportError::TooLarge);
        }
        if row.len() != width {
            return Err(ExportError::Invalid);
        }
        let password = &row[password];
        match account(&row[site], &row[username]).filter(|_| (1..=MAX_PASSWORD).contains(&password.len())) {
            Some(account) => found.logins.push((account, password.clone())),
            None => found.skipped += 1,
        }
    }
    layout.map(|_| found).ok_or(ExportError::Invalid)
}

/// Grows into a new allocation, so the old one is wiped.
fn push(cell: &mut Zeroizing<String>, c: char) {
    if cell.capacity() - cell.len() < c.len_utf8() {
        let mut grown = Zeroizing::new(String::with_capacity(2 * cell.capacity() + 32));
        grown.push_str(cell);
        *cell = grown;
    }
    cell.push(c);
}

/// The next record. The first separator outside quotes is the file's; quoted cells may hold line breaks.
fn record(rest: &mut Peekable<Chars>, delimiter: &mut Option<char>) -> Result<Vec<Zeroizing<String>>, ExportError> {
    let (mut row, mut cell, mut quoted) = (Vec::new(), Zeroizing::new(String::new()), false);
    loop {
        let next = rest.next();
        if cell.len() > MAX_CELL || row.len() >= MAX_COLUMNS {
            return Err(ExportError::Invalid);
        }
        match next {
            Some('"') if cell.is_empty() && !quoted => {
                quoted = true;
                loop {
                    match rest.next() {
                        Some('"') if rest.next_if_eq(&'"').is_some() => push(&mut cell, '"'),
                        Some('"') => break,
                        Some(c) if cell.len() < MAX_CELL => push(&mut cell, c),
                        _ => return Err(ExportError::Invalid),
                    }
                }
            }
            Some(c @ (',' | ';' | '\t')) if *delimiter.get_or_insert(c) == c => {
                row.push(std::mem::take(&mut cell));
                quoted = false;
            }
            None | Some('\r' | '\n') => {
                if next == Some('\r') {
                    rest.next_if_eq(&'\n');
                }
                row.push(cell);
                return Ok(row);
            }
            Some(c) if !quoted && c != '"' => push(&mut cell, c),
            Some(_) => return Err(ExportError::Invalid),
        }
    }
}

fn columns(header: &[Zeroizing<String>]) -> Option<[usize; 3]> {
    let names: Vec<_> = header.iter().map(|name| Zeroizing::new(name.trim().to_lowercase())).collect();
    let places = COLUMNS.map(|known| names.iter().enumerate().filter(|(_, n)| known.contains(&n.as_str())).map(|(ix, _)| ix).collect::<Vec<_>>());
    if let [&[site], &[username], &[password]] = places.each_ref().map(Vec::as_slice) {
        return Some([site, username, password]);
    }
    // Only Apple's exports end with OTPAuth, so names Tarn does not know are read in Apple's order,
    // unless one it does know stands elsewhere: a swap would show a password as a username.
    let apple = matches!(names.len(), 5 | 6) && names.last().is_some_and(|n| n.as_str() == "otpauth");
    let agrees = places.iter().zip(APPLE_ORDER).all(|(found, ix)| found.iter().all(|f| *f == ix));
    (apple && agrees).then_some(APPLE_ORDER)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADER: &str = "Title,URL,Username,Password,Notes,OTPAuth\r\n";

    fn read(text: &str) -> Result<(Vec<(String, String)>, usize), ExportError> {
        export(text.as_bytes()).map(|e| (e.logins.into_iter().map(|(account, password)| (account, password.to_string())).collect(), e.skipped))
    }

    #[test]
    fn a_login_belongs_to_one_https_origin() {
        for (address, expected) in [
            ("https://EXAMPLE.test:443/login?a=b#c", "https://example.test"),
            ("https://example.test:9443/", "https://example.test:9443"),
            ("https://b\u{fc}cher.test/", "https://xn--bcher-kva.test"),
            ("https://[::1]:8443/", "https://[::1]:8443"),
        ] {
            assert_eq!(origin(address).as_deref(), Some(expected));
            assert_eq!(origin(expected).as_deref(), Some(expected));
        }
        let long = format!("https://example.test/{}", "a".repeat(MAX_ADDRESS));
        for address in [
            "",
            "example.test",
            "file:///tmp/x",
            "javascript:1",
            "data:text/html,test",
            "about:blank",
            "http://example.test",
            "wss://example.test",
            "blob:https://example.test/1",
            "https://u@bad.test",
            "https://:p@bad.test",
            "https://bad.test./",
            "https://bad.test:0/",
            "https://bad_host.test/",
            "https://example.test\\@other.test",
            "https://example.test/\u{202e}",
            "https://exam\nple.test/",
            &long,
        ] {
            assert_eq!(origin(address), None, "{address}");
        }
    }

    #[test]
    fn passwords_match_only_the_committed_https_origin() {
        let committed = "https://example.test/a";
        assert!(same_origin(committed, "https://EXAMPLE.test:443/login"));
        for other in [
            "http://example.test",
            "https://example.test.invalid",
            "https://login.example.test",
            "https://example.test:444",
            "https://me@example.test",
            "file:///tmp/test",
            "data:text/html,test",
        ] {
            assert!(!same_origin(committed, other) && !same_origin(other, committed), "{other}");
            assert!(!same_origin("http://example.test", other), "{other}");
        }
    }

    #[test]
    fn a_page_takes_logins_only_while_nothing_speaks_against_it() {
        let page = || Page {
            committed: "https://example.test/a",
            live: "https://example.test/b",
            leaving: false,
            agent: false,
            levels: [ShieldLevel::Standard, ShieldLevel::Strict],
            cert_exception: false,
        };
        assert!(page().takes_logins());
        for (reason, page) in [
            ("another origin", Page { live: "https://other.test/", ..page() }),
            ("plain HTTP", Page { committed: "http://example.test/", live: "http://example.test/", ..page() }),
            ("a navigation under way", Page { leaving: true, ..page() }),
            ("an agent", Page { agent: true, ..page() }),
            ("a view at Lockdown", Page { levels: [ShieldLevel::Lockdown, ShieldLevel::Standard], ..page() }),
            ("a site at Lockdown", Page { levels: [ShieldLevel::Standard, ShieldLevel::Lockdown], ..page() }),
            ("a certificate exception", Page { cert_exception: true, ..page() }),
        ] {
            assert!(!page.takes_logins(), "{reason}");
        }
    }

    #[test]
    fn an_account_names_its_origin_and_a_clean_username() {
        assert_eq!(account("https://EXAMPLE.test/x", "a b").as_deref(), Some("https://example.test a b"));
        assert_eq!(account("https://example.test", "").as_deref(), Some("https://example.test "));
        assert_eq!(account("http://example.test", "a"), None);
        for username in ["name\u{202e}", "two\nlines", "nul\0", "line\u{2028}", &"a".repeat(MAX_USERNAME + 1)] {
            assert_eq!(account("https://example.test", username), None);
        }
    }

    #[test]
    fn an_export_gives_its_logins_and_counts_what_it_skips() {
        let rows = "x,https://EXAMPLE.test:443/login,one,\"a,\"\"b\",\"line1\r\nline2\",\r\n\
                    y,https://example.test:9443/,two,тест,,\r\n\
                    z,http://example.test/,three,x,,\r\n\
                    z,https://example.test/,t,,,\r\n\r\n\
                    z,https://other.invalid/,,no-name,,";
        let expected = vec![
            ("https://example.test one".to_owned(), "a,\"b".to_owned()),
            ("https://example.test:9443 two".to_owned(), "тест".to_owned()),
            ("https://other.invalid ".to_owned(), "no-name".to_owned()),
        ];
        assert_eq!(read(&format!("\u{feff}{HEADER}{rows}")), Ok((expected.clone(), 2)));
        assert_eq!(read(&format!("{HEADER}{rows}").replace("\r\n", "\n")), Ok((expected, 2)));
        for separator in [";", "\t"] {
            let text =
                "url,username,password\nhttps://a.test,u,\"p,;\"\n".replacen(',', separator, 2).replace("test,u,", &format!("test{separator}u{separator}"));
            assert_eq!(read(&text), Ok((vec![("https://a.test u".to_owned(), "p,;".to_owned())], 0)));
        }
        assert_eq!(read(HEADER), Ok((vec![], 0)));
        let long = "ж€a".repeat(600);
        assert_eq!(read(&format!("{HEADER}x,https://a.test,u,{long},,\n")), Ok((vec![("https://a.test u".to_owned(), long)], 0)));
    }

    #[test]
    fn a_malformed_export_is_refused_whole() {
        let good = format!("{HEADER}x,https://a.test,u,p,,\n");
        for text in ["", "\n\n", "not a CSV", "URL,Username,Password,Password\n", "URL,Username\nhttps://a.test,u\n"] {
            assert_eq!(read(text), Err(ExportError::Invalid), "{text}");
        }
        for row in ["\"unfinished", "a,b", "a,b,c,\0,e,f", "a,b,c,\"d\"x,e,f", "a,b,c,d\"x,e,f"] {
            assert_eq!(read(&format!("{good}{row}")), Err(ExportError::Invalid), "{row}");
        }
        assert_eq!(read(&format!("{good}x,https://a.test,u,{},,", "p".repeat(MAX_CELL + 1))), Err(ExportError::Invalid));
        assert_eq!(read(&",".repeat(MAX_COLUMNS)), Err(ExportError::Invalid));
        assert_eq!(export(b"URL,Username,Password\n\xff,u,p").err(), Some(ExportError::Invalid));
        assert_eq!(read(&format!("{HEADER}{}", "x,https://a.test,u,p,,\n".repeat(MAX_ROWS + 1))), Err(ExportError::TooLarge));
        assert_eq!(export(&vec![b'a'; MAX_EXPORT + 1]).err(), Some(ExportError::TooLarge));
        assert_eq!(read(&format!("{HEADER}x,https://a.test,u,{},,", "p".repeat(MAX_PASSWORD + 1))), Ok((vec![], 1)));
    }

    #[test]
    fn columns_are_found_by_name_or_in_apples_order() {
        let one = Ok((vec![("https://a.test u".to_owned(), "p".to_owned())], 0));
        assert_eq!(read("password,url,username\np,https://a.test,u"), one);
        assert_eq!(read("Название,Сайт,Имя пользователя,Пароль\nx,https://a.test,u,p"), one);
        assert_eq!(read("Titel,URL,Benutzername,Passwort,Notizen,OTPAuth\nx,https://a.test,u,p,,"), one);
        assert_eq!(read("Titre,Adresse,Identifiant,Mot de passe,OTPAuth\nx,https://a.test,u,p,"), one);
        for header in [
            "Titel,URL,Benutzername,Passwort,Notizen,Extra",
            "Titel,URL,Password,Benutzername,Notizen,OTPAuth",
            "Titel,Benutzername,URL,Passwort,Notizen,OTPAuth",
            "Titel,URL,Password,Password,Notizen,OTPAuth",
        ] {
            assert_eq!(read(&format!("{header}\nx,https://a.test,u,p,,")), Err(ExportError::Invalid), "{header}");
        }
    }
}
