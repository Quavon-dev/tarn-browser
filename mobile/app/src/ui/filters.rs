// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Filter-list bundles from GitHub Releases (S20) on iOS and Android, through `shield::update` as
//! on Linux.

use std::cell::RefCell;
use std::sync::Arc;
use std::time::Duration;

use browser_core::github::Fetch;
use browser_core::site::Sets;
use nsh_core::platform::Lifecycle;
use nsh_core::prelude::*;
use shield::bundle::{FILTER_BUNDLE_URL, VerifiedBundle};
use shield::cache::{self, State, Stored};
use shield::groups::{GROUPS, Inputs, public_key};
use shield::matcher::Matcher;
use shield::update::{self, Update, configured, now};

use super::Ui;
use crate::platform::lists;

thread_local! {
    static MATCHER: RefCell<Option<Matcher>> = const { RefCell::new(None) };
}

pub(super) fn start(ui: Ui) {
    if !configured() {
        return;
    }
    Owner::detached().run(|| {
        drop(spawn(async move {
            let dir = ui.read(|s| s.filters_dir.clone());
            let mut state = cache::load_state(&dir);
            let mobile = Mobile { ui };
            let loaded = update::load(&mobile, &dir, &mut state).await;
            cache::save_state(&dir, &state).ok();
            let error = loaded.err().filter(|_| state.version.is_some());
            ui.act(|s| {
                s.filters_loaded(error);
                Vec::new()
            });
            update::keep_checking(&mobile, &dir, &mut state).await;
        }));
    });
}

#[derive(Default)]
struct Staged {
    matcher: Option<Matcher>,
    compiled: Vec<(&'static str, Stored)>,
}

struct Mobile {
    ui: Ui,
}

impl update::Steps for Mobile {
    type Staged = Staged;

    fn updates(&self) -> bool {
        untracked(lifecycle) == Lifecycle::Active && self.ui.read(|s| s.filters.updates)
    }

    fn installed(&self) -> bool {
        self.ui.read(|s| s.filters.installed.is_some())
    }

    async fn blocking<T: Send + 'static>(&self, work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
        blocking(work).await.unwrap_or_else(|e| Err(e.to_string()))
    }

    async fn download(&self, last: Option<u64>) -> Result<Option<Update>, String> {
        self.blocking(move || {
            let net = crate::platform::Transport;
            update::download(|url, max| net.get(url, max).map_err(|e| e.describe()), FILTER_BUNDLE_URL, &public_key(), last, now())
        })
        .await
    }

    async fn prepare(&self, bundle: Arc<VerifiedBundle>, state: &State) -> (Staged, Result<(), String>) {
        let inputs = match self.blocking(move || Ok(Arc::new(Inputs::new(&bundle)))).await {
            Ok(inputs) => inputs,
            Err(e) => return (Staged::default(), Err(e)),
        };
        if !lists::RULE_LISTS {
            let built =
                self.blocking(move || Ok(Matcher::new(&Inputs::refs(&inputs.ads), &Inputs::refs(&inputs.trackers), &Inputs::refs(&inputs.annoyances)))).await;
            return match built {
                Ok(matcher) => (Staged { matcher: Some(matcher), compiled: Vec::new() }, Ok(())),
                Err(e) => (Staged::default(), Err(e)),
            };
        }
        let mut staged = Staged::default();
        let mut first_error = None;
        for group in GROUPS {
            let (inputs, known) = (inputs.clone(), state.compiled.get(group).cloned());
            let result = self
                .blocking(move || {
                    let key = inputs.key(group);
                    if let Some(chunks) = known.filter(|k| k.fingerprint == key).map(|k| k.chunks)
                        && lists::look_up(group, &key, chunks).is_ok()
                    {
                        return Ok(Stored { fingerprint: key, chunks });
                    }
                    let chunks = inputs.convert(group);
                    let count = chunks.len();
                    lists::compile(group, &key, chunks).map(|()| Stored { fingerprint: key, chunks: count })
                })
                .await;
            match result {
                Ok(compiled) => staged.compiled.push((group, compiled)),
                Err(e) => drop(first_error.get_or_insert(e)),
            }
        }
        (staged, first_error.map_or(Ok(()), Err))
    }

    fn commit(&self, staged: Staged, state: &mut State) {
        if let Some(matcher) = staged.matcher {
            MATCHER.set(Some(matcher));
        }
        state.compiled.extend(staged.compiled.into_iter().map(|(group, compiled)| (group.to_owned(), compiled)));
        lists::commit();
    }

    fn discard(&self) {
        lists::discard();
    }

    async fn install(&self, bundle: Arc<VerifiedBundle>) -> Result<(), String> {
        let (mut wanted, mut switches) = self.ui.read(|s| (s.set_categories(), s.set_switches()));
        loop {
            let (asked, shared) = (wanted.clone(), bundle.clone());
            let sets = self.blocking(move || Ok(Sets::from_bundle(&shared, &asked))).await?;
            lists::install_sets(sets, &self.ui.read(|s| s.set_categories()));
            self.blocking(lists::sets_live).await?;
            match self.ui.read(|s| s.sets_to_decode(&wanted, switches).map(|more| (more, s.set_switches()))) {
                Some((more, now)) => (wanted, switches) = (more, now),
                None => break,
            }
        }
        switched(self.ui);
        self.ui.act(|s| {
            s.filters.installed(&bundle);
            *s.core.youtube_script.borrow_mut() = shield::youtube::script(&shield::youtube::config(&bundle));
            if shield::revocations::of(&bundle).is_some_and(|list| browser_core::theme_library::merge_revocations(&s.core.disk, &list)) {
                s.apply_theme();
            }
            Vec::new()
        });
        Ok(())
    }

    fn checked(&self, result: Result<(), String>) {
        self.ui.act(|s| {
            s.filters.checked(result);
            Vec::new()
        });
    }

    async fn tick(&self) {
        timer(Duration::from_secs(update::TICK_SECS)).await;
    }
}

/// Android's matcher keeps only the switched-on groups; iOS views follow their `lists` prop.
pub(super) fn switched(ui: Ui) {
    let (ads, trackers, annoyances) = ui.read(|s| (s.filter_switch("block_ads"), s.filter_switch("block_trackers"), s.filter_switch("block_annoyances")));
    lists::install_matcher(MATCHER.with_borrow(|m| m.as_ref().map(|m| m.only(ads, trackers, annoyances))));
}

/// A domain-set switch changed: what is off goes at once; what is on is read from the cache and
/// installed for the categories still on when the read ends.
pub(super) fn sets_switched(ui: Ui, change: crate::filters::SetsChange) {
    lists::install_sets(Sets::default(), &change.keep);
    if !change.read || !configured() {
        return;
    }
    let dir = ui.read(|s| s.filters_dir.clone());
    let wanted = change.keep;
    Owner::detached().run(|| {
        drop(spawn(async move {
            let read = blocking(move || {
                let read = || cache::read(&dir, &public_key()).map(|b| (b.version, Sets::from_bundle(&b, &wanted)));
                read().or_else(|_| read())
            })
            .await;
            let error = match read {
                Ok(Ok((version, sets))) => {
                    if let Some(keep) = ui.read(|s| s.cached_sets_keep(version)) {
                        lists::install_sets(sets, &keep);
                    }
                    return;
                }
                Ok(Err(shield::bundle::BundleError::Missing(_))) => return,
                Ok(Err(e)) => update::describe(&e),
                Err(e) => e.to_string(),
            };
            ui.act(|s| {
                s.sets_unread(&error);
                Vec::new()
            });
        }));
    });
}
