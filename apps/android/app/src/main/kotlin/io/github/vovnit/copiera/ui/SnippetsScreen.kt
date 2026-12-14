package io.github.vovnit.copiera.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.TextSnippet
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.Edit
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExtendedFloatingActionButton
import androidx.compose.material3.Icon
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.vovnit.copiera.R
import io.github.vovnit.copiera.core.Snippet
import io.github.vovnit.copiera.core.SnippetDraft

/** Saved snippets. Tap copies the expanded text ({date}, {clipboard}, … filled in). */
@Composable
fun SnippetsScreen(vm: AppViewModel, modifier: Modifier = Modifier) {
    val snippets by vm.snippets.collectAsStateWithLifecycle()
    var editing by remember { mutableStateOf<SnippetDraft?>(null) }

    Scaffold(
        modifier = modifier,
        contentWindowInsets = androidx.compose.foundation.layout.WindowInsets(0),
        floatingActionButton = {
            ExtendedFloatingActionButton(
                onClick = { editing = SnippetDraft(title = "", body = "") },
                icon = { Icon(Icons.Outlined.Add, contentDescription = null) },
                text = { Text(stringResource(R.string.new_snippet)) },
            )
        },
    ) { padding ->
        if (snippets.isEmpty()) {
            Box(Modifier.fillMaxSize().padding(padding).padding(32.dp), contentAlignment = Alignment.Center) {
                Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Icon(
                        Icons.AutoMirrored.Outlined.TextSnippet,
                        contentDescription = null,
                        modifier = Modifier.size(48.dp),
                        tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Text(stringResource(R.string.empty_snippets_title), style = MaterialTheme.typography.titleMedium)
                    Text(
                        stringResource(R.string.empty_snippets_body),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        textAlign = TextAlign.Center,
                    )
                }
            }
        } else {
            LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 96.dp, top = padding.calculateTopPadding())) {
                items(snippets, key = { it.id }) { snippet ->
                    SnippetRow(
                        snippet,
                        onCopy = { vm.copySnippet(snippet) },
                        onEdit = {
                            editing = SnippetDraft(snippet.id, snippet.title, snippet.body, snippet.keyword, snippet.folder)
                        },
                        onDelete = { vm.deleteSnippet(snippet) },
                        modifier = Modifier.animateItem(),
                    )
                }
            }
        }
    }

    editing?.let { draft ->
        SnippetEditor(
            draft,
            onSave = {
                vm.saveSnippet(it)
                editing = null
            },
            onDismiss = { editing = null },
        )
    }
}

@Composable
private fun SnippetRow(snippet: Snippet, onCopy: () -> Unit, onEdit: () -> Unit, onDelete: () -> Unit, modifier: Modifier) {
    var menu by remember { mutableStateOf(false) }
    Box(modifier) {
        ListItem(
            onClick = onCopy,
            onLongClick = { menu = true },
            onLongClickLabel = stringResource(R.string.more_actions),
            supportingContent = { Text(snippet.body, maxLines = 2, overflow = TextOverflow.Ellipsis) },
            trailingContent = snippet.keyword?.let { keyword -> { Text(keyword, style = MaterialTheme.typography.labelMedium) } },
        ) { Text(snippet.title, maxLines = 1, overflow = TextOverflow.Ellipsis) }
        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
            DropdownMenuItem(
                text = { Text(stringResource(R.string.action_copy)) },
                leadingIcon = { Icon(Icons.Outlined.ContentCopy, null) },
                onClick = { menu = false; onCopy() },
            )
            DropdownMenuItem(
                text = { Text(stringResource(R.string.action_edit)) },
                leadingIcon = { Icon(Icons.Outlined.Edit, null) },
                onClick = { menu = false; onEdit() },
            )
            DropdownMenuItem(
                text = { Text(stringResource(R.string.action_delete)) },
                leadingIcon = { Icon(Icons.Outlined.Delete, null) },
                onClick = { menu = false; onDelete() },
            )
        }
    }
}

@Composable
private fun SnippetEditor(draft: SnippetDraft, onSave: (SnippetDraft) -> Unit, onDismiss: () -> Unit) {
    var title by rememberSaveable { mutableStateOf(draft.title) }
    var body by rememberSaveable { mutableStateOf(draft.body) }
    var keyword by rememberSaveable { mutableStateOf(draft.keyword.orEmpty()) }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(if (draft.id == null) R.string.new_snippet else R.string.edit_snippet)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(
                    title,
                    { title = it },
                    label = { Text(stringResource(R.string.snippet_title)) },
                    singleLine = true,
                    keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    body,
                    { body = it },
                    label = { Text(stringResource(R.string.snippet_body)) },
                    minLines = 4,
                    maxLines = 10,
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    keyword,
                    { keyword = it.trim() },
                    label = { Text(stringResource(R.string.snippet_keyword)) },
                    supportingText = { Text(stringResource(R.string.snippet_placeholders)) },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        },
        confirmButton = {
            TextButton(
                enabled = body.isNotBlank(),
                onClick = {
                    onSave(
                        draft.copy(
                            title = title.ifBlank { body.lineSequence().first().take(40) },
                            body = body,
                            keyword = keyword.ifBlank { null },
                        ),
                    )
                },
            ) { Text(stringResource(R.string.save)) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.cancel)) } },
    )
}

