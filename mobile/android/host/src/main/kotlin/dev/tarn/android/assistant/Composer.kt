// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.assistant

import android.view.KeyEvent
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.isShiftPressed
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import dev.tarn.android.glass.rounded
import dev.tarn.android.phone.Field
import dev.tarn.android.phone.Label
import dev.tarn.android.phone.TOUCH
import dev.tarn.android.phone.control
import dev.tarn.android.phone.edged
import dev.tarn.android.phone.objects
import dev.tarn.android.phone.words
import dev.tarn.android.settings.Glyph
import org.json.JSONObject

private val CORNER = 24.dp

/** The question, what goes with it and the button that sends it. */
@Composable
internal fun Composer(kit: Kit, panel: JSONObject) = Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(6.dp)) {
    val look = kit.look
    // With large text above the keyboard these scroll, and the button that sends or stops stays in reach.
    Column(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()), Arrangement.spacedBy(6.dp)) {
        panel.optJSONObject("notice")?.let { notice ->
            Column(Modifier.fillMaxWidth().background(look.address, rounded(16.dp)).padding(horizontal = 14.dp, vertical = 8.dp).semantics { liveRegion = LiveRegionMode.Polite }) {
                Label(notice.getString("text"), 14f, look.addressText, lines = 8, family = null)
                notice.optJSONObject("act")?.let { act ->
                    Box(Modifier.heightIn(min = TOUCH).control(look, 12.dp, null) { kit.doing.run(act) }, Alignment.CenterStart) { Label(act.getString("label"), 14.5f, look.addressText, weight = FontWeight.SemiBold, family = null) }
                }
            }
        }
        panel.words("willSend")?.let {
            Box(Modifier.padding(horizontal = 8.dp).heightIn(max = 72.dp).verticalScroll(rememberScrollState())) { Label(it, 12.5f, look.muted, lines = Int.MAX_VALUE) }
        }
    }
    Column(Modifier.fillMaxWidth().background(look.field, rounded(CORNER)).edged(look, CORNER)) {
        val chips = panel.optJSONArray("chips").objects()
        val send = panel.getJSONObject("send")
        val ready = panel.getBoolean("ready")
        Column(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState())) {
            if (chips.isNotEmpty()) Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 10.dp), Arrangement.spacedBy(6.dp)) { for (chip in chips) Chip(kit, chip) }
            Question(kit, panel.getJSONObject("question")) { if (ready) kit.doing.run(send) }
        }
        Row(Modifier.fillMaxWidth().padding(start = 4.dp, end = 4.dp, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            Row(Modifier.weight(1f).horizontalScroll(rememberScrollState()), verticalAlignment = Alignment.CenterVertically) {
                for (act in panel.optJSONArray("attach").objects()) Tap(kit, act)
                val model = panel.getJSONObject("model")
                Row(
                    Modifier
                        .heightIn(min = TOUCH)
                        .semantics { selected = model.getBoolean("on") }
                        .background(if (model.getBoolean("on")) look.tile else Color.Transparent, rounded(24.dp))
                        .control(look, 24.dp, model.getString("label")) { kit.doing.run(model) }
                        .padding(horizontal = 10.dp),
                    Arrangement.spacedBy(4.dp),
                    Alignment.CenterVertically,
                ) {
                    Label(model.getString("name"), 14f, look.muted)
                    Glyph("chevron-down", 14.dp, look.muted)
                }
            }
            val label = send.getString("label")
            Box(
                Modifier.size(TOUCH).then(if (ready) Modifier.control(look, 24.dp, label) { kit.doing.run(send) } else Modifier.alpha(0.4f).semantics { contentDescription = label; disabled() }),
                Alignment.Center,
            ) { Box(Modifier.size(36.dp).background(kit.fill, rounded(18.dp)), Alignment.Center) { Glyph(send.getString("glyph"), 18.dp, kit.onFill) } }
        }
    }
}

@Composable
private fun Chip(kit: Kit, chip: JSONObject) {
    val remove = chip.getJSONObject("remove")
    Box(Modifier.heightIn(min = TOUCH).control(kit.look, 24.dp, remove.getString("label")) { kit.doing.run(remove) }, Alignment.Center) {
        Row(Modifier.background(kit.look.tile, rounded(15.dp)).padding(horizontal = 11.dp, vertical = 6.dp), Arrangement.spacedBy(6.dp), Alignment.CenterVertically) {
            Label(chip.getString("label"), 13.5f, kit.look.text, direction = TextDirection.Content)
            Glyph(remove.getString("glyph"), 13.dp, kit.look.text)
        }
    }
}

@Composable
private fun Question(kit: Kit, question: JSONObject, send: () -> Unit) {
    fun at(text: String) = TextFieldValue(text, TextRange(text.length))
    val focus = remember { FocusRequester() }
    val keyboard = LocalSoftwareKeyboardController.current
    val placed = question.getInt("placed")
    var seen by remember { mutableIntStateOf(placed) }
    var value by remember { mutableStateOf(at(question.getString("text"))) }
    LaunchedEffect(placed) {
        if (placed == seen) return@LaunchedEffect
        seen = placed
        value = at(question.getString("text"))
        if (value.text.isEmpty()) return@LaunchedEffect
        focus.requestFocus()
        keyboard?.show()
    }
    Entry(kit, value, question.getString("hint"), 6, Modifier.focusRequester(focus).onPreviewKeyEvent { key ->
        val pressed = key.key == Key.Enter && !key.isShiftPressed && key.nativeKeyEvent.flags and KeyEvent.FLAG_SOFT_KEYBOARD == 0
        if (pressed && key.type == KeyEventType.KeyDown) send()
        pressed
    }) {
        val changed = it.text != value.text
        value = it
        if (changed) kit.doing.send(question.getJSONObject("call"), "text" to it.text)
    }
}

/** A field of the panel, with its [hint] while it is empty. */
@Composable
internal fun Entry(kit: Kit, value: TextFieldValue, hint: String, lines: Int, modifier: Modifier = Modifier, done: () -> Unit = {}, changed: (TextFieldValue) -> Unit) =
    Box(Modifier.fillMaxWidth().heightIn(min = TOUCH).padding(horizontal = 16.dp, vertical = 12.dp), Alignment.CenterStart) {
        if (value.text.isEmpty()) Label(hint, 17f, kit.look.muted)
        Field(value, changed, kit.look, modifier.semantics { contentDescription = hint }, KeyboardType.Text, if (lines > 1) ImeAction.Default else ImeAction.Done, lines = lines, done = done)
    }
