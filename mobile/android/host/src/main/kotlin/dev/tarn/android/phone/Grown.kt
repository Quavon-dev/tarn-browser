// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.layout
import androidx.compose.ui.semantics.dismiss
import androidx.compose.ui.semantics.isTraversalGroup
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.lerp
import dev.tarn.android.glass.Glass
import dev.tarn.android.glass.glass
import dev.tarn.android.glass.rounded
import dev.tarn.android.shell.PageStage
import kotlin.math.roundToInt

/** Whether a question lies above all else, which Back answers first. */
internal val LocalAsked = compositionLocalOf { false }

@Composable
internal fun Closes(close: () -> Unit) = BackHandler(!LocalAsked.current, close)

/** A glass surface that grows out of the control at [from] to [to] and goes back into it. What lies around it closes it, unless it is not [modal]. With [origin] it stands in for that control, whose content it shows while small. */
@Composable
internal fun Grown(
    stage: PageStage,
    glass: Glass,
    name: String,
    from: Rect,
    fromCorner: Dp,
    corner: Dp,
    presence: Presence,
    still: Boolean,
    close: () -> Unit,
    to: Density.(IntSize) -> Rect,
    origin: (@Composable () -> Unit)? = null,
    modal: Boolean = true,
    content: @Composable () -> Unit,
) {
    val rest = remember { Rest() }
    Closes(close)
    if (modal) Box(Modifier.fillMaxSize().pointerInput(close) { detectTapGestures { close() } })
    Box(
        Modifier
            .layout { inner, limits ->
                rest.at = to(IntSize(limits.maxWidth, limits.maxHeight))
                val now = if (still) rest.at else between(from, rest.at, presence.value)
                val placed = inner.measure(Constraints.fixed(now.width.roundToInt(), now.height.roundToInt()))
                layout(limits.maxWidth, limits.maxHeight) { placed.place(now.left.roundToInt(), now.top.roundToInt()) }
            }
            .graphicsLayer {
                alpha = when {
                    still -> presence.value
                    origin != null -> 1f
                    else -> part(presence.value, 0f, 0.12f)
                }
            }
            .semantics {
                paneTitle = name
                isTraversalGroup = true
                dismiss {
                    close()
                    true
                }
            }
            .glass(stage, glass, if (still) corner else lerp(fromCorner, corner, presence.value.coerceIn(0f, 1f)))
            .graphicsLayer {
                shape = rounded(if (still) corner else lerp(fromCorner, corner, presence.value.coerceIn(0f, 1f)))
                clip = true
            }
            .pointerInput(Unit) { detectTapGestures {} },
    ) {
        if (origin != null && !still) Box(Modifier.fillMaxSize().graphicsLayer { alpha = 1f - part(presence.value, 0f, 0.3f) }, Alignment.Center) { origin() }
        Box(
            Modifier
                .layout { inner, limits ->
                    val placed = inner.measure(Constraints.fixed(rest.at.width.roundToInt(), rest.at.height.roundToInt()))
                    layout(limits.maxWidth, limits.maxHeight) { placed.place((limits.maxWidth - placed.width) / 2, 0) }
                }
                .graphicsLayer { alpha = if (still) 1f else part(presence.value, 0.35f, 0.9f) },
        ) { content() }
    }
}

private class Rest(var at: Rect = Rect.Zero)
