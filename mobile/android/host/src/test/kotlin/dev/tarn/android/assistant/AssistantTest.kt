// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.assistant

import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.IntSize
import org.junit.Assert.assertEquals
import org.junit.Test

class AssistantTest {
    private val tablet = IntSize(1280, 800)

    @Test
    fun the_panel_lies_at_the_end_side_clear_of_every_edge() {
        assertEquals(Rect(876f, 42f, 1268f, 728f), Density(1f).side(tablet, 0, 30, 0, 60, false))
        assertEquals(Rect(32f, 42f, 424f, 728f), Density(1f).side(tablet, 20, 30, 0, 60, true))
    }

    @Test
    fun large_text_widens_the_panel_to_half_of_the_room_at_most() {
        assertEquals(640f, Density(1f, 2f).side(tablet, 0, 0, 0, 0, false).width)
    }

    @Test
    fun a_keyboard_that_leaves_no_room_turns_nothing_inside_out() {
        assertEquals(0f, Density(1f).side(IntSize(800, 360), 0, 24, 0, 340, false).height)
    }
}
