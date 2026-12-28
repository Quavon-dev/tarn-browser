// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.tarn.android.cards.Glyph
import org.json.JSONObject

private const val STEP_MS = 180

/** What the ring around Downloads shows: the [share] that has arrived, null while nobody knows it, or for a moment that all is [saved]. */
@Immutable
internal data class Ring(val share: Float?, val saved: Boolean, val label: String)

internal fun ring(of: JSONObject): Ring? = of.optJSONObject("ring")?.let { Ring(if (it.has("share")) it.getDouble("share").toFloat() else null, it.optBoolean("saved"), it.getString("label")) }

/** The arrow of Downloads with its [ring] around it, or the check mark that takes its place. */
@Composable
internal fun Downloads(ring: Ring?, look: Look, across: Dp, icon: Dp, ink: Color) {
    var last by remember { mutableStateOf(ring) }
    if (ring != null) last = ring
    val pace = if (look.still) snap<Float>() else tween(STEP_MS)
    val shown by animateFloatAsState(if (ring == null) 0f else 1f, pace, label = "ring")
    val filled by animateFloatAsState(last?.run { if (saved) 1f else share } ?: 0f, pace, label = "share")
    val checked by animateFloatAsState(if (ring?.saved == true) 1f else 0f, pace, label = "saved")
    val unknown = last?.run { !saved && share == null } == true
    Box(
        Modifier
            .size(across)
            .semantics { ring?.share?.let { stateDescription = "${(it * 100).toInt()} %" } }
            .drawBehind {
                if (shown == 0f) return@drawBehind
                val thick = 2.dp.toPx()
                val from = Offset(thick / 2, thick / 2)
                val round = Size(size.width - thick, size.height - thick)
                drawArc(if (unknown) look.accent.copy(alpha = 0.45f) else look.text.copy(alpha = 0.16f), 0f, 360f, false, from, round, alpha = shown, style = Stroke(thick))
                if (!unknown) drawArc(look.accent, -90f, 360f * filled, false, from, round, alpha = shown, style = Stroke(thick, cap = StrokeCap.Round))
            },
        Alignment.Center,
    ) {
        Box(Modifier.graphicsLayer { alpha = 1f - checked }) { Glyph("circle-arrow-down", icon, ink) }
        if (checked > 0f) Box(
            Modifier.graphicsLayer {
                alpha = checked
                scaleX = 0.7f + 0.3f * checked
                scaleY = scaleX
            },
        ) { Icon(Icons.CHECK, icon, ink) }
    }
}
