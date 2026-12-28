// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import android.content.Context
import android.graphics.Rect
import android.os.Build
import android.view.View
import android.view.accessibility.AccessibilityManager
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect as Place
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import dev.tarn.android.shell.Core
import dev.tarn.android.shell.FIND
import dev.tarn.android.shell.FRAME
import dev.tarn.android.shell.LINK
import dev.tarn.android.shell.MENU
import dev.tarn.android.shell.PAGE
import dev.tarn.android.shell.PageStage
import dev.tarn.android.shell.QR
import dev.tarn.android.shell.SITE
import dev.tarn.android.shell.TABS
import dev.tarn.android.tablet.InPane
import kotlinx.coroutines.delay
import org.json.JSONObject

private val BELOW = 32.dp
private const val SETTLES = 600L

/** Neither autofill nor the system's text capture gets to read what the shell shows. */
internal fun View.keepPrivate() {
    importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS
    if (Build.VERSION.SDK_INT >= 30) importantForContentCapture = View.IMPORTANT_FOR_CONTENT_CAPTURE_NO_EXCLUDE_DESCENDANTS
}

/** Holds what the shell draws. Compose turns autofill on for its own view again and again; this one above it has the last word. */
internal fun chrome(context: Context) = ComposeView(context).apply { keepPrivate() }

/** What the phone shows of [core] around the page: the start page, laid under the glass in [stage], and the bar, the sheet and the link menu above. */
@Composable
internal fun Phone(core: Core, stage: PageStage, state: PhoneState, growers: Growers, slide: Slide, screen: String, beneath: Boolean, show: (String) -> Unit) {
    val look = state.look
    val below = below()
    var tall by remember { mutableIntStateOf(0) }
    val covers = with(LocalDensity.current) { covered(below, state.plus).roundToPx() + if (tall > 0) tall + 8.dp.roundToPx() else 0 }
    val latestCovers = rememberUpdatedState(covers)
    val explored = explored()
    val latest = rememberUpdatedState(state)
    val pictures = remember(core) { Pictures(core) }
    val tabs by core.part("tabs")
    val spaces by core.part("spaces")
    val deck = remember(tabs, spaces) { deck { core.part(it).value } }
    val latestTabs = rememberUpdatedState(deck.tiles + deck.tabs)
    val open = growers.open
    var from by remember { mutableStateOf(Place.Zero) }
    var grower by remember { mutableStateOf(Grower.PLUS) }
    val sheet = presence(state.sheet != null, look.still)
    val opening = opening(open, look.still)
    val overview = presence(screen == TABS, look.still)
    val panel = presence(screen == MENU && state.address != null, look.still)
    val finding = presence(screen == FIND, look.still)
    val code = presence(screen == QR, look.still)
    val tools = using(state, screen)
    val fold by animateFloatAsState(if (state.folded && !explored && state.sheet == null) 1f else 0f, motion(look.still), label = "fold")

    Follows(stage, slide)

    val typing = sheet.visible || opening.form.visible
    SideEffect {
        stage.setBackgroundColor(if (look.seeThrough) 0 else (state.ground?.takeIf { state.split == null } ?: look.page).toArgb())
        stage.beneath = state.split == null
        stage.framed(if (state.split == null) FRAME else NAMED)
        stage.front = state.split?.front?.place
        stage.covered = covers
        slide.width = stage.width.coerceAtLeast(1).toFloat()
        stage.aside = typing || overview.visible
        stage.pageSize = state.size?.let { IntSize(it.width, it.height) }
    }
    DisposableEffect(stage) {
        val layer = chrome(stage.context)
        layer.setContent {
            CompositionLocalProvider(LocalPictures provides pictures) {
                val now = latest.value
                now.start?.let {
                    Box(Modifier.fillMaxSize().graphicsLayer { translationX = slide.by }) {
                        val front = now.split?.front
                        InPane(front, stage) {
                            StartPage(core, now, it, if (front == null) with(LocalDensity.current) { latestCovers.value.toDp() } else 0.dp) { site, from -> open.held = tabMenu(core, site, from, 15.dp) }
                        }
                    }
                }
                now.document?.let { Box(Modifier.fillMaxSize().graphicsLayer { translationX = slide.by }) { Json(core, stage, it, now.split?.front, now.look, if (now.split == null) with(LocalDensity.current) { latestCovers.value.toDp() } else 0.dp) } }
                Neighbours(stage, slide, latestTabs.value, now.look)
                if (overview.visible) Veil(core, now.look, now.scene, overview)
            }
        }
        stage.start.addView(layer)
        onDispose {
            stage.start.removeView(layer)
            stage.aside = false
            stage.front = null
            stage.framed(FRAME)
        }
    }
    Changed(screen) { open.held = null }
    LaunchedEffect(screen) {
        if (screen == LINK && open.form == null) open.form = Form("Add Quick Link", "", "", growers.menu) { name, url -> core.call("saveLink", "link" to null, "name" to name, "url" to url) as? String }
    }
    Changed(state.start?.tiles?.map { listOf(it.title, it.link, it.tab) }) { open.held = null }
    LaunchedEffect(state.sheet == null) {
        if (state.sheet == null && sheet.visible) if (grower == Grower.PLUS || state.address == null) growers.plus.requestFocus() else growers.address.requestFocus()
    }
    Lift(stage, state, covers)
    val density = LocalDensity.current.density
    fun picture() {
        if (!beneath && state.address != null) stage.room(density)?.let { (width, height) -> core.call("still", "tab" to state.tab, "width" to width, "height" to height) }
    }
    SideEffect { slide.leaves = ::picture }
    val bare = screen == PAGE && !beneath && !tools.visible && !opening.visible && listOf(sheet, overview, panel, finding, code).none { it.visible }
    LaunchedEffect(state.tab, state.address?.host, state.loading, bare) {
        if (state.loading || !bare) return@LaunchedEffect
        delay(SETTLES)
        picture()
    }
    CompositionLocalProvider(LocalPictures provides pictures) {
        val covered = sheet.visible || opening.visible || code.visible
        val aside: @Composable (Boolean, @Composable () -> Unit) -> Unit = { hides, content -> Box(Modifier.fillMaxSize().then(if (hides) Modifier.clearAndSetSemantics {} else Modifier)) { content() } }
        Box(Modifier.fillMaxSize().then(if (covered || overview.visible || panel.visible || finding.visible || tools.visible) Modifier.clearAndSetSemantics {} else Modifier)) {
            state.split?.let { Named(core, stage, look, it, slide, { tab, at -> latestTabs.value.firstOrNull { it.id == tab }?.site?.let { site -> open.held = tabMenu(core, site, at, 15.dp) } }) { show(SITE) } }
            val edge = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
            val lent = grower.takeIf { sheet.visible && !look.still }
            val hidden = { maxOf(sheet.value, overview.value, maxOf(panel.value, finding.value, code.value), tools.value).coerceIn(0f, 1f) }
            Above(stage, state, core, below, edge, { fold }, hidden, slide) { tall = it }
            Bar(stage, state, core, { next -> picture().also { show(next) } }, below, edge, { fold }, hidden, lent, growers, slide) { by, at ->
                grower = by
                from = at
            }
        }
        if (overview.visible) aside(covered) {
            Overview(core, stage, state, deck, overview, screen != TABS, below, Around({ show(if (it == BACK) PAGE else it) }, { open.held = it }) {
                grower = Grower.PLUS
                from = it
            })
        }
        Tools(core, stage, state, tools, below, growers.step, show)
        if (panel.visible) aside(covered) { Shown(core, "menu") { shown -> Panel(core, stage, state, shown, core.part("page").value, panel, growers.menu, { show(PAGE) }, show, held = { growers.step = it }) } }
        if (finding.visible) aside(covered) { Shown(core, FIND) { Find(core, stage, state, it, finding, growers.menu, { show(SITE) }) { show(PAGE) } } }
        if (code.visible) Shown(core, QR) { Code(stage, state, it, code, growers.menu) { show(PAGE) } }
        if (sheet.visible) {
            var shown by remember { mutableStateOf(state.sheet) }
            state.sheet?.let { shown = it }
            shown?.let { Sheet(stage, state, it, core, sheet, from, grower == Grower.PLUS) }
        }
        Opened(core, stage, state, open, opening, near = false) { if (screen == LINK) show(PAGE) }
    }
}

@Composable
internal fun below(): Dp = maxOf(BELOW, WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding() + 8.dp)

/** The core's state of the panel [id], also while it closes. */
@Composable
internal fun Shown(core: Core, id: String, content: @Composable (JSONObject) -> Unit) {
    val panel by core.part("panel")
    var last by remember { mutableStateOf<JSONObject?>(null) }
    if (panel.optString("id") == id) last = panel
    last?.let { content(it) }
}

/** At the end of a page the page moves up, so its last lines and a fixed footer clear the bar. */
@Composable
internal fun Lift(stage: PageStage, state: PhoneState, covers: Int) {
    val lifted = state.address != null && stage.overlaps && state.atEnd && !state.folded
    val lift = animateFloatAsState(if (lifted) covers.toFloat() else 0f, motion(state.look.still), label = "lift")
    LaunchedEffect(stage) { snapshotFlow { lift.value }.collect(stage.pages::lift) }
    DisposableEffect(stage) { onDispose { stage.pages.lift(0f) } }
}

/** The part that would come to lie beneath the system's bar at the top goes. */
private fun View.lift(by: Float) {
    translationY = -by
    clipBounds = if (by == 0f) null else Rect(0, paddingTop + by.toInt(), width, height)
}

@Composable
private fun explored(): Boolean {
    val context = LocalContext.current
    val manager = remember { context.getSystemService(AccessibilityManager::class.java) }
    var on by remember { mutableStateOf(manager.isTouchExplorationEnabled) }
    DisposableEffect(manager) {
        val listener = AccessibilityManager.TouchExplorationStateChangeListener { on = it }
        manager.addTouchExplorationStateChangeListener(listener)
        onDispose { manager.removeTouchExplorationStateChangeListener(listener) }
    }
    return on
}
