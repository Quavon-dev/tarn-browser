// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.cards

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import dev.tarn.android.shell.Core

@Composable
fun PrivateMark(core: Core, modifier: Modifier = Modifier) {
    val theme by core.part("theme")
    val page by core.part("page")
    val mode = page.optJSONObject("mode") ?: return
    if (theme.length() == 0) return
    val look = remember(theme) { Look(theme) }
    val shape = RoundedCornerShape(16.dp)
    Row(
        modifier.background(look.chip, shape).border(0.5.dp, look.hairline, shape).padding(horizontal = 12.dp, vertical = 6.dp).semantics(mergeDescendants = true) { contentDescription = mode.getString("note") },
        Arrangement.spacedBy(6.dp),
        Alignment.CenterVertically,
    ) {
        Glyph(mode.getString("glyph"), 16.dp, look.warning)
        Words(mode.getString("name"), 14f, look.text, weight = FontWeight.Medium)
    }
}
