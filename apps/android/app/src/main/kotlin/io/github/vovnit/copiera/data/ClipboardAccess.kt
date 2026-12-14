package io.github.vovnit.copiera.data

import android.annotation.SuppressLint
import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.os.Build
import android.os.PersistableBundle
import androidx.annotation.MainThread
import androidx.annotation.WorkerThread
import androidx.core.content.FileProvider
import androidx.core.graphics.scale
import io.github.vovnit.copiera.core.CaptureRequest
import io.github.vovnit.copiera.core.ClipContent
import java.io.ByteArrayOutputStream
import java.io.File

/**
 * Reading and writing the system clipboard.
 *
 * Android 10+ only lets the focused app (or the keyboard) read the clipboard, so reads happen
 * when Copiera's window gains focus, from the Quick Settings tile's capture activity, or from
 * the share sheet / text selection menu — never in the background.
 */
object ClipboardAccess {
    private const val MAX_IMAGE_SIDE = 4096
    private const val THUMBNAIL_SIDE = 480

    fun clipboard(context: Context): ClipboardManager = context.getSystemService(ClipboardManager::class.java)

    /** A fingerprint of the current clip that does not read its content. */
    fun signature(context: Context): Long? {
        val description = clipboard(context).primaryClipDescription ?: return null
        return description.timestamp
    }

    /** What was on the clipboard. Images are only referenced: decode them with [request] off the main thread. */
    data class Clip(val text: String?, val html: String?, val imageUri: Uri?, val concealed: Boolean, val label: String?)

    /**
     * Reads the primary clip. Only works while this app has window focus.
     * EXTRA_IS_SENSITIVE is a plain string extra: apps set it on older Android versions too.
     */
    @MainThread
    @SuppressLint("InlinedApi")
    fun read(context: Context): Clip? {
        val clip = clipboard(context).primaryClip ?: return null
        val description = clip.description
        val item = clip.takeIf { it.itemCount > 0 }?.getItemAt(0) ?: return null
        val concealed = description.extras?.getBoolean(ClipDescription.EXTRA_IS_SENSITIVE) == true
        val label = description.label?.toString()
        val imageUri = item.uri?.takeIf { context.contentResolver.getType(it)?.startsWith("image/") == true }
        val text = if (imageUri != null) null else item.text?.toString() ?: item.coerceToText(context)?.toString()
        val html = if (imageUri != null) null else item.htmlText
        if (imageUri == null && text.isNullOrEmpty() && html.isNullOrEmpty()) return null
        return Clip(text, html, imageUri, concealed, label?.takeIf { it.isNotBlank() && it != text })
    }

    /** Turns a [Clip] into something the engine can save (decodes images). */
    @WorkerThread
    fun request(context: Context, clip: Clip): CaptureRequest? {
        clip.imageUri?.let { return image(context, it)?.copy(concealed = clip.concealed) }
        return CaptureRequest(text = clip.text, html = clip.html, concealed = clip.concealed, sourceAppName = clip.label)
    }

    /** Decodes an image URI (share sheet or clipboard) into PNG + thumbnail. */
    @WorkerThread
    fun image(context: Context, uri: Uri): CaptureRequest? {
        val bytes = context.contentResolver.openInputStream(uri)?.use { it.readBytes() } ?: return null
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
        if (bounds.outWidth <= 0) return null
        var sample = 1
        while (bounds.outWidth / sample > MAX_IMAGE_SIDE || bounds.outHeight / sample > MAX_IMAGE_SIDE) sample *= 2
        val bitmap = BitmapFactory.decodeByteArray(bytes, 0, bytes.size, BitmapFactory.Options().apply { inSampleSize = sample })
            ?: return null
        val png = bitmap.toPng()
        val scale = THUMBNAIL_SIDE.toFloat() / maxOf(bitmap.width, bitmap.height)
        val thumbnail = if (scale < 1f) {
            bitmap.scale((bitmap.width * scale).toInt().coerceAtLeast(1), (bitmap.height * scale).toInt().coerceAtLeast(1)).toPng()
        } else {
            png
        }
        return CaptureRequest(
            imagePng = png,
            imageThumbnailPng = thumbnail,
            imageWidth = bitmap.width.toUInt(),
            imageHeight = bitmap.height.toUInt(),
        )
    }

    private fun Bitmap.toPng(): ByteArray = ByteArrayOutputStream().use {
        compress(Bitmap.CompressFormat.PNG, 100, it)
        it.toByteArray()
    }

    /** Copies an item back. Sensitive items are flagged so the system hides their preview. */
    @SuppressLint("InlinedApi")
    fun write(context: Context, content: ClipContent, plainText: Boolean = false) {
        val clip = when {
            content.imagePath != null && content.text == null -> {
                val file = File(content.imagePath!!)
                val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", file)
                ClipData.newUri(context.contentResolver, "Image", uri)
            }
            content.html != null && !plainText -> ClipData.newHtmlText("Copiera", content.text ?: "", content.html)
            else -> ClipData.newPlainText("Copiera", content.text ?: content.files.joinToString("\n"))
        }
        if (content.sensitive) {
            clip.description.extras = PersistableBundle().apply {
                putBoolean(ClipDescription.EXTRA_IS_SENSITIVE, true)
            }
        }
        clipboard(context).setPrimaryClip(clip)
    }

    /** Android 13+ shows its own "Copied" confirmation; older versions need ours. */
    val systemConfirmsCopy: Boolean get() = Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU
}
