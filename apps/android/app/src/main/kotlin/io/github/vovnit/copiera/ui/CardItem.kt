package io.github.vovnit.copiera.ui

import android.graphics.BitmapFactory
import android.util.LruCache
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ShortText
import androidx.compose.material.icons.automirrored.outlined.TextSnippet
import androidx.compose.material.icons.filled.PushPin
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.LockOpen
import androidx.compose.material.icons.outlined.PushPin
import androidx.compose.material.icons.outlined.Share
import androidx.compose.material.icons.outlined.Visibility
import androidx.compose.material.icons.outlined.VisibilityOff
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ElevatedCard
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.vovnit.copiera.R
import io.github.vovnit.copiera.core.Category
import io.github.vovnit.copiera.core.ClipCard
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

enum class CardAction { COPY, COPY_PLAIN, VIEW, SHARE, PIN, SNIPPET, SENSITIVE, DELETE }

/**
 * One history card. Tap copies; long-press opens the action menu, which TalkBack also
 * exposes as custom actions so nothing depends on the gesture.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun ClipCardItem(card: ClipCard, onAction: (CardAction) -> Unit, modifier: Modifier = Modifier) {
    var menu by remember { mutableStateOf(false) }
    val haptics = LocalHapticFeedback.current
    val actions = cardActions(card)
    val labels = actions.map { stringResource(it.labelFor(card)) }

    Box(modifier) {
        ElevatedCard(
            modifier = Modifier
                .fillMaxWidth()
                .clip(CardShape)
                .combinedClickable(
                    onClickLabel = stringResource(R.string.action_copy),
                    onLongClickLabel = stringResource(R.string.more_actions),
                    onClick = { onAction(CardAction.COPY) },
                    onLongClick = {
                        haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                        menu = true
                    },
                )
                .semantics {
                    customActions = actions.zip(labels).map { (action, label) ->
                        CustomAccessibilityAction(label) { onAction(action); true }
                    }
                },
            shape = CardShape,
        ) {
            Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                CardHeader(card)
                CardBody(card)
                CardFooter(card)
            }
        }
        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
            actions.forEachIndexed { index, action ->
                if (action == CardAction.DELETE) HorizontalDivider()
                DropdownMenuItem(
                    text = { Text(labels[index]) },
                    leadingIcon = { Icon(action.iconFor(card), contentDescription = null) },
                    onClick = {
                        menu = false
                        onAction(action)
                    },
                )
            }
        }
    }
}

private val CardShape = RoundedCornerShape(16.dp)

private fun cardActions(card: ClipCard): List<CardAction> = buildList {
    add(CardAction.COPY)
    if (card.category !in setOf(Category.IMAGE, Category.FILE)) {
        add(CardAction.COPY_PLAIN)
        add(CardAction.VIEW)
    }
    if (card.sensitive == null) add(CardAction.SHARE)
    add(CardAction.PIN)
    if (card.category !in setOf(Category.IMAGE, Category.FILE) && card.sensitive == null) add(CardAction.SNIPPET)
    add(CardAction.SENSITIVE)
    add(CardAction.DELETE)
}

private fun CardAction.labelFor(card: ClipCard): Int = when (this) {
    CardAction.COPY -> R.string.action_copy
    CardAction.COPY_PLAIN -> R.string.action_copy_plain
    CardAction.VIEW -> if (card.sensitive != null) R.string.action_reveal else R.string.action_view
    CardAction.SHARE -> R.string.action_share
    CardAction.PIN -> if (card.pinned) R.string.action_unpin else R.string.action_pin
    CardAction.SNIPPET -> R.string.action_save_snippet
    CardAction.SENSITIVE -> if (card.sensitive != null) R.string.action_not_sensitive else R.string.action_mark_sensitive
    CardAction.DELETE -> R.string.action_delete
}

private fun CardAction.iconFor(card: ClipCard) = when (this) {
    CardAction.COPY -> Icons.Outlined.ContentCopy
    CardAction.COPY_PLAIN -> Icons.AutoMirrored.Outlined.ShortText
    CardAction.VIEW -> Icons.Outlined.Visibility
    CardAction.SHARE -> Icons.Outlined.Share
    CardAction.PIN -> Icons.Outlined.PushPin
    CardAction.SNIPPET -> Icons.AutoMirrored.Outlined.TextSnippet
    CardAction.SENSITIVE -> if (card.sensitive != null) Icons.Outlined.LockOpen else Icons.Outlined.VisibilityOff
    CardAction.DELETE -> Icons.Outlined.Delete
}

@Composable
private fun CardHeader(card: ClipCard) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        val sensitive = card.sensitive
        Icon(
            imageVector = if (sensitive != null) Icons.Outlined.Lock else card.category.icon,
            contentDescription = null,
            modifier = Modifier.size(16.dp),
            tint = if (sensitive != null) MaterialTheme.colorScheme.tertiary else MaterialTheme.colorScheme.primary,
        )
        Text(
            text = stringResource(sensitive?.label ?: card.category.label),
            style = MaterialTheme.typography.labelMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.weight(1f),
            maxLines = 1,
        )
        if (card.pinned) {
            Icon(
                Icons.Filled.PushPin,
                contentDescription = stringResource(R.string.pinned),
                modifier = Modifier.size(14.dp),
                tint = MaterialTheme.colorScheme.primary,
            )
        }
    }
}

@Composable
private fun CardBody(card: ClipCard) {
    val text = MaterialTheme.typography.bodyMedium
    when {
        card.sensitive != null -> Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text("•••• •••• ••••", style = MaterialTheme.typography.titleMedium, maxLines = 1)
            card.sensitiveHint?.let { Text(it, style = text, color = MaterialTheme.colorScheme.onSurfaceVariant) }
            if (card.locked) {
                Text(
                    stringResource(R.string.locked_hint),
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        card.category == Category.IMAGE -> Thumbnail(card)
        card.category == Category.COLOR -> Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            val color = colorFromHex(card.colorHex)
            if (color != null) {
                Box(
                    Modifier
                        .fillMaxWidth()
                        .height(64.dp)
                        .clip(RoundedCornerShape(10.dp))
                        .background(color)
                        .border(1.dp, MaterialTheme.colorScheme.outlineVariant, RoundedCornerShape(10.dp)),
                )
            }
            Text(card.displayText, style = text.copy(fontFamily = FontFamily.Monospace), maxLines = 1)
        }
        card.category == Category.LINK -> Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            card.linkHost?.let { Text(it, style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold, maxLines = 1) }
            Text(
                card.displayText,
                style = text,
                color = MaterialTheme.colorScheme.primary,
                maxLines = 3,
                overflow = TextOverflow.Ellipsis,
            )
        }
        card.category == Category.CODE -> Text(
            card.displayText,
            style = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace),
            maxLines = 10,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(8.dp))
                .background(MaterialTheme.colorScheme.surfaceContainerHighest)
                .padding(8.dp),
        )
        card.category == Category.FILE -> Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            card.fileNames.take(4).forEach { Text(it, style = text, maxLines = 1, overflow = TextOverflow.Ellipsis) }
            if (card.fileNames.size > 4) {
                Text(
                    pluralStringResource(R.plurals.more_files, card.fileNames.size - 4, card.fileNames.size - 4),
                    style = MaterialTheme.typography.labelSmall,
                )
            }
        }
        else -> Text(card.displayText, style = text, maxLines = 8, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
private fun CardFooter(card: ClipCard) {
    val parts = listOfNotNull(relativeTime(card.lastUsedAt), card.sourceAppName)
    Row {
        Text(
            parts.joinToString(" · "),
            style = MaterialTheme.typography.labelSmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        Spacer(Modifier.width(4.dp))
    }
}

@Composable
private fun Thumbnail(card: ClipCard) {
    val path = card.thumbnailPath ?: card.imagePath
    val bitmap = rememberThumbnail(path)
    val ratio = if (card.imageWidth > 0u && card.imageHeight > 0u) {
        (card.imageWidth.toFloat() / card.imageHeight.toFloat()).coerceIn(0.5f, 2f)
    } else {
        1f
    }
    val modifier = Modifier
        .fillMaxWidth()
        .aspectRatio(ratio)
        .clip(RoundedCornerShape(10.dp))
    if (bitmap != null) {
        Image(bitmap, contentDescription = card.title, modifier = modifier, contentScale = ContentScale.Crop)
    } else {
        Box(modifier.background(MaterialTheme.colorScheme.surfaceContainerHighest))
    }
}

/** Decoded thumbnails, bounded by bytes so a long grid can't exhaust memory. */
private object ThumbnailCache : LruCache<String, ImageBitmap>(24 * 1024 * 1024) {
    override fun sizeOf(key: String, value: ImageBitmap): Int = value.width * value.height * 4
}

@Composable
private fun rememberThumbnail(path: String?): ImageBitmap? {
    val bitmap by produceState(initialValue = path?.let { ThumbnailCache.get(it) }, path) {
        if (path == null || value != null) return@produceState
        value = withContext(Dispatchers.IO) {
            BitmapFactory.decodeFile(path)?.asImageBitmap()?.also { ThumbnailCache.put(path, it) }
        }
    }
    return bitmap
}
