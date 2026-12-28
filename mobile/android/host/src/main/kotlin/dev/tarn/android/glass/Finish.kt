// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.glass

import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.text.font.DeviceFontFamilyName
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import org.json.JSONObject

/** What the user's theme and settings make of every surface and word: how round, how clear and in which typeface. */
internal object Finish {
    /** How round corners are, against those of Tarn's own design. */
    var round by mutableFloatStateOf(1f)
        private set

    /** Glass shows what lies behind it nearly sharp. */
    var clear by mutableStateOf(false)
        private set
    var family by mutableStateOf<FontFamily?>(null)
        private set
    private var font: String? = null

    fun follow(theme: JSONObject) {
        round = theme.getJSONObject("radius").getDouble("share").toFloat()
        clear = theme.getBoolean("clearGlass")
        val name = if (theme.isNull("font")) null else theme.getString("font")
        if (name == font) return
        font = name
        // Android knows its typefaces by names in small letters.
        family = name?.let { called -> FontFamily(WEIGHTS.map { Font(DeviceFontFamilyName(called.lowercase()), it) }) }
    }
}

private val ROUNDEST = 32.dp
private val WEIGHTS = listOf(FontWeight.Normal, FontWeight.Medium, FontWeight.SemiBold, FontWeight.Bold)

/** A corner of the design as round as the user wants it. What is fully round stays so unless they want less. */
internal fun Dp.fit(): Dp = if (Finish.round <= 1f) this * Finish.round else maxOf(this, minOf(this * Finish.round, ROUNDEST))

internal fun rounded(corner: Dp) = RoundedCornerShape(corner.fit())
