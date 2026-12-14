package io.github.vovnit.copiera.ui

import android.content.Context
import androidx.core.content.edit

/** One-time UI hints the user has dismissed. Not synced, not backed up. */
class UiPrefs(context: Context) {
    private val prefs = context.getSharedPreferences("copiera.ui", Context.MODE_PRIVATE)

    var captureTipDismissed: Boolean
        get() = prefs.getBoolean(CAPTURE_TIP, false)
        set(value) = prefs.edit { putBoolean(CAPTURE_TIP, value) }

    var passcodeOfferDismissed: Boolean
        get() = prefs.getBoolean(PASSCODE_OFFER, false)
        set(value) = prefs.edit { putBoolean(PASSCODE_OFFER, value) }

    private companion object {
        const val CAPTURE_TIP = "capture_tip_dismissed"
        const val PASSCODE_OFFER = "passcode_offer_dismissed"
    }
}
