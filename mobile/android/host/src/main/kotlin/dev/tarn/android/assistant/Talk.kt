// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.assistant

import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.text.withLink
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.tarn.android.glass.Finish
import dev.tarn.android.glass.rounded
import dev.tarn.android.phone.Label
import dev.tarn.android.phone.TOUCH
import dev.tarn.android.phone.control
import dev.tarn.android.phone.objects
import dev.tarn.android.phone.words
import org.json.JSONArray
import org.json.JSONObject

/** The questions and answers, the newest at the bottom and in view, or what one can ask and what that sends. */
@Composable
internal fun Talk(kit: Kit, panel: JSONObject, chat: JSONObject, answer: JSONObject) {
    val empty = panel.optJSONObject("empty")
    if (empty != null) return Empty(kit, empty)
    val rows = chat.optJSONArray("rows").objects()
    val list = rememberLazyListState()
    LaunchedEffect(rows.size) { list.scrollToItem(0) }
    LazyColumn(Modifier.fillMaxSize(), list, PaddingValues(horizontal = 8.dp, vertical = 10.dp), reverseLayout = true, verticalArrangement = Arrangement.spacedBy(16.dp, Alignment.Top)) {
        items(rows.size, { rows.size - it }) { from ->
            val row = rows[rows.lastIndex - from]
            Column(Modifier.fillMaxWidth()) {
                if (row.getBoolean("you")) Asked(kit, row.getString("text"))
                else Answer(kit, row, (if (row.getBoolean("streaming")) answer else row).optJSONArray("blocks"))
                if (from == 0) Pills(kit, panel.optJSONArray("last").objects())
            }
        }
    }
}

@Composable
private fun Empty(kit: Kit, empty: JSONObject) = Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 8.dp, vertical = 10.dp), Arrangement.spacedBy(12.dp)) {
    Label(empty.getString("text"), 16f, kit.look.text, lines = Int.MAX_VALUE)
    Pills(kit, empty.optJSONArray("pills").objects())
    Label(empty.getString("sent"), 13f, kit.look.muted, lines = Int.MAX_VALUE)
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Pills(kit: Kit, acts: List<JSONObject>) = FlowRow(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp)) { for (act in acts) Pill(kit, act) }

@Composable
private fun Asked(kit: Kit, text: String) = Box(Modifier.fillMaxWidth().padding(start = 40.dp), Alignment.CenterEnd) {
    BasicText(text, Modifier.background(kit.look.tile, rounded(20.dp)).padding(horizontal = 14.dp, vertical = 10.dp), body(kit))
}

@Composable
private fun Answer(kit: Kit, row: JSONObject, blocks: JSONArray?) = Column(Modifier.fillMaxWidth().alpha(if (row.getBoolean("faded")) 0.75f else 1f), Arrangement.spacedBy(10.dp)) {
    for (block in blocks.objects()) Block(kit, block)
    for (link in row.optJSONArray("links").objects()) Box(Modifier.fillMaxWidth().heightIn(min = TOUCH).control(kit.look, 12.dp, null) { kit.doing.run(link) }, Alignment.CenterStart) {
        BasicText(link.getString("label"), style = body(kit, 14f).copy(textDecoration = TextDecoration.Underline))
    }
    row.words("note")?.let { Label(it, 14f, kit.look.muted, Modifier.semantics { liveRegion = LiveRegionMode.Polite }) }
    val (by, copy) = row.words("by") to row.optJSONObject("copy")
    if (by != null || copy != null) Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Label(by.orEmpty(), 13f, kit.look.muted, Modifier.weight(1f), lines = 2)
        copy?.let { Tap(kit, it, 18.dp) }
    }
}

private fun body(kit: Kit, size: Float = 16f) = TextStyle(kit.look.text, size.sp, fontFamily = Finish.family, lineHeight = (size * 1.4f).sp, textDirection = TextDirection.Content)

@Composable
private fun Block(kit: Kit, block: JSONObject) {
    val spans = block.optJSONArray("spans").objects()
    val text = remember(block, kit) { written(spans, kit) }
    when (block.getString("kind")) {
        "heading" -> BasicText(text, Modifier.padding(top = 4.dp).semantics { heading() }, body(kit, if (block.getInt("level") == 1) 20f else 17.5f).copy(fontWeight = FontWeight.SemiBold))
        "item" -> Row(Modifier.padding(start = (block.getInt("depth") * 18).coerceAtMost(72).dp), Arrangement.spacedBy(9.dp)) {
            BasicText(if (block.isNull("number")) "•" else "${block.getLong("number")}.", style = body(kit).copy(textDirection = TextDirection.Ltr))
            BasicText(text, Modifier.weight(1f, fill = false), body(kit))
        }
        "quote" -> Row(Modifier.height(IntrinsicSize.Min), Arrangement.spacedBy(12.dp)) {
            Box(Modifier.width(3.dp).fillMaxHeight().background(kit.look.muted, rounded(2.dp)))
            BasicText(text, style = body(kit))
        }
        // Code reads from the left whatever the language around it.
        "code" -> CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr) {
            Box(Modifier.fillMaxWidth().background(kit.look.tile, rounded(14.dp)).horizontalScroll(rememberScrollState()).padding(12.dp)) {
                BasicText(block.getString("text").trimEnd('\n'), style = body(kit, 14f).copy(fontFamily = FontFamily.Monospace, textDirection = TextDirection.Ltr), softWrap = false)
            }
        }
        "rule" -> Box(Modifier.fillMaxWidth().height(1.dp).background(kit.look.hairline))
        else -> BasicText(text, style = body(kit))
    }
}

/** A line of an answer. A link in it asks as every link of an answer does. */
private fun written(spans: List<JSONObject>, kit: Kit): AnnotatedString = buildAnnotatedString {
    for (span in spans) {
        val link = span.optJSONObject("link")
        val lines = listOfNotNull(TextDecoration.LineThrough.takeIf { span.getBoolean("strike") }, TextDecoration.Underline.takeIf { link != null })
        val style = SpanStyle(
            color = kit.look.text,
            fontWeight = if (span.getBoolean("bold")) FontWeight.SemiBold else null,
            fontStyle = if (span.getBoolean("italic")) FontStyle.Italic else null,
            fontFamily = if (span.getBoolean("code")) FontFamily.Monospace else null,
            textDecoration = TextDecoration.combine(lines),
        )
        val text = span.getString("text")
        if (link == null) withStyle(style) { append(text) }
        else withLink(LinkAnnotation.Clickable("link", TextLinkStyles(style)) { kit.doing.send(link) }) { append(text) }
    }
}
