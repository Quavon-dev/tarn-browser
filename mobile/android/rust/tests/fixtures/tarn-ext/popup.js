// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

chrome.storage.local.get('last').then(items => {
  document.getElementById('out').textContent = items.last || 'empty';
});
