// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

document.documentElement.dataset.tarnFixture = 'content';
chrome.runtime.sendMessage({ from: 'content', url: location.href }).then(reply => {
  document.documentElement.dataset.tarnFixtureReply = String(reply && reply.ok);
});
