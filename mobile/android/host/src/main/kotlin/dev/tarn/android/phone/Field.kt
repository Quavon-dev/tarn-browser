// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.OffsetMapping
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.TransformedText
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.sp
import dev.tarn.android.shell.NoLearning

/** Every text field of the phone's chrome. */
@Composable
internal fun Field(
    value: TextFieldValue,
    changed: (TextFieldValue) -> Unit,
    look: Look,
    modifier: Modifier = Modifier,
    type: KeyboardType = KeyboardType.Uri,
    action: ImeAction = ImeAction.Go,
    rest: String = "",
    lines: Int = 1,
    done: () -> Unit,
) = NoLearning {
    BasicTextField(
        value,
        changed,
        modifier.fillMaxWidth(),
        textStyle = TextStyle(look.text, 17.sp),
        keyboardOptions = KeyboardOptions(if (lines == 1) KeyboardCapitalization.None else KeyboardCapitalization.Sentences, autoCorrectEnabled = lines > 1, keyboardType = type, imeAction = action),
        keyboardActions = KeyboardActions { done() },
        singleLine = lines == 1,
        maxLines = lines,
        visualTransformation = if (rest.isEmpty()) VisualTransformation.None else completing(rest, SpanStyle(background = look.accent.copy(alpha = 0.28f))),
        cursorBrush = SolidColor(look.accent),
    )
}

/** Shows [rest] after what was typed, where the caret cannot go. */
internal fun completing(rest: String, style: SpanStyle) = VisualTransformation { typed ->
    val length = typed.length
    TransformedText(
        AnnotatedString.Builder(typed).apply {
            pushStyle(style)
            append(rest)
            pop()
        }.toAnnotatedString(),
        object : OffsetMapping {
            override fun originalToTransformed(offset: Int) = offset
            override fun transformedToOriginal(offset: Int) = minOf(offset, length)
        },
    )
}
