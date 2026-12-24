// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

/// A hidden view's size, so pages lay out as in a window.
const FRAME: (f64, f64) = (1280., 800.);

/// What an event of a hidden view asks for. Prompts, pop-ups and everything else are dropped,
/// which declines and refuses them.
#[derive(Debug, PartialEq)]
pub(crate) enum Step {
    Read(Url, String),
    Rebuild(Url),
    Skip,
    Keep,
}

pub(crate) fn step(event: Event, committed: bool) -> Step {
    match event {
        Event::Finished { url, title, .. } => Step::Read(url, title),
        Event::RebuildForLink(url) | Event::ShieldLevelChanged(url) => Step::Rebuild(url),
        Event::Failed { code, .. } if IGNORED_LOAD_ERRORS.contains(&code) => Step::Keep,
        Event::Failed { .. } | Event::CertificateError { .. } | Event::WebEngineOutdated | Event::ContentProcessTerminated | Event::Closed => Step::Skip,
        Event::Blocked { .. } | Event::AgentHeld(_) | Event::HttpsRefused(_) | Event::WebEngineRequired(_) if !committed => Step::Skip,
        _ => Step::Keep,
    }
}

impl Browser {
    /// A view the user never sees, in `data` or else the profile's own store, without extensions
    /// or the inspector, refusing every download, whose every address and redirect hop must pass
    /// `gate`; it loads `url` as a page's link, never as the user's own. Its events go to `msg`
    /// with the generation returned.
    pub(crate) fn hidden_view(
        &mut self,
        profile_id: Id,
        url: &Url,
        data: Option<&DataStore>,
        msg: fn(u64, Event) -> Msg,
        gate: engine::agent_scripts::Gate,
    ) -> Option<(u64, WebView)> {
        let host = self.host.clone()?;
        self.next_generation += 1;
        let (generation, events) = (self.next_generation, self.events.clone());
        let sink: Rc<dyn Fn(Event)> = Rc::new(move |event| drop(events.unbounded_send(msg(generation, event))));
        let view = self.make_view(&host, (false, profile_id, None), url.as_str(), Some(data), sink)?;
        view.set_agent_gate(Some(gate));
        view.refuse_downloads();
        view.set_passkeys(false);
        view.set_frame(0., 0., FRAME.0, FRAME.1);
        view.set_visible(false);
        view.load_link(url, None);
        Some((generation, view))
    }

    /// The level each address has in the profile's normal store, Lockdown when it is not open.
    pub(crate) fn level_in(&self, profile: Id) -> impl Fn(&Url) -> ShieldLevel + use<> {
        let core = self.core.clone();
        move |u: &Url| core.level(false, profile, Some(u)).unwrap_or(ShieldLevel::Lockdown)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn a_hidden_view_reads_once_loaded_and_skips_a_page_it_cannot_show() {
        let finished = Event::Finished { url: url("https://a.test/"), title: "A".into(), can_go_back: false, can_go_forward: false };
        assert_eq!(step(finished, true), Step::Read(url("https://a.test/"), "A".into()));
        assert_eq!(step(Event::RebuildForLink(url("https://b.test/")), false), Step::Rebuild(url("https://b.test/")));
        assert_eq!(step(Event::Failed { url: None, code: -999, message: String::new() }, false), Step::Keep, "a load the next one replaced");
        assert_eq!(step(Event::Failed { url: None, code: -1003, message: String::new() }, false), Step::Skip);
        assert_eq!(step(Event::AgentHeld(url("http://192.168.1.1/")), false), Step::Skip, "a hop the gate refused");
        let blocked = || Event::Blocked { url: url("https://ads.test/"), message: String::new(), category: None };
        assert_eq!(step(blocked(), false), Step::Skip);
        assert_eq!(step(blocked(), true), Step::Keep, "the page shown stays");
        assert_eq!(step(Event::PopupBlocked(None), false), Step::Keep);
        assert_eq!(step(Event::OpenTab { url: url("https://c.test/"), from: None, background: false, split: false }, true), Step::Keep, "never opened");
    }
}
