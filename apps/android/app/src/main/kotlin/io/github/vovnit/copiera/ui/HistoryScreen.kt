package io.github.vovnit.copiera.ui

import android.content.Intent
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.staggeredgrid.LazyVerticalStaggeredGrid
import androidx.compose.foundation.lazy.staggeredgrid.StaggeredGridCells
import androidx.compose.foundation.lazy.staggeredgrid.items
import androidx.compose.foundation.lazy.staggeredgrid.rememberLazyStaggeredGridState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.ContentPaste
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedCard
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.SecureFlagPolicy
import androidx.core.content.FileProvider
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.vovnit.copiera.R
import io.github.vovnit.copiera.core.Category
import io.github.vovnit.copiera.core.ClipCard
import io.github.vovnit.copiera.core.ClipContent
import io.github.vovnit.copiera.core.VaultState
import java.io.File
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.launch

@Composable
fun HistoryScreen(vm: AppViewModel, onAddTile: (() -> Unit)?, modifier: Modifier = Modifier) {
    val cards by vm.cards.collectAsStateWithLifecycle()
    val vault by vm.vault.collectAsStateWithLifecycle()
    val search by vm.search.collectAsStateWithLifecycle()
    val filter by vm.filter.collectAsStateWithLifecycle()
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var viewing by remember { mutableStateOf<Pair<ClipCard, ClipContent>?>(null) }
    val gridState = rememberLazyStaggeredGridState()
    val uiPrefs = remember { UiPrefs(context) }
    var showTip by remember { mutableStateOf(!uiPrefs.captureTipDismissed) }
    var offerDismissed by remember { mutableStateOf(uiPrefs.passcodeOfferDismissed) }
    var settingUpPasscode by remember { mutableStateOf(false) }
    // Offered once, when the first sensitive item shows up and nothing protects it yet.
    val showPasscodeOffer = !offerDismissed && vault.state == VaultState.NOT_SET_UP && cards.any { it.sensitive != null }

    // Page in more history as the user nears the end of what's loaded.
    LaunchedEffect(gridState, cards.size) {
        snapshotFlow { gridState.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0 }
            .distinctUntilChanged()
            .collect { last -> if (cards.isNotEmpty() && last >= cards.size - 30) vm.loadMore() }
    }

    fun withContent(card: ClipCard, block: (ClipContent) -> Unit) {
        if (card.locked) {
            vm.requestUnlockThen { withContent(card, block) }
            return
        }
        scope.launch { vm.contentOrNull(card)?.let(block) }
    }

    fun perform(card: ClipCard, action: CardAction) {
        when (action) {
            CardAction.COPY -> vm.copy(card)
            CardAction.COPY_PLAIN -> vm.copy(card, plainText = true)
            CardAction.VIEW -> withContent(card) { viewing = card to it }
            CardAction.SHARE -> withContent(card) { content -> share(context, content) }
            CardAction.PIN -> vm.togglePin(card)
            CardAction.SNIPPET -> vm.saveAsSnippet(card)
            CardAction.SENSITIVE -> vm.toggleSensitive(card)
            CardAction.DELETE -> vm.delete(card)
        }
    }

    Column(modifier.fillMaxSize()) {
        SearchField(search, vm::setSearch, Modifier.padding(horizontal = 16.dp, vertical = 8.dp))
        LazyRow(
            contentPadding = PaddingValues(horizontal = 16.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            items(HistoryFilter.entries) { option ->
                FilterChip(
                    selected = option == filter,
                    onClick = { vm.setFilter(if (option == filter) HistoryFilter.ALL else option) },
                    label = { Text(stringResource(option.label)) },
                )
            }
        }
        if (showTip) {
            CaptureTip(
                onDismiss = {
                    uiPrefs.captureTipDismissed = true
                    showTip = false
                },
                onAddTile = onAddTile?.let { add -> { add(); showTip = false } },
                modifier = Modifier.padding(16.dp, 8.dp),
            )
        }
        if (showPasscodeOffer) {
            PasscodeOffer(
                ttlMinutes = vm.settings.collectAsStateWithLifecycle().value.unprotectedSensitiveTtlMinutes,
                onSetUp = { settingUpPasscode = true },
                onDismiss = {
                    uiPrefs.passcodeOfferDismissed = true
                    offerDismissed = true
                },
                modifier = Modifier.padding(16.dp, 8.dp),
            )
        }

        if (cards.isEmpty()) {
            EmptyHistory(searching = search.isNotBlank() || filter != HistoryFilter.ALL)
        } else {
            LazyVerticalStaggeredGrid(
                columns = StaggeredGridCells.Adaptive(160.dp),
                state = gridState,
                contentPadding = PaddingValues(16.dp, 8.dp, 16.dp, 24.dp),
                verticalItemSpacing = 8.dp,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                modifier = Modifier.fillMaxSize(),
            ) {
                items(cards, key = { it.id }, contentType = { it.category }) { card ->
                    ClipCardItem(card, onAction = { perform(card, it) }, modifier = Modifier.animateItem())
                }
            }
        }
    }

    viewing?.let { (card, content) -> ContentDialog(card, content, onCopy = { vm.copy(card) }, onDismiss = { viewing = null }) }
    if (settingUpPasscode) PasscodeDialog(vm, PasscodeMode.SETUP, onDone = { settingUpPasscode = false })
}

@Composable
private fun PasscodeOffer(ttlMinutes: UInt, onSetUp: () -> Unit, onDismiss: () -> Unit, modifier: Modifier = Modifier) {
    OutlinedCard(modifier.fillMaxWidth()) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Icon(Icons.Outlined.Lock, contentDescription = null, tint = MaterialTheme.colorScheme.primary)
                Text(stringResource(R.string.passcode_offer_title), style = MaterialTheme.typography.titleSmall)
            }
            Text(
                pluralStringResource(R.plurals.passcode_offer_body, ttlMinutes.toInt(), ttlMinutes.toInt()),
                style = MaterialTheme.typography.bodyMedium,
            )
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                TextButton(onClick = onDismiss) { Text(stringResource(R.string.not_now)) }
                TextButton(onClick = onSetUp) { Text(stringResource(R.string.set_up_passcode)) }
            }
        }
    }
}

@Composable
private fun SearchField(value: String, onChange: (String) -> Unit, modifier: Modifier = Modifier) {
    TextField(
        value = value,
        onValueChange = onChange,
        modifier = modifier.fillMaxWidth(),
        placeholder = { Text(stringResource(R.string.search_history)) },
        leadingIcon = { Icon(Icons.Outlined.Search, contentDescription = null) },
        trailingIcon = {
            if (value.isNotEmpty()) {
                IconButton(onClick = { onChange("") }) {
                    Icon(Icons.Outlined.Close, contentDescription = stringResource(R.string.clear_search))
                }
            }
        },
        singleLine = true,
        shape = CircleShape,
        colors = TextFieldDefaults.colors(
            focusedIndicatorColor = Color.Transparent,
            unfocusedIndicatorColor = Color.Transparent,
        ),
    )
}

/** Android only lets the focused app read the clipboard, so explain the other ways in once. */
@Composable
private fun CaptureTip(onDismiss: () -> Unit, onAddTile: (() -> Unit)?, modifier: Modifier = Modifier) {
    OutlinedCard(modifier.fillMaxWidth()) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Icon(Icons.Outlined.ContentPaste, contentDescription = null, tint = MaterialTheme.colorScheme.primary)
                Text(stringResource(R.string.tip_title), style = MaterialTheme.typography.titleSmall)
            }
            Text(stringResource(R.string.tip_body), style = MaterialTheme.typography.bodyMedium)
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                TextButton(onClick = onDismiss) { Text(stringResource(R.string.got_it)) }
                if (onAddTile != null) TextButton(onClick = onAddTile) { Text(stringResource(R.string.add_tile)) }
            }
        }
    }
}

@Composable
private fun EmptyHistory(searching: Boolean) {
    Box(Modifier.fillMaxSize().padding(32.dp), contentAlignment = Alignment.Center) {
        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Icon(
                if (searching) Icons.Outlined.Search else Icons.Outlined.ContentPaste,
                contentDescription = null,
                modifier = Modifier.size(48.dp),
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Text(
                stringResource(if (searching) R.string.no_results else R.string.empty_history_title),
                style = MaterialTheme.typography.titleMedium,
            )
            if (!searching) {
                Text(
                    stringResource(R.string.empty_history_body),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    textAlign = TextAlign.Center,
                )
            }
        }
    }
}

/** Full text of an item, selectable. Sensitive content is kept out of screenshots and recents. */
@Composable
private fun ContentDialog(card: ClipCard, content: ClipContent, onCopy: () -> Unit, onDismiss: () -> Unit) {
    AlertDialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(
            securePolicy = if (card.sensitive != null) SecureFlagPolicy.SecureOn else SecureFlagPolicy.Inherit,
        ),
        icon = if (card.sensitive != null) {
            { Icon(Icons.Outlined.Lock, contentDescription = null) }
        } else {
            null
        },
        title = { Text(card.title ?: stringResource(card.sensitive?.label ?: card.category.label)) },
        text = {
            SelectionContainer(Modifier.verticalScroll(rememberScrollState())) {
                Text(
                    content.text ?: content.files.joinToString("\n"),
                    style = if (card.category == Category.CODE || card.sensitive != null) {
                        MaterialTheme.typography.bodyMedium.copy(fontFamily = FontFamily.Monospace)
                    } else {
                        MaterialTheme.typography.bodyMedium
                    },
                )
            }
        },
        confirmButton = {
            TextButton(onClick = { onCopy(); onDismiss() }) { Text(stringResource(R.string.action_copy)) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.close)) } },
    )
}

private fun share(context: android.content.Context, content: ClipContent) {
    val intent = Intent(Intent.ACTION_SEND)
    val image = content.imagePath
    if (image != null && content.text == null) {
        val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", File(image))
        intent.setType("image/png").putExtra(Intent.EXTRA_STREAM, uri).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    } else {
        intent.setType("text/plain").putExtra(Intent.EXTRA_TEXT, content.text ?: content.files.joinToString("\n"))
    }
    context.startActivity(Intent.createChooser(intent, null))
}
