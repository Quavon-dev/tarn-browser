// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class MotionTest {
    private val phone = IntSize(402, 874)
    private val button = Rect(149f, 794f, 253f, 842f)

    @Test
    fun aSurfaceStartsAtItsButtonAndEndsAtItsPlace() {
        val rest = Rect(8f, 582f, 394f, 866f)
        assertEquals(button, between(button, rest, 0f))
        assertEquals(rest, between(button, rest, 1f))
        val beyond = between(rest, Rect(200f, 600f, 201f, 601f), 1.2f)
        assertTrue(beyond.width >= 0f && beyond.height >= 0f)
    }

    @Test
    fun aPartOfAMotionRunsWithinItsBounds() {
        assertEquals(listOf(0f, 0.5f, 1f), listOf(0.1f, 0.5f, 0.9f).map { part(it, 0.25f, 0.75f) })
    }

    @Test
    fun theSheetLiesOverTheKeyboardAndUnderTheStatusBar() {
        with(Density(1f)) {
            assertEquals(Rect(8f, 582f, 394f, 866f), sheet(phone, 0, 40, 0, 0))
            assertEquals(574f, sheet(phone, 0, 40, 0, 292).bottom)
            val landscape = sheet(IntSize(874, 402), 48, 24, 0, 200)
            assertEquals(32f, landscape.top)
            assertEquals(194f, landscape.bottom)
            assertEquals(560f, landscape.width)
            assertEquals(48 + (874 - 48) / 2f, landscape.center.x)
        }
    }

    @Test
    fun theSheetGrowsWithTheTextButNotOffTheScreen() {
        with(Density(1f, 2f)) {
            assertEquals(568f, sheet(phone, 0, 40, 0, 0).height)
            assertEquals(48f, sheet(phone, 0, 40, 0, 300).top)
        }
    }

    @Test
    fun aMenuStaysOnTheScreenAndOffItsButton() {
        with(Density(1f)) {
            val low = menu(phone, Rect(20f, 606f, 78f, 664f), 5f)
            assertTrue(low.bottom <= 606f && low.left >= 12f)
            val high = menu(phone, Rect(330f, 20f, 388f, 78f), 5f)
            assertTrue(high.top >= 78f && high.right <= 390f)
            val many = menu(phone, button, 40f)
            assertTrue(many.top >= 0f && many.bottom <= 874f)
            val clear = menu(phone, Rect(20f, 430f, 78f, 480f), 40f, 40, 48)
            assertTrue(clear.top >= 52f && clear.bottom <= 814f)
        }
    }

    @Test
    fun aCardOpensBesideWhatItIsFor() {
        with(Density(1f)) {
            val room = Rect(12f, 12f, 1268f, 500f)
            val row = Rect(8f, 100f, 272f, 148f)
            assertEquals(Rect(12f, 156f, 372f, 328f), near(room, row, 172.dp, false))
            assertEquals(Rect(908f, 156f, 1268f, 328f), near(room, row.translate(1000f, 0f), 172.dp, true))
            assertEquals(192f, near(room, row.translate(0f, 300f), 200.dp, false).top)
            assertEquals(500f, near(room, row.translate(0f, 600f), 900.dp, false).bottom)
        }
        with(Density(1f)) {
            assertTrue(menu(IntSize(1280, 800), Rect(8f, 300f, 272f, 348f), 3f, below = true).top >= 348f)
            assertTrue(menu(IntSize(1280, 800), Rect(8f, 700f, 272f, 748f), 3f, below = true).bottom <= 700f)
            assertEquals(Rect(280f, 268f, 500f, 788f), menu(IntSize(1280, 800), Rect(8f, 500f, 272f, 548f), 14f, below = true))
        }
    }

    @Test
    fun theCaretStaysInWhatWasTyped() {
        val shown = completing("row.example", SpanStyle()).filter(AnnotatedString("mor"))
        assertEquals("morrow.example", shown.text.text)
        assertEquals(3, shown.offsetMapping.transformedToOriginal(9))
        assertEquals(2, shown.offsetMapping.originalToTransformed(2))
    }
}
