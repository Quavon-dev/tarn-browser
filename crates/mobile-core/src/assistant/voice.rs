// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Asking by voice (S41): `browser_core::voice` decides when a press listens and what it puts in
//! the question field; a timer takes the recogniser's reports in while one does.

use std::time::Instant;

use browser_core::voice::{self, Act, Voice};

use super::*;

const TICK_MS: u64 = 200;
const NOTICE_TIME: Duration = Duration::from_secs(5);

#[derive(Default)]
pub(super) struct Listener {
    voice: Voice,
    notice: Option<(&'static str, Instant)>,
    timed: bool,
}

impl<D: Platform> Shell<D> {
    fn voice_does(&mut self, act: Act) {
        match act {
            Act::Start => D::Device::listen(),
            Act::Stop => D::Device::stop_listening(),
            Act::None => {}
        }
    }

    /// A press that holds the microphone, or an activation that is not held.
    fn voice_press(&mut self, now: Instant, press: fn(&mut Voice, Option<Origin>, &str, Instant) -> Act) {
        let origin = self.assistant_origin();
        let act = press(&mut self.chat.listener.voice, origin, &self.chat.question, now);
        self.chat.listener.notice = (!self.chat.listener.voice.active()).then_some((NOT_HERE, now));
        self.voice_does(act);
    }

    fn voice_tick(&mut self, now: Instant, reads: bool) {
        let origin = self.assistant_origin();
        for heard in D::Device::heard() {
            let notice = voice::notice(&heard);
            if let Some(text) = self.chat.listener.voice.heard(heard) {
                self.chat.place(text);
                self.chat.typing = false;
            }
            self.chat.listener.notice = notice.map(|n| (n, now)).or(self.chat.listener.notice);
        }
        let act = if self.chat.open { self.chat.listener.voice.check(origin, now) } else { self.chat.listener.voice.abandon() };
        self.voice_does(act);
        let open = self.chat.open;
        let over = |since: Instant| if reads { !open } else { now.saturating_duration_since(since) >= NOTICE_TIME };
        self.chat.listener.notice.take_if(|(_, since)| over(*since));
    }

    /// What the microphone does and says, where the device recognises speech itself.
    pub(super) fn voice_part(&self, now: Instant) -> Value {
        if !D::Device::LISTENS {
            return Value::Null;
        }
        let Listener { voice, notice, .. } = &self.chat.listener;
        json!({
            "label": voice::HOLD, "glyph": "mic", "on": voice.active(),
            "text": if voice.active() { Some(voice::LISTENING) } else { notice.map(|(text, _)| text) },
            "left": voice.active().then(|| format!("{} s", voice.left(now))),
            "press": does("press"), "lift": does("lift"), "toggle": does("listen"),
        })
    }
}

fn does(act: &str) -> Value {
    json!({ "do": "assistant", "act": act })
}

/// Runs a command of the microphone; `None` for another of the panel's.
pub(super) fn run<D: Platform>(s: &mut Shell<D>, act: &str, now: Instant, reads: bool) -> Option<Out> {
    let before = s.voice_part(now);
    match act {
        "press" if s.chat.open && D::Device::LISTENS => s.voice_press(now, Voice::press),
        "listen" if s.chat.open && D::Device::LISTENS => s.voice_press(now, Voice::toggle),
        "lift" => {
            let act = s.chat.listener.voice.release();
            s.voice_does(act);
        }
        "voiceAway" => {
            let act = s.chat.listener.voice.abandon();
            s.voice_does(act);
        }
        "voiceTick" => {
            s.chat.listener.timed = false;
            let placed = s.chat.placed;
            s.voice_tick(now, reads);
            if s.chat.placed == placed && s.voice_part(now) == before {
                return Some(Out { asks: timer(s).into_iter().collect(), ..Out::default() });
            }
        }
        _ => return None,
    }
    Some(Out { asks: timer(s).into_iter().collect(), ..Out::of(Change::Screen) })
}

fn timer<D: Platform>(s: &mut Shell<D>) -> Option<Value> {
    let listener = &mut s.chat.listener;
    if !listener.voice.active() && listener.notice.is_none() || std::mem::replace(&mut listener.timed, true) {
        return None;
    }
    Some(json!({ "do": "later", "ms": TICK_MS, "call": does("voiceTick") }))
}
