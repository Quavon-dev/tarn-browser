// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.shell

private val NAMES = mapOf(
    "dpad_left" to "left", "dpad_right" to "right", "dpad_up" to "up", "dpad_down" to "down", "page_up" to "pageup", "page_down" to "pagedown",
    "left_bracket" to "[", "right_bracket" to "]", "comma" to ",", "period" to ".", "slash" to "/", "backslash" to "\\", "minus" to "-",
    "equals" to "=", "plus" to "=", "semicolon" to ";", "apostrophe" to "'", "grave" to "`", "del" to "backspace", "forward_del" to "delete",
    "numpad_add" to "=", "numpad_subtract" to "-",
)

/** The pressed keys as the core writes them, `ctrl+shift+t`, or null where the key is one for typing. [code] is the system's name of the key. */
internal fun keys(code: String, ctrl: Boolean, alt: Boolean, shift: Boolean, meta: Boolean): String? {
    val name = code.removePrefix("KEYCODE_").lowercase()
    if (name == "escape") return name
    if (!ctrl && !alt && !meta) return null
    val key = NAMES[name] ?: name.removePrefix("numpad_")
    return listOfNotNull("ctrl".takeIf { ctrl }, "alt".takeIf { alt }, "shift".takeIf { shift }, "cmd".takeIf { meta }, key).joinToString("+")
}
