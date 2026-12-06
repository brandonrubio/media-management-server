package org.mediainventory.app.ui

import android.content.Context
import android.content.Intent
import androidx.core.content.FileProvider
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.mediainventory.app.data.ApiClient

/** Downloads the archive and offers it to the share sheet. Returns a status message. */
suspend fun exportAndShare(context: Context, client: ApiClient): String = try {
    val file = withContext(Dispatchers.IO) {
        val dir = File(context.cacheDir, "shared").apply { mkdirs() }
        File(dir, "media-inventory.tar").also { f -> f.outputStream().use { client.export(it) } }
    }
    val uri = FileProvider.getUriForFile(context, context.packageName + ".files", file)
    val send = Intent(Intent.ACTION_SEND).apply {
        type = "application/x-tar"
        putExtra(Intent.EXTRA_STREAM, uri)
        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    }
    context.startActivity(Intent.createChooser(send, "Save or send your inventory").addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    "Export ready: ${file.length() / 1024} KB."
} catch (e: Exception) {
    "Export failed: ${e.message}"
}
