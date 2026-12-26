//! Total-fit justification ([`El::justify_total_fit`](../../rune/struct.El.html)): every line
//! break of a paragraph chosen together, directly over [`ShapedParagraph`].

use rune_core::fx::FxHashMap;

use crate::engine::breaker::align::{FitLine, TotalFitConfig, plan_total_fit};
use crate::engine::{Alignment, AlignmentOptions, ShapedParagraph};

/// How much narrower than its font's each space shapes in total-fit text, in ems: enough for
/// any proportional font's space to shrink by `OPTIONS`' `shrink` (a quarter of a space).
pub(crate) const BASE_EM: f32 = 0.125;

/// Mixed into a total-fit text's shape key: its spaces shape narrower.
pub(crate) const KEY: u64 = 0x6a75_7374_6966_7901;

/// Builds the total-fit configuration for [`crate::engine::BreakParams::total_fit`].
#[inline]
pub(crate) fn config<'a>(base: f32, no_wrap: &'a [(usize, usize)]) -> TotalFitConfig<'a> {
    TotalFitConfig::default_with(base, no_wrap)
}

/// Solves total-fit line breaks directly over [`ShapedParagraph`] with zero dummy pre-break pass.
pub(crate) fn plan(
    shaped: &ShapedParagraph,
    text: &str,
    no_wrap: &[(usize, usize)],
    base: f32,
    room: impl Fn(usize, bool) -> Option<f32>,
) -> FxHashMap<(usize, usize), FitLine> {
    plan_total_fit(shaped, text, &config(base, no_wrap), room)
}

/// Alignment options for a total-fit layout: a last line justifies too, to the width `plan` gave
/// it, which sets it at natural spacing.
pub(crate) fn alignment(fit: bool) -> AlignmentOptions {
    AlignmentOptions {
        last_line_alignment: fit.then_some(Alignment::Justify),
        ..AlignmentOptions::default()
    }
}