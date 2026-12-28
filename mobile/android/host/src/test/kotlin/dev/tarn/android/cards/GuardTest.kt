// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.cards

import android.view.MotionEvent
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class GuardTest {
    private var now = 1_000L
    private val guard = Guard { now }

    @Test
    fun anAnswerThatAllowsWaits() {
        assertTrue(guard.open(0))
        assertFalse(guard.open(700))
        now += 699
        assertFalse(guard.open(700))
        assertEquals(1, guard.left(700))
        now += 1
        assertTrue(guard.open(700))
    }

    @Test
    fun theWaitStartsAnewWithTheCardAndItsPlace() {
        guard.placed("low")
        now += 700
        assertFalse("the same place changes nothing", guard.placed("low"))
        assertTrue(guard.open(700))
        assertTrue(guard.placed("high"))
        assertFalse(guard.open(700))
        now += 700
        guard.restart()
        assertFalse(guard.open(700))
        assertTrue("a refusal never waits", guard.open(0))
    }

    @Test
    fun aWindowOfAnotherAppHoldsTheAnswerBack() {
        now += 700
        assertTrue(Guard.covered(MotionEvent.FLAG_WINDOW_IS_OBSCURED))
        assertFalse(Guard.covered(MotionEvent.FLAG_WINDOW_IS_PARTIALLY_OBSCURED))
        guard.touched(MotionEvent.FLAG_WINDOW_IS_PARTIALLY_OBSCURED)
        assertFalse(guard.open(700))
        assertTrue(guard.open(0))
        guard.touched(0)
        assertTrue(guard.open(700))
        guard.touched(MotionEvent.FLAG_WINDOW_IS_OBSCURED)
        assertFalse(guard.open(700))
    }
}
