// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.tarn.android.glass.rounded
import dev.tarn.android.shell.Core
import dev.tarn.android.shell.PageStage
import org.json.JSONObject

private val FINGER = 14.dp
private val WIDE = 290.dp
private const val REST = 90

/** What can be done with a link or picture held in a page, growing from the finger, below the link's true address. */
@Composable
internal fun HeldLink(core: Core, stage: PageStage, look: Look) {
    val page by core.part("page")
    val held = page.optJSONObject("held")
    val presence = presence(held != null, look.still)
    var last by remember { mutableStateOf<JSONObject?>(null) }
    if (held != null) last = held
    val shown = last?.takeIf { presence.visible } ?: return
    val near = with(LocalDensity.current) { FINGER.toPx() }
    val from = remember(shown.getDouble("x"), shown.getDouble("y")) { Rect(stage.finger, near) }
    val link = shown.words("link")
    LinkMenu(stage, look, if (link == null) "Picture" else "Link", choices(shown), presence, from, FINGER, { core.call(shown.getJSONObject("close")) }, wide = WIDE, head = link?.let { { Target(it, shown.getString("host"), look) } }) {
        core.call(JSONObject(it))
    }
}

private fun choices(of: JSONObject): List<Held> = of.optJSONArray("acts").objects().map {
    val within = if (it.has("acts")) choices(it) else emptyList()
    Held(it.getString("label"), it.optBoolean("enabled", true), it.optJSONObject("call")?.toString().orEmpty(), it.optBoolean("on"), items = within)
}

/** Where the link leads, its [host] first and whole, in the colours of the address. */
@Composable
private fun Target(link: String, host: String, look: Look) = BasicText(
    buildAnnotatedString {
        withStyle(SpanStyle(fontWeight = FontWeight.SemiBold)) { append(link.take(host.length)) }
        val rest = link.drop(host.length)
        append(if (rest.length > REST) "${rest.take(REST)}…" else rest)
    },
    Modifier.fillMaxWidth().background(look.address, rounded(14.dp)).semantics(mergeDescendants = true) {}.padding(horizontal = 12.dp, vertical = 9.dp),
    TextStyle(look.addressText, 13.5.sp, textDirection = TextDirection.Ltr),
)
