package io.github.vovnit.copiera.capture

import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.annotation.WorkerThread
import androidx.lifecycle.lifecycleScope
import io.github.vovnit.copiera.CopieraApp
import io.github.vovnit.copiera.R
import io.github.vovnit.copiera.core.CaptureRequest
import io.github.vovnit.copiera.core.CaptureResult
import io.github.vovnit.copiera.data.ClipboardAccess
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Invisible activity that saves something and finishes:
 * - share sheet (text, links, images),
 * - "Copiera" in the text selection menu (PROCESS_TEXT) — saves without copying,
 * - the Quick Settings tile ([ACTION_SAVE_CLIPBOARD]), which needs window focus to read the clipboard.
 */
class CaptureActivity : ComponentActivity() {
    private var waitingForFocus = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        when (intent.action) {
            ACTION_SAVE_CLIPBOARD -> waitingForFocus = true
            Intent.ACTION_PROCESS_TEXT -> {
                val text = intent.getCharSequenceExtra(Intent.EXTRA_PROCESS_TEXT)?.toString()
                val requests = listOfNotNull(text?.let { CaptureRequest(text = it, sourceAppName = callingPackage) })
                saveAndFinish { requests }
            }
            Intent.ACTION_SEND, Intent.ACTION_SEND_MULTIPLE -> saveAndFinish { shared() }
            else -> finish()
        }
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus && waitingForFocus) {
            waitingForFocus = false
            val clip = ClipboardAccess.read(this) // Needs focus: read now, decode in the background.
            saveAndFinish { listOfNotNull(clip?.let { ClipboardAccess.request(this, it) }) }
        }
    }

    /** Images are decoded and the database written off the main thread. */
    private fun saveAndFinish(requests: () -> List<CaptureRequest>) {
        lifecycleScope.launch {
            finishWith(withContext(Dispatchers.IO) { save(requests()) })
        }
    }

    @WorkerThread
    private fun shared(): List<CaptureRequest> {
        val requests = mutableListOf<CaptureRequest>()
        intent.getStringExtra(Intent.EXTRA_TEXT)?.let {
            requests += CaptureRequest(text = it, sourceAppName = intent.getStringExtra(Intent.EXTRA_SUBJECT))
        }
        for (uri in streams()) {
            ClipboardAccess.image(this, uri)?.let { requests += it }
        }
        return requests
    }

    private fun streams(): List<Uri> = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
        intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)?.let { listOf(it) }
            ?: intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java).orEmpty()
    } else {
        @Suppress("DEPRECATION")
        (intent.getParcelableExtra<Uri>(Intent.EXTRA_STREAM)?.let { listOf(it) }
            ?: intent.getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM).orEmpty())
    }

    @WorkerThread
    private fun save(requests: List<CaptureRequest>): Int {
        val engine = (application as CopieraApp).engine
        return requests.count { request ->
            runCatching { engine.capture(request) }.getOrNull().let { it is CaptureResult.Saved || it is CaptureResult.Bumped }
        }
    }

    private fun finishWith(saved: Int) {
        val message = if (saved > 0) R.string.saved_to_copiera else R.string.nothing_to_save
        Toast.makeText(this, message, Toast.LENGTH_SHORT).show()
        finish()
    }

    companion object {
        const val ACTION_SAVE_CLIPBOARD = "io.github.vovnit.copiera.SAVE_CLIPBOARD"
    }
}
