// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.shell

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.tarn.android.assistant.Assistant
import dev.tarn.android.assistant.beside
import dev.tarn.android.cards.Cards
import dev.tarn.android.cards.standsIn
import dev.tarn.android.phone.Asked
import dev.tarn.android.phone.Growers
import dev.tarn.android.phone.HeldLink
import dev.tarn.android.phone.LocalAsked
import dev.tarn.android.phone.PageSheet
import dev.tarn.android.phone.Phone
import dev.tarn.android.phone.Slide
import dev.tarn.android.phone.part
import dev.tarn.android.phone.phone
import dev.tarn.android.tablet.Tablet
import dev.tarn.android.tablet.tablet
import dev.tarn.android.phone.presence
import dev.tarn.android.screens.Easels
import dev.tarn.android.screens.Reader
import dev.tarn.android.screens.Setup
import dev.tarn.android.screens.Shelf
import dev.tarn.android.screens.Source
import dev.tarn.android.settings.LocalFiles
import dev.tarn.android.settings.Settings
import dev.tarn.android.settings.rememberFiles
import dev.tarn.android.tablet.Split
import kotlinx.coroutines.delay
import org.json.JSONObject

internal const val PAGE = "page"
internal const val SITE = "site"
internal const val TABS = "tabs"
internal const val MENU = "menu"
internal const val FIND = "find"
internal const val QR = "qr"
internal const val AREA = "area"
internal const val MEASURE = "measure"
internal const val TRAIL = "pageHistory"
internal const val LINK = "quickLink"
internal const val SHORTCUTS = "shortcuts"
internal const val SETTINGS = "settings"
private const val READER = "reader"
private const val EASELS = "easels"
private const val SOURCE = "source"
private const val SETUP = "setup"

/** The screens that leave the page in view, and so awake. */
private val OVER_PAGE = setOf(PAGE, SITE, MENU, FIND, QR, AREA, MEASURE, TRAIL, LINK, SHORTCUTS)
private val PHONE = OVER_PAGE + TABS
private val LISTS = setOf("findTabs", "downloads", "history", "bookmarks", "readingList", "insertSnippet")

/** The screens whose state the core gives as a panel. */
private val PANELS = LISTS + setOf(TABS, MENU, FIND, QR, AREA, MEASURE, TRAIL, READER, EASELS, SOURCE)

/** How long the page stays awake beneath another screen, in milliseconds: until that covers it. */
private const val COVERS = 600L
private val RISES = 40.dp

/** The frame around the page in front of a split. */
internal val EDGE: Dp = 2.5.dp

/** The page of Settings the screen [id] names: its list, empty, or null where it is another screen. */
internal fun settingsPage(id: String): String? = when {
    id == SETTINGS -> ""
    id.startsWith("$SETTINGS:") -> id.removePrefix("$SETTINGS:")
    id == "spaces" || id.startsWith("space:") -> id
    else -> null
}

/** The panes of [split] that something of Tarn's own is drawn over: a note, or what [stands] in for the page in front. */
internal fun replaced(split: Split?, stands: Boolean): Set<String> = split?.panes.orEmpty().filter { it.note != null || it.front && stands }.mapTo(HashSet()) { it.tab }

/** Everything above the web views: the page with its bar and sheet, or another screen, and the cards over them. */
@Composable
fun Chrome(core: Core, pages: PageStage) {
    val theme by core.part("theme")
    val field by core.part("suggestions")
    val prompts by core.part("prompts")
    val page by core.part("page")
    val assistant by core.part("assistant")
    val growers = remember { Growers() }
    val scope = rememberCoroutineScope()
    val files = rememberFiles()
    val slide = remember(core) { Slide(scope) }
    var screen by remember { mutableStateOf(PAGE) }
    var behind by remember { mutableStateOf(PAGE) }
    if (theme.length() == 0) return
    val phone by remember(core) { derivedStateOf { phone { core.part(it).value } } }
    val tablet by remember(core) { derivedStateOf { if (core.part("tablet").value.optBoolean("shown")) tablet { core.part(it).value } else null } }
    fun front(next: String) = if (settingsPage(next) == null) next else SETTINGS
    fun show(next: String) {
        val known = next in PHONE || next in PANELS || next == SETUP || settingsPage(next) != null
        val to = if (known) next else PAGE
        val covers = to !in OVER_PAGE && screen in OVER_PAGE
        behind = if (screen == TABS && to !in PHONE) TABS else PAGE
        screen = to
        core.call("panel", "id" to to.takeIf(PANELS::contains))
        core.call("front", "screen" to front(to), "page" to (to in OVER_PAGE || covers))
    }
    LaunchedEffect(screen) {
        if (screen in OVER_PAGE) return@LaunchedEffect
        delay(COVERS)
        core.call("front", "screen" to front(screen), "page" to false)
    }
    DisposableEffect(core) {
        core.effects = { effect ->
            when (effect.getString("do")) {
                "show" -> show(effect.getString("screen"))
                "ask" -> growers.open.asked = Asked(effect.getJSONObject("question"), growers.menu, effect.getJSONObject("call"))
                else -> files.pick(effect.getJSONObject("pick")) { path, name -> core.call(effect.getJSONObject("call").put("path", path).put("name", name)) }
            }
        }
        core.closeScreen = { show(behind) }
        onDispose { }
    }
    val sheet = prompts.optJSONObject("sheet")
    val whole = screen !in PHONE && !field.optBoolean("open")
    val risen = presence(whole, phone.look.still)
    val hidden by remember { derivedStateOf { risen.value >= 1f } }
    val beside = beside()
    val asking = presence(assistant.optBoolean("open") && sheet == null && screen in OVER_PAGE && !field.optBoolean("open"), phone.look.still)
    val card = prompts.optJSONObject("card")
    val covered = !page.isNull("held") || screen == SITE || card?.standsIn() == false
    val beneath = if (covered) Modifier.clearAndSetSemantics {} else Modifier
    val open = growers.open
    val menu = field.optBoolean("open") || screen == MENU || !page.isNull("held") || open.held != null || open.form != null || open.asked != null
    val busy = covered || asking.visible && !beside || field.optBoolean("open") || open.held != null || open.form != null || open.asked != null || screen != PAGE && screen != FIND
    ReturnsReader(core, pages, if (covered) 2 else if (busy) 1 else 0)
    SideEffect {
        val split = tablet?.split ?: phone.split
        val stands = card?.standsIn() == true || phone.document != null
        pages.hide(if (sheet == null) busy else covered)
        pages.pages.hide(sheet != null || split == null && stands)
        pages.replaced = replaced(split, stands)
    }
    CompositionLocalProvider(LocalFiles provides files, LocalAsked provides (card?.standsIn() == false)) { Box(Modifier.fillMaxSize()) {
        Box(Modifier.fillMaxSize().then(beneath)) {
            if (sheet != null) PageSheet(core, pages, phone.look, sheet)
            else {
                if (!whole || !hidden) Box(if (asking.visible && !beside) Modifier.clearAndSetSemantics {} else Modifier) {
                    val over = if (whole) PAGE else screen
                    tablet?.takeIf { over != TABS }?.let { Tablet(core, pages, it, growers, over, ::show) } ?: Phone(core, pages, phone, growers, slide, over, risen.visible || asking.visible, ::show)
                }
                if (asking.visible) Assistant(core, pages, phone.look, asking, growers.menu, beside, ::show)
                if (risen.visible) {
                    var shown by remember { mutableStateOf(screen) }
                    if (whole) shown = screen
                    Box(
                        Modifier.fillMaxSize().graphicsLayer {
                            alpha = part(risen.value, 0f, 0.7f)
                            if (!phone.look.still) translationY = (1f - risen.value) * RISES.toPx()
                        },
                    ) { Whole(core, shown, ::show) { show(behind) } }
                }
            }
        }
        HeldLink(core, pages, phone.look)
        val room = with(LocalDensity.current) { if (whole) PaddingValues() else PaddingValues(start = pages.beside.toDp(), top = pages.above.toDp(), bottom = pages.covered.toDp()) }
        val front = (tablet?.split ?: phone.split)?.front?.takeUnless { whole }
        val pane = with(LocalDensity.current) { front?.let { pages.page(it.place).deflate(EDGE.toPx()) }?.run { PaddingValues.Absolute(left.toDp(), top.toDp(), (pages.width - right).toDp(), (pages.height - bottom).toDp()) } }
        Cards(core, room, pane ?: room, if (pane == null) 0.dp else pages.frame.corner.dp - EDGE, ::show, if (screen == SITE) ({ show(PAGE) }) else null, screen == PAGE && !field.optBoolean("open") && !asking.visible, menu) { slide.by.takeIf { slide.held == null } }
    } }
}

/** A screen that fills the window. */
@Composable
private fun Whole(core: Core, screen: String, show: (String) -> Unit, close: () -> Unit) {
    val page = settingsPage(screen)
    val state by core.part("panel")
    var panel by remember { mutableStateOf<JSONObject?>(null) }
    if (state.optString("id") == screen) panel = state
    val shown = panel?.takeIf { it.optString("id") == screen }
    when {
        page != null -> Settings(core, page.ifEmpty { null }, close)
        screen == SETUP -> Setup(core)
        shown == null -> Unit
        screen == READER -> Reader(core, shown, close)
        screen == SOURCE -> Source(core, shown, close)
        screen == EASELS -> Easels(core, shown, show, close)
        else -> Shelf(core, shown, show, close)
    }
}
