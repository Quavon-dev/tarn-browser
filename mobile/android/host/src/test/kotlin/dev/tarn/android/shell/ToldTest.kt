// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.shell

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ToldTest {
    @Test
    fun aLateAnswerDoesNotUndoWhatWasTypedSince() {
        val told = Told()
        for (text in listOf("l", "lo", "loc", "lo")) told.tell(text)
        for (text in listOf("l", "loc", "lo")) assertFalse(text, told.news(text))
    }

    @Test
    fun theCoresOwnTextIsTaken() {
        val told = Told()
        told.tell("tar")
        assertTrue(told.news("https://tarn.dev/"))
        assertTrue("an answer that never came is forgotten", told.news("tar"))
        told.tell("")
        told.forget()
        assertTrue(told.news(""))
    }
}
