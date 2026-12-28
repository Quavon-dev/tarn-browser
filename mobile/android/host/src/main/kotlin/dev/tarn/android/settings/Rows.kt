// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.settings

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicSecureTextField
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.clearText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.editableText
import androidx.compose.ui.semantics.inputText
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.tarn.android.cards.rememberWait
import dev.tarn.android.cards.uncovered
import dev.tarn.android.cards.waiting
import dev.tarn.android.glass.rounded
import dev.tarn.android.shell.NoLearning
import dev.tarn.android.shell.Told
import org.json.JSONObject

/** Whether a row has the room for its control beside its words. */
internal val LocalRoomy = staticCompositionLocalOf { false }

@Composable
internal fun Row(row: JSONObject) {
    when (row.getString("kind")) {
        "switch" -> Switch(row)
        "choice" -> Choice(row)
        "open" -> Open(row)
        "item" -> Item(row)
        "acts" -> Beside(row) { Buttons(row.objects("acts")) }
        "text" -> Said(row)
        "form" -> Form(row)
        "swatches" -> Swatches(row)
        "icons" -> Icons(row)
        "themes" -> Themes(row)
        "colors" -> Colors(row)
        "shield" -> Shield(row)
        "week" -> Week(row)
        "question" -> Pending(row)
    }
}

@Composable
private fun Label(row: JSONObject, modifier: Modifier = Modifier) {
    val look = LocalLook.current
    val (label, note) = row.words("label") to row.words("note")
    if (label != null || note != null) Column(modifier, Arrangement.spacedBy(2.dp)) {
        label?.let { Words(it, 16f, look.text) }
        note?.let { Words(it, 13.5f, look.muted) }
    }
}

/** The words with their control beside them, or beneath where the row is narrow. */
@Composable
private fun Beside(row: JSONObject, control: @Composable () -> Unit) {
    val named = !row.isNull("label") || !row.isNull("note")
    val modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 10.dp)
    if (LocalRoomy.current && named) {
        Row(modifier, Arrangement.spacedBy(16.dp), Alignment.CenterVertically) {
            Label(row, Modifier.weight(1f))
            Box(Modifier.widthIn(max = 420.dp)) { control() }
        }
    } else {
        Column(modifier, Arrangement.spacedBy(8.dp)) {
            Label(row)
            control()
        }
    }
}

@Composable
private fun Switch(row: JSONObject) {
    val (acts, look) = LocalActs.current to LocalLook.current
    val on = row.getBoolean("on")
    val source = remember { MutableInteractionSource() }
    Row(
        Modifier.fillMaxWidth().touched(source, LocalRing.current).toggleable(on, source, null, role = Role.Switch) { acts.run(row) }.heightIn(min = 56.dp).padding(horizontal = 16.dp, vertical = 10.dp),
        Arrangement.spacedBy(16.dp),
        Alignment.CenterVertically,
    ) {
        Label(row, Modifier.weight(1f))
        Box(Modifier.size(50.dp, 30.dp).background(if (on) look.accent else look.control, CircleShape).border(1.dp, if (on) look.accentText else look.muted, CircleShape)) {
            Box(Modifier.offset(if (on) 23.dp else 4.dp, if (on) 3.dp else 4.dp).size(if (on) 24.dp else 22.dp).background(if (on) look.onAccent else look.muted, CircleShape))
        }
    }
}

@Composable
private fun Choice(row: JSONObject) = Beside(row) {
    val options = row.objects("options")
    if (row.optBoolean("menu")) Menu(row, options) else Segments(options, row.optBoolean("many"))
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Segments(options: List<JSONObject>, many: Boolean = false) {
    val (acts, look) = LocalActs.current to LocalLook.current
    FlowRow(Modifier.clip(rounded(14.dp)).background(look.control).padding(3.dp).then(if (many) Modifier else Modifier.selectableGroup())) {
        for (option in options) {
            val chosen = option.getBoolean("chosen")
            val source = remember { MutableInteractionSource() }
            val shape = rounded(11.dp)
            val press = { acts.run(option) }
            Box(
                Modifier.then(if (chosen) Modifier.shadow(2.dp, shape).background(look.chosen, shape).then(if (look.light) Modifier else Modifier.border(1.5.dp, look.accentText, shape)) else Modifier)
                    .touched(source, shape)
                    .then(if (many) Modifier.toggleable(chosen, source, null, role = Role.Checkbox) { press() } else Modifier.selectable(chosen, source, null, role = Role.RadioButton, onClick = press))
                    .defaultMinSize(TOUCH, TOUCH).padding(horizontal = if (many) 6.dp else 14.dp, vertical = 8.dp),
                Alignment.Center,
            ) { Words(option.getString("label"), 15f, if (chosen) look.text else look.muted, weight = FontWeight.Medium) }
        }
    }
}

@Composable
private fun Menu(row: JSONObject, options: List<JSONObject>) {
    val (acts, look) = LocalActs.current to LocalLook.current
    var open by remember { mutableStateOf(false) }
    val chosen = options.firstOrNull { it.getBoolean("chosen") }
    val name = row.words("label").orEmpty()
    Row(
        Modifier.heightIn(min = TOUCH).padding(vertical = 4.dp).clip(rounded(12.dp)).background(look.control)
            .semantics(true) { contentDescription = name }.pressed { open = true }.heightIn(min = 40.dp).padding(horizontal = 14.dp, vertical = 8.dp),
        Arrangement.spacedBy(8.dp),
        Alignment.CenterVertically,
    ) {
        chosen?.color("color")?.let { Dot(it) }
        Words(chosen?.getString("label").orEmpty(), 15f, look.text, Modifier.weight(1f, false), FontWeight.Medium)
        Glyph("chevrons-up-down", 16.dp, look.muted)
    }
    if (open) Sheet({ open = false }) {
        Words(name, 17f, look.sheetText, Modifier.padding(horizontal = 20.dp, vertical = 8.dp), FontWeight.SemiBold)
        Column(Modifier.selectableGroup()) {
            for (option in options) {
                val on = option.getBoolean("chosen")
                val source = remember { MutableInteractionSource() }
                Row(
                    Modifier.fillMaxWidth().touched(source).selectable(on, source, null, role = Role.RadioButton) {
                        open = false
                        acts.run(option)
                    }.heightIn(min = TOUCH).padding(horizontal = 20.dp, vertical = 10.dp),
                    Arrangement.spacedBy(12.dp),
                    Alignment.CenterVertically,
                ) {
                    option.color("color")?.let { Dot(it) }
                    Words(option.getString("label"), 16f, look.sheetText, Modifier.weight(1f))
                    if (on) Glyph("check", 20.dp, look.sheetText)
                }
            }
        }
    }
}

@Composable
private fun Dot(color: Color) = Box(Modifier.size(14.dp).background(color, CircleShape))

@Composable
private fun Open(row: JSONObject) {
    val (acts, look) = LocalActs.current to LocalLook.current
    val color = row.color("color")
    val glyph = row.words("glyph")
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Row(
            Modifier.weight(1f).pressed { acts.run(row) }.heightIn(min = 56.dp).padding(start = 16.dp, end = 12.dp, top = 10.dp, bottom = 10.dp),
            Arrangement.spacedBy(14.dp),
            Alignment.CenterVertically,
        ) {
            when {
                glyph != null && color != null -> Tile(glyph, color)
                glyph != null -> Box(Modifier.size(30.dp), Alignment.Center) { Glyph(glyph, 21.dp, look.text) }
                color != null -> Dot(color)
            }
            Label(row, Modifier.weight(1f))
            row.words("value")?.let { Words(it, 14f, look.muted, Modifier.widthIn(max = 150.dp), align = TextAlign.End) }
            if (row.has("opens")) Glyph("chevron-right", 18.dp, look.muted)
        }
        for (act in row.objects("acts")) Small(act.words("glyph") ?: "ellipsis", act.getString("label")) { acts.run(act) }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Buttons(acts: List<JSONObject>, sheet: Boolean = false, press: (JSONObject) -> Unit = LocalActs.current::run) {
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        for (act in acts) Push(act.getString("label"), Modifier, act.optBoolean("enabled", true), act.optBoolean("main"), act.optBoolean("danger"), sheet) { press(act) }
    }
}

@Composable
private fun Item(row: JSONObject) {
    val (acts, look) = LocalActs.current to LocalLook.current
    val (small, wide) = row.objects("acts").partition { it.has("glyph") }
    Column(Modifier.fillMaxWidth().padding(start = 16.dp, end = if (small.isEmpty()) 16.dp else 4.dp, top = 6.dp, bottom = 6.dp)) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f).padding(vertical = 4.dp)) {
                Words(row.words("label").orEmpty(), 16f, look.text)
                row.words("detail")?.takeIf(String::isNotEmpty)?.let { Words(it, 13.5f, look.muted) }
            }
            if (wide.isNotEmpty()) Buttons(wide)
            for (act in small) Small(act.getString("glyph"), act.getString("label")) { acts.run(act) }
        }
        row.objects("options").takeIf(List<JSONObject>::isNotEmpty)?.let { Box(Modifier.padding(bottom = 6.dp)) { Segments(it) } }
    }
}

@Composable
private fun Said(row: JSONObject) {
    val look = LocalLook.current
    val warns = row.getString("tone") == "warning"
    val color = if (warns) look.warning else if (row.getString("tone") == "muted") look.muted else look.text
    Words(row.words("label").orEmpty(), 14f, color, Modifier.fillMaxWidth().then(if (warns) Modifier.background(look.sheet) else Modifier).padding(horizontal = 16.dp, vertical = 10.dp))
}

@Composable
private fun Form(row: JSONObject) = Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 10.dp), Arrangement.spacedBy(8.dp)) {
    val acts = LocalActs.current
    val fields = row.objects("fields")
    val secrets = remember { mutableStateMapOf<String, TextFieldState>() }
    Label(row)
    for (field in fields) {
        val name = field.getString("name")
        field.words("label")?.takeIf { it != field.words("hint") }?.let { Words(it, 13.5f, LocalLook.current.muted, Modifier.clearAndSetSemantics {}) }
        if (field.optBoolean("secret")) Secret(field, secrets.getOrPut(name, ::TextFieldState))
        else Field(field) { typed -> acts.send(JSONObject().put("do", "settingsDraft").put("key", row.getString("draft")).put("name", name).put("text", typed)) }
    }
    if (row.objects("acts").isNotEmpty()) Buttons(row.objects("acts")) { act ->
        val typed = secrets.map { (name, state) -> name to state.text.toString() }.toMap()
        val key = act.words("keeps")?.let { typed[it].orEmpty().trim() }
        val taken = when {
            !act.has("account") -> acts.send(act.getJSONObject("call"), *typed.toList().toTypedArray())?.optBoolean("clear") == true
            key?.isEmpty() == true -> false
            else -> true.also { acts.keep(act, key) }
        }
        if (taken) secrets.values.forEach { it.clearText() }
    }
}

/** A key or passphrase: it stays in this field until its act takes it, never in a draft or a saved state. Compose would hand accessibility services the text itself, so they get its dots. */
@Composable
private fun Secret(field: JSONObject, state: TextFieldState) {
    val look = LocalLook.current
    val label = field.words("label").orEmpty()
    NoLearning {
        BasicSecureTextField(
            state,
            Modifier.fillMaxWidth().semantics(true) {
                contentDescription = label
                AnnotatedString("\u2022".repeat(state.text.length)).let {
                    editableText = it
                    inputText = it
                }
            },
            textStyle = written(look.text, 16f),
            keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Password, imeAction = ImeAction.Done),
            cursorBrush = SolidColor(look.accentText),
            decorator = { inner -> Frame { inner() } },
        )
    }
}

@Composable
private fun Frame(content: @Composable RowScope.() -> Unit) {
    val look = LocalLook.current
    val shape = rounded(12.dp)
    Row(
        Modifier.fillMaxWidth().background(look.control, shape).border(1.dp, look.hairline, shape).heightIn(min = TOUCH).padding(horizontal = 14.dp, vertical = 12.dp),
        Arrangement.spacedBy(10.dp),
        Alignment.CenterVertically,
        content,
    )
}

/** A field that shows what is typed at once and takes the core's text when that is another one than it was told. */
@Composable
internal fun Field(field: JSONObject, modifier: Modifier = Modifier, glyph: String? = null, done: ((String) -> Unit)? = null, typed: (String) -> Unit = {}) {
    val look = LocalLook.current
    val value = field.words("value").orEmpty()
    var text by remember { mutableStateOf(value) }
    val told = remember { Told() }
    LaunchedEffect(value) { if (told.news(value)) text = value }
    val label = field.words("label").orEmpty()
    val lines = field.optBoolean("lines")
    NoLearning {
        BasicTextField(
            text,
            {
                if (it == text) return@BasicTextField
                text = it
                told.tell(it)
                typed(it)
            },
            modifier.fillMaxWidth().semantics(true) { contentDescription = label },
            textStyle = written(look.text, 16f),
            cursorBrush = SolidColor(look.accentText),
            singleLine = !lines,
            minLines = if (lines) 4 else 1,
            keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, imeAction = if (lines) ImeAction.Default else ImeAction.Done),
            keyboardActions = KeyboardActions {
                done?.invoke(text)
                defaultKeyboardAction(ImeAction.Done)
            },
            decorationBox = { inner ->
                Frame {
                    glyph?.let { Glyph(it, 18.dp, look.muted) }
                    Box(Modifier.weight(1f), Alignment.CenterStart) {
                        if (text.isEmpty()) Words(field.words("hint").orEmpty(), 16f, look.muted, Modifier.clearAndSetSemantics {})
                        inner()
                    }
                }
            },
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Swatches(row: JSONObject) = Beside(row) {
    val (acts, look) = LocalActs.current to LocalLook.current
    FlowRow(Modifier.selectableGroup()) {
        for (option in row.objects("options")) {
            val chosen = option.getBoolean("chosen")
            val source = remember { MutableInteractionSource() }
            val name = option.getString("label")
            Box(
                Modifier.size(TOUCH).semantics { contentDescription = name }.touched(source, CircleShape).selectable(chosen, source, null, role = Role.RadioButton) { acts.run(option) },
                Alignment.Center,
            ) {
                if (chosen) Box(Modifier.size(38.dp).border(2.5.dp, look.accentText, CircleShape))
                val color = option.color("color")
                Box(Modifier.size(28.dp).background(color ?: look.control, CircleShape).border(1.dp, look.hairline, CircleShape), Alignment.Center) {
                    if (color == null) Glyph(if (option.optString("id") == "custom") "plus" else "close", 14.dp, look.muted)
                }
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Icons(row: JSONObject) = Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 10.dp), Arrangement.spacedBy(8.dp)) {
    val (acts, look) = LocalActs.current to LocalLook.current
    Label(row)
    FlowRow(Modifier.selectableGroup()) {
        for (option in row.objects("options")) {
            val chosen = option.getBoolean("chosen")
            val source = remember { MutableInteractionSource() }
            val name = option.getString("label")
            val shape = rounded(12.dp)
            Box(
                Modifier.size(TOUCH).semantics { contentDescription = name }.then(if (chosen) Modifier.background(look.accent, shape) else Modifier).touched(source, shape)
                    .selectable(chosen, source, null, role = Role.RadioButton) { acts.run(option) },
                Alignment.Center,
            ) { Glyph(option.getString("glyph"), 22.dp, if (chosen) look.onAccent else look.text) }
        }
    }
}

@Composable
private fun Colors(row: JSONObject) = Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 10.dp), Arrangement.spacedBy(10.dp)) {
    val (acts, look) = LocalActs.current to LocalLook.current
    for (field in row.objects("fields")) Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        Box(Modifier.size(28.dp).background(field.color("color") ?: Color.Transparent, CircleShape).border(1.dp, look.hairline, CircleShape))
        Words(field.getString("label"), 15f, look.text, Modifier.weight(1f))
        Field(field, Modifier.weight(1f), done = { acts.send(field.getJSONObject("call"), "text" to it) })
    }
}

@Composable
private fun Pending(row: JSONObject) {
    val (acts, look) = LocalActs.current to LocalLook.current
    val prompts by LocalCore.current.part("prompts")
    val wait = rememberWait(row.toString())
    Column(Modifier.fillMaxWidth().uncovered(wait).background(look.sheet).padding(16.dp), Arrangement.spacedBy(6.dp)) {
        Words(row.getString("title"), 17f, look.sheetText, weight = FontWeight.SemiBold)
        val lines = row.getJSONArray("lines")
        for (at in 0 until lines.length()) Words(lines.getString(at), 14f, look.sheetMuted)
        if (wait.covered) prompts.words("covered")?.let { Words(it, 14f, look.warning, Modifier.semantics { liveRegion = LiveRegionMode.Polite }) }
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            for (act in row.objects("acts")) {
                val waits = act.optLong("waits")
                val ready = wait.ready(waits)
                Push(act.getString("label"), Modifier.waiting(prompts, ready), act.optBoolean("enabled", true) && ready, main = act.optBoolean("main"), sheet = true) { if (wait.guard.open(waits)) acts.run(act) }
            }
        }
    }
}
