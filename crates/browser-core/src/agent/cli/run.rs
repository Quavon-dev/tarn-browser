// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! One run of `tarn <command>`: the session token and current tab kept in the data folder, the
//! calls to Tarn over the agent socket and what is printed.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use engine::agent_socket::{HEARTBEAT, Stream};
use serde_json::{Value, json};

use super::{Command, HELP, Options, Target, view};
use crate::agent::{self, MAX_CALLS_PER_SECOND, mcp};
use crate::command::{ENGINES, search_url};

/// The file in the data folder that holds the session token and the current tab.
const STATE: &str = "agent-cli";
const NAME: &str = "Tarn CLI";
const LOAD_MS: u32 = 5_000;
/// A screenshot, the longest call, runs in three steps of up to `PROMPT_TIMEOUT_MS` each.
const STILL_RUNNING_WAIT: Duration = Duration::from_millis(3 * agent::PROMPT_TIMEOUT_MS as u64 + 5_000);
const MAX_LINE_BYTES: u64 = 64 * 1024 * 1024;

const FAILED: i32 = 1;
const USAGE: i32 = 2;
const OFFLINE: i32 = 3;

struct Failure(i32, String);

type Done = Result<String, Failure>;

pub fn main(words: &[String], data_dir: &Path) -> i32 {
    let parsed = super::options(words).and_then(|(options, rest)| {
        let command = super::parse(rest)?;
        let steps = match command {
            Command::Do(text) => {
                let text = if text == "-" { stdin()? } else { text };
                view::script(&text).iter().map(|line| view::words(line).and_then(|w| super::parse(&w))).collect::<Result<Vec<_>, _>>()?
            }
            command => vec![command],
        };
        if steps.iter().any(|s| matches!(s, Command::Do(_) | Command::Help)) && steps.len() > 1 {
            return Err("do runs commands other than do and help".into());
        }
        Ok((options, steps))
    });
    let (options, steps) = match parsed {
        Ok(parsed) => parsed,
        Err(e) => {
            eprintln!("tarn: {e}");
            return USAGE;
        }
    };
    if steps == [Command::Help] {
        let program = std::env::var("FLATPAK_ID").map_or_else(|_| "tarn".to_owned(), |id| format!("flatpak run --command=tarn {id}"));
        println!("{}", HELP.replacen("Usage: tarn", &format!("Usage: {program}"), 1));
        return 0;
    }
    let state = data_dir.join(STATE);
    if steps == [Command::Stop] && !state.exists() {
        return print(&options, Ok(agent::ENDED.into()));
    }
    let Ok(stream) = engine::agent_socket::connect(data_dir) else {
        return print(&options, Err(Failure(OFFLINE, agent::NOT_RUNNING.into())));
    };
    let Some(mut cli) = Cli::new(stream, state, &options) else {
        return print(&options, Err(Failure(OFFLINE, agent::NOT_RUNNING.into())));
    };
    let mut out = Vec::new();
    let mut result = Ok(String::new());
    for step in &steps {
        match cli.step(step) {
            Ok(text) => out.push(text),
            Err(e) => {
                result = Err(e);
                break;
            }
        }
    }
    cli.save();
    let text = out.join("\n\n");
    print(
        &options,
        match result {
            Ok(_) => Ok(text),
            Err(Failure(code, e)) if text.is_empty() => Err(Failure(code, e)),
            Err(Failure(code, e)) => Err(Failure(code, format!("{text}\n\n{e}"))),
        },
    )
}

/// The page an answer shows after its first line, or the whole answer when it shows none.
fn shown(answer: &str) -> &str {
    answer.split_once('\n').map_or(answer, |(_, page)| page)
}

/// Tarn's own `text` with each tool it names as the command that does it.
fn commands(text: String) -> String {
    [
        ("tabs_list", "tarn tabs"),
        ("tab_open", "tarn open"),
        ("ask_user", "tarn ask"),
        ("wait_for", "tarn wait"),
        ("take a new snapshot", "run tarn snap"),
        ("take a new screenshot", "run tarn shot"),
        ("start a new session with a new session token", "run tarn stop, then try again"),
    ]
    .iter()
    .fold(text, |text, (tool, command)| text.replace(tool, command))
}

/// `answer` with Tarn's own sentences in its first line, never the page's, naming commands.
fn own_words(answer: String) -> String {
    let (first, rest) = answer.split_once('\n').map_or((answer.as_str(), None), |(first, rest)| (first, Some(rest)));
    let first = [
        (agent::control::STILL_LOADING, "The page is still loading; run tarn wait, then tarn snap."),
        (agent::control::ASKING, "Tarn is asking the user something; run tarn snap once they answered."),
        (agent::control::NO_TABS, "No agent tabs. Open one with tarn open."),
        (agent::control::RELOADING, "Reloading; run tarn snap once the page loaded."),
    ]
    .iter()
    .fold(first.to_owned(), |text, (tool, command)| text.replace(tool, command));
    rest.map_or_else(|| first.clone(), |rest| format!("{first}\n{rest}"))
}

fn stdin() -> Result<String, String> {
    let mut text = String::new();
    std::io::stdin().read_to_string(&mut text).map_err(|e| format!("cannot read stdin: {e}"))?;
    Ok(text)
}

fn print(options: &Options, done: Done) -> i32 {
    let (code, text) = match done {
        Ok(text) => (0, text),
        Err(Failure(code, text)) => (code, text),
    };
    if options.json {
        println!("{}", json!({ "ok": code == 0, "output": text }));
    } else if code == 0 {
        println!("{text}");
    } else {
        eprintln!("{text}");
    }
    code
}

struct Cli {
    reader: BufReader<Stream>,
    writer: Stream,
    state: PathBuf,
    token: Option<String>,
    /// The current tab, kept for the next run.
    tab: Option<u32>,
    /// The tab `-t` names for this run only.
    pinned: Option<u32>,
    name: String,
    quiet: bool,
    /// A quiet action's answer showed no change, so the next `snap` lists the whole page.
    unseen: bool,
    next: u64,
    calls: VecDeque<Instant>,
}

impl Cli {
    fn new(stream: Stream, state: PathBuf, options: &Options) -> Option<Cli> {
        let (token, tab, unseen) = claim(&state);
        Some(Cli {
            reader: BufReader::new(stream.try_clone().ok()?),
            writer: stream,
            state,
            token: Some(token),
            tab,
            pinned: options.tab,
            name: options.name.clone().unwrap_or_else(|| NAME.into()),
            quiet: options.quiet,
            unseen,
            next: 0,
            calls: VecDeque::new(),
        })
    }

    /// Keeps the token and tab for the next run; a session that ended leaves no file.
    fn save(&self) {
        let Some(token) = &self.token else {
            let _ = std::fs::remove_file(&self.state);
            return;
        };
        let unseen = if self.unseen { "unseen\n" } else { "" };
        let text = format!("{token}\n{}\n{unseen}", self.tab.map(|t| t.to_string()).unwrap_or_default());
        let next = self.state.with_extension(format!("{}", std::process::id()));
        if let Err(e) = write_private(&next, &text).and_then(|()| std::fs::rename(&next, &self.state)) {
            let _ = std::fs::remove_file(&next);
            eprintln!("tarn: cannot keep the session in {}: {e}", self.state.display());
        }
    }

    fn step(&mut self, command: &Command) -> Done {
        match command {
            Command::Open(url) => {
                let opened = self.text("tab_open", json!({ "url": address(url) }))?;
                let tab = opened.strip_prefix("Opened tab ").and_then(|t| t.split(' ').next()).and_then(|n| n.parse().ok());
                self.tab = tab.or(self.tab);
                Ok(format!("Tab {}.\n{}", self.tab.unwrap_or_default(), shown(&opened)))
            }
            Command::Go(url) => {
                let done = self.text("navigate", json!({ "tab": self.tab()?, "url": address(url) }))?;
                Ok(shown(&done).to_owned())
            }
            Command::Back => self.act("back", json!({})),
            Command::Forward => self.act("forward", json!({})),
            Command::Reload => self.act("reload", json!({})),
            Command::Search { query, engine } => self.search(query, engine.as_deref()),
            Command::Login(url) => {
                let url = address(url);
                match self.tab {
                    Some(tab) => self.text("navigate", json!({ "tab": tab, "url": url }))?,
                    None => self.step(&Command::Open(url.clone()))?,
                };
                let site = url::Url::parse(&url).ok().as_ref().and_then(agent::site_of).unwrap_or(url);
                let answer = self.text("ask_user", json!({ "message": format!("Please sign in to {site} in the agent's window, then press Done.") }))?;
                self.text("wait_for", json!({ "tab": self.tab()?, "ms": LOAD_MS }))?;
                Ok(format!("{answer}\n{}", self.snapshot(true)?))
            }
            Command::Tabs => self.text("tabs_list", json!({})),
            Command::Use(tab) => {
                self.tab = Some(*tab);
                self.pinned = None;
                Ok(format!("Using tab {tab}."))
            }
            Command::Close(tab) => {
                let tab = tab.map_or_else(|| self.tab(), Ok)?;
                let done = self.text("tab_close", json!({ "tab": tab }))?;
                if self.tab == Some(tab) {
                    self.tab = None;
                }
                Ok(done)
            }
            Command::Snap { full } => self.snapshot(!full),
            Command::Read { matching, page } => {
                let text = self.text("read_text", json!({ "tab": self.tab()? }))?;
                Ok(match matching {
                    Some(needle) => view::matching(&text, needle),
                    None => view::page(&text, *page, "tarn read"),
                })
            }
            Command::Find(needle) => {
                let elements = view::matching(&self.peek()?, needle);
                let text = view::matching(&self.text("read_text", json!({ "tab": self.tab()? }))?, needle);
                Ok(format!("Elements:\n{elements}\nText:\n{text}"))
            }
            Command::Links(needle) => Ok(view::links(&self.peek()?, needle.as_deref(), None)),
            Command::Shot { path, small } => {
                let png = match self.call("screenshot", json!({ "tab": self.tab()?, "small": small }))? {
                    mcp::Outcome::Image(data) => engine::agent_scripts::unbase64(&data).ok_or(Failure(FAILED, "Tarn sent a broken image.".into()))?,
                    _ => return Err(Failure(FAILED, "Tarn sent no image.".into())),
                };
                std::fs::write(path, &png).map_err(|e| Failure(FAILED, format!("cannot write {path}: {e}")))?;
                let size = match agent::png_size(&engine::agent_scripts::base64(&png[..png.len().min(24)])) {
                    Some((w, h)) => format!("{w}×{h} px, "),
                    None => String::new(),
                };
                Ok(format!("Saved {path} ({size}{} KB); click-at and drag take its pixels.", png.len().div_ceil(1024)))
            }
            Command::Click(target) => self.on(target, "click", json!({})),
            Command::ClickAt(x, y) => self.act("click_at", json!({ "x": x, "y": y })),
            Command::Drag { from, to } => self.act("drag", json!({ "x": from.0, "y": from.1, "to_x": to.0, "to_y": to.1 })),
            Command::Type { target, text, submit } => self.on(target, "type", json!({ "text": text, "submit": submit })),
            Command::Paste { target, secret } => self.on(target, "paste", json!({ "secret": secret })),
            Command::Fill { fields, submit } => {
                let snapshot = if fields.iter().all(|(t, _)| matches!(t, Target::Number(_))) { String::new() } else { self.peek()? };
                let mut list = Vec::new();
                for (target, value) in fields {
                    let element = match target {
                        Target::Number(n) => *n,
                        named => view::resolve(named, &snapshot).map_err(|e| Failure(FAILED, e))?,
                    };
                    list.push(json!({ "element": element, "value": value }));
                }
                self.act("fill_form", json!({ "fields": list, "submit": submit }))
            }
            Command::Select { target, value } => self.on(target, "select", json!({ "value": value })),
            Command::Hover(target) => self.on(target, "hover", json!({})),
            Command::Key(key) => self.act("press_key", json!({ "key": key.name() })),
            Command::Scroll { down, target } => {
                let direction = if *down { "down" } else { "up" };
                match target {
                    Some(target) => self.on(target, "scroll", json!({ "direction": direction })),
                    None => self.act("scroll", json!({ "direction": direction })),
                }
            }
            Command::Wait { text, ms, changes } => {
                let mut args = json!({ "tab": self.tab()?, "changes": changes });
                if let Some(text) = text {
                    args["text"] = json!(text);
                }
                if let Some(ms) = ms {
                    args["ms"] = json!(ms);
                }
                self.text("wait_for", args)
            }
            Command::Upload { target, path } => {
                let path = std::path::absolute(path).map_err(|e| Failure(USAGE, format!("{path}: {e}")))?;
                self.on(target, "upload_file", json!({ "path": path.to_string_lossy() }))
            }
            Command::Ask(message) => self.text("ask_user", json!({ "message": message })),
            Command::Stop => {
                let done = self.text("end_session", json!({}))?;
                self.token = None;
                Ok(done)
            }
            Command::Do(_) | Command::Help => Err(Failure(USAGE, "do runs commands other than do and help".into())),
        }
    }

    fn search(&mut self, query: &str, engine: Option<&str>) -> Done {
        let engine = match engine {
            None => &ENGINES[0],
            Some(want) => ENGINES
                .iter()
                .find(|e| e.name.to_lowercase().starts_with(&want.to_lowercase()))
                .ok_or_else(|| Failure(USAGE, format!("unknown engine {want}; one of: {}", ENGINES.iter().map(|e| e.name).collect::<Vec<_>>().join(", "))))?,
        };
        let url = search_url(engine, query);
        match self.tab {
            Some(tab) => self.text("navigate", json!({ "tab": tab, "url": url.as_str() }))?,
            None => self.step(&Command::Open(url.to_string())).map(|_| String::new())?,
        };
        let own = url::Url::parse(engine.site()).ok().as_ref().and_then(agent::site_of);
        let mut links = String::new();
        for _ in 0..3 {
            links = view::links(&self.peek()?, None, own.as_deref());
            if links.starts_with(agent::UNTRUSTED) {
                break;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        Ok(format!("Results for “{query}” on {} (tab {}):\n{links}", engine.name, self.tab.unwrap_or_default()))
    }

    /// `tool` on element `target` of the current tab, then what changed.
    fn on(&mut self, target: &Target, tool: &str, mut args: Value) -> Done {
        let element = match target {
            Target::Number(n) => *n,
            named => view::resolve(named, &self.peek()?).map_err(|e| Failure(FAILED, e))?,
        };
        args["element"] = json!(element);
        self.act(tool, args)
    }

    /// `tool` on the current tab, then what changed.
    fn act(&mut self, tool: &str, mut args: Value) -> Done {
        args["tab"] = json!(self.tab()?);
        let done = self.text(tool, args)?;
        self.unseen |= self.quiet;
        Ok(if self.quiet { done.lines().next().unwrap_or_default().to_owned() } else { done })
    }

    fn snapshot(&mut self, changes: bool) -> Done {
        let changes = changes && !self.unseen;
        let page = self.text("snapshot", json!({ "tab": self.tab()?, "changes": changes }))?;
        self.unseen = false;
        Ok(page)
    }

    /// A whole snapshot the agent does not see, which leaves the base of `changes` as it was.
    fn peek(&mut self) -> Done {
        self.text("snapshot", json!({ "tab": self.tab()?, "remember": false }))
    }

    fn tab(&self) -> Result<u32, Failure> {
        self.pinned.or(self.tab).ok_or(Failure(FAILED, "No tab yet: run tarn open <url> first.".into()))
    }

    fn text(&mut self, tool: &str, args: Value) -> Done {
        match self.call(tool, args)? {
            mcp::Outcome::Text(text) => Ok(own_words(text)),
            _ => Err(Failure(FAILED, "Unexpected answer from Tarn.".into())),
        }
    }

    /// One tool call, paced to Tarn's rate limit, waiting as long as Tarn asks the user. Busy is
    /// retried for 2 s, as Tarn may not have seen the previous run's connection close yet, and a
    /// call the previous run left running is waited for until it must have ended.
    fn call(&mut self, tool: &str, args: Value) -> Result<mcp::Outcome, Failure> {
        let (mut rated, mut busy, start) = (false, 0, Instant::now());
        loop {
            self.pace();
            match self.send(tool, &args)? {
                mcp::Outcome::Error(e) if e == agent::RATE_LIMITED && !rated => {
                    rated = true;
                    std::thread::sleep(Duration::from_secs(1));
                }
                mcp::Outcome::Error(e) if e == agent::BUSY && busy < 10 => {
                    busy += 1;
                    std::thread::sleep(Duration::from_millis(200));
                }
                mcp::Outcome::Error(e) if e == agent::STILL_RUNNING && start.elapsed() < STILL_RUNNING_WAIT => {
                    std::thread::sleep(Duration::from_millis(500));
                }
                mcp::Outcome::Error(e) => return Err(self.failed(e)),
                outcome => return Ok(outcome),
            }
        }
    }

    fn pace(&mut self) {
        let now = Instant::now();
        while self.calls.front().is_some_and(|at| now.duration_since(*at) >= Duration::from_secs(1)) {
            self.calls.pop_front();
        }
        if self.calls.len() >= MAX_CALLS_PER_SECOND - 1
            && let Some(first) = self.calls.front()
        {
            std::thread::sleep(Duration::from_secs(1).saturating_sub(now.duration_since(*first)) + Duration::from_millis(20));
        }
        self.calls.push_back(Instant::now());
    }

    fn send(&mut self, tool: &str, args: &Value) -> Result<mcp::Outcome, Failure> {
        self.next += 1;
        let mut meta = json!({ mcp::CLIENT_KEY: { "name": self.name } });
        if let Some(token) = &self.token {
            meta[mcp::SESSION_KEY] = json!(token);
        }
        let request = json!({ "jsonrpc": "2.0", "id": self.next, "method": "tools/call", "params": { "name": tool, "arguments": args, "_meta": meta } });
        let lost = |_: std::io::Error| Failure(OFFLINE, agent::NOT_RUNNING.into());
        let mut line = String::new();
        if self.writer.write_all(format!("{request}\n").as_bytes()).and_then(|()| self.writer.flush()).is_err() {
            let _ = self.reader.by_ref().take(MAX_LINE_BYTES).read_line(&mut line);
            return if line.is_empty() { Err(Failure(OFFLINE, agent::NOT_RUNNING.into())) } else { Ok(outcome(&line)) };
        }
        loop {
            line.clear();
            if self.reader.by_ref().take(MAX_LINE_BYTES).read_line(&mut line).map_err(lost)? == 0 {
                return Err(Failure(OFFLINE, agent::NOT_RUNNING.into()));
            }
            if line.trim_end() != HEARTBEAT {
                break;
            }
        }
        Ok(outcome(&line))
    }

    fn failed(&mut self, error: String) -> Failure {
        let gone = [agent::STOPPED, agent::ENDED, agent::IDLE_ENDED, agent::OFF].contains(&error.as_str());
        if gone {
            self.token = None;
        }
        if gone || error.starts_with(agent::NO_TAB) {
            self.tab = None;
        }
        let code = if error == agent::OFF { OFFLINE } else { FAILED };
        Failure(code, commands(error))
    }
}

/// The session token and tab a run continues with. A new token is written before it is used, so
/// that of two first runs at once, both take the one that got there first.
fn claim(state: &Path) -> (String, Option<u32>, bool) {
    let read = || {
        let saved = std::fs::read_to_string(state).ok()?;
        let mut lines = saved.lines();
        let token = lines.next().filter(|t| t.len() == 32 && t.bytes().all(|b| b.is_ascii_hexdigit()))?.to_owned();
        Some((token, lines.next().and_then(|t| t.parse().ok()), lines.next() == Some("unseen")))
    };
    if let Some(saved) = read() {
        return saved;
    }
    let token = uuid::Uuid::new_v4().simple().to_string();
    match write_private(state, &format!("{token}\n\n")) {
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => read().unwrap_or((token, None, false)),
        _ => (token, None, false),
    }
}

/// Writes a new file only the user can read; an existing file or link there is an error.
fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    open.open(path)?.write_all(text.as_bytes())
}

/// What a `tools/call` answer line says.
fn outcome(line: &str) -> mcp::Outcome {
    let Ok(answer) = serde_json::from_str::<Value>(line) else { return mcp::Outcome::Error("Unexpected answer from Tarn.".into()) };
    if let Some(message) = answer["error"]["message"].as_str() {
        return mcp::Outcome::Error(message.to_owned());
    }
    let content = &answer["result"]["content"][0];
    let text = content["text"].as_str().unwrap_or_default().to_owned();
    match (answer["result"]["isError"].as_bool(), content["type"].as_str()) {
        (Some(true), _) => mcp::Outcome::Error(text),
        (_, Some("image")) => mcp::Outcome::Image(content["data"].as_str().unwrap_or_default().to_owned()),
        _ => mcp::Outcome::Text(text),
    }
}

/// `raw` with a scheme: `http` for this computer, `https` otherwise.
fn address(raw: &str) -> String {
    if raw.contains("://") || raw.starts_with("about:") {
        return raw.to_owned();
    }
    let local = ["localhost", "127.", "[::1]"].iter().any(|p| raw.starts_with(p));
    format!("{}://{raw}", if local { "http" } else { "https" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_get_a_scheme() {
        assert_eq!(address("example.com/a"), "https://example.com/a");
        assert_eq!(address("localhost:3000"), "http://localhost:3000");
        assert_eq!(address("http://x.test"), "http://x.test");
    }

    #[test]
    fn answers_become_outcomes() {
        let ok = mcp::result(&json!(1), false, &mcp::Outcome::Text("hi".into()));
        assert_eq!(outcome(&ok), mcp::Outcome::Text("hi".into()));
        let err = mcp::result(&json!(1), false, &mcp::Outcome::Error("no".into()));
        assert_eq!(outcome(&err), mcp::Outcome::Error("no".into()));
        let img = mcp::result(&json!(1), false, &mcp::Outcome::Image("iVBO".into()));
        assert_eq!(outcome(&img), mcp::Outcome::Image("iVBO".into()));
        assert_eq!(outcome(r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32602,"message":"bad"}}"#), mcp::Outcome::Error("bad".into()));
        assert!(matches!(outcome("nope"), mcp::Outcome::Error(_)));
    }

    #[cfg(unix)]
    mod over_the_socket {
        use super::*;

        use std::sync::mpsc::{Sender, channel};
        use std::sync::{Arc, Mutex};

        use crate::agent::control::{Choice, Controller, Ctx, Effect, Op, Page, Raw};

        struct Fake {
            ctl: Controller<u8, Sender<mcp::Outcome>>,
            tabs: Vec<Page<u8>>,
            asked: Vec<String>,
            scripts: Vec<String>,
            calls: Vec<&'static str>,
        }

        fn now() -> i64 {
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64
        }

        fn ctx(tabs: &[Page<u8>], now: i64) -> Ctx<'_, u8> {
            Ctx { enabled: true, localhost: true, now, tabs, profile_on: false, profile: None, tabs_on: false, yours: &[], lockdown: &|_| false }
        }

        /// Runs `effects` the way a shell would, answering every question with Allow Acting or Allow
        /// and every page op with a page that has a Sign in button and a link.
        fn shell(fake: &mut Fake, effects: Vec<Effect<u8, Sender<mcp::Outcome>>>) {
            let mut queue: VecDeque<_> = effects.into();
            while let Some(effect) = queue.pop_front() {
                let now = now();
                let tabs = fake.tabs.clone();
                let ctx = ctx(&tabs, now);
                let more = match effect {
                    Effect::Show(true) => {
                        let banner = fake.ctl.banner().unwrap();
                        fake.asked.push(banner.text);
                        let choice = if banner.buttons.iter().any(|b| b.1 == Choice::Act) { Choice::Act } else { Choice::Allow };
                        fake.ctl.answer(choice, banner.prompt, &ctx)
                    }
                    Effect::Reply(reply, outcome) => {
                        let _ = reply.send(outcome);
                        Vec::new()
                    }
                    Effect::Run { run, op, .. } => {
                        let raw = match op {
                            Op::Open(url) => {
                                let key = fake.tabs.len() as u8 + 1;
                                fake.tabs.push(Page { key, url: Some(url), title: "T".into() });
                                Raw::Opened(Some(key))
                            }
                            Op::Script(src) if src.contains("const MAX = ") => Raw::Script(
                                "Document: d1\nAddress: http://shop.test/\nTitle: T\nScrolled: 0 of 0\nElements:\n[1] button \"Sign in\"\n[2] link \"Rust\" -> https://www.rust-lang.org/".into(),
                            ),
                            Op::Script(src) if src.contains("document.readyState === 'complete'") => Raw::Script("1".into()),
                            Op::Script(src) => {
                                fake.scripts.push(src);
                                Raw::Script("ok".into())
                            }
                            _ => Raw::Done,
                        };
                        fake.ctl.raw(run, raw, &ctx)
                    }
                    _ => Vec::new(),
                };
                queue.extend(more);
            }
        }

        fn fake_tarn(dir: &Path) -> (engine::agent_socket::Server, Arc<Mutex<Fake>>) {
            let fake = Arc::new(Mutex::new(Fake { ctl: Controller::default(), tabs: Vec::new(), asked: Vec::new(), scripts: Vec::new(), calls: Vec::new() }));
            let shared = fake.clone();
            let server = engine::agent_socket::Server::start(dir, agent::FULL, move |conn, stream| {
                let reader = BufReader::new(stream.try_clone().unwrap());
                let _ = mcp::serve(reader, &stream, |client, session, tool| {
                    let (reply, answer) = channel();
                    {
                        let mut fake = shared.lock().unwrap();
                        let tabs = fake.tabs.clone();
                        let now = now();
                        let ctx = ctx(&tabs, now);
                        let name = tool.name();
                        let effects = fake.ctl.call(conn, client, session, tool, reply, &ctx);
                        let retried = [agent::RATE_LIMITED, agent::BUSY, agent::STILL_RUNNING];
                        if !effects.iter().any(|e| matches!(e, Effect::Reply(_, mcp::Outcome::Error(t)) if retried.contains(&t.as_str()))) {
                            fake.calls.push(name);
                        }
                        shell(&mut fake, effects);
                    }
                    loop {
                        if let Ok(outcome) = answer.recv_timeout(Duration::from_millis(20)) {
                            return outcome;
                        }
                        let mut fake = shared.lock().unwrap();
                        let tabs = fake.tabs.clone();
                        let effects = fake.ctl.tick(&ctx(&tabs, now()));
                        shell(&mut fake, effects);
                    }
                });
                let mut fake = shared.lock().unwrap();
                let effects = fake.ctl.closed(conn);
                shell(&mut fake, effects);
            })
            .unwrap();
            (server, fake)
        }

        #[test]
        fn separate_runs_share_the_session_the_user_approved_once() {
            let dir = tempfile::tempdir().unwrap();
            let (server, fake) = fake_tarn(dir.path());
            let run = |line: &str| main(&view::words(line).unwrap(), dir.path());
            assert_eq!(run("--as Tester open shop.test"), 0);
            assert_eq!(fake.lock().unwrap().asked.len(), 2, "the agent and the site: {:?}", fake.lock().unwrap().asked);
            assert!(fake.lock().unwrap().asked[0].contains("“Tester”"));
            assert!(fake.lock().unwrap().ctl.active(), "the session outlives the run");
            let saved = std::fs::read_to_string(dir.path().join(STATE)).unwrap();
            assert!(saved.ends_with("\n1\n"), "{saved}");
            assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(dir.path().join(STATE)).unwrap().permissions()) & 0o777, 0o600);

            std::fs::set_permissions(dir.path().join(STATE), std::os::unix::fs::PermissionsExt::from_mode(0o644)).unwrap();
            assert_eq!(run("-t 7 tabs"), 0, "-t names a tab for one run");
            assert!(std::fs::read_to_string(dir.path().join(STATE)).unwrap().ends_with("\n1\n"));
            assert_eq!(
                std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(dir.path().join(STATE)).unwrap().permissions()) & 0o777,
                0o600,
                "rewritten private"
            );
            assert_eq!(fake.lock().unwrap().calls, ["tab_open", "tabs_list"], "opening a page shows it in the same call");
            assert_eq!(run("click 1"), 0);
            assert_eq!(fake.lock().unwrap().calls[2..], ["click"], "a click answers with what changed");
            assert_eq!(run("click 'sign in'"), 0);
            assert_eq!(run("do 'snap; links --match rust; read --match x'"), 0);
            assert_eq!(run("-q fill 'sign in' Ada 2 true"), 0);
            assert!(fake.lock().unwrap().scripts.last().unwrap().contains("act = { kind: 'fill', fields: [[1, \"Ada\"], [2, \"true\"]], submit: false };"));
            assert!(std::fs::read_to_string(dir.path().join(STATE)).unwrap().ends_with("\nunseen\n"), "a quiet action leaves its change unseen");
            assert_eq!(run("-q hover link:Rust"), 0);
            assert!(
                fake.lock().unwrap().scripts.last().unwrap().starts_with("if (!(location.origin")
                    && fake.lock().unwrap().scripts.last().unwrap().contains("const target = 2,")
            );
            assert!(fake.lock().unwrap().scripts.last().unwrap().contains("act = { kind: 'hover' };"));
            assert_eq!(fake.lock().unwrap().asked.len(), 2, "no new question in later runs");

            assert_eq!(run("stop"), 0);
            assert!(!fake.lock().unwrap().ctl.active() && !dir.path().join(STATE).exists());
            assert_eq!(run("click 1"), 1, "no tab once the session ended");
            server.stop();
        }
    }

    #[test]
    fn without_tarn_a_command_says_so_and_exits_3() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(main(&["tabs".into()], dir.path()), OFFLINE);
        assert_eq!(main(&["stop".into()], dir.path()), 0, "nothing to stop");
        assert_eq!(main(&["do".into(), "tabs; frob".into()], dir.path()), USAGE, "a script is checked before anything runs");
        assert!(!dir.path().join(STATE).exists());
    }
}
