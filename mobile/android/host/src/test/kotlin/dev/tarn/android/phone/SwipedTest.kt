// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import java.util.concurrent.CancellationException
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class SwipedTest {
    @Test
    fun aSwipeCutShortPutsBackWhatItMoved() {
        val done = mutableListOf<String>()
        assertThrows(CancellationException::class.java) {
            cutShort<Unit>({ done += "put back" }) {
                done += "moved"
                throw CancellationException()
            }
        }
        assertEquals(listOf("moved", "put back"), done)
        assertEquals(1, cutShort({ done += "put back" }) { 1 })
        assertEquals("a swipe that ends keeps what it did", 2, done.size)
    }
}
