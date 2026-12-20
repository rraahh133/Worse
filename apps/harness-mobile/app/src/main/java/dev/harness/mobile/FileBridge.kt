package dev.harness.mobile

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ContentValues
import android.content.Intent
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import android.util.Base64
import android.webkit.JavascriptInterface
import android.webkit.MimeTypeMap
import androidx.core.content.FileProvider
import java.io.File
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap

/**
 * `window.HarnessFiles`: the WebView cannot download blob: or cookie-protected URLs, so the page streams
 * a file in base64 chunks (begin → append… → finish) and the app saves it to Downloads/Harness, opens it
 * with an installed app, or shares it. Files are staged under the cache dir and handed out through the
 * FileProvider (`<package>.files`).
 */
internal class FileBridge(private val activity: Activity) {

    private class Staged(val file: File, val name: String, val mime: String)

    private val staged = ConcurrentHashMap<String, Staged>()

    private val root: File get() = File(activity.cacheDir, "files")

    @JavascriptInterface
    fun begin(name: String, mime: String): String {
        cleanup()
        val id = UUID.randomUUID().toString()
        val clean = safeName(name)
        return runCatching {
            val file = File(File(root, id).apply { mkdirs() }, clean)
            file.writeBytes(ByteArray(0))
            staged[id] = Staged(file, clean, mimeOf(clean, mime))
            id
        }.getOrDefault("")
    }

    @JavascriptInterface
    fun append(id: String, base64: String): Boolean {
        val entry = staged[id] ?: return false
        return runCatching { entry.file.appendBytes(Base64.decode(base64, Base64.DEFAULT)) }.isSuccess
    }

    @JavascriptInterface
    fun abort(id: String) {
        staged.remove(id)?.file?.parentFile?.deleteRecursively()
    }

    /** `action`: "open" | "save" | "share". Returns a message for the page, or "error: …". */
    @JavascriptInterface
    fun finish(id: String, action: String): String {
        val entry = staged.remove(id) ?: return "error: unknown file"
        return try {
            when (action) {
                "save" -> "Saved to ${save(entry)}"
                "share" -> {
                    share(entry)
                    ""
                }
                else -> open(entry)
            }
        } catch (e: Exception) {
            "error: ${e.message ?: e.javaClass.simpleName}"
        }
    }

    private fun uriOf(entry: Staged) =
        FileProvider.getUriForFile(activity, "${activity.packageName}.files", entry.file)

    private fun open(entry: Staged): String {
        val uri = uriOf(entry)
        val intent = Intent(Intent.ACTION_VIEW)
            .setDataAndType(uri, entry.mime)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
        return try {
            activity.startActivity(intent)
            ""
        } catch (_: ActivityNotFoundException) {
            "No app on this phone opens ${entry.name}. Saved to ${save(entry)}"
        }
    }

    private fun share(entry: Staged) {
        val uri = uriOf(entry)
        val send = Intent(Intent.ACTION_SEND)
            .setType(entry.mime)
            .putExtra(Intent.EXTRA_STREAM, uri)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        send.clipData = ClipData.newRawUri(entry.name, uri)
        activity.startActivity(
            Intent.createChooser(send, entry.name)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK),
        )
    }

    /** Copies the staged file to Downloads/Harness (app-specific Downloads before Android 10). */
    private fun save(entry: Staged): String {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            val resolver = activity.contentResolver
            val values = ContentValues().apply {
                put(MediaStore.Downloads.DISPLAY_NAME, entry.name)
                put(MediaStore.Downloads.MIME_TYPE, entry.mime)
                put(MediaStore.Downloads.RELATIVE_PATH, "${Environment.DIRECTORY_DOWNLOADS}/Harness")
                put(MediaStore.Downloads.IS_PENDING, 1)
            }
            val uri = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)
                ?: throw IllegalStateException("cannot create download")
            resolver.openOutputStream(uri)?.use { out -> entry.file.inputStream().use { it.copyTo(out) } }
                ?: throw IllegalStateException("cannot write download")
            values.clear()
            values.put(MediaStore.Downloads.IS_PENDING, 0)
            resolver.update(uri, values, null, null)
            return "Downloads/Harness"
        }
        val dir = activity.getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS)
            ?: throw IllegalStateException("no storage")
        entry.file.copyTo(File(dir, entry.name), overwrite = true)
        return dir.absolutePath
    }

    /** Drops staged files older than a day. */
    private fun cleanup() {
        val cutoff = System.currentTimeMillis() - 24 * 60 * 60 * 1000L
        root.listFiles()?.forEach { if (it.lastModified() < cutoff) it.deleteRecursively() }
    }

    private companion object {
        fun safeName(name: String): String {
            val clean = name.replace(Regex("[\\\\/:*?\"<>|\\p{Cntrl}]"), "_").trim().trimStart('.')
            return clean.take(120).ifBlank { "file" }
        }

        fun mimeOf(name: String, given: String): String {
            if (given.isNotBlank() && given != "application/octet-stream") return given
            val ext = name.substringAfterLast('.', "").lowercase()
            return MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext) ?: "application/octet-stream"
        }
    }
}
