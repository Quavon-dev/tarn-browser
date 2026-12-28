// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.settings

import java.io.ByteArrayOutputStream
import java.io.File
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class SettingsTest {
    @Test
    fun goingBackReturnsToThePlaceEachPageWasLeftAt() {
        val told = mutableListOf<String?>()
        val trail = Trail { told += it }
        trail.open("privacy")
        val left = trail.top
        trail.open("sites", "answers")
        assertEquals("answers", trail.top?.row)
        trail.back()
        assertSame(left, trail.top)
        trail.back()
        assertNull(trail.top)
        trail.back()
        assertEquals(listOf("privacy", "sites", "privacy", null), told)
    }

    @Test
    fun anotherSectionLeavesTheWholeTrail() {
        val trail = Trail {}
        trail.open("privacy")
        trail.open("sites")
        trail.turn("tabs")
        assertEquals("tabs" to 1, trail.top?.id to trail.depth)
    }

    @Test
    fun aPickedFileNobodyTakesIsDeleted() = runBlocking {
        val (given, dropped) = List(2) { File.createTempFile("picked", null) }
        val taken = mutableListOf<String>()
        handOver({ given.path to "given" }) { path, name -> taken += "$path $name" }
        assertTrue(given.delete())
        val (started, closed) = List(2) { CompletableDeferred<Unit>() }
        val job = launch {
            handOver({
                started.complete(Unit)
                runBlocking { closed.await() }
                dropped.path to "dropped"
            }) { path, name -> taken += "$path $name" }
        }
        started.await()
        job.cancel()
        closed.complete(Unit)
        job.join()
        assertEquals(listOf("${given.path} given"), taken)
        assertFalse(dropped.exists())
    }

    @Test
    fun aPickedFileIsCopiedNoFurtherThanOneByteOverItsLimit() {
        fun copied(size: Int, most: Long) = ByteArrayOutputStream().also { ByteArray(size).inputStream().copyAtMost(most, it) }.size()
        assertEquals(listOf(10, 11, 9000), listOf(copied(10, 11), copied(50_000, 11), copied(50_000, 9000)))
    }
}
