// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.error
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import dev.tarn.android.glass.Glass
import dev.tarn.android.glass.rounded
import dev.tarn.android.shell.Core
import dev.tarn.android.shell.PageStage
import dev.tarn.android.shell.Told
import kotlin.math.roundToInt
import kotlinx.coroutines.launch

private val HEIGHT = 284.dp
private val WIDEST = 560.dp
private val MARGIN = 8.dp

/** Where the sheet rests: over the keyboard, no wider than a hand spans, and clear of the status bar. */
internal fun Density.sheet(screen: IntSize, left: Int, top: Int, right: Int, bottom: Int, tall: Dp = HEIGHT): Rect {
    val margin = MARGIN.toPx()
    val width = minOf(screen.width - left - right - 2 * margin, WIDEST.toPx())
    val x = left + (screen.width - left - right - width) / 2
    val floor = screen.height - bottom - margin
    val height = minOf(tall.toPx() * maxOf(1f, fontScale), floor - top - margin).coerceAtLeast(0f)
    return Rect(x, floor - height, x + width, floor)
}

/** Where a small card opens for [from]: below it where [room] allows, else above. */
internal fun Density.near(room: Rect, from: Rect, tall: Dp, mirrored: Boolean): Rect {
    val gap = 8.dp.toPx()
    val width = minOf(360.dp.toPx(), room.width)
    val height = minOf(tall.toPx() * maxOf(1f, fontScale), room.height)
    val left = (if (mirrored) from.right - width else from.left).coerceIn(room.left, room.right - width)
    val below = from.bottom + gap
    val top = (if (below + height <= room.bottom) below else from.top - gap - height).coerceIn(room.top, room.bottom - height)
    return Rect(left, top, left + width, top + height)
}

/** [sheet] within the insets of the moment, or [near] what it is for. */
@Composable
internal fun floating(tall: Dp = HEIGHT, near: Rect? = null, down: () -> Float = { 0f }): Density.(IntSize) -> Rect {
    val insets = WindowInsets.systemBars.union(WindowInsets.ime).union(WindowInsets.displayCutout)
    val direction = LocalLayoutDirection.current
    if (near != null) return { screen ->
        val edge = 12.dp.toPx()
        val room = Rect(insets.getLeft(this, direction) + edge, insets.getTop(this) + edge, screen.width - insets.getRight(this, direction) - edge, screen.height - insets.getBottom(this) - edge)
        near(room, near, tall, direction == LayoutDirection.Rtl)
    }
    return { screen -> sheet(screen, insets.getLeft(this, direction), insets.getTop(this), insets.getRight(this, direction), insets.getBottom(this), tall).translate(0f, down()) }
}

/** The field for a new tab or the page's address, with what matches below it. */
@Composable
internal fun Sheet(stage: PageStage, state: PhoneState, sheet: Sheet, core: Core, presence: Presence, from: Rect, plus: Boolean) {
    val look = state.look
    val glass = remember(look.card, look.light) { Glass.card(look.card, look.light) }
    val down = remember { Animatable(0f) }
    val scope = rememberCoroutineScope()
    LaunchedEffect(state.sheet != null) { if (state.sheet != null) down.snapTo(0f) }
    val far = with(LocalDensity.current) { 90.dp.toPx() }
    val close = { core.call(command("cancel")).let {} }
    Grown(
        stage,
        glass,
        if (sheet.new) "New Tab" else "Address",
        from,
        24.dp,
        32.dp,
        presence,
        look.still,
        close,
        floating { down.value },
        if (plus) { { Icon(Icons.PLUS, 20.dp, look.text) } } else null,
    ) {
        Column(Modifier.padding(horizontal = 14.dp)) {
            val drags = rememberDraggableState { by -> scope.launch { down.snapTo(maxOf(0f, down.value + by)) } }
            Box(
                Modifier.fillMaxWidth().height(26.dp).draggable(
                    drags,
                    Orientation.Vertical,
                    onDragStopped = { speed -> if (down.value > far || speed > 5 * far) close() else down.animateTo(0f, motion(look.still)) },
                ),
                Alignment.TopCenter,
            ) { Box(Modifier.padding(top = 10.dp).size(38.dp, 5.dp).background(look.text.copy(alpha = if (look.light) 0.24f else 0.36f), rounded(3.dp))) }
            AddressField(state, sheet, core, close)
            Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(bottom = 10.dp)) {
                if (sheet.tiles.isNotEmpty()) {
                    Spacer(Modifier.height(18.dp))
                    Links(core, sheet.tiles, look, look.text, 54.dp, 14.dp, 6.dp, false, null)
                    Spacer(Modifier.height(12.dp))
                }
                sheet.rows.forEachIndexed { at, site ->
                    if (at > 0) Box(Modifier.fillMaxWidth().height(0.5.dp).background(look.hairline))
                    Match(site, look) { core.call(site.command) }
                }
            }
        }
    }
}

@Composable
private fun AddressField(state: PhoneState, sheet: Sheet, core: Core, close: () -> Unit) {
    val look = state.look
    val focus = remember { FocusRequester() }
    val keyboard = LocalSoftwareKeyboardController.current
    val shake = remember { Animatable(0f) }
    var value by remember { mutableStateOf(TextFieldValue()) }
    val caret = value.selection == TextRange(value.text.length)
    val rest = if (caret && sheet.typed == value.text) sheet.text.drop(sheet.typed.length) else ""
    val told = remember { Told() }
    val type = { text: String ->
        told.tell(text)
        core.call(command("type", "text" to text))
    }

    LaunchedEffect(state.sheet != null) {
        if (state.sheet == null) return@LaunchedEffect
        told.forget()
        value = TextFieldValue(sheet.typed, TextRange(sheet.typed.length))
        focus.requestFocus()
        keyboard?.show()
    }
    LaunchedEffect(sheet.typed) { if (told.news(sheet.typed)) value = TextFieldValue(sheet.typed, TextRange(sheet.typed.length)) }
    LaunchedEffect(sheet.rejected) {
        if (sheet.rejected > 0 && !look.still) for (to in listOf(1f, -0.7f, 0.4f, 0f)) shake.animateTo(to, tween(60))
    }
    Row(
        Modifier
            .fillMaxWidth()
            .offset { IntOffset((shake.value * 8.dp.toPx()).roundToInt(), 0) }
            .heightIn(min = TOUCH)
            .effect(core, look, 24.dp)
            .background(look.field, rounded(24.dp))
            .edged(look, 24.dp)
            .padding(start = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(Icons.SEARCH, 20.dp, look.text, LocalLayoutDirection.current == LayoutDirection.Rtl)
        Box(Modifier.weight(1f).padding(start = 10.dp, end = if (value.text.isEmpty() && !sheet.editable) 16.dp else 0.dp), Alignment.CenterStart) {
            if (value.text.isEmpty()) Label(sheet.hint, 17f, look.muted)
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
                    .onPreviewKeyEvent { key -> (key.key == Key.Escape && key.type == KeyEventType.KeyDown).also { if (it) close() } }
                    .semantics {
                        contentDescription = sheet.hint
                        if (rest.isNotEmpty()) stateDescription = sheet.text
                        if (sheet.rejected > 0) error(sheet.rejection)
                    },
                rest = rest,
                done = { core.call(command("go")) },
            )
        }
        if (value.text.isNotEmpty()) Box(
            Modifier.size(TOUCH).control(look, 24.dp, "Clear") {
                value = TextFieldValue()
                type("")
            },
            Alignment.Center,
        ) { Icon(Icons.CLOSE, 17.dp, look.text) }
        else if (sheet.editable) Box(Modifier.size(TOUCH).control(look, 24.dp, "Edit This Address") { core.call(command("editUrl")) }, Alignment.Center) {
            Icon(Icons.EDIT, 17.dp, look.text)
        }
    }
    if (sheet.rejected > 0) Wrong(sheet.rejection, look)
}

@Composable
private fun Match(site: Site, look: Look, open: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 60.dp).control(look, 12.dp, null, press = open).padding(horizontal = 6.dp, vertical = 6.dp),
        Arrangement.spacedBy(13.dp),
        Alignment.CenterVertically,
    ) {
        SiteIcon(site, 34.dp, 9.dp, look)
        Column(Modifier.weight(1f)) {
            Label(site.title, 15f, look.text)
            if (site.detail.isNotEmpty()) Label(site.detail, 13f, look.muted)
        }
        Icon(Icons.NEXT, 16.dp, look.muted, LocalLayoutDirection.current == LayoutDirection.Rtl)
    }
}
