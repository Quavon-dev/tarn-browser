// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.tarn.android.cards.Choice
import dev.tarn.android.cards.Glyph
import dev.tarn.android.cards.Look as CardLook
import dev.tarn.android.cards.Segments
import dev.tarn.android.screens.Lines
import dev.tarn.android.shell.Core
import dev.tarn.android.shell.PageStage
import dev.tarn.android.tablet.Pane
import dev.tarn.android.tablet.at
import org.json.JSONArray
import org.json.JSONObject

private val STEP = 14.dp
private const val DEEPEST = 12
private val VALUES = setOf("string", "number", "bool", "null")

/** The JSON document shown in place of its page. [id] is another with every change of what is listed. */
@Immutable
internal data class Document(val id: String, val title: String, val views: List<View>, val note: String?) {
    @Immutable
    data class View(val label: String, val on: Boolean, val call: JSONObject)
}

internal fun document(json: JSONObject): Document? = json.words("id")?.let {
    Document(it, json.getString("title"), json.getJSONArray("views").objects().map { view -> Document.View(view.getString("label"), view.getBoolean("on"), view.getJSONObject("call")) }, json.words("note"))
}

/** Lays [document] over its page in [stage], as a tree or as its text, indented; [below] stays free under it. */
@Composable
internal fun Json(core: Core, stage: PageStage, document: Document, front: Pane?, look: Look, below: Dp) {
    var answer by remember { mutableStateOf<JSONObject?>(null) }
    fun ask(vararg more: Pair<String, Any>) {
        answer = core.call("json", *more) as? JSONObject
    }
    LaunchedEffect(document.id) { if (answer?.words("id") != document.id) ask() }
    val shown = answer?.takeIf { it.words("id") == document.id }
    val theme by core.part("theme")
    val around = PaddingValues(start = 8.dp, end = 8.dp, bottom = below + 16.dp)
    Column(
        Modifier.at(front?.let { stage.page(it.place) } ?: stage.room).background(look.page).pointerInput(Unit) {}.semantics { paneTitle = document.title },
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(Modifier.padding(vertical = 8.dp).widthIn(max = 240.dp)) {
            Segments(document.views.map { Choice(it.label, it.on) { answer = core.call(it.call) as? JSONObject } }, remember(theme) { CardLook(theme) })
        }
        document.note?.let { Label(it, 13f, look.muted, Modifier.padding(horizontal = 16.dp).padding(bottom = 6.dp), lines = 3) }
        val text = shown?.words("text")
        if (text != null) Lines(text, look.text, around)
        else LazyColumn(Modifier.fillMaxSize(), contentPadding = around) {
            items(shown?.optJSONArray("rows").objects()) { row -> Entry(row, look) { ask("path" to (row.optJSONArray("path") ?: JSONArray())) } }
        }
    }
}

@Composable
private fun Entry(row: JSONObject, look: Look, toggle: () -> Unit) {
    val open = if (row.isNull("open")) null else row.getBoolean("open")
    val (label, value) = row.getString("label") to row.getString("value")
    val turned by animateFloatAsState(if (open == true) 90f else 0f, motion(look.still), label = "turned")
    val glyph = with(LocalDensity.current) { 12.sp.toDp() }
    Row(
        Modifier.fillMaxWidth()
            .then(if (open == null) Modifier.heightIn(min = 28.dp) else Modifier.control(look, 8.dp, null, press = toggle).heightIn(min = TOUCH).semantics { stateDescription = if (open) "Open" else "Closed" })
            .padding(start = STEP * row.getInt("depth").coerceAtMost(DEEPEST), top = 4.dp, bottom = 4.dp),
        Arrangement.spacedBy(6.dp),
        Alignment.CenterVertically,
    ) {
        Box(Modifier.size(glyph).rotate(turned)) { if (open != null) Glyph("chevron-right", glyph, look.muted) }
        BasicText(
            buildAnnotatedString {
                withStyle(SpanStyle(look.accent)) { append(label) }
                if (label.isNotEmpty() && value.isNotEmpty()) withStyle(SpanStyle(look.muted)) { append(": ") }
                withStyle(SpanStyle(if (row.getString("kind") in VALUES) look.text else look.muted)) { append(value) }
            },
            style = TextStyle(fontSize = 13.sp, fontFamily = FontFamily.Monospace, lineHeight = 19.sp, textDirection = TextDirection.Ltr),
        )
    }
}
