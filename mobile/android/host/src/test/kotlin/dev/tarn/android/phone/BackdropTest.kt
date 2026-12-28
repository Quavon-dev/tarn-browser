// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import androidx.compose.ui.graphics.Color
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Test

class BackdropTest {
    /** What `mobile_core::frame::pack` gives for one shape of each kind, as its own test has it. */
    private val frame =
        floatArrayOf(0f, 1f, 2f, 3f, 4f, 5f, 1f, 4386f, 13124f, 65535f, 65535f, 90f) +
            floatArrayOf(1f, 6f, 7f, 8f, 2f, 0f, 255f, 0f, 0f, 0f) +
            floatArrayOf(2f, 1f, 1f, 2f, 2f, 0.5f, 43707f, 52445f) +
            floatArrayOf(3f, 3f, 4f, 10f, 258f, 1023f, 2f, 126f, 233f) +
            floatArrayOf(4f, 1f, 2f, 3f, 4f, 1f, 0.5f, 40f) +
            floatArrayOf(5f, 1f, 2f, 3f, 258f, 1023f, 0f, 0.9f, 0.42f, 0.45f, 0.67f, 0.1f, 1f, 0f)

    @Test
    fun everyShapeEndsWhereTheNextBegins() {
        val starts = generateSequence(0) { it + length(frame, it) }.takeWhile { it < frame.size }.toList()
        assertEquals(listOf(0f, 1f, 2f, 3f, 4f, 5f), starts.map { frame[it] })
        assertEquals(frame.size, starts.last() + length(frame, starts.last()))
    }

    @Test
    fun anUnknownShapeEndsTheFrame() = assertEquals(3, length(floatArrayOf(9f, 1f, 2f), 0))

    @Test
    fun aPackedColourKeepsAllOfItsBits() {
        assertEquals(0x44112233, packed(frame, 7))
        assertEquals(-1, packed(frame, 9))
        assertEquals(0xddaabbcc.toInt(), packed(frame, 28))
    }

    @Test
    fun aGradientRunsTheWayCssAnglesPoint() {
        assertArrayEquals(floatArrayOf(0f, -20f, 0f, 20f), ends(180f, 100f, 40f), 1e-3f)
        assertArrayEquals(floatArrayOf(-50f, 0f, 50f, 0f), ends(90f, 100f, 40f), 1e-3f)
    }

    @Test
    fun aColourIsReadWithItsAlphaLast() = assertEquals(Color(0xa7131a24), rgba("#131a24a7"))
}
