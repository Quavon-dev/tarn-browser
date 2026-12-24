// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The window's mini-player: which tab's media it shows and the commands its buttons send. Shells
//! ask `page_ops::MediaState` of a tab once the engine says it plays, and again every `POLL` only
//! while `AutoPip::due` names it, so nothing ticks while nothing plays or floats.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use engine::page_scripts::MediaCommand;

use crate::page_ops::MediaState;
use crate::tabs::TabKey;

/// How often a shell asks the shown tab for its media while it plays.
pub const POLL: Duration = Duration::from_secs(2);
/// The least time between two tabs shown because polling saw their video leave Picture in Picture.
const SHOW_EVERY: Duration = Duration::from_secs(60);
/// What the mini-player's back and forward buttons skip, in seconds.
pub const SKIP: f64 = 15.;

/// The mini-player's buttons, in their order, with their accessible names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Back,
    PlayPause,
    Forward,
}

impl Control {
    pub const ALL: [Control; 3] = [Control::Back, Control::PlayPause, Control::Forward];

    pub fn label(self, playing: bool) -> &'static str {
        match self {
            Control::Back => "Back 15 Seconds",
            Control::PlayPause if playing => "Pause",
            Control::PlayPause => "Play",
            Control::Forward => "Forward 15 Seconds",
        }
    }

    pub fn glyph(self, playing: bool) -> &'static str {
        match self {
            Control::Back => "chevron-left",
            Control::PlayPause if playing => "pause",
            Control::PlayPause => "play",
            Control::Forward => "chevron-right",
        }
    }

    pub fn command(self, playing: bool) -> MediaCommand {
        match self {
            Control::Back => MediaCommand::SeekBy(-SKIP),
            Control::PlayPause if playing => MediaCommand::Pause,
            Control::PlayPause => MediaCommand::Play,
            Control::Forward => MediaCommand::SeekBy(SKIP),
        }
    }

    /// `command` as the NSH component's `media` command arguments.
    pub fn args(self, playing: bool) -> serde_json::Value {
        match self.command(playing) {
            MediaCommand::Play => serde_json::json!({ "action": "play" }),
            MediaCommand::Pause => serde_json::json!({ "action": "pause" }),
            MediaCommand::SeekBy(seconds) => serde_json::json!({ "action": "seekBy", "seconds": seconds }),
        }
    }
}

/// The tab whose media the mini-player shows. It takes a tab when its media plays, keeps it while
/// paused, so the user can resume, and lets it go once the tab has no media or closes. Another
/// tab that starts playing takes over from a paused one, not from one still playing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Player {
    shown: Option<(TabKey, MediaState)>,
}

impl Player {
    /// Takes a tab's answer, only for its audible media; true when what shows changed.
    pub fn answer(&mut self, key: TabKey, state: Option<MediaState>) -> bool {
        let state = state.filter(|s| s.audible);
        let before = self.shown.clone();
        match (&self.shown, state) {
            (Some((shown, _)), None) if *shown == key => self.shown = None,
            (_, None) => {}
            (Some((shown, current)), Some(state)) if *shown != key && (current.playing || !state.playing) => {}
            (_, Some(state)) => self.shown = Some((key, state)),
        }
        self.shown != before
    }

    /// Drops `key` once its tab closed, slept or left the window; true when it was shown.
    pub fn forget(&mut self, key: TabKey) -> bool {
        self.shown.as_ref().is_some_and(|(k, _)| *k == key) && self.shown.take().is_some()
    }

    pub fn tab(&self) -> Option<TabKey> {
        self.shown.as_ref().map(|(k, _)| *k)
    }

    /// What the mini-player shows; nothing while `visible`, the tab on screen, is the media's own,
    /// whose page has its controls.
    pub fn shown(&self, visible: &[TabKey]) -> Option<(TabKey, &MediaState)> {
        self.shown.as_ref().filter(|(k, _)| !visible.contains(k)).map(|(k, s)| (*k, s))
    }

    /// Whether the shown tab is due again after `POLL`: only while its media plays.
    pub fn polls(&self) -> bool {
        self.shown.as_ref().is_some_and(|(_, s)| s.playing)
    }

    /// The state after the user pressed `control`, shown until the page's next answer.
    pub fn pressed(&mut self, control: Control) {
        if let (Some((_, state)), Control::PlayPause) = (&mut self.shown, control) {
            state.playing = !state.playing;
        }
    }
}

/// The tabs whose video Tarn moved into Picture in Picture when they left the screen, so only
/// those come back out when the tab returns; one the user moved there stays.
#[derive(Clone, Debug, Default)]
pub struct AutoPip {
    entered: HashSet<TabKey>,
    screen: Vec<TabKey>,
    in_pip: HashSet<TabKey>,
    shown: Option<Instant>,
}

impl AutoPip {
    /// The tabs on screen are now `now`: answers those that left it, whose playing video should
    /// move into Picture in Picture, and those Tarn moved there that are back, whose video
    /// should come out.
    pub fn screen(&mut self, now: Vec<TabKey>) -> (Vec<TabKey>, Vec<TabKey>) {
        let left = self.screen.iter().copied().filter(|k| !now.contains(k)).collect();
        let back = now.iter().copied().filter(|k| self.entered.remove(k)).collect();
        self.in_pip.retain(|k| !now.contains(k));
        self.screen = now;
        (left, back)
    }

    /// `key`'s page answered `result` to `PipMode::Enter`; true when its video should come back out
    /// at once, because the tab is `visible` again before the answer arrived.
    pub fn answered(&mut self, key: TabKey, result: &str, visible: bool) -> bool {
        let entered = result == "pip";
        if entered && !visible {
            self.entered.insert(key);
            self.in_pip.insert(key);
        }
        entered && visible
    }

    /// True once for a tab Tarn moved into Picture in Picture: on its return, or when it goes.
    pub fn take(&mut self, key: TabKey) -> bool {
        self.in_pip.remove(&key);
        self.entered.remove(&key)
    }

    /// `key`'s media answered `state`: true when a video in Picture in Picture, moved there by
    /// Tarn or by the page, came back still playing, as the Picture in Picture window's button to
    /// return does, so its tab should show. Closing that window pauses the video, which shows nothing.
    /// An empty answer, of a page that could not be read, changes nothing.
    /// A shell whose engine sends `PictureInPictureReturn` shows the tab on that event alone; any
    /// other asks `may_show` first.
    pub fn returned(&mut self, key: TabKey, state: Option<&MediaState>) -> bool {
        match state {
            Some(state) if state.pip => {
                self.in_pip.insert(key);
                false
            }
            Some(state) => (self.entered.remove(&key) | self.in_pip.remove(&key)) && state.back,
            None => false,
        }
    }

    /// Whether a tab may show for a return only polling saw: at most once in `SHOW_EVERY`.
    pub fn may_show(&mut self, now: Instant) -> bool {
        let may = self.shown.is_none_or(|at| now.saturating_duration_since(at) >= SHOW_EVERY);
        if may {
            self.shown = Some(now);
        }
        may
    }

    /// The tabs a shell asks for their media again after `POLL`: the one `player` shows while it
    /// plays, and every tab with a video in Picture in Picture, whose return only its answer tells.
    pub fn due(&self, player: &Player) -> Vec<TabKey> {
        let playing = player.tab().filter(|_| player.polls());
        playing.into_iter().chain(self.in_pip.iter().copied().filter(|k| Some(*k) != playing)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(id: store::Id) -> TabKey {
        TabKey { private: false, id }
    }

    fn state(playing: bool, title: &str) -> Option<MediaState> {
        Some(MediaState { playing, title: title.into(), duration: Some(100.), position: Some(1.), audible: true, pip: false, back: playing })
    }

    fn without_media() -> Option<MediaState> {
        MediaState::parse(r#"{"playing":false,"title":"Page","duration":null,"position":null,"audible":false,"pip":false,"back":false}"#)
    }

    #[test]
    fn a_video_returned_from_picture_in_picture_brings_its_tab_back() {
        let mut pip = AutoPip::default();
        pip.screen(vec![key(1)]);
        pip.screen(vec![key(2)]);
        assert!(!pip.answered(key(1), "pip", false));
        let shown = MediaState { pip: true, ..state(true, "Film").unwrap() };
        assert!(!pip.returned(key(1), Some(&shown)), "still in Picture in Picture");
        assert!(pip.returned(key(1), state(true, "Film").as_ref()), "back inline, still playing");
        assert!(!pip.take(key(1)), "answered once");
        assert!(!pip.answered(key(3), "pip", false));
        assert!(!pip.returned(key(3), state(false, "Film").as_ref()), "closed: the video paused");
        assert!(!pip.returned(key(2), state(true, "Song").as_ref()), "a tab Tarn did not move");
    }

    #[test]
    fn a_video_the_page_moved_into_picture_in_picture_brings_its_tab_back_too() {
        let mut pip = AutoPip::default();
        let shown = MediaState { pip: true, ..state(true, "Film").unwrap() };
        assert!(!pip.returned(key(1), Some(&shown)), "the page's own button moved it");
        assert!(pip.returned(key(1), state(true, "Film").as_ref()), "back inline, still playing");
        assert!(!pip.returned(key(1), state(true, "Film").as_ref()), "answered once");
        assert!(!pip.returned(key(2), Some(&shown)));
        assert!(!pip.returned(key(2), state(false, "Film").as_ref()), "closed: the video paused");
        assert!(!pip.returned(key(3), Some(&shown)));
        assert!(!pip.take(key(3)), "a video Tarn did not move does not come back out");
        assert!(!pip.returned(key(3), state(true, "Film").as_ref()), "its tab went");
        assert!(!pip.returned(key(4), Some(&shown)));
        pip.screen(vec![key(4)]);
        assert!(!pip.returned(key(4), state(true, "Film").as_ref()), "its tab is on screen already");
    }

    #[test]
    fn a_page_without_media_ends_its_picture_in_picture() {
        let mut pip = AutoPip::default();
        assert!(!pip.answered(key(1), "pip", false));
        assert!(!pip.returned(key(1), without_media().as_ref()));
        assert!(!pip.returned(key(1), state(true, "Song").as_ref()), "what plays later never was in Picture in Picture");
    }

    #[test]
    fn an_empty_answer_leaves_a_video_in_picture_in_picture_as_it_was() {
        let (mut pip, mut player) = (AutoPip::default(), Player::default());
        pip.screen(vec![key(1)]);
        pip.screen(vec![key(2)]);
        assert!(!pip.answered(key(1), "pip", false));
        assert!(!pip.returned(key(1), None));
        assert_eq!(pip.due(&player), [key(1)]);
        assert_eq!(pip.screen(vec![key(1)]).1, [key(1)], "Tarn still takes it back out with its tab");
        for none in [None, without_media()] {
            player.answer(key(1), state(true, "Song"));
            assert!(player.answer(key(1), none) && player.tab().is_none(), "the mini-player lets go either way");
        }
    }

    #[test]
    fn a_quiet_video_in_picture_in_picture_is_followed_without_taking_the_player() {
        let (mut pip, mut player) = (AutoPip::default(), Player::default());
        let quiet = MediaState { audible: false, pip: true, ..state(false, "Film").unwrap() };
        assert!(!pip.answered(key(1), "pip", false) && !pip.returned(key(1), Some(&quiet)));
        assert!(!player.answer(key(1), Some(quiet.clone())));
        assert_eq!(pip.due(&player), [key(1)], "muted, ended or loading, it is still there");
        assert!(pip.returned(key(1), Some(&MediaState { pip: false, back: true, ..quiet })), "a muted video returns too");
    }

    #[test]
    fn closing_the_window_shows_nothing_while_the_page_plays_on() {
        let mut pip = AutoPip::default();
        assert!(!pip.answered(key(1), "pip", false));
        assert!(!pip.returned(key(1), Some(&MediaState { back: false, ..state(true, "Song").unwrap() })));
    }

    #[test]
    fn a_return_only_polling_saw_shows_a_tab_once_a_minute() {
        let (mut pip, now) = (AutoPip::default(), Instant::now());
        assert!(pip.may_show(now));
        assert!(!pip.may_show(now + SHOW_EVERY / 2), "within the minute");
        assert!(pip.may_show(now + SHOW_EVERY), "a refused one does not push the next back");
    }

    #[test]
    fn a_video_in_picture_in_picture_is_asked_for_while_another_tab_holds_the_player() {
        let (mut pip, mut player) = (AutoPip::default(), Player::default());
        assert!(pip.due(&player).is_empty(), "nothing plays");
        player.answer(key(2), state(true, "Song"));
        assert_eq!(pip.due(&player), [key(2)]);
        let shown = MediaState { pip: true, ..state(true, "Film").unwrap() };
        pip.returned(key(1), Some(&shown));
        assert_eq!(pip.due(&player), [key(2), key(1)], "the page's own window");
        assert!(pip.returned(key(1), state(true, "Film").as_ref()));
        assert_eq!(pip.due(&player), [key(2)], "back in its page");

        pip.answered(key(3), "pip", false);
        assert_eq!(pip.due(&player), [key(2), key(3)], "the window Tarn opened");
        assert!(!pip.returned(key(3), without_media().as_ref()));
        assert_eq!(pip.due(&player), [key(2)], "its page has no media any more");

        player.answer(key(2), None);
        player.answer(key(4), state(true, "Film"));
        pip.returned(key(4), Some(&shown));
        assert_eq!(pip.due(&player), [key(4)], "asked once");
        player.answer(key(4), state(false, "Film"));
        assert_eq!(pip.due(&player), [key(4)], "also while paused in its window");
        pip.take(key(4));
        assert!(pip.due(&player).is_empty());
    }

    #[test]
    fn a_playing_tab_shows_stays_while_paused_and_goes_without_media() {
        let mut player = Player::default();
        assert!(!player.polls() && player.tab().is_none());
        assert!(player.answer(key(1), state(true, "Song")));
        assert!(player.polls());
        assert!(player.answer(key(1), state(false, "Song")));
        assert_eq!(player.tab(), Some(key(1)), "paused media stays to be resumed");
        assert!(!player.polls(), "nothing polls while paused");
        assert!(!player.answer(key(2), None));
        assert!(player.answer(key(1), None));
        assert_eq!(player.tab(), None);
    }

    #[test]
    fn another_tab_takes_over_only_from_paused_media() {
        let mut player = Player::default();
        player.answer(key(1), state(true, "One"));
        assert!(!player.answer(key(2), state(true, "Two")), "the first stays while it plays");
        player.answer(key(1), state(false, "One"));
        assert!(!player.answer(key(2), state(false, "Two")), "a paused tab does not take over");
        assert!(player.answer(key(2), state(true, "Two")));
        assert_eq!(player.tab(), Some(key(2)));
        assert!(!player.forget(key(1)));
        assert!(player.forget(key(2)) && player.tab().is_none());
    }

    #[test]
    fn tabs_leave_and_return_once_each() {
        let mut pip = AutoPip::default();
        assert_eq!(pip.screen(vec![key(1), key(2)]), (vec![], vec![]));
        assert_eq!(pip.screen(vec![key(1), key(2)]), (vec![], vec![]), "nothing changed");
        assert_eq!(pip.screen(vec![key(3)]), (vec![key(1), key(2)], vec![]), "a whole split leaves");
        pip.answered(key(1), "pip", false);
        assert_eq!(pip.screen(vec![key(1)]), (vec![key(3)], vec![key(1)]));
        assert_eq!(pip.screen(vec![key(1), key(2)]), (vec![], vec![]), "back out only once");
    }

    #[test]
    fn only_video_tarn_moved_comes_back_out() {
        let mut pip = AutoPip::default();
        assert!(!pip.answered(key(1), "pip", false));
        assert!(!pip.answered(key(2), "open", false), "the user's own window is not Tarn's");
        assert!(!pip.answered(key(3), "refused", false));
        assert!(pip.take(key(1)) && !pip.take(key(1)), "back out once");
        assert!(!pip.take(key(2)) && !pip.take(key(3)));
        assert!(pip.answered(key(4), "pip", true), "back on screen before the answer: out at once");
        assert!(!pip.take(key(4)));
    }

    #[test]
    fn the_visible_tab_shows_no_mini_player() {
        let mut player = Player::default();
        player.answer(key(1), state(true, "Song"));
        assert_eq!(player.shown(&[key(1)]), None);
        assert_eq!(player.shown(&[key(2)]).map(|(k, s)| (k, s.title.as_str())), Some((key(1), "Song")));
    }

    #[test]
    fn controls_skip_fifteen_seconds_and_toggle_play() {
        assert_eq!(Control::Back.command(true), MediaCommand::SeekBy(-SKIP));
        assert_eq!(Control::Forward.command(false), MediaCommand::SeekBy(SKIP));
        assert_eq!(Control::PlayPause.command(true), MediaCommand::Pause);
        assert_eq!((Control::PlayPause.label(false), Control::PlayPause.glyph(true)), ("Play", "pause"));
        for control in Control::ALL {
            for playing in [true, false] {
                assert_eq!(crate::page_ops::media_command(&control.args(playing)), Some(control.command(playing)));
            }
        }
        let mut player = Player::default();
        player.answer(key(1), state(true, "Song"));
        player.pressed(Control::PlayPause);
        assert!(!player.polls());
        player.pressed(Control::Forward);
        assert_eq!(player.shown(&[]).map(|(_, s)| s.playing), Some(false));
    }
}
