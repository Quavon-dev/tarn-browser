// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

chrome.storage.local.get('seen').then(v => { document.getElementById('seen').textContent = 'seen ' + v.seen; });
