// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use webkit6::gio::PowerProfileMonitor;
use webkit6::gio::prelude::PowerProfileMonitorExt;

/// Whether the system runs in its power saver profile; asked on GTK's thread, where the monitor hears of a change.
pub fn saving() -> bool {
    PowerProfileMonitor::get_default().is_power_saver_enabled()
}
