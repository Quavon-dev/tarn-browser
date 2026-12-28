// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.shell

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Test

class KeptTest {
    private val kept = Kept()
    private val button = Runnable {}
    private val row = Runnable {}

    @Test
    fun aQuestionOverAMenuReturnsToTheMenuAndThatToItsButton() {
        assertNull(kept.at(1) { button })
        assertNull(kept.at(2) { row })
        assertSame(row, kept.at(1) { null })
        assertSame(button, kept.at(0) { null })
    }

    @Test
    fun aPlaceInAPageIsForgottenOnceAnotherTabIsShown() {
        var (tab, returns) = "n1" to 0
        val back = onlyIn(tab, { tab }) { returns++ }
        back.run()
        tab = "n2"
        back.run()
        assertEquals(1, returns)
    }

    @Test
    fun whatAQuestionLeadsToReturnsToWhereTheQuestionCameUp() {
        kept.at(2) { button }
        assertNull(kept.at(1) { null })
        assertSame(button, kept.at(0) { null })
        assertNull(kept.at(1) { null })
        assertNull(kept.at(0) { null })
    }
}
