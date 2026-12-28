// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.screens

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.tarn.android.glass.fit
import dev.tarn.android.settings.Glyph
import dev.tarn.android.settings.LocalLook
import dev.tarn.android.settings.ShieldCard
import dev.tarn.android.settings.Words
import dev.tarn.android.settings.objects
import org.json.JSONObject

private const val LIT = 0.14f

/** What the choices of a step come to, drawn live in the theme they make. */
@Composable
internal fun StepStage(step: JSONObject, big: Boolean, modifier: Modifier) {
    val look = LocalLook.current
    val stage = step.getJSONObject("stage")
    val shape = RoundedCornerShape(look.corner.fit())
    Box(modifier.clip(shape).background(look.text.copy(alpha = 0.03f)), Alignment.Center) {
        Canvas(Modifier.matchParentSize().clipToBounds()) { ellipse(Offset(size.width / 2, size.height * 0.3f), Size(size.width * 1.7f, size.height * 1.132f), 0f to look.accent.copy(alpha = LIT), 0.6f to Color.Transparent) }
        Column(Modifier.padding(top = 24.dp, bottom = if (big) 24.dp else 48.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Column(Modifier.clearAndSetSemantics {}, horizontalAlignment = Alignment.CenterHorizontally) { Shown(stage, big) }
            if (stage.getString("kind") == "card") step.optJSONObject("card")?.let {
                ShieldCard(it.getJSONObject("faces"), Modifier.padding(16.dp).width(360.dp * if (big) 1f else 0.8f), arrives = true)
                Row(Modifier.padding(top = 24.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
                    Icon(28.dp)
                    Words(stage.getString("title"), 20f, look.text, weight = FontWeight.SemiBold)
                }
            }
            val note = step.getString("preview")
            if (note.isEmpty() || stage.getString("kind") in listOf("card", "checks")) return@Column
            val said = Modifier.padding(top = if (stage.getString("kind") in listOf("start", "field")) 24.dp else 16.dp).semantics { liveRegion = LiveRegionMode.Polite }
            if (stage.getString("kind") == "search") Words(note, 12f, look.muted, said, align = TextAlign.Center)
            else Words(note, 12f, look.text, said.background(look.control, CircleShape).padding(horizontal = 12.dp, vertical = 4.dp), FontWeight.Medium, TextAlign.Center)
        }
    }
}

@Composable
private fun ColumnScope.Shown(stage: JSONObject, big: Boolean) = when (stage.getString("kind")) {
    "window" -> Window(stage, if (big) 420.dp else 300.dp)
    "search" -> Search(stage, big)
    "field" -> Search(stage, big)
    "start" -> Column(horizontalAlignment = Alignment.CenterHorizontally) {
        Icon(if (big) 56.dp else 44.dp)
        Row(Modifier.padding(top = 16.dp), Arrangement.spacedBy(12.dp)) {
            for (pin in stage.objects("pins").take(4)) Box(Modifier.shade(12.dp, Color(0x40000000), 4.dp, 12.dp, 0.dp).size(40.dp).background(LocalLook.current.raised, RoundedCornerShape(12.dp)).border(1.dp, LocalLook.current.hairline, RoundedCornerShape(12.dp)), Alignment.Center) { Logo(pin, 22.dp) }
        }
    }
    "checks" -> Checks(stage, big)
    else -> Unit
}

@Composable
private fun Search(stage: JSONObject, big: Boolean) {
    val look = LocalLook.current
    val high = if (big) 52.dp else 44.dp
    Row(
        Modifier.shade(high / 2, Color(0x40000000), 6.dp, 18.dp, 0.dp).size(if (big) 400.dp else 290.dp, high).background(look.group, CircleShape).border(1.dp, look.hairline, CircleShape).padding(horizontal = 16.dp),
        Arrangement.spacedBy(12.dp),
        Alignment.CenterVertically,
    ) {
        val logo = stage.optJSONObject("logo")
        if (logo == null) Glyph("search", 16.dp, look.muted) else Logo(logo, 22.dp)
        Drawn(stage.getString("text"), 13.dp, look.muted, Modifier.weight(1f), lines = 1)
        if (logo != null) Glyph("search", 16.dp, look.muted)
    }
}

@Composable
private fun Checks(stage: JSONObject, big: Boolean) {
    val look = LocalLook.current
    Words(stage.getString("title"), if (big) 26f else 20f, look.text, Modifier.padding(horizontal = 16.dp), FontWeight.SemiBold, TextAlign.Center)
    Column(Modifier.padding(top = 24.dp).width(if (big) 340.dp else 280.dp).background(look.group, RoundedCornerShape(look.corner.fit())).padding(12.dp), Arrangement.spacedBy(8.dp)) {
        for (row in stage.objects("rows")) Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            val on = row.getBoolean("on")
            Box(Modifier.width(14.dp), Alignment.Center) { if (on) Glyph("check", 14.dp, look.accentText) else Words("–", 12f, look.muted) }
            Words(row.getString("label"), 12f, if (on) look.text else look.muted)
        }
    }
}

/** Tarn's window drawn small: its toolbar, field, pins, tabs and page, as chosen so far. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Window(stage: JSONObject, wide: Dp) {
    val look = LocalLook.current
    val margin = stage.points("margin") * 0.7f
    val pins = stage.objects("pins")
    val active = stage.getInt("active")
    val field: @Composable (Modifier) -> Unit = { modifier ->
        Row(modifier.height(22.dp).background(look.control, CircleShape).border(1.dp, look.hairline, CircleShape).padding(horizontal = 8.dp), Arrangement.spacedBy(4.dp), Alignment.CenterVertically) {
            Glyph("shield", 10.dp, look.accentText)
            Drawn(stage.getString("host"), 10.dp, look.muted, lines = 1)
        }
    }
    val pin: @Composable (JSONObject, Modifier) -> Unit = { logo, modifier ->
        val shape = RoundedCornerShape(look.tile * 0.6f)
        Box(modifier.background(look.raised, shape).border(1.dp, look.hairline, shape), Alignment.Center) { Logo(logo, 14.dp) }
    }
    val tab: @Composable (Int, JSONObject, Modifier) -> Unit = { ix, of, modifier ->
        Row(modifier.height(20.dp).background(if (ix == active) look.selected else Color.Transparent, RoundedCornerShape(5.dp)).padding(horizontal = 4.dp), Arrangement.spacedBy(4.dp), Alignment.CenterVertically) {
            Logo(of.getJSONObject("logo"), 12.dp)
            Drawn(of.getString("label"), 10.dp, if (ix == active) look.text else look.muted, lines = 1)
        }
    }
    val page: @Composable (Modifier) -> Unit = { modifier ->
        val shape = RoundedCornerShape(minOf(stage.points("radius"), look.inner) * 0.7f)
        Column(modifier.clip(shape).border(1.dp, if (margin > 0.dp) look.hairline else look.page, shape)) { Site(stage.objects("tabs")[active], active == 0) }
    }
    val shape = RoundedCornerShape(look.corner.fit())
    Box(Modifier.shade(look.corner.fit(), if (look.light) Color(0x38142846) else Color(0x8c000000), 22.dp, 46.dp, (-10).dp).size(wide, wide * 0.68f).clip(shape).background(look.backdrop).border(1.dp, look.hairline, shape).padding(top = 8.dp)) {
        if (stage.getBoolean("top")) Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp), Arrangement.spacedBy(4.dp), Alignment.CenterVertically) {
                for (logo in pins.take(3)) pin(logo, Modifier.size(28.dp, 22.dp))
                stage.objects("tabs").forEachIndexed { ix, of -> tab(ix, of, Modifier.weight(1f)) }
            }
            Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                Tools()
                field(Modifier.weight(1f))
            }
            page(Modifier.weight(1f).fillMaxWidth().padding(margin))
        } else Row {
            Column(Modifier.width(wide * 0.3f).fillMaxHeight().padding(8.dp), Arrangement.spacedBy(4.dp)) {
                Column(Modifier.weight(1f).clipToBounds(), Arrangement.spacedBy(4.dp)) {
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                        Glyph("sidebar", 11.dp, look.muted)
                        Spacer(Modifier.weight(1f))
                        Tools()
                    }
                    field(Modifier.fillMaxWidth())
                    val size = (wide * 0.3f - 24.dp) / 3
                    FlowRow(Modifier.padding(top = 4.dp), Arrangement.spacedBy(4.dp), Arrangement.spacedBy(4.dp)) { for (logo in pins.take(6)) pin(logo, Modifier.size(size)) }
                    Row(Modifier.height(20.dp).padding(horizontal = 4.dp), Arrangement.spacedBy(4.dp), Alignment.CenterVertically) {
                        Glyph("plus", 11.dp, look.muted)
                        Drawn("New tab", 10.dp, look.muted, lines = 1)
                    }
                    stage.objects("tabs").forEachIndexed { ix, of -> tab(ix, of, Modifier.fillMaxWidth()) }
                }
                Row(Modifier.padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                    Glyph("circle-arrow-down", 11.dp, look.muted)
                    Box(Modifier.weight(1f), Alignment.Center) { Drawn("Home", 10.dp, look.text, weight = FontWeight.SemiBold, lines = 1) }
                    Box(Modifier.size(14.dp).background(look.control, CircleShape), Alignment.Center) { Drawn("P", 8.dp, look.text) }
                }
            }
            page(Modifier.weight(1f).fillMaxHeight().padding(start = minOf(margin, 4.dp), top = margin, end = margin, bottom = margin))
        }
    }
}

@Composable
private fun RowScope.Tools() {
    for (name in listOf("back", "forward", "reload")) Glyph(name, 11.dp, LocalLook.current.muted)
}

private val INK = Color(0xff202124)
private val PALE = Color(0xffdadce0)

private class Mail(val from: String, val color: Color, val unread: Boolean)

private val MAILS = listOf(
    Mail("Mia Chen", Color(0xff1a73e8), true),
    Mail("Flights", Color(0xff188038), true),
    Mail("Jonas", Color(0xffe37400), false),
    Mail("Team lunch", Color(0xff9334e6), false),
    Mail("Receipts", Color(0xff5f6368), false),
)

@Composable
private fun ColumnScope.Site(tab: JSONObject, inbox: Boolean) {
    Row(Modifier.fillMaxWidth().height(26.dp).background(if (inbox) Color(0xfff6f8fc) else Color.White).padding(horizontal = 12.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
        Logo(tab.getJSONObject("logo"), 14.dp)
        Drawn(tab.getString("label"), 10.dp, INK, weight = FontWeight.Bold, lines = 1)
    }
    if (inbox) Column(Modifier.weight(1f).fillMaxWidth().background(Color.White).clipToBounds()) {
        for (mail in MAILS) {
            Row(Modifier.fillMaxWidth().height(25.dp).padding(horizontal = 12.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                Box(Modifier.size(14.dp).background(mail.color, CircleShape))
                Box(Modifier.width(64.dp)) { Drawn(mail.from, 9.dp, INK, weight = if (mail.unread) FontWeight.Bold else FontWeight.Normal, lines = 1) }
                Box(Modifier.weight(1f)) { Line(if (mail.unread) Color(0xff5f6368) else PALE, 0.8f) }
            }
            Box(Modifier.fillMaxWidth().height(1.dp).background(Color(0xfff1f3f4)))
        }
    } else Box(Modifier.weight(1f).fillMaxWidth().background(Color(0xfff1f3f4)).padding(top = 12.dp), Alignment.TopCenter) {
        Column(Modifier.shade(0.dp, Color(0x33000000), 1.dp, 4.dp, 0.dp).fillMaxWidth(0.78f).fillMaxHeight().background(Color.White).padding(16.dp), Arrangement.spacedBy(8.dp)) {
            Drawn(tab.getString("label"), 14.dp, INK, weight = FontWeight.Bold, lines = 1)
            Drawn("Saturday · Lake Tarn", 9.dp, Color(0xff5f6368), lines = 1)
            for (share in listOf(0.95f, 0.85f, 0.9f, 0.6f)) Line(PALE, share)
        }
    }
}

@Composable
private fun Line(color: Color, share: Float) = Box(Modifier.fillMaxWidth(share).height(4.dp).background(color, CircleShape))
