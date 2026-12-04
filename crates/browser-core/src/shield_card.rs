// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use shield::ShieldLevel;

pub const W: u32 = 360;
pub const H: u32 = 216;
const FONT: &str = "Helvetica Neue, Helvetica, Arial, sans-serif";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub name: String,
    pub level: ShieldLevel,
    pub seed: i64,
    pub since: Option<String>,
    pub days: Option<i64>,
    pub counters: [(&'static str, i64); 3],
    pub stamps: Vec<String>,
    pub week: Vec<store::ShieldDay>,
    pub sites: Vec<(String, i64)>,
}

const DAY_MS: i64 = 86_400_000;

/// A new file `file` in a directory only its owner can open; the earlier exports of this run go,
/// so at most one copy of what was shared stays behind.
pub fn export_path(file: &str) -> std::io::Result<PathBuf> {
    static EXPORTS: AtomicU64 = AtomicU64::new(0);
    let n = EXPORTS.fetch_add(1, Ordering::Relaxed);
    let prefix = format!("tarn-card-{}-", std::process::id());
    if let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let earlier = name.to_str().and_then(|n| n.strip_prefix(&prefix)).and_then(|k| k.parse::<u64>().ok()).is_some_and(|k| k < n);
            if earlier {
                std::fs::remove_dir_all(entry.path()).ok();
            }
        }
    }
    let dir = std::env::temp_dir().join(format!("{prefix}{n}"));
    #[cfg(unix)]
    let builder = {
        let mut builder = std::fs::DirBuilder::new();
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder
    };
    #[cfg(not(unix))]
    let builder = std::fs::DirBuilder::new();
    builder.create(&dir)?;
    Ok(dir.join(file))
}

pub fn date(ms: i64) -> String {
    let days = ms.div_euclid(DAY_MS) + 719_468;
    let era = days.div_euclid(146_097);
    let doe = days - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

pub fn read(store: &store::Store, profile_id: store::Id, private: bool, name: String, now: i64) -> Option<Card> {
    let profile = store.profile(profile_id).ok()?;
    let stats = store.shield_stats(profile_id).ok()?;
    let created = (!private && stats.created_at > 0).then_some(stats.created_at);
    let year = |ms: i64| date(ms).get(..4).and_then(|y| y.parse::<i64>().ok());
    let total = stats.tracking_params + stats.https_upgrades + stats.local_blocked;
    Some(Card {
        name,
        level: profile.shield_level,
        seed: stats.seed,
        since: created.map(|c| long_date(&date(c))),
        days: created.map(|c| (now - c).max(0) / DAY_MS + 1),
        counters: [
            ("Tracking parameters removed", stats.tracking_params),
            ("Pages upgraded to HTTPS", stats.https_upgrades),
            ("Local network visits blocked", stats.local_blocked),
        ],
        stamps: stamps(created.and_then(year), year(now).unwrap_or_default(), total),
        week: store.shield_week(profile_id).unwrap_or_default(),
        sites: store.shield_sites(profile_id, 5).unwrap_or_default(),
    })
}

pub fn sites_empty(store: &store::Store) -> &'static str {
    if crate::prefs::SHIELD_SITES.on(store) {
        "Sites show here once Shield has stopped something on them."
    } else {
        "Remember which sites Shield protected is off in Settings › Protection › Blocking."
    }
}

pub fn day_totals(week: &[store::ShieldDay]) -> Vec<(&'static str, i64)> {
    const DAYS: [&str; 7] = ["M", "T", "W", "T", "F", "S", "S"];
    week.iter()
        .map(|d| {
            let total = [d.tracking_params, d.https_upgrades, d.local_blocked, d.listed_stopped, d.popups_blocked, d.chromium_requests]
                .iter()
                .map(|n| (*n).max(0))
                .sum();
            (weekday(&d.day).map_or("", |w| DAYS[w]), total)
        })
        .collect()
}

fn weekday(iso: &str) -> Option<usize> {
    let mut parts = iso.splitn(3, '-').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
    let (y, m) = if m <= 2 { (y - 1, m + 12) } else { (y, m) };
    let days = 365 * y + y / 4 - y / 100 + y / 400 + (153 * (m - 3) + 2) / 5 + d - 307;
    Some(days.rem_euclid(7) as usize)
}

pub fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn days_text(days: i64) -> String {
    format!("{} {}", thousands(days.max(0) as u64), if days == 1 { "day" } else { "days" })
}

pub fn protected_text(days: i64, since: &str) -> String {
    if days <= 1 { "Protected since today".to_owned() } else { format!("Protected for {} · since {since}", days_text(days)) }
}

pub const SHORT: [(&str, &str); 3] = [("Parameters", "removed"), ("HTTPS", "upgrades"), ("Local visits", "blocked")];
pub const NUMBERS: [&str; 3] = ["parameters removed", "HTTPS upgrades", "local visits blocked"];

pub fn motto(level: ShieldLevel) -> (&'static str, &'static str) {
    match level {
        ShieldLevel::Standard => ("Standard", "Trackers blocked, links cleaned"),
        ShieldLevel::Strict => ("Strict", "No cross-site referrers"),
        ShieldLevel::Lockdown => ("Lockdown", "No scripts, nothing kept"),
    }
}

pub fn site_level_line(site: Option<ShieldLevel>, profile: ShieldLevel) -> String {
    match site {
        Some(level) => format!("{}.", motto(level).1),
        None => {
            let (name, meaning) = motto(profile);
            format!("Follows the profile: {name} — {}.", meaning.to_lowercase())
        }
    }
}

pub fn stopped_chip(stopped: i64) -> Option<String> {
    (stopped > 0).then(|| thousands(stopped.unsigned_abs()))
}

pub fn site_shield_line(site: Option<ShieldLevel>, profile: ShieldLevel, stopped: i64) -> String {
    match stopped_chip(stopped) {
        Some(count) => format!("{count} stopped here. {}", site_level_line(site, profile)),
        None => site_level_line(site, profile),
    }
}

pub fn stamps(created_year: Option<i64>, this_year: i64, total: i64) -> Vec<String> {
    let mut out: Vec<String> = created_year.map(|y| (y..=this_year).map(|y| y.to_string()).collect()).unwrap_or_default();
    out.extend([(100, "100"), (1_000, "1K"), (10_000, "10K")].into_iter().filter(|(n, _)| total >= *n).map(|(_, l)| format!("{l} ✓")));
    out
}

pub fn long_date(iso: &str) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let mut parts = iso.splitn(3, '-').map(|p| p.parse::<usize>().ok());
    match (parts.next().flatten(), parts.next().flatten(), parts.next().flatten()) {
        (Some(year), Some(month @ 1..=12), Some(day)) => format!("{day} {} {year}", MONTHS[month - 1]),
        _ => iso.to_owned(),
    }
}

struct Draw(u64);

impl Draw {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: u64) -> u32 {
        (self.next() % n) as u32
    }
}

pub struct Scene {
    pub sky: &'static str,
    pub glow: &'static str,
    pub far: &'static str,
    pub far_low: &'static str,
    pub snow: &'static str,
    pub band: &'static str,
    pub near: &'static str,
    pub lake: &'static str,
    pub deep: &'static str,
    pub shallow: &'static str,
    pub ink: &'static str,
    pub dark: bool,
}

const DAWN: Scene = Scene {
    sky: "#F7E9DD",
    glow: "#D9CCE0",
    far: "#7F86A8",
    far_low: "#A9ADC8",
    snow: "#FBF6F6",
    band: "#465272",
    near: "#BCC0D6",
    lake: "#2C86C8",
    deep: "#0E4C82",
    shallow: "#6DB8E6",
    ink: "#1E2440",
    dark: false,
};

const NIGHT: Scene = Scene {
    sky: "#06121F",
    glow: "#143A60",
    far: "#1D3150",
    far_low: "#2D4A70",
    snow: "#93ABCF",
    band: "#0F2038",
    near: "#304C74",
    lake: "#15609B",
    deep: "#04162A",
    shallow: "#2E8BCB",
    ink: "#EAF3FB",
    dark: true,
};

pub fn scene(dark: bool) -> &'static Scene {
    if dark { &NIGHT } else { &DAWN }
}

const LAKE: u32 = 112;
pub const RIDGES: (u32, u32) = (88, 48);

fn behind_labels(x: u32, y: u32) -> bool {
    x < 300 && (16..72).contains(&y)
}

/// The name, level and promise sit left of the first value and above the second.
const LABELS: (u32, u32) = (262, 72);

type Point = (f32, f32);

fn quad((a, c, b): (Point, Point, Point), t: f32) -> Point {
    let u = 1. - t;
    (u * u * a.0 + 2. * u * t * c.0 + t * t * b.0, u * u * a.1 + 2. * u * t * c.1 + t * t * b.1)
}

fn clear_of_labels(curve: (Point, Point, Point)) -> bool {
    (0..=64).map(|i| quad(curve, i as f32 / 64.)).all(|(x, y)| x >= LABELS.0 as f32 || y >= LABELS.1 as f32)
}

/// The far ridge from the left edge up to the left peak, and on to the main peak.
fn ridge((lx, ly): (u32, u32), (px, py): (u32, u32), deep: u32) -> [(Point, Point, Point); 2] {
    let p = |x: u32, y: u32| (x as f32, y as f32);
    [(p(0, ly + 22), p(lx / 2, ly + 8), p(lx, ly)), (p(lx, ly), p((lx + px) / 2, ly.max(py) + deep), p(px, py))]
}

fn sky(s: &Scene, draw: &mut Draw, (px, py): (u32, u32), ly: u32) -> String {
    let mut out = format!(
        r##"<defs><linearGradient id="sky" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{}"/><stop offset="1" stop-color="{}"/></linearGradient><linearGradient id="far" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{}"/><stop offset="1" stop-color="{}"/></linearGradient><linearGradient id="lake" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{}"/><stop offset="1" stop-color="{}"/></linearGradient><linearGradient id="aurora" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#62E6C4" stop-opacity="0"/><stop offset="1" stop-color="#62E6C4" stop-opacity="0.28"/></linearGradient><linearGradient id="fade" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="black" stop-opacity="0"/><stop offset="1" stop-color="black" stop-opacity="0.28"/></linearGradient></defs><rect width="{W}" height="{H}" fill="url(#sky)"/>"##,
        s.sky, s.glow, s.far, s.far_low, s.lake, s.deep
    );
    if s.dark {
        for _ in 0..30 {
            let (x, y) = (8 + draw.below(344), 6 + draw.below(70));
            let (r, o) = (["0.6", "0.8", "1.1"][draw.below(3) as usize], 35 + draw.below(55));
            if behind_labels(x, y) {
                continue;
            }
            let _ = write!(out, r#"<circle cx="{x}" cy="{y}" r="{r}" fill="white" fill-opacity="0.{o}"/>"#);
        }
        let _ =
            write!(out, r#"<path d="M0 {} Q80 {} 170 {} Q250 {} 360 {} V{} H0 Z" fill="url(#aurora)"/>"#, ly + 4, ly - 36, ly - 14, ly + 6, py - 14, ly + 26);
        let mx = px.clamp(LABELS.0 + 20, 300);
        let _ = write!(out, r#"<circle cx="{mx}" cy="34" r="10" fill="{}"/><circle cx="{}" cy="30.5" r="9" fill="{}"/>"#, s.ink, mx + 4, s.sky);
    } else {
        let (sx, sy) = ((px + 40).min(330), py + 14);
        let _ = write!(
            out,
            r#"<circle cx="{sx}" cy="{sy}" r="30" fill="white" fill-opacity="0.35"/><circle cx="{sx}" cy="{sy}" r="18" fill="white" fill-opacity="0.55"/>"#
        );
    }
    out
}

pub fn landscape(seed: i64, dark: bool) -> (&'static Scene, String, String) {
    let (s, sky, far, near) = parts(seed, dark);
    (s, sky + &far, near)
}

fn parts(seed: i64, dark: bool) -> (&'static Scene, String, String, String) {
    let mut draw = Draw(seed as u64);
    let s = scene(dark);
    let (px, mut py) = (LABELS.0 + draw.below(56), 40 + draw.below(20));
    let (lx, mut ly) = (96 + draw.below(70), 64 + draw.below(14));
    let (deep, edge, band) = (18 + draw.below(10), 76 + draw.below(14), 92 + draw.below(8));
    while !clear_of_labels(ridge((lx, ly), (px, py), deep)[0]) {
        ly += 2;
    }
    while !clear_of_labels(ridge((lx, ly), (px, py), deep)[1]) {
        py += 2;
    }
    let cut = ly.max(py) + deep;
    let (left, right) = (124 + draw.below(30), 206 + draw.below(30));
    let l = LAKE;
    let sky = sky(s, &mut draw, (px, py), ly);
    let mut far = String::new();
    let _ = write!(
        far,
        r#"<path d="M0 {y0} Q{c0} {c0y} {lx} {ly} Q{dip} {cut} {px} {py} Q{c1} {c1y} 360 {edge} V{l} H0 Z" fill="url(#far)"/>"#,
        y0 = ly + 22,
        c0 = lx / 2,
        c0y = ly + 8,
        dip = (lx + px) / 2,
        c1 = px + 36,
        c1y = py + 22
    );
    let _ = write!(
        far,
        r#"<path d="M{px} {py} Q{} {} {} {} Q{} {} {} {} Q{} {} {px} {py} Z" fill="{}"/>"#,
        px + 30,
        py + 16,
        px + 64,
        py + 38,
        px + 28,
        py + 30,
        px + 8,
        py + 32,
        px + 4,
        py + 14,
        s.snow
    );
    let _ = write!(far, r#"<path d="M{lx} {ly} Q{} {} {} {} Q{} {} {lx} {ly} Z" fill="{}"/>"#, lx + 18, ly + 10, lx + 34, ly + 22, lx + 14, ly + 18, s.snow);
    let _ = write!(far, r#"<path d="M0 {} Q90 {band} 180 96 Q270 94 360 {l} V{} H0 Z" fill="{}"/>"#, l + 2, l + 10, s.band);
    let _ = write!(far, r#"<rect y="{l}" width="360" height="{}" fill="url(#lake)"/>"#, H - l);
    let _ = write!(
        far,
        r#"<path d="M0 {l} H360 V{} Q270 {} 180 {} Q90 {} 0 {} Z" fill="{}" fill-opacity="0.75"/>"#,
        l + 9,
        l + 14,
        l + 9,
        l + 5,
        l + 12,
        s.shallow
    );
    for (x, y, w) in [(40, l + 18, 46), (210, l + 17, 60), (120, l + 20, 30), (286, l + 20, 34)] {
        let _ = write!(far, r#"<path d="M{x} {y} h{w}" stroke="white" stroke-opacity="0.14" stroke-linecap="round"/>"#);
    }
    let near = format!(
        r#"<path d="M0 94 Q{} 90 {} {} Q{} {} {left} {} Q70 {} 0 {} Z" fill="{fill}"/><path d="M360 90 Q{} 94 {} {} Q{} {} {right} {} Q290 {} 360 {} Z" fill="{fill}"/>"#,
        left / 2,
        left - 34,
        l - 4,
        left - 18,
        l + 6,
        l + 8,
        l + 10,
        l + 16,
        (360 + right) / 2,
        right + 34,
        l - 6,
        right + 16,
        l + 4,
        l + 8,
        l + 10,
        l + 14,
        fill = s.near,
    );
    (s, sky, far, near)
}

fn escape(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '&' => "&amp;".to_owned(),
            '<' => "&lt;".to_owned(),
            '>' => "&gt;".to_owned(),
            '"' => "&quot;".to_owned(),
            c if c.is_control() => String::new(),
            c => c.to_string(),
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub x: u32,
    pub y: u32,
    pub anchor: &'static str,
    pub size: f32,
    pub weight: u32,
    pub fill: &'static str,
    pub opacity: f32,
    pub rotate: i32,
    pub text: String,
}

type Font = (&'static str, f32, u32, &'static str, f32);

fn text(out: &mut Vec<Label>, (x, y): (u32, u32), (anchor, size, weight, fill, opacity): Font, body: &str) {
    out.push(Label { x, y, anchor, size, weight, fill, opacity, rotate: 0, text: body.to_owned() });
}

fn labels_svg(labels: &[Label]) -> String {
    let mut out = String::new();
    for l in labels {
        let turn = if l.rotate == 0 { String::new() } else { format!(r#" transform="rotate({} {} {})""#, l.rotate, l.x, l.y - 4) };
        let _ = write!(
            out,
            r#"<text x="{}" y="{}"{turn} text-anchor="{}" font-family="{FONT}" font-size="{}" font-weight="{}" fill="{}" fill-opacity="{}">{}</text>"#,
            l.x,
            l.y,
            l.anchor,
            l.size,
            l.weight,
            l.fill,
            l.opacity,
            escape(&l.text)
        );
    }
    out
}

pub fn tint(level: ShieldLevel, dark: bool) -> (&'static str, u32) {
    match (level, dark) {
        (ShieldLevel::Standard, false) => ("#4C5D75", 60),
        (ShieldLevel::Standard, true) => ("#B7BCCC", 60),
        (ShieldLevel::Strict, false) => ("#1567A3", 42),
        (ShieldLevel::Strict, true) => ("#8ED1F7", 42),
        (ShieldLevel::Lockdown, false) => ("#9A5A0E", 64),
        (ShieldLevel::Lockdown, true) => ("#F2C14E", 64),
    }
}

pub fn face(sky: &str, body: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}"><defs><clipPath id="card"><rect width="{W}" height="{H}" rx="18"/></clipPath></defs><g clip-path="url(#card)"><rect width="{W}" height="{H}" fill="{sky}"/>{body}</g></svg>"#
    )
}

pub fn front_svg(card: &Card, near: bool, dark: bool) -> String {
    let (sky, shapes, labels) = front(card, near, dark);
    face(sky, &(shapes + &labels_svg(&labels)))
}

pub fn back_svg(card: &Card, dark: bool) -> String {
    let (sky, shapes, labels) = back(card, dark);
    face(sky, &(shapes + &labels_svg(&labels)))
}

const SHIELD: &str = "M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z";

fn level_marks(level: ShieldLevel) -> &'static str {
    match level {
        ShieldLevel::Standard => "M12 12h.01",
        ShieldLevel::Strict => "M9 12h6",
        ShieldLevel::Lockdown => "M9 10h6M9 14h6",
    }
}

pub fn front(card: &Card, near: bool, dark: bool) -> (&'static str, String, Vec<Label>) {
    let (s, mut out, ridges) = landscape(card.seed, dark);
    let mut labels = Vec::new();
    if near {
        out.push_str(&ridges);
    }
    let _ = write!(
        out,
        r#"<rect y="150" width="{W}" height="{}" fill="url(#fade)"/><path d="M20 190 H340" stroke="white" stroke-opacity="0.16"/><g transform="translate(318 18) scale(0.92)" fill="none" stroke="{}" stroke-opacity="0.8" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="{SHIELD}"/><path d="{}"/></g>"#,
        H - 150,
        s.ink,
        level_marks(card.level)
    );
    let mut name: String = card.name.chars().take(22).collect();
    if card.name.chars().count() > 22 {
        name.push('…');
    }
    let (level, promise) = motto(card.level);
    let (color, pill) = tint(card.level, s.dark);
    text(&mut labels, (20, 38), ("start", 20., 700, s.ink, 1.), &name);
    let _ = write!(out, r#"<rect x="20" y="49" width="{pill}" height="18" rx="9" fill="{color}"/>"#);
    text(&mut labels, (20 + pill / 2, 62), ("middle", 11., 600, s.sky, 1.), level);
    text(&mut labels, (20 + pill + 7, 62), ("start", 11., 400, s.ink, 0.72), promise);
    for (ix, ((_, n), (first, second))) in card.counters.iter().zip(SHORT).enumerate() {
        let x = 20 + ix as u32 * 112;
        let count = thousands((*n).max(0) as u64);
        text(&mut labels, (x, 154), ("start", if count.len() > 6 { 16. } else { 24. }, 700, "white", if *n > 0 { 1. } else { 0.45 }), &count);
        text(&mut labels, (x, 168), ("start", 10.5, 400, "#CFE8F8", 0.85), first);
        text(&mut labels, (x, 180), ("start", 10.5, 400, "#CFE8F8", 0.85), second);
    }
    if let (Some(days), Some(since)) = (card.days, &card.since) {
        text(&mut labels, (20, 204), ("start", 11., 400, "white", 0.8), &protected_text(days, since));
    }
    text(&mut labels, (340, 204), ("end", 9., 700, "white", 0.6), "TARN SHIELD");
    (s.sky, out, labels)
}

pub fn back(card: &Card, dark: bool) -> (&'static str, String, Vec<Label>) {
    let mut labels = Vec::new();
    const TILTS: [i32; 5] = [-9, 6, -4, 10, -7];
    let (s, sky, far, near) = parts(card.seed, dark);
    let mut out = format!(r#"{sky}<g transform="translate(0 120) scale(1 0.5)">{far}{near}</g>"#);
    let total: i64 = card.counters.iter().map(|(_, n)| (*n).max(0)).sum();
    let (color, _) = tint(card.level, s.dark);
    text(&mut labels, (20, 36), ("start", 15., 700, s.ink, 1.), "Stamps");
    text(&mut labels, (340, 36), ("end", 11., 400, s.ink, 0.7), &format!("{} protected", thousands(total as u64)));
    let shown = &card.stamps[card.stamps.len().saturating_sub(10)..];
    for (ix, stamp) in shown.iter().enumerate() {
        let (x, y) = (52 + ix as u32 % 5 * 64, 74 + ix as u32 / 5 * 48);
        let _ = write!(
            out,
            r#"<g transform="rotate({} {x} {y})"><circle cx="{x}" cy="{y}" r="21" fill="{}" stroke="{color}" stroke-width="1.6" stroke-dasharray="3 2.5"/><circle cx="{x}" cy="{y}" r="16.5" fill="none" stroke="{color}" stroke-opacity="0.5" stroke-width="0.8"/></g>"#,
            TILTS[ix % 5],
            s.sky,
        );
        labels.push(Label { x, y: y + 4, anchor: "middle", size: 11., weight: 700, fill: color, opacity: 1., rotate: TILTS[ix % 5], text: stamp.clone() });
    }
    if shown.is_empty() {
        text(&mut labels, (180, 100), ("middle", 12., 400, s.ink, 0.55), "No stamps yet");
    }
    let next = [(100, "100"), (1_000, "1K"), (10_000, "10K")].into_iter().find(|(n, _)| total < *n);
    let (note, part) = match next {
        Some((n, label)) => (format!("{} more to the {label} stamp", thousands((n - total) as u64)), total as f32 / n as f32),
        None => ("Every milestone reached".to_owned(), 1.),
    };
    text(&mut labels, (20, 196), ("start", 10.5, 400, "white", 0.85), &note);
    let _ = write!(
        out,
        r#"<rect x="20" y="202" width="320" height="4" rx="2" fill="white" fill-opacity="0.2"/><rect x="20" y="202" width="{:.1}" height="4" rx="2" fill="white"/>"#,
        (320. * part).max(4.)
    );
    (s.sky, out, labels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_pop_up_counts_what_shield_stopped_only_once_it_stopped_something() {
        assert_eq!(stopped_chip(0), None);
        assert_eq!(stopped_chip(-3), None);
        assert_eq!(stopped_chip(1_280).as_deref(), Some("1,280"));
        assert_eq!(site_shield_line(Some(ShieldLevel::Standard), ShieldLevel::Strict, 128), "128 stopped here. Trackers blocked, links cleaned.");
        assert_eq!(site_shield_line(None, ShieldLevel::Strict, 0), "Follows the profile: Strict — no cross-site referrers.");
    }

    #[cfg(unix)]
    #[test]
    fn an_export_lands_in_a_new_directory_only_its_owner_can_open() {
        use std::os::unix::fs::PermissionsExt;
        let path = export_path("card.png").unwrap();
        let dir = path.parent().unwrap();
        assert_eq!(std::fs::metadata(dir).unwrap().permissions().mode() & 0o777, 0o700);
        std::fs::write(&path, "notes").unwrap();
        let next = export_path("card.png").unwrap();
        assert!(!dir.exists(), "an earlier export goes with the next");
        std::fs::remove_dir(next.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_site_line_names_the_level_it_follows() {
        assert_eq!(site_level_line(None, ShieldLevel::Standard), "Follows the profile: Standard — trackers blocked, links cleaned.");
        assert_eq!(site_level_line(Some(ShieldLevel::Lockdown), ShieldLevel::Standard), "No scripts, nothing kept.");
    }

    fn card(name: &str) -> Card {
        Card {
            name: name.to_owned(),
            level: ShieldLevel::Strict,
            seed: 42,
            since: Some("2026-01-02".into()),
            days: Some(316),
            counters: [("Tracking parameters removed", 12), ("Pages upgraded to HTTPS", 3), ("Local network visits blocked", 0)],
            stamps: stamps(Some(2025), 2026, 150),
            week: Vec::new(),
            sites: Vec::new(),
        }
    }

    #[test]
    fn the_seed_shapes_the_ridges_and_the_theme_picks_dawn_or_night() {
        assert_eq!(landscape(7, false).1, landscape(7, false).1);
        assert_ne!(landscape(7, false).1, landscape(8, false).1);
        assert_ne!(landscape(7, false).2, landscape(8, false).2);
        let (dawn, night) = (landscape(7, false), landscape(7, true));
        assert!(!dawn.0.dark && night.0.dark && dawn.0.sky != night.0.sky);
        let shapes = |svg: &str| svg.split(r#" d=""#).skip(1).map(|d| d.split('"').next().unwrap_or_default().to_owned()).collect::<Vec<_>>();
        assert!(!shapes(&dawn.2).is_empty() && shapes(&dawn.2) == shapes(&night.2), "dawn and night share the near ridge's shape");
        assert!(night.1.contains("url(#aurora)") && !dawn.1.contains("url(#aurora)"));
        let front = front_svg(&card("Personal"), true, true);
        assert!(front.contains("TARN SHIELD") && front.contains("M9 12h6"));
        assert!(front_svg(&Card { level: ShieldLevel::Lockdown, ..card("Personal") }, true, true).contains("M9 10h6M9 14h6"));
        let back = back_svg(&card("Personal"), false);
        assert!(back.contains("Stamps") && back.matches(r#"fill="url(#sky)""#).count() == 1);
    }

    #[test]
    fn no_star_sits_behind_the_name_or_the_level() {
        for seed in 0..64 {
            let sky = landscape(seed, true).1;
            for star in sky.split(r#"<circle cx=""#).skip(1).filter(|c| c.contains(r#"fill="white""#)) {
                let num = |key: &str| star.split(key).nth(1).and_then(|v| v.split('"').next()).and_then(|v| v.parse::<u32>().ok());
                if let (Some(x), Some(y)) = (star.split('"').next().and_then(|v| v.parse::<u32>().ok()), num(r#"cy=""#)) {
                    assert!(!behind_labels(x, y), "seed {seed}: star at {x},{y}");
                }
            }
        }
    }

    #[test]
    fn no_ridge_sun_moon_or_wave_sits_behind_a_label() {
        const COUNTERS_TOP: u32 = 136;
        for seed in 0..512 {
            for dark in [false, true] {
                let (_, sky, far, _) = parts(seed, dark);
                let outline = far.split('"').nth(1).unwrap();
                let n: Vec<u32> = outline.split(|c: char| !c.is_ascii_digit()).filter_map(|v| v.parse().ok()).collect();
                let deep = n[7] - n[5].max(n[9]);
                assert_eq!(&n[..10], &[0, n[5] + 22, n[4] / 2, n[5] + 8, n[4], n[5], (n[4] + n[8]) / 2, n[7], n[8], n[9]]);
                assert!(ridge((n[4], n[5]), (n[8], n[9]), deep).into_iter().all(clear_of_labels), "seed {seed}: {outline}");
                for circle in sky.split("<circle ").skip(1) {
                    let num = |key: &str| circle.split(key).nth(1).and_then(|v| v.split('"').next()).and_then(|v| v.parse::<f32>().ok()).unwrap();
                    let (x, y, r) = (num(r#"cx=""#), num(r#"cy=""#), num(r#" r=""#));
                    assert!(r < 5. || x - r >= LABELS.0 as f32 || y - r >= LABELS.1 as f32, "seed {seed}: circle at {x},{y}");
                }
                for wave in far.split("<path ").filter(|p| p.contains(r#"stroke-opacity="0.14""#)) {
                    let y: u32 = wave.split(' ').nth(1).and_then(|v| v.parse().ok()).unwrap();
                    assert!(y + 1 < COUNTERS_TOP, "wave at {y}");
                }
            }
        }
        assert!(!clear_of_labels(((0., 90.), (100., 40.), (200., 90.))));
    }

    #[test]
    fn the_card_escapes_its_text_and_fits_a_private_profile_and_many_stamps() {
        let svg = front_svg(&card("<script>&\"x\u{7}"), true, false);
        assert!(svg.contains("&lt;script&gt;&amp;&quot;x<") && !svg.contains('\u{7}'));
        let private = Card { since: None, days: None, stamps: Vec::new(), ..card("Private") };
        assert!(!front_svg(&private, true, false).contains("Protected for") && back_svg(&private, true).contains("No stamps yet"));
        let old = Card { stamps: stamps(Some(2012), 2026, 20_000), counters: [("", 1_234_567), ("", 0), ("", 0)], ..card("A name far too long for the card") };
        let (front, back) = (front_svg(&old, true, true), back_svg(&old, false));
        assert!(front.contains(r#"font-size="16""#) && front.contains("A name far too long fo…"));
        assert_eq!(back.matches("<g transform=\"rotate").count(), 10);
        assert!(back.contains("10K ✓") && !back.contains(">2012<") && back.contains("Every milestone reached"));
    }

    #[test]
    fn a_profile_reads_its_card_and_a_private_one_shows_no_dates() {
        let dir = tempfile::tempdir().unwrap();
        let store = store::Store::open(dir.path()).unwrap();
        let profile = store.create_profile("Personal", "u", false).unwrap();
        let card = read(&store, profile.id, false, "Personal".into(), crate::now()).unwrap();
        assert_eq!((card.name.as_str(), card.days), ("Personal", Some(1)));
        assert!(card.since.is_some() && card.stamps.len() == 1);
        let private = read(&store, profile.id, true, "Private".into(), crate::now()).unwrap();
        assert!(private.since.is_none() && private.days.is_none() && private.stamps.is_empty());
        assert_eq!(date(0), "1970-01-01");
        assert_eq!(date(951_782_400_000), "2000-02-29");
        assert_eq!(date(1_794_441_600_000), "2026-11-12");
    }

    #[test]
    fn the_week_sums_each_day_under_its_initial() {
        assert_eq!((weekday("2026-11-16"), weekday("2026-11-22"), weekday("2000-02-29"), weekday("bad")), (Some(0), Some(6), Some(1), None));
        let day = |day: &str, n| store::ShieldDay {
            day: day.into(),
            tracking_params: n,
            https_upgrades: 1,
            local_blocked: 0,
            listed_stopped: 2,
            popups_blocked: -5,
            chromium_requests: 1,
        };
        assert_eq!(day_totals(&[day("2026-11-16", 10), day("2026-11-20", 0)]), [("M", 14), ("F", 4)]);
    }

    #[test]
    fn numbers_days_dates_and_stamps_read_naturally() {
        assert_eq!(thousands(1_234_567), "1,234,567");
        assert_eq!(days_text(1), "1 day");
        assert_eq!(days_text(1200), "1,200 days");
        assert_eq!(protected_text(1, "18 Nov 2026"), "Protected since today");
        assert_eq!(protected_text(2, "17 Nov 2026"), "Protected for 2 days · since 17 Nov 2026");
        assert_eq!(long_date("2025-03-02"), "2 Mar 2025");
        assert_eq!(long_date("bad"), "bad");
        assert_eq!(stamps(Some(2024), 2026, 0), ["2024", "2025", "2026"]);
        assert_eq!(stamps(None, 2026, 1_500), ["100 ✓", "1K ✓"]);
    }
}
