// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.gestures.snapping.SnapPosition
import androidx.compose.foundation.gestures.snapping.rememberSnapFlingBehavior
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.rememberScrollState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.GraphicsLayerScope
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.onLongClick
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.min
import androidx.compose.ui.zIndex
import dev.tarn.android.cards.Glyph
import dev.tarn.android.glass.Glass
import dev.tarn.android.glass.glass
import dev.tarn.android.glass.rounded
import dev.tarn.android.shell.Core
import dev.tarn.android.shell.PageStage
import dev.tarn.android.shell.StartsReader
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlinx.coroutines.launch

private val GAP = 16.dp
private val BESIDE = 56.dp
private val SIDE = 18.dp
private val CARD = 26.dp
private val FOOT = 48.dp
private val ABOVE = 260.dp

/** The height in dp under which the spaces and the favourites share a row. */
private const val LOW = 480
private const val TALL = 1.9f
private const val SMALLER = 0.06f
private const val CLOSES = 0.22f
private val FLUNG = 900.dp

private fun Modifier.arrives(presence: Presence, look: Look) = graphicsLayer {
    compositingStrategy = CompositingStrategy.ModulateAlpha
    if (!look.still) alpha = part(presence.value, 0.3f, 0.9f)
}

/** Reaches [above] the top of its place, so a card swiped away passes beneath what is there. */
private fun Modifier.reaches(above: Dp) = layout { inner, limits ->
    val more = above.roundToPx()
    val placed = inner.measure(limits.copy(minHeight = limits.minHeight + more, maxHeight = limits.maxHeight + more))
    layout(placed.width, placed.height - more) { placed.place(0, -more) }
}

/** Reaches [below] the bottom of its place, so what scrolls runs on beneath the buttons there. */
private fun Modifier.runsOn(below: Dp) = layout { inner, limits ->
    val placed = inner.measure(limits.copy(minHeight = 0, maxHeight = limits.maxHeight + below.roundToPx()))
    layout(placed.width, limits.maxHeight) { placed.place(0, 0) }
}

/** What scrolls to the upper edge fades out there. */
private fun Modifier.fadesIn() = graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }.drawWithContent {
    drawContent()
    drawRect(Brush.verticalGradient(listOf(Color.Transparent, Color.Black), endY = 14.dp.toPx()), size = size.copy(height = 14.dp.toPx()), blendMode = BlendMode.DstIn)
}

/** What the overview asks of the screen around it. */
internal class Around(val open: (String) -> Unit, val ask: (Menu) -> Unit, val grows: (Rect) -> Unit)

/** Where the overview's things are on the screen, by their key. */
internal class Places : HashMap<String, Rect>() {
    fun tile(id: String) = "$TILE$id"
}

/**
 * The tabs of a space as a row of cards, its favourites and the other spaces above. The page
 * shrinks into its card with [presence] and grows out of the chosen one.
 */
@Composable
internal fun Overview(core: Core, stage: PageStage, state: PhoneState, deck: Deck, presence: Presence, leaving: Boolean, below: Dp, around: Around) {
    val look = state.look
    val glass = remember(look.bar, look.light) { Glass.bar(look.bar, look.light) }
    val places = remember { Places() }
    val lift = remember { Lift() }
    val cards = remember(deck) { deck.cards() }
    val shown = lift.held?.let { moved(cards, it.tab, it.spot) } ?: cards
    fun active() = cards.indexOfFirst { card -> card.tabs.any { it.id == deck.active } }.coerceAtLeast(0)
    val list = rememberLazyListState(active())
    val grid = rememberLazyGridState(active())
    val mirrored = LocalLayoutDirection.current == LayoutDirection.Rtl
    val edge = with(LocalDensity.current) { BESIDE.toPx() }
    val side = with(LocalDensity.current) { SIDE.toPx() }
    val lane = remember(deck.view, mirrored, edge) {
        if (deck.view == Arranged.CARDS) Across(list, { list.layoutInfo.viewportSize.width }, edge, mirrored) else Down(grid, { grid.layoutInfo.maxSpan }, edge, side, mirrored)
    }
    val turn = rememberTurn(core, deck.spaces, look)
    var chosen by remember { mutableStateOf(deck.active) }
    var searching by remember { mutableStateOf<Rect?>(null) }
    val finding = presence(searching != null, look.still)
    val space = deck.spaces.firstOrNull { it.shown }?.ix
    var before by remember { mutableStateOf(space) }
    LaunchedEffect(space) {
        if (before == space) return@LaunchedEffect
        before = space
        lane.show(active(), true)
    }
    val ids = deck.tabs.map { it.id }
    var known by remember { mutableStateOf(ids) }
    LaunchedEffect(ids) {
        val new = if (before == space) (ids - known.toSet()).singleOrNull() else null
        known = ids
        val at = cards.indexOfFirst { card -> card.tabs.any { it.id == new } }
        if (at >= 0 && lift.held == null) lane.show(at, look.still)
    }
    fun open(tab: Tab) {
        chosen = tab.id
        core.call(tab.site.command)
    }
    fun menu(tab: Tab, from: Rect) = tabMenu(core, tab.site, from, CARD)?.let(around.ask)
    StartsReader(core)
    BackHandler(!leaving && !LocalAsked.current) { around.open(BACK) }
    val moving by remember { derivedStateOf { presence.value < 0.999f } }
    val safe = WindowInsets.systemBars.union(WindowInsets.displayCutout)
    Box(
        Modifier
            .fillMaxSize()
            .semantics { paneTitle = "Tabs" }
            .then(if (finding.visible) Modifier.clearAndSetSemantics {} else Modifier)
            .graphicsLayer { if (look.still) alpha = presence.value }
            .lifts(lift, deck, cards, places, lane, look.still, mirrored, core) { card, from -> if (card.stack) clusterMenu(core, card.cluster!!, from).let(around.ask) else menu(card.tab, from) },
    ) {
        Column(Modifier.fillMaxSize().windowInsetsPadding(safe.only(WindowInsetsSides.Horizontal + WindowInsetsSides.Top)).padding(top = 3.dp, bottom = below + TOUCH)) {
            val top = Modifier.arrives(presence, look)
            val favourites = deck.tiles.isNotEmpty() || lift.shows
            if (LocalConfiguration.current.screenHeightDp < LOW) Row {
                Spaces(core, stage, deck, look, glass, around, top.weight(1f))
                if (favourites) Box(top.weight(1f)) { Favourites(stage, deck, lift, places, look, glass, ::open, ::menu, core) }
            } else {
                Spaces(core, stage, deck, look, glass, around, top)
                val row by animateDpAsState(if (favourites) 62.dp else 0.dp, if (look.still) tween(0) else tween(180), label = "favourites")
                if (row > 0.dp) Box(top.height(row), Alignment.BottomStart) { Favourites(stage, deck, lift, places, look, glass, ::open, ::menu, core) }
            }
            BoxWithConstraints(Modifier.weight(1f).fillMaxWidth().zIndex(-1f).turns(turn, deck.view != Arranged.CARDS)) {
                Leads(turn, look)
                if (cards.isEmpty()) Label("No Open Tabs", 15f, look.text, Modifier.align(Alignment.Center).turned(turn), FontWeight.Medium)
                if (deck.view != Arranged.CARDS) return@BoxWithConstraints Rows(shown, grid, lane as Down, deck.view == Arranged.LIST, Dealing(core, deck, ::open, ::menu, around), look, lift, places, moving, presence, chosen, below + TOUCH, Modifier.turned(turn))
                val title = maxOf(46.dp, with(LocalDensity.current) { 30.dp * fontScale })
                val high = (maxHeight - title - FOOT).coerceAtLeast(80.dp)
                val wide = min(maxWidth - BESIDE * 2, if (maxWidth > maxHeight * 1.2f) high * 1.5f else high * 0.56f)
                val size = CardSize(wide, min(high, wide * TALL), title)
                LazyRow(
                    Modifier.fillMaxSize().reaches(ABOVE).turned(turn),
                    list,
                    PaddingValues((maxWidth - wide) / 2, ABOVE, (maxWidth - wide) / 2, 0.dp),
                    horizontalArrangement = Arrangement.spacedBy(GAP),
                    flingBehavior = rememberSnapFlingBehavior(list, SnapPosition.Center),
                    userScrollEnabled = lift.held == null,
                ) {
                    items(shown, { it.key }) { card ->
                        val dealing = Dealing(core, deck, ::open, ::menu, around)
                        val glide = if (look.still) Modifier else Modifier.animateItem(null, fadeOutSpec = null)
                        val hero = moving && !look.still && card.tabs.any { it.id == chosen } && !card.stack
                        CardView(card, size, dealing, look, list, lift, places, glide.graphicsLayer {
                            if (!look.still) alpha = if (hero) 0f else part(presence.value, 0.2f, 0.9f)
                        })
                    }
                }
            }
        }
        Foot(core, stage, state, deck, glass, below, around, Modifier.arrives(presence, look)) { searching = it }
        if (moving && !look.still && deck.view != Arranged.LIST) {
            val tab = cards.firstOrNull { card -> !card.stack && card.tab.id == chosen }?.tab
            if (tab != null) Hero(stage, tab, { places[tab.id] }, if (deck.view == Arranged.CARDS) CARD else TILE_CARD, presence, look)
        }
        Held(lift, places, look)
    }
    if (finding.visible) {
        var from by remember { mutableStateOf(Rect.Zero) }
        searching?.let { from = it }
        TabList(core, stage, state, deck, finding, from, { searching = null }, { chosen = null; core.call(it.site.command) }, around)
    }
}

internal const val BACK = "back"

/** The tabs in rows below each other: two or more pages beside each other, or as [lines]. */
@Composable
private fun Rows(
    cards: List<Card>,
    grid: LazyGridState,
    lane: Down,
    lines: Boolean,
    dealing: Dealing,
    look: Look,
    lift: Lift,
    places: Places,
    moving: Boolean,
    presence: Presence,
    chosen: String?,
    foot: Dp,
    modifier: Modifier,
) = LazyVerticalGrid(
    if (lines) GridCells.Fixed(1) else GridCells.Adaptive(150.dp),
    modifier.fillMaxSize().runsOn(foot).fadesIn().onGloballyPositioned { lane.bounds = it.boundsInRoot() },
    grid,
    PaddingValues(start = SIDE, end = SIDE, top = if (lines) 14.dp else 6.dp, bottom = foot + 24.dp),
    verticalArrangement = Arrangement.spacedBy(if (lines) 8.dp else 12.dp),
    horizontalArrangement = Arrangement.spacedBy(14.dp),
    userScrollEnabled = lift.held == null,
) {
    items(cards, { it.key }) { card ->
        val glide = if (look.still) Modifier else Modifier.animateItem(null, fadeOutSpec = null)
        val hero = moving && !lines && !look.still && card.tabs.any { it.id == chosen } && !card.stack
        Small(card, lines, !card.stack && lift.shows && lift.held?.tab?.id == card.tab.id, dealing, look, places, glide.graphicsLayer {
            compositingStrategy = CompositingStrategy.ModulateAlpha
            if (!look.still) alpha = if (hero) 0f else part(presence.value, 0.2f, 0.9f)
        })
    }
}

private class CardSize(val wide: Dp, val high: Dp, val title: Dp)

/** The page on its way between the whole screen and its card. */
@Composable
private fun Hero(stage: PageStage, tab: Tab, rest: () -> Rect?, corner: Dp, presence: Presence, look: Look) {
    Box(
        Modifier
            .layout { inner, limits ->
                val pages = stage.pages
                val whole = Rect(pages.paddingLeft.toFloat(), pages.paddingTop.toFloat(), (limits.maxWidth - pages.paddingRight).toFloat(), limits.maxHeight.toFloat())
                val now = between(whole, rest() ?: whole, presence.value)
                val placed = inner.measure(Constraints.fixed(now.width.roundToInt(), now.height.roundToInt()))
                layout(limits.maxWidth, limits.maxHeight) { placed.place(now.left.roundToInt(), now.top.roundToInt()) }
            }
            .graphicsLayer {
                alpha = part(presence.value, 0f, 0.18f)
                shape = rounded(corner * presence.value.coerceIn(0f, 1f))
                shadowElevation = 14.dp.toPx() * presence.value.coerceIn(0f, 1f)
                clip = true
            },
    ) { Picture(tab, look, Modifier.fillMaxSize()) }
}

/** What a tab last looked like, or its site's icon. */
@Composable
internal fun Picture(tab: Tab, look: Look, modifier: Modifier) {
    val now = LocalPictures.current.named(tab.still)
    var last by remember(tab.id) { mutableStateOf(now) }
    if (now != null) last = now
    val still = last.takeIf { tab.still != null }
    Box(modifier.background(look.page.copy(alpha = 1f)), Alignment.Center) {
        if (still != null) Image(still, null, Modifier.fillMaxSize(), Alignment.TopCenter, ContentScale.Crop) else SiteIcon(tab.site, 56.dp, 14.dp, look)
    }
}

@Composable
private fun CardView(
    card: Card,
    size: CardSize,
    dealing: Dealing,
    look: Look,
    list: LazyListState,
    lift: Lift,
    places: Places,
    modifier: Modifier,
) {
    val tab = card.tab
    val space = with(LocalDensity.current) { GAP.toPx() }
    fun away(): Float {
        val info = list.layoutInfo
        val item = info.visibleItemsInfo.firstOrNull { it.key == card.key } ?: return 1f
        return (item.offset + item.size / 2f - (info.viewportStartOffset + info.viewportEndOffset) / 2f) / (item.size + space)
    }
    val front by remember(card.key) { derivedStateOf { abs(away()) < 0.5f } }
    val near = Modifier.graphicsLayer { alpha = 1f - part(abs(away()), 0.1f, 0.5f) }
    val swipe = remember(card.key) { Animatable(0f) }
    val scope = rememberCoroutineScope()
    val high = with(LocalDensity.current) { size.high.toPx() }
    // Its shadow lies outside the card: a layer of its own for the alpha would cut it off.
    fun GraphicsLayerScope.swiped(fades: Float) {
        translationY = swipe.value
        alpha = 1f - minOf(-swipe.value / high * fades, fades, 1f)
        compositingStrategy = CompositingStrategy.ModulateAlpha
    }
    val flung = with(LocalDensity.current) { FLUNG.toPx() }
    fun close() = dealing.close(card)
    fun place() = places[card.key] ?: Rect.Zero
    fun group(from: Rect) = card.cluster?.let { dealing.around.ask(clusterMenu(dealing.core, it, from)) }
    val slot = !card.stack && lift.shows && lift.held?.tab?.id == tab.id
    Column(modifier.width(size.wide), horizontalAlignment = Alignment.CenterHorizontally) {
        Row(
            Modifier.fillMaxWidth().height(size.title).then(near).then(if (slot || !front) Modifier.clearAndSetSemantics {} else Modifier).graphicsLayer { if (slot) alpha = 0f else swiped(8f) }.padding(start = 6.dp),
            Arrangement.spacedBy(8.dp),
            Alignment.CenterVertically,
        ) {
            Row(Modifier.weight(1f), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                if (card.stack) ClusterMark(card.cluster!!, 20.dp, look) else SiteIcon(tab.site, 20.dp, 5.dp, look)
                Label(if (card.stack) card.cluster!!.name else tab.title, 14.5f, look.text, Modifier.weight(1f, fill = false).clearAndSetSemantics {}, FontWeight.SemiBold)
                if (!card.stack) Signs(tab, look)
            }
            Box(Modifier.size(TOUCH).offset(x = 8.dp).then(if (front) Modifier.control(look, 24.dp, card.closes) { close() } else Modifier), Alignment.Center) {
                Icon(Icons.CLOSE, 17.dp, look.text)
            }
        }
        val shape = rounded(CARD)
        Box(Modifier.size(size.wide, size.high).onGloballyPositioned { places[card.key] = it.boundsInRoot() }) {
            DisposableEffect(card.key) { onDispose { places.remove(card.key) } }
            val scaled = Modifier.graphicsLayer {
                val scale = 1f - SMALLER * minOf(abs(away()), 1f)
                scaleX = scale
                scaleY = scale
                swiped(0.7f)
            }
            if (card.stack) for ((ix, turn) in listOf(6f, 3f).withIndex()) {
                Box(Modifier.fillMaxSize().then(scaled).graphicsLayer { rotationZ = turn }.shadow(6.dp, shape).background(look.page.copy(alpha = 1f), shape)) { card.tabs.getOrNull(2 - ix)?.let { Picture(it, look, Modifier.fillMaxSize().clip(shape)) } }
            }
            if (slot) Box(Modifier.fillMaxSize().then(scaled).then(if (lift.held?.spot is Spot.Beside) Modifier.slot(look, CARD) else Modifier.background(look.field, shape)))
            else Box(
                Modifier
                    .fillMaxSize()
                    .then(scaled)
                    .speaks(card, dealing, ::place)
                    .draggable(
                        rememberDraggableState { by -> scope.launch { swipe.snapTo(minOf(swipe.value + by, 0f)) } },
                        Orientation.Vertical,
                        onDragStopped = { speed ->
                            if (swipe.value < -high * CLOSES || speed < -flung && swipe.value < 0f) {
                                if (!look.still) swipe.animateTo(-high * 1.2f, tween(160), minOf(speed, 0f))
                                close()
                            }
                            swipe.animateTo(0f, motion(look.still))
                        },
                    )
                    .control(look, CARD, null) { dealing.press(card) }
                    .shadow(14.dp, shape),
            ) { Picture(tab, look, Modifier.fillMaxSize().clip(shape).edged(look, CARD)) }
        }
        if (card.cluster != null && !card.stack && !slot) {
            var at by remember { mutableStateOf(Rect.Zero) }
            Box(near.height(FOOT), Alignment.Center) {
                Row(
                    Modifier
                        .onGloballyPositioned { at = it.boundsInRoot() }
                        .background(look.field, rounded(15.dp))
                        .then(if (front) Modifier.control(look, 15.dp, "${if (card.cluster.folder) "Folder" else "Group"} ${card.cluster.name}, ${card.at + 1} of ${card.of}") { group(at) } else Modifier.clearAndSetSemantics {})
                        .padding(horizontal = 12.dp, vertical = 5.dp),
                    Arrangement.spacedBy(7.dp),
                    Alignment.CenterVertically,
                ) {
                    ClusterMark(card.cluster, 15.dp, look)
                    Label(card.cluster.name, 13f, look.text, Modifier.weight(1f, fill = false).clearAndSetSemantics {}, FontWeight.Medium)
                    Label("${card.at + 1} of ${card.of}", 13f, look.text, Modifier.clearAndSetSemantics {})
                }
            }
        }
    }
}

internal const val HOLD = "Menu"

internal fun does(label: String, act: () -> Any?) = CustomAccessibilityAction(label) {
    act()
    true
}

/** Small signs of a tab's state, which its description says in words. */
@Composable
internal fun Signs(tab: Tab, look: Look) {
    if (tab.unread) Box(Modifier.size(8.dp).background(look.accent, rounded(4.dp)))
    if (tab.kind == PINNED) Glyph("pin", 14.dp, look.text)
    if (tab.muted) Glyph("volume-x", 14.dp, look.text)
    if (tab.asleep) Glyph("moon", 14.dp, look.text)
}

@Composable
private fun Spaces(core: Core, stage: PageStage, deck: Deck, look: Look, glass: Glass, around: Around, modifier: Modifier) =
    Row(modifier.fillMaxWidth().heightIn(min = TOUCH).padding(end = 18.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
        Row(Modifier.weight(1f).horizontalScroll(rememberScrollState()).heightIn(min = TOUCH).padding(start = 18.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
            for (space in deck.spaces) {
                val seen = remember { BringIntoViewRequester() }
                LaunchedEffect(space.shown) { if (space.shown) seen.bringIntoView() }
                val pill = if (space.shown) Modifier.glass(stage, glass, 19.dp) else Modifier
                Row(
                    Modifier
                        .bringIntoViewRequester(seen)
                        .heightIn(min = 38.dp)
                        .then(pill)
                        .semantics {
                            selected = space.shown
                            if (space.shown) heading()
                        }
                        .control(look, 19.dp, space.spoken, { around.open(space.opens) }, "Edit") { if (space.shown) around.open(space.opens) else core.call("space", "ix" to space.ix) }
                        .padding(horizontal = 15.dp, vertical = 6.dp),
                    Arrangement.spacedBy(8.dp),
                    Alignment.CenterVertically,
                ) {
                    if (space.glyph != null) Glyph(space.glyph, 15.dp, look.text)
                    else if (space.shown) Box(Modifier.size(8.dp).background(space.tint ?: look.accent, rounded(4.dp)))
                    Label(space.name, 15f, if (space.shown) look.text else look.text.copy(alpha = 0.78f), Modifier.widthIn(max = 180.dp).clearAndSetSemantics {}, FontWeight.SemiBold)
                }
            }
        }
        deck.new?.let { new ->
            Box(Modifier.size(38.dp).glass(stage, glass, 19.dp).control(look, 19.dp, new.label) { new.opens?.let(around.open) }, Alignment.Center) { Icon(Icons.PLUS, 17.dp, look.text) }
        }
    }

@Composable
private fun Favourites(stage: PageStage, deck: Deck, lift: Lift, places: Places, look: Look, glass: Glass, open: (Tab) -> Unit, menu: (Tab, Rect) -> Unit, core: Core) {
    val held = lift.held?.takeIf { lift.shows }
    val tiles = deck.tiles.filter { it.id != held?.tab?.id }
    val at = if (held == null) -1 else (held.spot as? Spot.Favourite)?.at?.coerceAtMost(tiles.size) ?: tiles.size
    val row = rememberLazyListState()
    LaunchedEffect(at) { if (at >= 0) row.animateScrollToItem(maxOf(0, at - 3)) }
    LazyRow(Modifier.fillMaxWidth().height(TOUCH), row, PaddingValues(horizontal = 18.dp), horizontalArrangement = Arrangement.spacedBy(9.dp), verticalAlignment = Alignment.CenterVertically) {
        fun tiles(of: List<Tab>) = items(of, { it.id }) { tab ->
            val key = places.tile(tab.id)
            DisposableEffect(key) { onDispose { places.remove(key) } }
            Box(
                (if (look.still) Modifier else Modifier.animateItem())
                    .size(44.dp)
                    .onGloballyPositioned { places[key] = it.boundsInRoot() }
                    .glass(stage, glass, 22.dp)
                    .then(if (tab.id == deck.active) Modifier.border(2.dp, look.accent, rounded(22.dp)) else Modifier)
                    .semantics {
                        selected = tab.id == deck.active
                        onLongClick(HOLD) {
                            menu(tab, places[key] ?: Rect.Zero)
                            true
                        }
                    }
                    .acts(core, tab.id, deck)
                    .control(look, 22.dp, tab.spoken) { open(tab) },
                Alignment.Center,
            ) { SiteIcon(tab.site, 22.dp, 5.dp, look) }
        }
        tiles(if (at < 0) tiles else tiles.take(at))
        if (held != null) {
            item(SLOT) { Box((if (look.still) Modifier else Modifier.animateItem()).size(44.dp).onGloballyPositioned { places[SLOT] = it.boundsInRoot() }.slot(look, 22.dp, held.spot is Spot.Favourite)) }
            tiles(tiles.drop(at))
            item(PIN) {
                Row(
                    (if (look.still) Modifier else Modifier.animateItem()).height(44.dp).onGloballyPositioned { places[PIN] = it.boundsInRoot() }.slot(look, 22.dp, held.spot == Spot.Pin).padding(horizontal = 16.dp),
                    Arrangement.spacedBy(8.dp),
                    Alignment.CenterVertically,
                ) {
                    Glyph("pin", 17.dp, look.text)
                    Label(if (held.tab.kind == PINNED) "Unpin" else "Pin", 15f, look.text, weight = FontWeight.SemiBold)
                }
            }
        }
    }
    DisposableEffect(held == null) {
        onDispose {
            places.remove(SLOT)
            places.remove(PIN)
        }
    }
}

/** The place where a lifted tab lands. */
internal fun Modifier.slot(look: Look, corner: Dp, chosen: Boolean = true) =
    background(look.accent.copy(alpha = if (chosen) 0.24f else 0.1f), rounded(corner)).border(1.5.dp, look.accent.copy(alpha = if (chosen) 1f else 0.6f), rounded(corner))

@Composable
private fun BoxScope.Foot(core: Core, stage: PageStage, state: PhoneState, deck: Deck, glass: Glass, below: Dp, around: Around, modifier: Modifier, search: (Rect) -> Unit) {
    val look = state.look
    var more by remember { mutableStateOf(Rect.Zero) }
    var plus by remember { mutableStateOf(Rect.Zero) }
    val round = Modifier.size(TOUCH).glass(stage, glass, 24.dp)
    Row(
        modifier.align(Alignment.BottomCenter).widthIn(max = 560.dp).fillMaxWidth().padding(horizontal = 22.dp).padding(bottom = below),
        Arrangement.SpaceBetween,
        Alignment.CenterVertically,
    ) {
        val ends: @Composable (Boolean) -> Unit = { first ->
            if (first != state.leftHanded) Box(round.onGloballyPositioned { more = it.boundsInRoot() }.control(look, 24.dp, "Search and Actions") { around.ask(overviewMenu(core, deck, more, around.open) { search(more) }) }, Alignment.Center) {
                Glyph("ellipsis", 20.dp, look.text)
            }
            else Box(round.control(look, 24.dp, "Settings") { around.open("settings") }, Alignment.Center) { Glyph("gear", 20.dp, look.text) }
        }
        ends(true)
        Box(Modifier.size(104.dp, TOUCH).onGloballyPositioned { plus = it.boundsInRoot() }.glass(stage, glass, 24.dp).control(look, 24.dp, "New Tab") {
            around.grows(plus)
            core.call(command("newTab"))
        }, Alignment.Center) { Icon(Icons.PLUS, 20.dp, look.text) }
        ends(false)
    }
}
