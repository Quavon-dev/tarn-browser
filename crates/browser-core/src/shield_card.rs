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
pub struct Stamp {
    pub text: String,
    pub caption: Option<&'static str>,
    pub earned: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub name: String,
    pub level: ShieldLevel,
    pub seed: i64,
    pub since: Option<String>,
    pub days: Option<i64>,
    pub counters: [(&'static str, i64); 3],
    pub stamps: [Stamp; 4],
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
    let local = |ms: i64| store.local_date(ms).unwrap_or_else(|_| date(ms));
    Some(Card {
        week: store.shield_week(profile_id).unwrap_or_default(),
        sites: store.shield_sites(profile_id, 5).unwrap_or_default(),
        ..from_stats(name, profile.shield_level, stats, private, now, local)
    })
}

fn from_stats(name: String, level: ShieldLevel, stats: store::ShieldStats, private: bool, now: i64, local: impl Fn(i64) -> String) -> Card {
    let created = (!private && stats.created_at > 0).then_some(stats.created_at);
    let total = [stats.tracking_params, stats.https_upgrades, stats.local_blocked].iter().map(|n| (*n).max(0)).sum();
    let (first, today) = (created.map(&local), local(now));
    Card {
        name,
        level,
        seed: stats.seed,
        since: first.as_deref().map(long_date),
        days: first.as_deref().map(|f| days_on(f, &today)),
        counters: [
            ("Tracking parameters removed", stats.tracking_params),
            ("Pages upgraded to HTTPS", stats.https_upgrades),
            ("Local network visits blocked", stats.local_blocked),
        ],
        stamps: stamps(first.as_deref(), &today, total),
        week: Vec::new(),
        sites: Vec::new(),
    }
}

pub fn sites_empty(store: &store::Store) -> &'static str {
    if crate::prefs::SHIELD_SITES.on(store) {
        "Sites show here once Shield has stopped something on them."
    } else {
        "Remember which sites Shield protected is off in Settings."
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

fn ymd(iso: &str) -> Option<(i64, i64, i64)> {
    let mut parts = iso.splitn(3, '-').map(|p| p.parse::<i64>().ok());
    Some((parts.next()??, parts.next()??, parts.next()??))
}

fn day_number(iso: &str) -> Option<i64> {
    let (y, m, d) = ymd(iso)?;
    let (y, m) = if m <= 2 { (y - 1, m + 12) } else { (y, m) };
    Some(365 * y + y / 4 - y / 100 + y / 400 + (153 * (m - 3) + 2) / 5 + d - 307)
}

/// Counted from Monday.
pub(crate) fn weekday(iso: &str) -> Option<usize> {
    Some(day_number(iso)?.rem_euclid(7) as usize)
}

/// On which calendar day `today` falls since `first`, both local dates: 1 on the first day.
fn days_on(first: &str, today: &str) -> i64 {
    day_number(today).zip(day_number(first)).map_or(1, |(t, f)| (t - f).max(0) + 1)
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
            format!("Follows the profile: {name}. {meaning}.")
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

pub const MILESTONES: [(i64, &str); 3] = [(100, "100"), (1_000, "1K"), (10_000, "10K")];

pub fn stamps(created: Option<&str>, today: &str, total: i64) -> [Stamp; 4] {
    let today = ymd(today).unwrap_or_default();
    let first = match created.and_then(ymd) {
        Some((year, month, day)) => match today.0 - year - i64::from((today.1, today.2) < (month, day)) {
            1 => Stamp { text: "1".to_owned(), caption: Some("YEAR"), earned: true },
            full if full > 1 => Stamp { text: full.to_string(), caption: Some("YEARS"), earned: true },
            _ => Stamp { text: year.to_string(), caption: None, earned: true },
        },
        None => Stamp { text: today.0.to_string(), caption: None, earned: false },
    };
    let [hundred, thousand, ten_thousand] = MILESTONES.map(|(n, label)| Stamp { text: label.to_owned(), caption: None, earned: total >= n });
    [first, hundred, thousand, ten_thousand]
}

pub fn stamps_text(stamps: &[Stamp]) -> String {
    stamps
        .iter()
        .enumerate()
        .filter_map(|(ix, s)| match (ix, s.caption, s.earned) {
            (0, Some(caption), _) => Some(format!("{} {}", s.text, caption.to_lowercase())),
            (0, None, true) => Some(s.text.clone()),
            (0, None, false) => None,
            (_, _, true) => Some(format!("{} stopped", s.text)),
            (_, _, false) => Some(format!("{} not reached yet", s.text)),
        })
        .collect::<Vec<_>>()
        .join(", ")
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

    fn within(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * (self.next() % 1001) as f32 / 1000.
    }
}

const PEAK: &str = "M50 21C53.4 21 55.6 23.2 57.6 26.4L79 63.2C81.4 67 78.5 71.8 74 71.8C68 71.8 68 67.6 62 67.6S56 71.8 50 71.8S44 67.6 38 67.6S32 71.8 26 71.8C21.5 71.8 18.6 67 21 63.2L42.4 26.4C44.4 23.2 46.6 21 50 21Z";
const WATERLINE: &str =
    "M2 61.8C8 61.8 8 57.6 14 57.6S20 61.8 26 61.8S32 57.6 38 57.6S44 61.8 50 61.8S56 57.6 62 57.6S68 61.8 74 61.8S80 57.6 86 57.6S92 61.8 98 61.8";

#[derive(Clone, Copy, Debug, PartialEq)]
struct Look {
    shift: (f32, f32),
    scale: f32,
    light: f32,
    sweep: f32,
}

fn look(seed: i64) -> Look {
    let mut draw = Draw(seed as u64);
    let shift = (draw.within(-14., 14.), draw.within(-10., 10.));
    Look { shift, scale: draw.within(0.92, 1.08), light: draw.within(0.08, 0.24), sweep: draw.within(105., 125.) }
}

fn outline(look: &Look, back: bool) -> String {
    let (w, h) = (W as f32, H as f32);
    let full = 0.84 * w * look.scale;
    let size = if back { full } else { 0.62 * w * look.scale };
    let left = 1.22 * w - (full + size) / 2. + look.shift.0;
    let left = if back { left } else { left.min(w - 8. - 0.79 * size) };
    let top = if back { -0.3 * h + look.shift.1 } else { COUNTER_ROW as f32 - 6. - 0.718 * size };
    let k = size / 100.;
    let (place, opacity) = if back {
        (format!("translate({:.1} {top:.1}) scale({:.3} {k:.3})", w - left, -k), 0.55)
    } else {
        (format!("translate({left:.1} {top:.1}) scale({k:.3})"), 1.)
    };
    format!(
        r##"<g opacity="{opacity}" transform="{place}" fill="none" stroke="#FFFFFF"><defs><clipPath id="peak"><path d="{PEAK}"/></clipPath></defs><path d="{PEAK}" stroke-opacity="0.22" stroke-width="0.7"/><g clip-path="url(#peak)"><path d="{WATERLINE}" stroke-opacity="0.22" stroke-width="0.7"/><path d="{WATERLINE}" transform="translate(0 5)" stroke-opacity="0.132" stroke-width="0.5"/></g></g>"##
    )
}

fn material(look: &Look, back: bool, engraved: bool) -> String {
    let (w, h) = (W as f32, H as f32);
    let (light, angle, glare) = if back { (1. - look.light, 360. - look.sweep, 0.14) } else { (look.light, look.sweep, 0.16) };
    let (sin, cos) = f32::to_radians(angle).sin_cos();
    let reach = (w * sin.abs() + h * cos.abs()) / 2.;
    let (dx, dy) = (sin * reach, -cos * reach);
    let water = H * 58 / 100;
    let mut out = format!(
        r##"<defs><radialGradient id="deep" gradientUnits="userSpaceOnUse" cx="0" cy="0" r="1" gradientTransform="translate({:.1} 0) scale({:.1} {:.1})"><stop offset="0" stop-color="#5AA8F0"/><stop offset="0.45" stop-color="#2457C9"/><stop offset="1" stop-color="#13286E"/></radialGradient><linearGradient id="water" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#9FE3FF" stop-opacity="0"/><stop offset="1" stop-color="#9FE3FF" stop-opacity="0.18"/></linearGradient><linearGradient id="sweep" gradientUnits="userSpaceOnUse" x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}"><stop offset="0.35" stop-color="#FFFFFF" stop-opacity="0"/><stop offset="0.48" stop-color="#FFFFFF" stop-opacity="{glare}"/><stop offset="0.6" stop-color="#FFFFFF" stop-opacity="0"/></linearGradient><linearGradient id="rim" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#FFFFFF" stop-opacity="0.35"/><stop offset="0.06" stop-color="#FFFFFF" stop-opacity="0.12"/><stop offset="1" stop-color="#FFFFFF" stop-opacity="0.12"/></linearGradient></defs><rect width="{W}" height="{H}" fill="url(#deep)"/>"##,
        light * w,
        1.2 * w,
        1.2 * h,
        w / 2. - dx,
        h / 2. - dy,
        w / 2. + dx,
        h / 2. + dy,
    );
    if engraved {
        out.push_str(&outline(look, back));
    }
    let _ = write!(
        out,
        r#"<rect y="{water}" width="{W}" height="{}" fill="url(#water)"/><rect width="{W}" height="{H}" fill="url(#sweep)"/><rect x="0.5" y="0.5" width="{}" height="{}" rx="17.5" fill="none" stroke="url(#rim)"/>"#,
        H - water,
        W - 1,
        H - 1
    );
    out
}

pub(crate) fn escape(text: &str) -> String {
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

const BASE: &str = "#2457C9";
const INK: &str = "#FFFFFF";
const MUTED: &str = "#E6F2FF";
const INSET: u32 = 22;
const COUNTER_ROW: u32 = 132;
const STAMP_ROW: u32 = 96;
const STAMP_GAP: u32 = 85;
const TILTS: [i32; 4] = [-8, 6, -4, 9];

fn pill_width(level: ShieldLevel) -> u32 {
    match level {
        ShieldLevel::Standard => 60,
        ShieldLevel::Strict => 42,
        ShieldLevel::Lockdown => 64,
    }
}

fn count_size(count: &str) -> f32 {
    match count.len() {
        ..=7 => 26.,
        8..=9 => 20.,
        10..=12 => 16.,
        _ => 12.,
    }
}

pub fn face(base: &str, body: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}"><defs><clipPath id="card"><rect width="{W}" height="{H}" rx="18"/></clipPath></defs><g clip-path="url(#card)"><rect width="{W}" height="{H}" fill="{base}"/>{body}</g></svg>"#
    )
}

pub fn front_svg(card: &Card, engraved: bool) -> String {
    let (base, shapes, labels) = front(card, engraved);
    face(base, &(shapes + &labels_svg(&labels)))
}

pub fn back_svg(card: &Card) -> String {
    let (base, shapes, labels) = back(card);
    face(base, &(shapes + &labels_svg(&labels)))
}

pub fn engraving_svg(card: &Card) -> String {
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}">{}</svg>"#, outline(&look(card.seed), false))
}

pub fn front(card: &Card, engraved: bool) -> (&'static str, String, Vec<Label>) {
    let mut out = material(&look(card.seed), false, engraved);
    let mut labels = Vec::new();
    let mut name: String = card.name.chars().take(22).collect();
    if card.name.chars().count() > 22 {
        name.push('…');
    }
    let pill = pill_width(card.level);
    text(&mut labels, (INSET, 38), ("start", 20., 700, INK, 1.), &name);
    let _ = write!(out, r#"<rect x="{INSET}" y="49" width="{pill}" height="18" rx="9" fill="{INK}" fill-opacity="0.2"/>"#);
    text(&mut labels, (INSET + pill / 2, 62), ("middle", 11., 600, INK, 1.), motto(card.level).0);
    for (ix, ((_, n), name)) in card.counters.iter().zip(SHORT.map(|(name, _)| name)).enumerate() {
        let x = INSET + ix as u32 * 107;
        let count = thousands((*n).max(0) as u64);
        text(&mut labels, (x, 160), ("start", count_size(&count), 700, INK, if *n > 0 { 1. } else { 0.45 }), &count);
        text(&mut labels, (x, 176), ("start", 10., 500, MUTED, 0.72), name);
    }
    text(&mut labels, (W - INSET, 200), ("end", 9., 700, INK, 0.85), "TARN SHIELD");
    (BASE, out, labels)
}

fn stamp_text(out: &mut Vec<Label>, (x, y): (u32, u32), tilt: i32, below: f32, (size, weight, opacity): (f32, u32, f32), body: &str) {
    let (sin, cos) = (tilt as f32).to_radians().sin_cos();
    let pivot = below - 4.;
    let (px, py) = (x as f32 - sin * pivot, y as f32 + cos * pivot);
    out.push(Label {
        x: px.round() as u32,
        y: (py + 4.).round() as u32,
        anchor: "middle",
        size,
        weight,
        fill: INK,
        opacity,
        rotate: tilt,
        text: body.to_owned(),
    });
}

pub fn next_milestone(total: i64) -> (String, f32) {
    match MILESTONES.into_iter().find(|(n, _)| total < *n) {
        Some((n, label)) => (format!("{} more to {label}", thousands((n - total.max(0)) as u64)), total.max(0) as f32 / n as f32),
        None => ("Every milestone reached".to_owned(), 1.),
    }
}

pub fn back(card: &Card) -> (&'static str, String, Vec<Label>) {
    let mut out = material(&look(card.seed), true, true);
    let mut labels = Vec::new();
    let total: i64 = card.counters.iter().map(|(_, n)| (*n).max(0)).sum();
    text(&mut labels, (INSET, 34), ("start", 15., 700, INK, 1.), "Stamps");
    if let Some(since) = &card.since {
        text(&mut labels, (W - INSET, 33), ("end", 10., 400, MUTED, 0.72), &format!("Since {since}"));
    }
    for (ix, (stamp, tilt)) in card.stamps.iter().zip(TILTS).enumerate() {
        let (x, y) = (52 + ix as u32 * STAMP_GAP, STAMP_ROW);
        let (ring, ink) = if stamp.earned { (0.9, 1.) } else { (0.25, 0.32) };
        let inner =
            if stamp.earned { format!(r#"<circle cx="{x}" cy="{y}" r="23.5" fill="none" stroke="{INK}" stroke-opacity="0.22"/>"#) } else { String::new() };
        let _ = write!(
            out,
            r#"<g transform="rotate({tilt} {x} {y})"><circle cx="{x}" cy="{y}" r="28.2" fill="{INK}" fill-opacity="{}" stroke="{INK}" stroke-opacity="{ring}" stroke-width="1.6" stroke-dasharray="3.5 2.5"/>{inner}</g>"#,
            if stamp.earned { 0.08 } else { 0. }
        );
        let size = if stamp.text.chars().count() > 3 { 14. } else { 17. };
        match stamp.caption {
            Some(caption) => {
                stamp_text(&mut labels, (x, y), tilt, 3., (size, 700, ink), &stamp.text);
                stamp_text(&mut labels, (x, y), tilt, 13., (6.5, 600, ink * 0.75), caption);
            }
            None => stamp_text(&mut labels, (x, y), tilt, (size * 0.36).round(), (size, 700, ink), &stamp.text),
        }
    }
    let (note, part) = next_milestone(total);
    text(&mut labels, (INSET, 185), ("start", 9.5, 400, MUTED, 0.72), &note);
    text(&mut labels, (W - INSET, 185), ("end", 8.5, 700, INK, 0.85), &format!("{} STOPPED", thousands(total as u64)));
    let line = W - 2 * INSET;
    let _ = write!(
        out,
        r#"<rect x="{INSET}" y="191" width="{line}" height="3" rx="1.5" fill="{INK}" fill-opacity="0.2"/><rect x="{INSET}" y="191" width="{:.1}" height="3" rx="1.5" fill="{INK}"/>"#,
        (line as f32 * part).max(line as f32 * 0.02)
    );
    (BASE, out, labels)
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
        assert_eq!(site_shield_line(None, ShieldLevel::Strict, 0), "Follows the profile: Strict. No cross-site referrers.");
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
        assert_eq!(site_level_line(None, ShieldLevel::Standard), "Follows the profile: Standard. Trackers blocked, links cleaned.");
        assert_eq!(site_level_line(Some(ShieldLevel::Lockdown), ShieldLevel::Standard), "No scripts, nothing kept.");
    }

    fn card(name: &str) -> Card {
        Card {
            name: name.to_owned(),
            level: ShieldLevel::Strict,
            seed: 42,
            since: Some("2 Jan 2024".into()),
            days: Some(316),
            counters: [("Tracking parameters removed", 120), ("Pages upgraded to HTTPS", 30), ("Local network visits blocked", 0)],
            stamps: stamps(Some("2024-01-02"), "2026-11-14", 150),
            week: Vec::new(),
            sites: Vec::new(),
        }
    }

    fn texts(labels: &[Label]) -> Vec<&str> {
        labels.iter().map(|l| l.text.as_str()).collect()
    }

    #[test]
    fn the_seed_varies_the_deep_card_within_a_small_range() {
        assert_eq!(front_svg(&card("Personal"), true), front_svg(&card("Personal"), true));
        assert_ne!(front(&Card { seed: 7, ..card("Personal") }, true).1, front(&Card { seed: 8, ..card("Personal") }, true).1);
        for seed in [0, 1, 7, 99, -5, i64::MIN, i64::MAX] {
            let l = look(seed);
            assert!((-14. ..=14.).contains(&l.shift.0) && (-10. ..=10.).contains(&l.shift.1), "seed {seed}: {l:?}");
            assert!((0.92..=1.08).contains(&l.scale) && (0.08..=0.24).contains(&l.light) && (105. ..=125.).contains(&l.sweep), "seed {seed}: {l:?}");
        }
        let (with, without) = (front(&card("Personal"), true).1, front(&card("Personal"), false).1);
        assert!(with.contains(PEAK) && !without.contains(PEAK) && engraving_svg(&card("Personal")).contains(PEAK));
        assert!(back_svg(&card("Personal")).contains(r#"opacity="0.55""#), "the back shows the mark mirrored and fainter");
    }

    #[test]
    fn the_whole_mark_ends_above_the_counters() {
        for seed in 0..200 {
            let place = outline(&look(seed), false);
            let at = place.split("translate(").nth(1).unwrap();
            let (top, k): (f32, f32) = (
                at.split(')').next().unwrap().split(' ').nth(1).unwrap().parse().unwrap(),
                at.split("scale(").nth(1).unwrap().split(')').next().unwrap().parse().unwrap(),
            );
            assert!(top + 71.8 * k <= COUNTER_ROW as f32, "seed {seed}: the mark ends at {}", top + 71.8 * k);
            assert!(top + 21. * k >= 2., "seed {seed}: the peak's tip is cut off at {}", top + 21. * k);
            let left: f32 = at.split(' ').next().unwrap().parse().unwrap();
            assert!(left + 79. * k <= W as f32 - 2., "seed {seed}: the peak runs off the right edge at {}", left + 79. * k);
        }
        let (_, _, labels) = front(&card("Personal"), true);
        assert!(labels.iter().filter(|l| l.y == 160 || l.y == 176).all(|l| l.y - l.size as u32 >= COUNTER_ROW));
        assert!(!front_svg(&card("Personal"), true).contains("clip-path=\"url(#clear)\""), "nothing clips the mark");
    }

    #[test]
    fn the_front_names_the_profile_its_level_and_three_counters_and_nothing_more() {
        let (_, _, labels) = front(&card("Personal"), true);
        assert_eq!(texts(&labels), ["Personal", "Strict", "120", "Parameters", "30", "HTTPS", "0", "Local visits", "TARN SHIELD"]);
        assert!(labels.iter().filter(|l| l.text.chars().all(|c| c.is_ascii_digit())).all(|l| l.size == 26.));
        let big = Card { counters: [("", 1_234_567), ("", 12_345_678_901), ("", 0)], ..card("Personal") };
        let sizes: Vec<f32> = front(&big, true).2.iter().filter(|l| l.text.starts_with('1')).map(|l| l.size).collect();
        assert_eq!(sizes, [20., 12.]);
        assert_eq!((count_size("999,999,999"), count_size("1,000,000,000")), (16., 12.));
        for l in labels {
            assert!(l.x <= W && l.y <= H, "{l:?}");
        }
    }

    #[test]
    fn the_back_holds_four_stamps_the_date_and_the_way_to_the_next_milestone() {
        let (_, shapes, labels) = back(&card("Personal"));
        assert_eq!(shapes.matches(r#"<g transform="rotate("#).count(), 4);
        assert_eq!(texts(&labels), ["Stamps", "Since 2 Jan 2024", "2", "YEARS", "100", "1K", "10K", "850 more to 1K", "150 STOPPED"]);
        let at = |text: &str| labels.iter().find(|l| l.text == text).unwrap().clone();
        assert!((at("2").rotate, at("100").rotate, at("1K").rotate, at("10K").rotate) == (-8, 6, -4, 9));
        assert!(at("100").opacity == 1. && at("1K").opacity < 0.5, "an earned stamp is bright, one still to come faint");
        for (ix, label) in ["2", "100", "1K", "10K"].into_iter().enumerate() {
            let centre = 52 + ix as u32 * STAMP_GAP;
            let l = at(label);
            assert!(l.x.abs_diff(centre) <= 3 && l.y.abs_diff(STAMP_ROW + 6) <= 4, "{l:?}");
        }
        let caption = at("YEARS");
        assert!(caption.y > at("2").y && caption.y < STAMP_ROW + 23, "the caption sits inside the inner ring: {caption:?}");
        let private = Card { since: None, days: None, stamps: stamps(None, "2026-11-14", 0), ..card("Private") };
        let labels = back(&private).2;
        assert!(!texts(&labels).iter().any(|t| t.starts_with("Since")) && texts(&labels).contains(&"2026"));
        let done = Card { counters: [("", 20_000), ("", 0), ("", 0)], stamps: stamps(Some("2012-01-02"), "2026-11-14", 20_000), ..card("Old") };
        let labels = texts(&back(&done).2).join("|");
        assert!(labels.contains("14|YEARS") && labels.contains("Every milestone reached") && labels.contains("20,000 STOPPED"));
    }

    #[test]
    fn the_card_escapes_its_text_and_shortens_a_long_name() {
        let svg = front_svg(&card("<script>&\"x\u{7}"), true);
        assert!(svg.contains("&lt;script&gt;&amp;&quot;x<") && !svg.contains('\u{7}'));
        assert!(front_svg(&card("A name far too long for the card"), true).contains("A name far too long fo…"));
        assert!(!front_svg(&card("Personal"), true).contains("Protected"), "since when moved to the back");
    }

    #[test]
    fn the_card_dates_by_the_local_calendar() {
        let created = 1_796_437_800_000;
        assert_eq!(date(created), "2026-12-05");
        let pacific = |ms: i64| date(ms - 8 * 3_600_000);
        let stats = store::ShieldStats { created_at: created, ..Default::default() };
        let card = |now| from_stats("Personal".into(), ShieldLevel::Standard, stats, false, now, pacific);
        assert_eq!((card(created).since.as_deref(), card(created).days), (Some("4 Dec 2026"), Some(1)));
        assert_eq!(card(created + 22 * 3_600_000).days, Some(2), "local midnight starts the second day");
    }

    #[test]
    fn a_profile_reads_its_card_and_a_private_one_shows_no_dates() {
        let dir = tempfile::tempdir().unwrap();
        let store = store::Store::open(dir.path()).unwrap();
        let profile = store.create_profile("Personal", "u", false).unwrap();
        let card = read(&store, profile.id, false, "Personal".into(), crate::now()).unwrap();
        assert_eq!((card.name.as_str(), card.days), ("Personal", Some(1)));
        let year = date(crate::now())[..4].to_owned();
        assert!(card.since.is_some() && card.stamps[0] == Stamp { text: year.clone(), caption: None, earned: true });
        let private = read(&store, profile.id, true, "Private".into(), crate::now()).unwrap();
        assert!(private.since.is_none() && private.days.is_none() && !private.stamps[0].earned && private.stamps[0].text == year);
        store.count(profile.id, store::Counter::TrackingParams, 150, None).unwrap();
        store.count(profile.id, store::Counter::HttpsUpgrades, -500, None).unwrap();
        let card = read(&store, profile.id, false, "Personal".into(), crate::now()).unwrap();
        assert!(card.stamps[1].earned, "a negative counter does not cancel what another one counted");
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
        assert_eq!(days_on("2026-12-05", "2026-12-05"), 1);
        assert_eq!(days_on("2026-12-04", "2026-12-05"), 2, "a new calendar day, however few hours later");
        assert_eq!(days_on("2026-12-31", "2027-01-01"), 2);
        assert_eq!(days_on("2026-11-30", "2026-12-05"), 6);
        assert_eq!(protected_text(1, "18 Nov 2026"), "Protected since today");
        assert_eq!(protected_text(2, "17 Nov 2026"), "Protected for 2 days · since 17 Nov 2026");
        assert_eq!(long_date("2025-03-02"), "2 Mar 2025");
        assert_eq!(long_date("bad"), "bad");
        let stamp = |text: &str, caption, earned| Stamp { text: text.to_owned(), caption, earned };
        assert_eq!(
            stamps(Some("2026-01-05"), "2026-11-14", 99),
            [stamp("2026", None, true), stamp("100", None, false), stamp("1K", None, false), stamp("10K", None, false)]
        );
        assert_eq!(stamps(Some("2025-12-31"), "2026-01-01", 0)[0], stamp("2025", None, true), "a day is not a year");
        assert_eq!(stamps(Some("2025-12-31"), "2026-12-31", 0)[0], stamp("1", Some("YEAR"), true));
        assert_eq!(stamps(Some("2024-12-03"), "2026-12-02", 1_000)[..3], [stamp("1", Some("YEAR"), true), stamp("100", None, true), stamp("1K", None, true)]);
        assert_eq!(stamps(Some("2023-12-03"), "2026-12-03", 0)[0], stamp("3", Some("YEARS"), true));
        assert_eq!(stamps(None, "2026-11-14", 1_500)[0], stamp("2026", None, false));
        assert_eq!(stamps(Some("2024-02-29"), "2025-02-28", 0)[0], stamp("2024", None, true));
        assert_eq!(stamps(Some("2024-02-29"), "2025-03-01", 0)[0], stamp("1", Some("YEAR"), true));
        assert_eq!(stamps(Some("2026-12-05"), "2026-12-03", 0)[0], stamp("2026", None, true), "a clock behind the creation date shows no years");
        assert_eq!(stamps_text(&stamps(Some("2025-01-02"), "2026-11-14", 0))[..6], *"1 year");
        assert_eq!(stamps_text(&stamps(Some("2023-03-01"), "2026-11-14", 150)), "3 years, 100 stopped, 1K not reached yet, 10K not reached yet");
        assert_eq!(stamps_text(&stamps(None, "2026-11-14", 0)), "100 not reached yet, 1K not reached yet, 10K not reached yet");
        assert_eq!(next_milestone(1_240), ("8,760 more to 10K".to_owned(), 0.124));
        assert_eq!(next_milestone(0).0, "100 more to 100");
        assert_eq!(next_milestone(10_000).0, "Every milestone reached");
    }
}
