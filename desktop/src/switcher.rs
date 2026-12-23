//! The recent-tab switcher: hold ⌃ and press Tab to step through the space's tabs, most recently
//! used first; letting go shows the one picked. A quick press and release goes back and forth
//! between two tabs without anything appearing.

use std::time::{Duration, Instant};

use browser_core::switcher::{MAX_CARDS, SHOW_DELAY, Switcher};
use rune::{Color, El, SpringPair, Transition, Tx, col, el, row, text};

use crate::design::{Palette, motion, radius, space, text as type_};
use crate::state::State;
use crate::views::{favicon, key_id};

const CARD: f32 = 104.0;
/// How often the held keys are looked at.
const WATCH: Duration = Duration::from_millis(16);

impl State {
    pub fn press_switcher(&mut self, forward: bool) {
        let (mut open, since) = self.switcher.take().map_or((None, Instant::now()), |(s, at)| (Some(s), at));
        Switcher::press(&mut open, &self.model, forward, MAX_CARDS);
        self.switcher = open.map(|s| (s, since));
    }

    /// Shows the strip once the keys have been held a moment, and the picked tab once they are let
    /// go (`held` false); true when something changed, and how long until the next look.
    pub fn poll_switcher(&mut self, held: bool) -> (bool, Option<Duration>) {
        let Some((switcher, since)) = &mut self.switcher else { return (false, None) };
        if !held {
            let key = switcher.selected();
            self.switcher = None;
            self.select_key(key);
            return (true, None);
        }
        let appears = !switcher.shown && since.elapsed() >= SHOW_DELAY;
        switcher.shown |= appears;
        (appears, Some(WATCH))
    }
}

pub fn view(s: &State, p: &Palette, dark: bool) -> Option<El> {
    let (switcher, _) = s.switcher.as_ref().filter(|(sw, _)| sw.shown)?;
    let mut strip = row()
        .key("switcher")
        .role("listbox")
        .label("Recent tabs")
        .padding(space::S4)
        .gap(space::S2)
        .radius(radius::FLOAT + space::S4)
        .fill(p.float)
        .border(1.0, p.line)
        .shadow(16.0, 48.0, p.shadow)
        .transition(Transition::scale(0.97).springs(SpringPair::new(motion::POP_IN, motion::EXIT)));
    for (i, t) in switcher.order.iter().enumerate().filter_map(|(i, k)| Some((i, s.tab(*k)?))) {
        let on = i == switcher.index;
        let key = t.key;
        strip = strip.child(
            col()
                .key(format!("recent-{}", key_id(key)))
                .role("option")
                .label(t.title.clone())
                .w(CARD)
                .shrink()
                .min_w(48.0)
                .px(space::S3)
                .py(space::S5)
                .gap(space::S4)
                .items_center()
                .radius(radius::FLOAT)
                .fill(if on { p.press } else { Color::TRANSPARENT })
                .hover_fill(p.hover)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    s.switcher = None;
                    s.select_key(key);
                    tx.instant();
                })
                .child(favicon(t, 32.0, p, dark))
                .child(text(t.title.clone()).font(type_::LABEL).color(if on { p.ink } else { p.ink_muted }).truncate().max_w(CARD - 2.0 * space::S3)),
        );
    }
    Some(el().key("switcher-place").pin(Some(space::S7), Some(0.0), Some(space::S7), Some(0.0)).center().child(strip))
}
