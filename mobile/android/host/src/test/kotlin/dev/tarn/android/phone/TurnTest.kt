// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class TurnTest {
    private fun space(ix: Int, shown: Boolean = false) = Space(ix, "$ix", "$ix", null, null, "space:$ix", shown)

    private val spaces = listOf(space(0), space(4, shown = true), space(7))

    private fun turn(mirrored: Boolean = false) = Turn().apply {
        beside = spaces::beside
        this.mirrored = mirrored
    }

    @Test
    fun aPullLeadsToTheSpaceBeside() {
        assertEquals(7, turn().next(-10f)?.ix)
        assertEquals(0, turn().next(10f)?.ix)
        assertEquals(0, turn(mirrored = true).next(-10f)?.ix)
        assertNull(turn().next(0f))
        assertNull(listOf(space(0, shown = true)).beside(1))
        assertNull(emptyList<Space>().beside(1))
    }

    @Test
    fun whatTheCardsDoNotScrollPullsAndTheWayBackComesFirst() {
        val turn = turn()
        val finger = NestedScrollSource.UserInput
        assertEquals(Offset.Zero, turn.onPreScroll(Offset(-40f, 0f), finger))
        assertEquals(Offset(-40f, 0f), turn.onPostScroll(Offset.Zero, Offset(-40f, 0f), finger))
        assertEquals(-20f, turn.by, 0.01f)
        assertEquals(Offset(10f, 0f), turn.onPreScroll(Offset(10f, 0f), finger))
        assertEquals(-15f, turn.by, 0.01f)
        turn.onPreScroll(Offset(90f, 0f), finger)
        assertEquals(0f, turn.by, 0.01f)
        assertEquals(Offset.Zero, turn.onPostScroll(Offset.Zero, Offset(-40f, 0f), NestedScrollSource.SideEffect))
    }

    @Test
    fun aPullBringsTheColoursOfTheSpaceItLeadsTo() {
        val turn = turn().apply { width = 100f }
        assertNull(turn.tint)
        turn.by = -50f
        assertEquals(7 to TINTS / 2, turn.tint)
        turn.by = 200f
        assertEquals(0 to TINTS, turn.tint)
        turn.still = true
        assertNull(turn.tint)
    }

    @Test
    fun pastTheLastSpaceItHardlyGives() {
        val turn = Turn().apply { beside = listOf(space(0, shown = true))::beside }
        turn.pull(-100f)
        assertEquals(-15f, turn.by, 0.01f)
    }
}
