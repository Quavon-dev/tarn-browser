// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import dev.tarn.android.glass.Glass
import dev.tarn.android.shell.Core
import dev.tarn.android.shell.PageStage
import org.json.JSONObject

/** The pages before and after the open one in its tab, growing out of the button at [from]. */
@Composable
internal fun Trail(core: Core, stage: PageStage, look: Look, panel: JSONObject, presence: Presence, from: Rect, near: Boolean, close: () -> Unit) {
    val glass = remember(look.card, look.light) { Glass.card(look.card, look.light) }
    val sections = panel.optJSONArray("sections").objects()
    val rows = sections.sumOf { it.optJSONArray("rows").objects().size }
    val density = LocalDensity.current
    var tall by remember { mutableStateOf((54 + 38 * sections.size + 56 * rows.coerceAtLeast(1)).dp) }
    Grown(stage, glass, panel.getString("title"), from, 24.dp, 32.dp, presence, look.still, close, floating(minOf(tall, 520.dp), from.takeIf { near })) {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).onSizeChanged { tall = with(density) { it.height.toDp() / maxOf(1f, fontScale) } }.padding(horizontal = 12.dp, vertical = 16.dp)) {
            Label(panel.getString("title"), 17f, look.text, Modifier.padding(horizontal = 8.dp).padding(bottom = 6.dp).semantics { heading() }, FontWeight.SemiBold)
            panel.words("empty")?.takeIf(String::isNotEmpty)?.let { Label(it, 15f, look.text, Modifier.padding(8.dp).semantics { liveRegion = LiveRegionMode.Polite }, lines = 3) }
            for (section in sections) {
                Label(section.getString("title"), 13.5f, look.muted, Modifier.padding(start = 8.dp, top = 10.dp, bottom = 2.dp).semantics { heading() }, FontWeight.SemiBold)
                for (row in section.optJSONArray("rows").objects()) {
                    val site = Site(row.getString("label"), row.getString("detail"), row.words("icon"), null, row.getJSONObject("call"))
                    Row(
                        Modifier.fillMaxWidth().heightIn(min = 56.dp).control(look, 14.dp, null) {
                            close()
                            core.call(site.command)
                        }.padding(horizontal = 8.dp, vertical = 6.dp),
                        Arrangement.spacedBy(13.dp),
                        Alignment.CenterVertically,
                    ) {
                        SiteIcon(site, 32.dp, 9.dp, look)
                        Column(Modifier.weight(1f)) {
                            Label(site.title, 15.5f, look.text)
                            if (site.detail.isNotEmpty() && site.detail != site.title) Label(site.detail, 13f, look.muted)
                        }
                    }
                }
            }
        }
    }
}
