// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import dev.tarn.android.cards.Glyph
import dev.tarn.android.glass.Finish
import dev.tarn.android.glass.Glass
import dev.tarn.android.glass.rounded
import dev.tarn.android.shell.Core
import dev.tarn.android.shell.PageStage
import dev.tarn.android.shell.StartsReader
import dev.tarn.android.shell.Told
import dev.tarn.android.shell.startsReader
import org.json.JSONObject

/** The field that searches the page, over the keyboard or in the place of the bar, below the page's address where [site] opens its card; the page stays in reach. */
@Composable
internal fun Find(core: Core, stage: PageStage, state: PhoneState, panel: JSONObject, presence: Presence, from: Rect, site: (() -> Unit)? = null, close: () -> Unit) {
    val look = state.look
    val glass = remember(look.card, look.light) { Glass.card(look.card, look.light) }
    val surface = remember(look.bar, look.light) { Glass.bar(look.bar, look.light) }
    val place = floating(56.dp)
    val focus = remember { FocusRequester() }
    val keyboard = LocalSoftwareKeyboardController.current
    val given = panel.getString("text")
    var text by remember { mutableStateOf(TextFieldValue(given, TextRange(given.length))) }
    val told = remember { Told() }
    fun step(name: String) = core.call(panel.getJSONObject(name).getJSONObject("call"))
    LaunchedEffect(given) { if (told.news(given) && given != text.text) text = TextFieldValue(given, TextRange(given.length)) }
    LaunchedEffect(Unit) {
        if (given.isNotEmpty()) return@LaunchedEffect keyboard?.hide() ?: Unit
        focus.requestFocus()
        keyboard?.show()
    }
    StartsReader(core)
    val address = state.address
    if (site != null && address != null) Box(
        Modifier
            .layout { inner, limits ->
                val field = place(IntSize(limits.maxWidth, limits.maxHeight))
                val pill = inner.measure(Constraints(maxWidth = field.width.toInt()))
                layout(limits.maxWidth, limits.maxHeight) { pill.place((limits.maxWidth - pill.width) / 2, field.top.toInt() - pill.height) }
            }
            .graphicsLayer { alpha = presence.value.coerceIn(0f, 1f) }
            .sizeIn(minWidth = TOUCH, minHeight = TOUCH)
            .control(look, 24.dp, address.spoken, press = site),
        Alignment.Center,
    ) { Box(Modifier.clearAndSetSemantics {}) { Pill(stage, address, state.mode, state.loading, look, surface, site = site) } }
    Grown(stage, glass, panel.getString("hint"), from, 24.dp, 28.dp, presence, look.still, close, place, modal = false) {
        Row(Modifier.fillMaxSize().padding(start = 18.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.weight(1f).heightIn(min = TOUCH), Alignment.CenterStart) {
                if (text.text.isEmpty()) Label(panel.getString("hint"), 17f, look.muted, Modifier.clearAndSetSemantics {})
                Field(
                    text,
                    {
                        val changed = it.text != text.text
                        text = it
                        if (changed) {
                            told.tell(it.text)
                            core.call("panelText", "text" to it.text)
                        }
                    },
                    look,
                    Modifier.focusRequester(focus).startsReader().semantics { contentDescription = panel.getString("hint") },
                    KeyboardType.Text,
                    ImeAction.Search,
                ) {
                    keyboard?.hide()
                    step("next")
                }
            }
            val count = panel.getString("count")
            if (count.isNotEmpty()) Label(count, 14f, if (panel.getBoolean("none")) look.text else look.muted, Modifier.padding(horizontal = 6.dp))
            for (name in listOf("previous", "next")) {
                val act = panel.getJSONObject(name)
                Box(Modifier.size(TOUCH).control(look, 24.dp, act.getString("label")) { step(name) }, Alignment.Center) { Glyph(act.getString("glyph"), 21.dp, look.text) }
            }
            Box(Modifier.size(TOUCH).control(look, 24.dp, "Close", press = close), Alignment.Center) { Glyph("close", 19.dp, look.text) }
        }
    }
}

/** The page's address as a code another device's camera reads, dark on white in every theme. */
@Composable
internal fun Code(stage: PageStage, state: PhoneState, panel: JSONObject, presence: Presence, from: Rect, close: () -> Unit) {
    val look = state.look
    val glass = remember(look.card, look.light) { Glass.card(look.card, look.light) }
    val rows = panel.optJSONArray("modules")
    Grown(stage, glass, panel.getString("title"), from, 24.dp, 32.dp, presence, look.still, close, floating(if (rows == null) 190.dp else 440.dp)) {
        Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(20.dp), Arrangement.spacedBy(14.dp), Alignment.CenterHorizontally) {
            Label(panel.getString("title"), 17f, look.text, Modifier.semantics { heading() }, FontWeight.SemiBold)
            if (rows != null) Box(Modifier.widthIn(max = 230.dp).fillMaxWidth().aspectRatio(1f).background(Color.White, rounded(16.dp)).semantics { contentDescription = panel.getString("spoken") }) {
                Canvas(Modifier.fillMaxSize()) {
                    val each = size.width / (rows.length() + 2 * QUIET)
                    for (y in 0 until rows.length()) for ((x, dark) in rows.getString(y).withIndex()) {
                        if (dark == '1') drawRect(Color.Black, Offset((x + QUIET) * each, (y + QUIET) * each), Size(each + 0.5f, each + 0.5f))
                    }
                }
            }
            panel.words("host")?.let { SiteName(it, 15f, look.text, weight = FontWeight.Medium, family = Finish.family) }
            Label(panel.getString("note"), 14f, look.muted, align = TextAlign.Center, lines = 4)
            Box(Modifier.fillMaxWidth().heightIn(min = TOUCH).background(look.field, rounded(24.dp)).edged(look, 24.dp).control(look, 24.dp, null, press = close), Alignment.Center) { Label("Done", 16f, look.text, weight = FontWeight.Medium) }
        }
    }
}

/** The empty edge a camera needs around the code, in modules. */
private const val QUIET = 4
