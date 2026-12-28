// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android

import java.security.GeneralSecurityException

/** The keys of AI providers, sealed by the Android Keystore. Never on the main thread. Null: done, else the sentence to show. */
object Keys {
    private const val SERVICE = "de.quavon.tarn"

    fun set(account: String, value: String): String? = tried("The key could not be saved on this device.") { Host.secretSet("$SERVICE/$account", value) }

    fun delete(account: String): String? = tried("The key could not be removed from this device.") { Host.secretDelete("$SERVICE/$account") }

    private fun tried(failed: String, act: () -> Unit): String? =
        try {
            act()
            null
        } catch (_: GeneralSecurityException) {
            failed
        }
}
