// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandHorizontally
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkHorizontally
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.semantics.traversalIndex
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.util.lerp
import dev.tarn.android.glass.Glass
import dev.tarn.android.glass.glass
import dev.tarn.android.glass.rounded
import dev.tarn.android.shell.Core
import dev.tarn.android.shell.PageStage
import dev.tarn.android.shell.TRAIL

private val BUTTON = 48.dp
private val PLUS_WIDTH = 104.dp
private val PILL = 28.dp
private val PILL_ABOVE = 58.dp
private val FOLDED_ABOVE = 8.dp
private val APART = 8.dp

/** The buttons the sheet grows from, and to which the focus of a keyboard returns, and what grew out of others. */
internal class Growers {
    val open = Open()
    val plus = FocusRequester()
    val address = FocusRequester()

    /** The button the page panel, the assistant and the core's questions open from; on a tablet that of the spaces until the panel's is pressed. */
    var menu by mutableStateOf(Rect.Zero)

    /** The button of the panel whose held press opened the tab's page history. */
    var step by mutableStateOf(Rect.Zero)
}

internal enum class Grower { PLUS, ADDRESS }

/** How much of the page's lower edge the bar hides above [below], the room it keeps from the screen's edge. With [plus] the address lies above it. */
internal fun covered(below: Dp, plus: Boolean) = below + (if (plus) PILL_ABOVE + PILL else BUTTON) + 8.dp

/**
 * The bar over the page. [fold] runs from 0, all of it shown, to 1, where only the address is left
 * at the lower edge. [hidden] runs to 1 while the sheet is open; [lent] is the button it grew from,
 * which is gone as long as the sheet is there.
 */
@Composable
internal fun BoxScope.Bar(
    stage: PageStage,
    state: PhoneState,
    core: Core,
    show: (String) -> Unit,
    below: Dp,
    edge: Dp,
    fold: () -> Float,
    hidden: () -> Float,
    lent: Grower?,
    growers: Growers,
    slide: Slide,
    grows: (Grower, Rect) -> Unit,
) {
    val look = state.look
    val start = state.address == null
    val surface = remember(look.bar, look.light, start) { Glass.bar(look.bar, look.light).let { if (start) it.flat(look.light) else it } }
    var plus by remember { mutableStateOf(Rect.Zero) }
    var pill by remember { mutableStateOf(Rect.Zero) }
    val folds by remember { derivedStateOf { fold() > 0.5f } }
    val shown by remember { derivedStateOf { fold() < 1f } }

    fun step(name: String, call: String, vararg with: Pair<String, Any?>) = CustomAccessibilityAction(name) {
        core.call(call, *with)
        true
    }

    fun Modifier.addressed(address: Address, press: () -> Unit) = semantics {
        liveRegion = LiveRegionMode.Polite
        traversalIndex = -1f
        if (state.loading) stateDescription = "Loading"
        customActions = listOfNotNull(step("Back", "pageBack").takeIf { state.back }, step("Forward", "forward").takeIf { state.forward })
    }.control(look, 24.dp, address.spoken, { growers.step = pill; show(TRAIL) }, "Page History", press)

    val burner = if (state.burner) ({ core.call("burner"); Unit }) else null

    val above by remember(state.plus) { derivedStateOf { state.plus || fold() > 0f } }
    if (above) state.address?.let { address ->
        Box(
            Modifier
                .align(Alignment.BottomCenter)
                .offset { IntOffset(0, -lerp((below + PILL_ABOVE - 10.dp).toPx(), (edge + FOLDED_ABOVE - 10.dp).toPx(), fold()).toInt()) }
                .graphicsLayer { alpha = (1f - part(hidden(), 0f, 0.4f)) * if (state.plus) 1f else fold() }
                .sizeIn(minHeight = TOUCH)
                .widthIn(min = TOUCH, max = 320.dp)
                .onGloballyPositioned { pill = it.boundsInRoot() }
                .focusRequester(growers.address)
                .swiped(core, slide, state, true)
                .graphicsLayer {
                    translationX = slide.by + slide.nudge
                    translationY = slide.lift
                }
                .addressed(address) {
                    if (folds) core.call(command("unfold"))
                    else {
                        grows(Grower.ADDRESS, pill)
                        core.call(command("field", "new" to false))
                    }
                },
            Alignment.Center,
        ) { Pill(stage, address, state.mode, state.loading, look, surface) { show("site") } }
    }
    val ends: @Composable (Boolean) -> Unit = { first ->
        val tabs = first != state.leftHanded
        when {
            tabs -> Box(Modifier.size(BUTTON).semantics {
                customActions = listOfNotNull(state.beside.previous?.let { step("Previous Tab", "activate", "tab" to it) }, state.beside.next?.let { step("Next Tab", "activate", "tab" to it) })
            }.control(look, 24.dp, state.tabs, press = { show("tabs") }), Alignment.Center) { Cards(LocalPictures.current.named(state.picture), look) }
            state.address != null -> Box(Modifier.size(BUTTON).onGloballyPositioned { growers.menu = it.boundsInRoot() }.glass(stage, surface, 24.dp).control(look, 24.dp, "Page menu", if (state.shares) ({ core.call("share") }) else null, "Share", press = { show("menu") }), Alignment.Center) { Icon(Icons.UP, 20.dp, look.text) }
            else -> Box(Modifier.size(BUTTON))
        }
    }
    if (shown) Row(
        Modifier
            .align(Alignment.BottomCenter)
            .widthIn(max = 560.dp)
            .fillMaxWidth()
            .padding(horizontal = 22.dp)
            .padding(bottom = below)
            .graphicsLayer {
                translationY = fold() * (below + BUTTON).toPx()
                alpha = (1f - fold()) * (1f - part(hidden(), 0f, 0.6f))
            }
            .onFocusChanged { if (it.hasFocus) core.call(command("unfold")) }
            .swiped(core, slide, state, false)
            .graphicsLayer { translationY = slide.lift },
        Arrangement.SpaceBetween,
        Alignment.CenterVertically,
    ) {
        ends(true)
        if (!state.plus) Middle(stage, state, surface, Modifier.weight(1f).padding(horizontal = 10.dp).onGloballyPositioned { place ->
            place.boundsInRoot().let { if (state.address == null) plus = it else pill = it }
        }.focusRequester(if (state.address == null) growers.plus else growers.address).graphicsLayer {
            alpha = if (lent != null) 0f else 1f
            translationX = slide.by + slide.nudge
        }, { address, press -> if (address != null) addressed(address, press) else control(look, 24.dp, "New Tab", burner, "New Burner Tab", press) }, { show("site") }) {
            grows(if (state.address == null) Grower.PLUS else Grower.ADDRESS, if (state.address == null) plus else pill)
            core.call(if (state.address == null) command("newTab") else command("field", "new" to false))
        } else Box(
            Modifier
                .size(PLUS_WIDTH, BUTTON)
                .onGloballyPositioned { plus = it.boundsInRoot() }
                .focusRequester(growers.plus)
                .graphicsLayer { alpha = if (lent == Grower.PLUS) 0f else 1f }
                .glass(stage, surface, 24.dp)
                .control(look, 24.dp, "New Tab", burner, "New Burner Tab") {
                    grows(Grower.PLUS, plus)
                    core.call(command("newTab"))
                },
            Alignment.Center,
        ) { Icon(Icons.PLUS, 20.dp, look.text) }
        ends(false)
    }
}

/** What lies above the bar: a tip and what plays off screen. [tall] tells how much room that takes. */
@Composable
internal fun BoxScope.Above(stage: PageStage, state: PhoneState, core: Core, below: Dp, edge: Dp, fold: () -> Float, hidden: () -> Float, slide: Slide, tall: (Int) -> Unit) {
    val look = state.look
    val (sounds, tells) = presence(state.playing != null, look.still) to presence(state.tip != null, look.still)
    val playing = lasting(state.playing, sounds) { !it.private }
    val tip = lasting(state.tip, tells)
    val shown by remember { derivedStateOf { hidden() < 1f } }
    LaunchedEffect(state.playing == null) { if (state.playing == null) tall(0) }
    if (!shown || playing == null && tip == null) return
    val rests = if (state.address != null) covered(below, state.plus) else below + PILL_ABOVE
    Column(
        Modifier
            .align(Alignment.BottomCenter)
            .offset { IntOffset(0, -lerp(rests.toPx(), (edge + FOLDED_ABOVE + PILL + APART).toPx(), fold()).toInt()) }
            .graphicsLayer {
                alpha = 1f - part(hidden(), 0f, 0.4f)
                translationY = slide.lift
            }
            .widthIn(max = 480.dp)
            .fillMaxWidth()
            .padding(horizontal = 22.dp),
        Arrangement.spacedBy(APART),
        Alignment.CenterHorizontally,
    ) {
        tip?.let { Tip(stage, core, it, look, tells) }
        playing?.let { Player(stage, core, it, look, sounds, Modifier.onSizeChanged { size -> if (state.playing != null) tall(size.height) }) }
    }
}

/** The address in the bar's middle, or the field of a new tab. */
@Composable
private fun Middle(stage: PageStage, state: PhoneState, surface: Glass, modifier: Modifier, pressed: Modifier.(Address?, () -> Unit) -> Modifier, site: () -> Unit, press: () -> Unit) {
    val (look, address) = state.look to state.address
    Box(modifier, Alignment.Center) {
        if (address != null) Box(Modifier.fillMaxWidth().pressed(address, press)) { Pill(stage, address, state.mode, state.loading, look, surface, Modifier.fillMaxWidth(), BUTTON, site) }
        else Row(
            Modifier.fillMaxWidth().heightIn(min = BUTTON).glass(stage, surface, 24.dp).pressed(null, press).padding(horizontal = 16.dp),
            Arrangement.spacedBy(10.dp),
            Alignment.CenterVertically,
        ) {
            Icon(Icons.SEARCH, 18.dp, look.text, LocalLayoutDirection.current == LayoutDirection.Rtl)
            Label("Search", 15f, look.muted)
        }
    }
}

@Composable
internal fun Pill(stage: PageStage, address: Address, mode: Mark?, loading: Boolean, look: Look, surface: Glass, modifier: Modifier = Modifier, tall: Dp = PILL, site: () -> Unit) {
    val ink = if (address.warning != null) look.notSecure else look.addressText
    val fill = if (address.glass) Modifier.glass(stage, surface.copy(fill = look.address, frosted = true), tall / 2) else Modifier.raised(look, look.address, tall / 2)
    Row(
        modifier.then(fill).sizeIn(minHeight = tall).padding(horizontal = 13.dp).wrapContentHeight(),
        Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally),
        Alignment.CenterVertically,
    ) {
        if (address.warning != null) Box(Modifier.size(15.dp), Alignment.Center) { Box(Modifier.requiredSize(TOUCH).control(look, 24.dp, address.shield, press = site), Alignment.Center) { Icon(Icons.SHIELD_WARNING, 15.dp, ink) } } else if (address.secure) Icon(Icons.LOCK, 13.dp, ink)
        if (mode != null) Icon(Icons.named(mode.glyph), 13.dp, look.addressText)
        SiteName(address.host, 13f, ink, Modifier.weight(1f, fill = false).clearAndSetSemantics {}, FontWeight.Medium)
        AnimatedVisibility(
            loading,
            enter = if (look.still) fadeIn() else fadeIn() + expandHorizontally(),
            exit = if (look.still) fadeOut() else fadeOut() + shrinkHorizontally(),
        ) { Loading(look) }
    }
}

/** An open ring that turns, or rests where motion is reduced. */
@Composable
private fun Loading(look: Look) {
    val turned = if (look.still) null else rememberInfiniteTransition("loading").animateFloat(0f, 360f, infiniteRepeatable(tween(900, easing = LinearEasing)), "turn")
    Canvas(Modifier.size(12.dp)) {
        val line = 1.75.dp.toPx()
        drawArc(look.addressText, (turned?.value ?: 0f) - 90f, 270f, false, Offset(line / 2, line / 2), Size(size.width - line, size.height - line), style = Stroke(line, cap = StrokeCap.Round))
    }
}

@Composable
private fun Cards(still: ImageBitmap?, look: Look) {
    val shape = rounded(7.dp)
    Box(contentAlignment = Alignment.Center) {
        Box(Modifier.offset((-4).dp).rotate(-10f).size(30.dp, 36.dp).shadow(2.dp, shape).background(Color.White, shape))
        Box(Modifier.size(30.dp, 36.dp).shadow(2.dp, shape).background(Color.White, shape).padding(2.dp).clip(rounded(5.dp))) {
            if (still != null) Image(still, null, Modifier.size(26.dp, 32.dp), Alignment.TopCenter, ContentScale.Crop)
            else Box(Modifier.size(26.dp, 32.dp).background(Brush.verticalGradient(listOf(look.page, look.accent))))
        }
    }
}
