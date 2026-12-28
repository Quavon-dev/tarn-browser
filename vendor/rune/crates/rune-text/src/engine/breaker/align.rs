//! Horizontal line alignment (`Start`, `End`, `Left`, `Center`, `Right`, `Justify`),
//! line-local UAX #9 Rule L1 and CSS Text 4 hanging trailing whitespace over [`ShapedParagraph`].

#![forbid(unsafe_code)]

use rune_core::fx::FxHashMap;

use super::super::shaped::{L1Class, ShapedParagraph};
use super::super::unicode::Whitespace;
use super::super::{Alignment, AlignmentOptions, BidiLevel, BreakReason};
use super::{LineExtra, LineRecord, PendingItem};

/// What a total-fit justification needs; no solver is built in, so text that asks for one breaks greedily.
#[derive(Clone, Copy, Debug)]
pub struct TotalFitConfig<'a> {
    pub base_narrowing: f32,
    pub no_wrap_ranges: &'a [(usize, usize)],
}

impl<'a> TotalFitConfig<'a> {
    pub fn default_with(base_narrowing: f32, no_wrap_ranges: &'a [(usize, usize)]) -> Self {
        Self { base_narrowing, no_wrap_ranges }
    }
}

/// Solved total-fit break cap and target width for one `(para_idx, line_in_para)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FitLine {
    pub cap: f32,
    pub width: f32,
}

/// No solver, no plan.
pub fn plan_total_fit(
    _shaped: &ShapedParagraph,
    _text: &str,
    _cfg: &TotalFitConfig<'_>,
    _room_for: impl Fn(usize, bool) -> Option<f32>,
) -> FxHashMap<(usize, usize), FitLine> {
    FxHashMap::default()
}

/// Monotonic forward cursor over [`ShapedParagraph::isolate_events`] scoped to one Stage-2
/// line-breaking pass, avoiding repeated prefix rescans on wrapped lines.
#[derive(Default)]
pub(super) struct IsolateCursor {
    next_event: usize,
    depth: usize,
    #[cfg(test)]
    pub(super) visits: usize,
}

impl IsolateCursor {
    /// Returns whether any bidi isolate (`LRI`, `RLI`, `FSI`) opened before the end of
    /// `logical_items` remains unclosed. Consumes each isolate event at most once during a
    /// monotonic line-breaking pass and rewinds safely on non-monotonic queries.
    pub(super) fn has_unclosed(&mut self, events: &[(u32, i8)], logical_items: &[PendingItem]) -> bool {
        if events.is_empty() {
            return false;
        }
        let Some(last_c) = logical_items
            .iter()
            .filter_map(|&it| match it {
                PendingItem::Text { cluster_end, .. } => Some(cluster_end),
                PendingItem::Box { .. } => None,
            })
            .max()
        else {
            return false;
        };
        if self.next_event > 0 && events[self.next_event - 1].0 >= last_c {
            self.next_event = 0;
            self.depth = 0;
        }
        while let Some(&(ci, delta)) = events.get(self.next_event) {
            if ci >= last_c {
                break;
            }
            #[cfg(test)]
            {
                self.visits += 1;
            }
            if delta > 0 {
                self.depth += 1;
            } else {
                self.depth = self.depth.saturating_sub(1);
            }
            self.next_event += 1;
        }
        self.depth > 0
    }
}

/// Applies line-local UAX #9 Rule L1 on `logical_items` BEFORE L2 visual reordering: resets
/// trailing whitespace, isolate initiators, and PDIs at the end of a wrapped line to `para_level`.
/// Returns `true` if any item's bidi level changed or is non-zero.
pub(super) fn apply_line_l1(
    shaped: &ShapedParagraph,
    logical_items: &mut Vec<PendingItem>,
    para_level: BidiLevel,
    is_wrapped: bool,
    isolate_cursor: &mut IsolateCursor,
) -> bool {
    if is_wrapped && isolate_cursor.has_unclosed(&shaped.isolate_events, logical_items) {
        return logical_items.iter().any(|it| match *it {
            PendingItem::Text { bidi_level, .. } | PendingItem::Box { bidi_level, .. } => bidi_level.to_u8() != 0,
        });
    }
    let mut committed: Option<(usize, u32)> = None;
    'scan: for i in (0..logical_items.len()).rev() {
        match logical_items[i] {
            PendingItem::Box { .. } => break 'scan,
            PendingItem::Text { cluster_start, cluster_end, .. } => {
                let mut cur = cluster_end;
                while cur > cluster_start {
                    let prev = cur - 1;
                    match shaped.l1_class(prev as usize) {
                        L1Class::Resettable => {
                            committed = Some((i, prev));
                            cur = prev;
                        }
                        L1Class::X9Transparent => {
                            cur = prev;
                        }
                        L1Class::Other => break 'scan,
                    }
                }
            }
        }
    }
    if let Some((commit_idx, split_cluster)) = committed {
        for item in &mut logical_items[(commit_idx + 1)..] {
            if let PendingItem::Text { bidi_level, .. } = item {
                *bidi_level = para_level;
            }
        }
        if let PendingItem::Text { run_idx, cluster_start, cluster_end, bidi_level } = logical_items[commit_idx]
            && bidi_level != para_level
        {
            if split_cluster == cluster_start {
                logical_items[commit_idx] = PendingItem::Text {
                    run_idx,
                    cluster_start,
                    cluster_end,
                    bidi_level: para_level,
                };
            } else {
                logical_items[commit_idx] = PendingItem::Text {
                    run_idx,
                    cluster_start,
                    cluster_end: split_cluster,
                    bidi_level,
                };
                logical_items.insert(
                    commit_idx + 1,
                    PendingItem::Text {
                        run_idx,
                        cluster_start: split_cluster,
                        cluster_end,
                        bidi_level: para_level,
                    },
                );
            }
        }
    }
    logical_items.iter().any(|it| match *it {
        PendingItem::Text { bidi_level, .. } | PendingItem::Box { bidi_level, .. } => bidi_level.to_u8() != 0,
    })
}

/// Computes trailing hanging whitespace advance, justification end cluster, and hanging separator count.
pub(super) fn compute_hanging_whitespace(
    shaped: &ShapedParagraph,
    logical_items: &[PendingItem],
    para_level: BidiLevel,
    overflow: f32,
) -> (f32, u32, u32) {
    let (mut hanging, mut justify_end, mut hanging_gaps) = (0.0_f32, u32::MAX, 0_u32);
    let (mut in_cond_suffix, mut cond_adv) = (true, None::<f32>);

    'outer: for &item in logical_items.iter().rev() {
        match item {
            PendingItem::Box { .. } => break,
            PendingItem::Text { run_idx, cluster_start, cluster_end, bidi_level } => {
                if bidi_level != para_level { break; }
                let mut ci = cluster_end as usize;
                while ci > cluster_start as usize {
                    let atom_end = ci;
                    ci -= 1;
                    while ci > cluster_start as usize && shaped.clusters[ci].is_ligature_cont() { ci -= 1; }
                    let ws = shaped.clusters[ci].whitespace();
                    let hangs = matches!(
                        ws,
                        Whitespace::Space | Whitespace::Tab | Whitespace::IdeographicSpace
                            | Whitespace::OtherSpaceSeparator | Whitespace::Newline
                    );
                    if !hangs { break 'outer; }
                    let adv = shaped.atom_raw_advance(ci, atom_end);
                    if in_cond_suffix && ws != Whitespace::Newline {
                        let style_idx = shaped.cluster_style_index(run_idx as usize, ci);
                        if shaped.span_preserve_ws(style_idx) {
                            *cond_adv.get_or_insert(0.0) += adv;
                        } else {
                            in_cond_suffix = false;
                            if cond_adv.is_some_and(|a| a <= 0.0 || a > overflow) { break 'outer; }
                        }
                    }
                    hanging += adv;
                    justify_end = ci as u32;
                    if ws.is_space_or_nbsp() { hanging_gaps += 1; }
                }
            }
        }
    }
    if let Some(ca) = cond_adv {
        hanging -= ca - ca.min(overflow).max(0.0);
    }
    (hanging, justify_end, hanging_gaps)
}

/// Sums exact unsplit atom advances over `start..end`, falling back to per-cluster shares
/// for ligatures split across style slices so adjacent slices never double-count or drop width.
pub(super) fn slice_advance(shaped: &ShapedParagraph, start: usize, end: usize) -> f32 {
    let (mut sum, mut ci) = (0.0_f32, start);
    let total_clusters = shaped.clusters.len();
    while ci < end {
        if shaped.clusters[ci].is_ligature_cont() {
            sum += shaped.clusters[ci].advance;
            ci += 1;
            continue;
        }
        let mut atom_end = ci + 1;
        while atom_end < total_clusters && shaped.clusters[atom_end].is_ligature_cont() {
            atom_end += 1;
        }
        if atom_end <= end {
            sum += shaped.atom_raw_advance(ci, atom_end);
            ci = atom_end;
        } else {
            for c in &shaped.clusters[ci..end] {
                sum += c.advance;
            }
            ci = end;
        }
    }
    sum
}

/// Applies horizontal alignment matching `parley::layout::alignment::align` bit-for-bit,
/// using per-paragraph RTL direction and keeping `line_extras` strictly sorted by `line_index`.
pub fn align_lines(
    shaped: &ShapedParagraph,
    lines: &mut [LineRecord],
    line_byte_ranges: &[(u32, u32)],
    line_extras: &mut Vec<LineExtra>,
    default_line_width: f32,
    alignment: Alignment,
    options: AlignmentOptions,
) {
    let mut appended_unsorted = false;
    for (line_idx, line) in lines.iter_mut().enumerate() {
        let line_byte_start = line_byte_ranges.get(line_idx).map_or(0, |&(s, _)| s);
        let is_rtl = shaped.paragraph_level_at_byte(line_byte_start).is_rtl();
        let extra_pos = line.extra_pos(line_idx as u32, line_extras);
        let (indent, hanging, line_width, num_gaps) = if let Some(ep) = extra_pos {
            let ex = &line_extras[ep];
            (ex.indent, ex.hanging_advance, ex.inline_max_coord - ex.inline_min_coord, ex.num_justify_gaps)
        } else {
            (0.0, 0.0, default_line_width, 0)
        };
        let mut offset = if is_rtl { -hanging } else { indent };
        let mut justify_per_gap = 0.0_f32;
        let free_space = line_width - indent - line.advance + hanging;

        if !options.align_when_overflowing && free_space <= 0.0 {
            if is_rtl { offset += free_space; }
        } else {
            let is_last = matches!(line.break_reason(), BreakReason::None | BreakReason::Explicit);
            let line_align = if !is_last {
                alignment
            } else if let Some(last) = options.last_line_alignment {
                last
            } else if alignment == Alignment::Justify {
                Alignment::Start
            } else {
                alignment
            };
            match (line_align, is_rtl) {
                (Alignment::Left, _) | (Alignment::Start, false) | (Alignment::End, true) => {}
                (Alignment::Right, _) | (Alignment::Start, true) | (Alignment::End, false) => offset += free_space,
                (Alignment::Center, _) => offset += free_space * 0.5,
                (Alignment::Justify, _) if free_space > 0.0 => {
                    if num_gaps == 0 {
                        if is_rtl { offset += free_space; }
                    } else {
                        justify_per_gap = free_space / (num_gaps as f32);
                    }
                }
                (Alignment::Justify, _) => {}
            }
        }

        if let Some(ep) = extra_pos {
            line_extras[ep].offset = offset;
            line_extras[ep].justify_per_gap = justify_per_gap;
        } else if offset != 0.0 || justify_per_gap != 0.0 {
            let prev_last = line_extras.last().map(|e| e.line_index);
            let idx = line_extras.len();
            line_extras.push(LineExtra {
                line_index: line_idx as u32, offset, indent: 0.0, hanging_advance: 0.0,
                inline_min_coord: 0.0, inline_max_coord: default_line_width,
                content_top: line.top, content_bottom: line.bottom, line_height: line.bottom - line.top,
                justify_per_gap, justify_end_cluster: u32::MAX, num_justify_gaps: 0,
            });
            line.set_extra_index(idx);
            if prev_last.is_some_and(|p| p > line_idx as u32) {
                appended_unsorted = true;
            }
        }
    }
    if appended_unsorted {
        line_extras.sort_unstable_by_key(|e| e.line_index);
        for (pos, ex) in line_extras.iter().enumerate() {
            lines[ex.line_index as usize].set_extra_index(pos);
        }
    }
}

#[cfg(test)]
thread_local! {
    static LAST_ISOLATE_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(super) fn record_last_isolate_visits(visits: usize) {
    LAST_ISOLATE_VISITS.with(|c| c.set(visits));
}

#[cfg(test)]
pub(super) fn last_isolate_visits() -> usize {
    LAST_ISOLATE_VISITS.with(std::cell::Cell::get)
}

#[cfg(test)]
#[path = "isolate_tests.rs"]
mod isolate_tests;
