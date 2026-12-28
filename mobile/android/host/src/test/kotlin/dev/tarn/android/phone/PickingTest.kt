// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import org.junit.Assert.assertEquals
import org.junit.Test

class PickingTest {
    private val page = Rect(0f, 50f, 400f, 800f)

    @Test
    fun anAreaRunsBetweenTwoCornersInAnyDirectionAndStaysOnThePage() {
        assertEquals(Rect(100f, 100f, 200f, 300f), spanned(Offset(200f, 300f), Offset(100f, 100f), page))
        assertEquals(Rect(300f, 50f, 400f, 120f), spanned(Offset(300f, 120f), Offset(900f, 0f), page))
        assertEquals(Rect.Zero, spanned(Offset(10f, 10f), Offset(90f, 30f), page))
    }
}
