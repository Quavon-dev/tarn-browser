//! The first launch's movement over the window: the shared glide over the lake to the mark. Any key
//! or click ends it.

use std::cell::Cell;
use std::time::{Duration, Instant};

use browser_core::onboarding::glide::{self, Label};
use browser_core::onboarding::{intro_due, take_intro};
use rune::{Color, El, SurfaceFit, TextStyle, Tx, el, row, text};

use crate::state::State;

const FRAME: Duration = Duration::from_millis(16);

/// Runs from the first frame that shows it.
#[derive(Default)]
pub struct Intro(Cell<Option<Instant>>);

impl Intro {
    fn at(&self) -> f32 {
        let since = self.0.get().map_or(0.0, |start| start.elapsed().as_secs_f32());
        (since / glide::DURATION.as_secs_f32()).min(1.0)
    }
}

impl State {
    /// Plays the intro once, over setup on a first launch.
    pub(super) fn play_intro(&mut self) {
        if self.setup_shown().is_some() && intro_due(&self.core.disk) && take_intro(&self.core.disk) {
            std::thread::spawn(glide::warm);
            self.intro = Some(Intro::default());
        }
    }

    /// Ends the intro; whether one was playing.
    pub fn end_intro(&mut self) -> bool {
        if let Some(setup) = self.setup.as_mut().filter(|_| self.intro.is_some()) {
            setup.clear = Instant::now();
        }
        self.intro.take().is_some()
    }

    pub fn poll_intro(&mut self, tx: &mut Tx) -> bool {
        let Some(intro) = &self.intro else { return false };
        if intro.at() >= 1.0 || self.still() || self.setup_shown().is_none() {
            self.end_intro();
        } else {
            tx.wake_after(FRAME);
        }
        true
    }
}

fn label(words: &'static str, at: Label, weight: f32, colour: u32, w: f32) -> El {
    let line = text(words).font(TextStyle::new(at.size, weight).lh(at.size)).color(Color::srgba(colour));
    row().absolute(at.centre_x - w / 2.0, at.top).w(w).justify_center().opacity(at.opacity).child(line)
}

/// The intro over the whole window, never while nothing may move.
pub fn view(s: &State, (w, h): (f32, f32)) -> Option<El> {
    let intro = s.intro.as_ref().filter(|_| !s.still())?;
    if intro.0.get().is_none() {
        intro.0.set(Some(Instant::now()));
    }
    let (t, tones) = (intro.at(), s.setup_stage_look().glide_palette());
    let ground = Color::srgba(tones.sky[1]);
    let (r, seen) = glide::icon(w, h, t);
    let mark = s.setup.as_ref().and_then(|setup| setup.mark.as_ref()).filter(|_| seen > 0.0);
    let mark = mark.map(|mark| el().absolute(r.x, r.y).size(r.w, r.h).opacity(seen).pixels_fit(mark, SurfaceFit::Fit));
    let hint = text("Press any key to skip").font(TextStyle::new(12.0, 400.0).lh(19.0)).color(Color::srgba(tones.hint));
    let hint = row().key("intro-hint").pin(Some(0.0), None, Some(0.0), Some(24.0)).justify_center().opacity(glide::hint(t)).child(hint);
    let over = el().key("setup-intro").role("button").label(glide::NAME).absolute(0.0, 0.0).size(w, h).clip_rounded(0.0).opacity(glide::veil(t));
    let prims = glide::frame_in(&tones, w, h, t).into_iter().map(super::scenes::unboxed).collect();
    let over = over.fill(ground).on_press(|s: &mut State| _ = s.end_intro()).children(crate::backdrop::paint(prims, [w, h], ground));
    let over = over.children(mark).child(label(glide::NAME, glide::name(w, h, t), 700.0, tones.name, w));
    Some(over.child(label(glide::TAGLINE, glide::tagline(w, h, t), 400.0, tones.tagline, w)).child(hint))
}
