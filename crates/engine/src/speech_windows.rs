// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Read-aloud with Windows' on-device speech synthesizer, played through a media player.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use windows::Foundation::TypedEventHandler;
use windows::Media::Core::MediaSource;
use windows::Media::Playback::MediaPlayer;
use windows::Media::SpeechSynthesis::{SpeechSynthesizer, VoiceInformation};
use windows::core::HSTRING;

/// The middle of the 0 to 1 range `speak` takes, as on macOS; Windows speaks it at normal speed.
pub const DEFAULT_RATE: f32 = 0.5;

/// Stops speaking when dropped. Windows' speech objects live on a thread of their own: making them,
/// and calling them, can take seconds.
pub struct Speech {
    asks: Sender<Ask>,
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    /// From `speak` until the audio ended, failed or was stopped.
    speaking: AtomicBool,
    paused: AtomicBool,
    failed: AtomicBool,
    /// Bumped by `speak` and `stop`, so audio still being made for an earlier utterance never plays.
    generation: AtomicU64,
}

enum Ask {
    Speak { text: String, rate: f32, language: Option<String>, generation: u64 },
    Pause,
    Resume,
    Stop,
}

impl Speech {
    /// Starts at once; `failed` says later when the system cannot speak.
    pub fn new() -> Option<Self> {
        Some(Self::with(|| Ok((SpeechSynthesizer::new()?, MediaPlayer::new()?))))
    }

    fn with(make: impl FnOnce() -> windows::core::Result<(SpeechSynthesizer, MediaPlayer)> + Send + 'static) -> Self {
        let (asks, asked) = channel();
        let shared = Arc::new(Shared::default());
        let own = shared.clone();
        std::thread::spawn(move || {
            if make().and_then(|(synthesizer, player)| serve(&synthesizer, &player, &asked, &own)).is_err() {
                own.failed.store(true, Ordering::Release);
            }
        });
        Speech { asks, shared }
    }

    /// Speaks `text` in place of what is playing. `rate` runs from 0 to 1; `language` is a BCP 47
    /// tag, and without one, or without a voice for it, the system voice speaks.
    pub fn speak(&self, text: &str, rate: f32, language: Option<&str>) {
        let generation = self.shared.generation.fetch_add(1, Ordering::AcqRel) + 1;
        self.shared.paused.store(false, Ordering::Release);
        self.shared.speaking.store(true, Ordering::Release);
        self.ask(Ask::Speak { text: text.to_owned(), rate, language: language.map(str::to_owned), generation });
    }

    /// True while an utterance is being made, playing or paused.
    pub fn is_speaking(&self) -> bool {
        self.shared.speaking.load(Ordering::Acquire) && !self.failed()
    }

    /// True once the system turned out to have no speech synthesizer or no way to play it.
    pub fn failed(&self) -> bool {
        self.shared.failed.load(Ordering::Acquire)
    }

    pub fn pause(&self) {
        self.shared.paused.store(true, Ordering::Release);
        self.ask(Ask::Pause);
    }

    pub fn resume(&self) {
        self.shared.paused.store(false, Ordering::Release);
        self.ask(Ask::Resume);
    }

    pub fn stop(&self) {
        self.shared.generation.fetch_add(1, Ordering::AcqRel);
        self.shared.speaking.store(false, Ordering::Release);
        self.ask(Ask::Stop);
    }

    fn ask(&self, ask: Ask) {
        let _ = self.asks.send(ask);
    }
}

impl Drop for Speech {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Does what is asked until the `Speech` is dropped.
fn serve(synthesizer: &SpeechSynthesizer, player: &MediaPlayer, asked: &Receiver<Ask>, shared: &Arc<Shared>) -> windows::core::Result<()> {
    let ended = shared.clone();
    player.MediaEnded(&TypedEventHandler::new(move |_, _| {
        ended.speaking.store(false, Ordering::Release);
        Ok(())
    }))?;
    let failed = shared.clone();
    player.MediaFailed(&TypedEventHandler::new(move |_, _| {
        failed.speaking.store(false, Ordering::Release);
        Ok(())
    }))?;
    for ask in asked {
        match ask {
            Ask::Speak { text, rate, language, generation } => {
                let current = || shared.generation.load(Ordering::Acquire) == generation;
                if current() && play(synthesizer, player, &text, rate, language.as_deref(), shared, current).is_err() && current() {
                    shared.speaking.store(false, Ordering::Release);
                }
            }
            Ask::Pause => drop(player.Pause()),
            Ask::Resume => drop(player.Play()),
            Ask::Stop => {
                let _ = player.Pause();
                let _ = player.SetSource(None);
            }
        }
    }
    Ok(())
}

fn play(
    synthesizer: &SpeechSynthesizer,
    player: &MediaPlayer,
    text: &str,
    rate: f32,
    language: Option<&str>,
    shared: &Shared,
    current: impl Fn() -> bool,
) -> windows::core::Result<()> {
    if let Ok(options) = synthesizer.Options() {
        let _ = options.SetSpeakingRate(speaking_rate(rate));
    }
    if let Some(voice) = language.and_then(voice_for) {
        let _ = synthesizer.SetVoice(&voice);
    }
    let stream = synthesizer.SynthesizeTextToStreamAsync(&HSTRING::from(text))?.get()?;
    if !current() {
        return Ok(());
    }
    player.SetSource(&MediaSource::CreateFromStream(&stream, &stream.ContentType()?)?)?;
    if shared.paused.load(Ordering::Acquire) { Ok(()) } else { player.Play() }
}

/// macOS's 0 to 1 rate, normal at a half, as Windows' multiple of normal speed (0.5 to 3 here).
fn speaking_rate(rate: f32) -> f64 {
    let rate = f64::from(rate.clamp(0., 1.));
    if rate <= 0.5 { 0.5 + rate } else { 1.0 + (rate - 0.5) * 4.0 }
}

/// The first installed voice whose language starts with `language`, ignoring case.
fn voice_for(language: &str) -> Option<VoiceInformation> {
    let language = language.to_ascii_lowercase();
    SpeechSynthesizer::AllVoices().ok()?.into_iter().find(|v| v.Language().is_ok_and(|l| l.to_string().to_ascii_lowercase().starts_with(&language)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    use windows::Win32::Foundation::E_FAIL;

    /// A speech whose set-up waits for `ready` and then fails.
    fn slow() -> (Speech, Sender<()>) {
        let (ready, wait) = channel();
        let make = move || {
            let _ = wait.recv_timeout(Duration::from_secs(20));
            Err(E_FAIL.into())
        };
        (Speech::with(make), ready)
    }

    fn until(done: impl Fn() -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !done() {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn nothing_waits_for_the_set_up_and_a_failed_one_is_told() {
        let start = Instant::now();
        let (speech, ready) = slow();
        speech.speak("a", DEFAULT_RATE, None);
        speech.pause();
        speech.resume();
        assert!(speech.is_speaking() && !speech.failed());
        speech.stop();
        assert!(!speech.is_speaking());
        speech.speak("b", DEFAULT_RATE, None);
        assert!(speech.is_speaking() && start.elapsed() < Duration::from_secs(10));
        ready.send(()).unwrap();
        until(|| speech.failed());
        assert!(!speech.is_speaking());
        speech.speak("c", DEFAULT_RATE, None);
        assert!(!speech.is_speaking());
    }

    #[test]
    fn a_reader_closed_during_the_set_up_leaves_no_thread_behind() {
        let start = Instant::now();
        let (speech, ready) = slow();
        speech.speak("a", DEFAULT_RATE, None);
        let left = Arc::downgrade(&speech.shared);
        drop(speech);
        assert!(start.elapsed() < Duration::from_secs(10) && left.strong_count() == 1);
        ready.send(()).unwrap();
        until(|| left.strong_count() == 0);
    }

    #[test]
    fn rates_map_onto_windows_speeds() {
        assert_eq!(speaking_rate(DEFAULT_RATE), 1.0);
        assert_eq!(speaking_rate(0.), 0.5);
        assert_eq!(speaking_rate(1.), 3.0);
    }
}
