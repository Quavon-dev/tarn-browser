// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.layout
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.tarn.android.cards.Glyph
import dev.tarn.android.glass.Glass
import dev.tarn.android.glass.glass
import dev.tarn.android.shell.Core
import dev.tarn.android.shell.PageStage
import kotlin.math.roundToInt

private val RISES = 28.dp

/** What [now] shows, and what it last was until [presence] has gone; what must not [linger] goes at once. */
@Composable
internal fun <T : Any> lasting(now: T?, presence: Presence, linger: (T) -> Boolean = { true }): T? {
    var last by remember { mutableStateOf(now) }
    if (now != null || last?.let(linger) == false) last = now
    return last.takeIf { now != null || presence.visible }
}

/** Grows upwards from the edge it lies on. */
private fun Modifier.rising(risen: State<Float>, look: Look) = graphicsLayer {
    alpha = part(risen.value, 0f, 0.7f)
    if (look.still) return@graphicsLayer
    transformOrigin = TransformOrigin(0.5f, 1f)
    val scale = 0.86f + 0.14f * risen.value
    scaleX = scale
    scaleY = scale
    translationY = (1f - risen.value) * RISES.toPx()
}

/** What plays in a tab off screen: its title leads back to that tab, beside its controls. */
@Composable
internal fun Player(stage: PageStage, core: Core, playing: Playing, look: Look, risen: State<Float>, modifier: Modifier = Modifier) {
    val glass = remember(look.bar, look.light) { Glass.bar(look.bar, look.light) }
    Row(modifier.rising(risen, look).glass(stage, glass, 24.dp).padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        Named(core, playing, look, Modifier.weight(1f))
        Controls(core, playing, look)
    }
}

/** The title of what plays, which leads back to its tab. */
@Composable
internal fun Named(core: Core, playing: Playing, look: Look, modifier: Modifier) = Row(
    modifier.control(look, 20.dp, playing.label) { core.call(playing.site.command) }.heightIn(min = TOUCH).padding(start = 10.dp, end = 4.dp),
    Arrangement.spacedBy(10.dp),
    Alignment.CenterVertically,
) {
    SiteIcon(playing.site, 24.dp, 6.dp, look)
    Label(playing.site.title, 14f, look.text, Modifier.weight(1f).clearAndSetSemantics {})
}

@Composable
internal fun Controls(core: Core, playing: Playing, look: Look) {
    for (act in playing.acts) Box(Modifier.size(TOUCH).control(look, 24.dp, act.label) { core.call(act.call) }, Alignment.Center) { Glyph(act.glyph!!, 20.dp, look.text) }
}

/** Takes the height it has when open bit by bit, from its lower edge. */
internal fun Modifier.unfolding(risen: State<Float>) = clipToBounds().graphicsLayer { alpha = part(risen.value, 0.2f, 0.9f) }.layout { measurable, room ->
    val placed = measurable.measure(room)
    val high = (placed.height * risen.value).roundToInt().coerceAtLeast(0)
    layout(placed.width, high) { placed.place(0, high - placed.height) }
}

/** A swipe of the bar, taught once. Pressing it sends it away. */
@Composable
internal fun Tip(stage: PageStage, core: Core, tip: Does, look: Look, risen: State<Float>) {
    val glass = remember(look.bar, look.light) { Glass.bar(look.bar, look.light) }
    Box(
        Modifier.rising(risen, look).glass(stage, glass, 20.dp).semantics { liveRegion = LiveRegionMode.Polite }.control(look, 20.dp, null) { core.call(tip.call) }
            .heightIn(min = TOUCH).padding(horizontal = 16.dp, vertical = 10.dp),
        Alignment.Center,
    ) { Label(tip.label, 14f, look.text, lines = 4) }
}
