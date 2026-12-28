// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Desktop wiring for opt-in, cookie-less `yt-dlp` downloads.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use browser_core::toast::Tone;
use browser_core::ytdlp::{self, Format};
use gpui::{Context, actions};
use shield::ShieldLevel;
use url::Url;

use crate::browser::{Browser, now};
use crate::downloads::Transfer;
use crate::prefs::Pref;

actions!(tarn, [DownloadMedia, DownloadAudio]);

pub(crate) fn listen(root: gpui::Div, cx: &mut Context<Browser>) -> gpui::Div {
    root.on_action(cx.listener(|b, _: &DownloadMedia, _, cx| b.download_with_ytdlp(Format::Video, cx)))
        .on_action(cx.listener(|b, _: &DownloadAudio, _, cx| b.download_with_ytdlp(Format::Audio, cx)))
}

impl Browser {
    pub(crate) fn download_with_ytdlp(&mut self, format: Format, cx: &mut Context<Self>) {
        let Some(key) = self.model.active else { return };
        let Some(profile_id) = self.profile_of(key) else { return };
        let enabled = self.pref(Pref::YtDlp);
        let raw_url = match self.tab_url(key) {
            Some(u) => u,
            None => return self.show_toast_as(Tone::Warning, "No page is open to download.", None, cx),
        };
        let lockdown = self.level_for_tab(key, &raw_url) == ShieldLevel::Lockdown;
        if !ytdlp::may_use(enabled, key.private, self.model.burner_shown(), lockdown) {
            let message = if !enabled { ytdlp::DISABLED_MESSAGE } else { ytdlp::NOT_HERE_MESSAGE };
            return self.show_toast_as(Tone::Warning, message, None, cx);
        }
        let Some(binary) = ytdlp::binary_path(&self.core.disk) else {
            return self.show_toast_as(Tone::Warning, ytdlp::DISABLED_MESSAGE, None, cx);
        };
        let url = match ytdlp::valid_url(&raw_url) {
            Ok(u) => u,
            Err(message) => return self.show_toast_as(Tone::Warning, message, None, cx),
        };
        let Some(dir) = engine::downloads::default_folder() else {
            return self.show_toast_as(Tone::Warning, "The Downloads folder is not available.", None, cx);
        };
        if let Err(e) = std::fs::create_dir_all(&dir) {
            return self.show_toast_as(Tone::Warning, format!("Cannot access Downloads folder: {e}"), None, cx);
        }

        let transfer_id = now() as u64 ^ (rand_id_salt(url.as_str()));
        let transfer_key = (key.private, profile_id, transfer_id);
        self.set_transfer(transfer_key, Some(Transfer { path: dir.join("yt-dlp"), done: 0, total: None, paused: false, started: now() }), cx);
        self.show_toast_as(Tone::Success, "Starting yt-dlp download…", None, cx);

        let url_str = url.to_string();
        let bin_path = PathBuf::from(binary);
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, mut rx) = futures_channel::mpsc::unbounded::<ytdlp::Progress>();
        let task = cx.background_executor().spawn(async move {
            let res = ytdlp::run(&bin_path, &url_str, format, &dir, cancel, move |p| {
                let _ = tx.unbounded_send(p);
            });
            res.map(|path| {
                let quarantined = engine::downloads::mark_downloaded(&path, Url::parse(&url_str).ok().as_ref());
                (path, quarantined)
            })
        });

        let weak = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            use futures_util::StreamExt;
            while let Some(progress) = rx.next().await {
                if let Some(done) = progress.downloaded {
                    let _ = weak.update(cx, |b, cx| {
                        let existing = b.downloads_popover.transfers.get(&transfer_key).cloned();
                        if let Some(mut t) = existing {
                            t.done = done;
                            t.total = progress.total;
                            b.set_transfer(transfer_key, Some(t), cx);
                        }
                    });
                }
            }
            let result = task.await;
            let _ = weak.update(cx, |b, cx| {
                b.set_transfer(transfer_key, None, cx);
                match result {
                    Ok((path, quarantined)) => {
                        let state = if quarantined { "finished" } else { "finished-unquarantined" };
                        b.store(key.private).add_download(profile_id, url.as_str(), &path.to_string_lossy(), state, now()).ok();
                        b.downloads_popover.changed += 1;
                        b.notify_download(key.private, profile_id, &Ok((path, quarantined)), true, cx);
                    }
                    Err(message) => {
                        b.notify_download(key.private, profile_id, &Err(message), true, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

fn rand_id_salt(url: &str) -> u64 {
    url.bytes().fold(0xcbf2_9ce4_8422_2325u64, |acc, b| (acc ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}
