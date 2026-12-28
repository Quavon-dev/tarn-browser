// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.unit.Dp
import dev.tarn.android.glass.fit
import dev.tarn.android.shell.Core
import org.json.JSONArray

/** Draws the search bar effect the user chose behind a field with these [corner]s. */
@Composable
internal fun Modifier.effect(core: Core, look: Look, corner: Dp): Modifier {
    val theme by core.part("theme")
    val effect = theme.optJSONObject("searchEffect")
    val moves = effect != null && !look.still
    val time by clock(moves, effect?.getLong("every") ?: 0)
    val painter = remember { Painter() }
    if (effect == null) return this
    val ground = effect.color("color").toArgb()
    return drawBehind {
        val (width, height) = size.width / density to size.height / density
        val round = minOf(corner.fit().value, height / 2)
        val shapes = core.call("searchEffect", "width" to width, "height" to height, "corner" to round, "seconds" to if (moves) time else null) as? JSONArray ?: return@drawBehind
        val frame = FloatArray(shapes.length()) { shapes.getDouble(it).toFloat() }
        scale(density, pivot = Offset.Zero) { drawIntoCanvas { painter.draw(it.nativeCanvas, frame, ground) } }
    }
}
