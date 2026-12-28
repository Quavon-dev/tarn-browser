// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.shell

import dev.tarn.android.tablet.Pane
import dev.tarn.android.tablet.Split
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ChromeTest {
    @Test
    fun onlyThePanesDrawnOverAreOutOfReach() {
        fun pane(tab: String, front: Boolean, note: String? = null) = Pane(tab, front, listOf(0f, 0f, 1f, 1f), "$tab.test", tab, null, note, true)
        val split = Split(listOf(pane("n1", true), pane("n2", false), pane("n3", false, "Asleep")), emptyList())
        assertEquals(setOf("n1", "n3"), replaced(split, true))
        assertEquals(setOf("n3"), replaced(split, false))
        assertEquals(emptySet<String>(), replaced(null, true))
    }

    @Test
    fun a_screen_names_its_page_of_settings() {
        assertEquals("", settingsPage("settings"))
        assertEquals("privacy", settingsPage("settings:privacy"))
        assertEquals("spaces", settingsPage("spaces"))
        assertEquals("space:new", settingsPage("space:new"))
        assertNull(settingsPage("page"))
        assertNull(settingsPage("bookmarks"))
        assertNull(settingsPage("settingsOther"))
    }
}
