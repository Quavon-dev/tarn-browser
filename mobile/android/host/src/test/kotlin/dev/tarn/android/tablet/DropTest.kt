// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.tablet

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class DropTest {
    private val row = Spot(Drop("d2", "tab"), Rect(0f, 100f, 200f, 148f))
    private val list = Spot(Drop(kind = "tab"), Rect(0f, 60f, 200f, 600f))
    private val tile = Spot(Drop("d1", "tile"), Rect(0f, 0f, 50f, 48f))
    private val slot = Spot(Drop(kind = "tile"), Rect(50f, 0f, 100f, 48f))
    private val spots = listOf(list, row, tile, slot)

    private fun at(x: Float, y: Float, tab: String = "d9", mirrored: Boolean = false) = landing(spots, Offset(x, y), tab, mirrored)

    @Test
    fun `a tab lands before or after the row under it`() {
        assertEquals(Landing(row, false), at(20f, 110f))
        assertEquals(Landing(row, true), at(20f, 140f))
    }

    @Test
    fun `between the rows it goes to the end of the list, and nowhere outside`() {
        assertEquals(Landing(list, false), at(20f, 500f))
        assertNull(at(500f, 500f))
    }

    @Test
    fun `tiles are told apart from side to side, mirrored where the script is`() {
        assertEquals(Landing(tile, false), at(10f, 40f))
        assertEquals(Landing(tile, true), at(40f, 10f))
        assertEquals(Landing(tile, true), at(10f, 10f, mirrored = true))
        assertEquals(Landing(slot, false), at(90f, 10f))
    }

    @Test
    fun `it does not land on itself`() = assertNull(at(20f, 110f, "d2"))

    @Test
    fun `a page on screen is no place for a tab in the list`() {
        val pane = Spot(Drop("d3", "pane"), Rect(0f, 60f, 100f, 100f))
        assertEquals(Landing(list, false), landing(spots + pane, Offset(20f, 80f), "d9", false))
    }

    @Test
    fun `tabs in a row across are told apart from side to side`() {
        val cell = Spot(Drop("d4", "tab", across = true), Rect(600f, 0f, 700f, 40f))
        assertEquals(Landing(cell, false), landing(listOf(cell), Offset(620f, 35f), "d9", false))
        assertEquals(Landing(cell, true), landing(listOf(cell), Offset(690f, 5f), "d9", false))
    }

    @Test
    fun `a card lies beside its row or below its tab, and on the screen`() {
        val row = Rect(10f, 700f, 280f, 745f)
        assertEquals(Rect(292f, 588f, 532f, 788f), beside(row, false, 240, 200, 1280, 800, 12f, false))
        assertEquals(Rect(748f, 588f, 988f, 788f), beside(Rect(1000f, 700f, 1270f, 745f), false, 240, 200, 1280, 800, 12f, true))
        assertEquals(Rect(12f, 52f, 252f, 252f), beside(Rect(0f, 0f, 100f, 40f), true, 240, 200, 1280, 800, 12f, false))
    }

    @Test
    fun `the list of shortcuts parts where both sides are about as long`() = assertEquals(listOf(listOf(5, 4), listOf(6, 3)), halves(listOf(5, 4, 6, 3)) { it })
}
