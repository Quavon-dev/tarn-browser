// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

chrome.runtime.onMessage.addListener((message, sender, respond) => {
  chrome.action.setBadgeText({ text: 'ok' });
  respond({ echo: message.hello + ' via ' + (sender.tab ? 'tab' : 'page') });
});
