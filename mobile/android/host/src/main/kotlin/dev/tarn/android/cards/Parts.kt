// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.cards

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicSecureTextField
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.KeyboardActionHandler
import androidx.compose.foundation.text.input.TextFieldDecorator
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.editableText
import androidx.compose.ui.semantics.hideFromAccessibility
import androidx.compose.ui.semantics.inputText
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import dev.tarn.android.Browser
import dev.tarn.android.shell.NoLearning
import org.json.JSONArray
import org.json.JSONObject

internal val TOUCH = 48.dp
internal val CORNER = 32.dp
private val ANSWER = 50.dp

internal fun JSONObject.words(name: String): String? = if (isNull(name)) null else getString(name).ifEmpty { null }

internal fun JSONObject.list(name: String): List<JSONObject> = optJSONArray(name).objects()

private fun JSONArray?.objects() = if (this == null) emptyList() else List(length(), ::getJSONObject)

/** The fixed colours of security UI and its fills, which hide everything beneath them. */
@Immutable
internal class Look(theme: JSONObject) {
    private val secure = theme.getJSONObject("secure")
    private val panels = theme.getJSONObject("panels")
    val text = color(secure, "text")
    val muted = color(secure, "muted")
    val control = color(secure, "control")
    val hairline = color(secure, "hairline")
    val pressed = color(secure, "pressed")
    val accent = color(secure, "accent")
    val accentText = color(secure, "accentText")
    val onAccent = color(secure, "onAccent")
    val warning = color(secure, "warning")
    val danger = color(secure, "danger")
    val success = color(secure, "success")
    val surface = color(secure, "surface").copy(alpha = 1f)
    val chip = color(secure, "chip").copy(alpha = 1f)
    val ground = theme.getJSONObject("backdrop").let { Brush.verticalGradient(listOf(color(it, "from").copy(alpha = 1f), color(it, "to").copy(alpha = 1f))) }

    fun panel(name: String) = color(panels, name).copy(alpha = 1f)

    fun tint(name: String?) = when (name) {
        "accent" -> accentText
        "warning" -> warning
        "danger" -> danger
        "success" -> success
        else -> muted
    }

    private fun color(of: JSONObject, name: String) = Color(Browser.argb(of.getString(name)))
}

/** Text that keeps its own reading direction, so an address reads the same in every language, and starts where the layout does. */
@Composable
internal fun Words(
    text: String,
    size: Float,
    color: Color,
    modifier: Modifier = Modifier,
    weight: FontWeight = FontWeight.Normal,
    align: TextAlign? = null,
    direction: TextDirection = TextDirection.Content,
) {
    val start = if (LocalLayoutDirection.current == LayoutDirection.Rtl) TextAlign.Right else TextAlign.Left
    BasicText(text, modifier, TextStyle(color, size.sp, weight, textAlign = align ?: start, textDirection = direction, lineHeight = 1.36.em, lineHeightStyle = LineHeightStyle.Default))
}

@Composable
internal fun Tile(glyph: String, tint: Color, look: Look, size: Dp = 56.dp) =
    Box(Modifier.size(size).background(tint.copy(alpha = 0.16f).compositeOver(look.surface), RoundedCornerShape(size * 0.29f)), Alignment.Center) { Glyph(glyph, size * 0.46f, tint) }

internal fun Modifier.card(look: Look, fill: Color) = shadow(18.dp, RoundedCornerShape(CORNER), clip = false)
    .background(fill, RoundedCornerShape(CORNER))
    .border(0.5.dp, look.hairline, RoundedCornerShape(CORNER))

internal fun Modifier.pressable(look: Look, corner: Dp, enabled: Boolean = true, press: () -> Unit) = composed {
    val touches = remember { MutableInteractionSource() }
    val held by touches.collectIsPressedAsState()
    val focused by touches.collectIsFocusedAsState()
    val shape = RoundedCornerShape(corner)
    this
        .background(if (held) look.pressed else Color.Transparent, shape)
        .then(if (focused) Modifier.border(2.dp, look.accentText, shape) else Modifier)
        .clickable(touches, null, enabled, role = Role.Button, onClick = press)
}

/** What an answer that is not yet [ready] says as its state. */
internal fun Modifier.waiting(prompts: JSONObject, ready: Boolean) = if (ready) this else semantics { prompts.words("waiting")?.let { stateDescription = it } }

@Composable
internal fun Pill(label: String, look: Look, modifier: Modifier = Modifier, main: Boolean = false, enabled: Boolean = true, press: () -> Unit) {
    val shape = RoundedCornerShape(ANSWER / 2)
    val faded = if (enabled) 1f else 0.5f
    Box(
        modifier
            .heightIn(min = ANSWER)
            .background((if (main) look.accent else look.control).run { copy(alpha = alpha * faded) }, shape)
            .pressable(look, ANSWER / 2, enabled, press)
            .padding(horizontal = 14.dp, vertical = 8.dp),
        Alignment.Center,
    ) {
        Words(label, 16f, (if (main) look.onAccent else look.text).run { copy(alpha = alpha * faded) }, weight = FontWeight.Medium, align = TextAlign.Center)
    }
}

@Composable
internal fun Answers(gap: Dp = 8.dp, buttons: @Composable () -> Unit) = Layout(buttons, Modifier.fillMaxWidth()) { measurables, limits ->
    val gap = gap.roundToPx()
    val width = limits.maxWidth
    val share = if (measurables.isEmpty()) width else (width - gap * (measurables.size - 1)) / measurables.size
    val beside = measurables.all { it.maxIntrinsicWidth(Constraints.Infinity) <= share }
    val each = if (beside) share else width
    val tallest = if (beside) measurables.maxOfOrNull { it.minIntrinsicHeight(each) } ?: 0 else 0
    val placed = measurables.map { it.measure(Constraints(each, each, tallest)) }
    val height = if (beside) placed.maxOfOrNull { it.height } ?: 0 else placed.sumOf { it.height } + gap * (placed.size - 1)
    layout(width, height) {
        var at = 0
        for (button in placed) {
            if (beside) button.placeRelative(at, 0) else button.placeRelative(0, at)
            at += (if (beside) button.width else button.height) + gap
        }
    }
}

internal class Choice(val label: String, val chosen: Boolean, val choose: () -> Unit)

@Composable
internal fun Segments(choices: List<Choice>, look: Look) = Box(
    Modifier.background(look.control, RoundedCornerShape(16.dp)).padding(3.dp).selectableGroup(),
) {
    Answers(0.dp) {
        for (choice in choices) {
            val shape = RoundedCornerShape(13.dp)
            Box(
                Modifier
                    .then(if (choice.chosen) Modifier.shadow(2.dp, shape).background(look.surface, shape) else Modifier)
                    .heightIn(min = TOUCH)
                    .selectable(choice.chosen, role = Role.RadioButton, onClick = choice.choose)
                    .padding(horizontal = 4.dp),
                Alignment.Center,
            ) { Words(choice.label, 15f, if (choice.chosen) look.text else look.muted, weight = FontWeight.Medium, align = TextAlign.Center) }
        }
    }
}

@Composable
internal fun Knob(on: Boolean, look: Look) = Box(
    Modifier.size(50.dp, 30.dp).background(if (on) look.accent else look.control, RoundedCornerShape(15.dp)).border(1.dp, if (on) Color.Transparent else look.muted, RoundedCornerShape(15.dp)),
    Alignment.CenterStart,
) { Box(Modifier.offset(x = if (on) 23.dp else 3.dp).size(24.dp).background(if (on) look.onAccent else look.muted, RoundedCornerShape(12.dp))) }

/** Compose would hand accessibility services the text of a secret field itself, so they get its dots. */
internal fun Modifier.secret(label: String, state: TextFieldState) = semantics(true) {
    contentDescription = label
    AnnotatedString("\u2022".repeat(state.text.length)).let {
        editableText = it
        inputText = it
    }
}

/** A field whose text lives in memory only: [state] is never saved, and the keyboard learns nothing. */
@Composable
internal fun Entry(label: String, state: TextFieldState, secret: Boolean, last: Boolean, look: Look, submit: () -> Unit) = Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
    val shape = RoundedCornerShape(14.dp)
    val touches = remember { MutableInteractionSource() }
    val focused by touches.collectIsFocusedAsState()
    val style = TextStyle(look.text, 17.sp, textDirection = TextDirection.Content)
    val frame = TextFieldDecorator { field ->
        Box(
            Modifier
                .fillMaxWidth()
                .heightIn(min = ANSWER)
                .background(look.control, shape)
                .border(if (focused) 2.dp else 1.dp, if (focused) look.accentText else look.hairline, shape)
                .padding(horizontal = 14.dp, vertical = 12.dp),
            Alignment.CenterStart,
        ) { field() }
    }
    val enter = KeyboardActionHandler { next -> if (last) submit() else next() }
    val action = if (last) ImeAction.Done else ImeAction.Next
    Words(label, 13.5f, look.muted, Modifier.semantics { hideFromAccessibility() })
    NoLearning {
        if (secret) {
            BasicSecureTextField(
                state,
                Modifier.fillMaxWidth().secret(label, state),
                textStyle = style,
                keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Password, imeAction = action),
                onKeyboardAction = enter,
                cursorBrush = SolidColor(look.accentText),
                interactionSource = touches,
                decorator = frame,
            )
        } else {
            BasicTextField(
                state,
                Modifier.fillMaxWidth().semantics { contentDescription = label },
                textStyle = style,
                keyboardOptions = KeyboardOptions(KeyboardCapitalization.None, autoCorrectEnabled = false, imeAction = action),
                onKeyboardAction = enter,
                lineLimits = TextFieldLineLimits.SingleLine,
                cursorBrush = SolidColor(look.accentText),
                interactionSource = touches,
                decorator = frame,
            )
        }
    }
}

@Composable
internal fun Line(content: @Composable RowScope.() -> Unit) = Row(Modifier.fillMaxWidth().heightIn(min = TOUCH), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) { content() }
