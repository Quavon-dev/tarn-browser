//! Setup on a fresh install: three questions on the start page, each answered in place and each a
//! setting that stays in Settings. Browsing past it is fine; it waits there until finished or
//! skipped.

use browser_core::onboarding::{self, Step};
use rune::Transition;

use super::*;
use crate::library::view::pill;

const STEPS: [Step; 3] = [Step::Tabs, Step::Import, Step::Shield];

impl State {
    /// Starts setup when this install has not been through it.
    pub fn offer_setup(&mut self) {
        if onboarding::needed(&self.core.disk) {
            self.begin_setup();
        }
    }

    pub fn begin_setup(&mut self) {
        onboarding::begin(&self.core.disk).ok();
        self.close_overlays();
        self.model.active = None;
        self.sync();
        self.focus_start();
        self.start.focused = false;
        self.library.import.find();
        self.setup = Some(0);
    }

    fn end_setup(&mut self) {
        onboarding::finish(&self.core.disk).ok();
        self.setup = None;
        self.focus_start();
    }
}

/// Setup in place of the start page, while it runs.
pub fn view(s: &State, p: &Palette) -> Option<El> {
    let at = s.setup.filter(|_| s.on_start_page())?;
    let step = STEPS[at];
    let mut dots = row().gap(space::S3).center_y();
    for i in 0..STEPS.len() {
        dots = dots.child(
            el().key(format!("setup-dot-{i}"))
                .h(6.0)
                .w(if i == at { 18.0 } else { 6.0 })
                .radius(3.0)
                .fill(if i == at { p.accent } else { p.press })
                .motion(crate::design::motion::PANEL),
        );
    }
    let last = at + 1 == STEPS.len();
    let next = row()
        .key("setup-next")
        .role("button")
        .label(if last { "Start browsing" } else { "Continue" })
        .focusable(true)
        .h(34.0)
        .px(space::S6)
        .radius(radius::ROW)
        .center()
        .fill(p.accent)
        .on_press(move |s: &mut State| if last { s.end_setup() } else { s.setup = Some(at + 1) })
        .child(text(if last { "Start browsing" } else { "Continue" }).font(STRONG).color(p.card));
    let mut ways = row().w_full().gap(space::S2).center_y();
    if at > 0 {
        ways = ways.child(pill("setup-back", "Back", false, p, move |s, _| s.setup = Some(at - 1)));
    }
    let ways = ways.child(pill("setup-skip", "Skip setup", false, p, |s, _| s.end_setup())).child(spacer()).child(dots).child(spacer()).child(next);
    let ask = match step {
        Step::Tabs => looks(s, p),
        Step::Import => sources(s, p),
        _ => protection_step(s, p),
    };
    let card = col()
        .key(format!("setup-{at}"))
        .w_full()
        .max_w(560.0)
        .px(space::S6)
        .gap(space::S6)
        .transition(Transition::opacity())
        .child(
            col().gap(space::S3).child(text(step.title()).font(type_::HERO).color(p.ink)).child(text(step.note()).font(type_::BODY).color(p.ink_muted).wrap()),
        )
        .child(ask)
        .child(ways);
    Some(col().key("setup").label("Set up Tarn").grow(1.0).w_full().min_h(0.0).items_center().pt(72.0).pb(space::S7).scroll(ScrollSpec::default()).child(card))
}

fn looks(s: &State, p: &Palette) -> El {
    group(
        vec![
            setting_row("Tabs", "", layout_picker(s.layout, p), p),
            setting_row("Theme", "", dropdown("setup-theme", THEMES, s.theme, p, |s, v| s.theme = v), p),
        ],
        p,
    )
}

fn sources(s: &State, p: &Palette) -> El {
    let import = &s.library.import;
    let mut out = col().w_full().gap(space::S4);
    if let Some(name) = import.running() {
        return out.child(text(format!("Importing from {name}… You can go on meanwhile.")).font(type_::BODY).color(p.ink_muted));
    }
    if let Some(note) = &import.note {
        out = out.child(text(note.clone()).font(type_::BODY).color(p.ink_muted).wrap());
    }
    if import.sources.is_empty() {
        return out.child(text("No supported browser found on this device.").font(type_::BODY).color(p.ink_faint));
    }
    let rows = (0..import.sources.len()).map(|i| crate::library::view::source(s, i, false, p)).collect();
    out.child(group(rows, p))
}

fn protection_step(s: &State, p: &Palette) -> El {
    let mut levels: Vec<El> = LEVELS
        .iter()
        .map(|&(level, name)| {
            let on = s.shield() == level;
            setting_row(name, onboarding::shield_note(level), if on { glyph("check", size::ICON, p.accent) } else { el().size(size::ICON, size::ICON) }, p)
                .key(format!("setup-{name}"))
                .role("radio")
                .label(name)
                .checked(on)
                .focusable(true)
                .on_press(move |s: &mut State| s.choose_shield(level))
        })
        .collect();
    levels.push(setting_row(Step::Search.title(), "", dropdown("setup-engine", ENGINE_CHOICES, s.search_engine(), p, |s, v| s.set_search_engine(v)), p));
    group(levels, p)
}
