package io.github.vovnit.copiera.ui

import android.text.format.DateUtils
import androidx.annotation.StringRes
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Code
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.Email
import androidx.compose.material.icons.outlined.Image
import androidx.compose.material.icons.outlined.Link
import androidx.compose.material.icons.automirrored.outlined.Notes
import androidx.compose.material.icons.outlined.Palette
import androidx.compose.material.icons.outlined.Phone
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import io.github.vovnit.copiera.R
import io.github.vovnit.copiera.core.Category
import io.github.vovnit.copiera.core.ClipCard
import io.github.vovnit.copiera.core.Retention
import io.github.vovnit.copiera.core.SensitiveKind

val Category.icon: ImageVector
    get() = when (this) {
        Category.TEXT -> Icons.AutoMirrored.Outlined.Notes
        Category.LINK -> Icons.Outlined.Link
        Category.CODE -> Icons.Outlined.Code
        Category.COLOR -> Icons.Outlined.Palette
        Category.EMAIL -> Icons.Outlined.Email
        Category.PHONE -> Icons.Outlined.Phone
        Category.IMAGE -> Icons.Outlined.Image
        Category.FILE -> Icons.Outlined.Description
    }

@get:StringRes
val Category.label: Int
    get() = when (this) {
        Category.TEXT -> R.string.category_text
        Category.LINK -> R.string.category_link
        Category.CODE -> R.string.category_code
        Category.COLOR -> R.string.category_color
        Category.EMAIL -> R.string.category_email
        Category.PHONE -> R.string.category_phone
        Category.IMAGE -> R.string.category_image
        Category.FILE -> R.string.category_file
    }

@get:StringRes
val SensitiveKind.label: Int
    get() = when (this) {
        SensitiveKind.CONCEALED -> R.string.sensitive_concealed
        SensitiveKind.PASSWORD -> R.string.sensitive_password
        SensitiveKind.PAYMENT_CARD -> R.string.sensitive_card
        SensitiveKind.IBAN -> R.string.sensitive_iban
        SensitiveKind.PRIVATE_KEY -> R.string.sensitive_private_key
        SensitiveKind.API_TOKEN -> R.string.sensitive_token
        SensitiveKind.JWT -> R.string.sensitive_jwt
        SensitiveKind.CREDENTIALS -> R.string.sensitive_credentials
        SensitiveKind.USER_MARKED -> R.string.sensitive_user
    }

@get:StringRes
val Retention.label: Int
    get() = when (this) {
        Retention.DAY -> R.string.retention_day
        Retention.WEEK -> R.string.retention_week
        Retention.MONTH -> R.string.retention_month
        Retention.THREE_MONTHS -> R.string.retention_three_months
        Retention.YEAR -> R.string.retention_year
        Retention.FOREVER -> R.string.retention_forever
    }

/** "3 min ago", "Yesterday", … in the user's language. */
fun relativeTime(epochMs: Long): String = DateUtils.getRelativeTimeSpanString(
    epochMs, System.currentTimeMillis(), DateUtils.MINUTE_IN_MILLIS, DateUtils.FORMAT_ABBREV_RELATIVE,
).toString()

/** `#RRGGBB` or `#RRGGBBAA` (the core's normalized form) to a Compose color. */
fun colorFromHex(hex: String?): Color? {
    val digits = hex?.removePrefix("#") ?: return null
    val value = digits.toLongOrNull(16) ?: return null
    return when (digits.length) {
        6 -> Color(0xFF000000 or value)
        8 -> Color(((value and 0xFF) shl 24) or (value ushr 8))
        else -> null
    }
}

/** What a card shows as its body: the title the user gave it, else the preview. */
val ClipCard.displayText: String get() = title ?: preview
