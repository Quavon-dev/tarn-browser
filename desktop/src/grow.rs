// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The command bar grows out of the address field and goes back into it. It takes real places in the
//! layout on the way, as the system's glass and blur under it follow those.

use std::time::{Duration, Instant};

use rune::{Align, Cx, El, Side, SpringPair, Transition, Tx, col, el};

use crate::design::{motion, radius, size, space};
use crate::menus::pop;
use crate::state::{Layout, State};
use crate::themes::Cover;
use crate::views::{command_content, outside, toolbar_in_sidebar};

const WIDE: f32 = 640.0;
/// When the words of the bar begin to show while it grows, in seconds.
const WORDS: f32 = 0.06;
/// How long the way out takes, and the way back.
const OUT: Duration = Duration::from_millis(250);
const BACK: Duration = Duration::from_millis(150);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Pose {
    #[default]
    Closed,
    /// Open where it stands: no address field is on screen, or nothing may move.
    Still,
    /// On its way out of the address field, from then on.
    Growing(Instant),
    Grown,
    /// About to go back: the cover is drawn, so its glass may go.
    Covered,
    Leaving(Instant),
}

/// What `view` draws of the bar.
enum Part {
    Growing([f32; 4]),
    Open,
    Emptied(f32),
    Leaving([f32; 4]),
}

/// A step the bar takes once this frame's place of it is laid out, so that it starts from there.
pub fn then(key: &'static str, step: fn(&mut State, &mut Tx)) -> El {
    el().key(key).absolute(0.0, 0.0).size(1.0, 1.0).a11y_hidden().on_layout_tx(move |s: &mut State, _, tx: &mut Tx| step(s, tx))
}

pub fn view(s: &State, cx: &Cx<State>, dark: bool) -> Option<El> {
    let field = cx.window_layout("field").filter(|_| !s.still());
    let below = match s.layout {
        Layout::TopTabs => space::S6,
        Layout::Sidebar if toolbar_in_sidebar(s) || s.toolbar_hidden() => 112.0,
        Layout::Sidebar | Layout::Gestures => 60.0,
    };
    let origin = cx
        .window_layout("command-place")
        .or_else(|| cx.window_layout("toolbar").map(|[x, y, w, h]| [(x + (w - WIDE) / 2.0).round(), (y + h + below).round(), WIDE, 0.0]));
    // Read while it stands too, as the first read of a place finds nothing.
    let high = cx.window_layout("command-bar").map_or(size::SEARCH, |r| r[3]);
    let field = field.zip(origin).map(|(f, o)| [f[0] - o[0], f[1] - o[1], f[2], f[3]]);
    let (part, step) = match (&s.command, s.command_pose, field) {
        (None, Pose::Growing(_) | Pose::Grown, _) => (Part::Emptied(high), Some(then("command-cover", |s, _| s.command_pose = Pose::Covered))),
        (None, Pose::Covered, _) => {
            let back = |s: &mut State, tx: &mut Tx| {
                s.command_pose = Pose::Leaving(Instant::now());
                tx.animated();
                tx.motion(motion::EXIT);
                tx.wake_after(BACK);
            };
            (Part::Emptied(high), Some(then("command-back", back)))
        }
        (None, Pose::Leaving(_), Some(field)) => (Part::Leaving(field), None),
        (None, ..) => return None,
        (Some(_), Pose::Closed | Pose::Leaving(_), Some(field)) => {
            let grow = |s: &mut State, tx: &mut Tx| {
                s.command_pose = Pose::Growing(Instant::now());
                tx.animated();
                tx.motion(motion::POP_IN);
                tx.wake_after(OUT);
            };
            (Part::Growing(field), Some(then("command-grow", grow)))
        }
        (Some(_), Pose::Closed | Pose::Leaving(_), None) => (Part::Open, Some(then("command-stay", |s, _| s.command_pose = Pose::Still))),
        (Some(_), Pose::Growing(_) | Pose::Grown | Pose::Covered | Pose::Still, _) => (Part::Open, None),
    };
    let p = &s.sheet_palette(size::FIELD, dark);
    let small = matches!(part, Part::Growing(_) | Part::Leaving(_));
    let corner = if small { radius::CONTROL } else { radius::float() };
    let bar = col().key("command-bar");
    let bar = match part {
        Part::Growing([x, y, w, h]) | Part::Leaving([x, y, w, h]) => bar.absolute(x, y).size(w, h),
        Part::Open => bar.w(WIDE),
        Part::Emptied(high) => bar.w(WIDE).h(high),
    };
    let bar = if s.liquid() {
        let cover = match (&part, s.command_pose) {
            (Part::Emptied(_), _) => Cover::Closing,
            (Part::Open, Pose::Grown | Pose::Covered | Pose::Still | Pose::Closed) => Cover::Open,
            _ => Cover::Alone,
        };
        s.moving_glass("command-bar", bar, size::FIELD, corner, dark, cover)
    } else {
        let solid = crate::themes::pane("command-solid", corner, 0).fill(p.float).transition(Transition::none());
        bar.radius(corner).clip_rounded(corner).border(1.0, p.line).shadow(12.0, 40.0, p.shadow).child(solid)
    };
    let grows = small || matches!(s.command_pose, Pose::Growing(_) | Pose::Grown | Pose::Covered);
    let bar = match &s.command {
        Some(edit) => {
            let words = command_content(s, edit, dark).key("command-content").w(WIDE).max_h(480.0);
            let words = if small { words.absolute(0.0, 0.0) } else { words };
            let words = if grows {
                let fade = Transition::asymmetric(Transition::opacity(), Transition::none()).springs(SpringPair::new(motion::POP_IN, motion::INSTANT));
                words.transition(fade).enter_delay(WORDS)
            } else {
                words
            };
            bar.role("dialog").label("Command bar").child(words).child(outside(|s| s.command = None))
        }
        None => bar.a11y_hidden().inert(),
    };
    let around = crate::backdrop::around(s, p, bar, matches!(part, Part::Open));
    let around = el().child(around);
    let around = if s.liquid() && matches!(part, Part::Open) { s.sheet_shadow(around, corner, dark) } else { around };
    let place = col().key("command-place").w(WIDE).child(around).children(step);
    let place = place.anchored("toolbar", Side::Bottom, Align::Center, below).anchored_round();
    Some(if grows || s.still() { place.transition(Transition::none()) } else { place.transition(pop(Side::Bottom, Align::Center)) })
}

impl State {
    /// Whether the command bar lies over the page, on its way back included.
    pub fn command_over(&self) -> bool {
        self.command.is_some() || matches!(self.command_pose, Pose::Growing(_) | Pose::Grown | Pose::Covered | Pose::Leaving(_))
    }

    /// Gives the bar its glass once it stands, and takes it away once it is back in the address
    /// field; true when either is now.
    pub fn poll_command(&mut self, tx: &mut Tx) -> bool {
        match self.command_pose {
            Pose::Growing(since) if self.command.is_some() => match OUT.checked_sub(since.elapsed()) {
                Some(left) if !left.is_zero() => {
                    tx.wake_after(left);
                    false
                }
                _ => {
                    self.command_pose = Pose::Grown;
                    tx.animated();
                    true
                }
            },
            _ if self.command.is_some() => false,
            Pose::Still => {
                self.command_pose = Pose::Closed;
                false
            }
            Pose::Leaving(since) => match BACK.checked_sub(since.elapsed()) {
                Some(left) if !left.is_zero() => {
                    tx.wake_after(left);
                    false
                }
                _ => {
                    self.command_pose = Pose::Closed;
                    true
                }
            },
            Pose::Closed | Pose::Growing(_) | Pose::Grown | Pose::Covered => false,
        }
    }
}
