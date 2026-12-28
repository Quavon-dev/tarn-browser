// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.tablet

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.error
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import dev.tarn.android.glass.Glass
import dev.tarn.android.glass.rounded
import dev.tarn.android.phone.Field
import dev.tarn.android.phone.Grown
import dev.tarn.android.phone.Icon
import dev.tarn.android.phone.Icons
import dev.tarn.android.phone.Label
import dev.tarn.android.phone.Presence
import dev.tarn.android.phone.Sheet
import dev.tarn.android.phone.SiteIcon
import dev.tarn.android.phone.TOUCH
import dev.tarn.android.phone.Wrong
import dev.tarn.android.phone.command
import dev.tarn.android.phone.control
import dev.tarn.android.phone.motion
import dev.tarn.android.phone.sized
import dev.tarn.android.shell.Core
import dev.tarn.android.shell.PageStage
import dev.tarn.android.shell.Told
import kotlin.math.roundToInt
import org.json.JSONObject

private const val FIELD = 56f
private const val HEAD = 40f
private const val ROW = 48f

/** Where the command card rests: near the top of the page's room, as tall as [tall] dp or as there is room for. */
internal fun Density.card(screen: IntSize, beside: Int, top: Int, bottom: Int, tall: Float, mirrored: Boolean): Rect {
    val margin = 12.dp.toPx()
    val room = screen.width - beside
    val width = minOf(640.dp.toPx(), room - 2 * margin).coerceAtLeast(0f)
    val floor = screen.height - bottom - margin
    val height = minOf(tall * density * maxOf(1f, fontScale), floor - top - margin).coerceAtLeast(0f)
    val left = (if (mirrored) 0 else beside) + (room - width) / 2
    val at = minOf(maxOf(112.dp.toPx(), top + margin), floor - height)
    return Rect(left, at, left + width, at + height)
}

/** The command card: the field for an address, a search or a command, and what matches it. */
@Composable
internal fun CommandCard(stage: PageStage, state: TabletState, sheet: Sheet, sections: List<Section>, core: Core, presence: Presence, from: Rect, beside: Int, above: Int, more: (Found, Rect) -> Unit) {
    val look = state.phone.look
    val glass = remember(look.card, look.light) { Glass.card(look.card, look.light) }
    val insets = WindowInsets.systemBars.union(WindowInsets.ime)
    val mirrored = LocalLayoutDirection.current == LayoutDirection.Rtl
    val rows = sections.flatMap { it.rows }
    val tall = FIELD + (if (rows.isEmpty()) 0f else 13f) + sections.sumOf { (if (it.title == null) 0f else HEAD).toDouble() + it.rows.size * ROW }.toFloat() + if (sheet.rejected > 0) 44f else 0f
    val height by animateFloatAsState(tall, motion(look.still), label = "tall")
    var chosen by remember(rows.map { it.site.command.toString() }) { mutableIntStateOf(0) }
    val list = rememberLazyListState()
    val places = remember { HashMap<String?, Rect>() }
    val close = { core.call("cancel").let {} }
    val density = LocalDensity.current.density
    val run = { call: JSONObject -> core.call(stage.sized(call, density)).let {} }
    LaunchedEffect(chosen) {
        val line = sections.fold(0 to 0) { (lines, seen), section ->
            val head = if (section.title == null) 0 else 1
            if (chosen < seen) lines to seen else (if (chosen < seen + section.rows.size) lines + head + chosen - seen else lines + head + section.rows.size) to seen + section.rows.size
        }.first
        val shown = list.layoutInfo.visibleItemsInfo
        if (shown.isNotEmpty() && shown.none { it.index == line && it.offset >= 0 && it.offset + it.size <= list.layoutInfo.viewportEndOffset }) list.animateScrollToItem(maxOf(0, line - 2))
    }
    Grown(stage, glass, if (sheet.new) "New Tab" else "Address", from, 27.dp, 22.dp, presence, look.still, close, { card(it, beside, maxOf(insets.getTop(this), above), insets.getBottom(this), height, mirrored) }) {
        Column(Modifier.fillMaxSize()) {
            Entry(state, sheet, core, rows, chosen, { chosen = it }, { rows.getOrNull(chosen)?.takeIf { it.more }?.let { row -> places[row.id]?.let { more(row, it) } } != null }, run, close)
            if (sheet.rejected > 0) Box(Modifier.padding(horizontal = 14.dp)) { Wrong(sheet.rejection, look) }
            if (rows.isNotEmpty()) Box(Modifier.fillMaxWidth().height(1.dp).background(look.hairline))
            LazyColumn(Modifier.weight(1f).fillMaxWidth().padding(horizontal = 7.dp), list) {
                var at = 0
                for (section in sections) {
                    section.title?.let { title ->
                        item { Box(Modifier.fillMaxWidth().heightIn(min = HEAD.dp).padding(start = 12.dp, bottom = 6.dp), Alignment.BottomStart) { Label(title, 13f, look.muted, Modifier.semantics { heading() }, FontWeight.SemiBold) } }
                    }
                    for (row in section.rows) {
                        val ix = at++
                        item { Match(row, state, ix == chosen, Modifier.onGloballyPositioned { places[row.id] = it.boundsInRoot() }, { places[row.id]?.let { more(row, it) } }) { run(row.site.command) } }
                    }
                }
            }
        }
    }
}

@Composable
private fun Match(found: Found, state: TabletState, chosen: Boolean, modifier: Modifier, more: () -> Unit, open: () -> Unit) {
    val look = state.phone.look
    val shape = rounded(12.dp)
    Row(
        modifier.fillMaxWidth().heightIn(min = ROW.dp).background(if (chosen) state.selected else Color.Transparent, shape)
            .then(if (found.more) Modifier.other(more) else Modifier)
            .control(look, 12.dp, null, more.takeIf { found.more }, "More Actions", open).padding(horizontal = 12.dp),
        Arrangement.spacedBy(12.dp),
        Alignment.CenterVertically,
    ) {
        SiteIcon(found.site, 20.dp, 5.dp, look)
        Row(Modifier.weight(1f), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
            Name(found.site.title, 15f, look.text, Modifier.weight(1f, false), chosen)
            if (found.site.detail.isNotEmpty()) Label(found.site.detail, 14f, look.muted)
        }
        Label(found.does, 13f, if (chosen) look.text else look.muted, weight = FontWeight.Medium)
    }
}

@Composable
private fun Entry(state: TabletState, sheet: Sheet, core: Core, rows: List<Found>, chosen: Int, choose: (Int) -> Unit, more: () -> Boolean, run: (JSONObject) -> Unit, close: () -> Unit) {
    val look = state.phone.look
    val focus = remember { FocusRequester() }
    val keyboard = LocalSoftwareKeyboardController.current
    val shake = remember { Animatable(0f) }
    val open = state.phone.sheet != null
    var value by remember { mutableStateOf(TextFieldValue()) }
    val caret = value.selection == TextRange(value.text.length)
    val rest = if (caret && sheet.typed == value.text) sheet.text.drop(sheet.typed.length) else ""
    val told = remember { Told() }
    val type = { text: String ->
        told.tell(text)
        core.call("type", "text" to text)
    }
    LaunchedEffect(open) {
        if (!open) return@LaunchedEffect
        told.forget()
        value = TextFieldValue(sheet.typed, TextRange(sheet.typed.length))
        focus.requestFocus()
        keyboard?.show()
    }
    LaunchedEffect(sheet.typed) { if (told.news(sheet.typed)) value = TextFieldValue(sheet.typed, TextRange(sheet.typed.length)) }
    LaunchedEffect(sheet.rejected) { if (sheet.rejected > 0 && !look.still) for (to in listOf(1f, -0.7f, 0.4f, 0f)) shake.animateTo(to, tween(60)) }
    Row(
        Modifier.fillMaxWidth().offset { IntOffset((shake.value * 8.dp.toPx()).roundToInt(), 0) }.heightIn(min = FIELD.dp).padding(start = 19.dp, end = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(Icons.SEARCH, 19.dp, look.text, LocalLayoutDirection.current == LayoutDirection.Rtl)
        Box(Modifier.weight(1f).padding(horizontal = 14.dp), Alignment.CenterStart) {
            if (value.text.isEmpty()) Label(state.layout.hint, 17f, look.muted)
            Field(
                value,
                {
                    val drops = rest.isNotEmpty() && it.text == value.text.dropLast(1)
                    val changed = it.text != value.text
                    if (!drops) value = it
                    if (changed) type(value.text)
                },
                look,
                Modifier
                    .focusRequester(focus)
                    .onPreviewKeyEvent { event ->
                        if (event.key == Key.DirectionRight && caret && rest.isEmpty()) return@onPreviewKeyEvent event.type == KeyEventType.KeyDown && more()
                        val step = when (event.key) {
                            Key.DirectionDown -> 1
                            Key.DirectionUp -> -1
                            Key.Escape -> 0
                            else -> return@onPreviewKeyEvent false
                        }
                        if (event.type == KeyEventType.KeyDown) if (step == 0) close() else if (rows.isNotEmpty()) choose((chosen + step).mod(rows.size))
                        true
                    }
                    .semantics {
                        contentDescription = state.layout.hint
                        stateDescription = if (rest.isNotEmpty()) sheet.text else rows.getOrNull(chosen)?.run { "${site.title}, $does" }.orEmpty()
                        if (sheet.rejected > 0) error(sheet.rejection)
                    },
                rest = rest,
                done = { run(rows.getOrNull(chosen)?.site?.command ?: command("go")) },
            )
        }
        if (value.text.isNotEmpty()) Tool("close", "Clear", look, Modifier.size(TOUCH)) {
            value = TextFieldValue()
            type("")
        } else if (sheet.editable) Tool("pencil", "Edit This Address", look) { core.call("editUrl") }
    }
}
