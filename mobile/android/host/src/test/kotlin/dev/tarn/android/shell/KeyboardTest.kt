// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.shell

import androidx.compose.ui.geometry.Rect
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class KeyboardTest {
    private fun of(code: String, ctrl: Boolean = false, alt: Boolean = false, shift: Boolean = false, meta: Boolean = false) = keys("KEYCODE_$code", ctrl, alt, shift, meta)

    @Test
    fun `keys are named as the core names them`() {
        assertEquals("ctrl+shift+t", of("T", ctrl = true, shift = true))
        assertEquals("alt+left", of("DPAD_LEFT", alt = true))
        assertEquals("ctrl+pagedown", of("PAGE_DOWN", ctrl = true))
        assertEquals("ctrl+alt+shift+cmd+[", of("LEFT_BRACKET", ctrl = true, alt = true, shift = true, meta = true))
        assertEquals("ctrl+1", of("NUMPAD_1", ctrl = true))
        assertEquals("ctrl+=", of("NUMPAD_ADD", ctrl = true))
    }

    @Test
    fun `typing never reaches the core, Esc does`() {
        assertNull(of("A"))
        assertNull(of("A", shift = true))
        assertNull(of("TAB"))
        assertEquals("escape", of("ESCAPE"))
    }

    @Test
    fun `panes share the room and leave a gap between them only`() {
        val room = Rect(100f, 20f, 1100f, 820f)
        assertEquals(Rect(100f, 20f, 598f, 820f), pane(listOf(0f, 0f, 0.5f, 1f), room, 4f))
        assertEquals(Rect(602f, 422f, 1100f, 820f), pane(listOf(0.5f, 0.5f, 0.5f, 0.5f), room, 4f))
    }
}
