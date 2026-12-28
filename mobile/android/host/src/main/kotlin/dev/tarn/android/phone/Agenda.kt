// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.spring
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.tarn.android.cards.Glyph
import dev.tarn.android.glass.rounded
import dev.tarn.android.shell.Core

private const val LARGE = 1.5f

/** Today's events, as the start page of a phone and the sidebar of a tablet list them. */
@Composable
internal fun Agenda(core: Core, day: Day, look: Look, modifier: Modifier = Modifier) =
    Column(modifier.fillMaxWidth().animateContentSize(if (look.still) snap() else spring(dampingRatio = 0.86f, stiffness = 420f))) {
        Label(day.title, 13f, look.muted, Modifier.padding(horizontal = 12.dp, vertical = 8.dp).semantics { heading() }, FontWeight.SemiBold)
        day.note?.let { Label(it, 14f, look.muted, Modifier.padding(start = 12.dp, end = 12.dp, bottom = 10.dp), lines = 5) }
        day.ask?.let { ask ->
            Box(Modifier.padding(start = 8.dp, end = 8.dp, bottom = 8.dp).background(look.field, rounded(16.dp)).control(look, 16.dp, null) { core.call(ask.call) }.heightIn(min = TOUCH).padding(horizontal = 16.dp), Alignment.Center) {
                Label(ask.label, 15f, look.text, weight = FontWeight.Medium, lines = 2)
            }
        }
        for (event in day.events) Row(Modifier.fillMaxWidth().heightIn(min = if (event.join != null) TOUCH else 38.dp).padding(start = 12.dp), verticalAlignment = Alignment.CenterVertically) {
            Said(event, look, Modifier.weight(1f).padding(end = 8.dp))
            event.join?.let { join -> Box(Modifier.size(TOUCH).control(look, 24.dp, join.label) { core.call(join.call) }, Alignment.Center) { Glyph("arrow-up-right", 18.dp, look.text) } }
        }
    }

@Composable
private fun Said(event: Event, look: Look, modifier: Modifier) {
    val spoken = modifier.semantics(true) { if (event.now) stateDescription = "Now" }
    val (ink, weight) = if (event.now) look.text to FontWeight.SemiBold else look.muted to FontWeight.Normal
    val density = LocalDensity.current
    if (density.fontScale >= LARGE) Column(spoken.padding(vertical = 4.dp)) {
        Label(event.time, 13f, ink, weight = weight)
        Label(event.title, 15f, look.text, lines = 2)
    } else Row(spoken, Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
        Label(event.time, 13f, ink, Modifier.widthIn(min = with(density) { 78.sp.toDp() }), weight)
        Label(event.title, 15f, look.text, Modifier.weight(1f))
    }
}
