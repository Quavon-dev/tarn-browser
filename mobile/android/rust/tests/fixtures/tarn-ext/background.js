// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

chrome.runtime.onMessage.addListener((message, sender, sendResponse) => {
  chrome.storage.local.set({ last: message.url }).then(() => sendResponse({ ok: true }));
  return true;
});
