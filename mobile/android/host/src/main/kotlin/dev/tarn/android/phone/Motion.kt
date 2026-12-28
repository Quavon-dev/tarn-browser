// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.AnimationSpec
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.util.lerp

internal const val FADE_MS = 130

internal fun motion(still: Boolean): AnimationSpec<Float> = if (still) tween(FADE_MS) else spring(dampingRatio = 0.86f, stiffness = 420f)

/** 0 to 1 while [open], and back; [visible] until it has gone. */
internal class Presence(private val progress: Animatable<Float, *>) : State<Float> {
    var visible by mutableStateOf(progress.value > 0f)
        private set
    override val value get() = progress.value

    suspend fun move(open: Boolean, still: Boolean) {
        if (open) visible = true
        progress.animateTo(if (open) 1f else 0f, motion(still))
        visible = open
    }
}

@Composable
internal fun presence(open: Boolean, still: Boolean): Presence {
    val presence = remember { Presence(Animatable(0f)) }
    LaunchedEffect(open, still) { presence.move(open, still) }
    return presence
}

/** Where a surface growing from [from] to [to] is at [progress], never smaller than nothing. */
internal fun between(from: Rect, to: Rect, progress: Float): Rect {
    val left = lerp(from.left, to.left, progress)
    val top = lerp(from.top, to.top, progress)
    return Rect(left, top, maxOf(left, lerp(from.right, to.right, progress)), maxOf(top, lerp(from.bottom, to.bottom, progress)))
}

/** [progress] of the part of a motion that runs from [start] to [end]. */
internal fun part(progress: Float, start: Float, end: Float) = ((progress - start) / (end - start)).coerceIn(0f, 1f)
