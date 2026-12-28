// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Reader mode: the page's article, read as plain text in the engine's isolated world and bounded
//! again here, so the shell renders only short plain strings (S14).

/// The article's text, in bytes.
pub const MAX_BYTES: usize = 200 * 1024;
/// One paragraph, in characters.
pub const MAX_BLOCK: usize = 10_000;
const MAX_BLOCKS: usize = 2_000;
/// Elements looked at in each pass, so a huge page cannot stall its own loads.
const MAX_SCAN: usize = 20_000;
const MAX_TITLE: usize = 1024;
const MAX_BYLINE: usize = 256;
/// The line that says who wrote it and when, in characters past the author's name.
const MAX_CREDIT: usize = 80;
/// Paragraph text one parent must hold before the page counts as an article.
const MIN_SCORE: usize = 1_000;

#[derive(Debug, Clone, PartialEq)]
pub struct Article {
    pub title: String,
    pub byline: String,
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Heading(String),
    Paragraph(String),
}

/// An `Article` that keeps what each block is and when it was written.
#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    pub title: String,
    pub byline: String,
    /// As `YYYY-MM-DD`, or in the page's own words; empty where it does not say.
    pub date: String,
    pub blocks: Vec<(Form, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Form {
    Heading,
    Paragraph,
    /// Of a list, with its number in a numbered one.
    Item(Option<u32>),
    Quote,
    Code,
}

/// How long `texts` take to read, in minutes: 230 words each, or 500 characters where words have no
/// spaces between them.
fn minutes<'a>(texts: impl Iterator<Item = &'a String>) -> usize {
    let (mut words, mut signs) = (0, 0);
    for t in texts {
        words += t.split_whitespace().count();
        signs += t.chars().filter(|c| matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}')).count();
    }
    (words * 500 + signs * 230).div_ceil(230 * 500).max(1)
}

impl Article {
    pub fn minutes(&self) -> usize {
        minutes(self.blocks.iter().map(|(Block::Heading(t) | Block::Paragraph(t))| t))
    }
}

/// An async function body for the isolated world. The element whose `<p>` children (and, at half
/// weight, grandchildren) hold the most text is the article, or its parent when its siblings hold
/// much more, as in articles split into sections. Text folded away under a heading the page shows
/// counts as shown, as mobile sites fold their sections, and as if its folded block were not there. With `probe` it returns "1" when there is one,
/// else the article as JSON for `Article::parse`; empty when there is none.
/// Empty once the tab shows another origin than `origin`.
pub fn script(origin: &str, probe: bool) -> String {
    let origin = crate::handover::js_string(origin);
    format!(
        r"if (location.origin !== {origin}) return '';
        // Cut by code point, so no half of a surrogate pair reaches JSON.
        const clean = (s, n) => Array.from((s || '').replace(/[\u0000-\u001f\u007f-\u009f\u2028\u2029]+/g, ' ').replace(/\s+/g, ' ').trim()).slice(0, n).join('');
        const lines = (s, n) => Array.from((s || '').replace(/[\u0000-\u0008\u000b-\u001f\u007f-\u009f]+/g, ' ').replace(/^\s*\n|\s+$/g, '')).slice(0, n).join('');
        const rendered = e => (e.checkVisibility ? e.checkVisibility() : e.getClientRects().length > 0);
        const heading = e => /^H[2-4]$/.test(e.tagName);
        const titles = new Map();
        const titled = head => {{
            if (!head) return false;
            if (titles.has(head)) return titles.get(head);
            const title = heading(head) ? head : Array.from(head.children).find(heading);
            const is = !!title && rendered(title) && head.textContent.length - title.textContent.length < 40;
            titles.set(head, is);
            return is;
        }};
        const foldOf = e => {{
            if (rendered(e)) return null;
            for (let fold = e.parentElement; fold; fold = fold.parentElement) {{
                if (titled(fold.previousElementSibling)) return fold;
                if (rendered(fold)) return null;
            }}
            return null;
        }};
        const scores = new Map();
        let seen = 0;
        for (const p of document.querySelectorAll('p')) {{
            if (++seen > {MAX_SCAN}) break;
            const n = p.textContent.trim().length;
            if (n < 40) continue;
            const fold = foldOf(p), home = fold && p.parentElement === fold ? fold.parentElement : p.parentElement;
            if (!home || !(fold || rendered(p))) continue;
            scores.set(home, (scores.get(home) || 0) + n);
            const up = home.parentElement;
            if (up && up !== document.body) scores.set(up, (scores.get(up) || 0) + n / 2);
        }}
        let best = null, score = 0;
        for (const [e, n] of scores) if (n > score) {{ best = e; score = n; }}
        if (!best || score < {MIN_SCORE}) return '';
        const up = best.parentElement;
        if (up && up !== document.body && (scores.get(up) || 0) * 2 >= score * 1.5) best = up;
        if ({probe}) return '1';
        const blocks = [], counts = new Map(); let total = 0, visited = 0;
        const kinds = {{ LI: 'i', BLOCKQUOTE: 'q', PRE: 'c' }};
        for (const e of best.querySelectorAll('h2, h3, h4, p, li, pre, blockquote')) {{
            if (++visited > {MAX_SCAN}) break;
            const outer = e.parentElement && e.parentElement.closest('p, li, pre, blockquote');
            const fold = foldOf(e);
            if ((outer && best.contains(outer)) || e.closest('nav, aside, footer, figure, table') || !(fold || rendered(e))) continue;
            const kind = kinds[e.tagName] || (heading(e) ? 'h' : 'p'), list = e.parentElement;
            const text = (kinds[e.tagName] ? lines : clean)(fold ? Array.from(e.querySelectorAll('style, script, template')).reduce((t, s) => t.replace(s.textContent, ''), e.textContent) : e.innerText, {MAX_BLOCK});
            if (!text) continue;
            total += text.length;
            if (total > {MAX_BYTES} || blocks.length >= {MAX_BLOCKS}) break;
            const number = kind === 'i' && list && list.tagName === 'OL' ? e.value || (counts.has(list) ? counts.get(list) + 1 : list.start || 1) : 0;
            counts.set(list, number);
            blocks.push([kind, text, number]);
        }}
        const meta = n => {{ const m = document.querySelector(`meta[name='${{n}}'], meta[property='${{n}}']`); return m ? m.content : ''; }};
        const h1 = best.querySelector('h1') || document.querySelector('article h1') || document.querySelector('h1');
        const by = document.querySelector('[rel=author], [itemprop=author], .byline');
        const when = (best.closest('article') || best).querySelector('time');
        return JSON.stringify({{
            t: clean(h1 && h1.innerText, {MAX_TITLE}) || clean(meta('og:title'), {MAX_TITLE}) || clean(document.title, {MAX_TITLE}),
            d: clean(meta('article:published_time') || (when && when.getAttribute('datetime')), {MAX_CREDIT}),
            b: clean(meta('author'), {MAX_BYLINE}) || clean(by && by.innerText, {MAX_BYLINE}),
            p: blocks,
        }});"
    )
}

impl Article {
    /// The script's JSON, with every limit applied again; `None` for anything malformed or empty.
    pub fn parse(json: &str) -> Option<Article> {
        let Page { title, byline, blocks, .. } = Page::read(json)?;
        let blocks =
            blocks.into_iter().map(|(form, text)| if form == Form::Heading { Block::Heading(text) } else { Block::Paragraph(clean(&text, MAX_BLOCK)) });
        Some(Article { title, byline, blocks: blocks.collect() })
    }
}

impl Page {
    /// As `Article::parse`. A first line that only says again who wrote it, and when, is left out of
    /// the text.
    pub fn parse(json: &str) -> Option<Page> {
        let mut page = Page::read(json)?;
        page.byline = page.byline.strip_prefix("By ").unwrap_or(&page.byline).to_owned();
        let iso = page.date.get(..10).filter(|d| d.bytes().enumerate().all(|(i, b)| if matches!(i, 4 | 7) { b == b'-' } else { b.is_ascii_digit() }));
        page.date = iso.unwrap_or_default().to_owned();
        if page.blocks.len() > 1
            && let Some(date) = credit(&page.blocks[0].1, &page.byline)
        {
            page.blocks.remove(0);
            if page.date.is_empty() {
                page.date = date;
            }
        }
        Some(page)
    }

    pub fn minutes(&self) -> usize {
        minutes(self.blocks.iter().map(|(_, t)| t))
    }

    fn read(json: &str) -> Option<Page> {
        // The script counts UTF-16 units; three UTF-8 bytes each, plus JSON escapes.
        if json.len() > 4 * MAX_BYTES {
            return None;
        }
        let value: serde_json::Value = serde_json::from_str(json).ok()?;
        let line = |key: &str, max: usize| value.get(key).and_then(|v| v.as_str()).map(|s| clean(s, max)).unwrap_or_default();
        let mut total = 0;
        let mut blocks = Vec::new();
        for item in value.get("p")?.as_array()?.iter().take(MAX_BLOCKS) {
            let Some([kind, text, rest @ ..]) = item.as_array().map(Vec::as_slice) else { continue };
            let form = match kind.as_str() {
                Some("h") => Form::Heading,
                Some("i") => Form::Item(rest.first().and_then(|n| n.as_u64()).filter(|n| (1..100_000).contains(n)).map(|n| n as u32)),
                Some("q") => Form::Quote,
                Some("c") => Form::Code,
                _ => Form::Paragraph,
            };
            let text = text.as_str().unwrap_or_default();
            let text = if matches!(form, Form::Heading | Form::Paragraph) { clean(text, MAX_BLOCK) } else { lines(text, MAX_BLOCK) };
            if text.is_empty() {
                continue;
            }
            total += text.len();
            if total > MAX_BYTES {
                break;
            }
            blocks.push((form, text));
        }
        (!blocks.is_empty()).then(|| Page { title: line("t", MAX_TITLE), byline: line("b", MAX_BYLINE), date: line("d", MAX_CREDIT), blocks })
    }
}

/// The date in a line that is only `byline` and what goes with it, such as "By Ada · 24 December
/// 2026", empty without one; `None` for any other text.
fn credit(text: &str, byline: &str) -> Option<String> {
    const APART: [char; 6] = ['·', '|', '•', '–', '—', ','];
    let text = text.strip_prefix("By ").or(text.strip_prefix("by ")).unwrap_or(text);
    let rest = text.strip_prefix(byline).filter(|_| !byline.is_empty())?.trim_start();
    if rest.chars().count() > MAX_CREDIT || !(rest.is_empty() || rest.starts_with(APART)) || rest.ends_with(['.', '!', '?']) {
        return None;
    }
    let year = |part: &&str| part.split(|c: char| !c.is_ascii_digit()).any(|n| n.len() == 4);
    let date = rest.trim_start_matches(APART).split(&APART[..5]).map(str::trim).find(year);
    Some(date.unwrap_or_default().to_owned())
}

/// One line of at most `max` characters, without control characters.
fn clean(text: &str, max: usize) -> String {
    text.split(|c: char| c.is_control() || c.is_whitespace()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ").chars().take(max).collect()
}

/// `text` with its lines and what they are indented by, at most `max` characters.
fn lines(text: &str, max: usize) -> String {
    let lines = text.lines().map(|l| l.replace('\t', "    ").replace(|c: char| c.is_control(), " ").trim_end().to_owned());
    let whole = lines.skip_while(String::is_empty).collect::<Vec<_>>().join("\n");
    whole.trim_end().chars().take(max).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn articles_are_bounded_plain_text() {
        let json = serde_json::json!({
            "t": format!("Title\u{0}\n{}", "x".repeat(2000)),
            "b": "By\tsomeone",
            "p": [["h", "Head"], ["p", "a\u{7}b  \n c"], ["p", ""], ["x"], 3, ["p", "y".repeat(MAX_BLOCK + 5)]],
        })
        .to_string();
        let article = Article::parse(&json).unwrap();
        assert_eq!(article.title.chars().count(), MAX_TITLE);
        assert!(article.title.starts_with("Title x"));
        assert_eq!(article.byline, "By someone");
        assert_eq!(article.blocks[..2], [Block::Heading("Head".into()), Block::Paragraph("a b c".into())]);
        assert_eq!(article.blocks.len(), 3);
        assert_eq!(article.blocks[2], Block::Paragraph("y".repeat(MAX_BLOCK)));
    }

    #[test]
    fn a_page_keeps_what_its_blocks_are_and_an_article_shows_them_as_lines() {
        let json = serde_json::json!({ "t": "T", "p": [["i", "a\nb", 0], ["i", "c", 7], ["i", "d", 1e9], ["q", " said\u{7}\n\nso "], ["c", "\n  if x:\n\ty\n"], ["p", "z"]] }).to_string();
        let page = Page::parse(&json).unwrap();
        let said = |form: Form, text: &str| (form, text.to_owned());
        let blocks = [
            said(Form::Item(None), "a\nb"),
            said(Form::Item(Some(7)), "c"),
            said(Form::Item(None), "d"),
            said(Form::Quote, " said\n\nso"),
            said(Form::Code, "  if x:\n    y"),
            said(Form::Paragraph, "z"),
        ];
        assert_eq!(page.blocks, blocks);
        let lines = ["a b", "c", "d", "said so", "if x: y", "z"].map(|t| Block::Paragraph(t.into()));
        assert_eq!(Article::parse(&json).unwrap().blocks, lines);
    }

    #[test]
    fn a_line_that_only_names_the_author_again_is_not_text() {
        let page = |first: &str, date: &str| {
            Page::parse(&serde_json::json!({ "b": "By Ada Lindqvist", "d": date, "p": [["p", first], ["p", "Text."]] }).to_string()).unwrap()
        };
        for (first, date) in [
            ("By Ada Lindqvist · 24 December 2026", "24 December 2026"),
            ("Ada Lindqvist", ""),
            ("By Ada Lindqvist, December 24, 2026 | 5 min read", "December 24, 2026"),
        ] {
            let page = page(first, "");
            assert_eq!((page.blocks.len(), page.date.as_str(), page.byline.as_str()), (1, date, "Ada Lindqvist"), "{first}");
        }
        assert_eq!(page("Ada Lindqvist · 1 May 2020", "2026-12-24T08:00:00Z").date, "2026-12-24");
        for first in ["Ada Lindqvist wins the race", "Ada Lindqvist, who won in 2024, stays.", "By the sea"] {
            assert_eq!(page(first, "yesterday"), Page { date: String::new(), ..page(first, "") });
            assert_eq!(page(first, "").blocks.len(), 2, "{first}");
        }
    }

    #[test]
    fn an_article_takes_a_minute_for_230_words_or_500_characters_without_spaces() {
        let minutes =
            |t: String| Article { title: String::new(), byline: String::new(), blocks: vec![Block::Heading(String::new()), Block::Paragraph(t)] }.minutes();
        assert_eq!(minutes(String::new()), 1);
        assert_eq!([230, 231, 1380].map(|n| minutes("word ".repeat(n))), [1, 2, 6]);
        assert_eq!([400, 2000].map(|n| minutes("山".repeat(n))), [1, 5]);
    }

    /// `cargo test -p engine reader -- --ignored`.
    #[test]
    #[ignore = "needs node"]
    fn scripts_parse_as_async_function_bodies() {
        for probe in [true, false] {
            let source = format!("(async () => {{ {} }})", script("https://a.test", probe));
            let output = std::process::Command::new("node").args(["-e", "new Function(process.argv[1])", &source]).output().expect("node");
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        }
    }

    fn run_node(dom: &str, origin: &str) -> String {
        let source = format!("{NODE_EL}{dom}{NODE_RUN}");
        let output = std::process::Command::new("node").args(["-e", &source, &script(origin, true), &script(origin, false)]).output().expect("node");
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    fn first_letters(stdout: &str) -> (String, Vec<char>) {
        let mut lines = stdout.lines();
        assert_eq!(lines.next(), Some("1"));
        let article = Article::parse(lines.next().unwrap_or_default()).unwrap();
        let letters = article
            .blocks
            .iter()
            .map(|b| match b {
                Block::Heading(t) | Block::Paragraph(t) => t.chars().next().unwrap(),
            })
            .collect();
        (article.title, letters)
    }

    /// Runs the script against a small DOM of an article split into sections:
    /// `cargo test -p engine reader -- --ignored`.
    #[test]
    #[ignore = "needs node"]
    fn the_article_spans_its_sections_and_skips_asides() {
        let dom = "const main = new El('div', [section([p('a'), p('b')]), section([new El('h2', [], 'Etym'), p('c'), p('d')]), new El('aside', [p('z')])]);";
        assert_eq!(first_letters(&run_node(dom, "https://a.test")), ("Tarn".to_owned(), vec!['a', 'b', 'E', 'c', 'd']));
        assert_eq!(run_node(dom, "https://other.test"), "\n\n", "another origin gets nothing");
    }

    /// Sections folded under their headings, as mobile Wikipedia shows them on a phone, still count;
    /// hidden text without a heading over it does not: `cargo test -p engine reader -- --ignored`.
    #[test]
    #[ignore = "needs node"]
    fn folded_sections_count_and_hidden_text_does_not() {
        let parts = "const heading = t => new El('div', [new El('span'), new El('h2', [], t), new El('span', [], 'edit')]), styled = new El('p', [new El('style', [], '.x{}'), new El('span', [], 'y'.repeat(50))]);
            const hidden = [new El('h3', [], 'Hid'), new El('p', [], 'x'.repeat(400)).hide(), fold([p('z')]), new El('ul', [new El('li', [new El('span', [], 'promo').hide()])])];";
        let sections = "const main = new El('div', [section([p('l'), p('m')]), section([heading('Form'), fold([p('f'), p('g')])]), section([heading('Etym'), fold([p('e'), styled])]), section(hidden)]);";
        let siblings = "const main = new El('div', [section([p('l'), p('m')]), heading('Form'), fold([p('f'), p('g')]), heading('Etym'), fold([p('e'), styled]), ...hidden]);";
        let none = "const fold = kids => new El('div', kids).hide();";
        let until_found = "const fold = kids => new El('div', kids).skip();";
        for (case, dom) in [("in sections", [none, sections]), ("side by side", [none, siblings]), ("hidden until found", [until_found, sections])] {
            let letters = first_letters(&run_node(&format!("{}{parts}{}", dom[0], dom[1]), "https://a.test"));
            assert_eq!(letters, ("Tarn".to_owned(), vec!['l', 'm', 'F', 'f', 'g', 'E', 'e', 'y', 'H']), "{case}");
        }
    }

    /// `cargo test -p engine reader -- --ignored`.
    #[test]
    #[ignore = "needs node"]
    fn comments_beside_the_article_stay_out() {
        let dom = "const main = new El('main', [new El('article', [p('a'), p('a'), p('a'), p('a'), p('a'), p('a'), p('a'), p('a')]),
            new El('div', [new El('div', [new El('div', [p('c'), p('c'), p('c'), p('c'), p('c')])])])]);";
        assert_eq!(first_letters(&run_node(dom, "https://a.test")), ("Tarn".to_owned(), vec!['a'; 8]));
    }

    /// `cargo test -p engine reader -- --ignored`.
    #[test]
    #[ignore = "needs node"]
    fn lists_quotes_and_code_say_what_they_are() {
        let dom = "const li = t => new El('li', [], t), ol = new El('ol', [li('x'), li('y')]); ol.start = 4;
            const main = new El('div', [p('a'), p('b'), p('c'), new El('ul', [li('u')]), ol, new El('blockquote', [], 'q'), new El('pre', [], '\\n  if:\\n    c\\n')]);";
        let json = run_node(dom, "https://a.test");
        let page = Page::parse(json.lines().nth(1).unwrap()).unwrap();
        let said = |form: Form, text: &str| (form, text.to_owned());
        let blocks = [
            said(Form::Item(None), "u"),
            said(Form::Item(Some(4)), "x"),
            said(Form::Item(Some(5)), "y"),
            said(Form::Quote, "q"),
            said(Form::Code, "  if:\n    c"),
        ];
        assert_eq!(page.blocks[3..], blocks);
    }

    /// `cargo test -p engine reader -- --ignored`.
    #[test]
    #[ignore = "needs node"]
    fn a_listing_of_short_snippets_is_no_article() {
        let dom = "const main = new El('div', Array.from({ length: 30 }, () => new El('div', [new El('p', [], 's'.repeat(50))])));";
        assert_eq!(run_node(dom, "https://a.test"), "\n\n");
    }

    const NODE_EL: &str = r"
        class El { constructor(tag, kids = [], text = '') { this.tagName = tag.toUpperCase(); this.kids = kids; this.own = text; this.parentElement = null; kids.forEach(k => k.parentElement = this); }
            hide() { this.off = true; return this; } skip() { this.skipped = true; return this; } get children() { return this.kids; }
            get textContent() { return this.own + this.kids.map(k => k.textContent).join(''); }
            get innerText() { return this.checkVisibility() ? this.own + this.kids.map(k => k.innerText).join('') : ''; }
            getClientRects() { for (let e = this; e; e = e.parentElement) if (e.off) return []; return [1]; }
            checkVisibility() { for (let e = this.parentElement; e; e = e.parentElement) if (e.skipped) return false; return this.getClientRects().length > 0; }
            get previousElementSibling() { const all = this.parentElement ? this.parentElement.kids : []; return all[all.indexOf(this) - 1] || null; }
            contains(e) { for (; e; e = e.parentElement) if (e === this) return true; return false; }
            matches(sel) { return sel.split(',').map(s => s.trim().toUpperCase()).includes(this.tagName); }
            closest(sel) { for (let e = this; e; e = e.parentElement) if (e.matches(sel)) return e; return null; }
            all() { return this.kids.flatMap(k => [k, ...k.all()]); } querySelectorAll(sel) { return this.all().filter(e => e.matches(sel)); }
            querySelector(sel) { return this.querySelectorAll(sel)[0] || null; } }
        const p = c => new El('p', [], c.repeat(400)), section = kids => new El('section', kids);
    ";

    const NODE_RUN: &str = r"
        const body = new El('body', [new El('h1', [], 'Tarn'), main]);
        const document = { body, title: 'T', querySelectorAll: s => body.querySelectorAll(s), querySelector: s => /meta|rel=|itemprop|byline/.test(s) ? null : body.querySelector(s) };
        const run = src => new Function('document', 'location', `return (async () => { ${src} })()`)(document, { origin: 'https://a.test' });
        (async () => { console.log(await run(process.argv[1])); console.log(await run(process.argv[2])); })();
    ";

    #[test]
    fn too_much_or_nothing_is_no_article() {
        assert_eq!(Article::parse(""), None);
        assert_eq!(Article::parse("{\"t\":\"T\",\"p\":[]}"), None);
        assert_eq!(Article::parse(&"x".repeat(4 * MAX_BYTES + 1)), None);
        let many: Vec<_> = (0..20).map(|_| ["p".to_owned(), "\u{4e2d}".repeat(MAX_BLOCK)]).collect();
        let article = Article::parse(&serde_json::json!({ "p": many }).to_string()).unwrap();
        assert!(!article.blocks.is_empty() && article.blocks.len() * 3 * MAX_BLOCK <= MAX_BYTES);
    }
}
