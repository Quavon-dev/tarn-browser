// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.screens

import org.junit.Assert.assertEquals
import org.junit.Test

class SourceTest {
    @Test
    fun aLongLineComesInPartsThatNeverPartASurrogatePair() {
        val smile = "\uD83D\uDE00"
        assertEquals(listOf("abc", "", "abc", "d", "ab", "$smile" + "c", "${smile}d", smile), pieces("abc\n\nabcd\nab${smile}c${smile}d$smile", 3))
    }
}
