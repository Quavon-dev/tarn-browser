// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android

import dev.tarn.android.cards.Runner
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Test

class PrivateSpaceTest {
    private val context = Runner.instance.targetContext
    private val before = Host.privateSession

    @After
    fun close() {
        Host.privateSession = before
    }

    @Test
    fun aPickedCopyGoesWithItsSession() {
        fun copy(session: String?) = PrivateSpace.pickedCopy(context.also { Host.privateSession = session })
        val (one, two) = "1".repeat(32) to "2".repeat(32)
        val copies = listOf(copy(one), copy(two), copy(null))
        PrivateSpace.sweepSession(context, one)
        assertEquals(listOf(false, true, true), copies.map { it.exists() })
        PrivateSpace.sweep(context, false)
        assertEquals("one whose session ended unseen", listOf(false, false, true), copies.map { it.exists() })
        PrivateSpace.sweepCopies(context)
        assertEquals(false, copies.last().exists())
    }
}
