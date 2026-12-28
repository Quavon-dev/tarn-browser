// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.settings

import android.graphics.Picture
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import dev.tarn.android.glass.rounded
import dev.tarn.android.screens.SPRING
import dev.tarn.android.screens.shade
import dev.tarn.android.shell.Core
import kotlinx.coroutines.delay
import kotlin.math.sqrt
import org.json.JSONObject

internal val LocalCore = staticCompositionLocalOf<Core> { error("no core") }

@Composable
private fun Drawing(picture: Picture?, modifier: Modifier) = Canvas(modifier) {
    if (picture == null) return@Canvas
    val by = maxOf(size.width / picture.width, size.height / picture.height)
    scale(by, by, Offset.Zero) { drawIntoCanvas { it.nativeCanvas.drawPicture(picture) } }
}

private const val LAKE_WIDTH = 320
private const val LAKE_HEIGHT = 200

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun Themes(row: JSONObject) = FlowRow(Modifier.fillMaxWidth().selectableGroup(), Arrangement.spacedBy(14.dp), Arrangement.spacedBy(14.dp), maxItemsInEachRow = if (LocalRoomy.current) 3 else 2) {
    val cards = row.objects("cards")
    for (card in cards) Preview(card, Modifier.weight(1f))
    val across = if (LocalRoomy.current) 3 else 2
    repeat((across - cards.size % across) % across) { Spacer(Modifier.weight(1f)) }
}

/** A theme as the start page looks in it: its own lake, field and bar. */
@Composable
private fun Preview(card: JSONObject, modifier: Modifier) {
    val (acts, core, look) = Triple(LocalActs.current, LocalCore.current, LocalLook.current)
    val id = card.getString("id")
    val (ground, bar, text) = listOf("ground", "bar", "text").map { card.color(it) ?: Color.Black }
    val accent = card.color("accent") ?: text
    val lake = drawing("lake:$id:$ground:$bar:$accent") { core.call("lake", "theme" to id, "width" to LAKE_WIDTH, "height" to LAKE_HEIGHT) as? String }
    val chosen = card.getBoolean("chosen")
    val source = remember { MutableInteractionSource() }
    val shape = rounded(14.dp)
    val spoken = listOfNotNull(card.getString("name"), card.words("badge"), card.getString("tags").ifEmpty { null }).joinToString(", ")
    Column(modifier.touched(source, shape).selectable(chosen, source, null, role = Role.RadioButton) { acts.run(card) }.semantics(true) { contentDescription = spoken }) {
        Box(Modifier.fillMaxWidth().then(if (chosen) Modifier.border(2.5.dp, look.accentText, rounded(18.dp)) else Modifier).padding(5.dp)) {
            Box(Modifier.fillMaxWidth().aspectRatio(LAKE_WIDTH.toFloat() / LAKE_HEIGHT).clip(shape).background(ground).border(0.5.dp, card.color("edge") ?: look.hairline, shape)) {
                Drawing(lake, Modifier.fillMaxSize())
                Row(Modifier.align(Alignment.Center).padding(top = 22.dp), Arrangement.spacedBy(6.dp)) {
                    for (tone in listOf(accent, text, accent.copy(alpha = 0.7f), text.copy(alpha = 0.7f))) Box(Modifier.size(11.dp).background(tone, rounded(3.dp)))
                }
                Row(
                    Modifier.align(Alignment.BottomCenter).padding(8.dp).fillMaxWidth().height(16.dp).background(bar, rounded(8.dp)).border(0.5.dp, card.color("edge") ?: Color.Transparent, rounded(8.dp)).padding(horizontal = 6.dp),
                    Arrangement.SpaceBetween,
                    Alignment.CenterVertically,
                ) {
                    Box(Modifier.size(5.dp).background(text, rounded(3.dp)))
                    Box(Modifier.size(44.dp, 4.dp).background(text, rounded(2.dp)))
                    Box(Modifier.size(5.dp).background(accent, rounded(3.dp)))
                }
            }
        }
        Column(Modifier.clearAndSetSemantics {}.padding(horizontal = 6.dp, vertical = 4.dp)) {
            Words(card.getString("name"), 15f, look.text, weight = FontWeight.Medium)
            listOfNotNull(card.words("badge"), card.getString("tags").ifEmpty { null }).takeIf { it.isNotEmpty() }?.let { Words(it.joinToString(" · "), 13f, look.muted) }
        }
    }
}

/** A CSS perspective as the camera distance of a layer. */
internal fun perspective(points: Float) = points * sqrt(5f) / 160f

/** The Shield card, which turns when pressed. */
@Composable
internal fun ShieldCard(row: JSONObject, modifier: Modifier = Modifier, arrives: Boolean = false) {
    val look = LocalLook.current
    var turned by remember { mutableStateOf(false) }
    var pressed by remember { mutableStateOf(false) }
    val angle by animateFloatAsState(if (turned) 180f else 0f, if (look.still) snap() else if (arrives) tween(1100, easing = SPRING) else tween(420), label = "turn")
    if (arrives && !look.still && !pressed) LaunchedEffect(Unit) {
        delay(2600)
        turned = true
        delay(3000)
        turned = false
    }
    val back = angle > 90f
    val svg = row.getString(if (back) "back" else "picture")
    val face = drawing("card:${svg.hashCode()}:${svg.length}") { svg }
    val spoken = row.getString(if (turned) "spokenBack" else "spoken")
    Box(
        modifier.widthIn(max = 400.dp).fillMaxWidth().aspectRatio(face?.let { it.width.toFloat() / it.height } ?: 1.586f).semantics { contentDescription = spoken }.graphicsLayer {
            rotationY = if (back) angle - 180f else angle
            cameraDistance = if (arrives) perspective(1200f) else 14f * density
        }.then(if (arrives) Modifier.shade(18.dp, Color(0xe60a1e5a), 40.dp, 80.dp, (-30).dp) else Modifier).pressed(shape = rounded(20.dp)) {
            pressed = true
            turned = !turned
        },
    ) { Drawing(face, Modifier.fillMaxSize()) }
}

/** The Shield card with its numbers. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun Shield(row: JSONObject) = Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(12.dp), Alignment.CenterHorizontally) {
    val look = LocalLook.current
    ShieldCard(row)
    FlowRow(Modifier.fillMaxWidth().clearAndSetSemantics {}, Arrangement.SpaceEvenly) {
        for (number in row.objects("numbers")) Column(Modifier.padding(6.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Words(number.getString("value"), 20f, look.text, weight = FontWeight.SemiBold)
            Words(number.getString("label"), 13f, look.muted)
        }
    }
    row.words("since")?.let { Words(it, 13.5f, look.muted) }
}

@Composable
internal fun Week(row: JSONObject) = Column(Modifier.fillMaxWidth().padding(16.dp), Arrangement.spacedBy(12.dp)) {
    val look = LocalLook.current
    val days = row.objects("days")
    val most = days.maxOfOrNull { it.getLong("value") }?.coerceAtLeast(1) ?: 1
    val spoken = row.getString("spoken")
    Column(Modifier.clearAndSetSemantics { contentDescription = spoken }, Arrangement.spacedBy(12.dp)) {
        row.words("label")?.let { Words(it, 16f, look.text) }
        Words(row.getString("total"), 22f, look.text, weight = FontWeight.SemiBold)
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp)) {
            for (day in days) Column(Modifier.weight(1f), Arrangement.spacedBy(4.dp), Alignment.CenterHorizontally) {
                Box(Modifier.height(72.dp).width(18.dp).background(look.control, rounded(6.dp)), Alignment.BottomCenter) {
                    val share = day.getLong("value").toFloat() / most
                    if (share > 0) Box(Modifier.fillMaxWidth().fillMaxHeight(share.coerceAtLeast(0.06f)).background(look.accent, rounded(6.dp)))
                }
                Words(day.getString("label"), 12f, look.muted, lines = 1)
            }
        }
    }
    for (site in row.objects("sites")) Column(Modifier.semantics(true) {}, Arrangement.spacedBy(4.dp)) {
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(12.dp)) {
            Words(site.getString("host"), 15f, look.text, Modifier.weight(1f))
            Words(site.getString("value"), 15f, look.muted)
        }
        Box(Modifier.fillMaxWidth().height(4.dp).background(look.control, rounded(2.dp))) {
            Box(Modifier.fillMaxWidth(site.getDouble("share").toFloat().coerceIn(0f, 1f)).height(4.dp).background(look.accent, rounded(2.dp)))
        }
    }
}
