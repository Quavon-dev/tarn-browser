// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.settings

import android.content.ActivityNotFoundException
import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import androidx.activity.compose.LocalActivityResultRegistryOwner
import androidx.activity.result.ActivityResultLauncher
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.platform.LocalContext
import dev.tarn.android.PrivateSpace
import java.io.File
import java.io.IOException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject

/** Lets the user pick a file, of which the core gets a copy and its name; both are empty where that fails. */
internal class Files(private val context: Context, private val scope: CoroutineScope) {
    var launcher: ActivityResultLauncher<Array<String>>? = null
    private var asked: Pair<Long, (String, String) -> Unit>? = null

    fun pick(pick: JSONObject, give: (path: String, name: String) -> Unit) {
        asked = pick.getLong("max") to give
        try {
            launcher?.launch(pick.getJSONArray("types").let { types -> Array(types.length(), types::getString) })
        } catch (_: ActivityNotFoundException) {
            asked = null
            give("", "")
        }
    }

    fun picked(uri: Uri?) {
        val (max, give) = asked ?: return
        asked = null
        if (uri != null) scope.launch { handOver({ copy(uri, max) }, give) }
    }

    /** Copies one byte more than allowed at most, so the core sees that a file is too large; it deletes the copy. */
    private fun copy(uri: Uri, max: Long): Pair<String, String> {
        val content = context.contentResolver
        val file = PrivateSpace.pickedCopy(context)
        try {
            content.openInputStream(uri)?.use { from -> file.outputStream().use { to -> from.copyAtMost(max + 1, to) } } ?: throw IOException()
            val name = content.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { if (it.moveToFirst()) it.getString(0) else null }
            return file.path to name.orEmpty()
        } catch (_: IOException) {
        } catch (_: SecurityException) {
        }
        file.delete()
        return "" to ""
    }
}

/** Gives the path and name [copy] returns to [give], whose core deletes the file; one it never gets is deleted here. */
internal suspend fun handOver(copy: () -> Pair<String, String>, give: (String, String) -> Unit) {
    var kept = ""
    try {
        val (path, name) = withContext(Dispatchers.IO) { copy().also { kept = it.first } }
        kept = ""
        give(path, name)
    } finally {
        if (kept.isNotEmpty()) File(kept).delete()
    }
}

internal fun java.io.InputStream.copyAtMost(most: Long, to: java.io.OutputStream) {
    val buffer = ByteArray(8192)
    var left = most
    while (left > 0) {
        val read = read(buffer, 0, minOf(left, buffer.size.toLong()).toInt())
        if (read < 0) return
        to.write(buffer, 0, read)
        left -= read
    }
}

internal val LocalFiles = staticCompositionLocalOf<Files> { error("no files") }

@Composable
internal fun rememberFiles(): Files {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val files = remember { Files(context, scope) }
    val registry = LocalActivityResultRegistryOwner.current?.activityResultRegistry
    DisposableEffect(files, registry) {
        files.launcher = registry?.register("files", ActivityResultContracts.OpenDocument(), files::picked)
        onDispose { files.launcher?.unregister() }
    }
    return files
}
