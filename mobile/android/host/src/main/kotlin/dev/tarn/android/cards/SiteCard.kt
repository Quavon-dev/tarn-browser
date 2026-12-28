// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.cards

import android.graphics.BitmapFactory
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.unit.dp
import dev.tarn.android.screens.Asking
import dev.tarn.android.screens.Doing
import dev.tarn.android.shell.Core
import org.json.JSONObject
import kotlin.math.roundToInt

@Composable
internal fun SiteCard(core: Core, room: PaddingValues, open: (String) -> Unit, close: () -> Unit) {
    val theme by core.part("theme")
    val page by core.part("page")
    val site = page.optJSONObject("site") ?: return
    if (theme.length() == 0) return
    val look = remember(theme) { Look(theme) }
    val doing = remember(core) { Doing(core, open) }
    val about = site.getString("about")
    if (!LocalLeaving.current) Box(Modifier.fillMaxSize().semantics { contentDescription = "Close" }.beside(close))
    val beside = room.calculateStartPadding(LocalLayoutDirection.current) > 0.dp
    Place(room, if (beside) Alignment.TopStart else if (room.calculateTopPadding() > 0.dp) Alignment.TopCenter else Alignment.BottomCenter) {
        Surface(core, site.getString("host"), look, look.panel("site"), site.getString("host")) {
            Heading(core, page, site, look)
            if (page.words("trusted") != null) Trusted(core, site, look)
            Level(core, site, look)
            Column {
                Switch("shield-check", "Block ads and trackers", site.getBoolean("blocking"), look) { core.call("siteBlocking", "about" to about, "on" to it) }
                Popups(core, site, look)
                Switch("moon", "Dark mode", page.getBoolean("dark"), look) { core.call("siteDark", "about" to about, "on" to it) }
                if (!page.isNull("muted")) Switch("volume-x", "Mute", page.getBoolean("muted"), look) { core.call("siteMute", "about" to about) }
                Zoom(core, page.getDouble("zoom"), look)
            }
            for (permission in site.list("permissions")) Permission(core, permission, look)
            Column {
                for ((name, glyph) in listOf("settings" to "gear", "clear" to "trash", "privacy" to "eye-off")) site.optJSONObject(name)?.let { act ->
                    Box(Modifier.pressable(look, 14.dp) { doing.run(act) }) {
                        Line {
                            Glyph(glyph, 22.dp, look.muted)
                            Words(act.getString("label"), 16.5f, look.text, Modifier.weight(1f))
                            if (act.has("opens")) Glyph("chevron-right", 20.dp, look.muted)
                        }
                    }
                }
            }
        }
    }
    Asking(core, doing)
}

@Composable
private fun Heading(core: Core, page: JSONObject, site: JSONObject, look: Look) {
    val connection = site.optJSONObject("connection")
    val tint = look.tint(connection?.words("tone"))
    Row(Modifier.fillMaxWidth().semantics(mergeDescendants = true) { heading() }, Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
        val name = page.words("icon")
        val icon = remember(name) { name?.let(core::image)?.let { BitmapFactory.decodeByteArray(it, 0, it.size) }?.asImageBitmap() }
        if (icon != null) Image(icon, null, Modifier.size(44.dp).clip(RoundedCornerShape(12.dp))) else Tile("globe", look.muted, look, 44.dp)
        Column(Modifier.weight(1f), Arrangement.spacedBy(2.dp)) {
            Words(site.getString("host"), 19f, look.text, weight = FontWeight.SemiBold, direction = TextDirection.Ltr)
            if (connection != null) Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                Glyph(if (connection.words("tone") == "warning") "triangle-alert" else "lock", 15.dp, tint)
                Words(connection.getString("text"), 15f, tint, weight = FontWeight.Medium)
            }
        }
    }
    if (page.words("trusted") == null) connection?.words("note")?.let { Words(it, 15f, look.muted) }
}

@Composable
private fun Trusted(core: Core, site: JSONObject, look: Look) =
    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        Glyph("key-round", 20.dp, look.warning)
        Words(site.optJSONObject("connection")?.words("note").orEmpty(), 15f, look.warning, Modifier.weight(1f))
        Pill("Remove", look, Modifier.semantics { contentDescription = "Remove the certificate" }) { core.call("forgetCertificate", "about" to site.getString("about")) }
    }

@Composable
private fun Level(core: Core, site: JSONObject, look: Look) = Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
    val choices = site.list("choices").map { choice -> Choice(choice.getString("label"), choice.getBoolean("chosen")) { answer(core, choice.getJSONObject("call")) } }
    Segments(choices, look)
    Words(site.getString("line"), 15f, look.muted)
}

@Composable
private fun Popups(core: Core, site: JSONObject, look: Look) = Column {
    Line {
        Glyph("app-window", 22.dp, look.muted)
        Words("Pop-ups", 16.5f, look.text, Modifier.weight(1f))
    }
    val rules = site.getJSONArray("popupRules").let { rules -> List(rules.length(), rules::getString) }
    Segments(rules.map { rule -> Choice(rule, rule == site.words("popups")) { core.call("sitePopups", "about" to site.getString("about"), "rule" to rule) } }, look)
}

@Composable
private fun Switch(glyph: String, label: String, on: Boolean, look: Look, turn: (Boolean) -> Unit) = Box(Modifier.toggleable(on, role = Role.Switch, onValueChange = turn)) {
    Line {
        Glyph(glyph, 22.dp, look.muted)
        Words(label, 16.5f, look.text, Modifier.weight(1f))
        Knob(on, look)
    }
}

@Composable
private fun Zoom(core: Core, zoom: Double, look: Look) = Line {
    val shown = "${(zoom * 100).roundToInt()}%"
    Glyph("zoom-in", 22.dp, look.muted)
    Words("Zoom", 16.5f, look.text, Modifier.weight(1f))
    Box(Modifier.size(TOUCH).semantics { contentDescription = "Zoom Out" }.pressable(look, TOUCH / 2) { core.call("zoom", "step" to -STEP) }, Alignment.Center) { Glyph("minus", 20.dp, look.text) }
    Box(Modifier.heightIn(min = TOUCH).semantics { stateDescription = shown }.pressable(look, 14.dp) { core.call("zoom", "step" to 0) }, Alignment.Center) { Words(shown, 16.5f, look.text, align = TextAlign.Center) }
    Box(Modifier.size(TOUCH).semantics { contentDescription = "Zoom In" }.pressable(look, TOUCH / 2) { core.call("zoom", "step" to STEP) }, Alignment.Center) { Glyph("plus", 20.dp, look.text) }
}

@Composable
private fun Permission(core: Core, permission: JSONObject, look: Look) = Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
    Line {
        Column(Modifier.weight(1f)) {
            Words(permission.getString("label"), 16.5f, look.text)
            Words(permission.getString("origin"), 13.5f, look.muted, direction = TextDirection.Ltr)
        }
        permission.optJSONObject("remove")?.let { remove ->
            Box(Modifier.size(TOUCH).semantics { contentDescription = permission.getString("removes") }.pressable(look, TOUCH / 2) { answer(core, remove) }, Alignment.Center) { Glyph("trash", 20.dp, look.muted) }
        }
    }
    Segments(permission.list("options").map { option -> Choice(option.getString("label"), option.getBoolean("chosen")) { answer(core, option.getJSONObject("call")) } }, look)
}

private const val STEP = 0.1
