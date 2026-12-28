// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import androidx.compose.ui.geometry.Rect
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class DeckTest {
    private fun tab(id: String, kind: String = LOOSE, group: Long? = null, folder: Long? = null) = Tab(id, id, "$id.example", null, null, kind, group, folder, false, false, false, id, "Close $id")

    private fun deck(collapsed: Boolean = false) =
        Deck(
            "b",
            listOf(tab("mail", TILE), tab("notes", TILE)),
            listOf(tab("p", PINNED, folder = 1), tab("a"), tab("b", group = 1), tab("c", group = 1), tab("d")),
            listOf(Cluster(1, "Trip", "", false, collapsed), Cluster(1, "Work", "", true, collapsed)),
            emptyList(),
            null,
            null,
        )

    @Test
    fun everyTabHasACardThatKnowsItsPlaceInTheGroup() {
        val cards = deck().cards()
        assertEquals(listOf("p", "a", "b", "c", "d"), cards.map { it.key })
        assertEquals(listOf("Work" to 1, null to 1, "Trip" to 2, "Trip" to 2, null to 1), cards.map { it.cluster?.name to it.of })
        assertEquals(1, cards[3].at)
    }

    @Test
    fun aCollapsedGroupIsOneStackAndAFolderStaysOpen() {
        val cards = deck(collapsed = true).cards()
        assertEquals(listOf("p", "a", "g1", "d"), cards.map { it.key })
        assertEquals(listOf("b", "c"), cards[2].tabs.map { it.id })
    }

    @Test
    fun aCardClosesByTheNameTheCoreGivesIt() = assertEquals(listOf("Close p", "Close a", "Close Group", "Close d"), deck(collapsed = true).cards().map { it.closes })

    @Test
    fun aFolderAndAGroupOfOneNameAreTwoParts() {
        val deck = deck()
        val parts = deck.copy(clusters = deck.clusters.map { it.copy(name = "Trip") }).parts()
        assertEquals(listOf("Favorites", "Trip", "Tabs", "Trip"), parts.map { it.title })
        assertEquals(parts.size, parts.map { it.key }.toSet().size)
    }

    @Test
    fun aHeldCardShowsWhereItWouldLand() {
        val deck = deck()
        val cards = deck.cards()
        fun keys(tab: Tab, spot: Spot?) = moved(cards, tab, spot).map { it.key }
        assertEquals(listOf("p", "b", "c", "d", "a"), keys(deck.tabs[1], Spot.Beside("d", true)))
        assertEquals(listOf("p", "d", "a", "b", "c"), keys(deck.tabs[4], Spot.Beside("a", false)))
        assertEquals(listOf("p", "a", "mail", "b", "c", "d"), keys(deck.tiles[0], Spot.Beside("a", true)))
        assertEquals(cards, moved(cards, deck.tabs[1], Spot.Beside("gone", true)))
        assertEquals(cards, moved(cards, deck.tabs[1], Spot.Pin))
    }

    @Test
    fun aDropNamesATargetOrAKind() {
        val deck = deck()
        val (pinned, loose) = deck.tabs
        assertEquals(Drop("a", PINNED), deck.drop(loose, Spot.Pin))
        assertEquals(Drop("p", LOOSE), deck.drop(pinned, Spot.Pin))
        assertEquals(Drop("a", null, "notes", false), deck.drop(loose, Spot.Favourite(1)))
        assertEquals(Drop("a", TILE), deck.drop(loose, Spot.Favourite(2)))
        assertEquals(Drop("mail", TILE), deck.drop(deck.tiles[0], Spot.Favourite(1)))
        assertNull(deck.drop(deck.tiles[0], Spot.Favourite(0)))
        assertEquals(Drop("a", null, "d", true), deck.drop(loose, Spot.Beside("d", true)))
        assertNull(deck.drop(loose, null))
    }

    @Test
    fun aDropBesideAStackLandsAfterItsLastTab() = assertEquals(Drop("a", null, "c", true), deck(collapsed = true).run { drop(tabs[1], Spot.Beside("g1", false)) })

    @Test
    fun aFavouriteLandsBetweenItsNeighboursInBothDirections() {
        val row = listOf(Rect(0f, 0f, 40f, 40f), Rect(50f, 0f, 90f, 40f))
        assertEquals(listOf(0, 1, 2), listOf(5f, 45f, 95f).map { favourite(it, row, false) })
        assertEquals(listOf(2, 1, 0), listOf(5f, 45f, 95f).map { favourite(it, row.reversed(), true) })
    }
}
