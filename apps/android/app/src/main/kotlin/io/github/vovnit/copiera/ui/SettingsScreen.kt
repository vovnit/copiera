package io.github.vovnit.copiera.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.clearText
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedSecureTextField
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.SecureFlagPolicy
import androidx.fragment.app.FragmentActivity
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.vovnit.copiera.BuildConfig
import io.github.vovnit.copiera.R
import io.github.vovnit.copiera.core.RemoteState
import io.github.vovnit.copiera.core.Retention
import io.github.vovnit.copiera.core.SyncPhase
import io.github.vovnit.copiera.core.SyncProvider
import io.github.vovnit.copiera.core.VaultState
import io.github.vovnit.copiera.core.coreVersion
import io.github.vovnit.copiera.data.BiometricUnlock
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch

private enum class Choice { RETENTION, MAX_ITEMS, AUTO_LOCK, UNPROTECTED_TTL }
private enum class Confirm { CLEAR_HISTORY, RESET_VAULT, DISCONNECT_SYNC }

@Composable
fun SettingsScreen(vm: AppViewModel, onAddTile: (() -> Unit)?, modifier: Modifier = Modifier) {
    val settings by vm.settings.collectAsStateWithLifecycle()
    val vault by vm.vault.collectAsStateWithLifecycle()
    val sync by vm.sync.collectAsStateWithLifecycle()
    val context = LocalContext.current
    val activity = context as FragmentActivity
    val scope = rememberCoroutineScope()

    var choice by remember { mutableStateOf<Choice?>(null) }
    var confirm by remember { mutableStateOf<Confirm?>(null) }
    var passcode by remember { mutableStateOf<PasscodeMode?>(null) }
    var passphrase by remember { mutableStateOf<RemoteState?>(null) }
    var biometric by remember { mutableStateOf(BiometricUnlock.isEnabled(context)) }

    LazyColumn(modifier.fillMaxWidth()) {
        section(R.string.section_capture) {
            SwitchRow(R.string.capture_on_open, R.string.capture_on_open_summary, settings.captureEnabled) { on ->
                vm.updateSettings { it.copy(captureEnabled = on) }
            }
            SwitchRow(R.string.ignore_concealed, R.string.ignore_concealed_summary, settings.ignoreConcealed) { on ->
                vm.updateSettings { it.copy(ignoreConcealed = on) }
            }
            if (onAddTile != null) ClickRow(R.string.add_tile, stringResource(R.string.add_tile_summary), onClick = onAddTile)
        }

        section(R.string.section_history) {
            ClickRow(R.string.keep_history, stringResource(settings.retention.label)) { choice = Choice.RETENTION }
            ClickRow(R.string.max_items, maxItemsLabel(settings.maxItems)) { choice = Choice.MAX_ITEMS }
            ClickRow(R.string.clear_history, stringResource(R.string.clear_history_summary)) { confirm = Confirm.CLEAR_HISTORY }
        }

        section(R.string.section_privacy) {
            SwitchRow(R.string.detect_sensitive, R.string.detect_sensitive_summary, settings.detectSensitive) { on ->
                vm.updateSettings { it.copy(detectSensitive = on) }
            }
            when (vault.state) {
                VaultState.NOT_SET_UP -> {
                    ClickRow(R.string.set_up_passcode, stringResource(R.string.set_up_passcode_summary)) {
                        passcode = PasscodeMode.SETUP
                    }
                    ClickRow(
                        R.string.unprotected_ttl,
                        minutesLabel(settings.unprotectedSensitiveTtlMinutes),
                    ) { choice = Choice.UNPROTECTED_TTL }
                }
                else -> {
                    ClickRow(R.string.change_passcode, null) { passcode = PasscodeMode.CHANGE }
                    if (vault.state == VaultState.UNLOCKED) ClickRow(R.string.lock_now, null) { vm.lock() }
                    if (BiometricUnlock.available(context)) {
                        SwitchRow(R.string.biometric_unlock, R.string.biometric_unlock_summary, biometric) { on ->
                            if (on) {
                                if (vm.isLocked) {
                                    vm.requestUnlockThen { scope.launch { biometric = enableBiometric(activity, vm) } }
                                } else {
                                    scope.launch { biometric = enableBiometric(activity, vm) }
                                }
                            } else {
                                BiometricUnlock.disable(context, vm.engine)
                                biometric = false
                            }
                        }
                    }
                    ClickRow(R.string.auto_lock, minutesLabel(settings.autoLockMinutes, R.string.auto_lock_never)) {
                        choice = Choice.AUTO_LOCK
                    }
                    ClickRow(R.string.reset_passcode, stringResource(R.string.reset_passcode_summary)) {
                        confirm = Confirm.RESET_VAULT
                    }
                }
            }
        }

        section(R.string.section_sync) {
            SyncSection(
                vm = vm,
                provider = settings.sync.provider,
                url = settings.sync.webdavUrl.orEmpty(),
                username = settings.sync.webdavUsername.orEmpty(),
                status = when (sync.phase) {
                    SyncPhase.DISABLED -> null
                    SyncPhase.SYNCING -> stringResource(R.string.sync_syncing)
                    SyncPhase.NEEDS_PASSPHRASE -> stringResource(R.string.sync_needs_passphrase)
                    SyncPhase.ERROR -> sync.lastError ?: stringResource(R.string.sync_failed)
                    SyncPhase.IDLE -> sync.lastSuccessAt?.let { stringResource(R.string.sync_last, relativeTime(it)) }
                },
                onNeedsPassphrase = { passphrase = it },
                onDisconnect = { confirm = Confirm.DISCONNECT_SYNC },
            )
            if (settings.sync.provider != SyncProvider.NONE) {
                SwitchRow(R.string.sync_images, null, settings.sync.syncImages) { on ->
                    vm.updateSettings { it.copy(sync = it.sync.copy(syncImages = on)) }
                }
                SwitchRow(R.string.sync_sensitive, R.string.sync_sensitive_summary, settings.sync.syncSensitive) { on ->
                    vm.updateSettings { it.copy(sync = it.sync.copy(syncSensitive = on)) }
                }
            }
        }

        section(R.string.section_about) {
            ListItem(supportingContent = { Text(stringResource(R.string.version, BuildConfig.VERSION_NAME, coreVersion())) }) {
                Text(stringResource(R.string.app_name))
            }
        }
    }

    when (choice) {
        Choice.RETENTION -> ChoiceDialog(
            title = R.string.keep_history,
            options = Retention.entries,
            selected = settings.retention,
            label = { stringResource(it.label) },
            onSelect = { value -> vm.updateSettings { it.copy(retention = value) } },
            onDismiss = { choice = null },
        )
        Choice.MAX_ITEMS -> ChoiceDialog(
            title = R.string.max_items,
            options = listOf(500u, 1_000u, 5_000u, 20_000u, 0u),
            selected = settings.maxItems,
            label = { maxItemsLabel(it) },
            onSelect = { value -> vm.updateSettings { it.copy(maxItems = value) } },
            onDismiss = { choice = null },
        )
        Choice.AUTO_LOCK -> ChoiceDialog(
            title = R.string.auto_lock,
            options = listOf(1u, 5u, 15u, 60u, 0u),
            selected = settings.autoLockMinutes,
            label = { minutesLabel(it, R.string.auto_lock_never) },
            onSelect = { value -> vm.updateSettings { it.copy(autoLockMinutes = value) } },
            onDismiss = { choice = null },
        )
        Choice.UNPROTECTED_TTL -> ChoiceDialog(
            title = R.string.unprotected_ttl,
            // Without a passcode there's nothing to encrypt with, so sensitive items expire instead.
            options = listOf(5u, 60u, 1_440u, 10_080u),
            selected = settings.unprotectedSensitiveTtlMinutes,
            label = { minutesLabel(it) },
            onSelect = { value -> vm.updateSettings { it.copy(unprotectedSensitiveTtlMinutes = value) } },
            onDismiss = { choice = null },
        )
        null -> Unit
    }

    confirm?.let { which ->
        val (title, body, action) = when (which) {
            Confirm.CLEAR_HISTORY -> Triple(R.string.clear_history_confirm, R.string.clear_history_body, R.string.clear)
            Confirm.RESET_VAULT -> Triple(R.string.reset_passcode_confirm, R.string.reset_passcode_body, R.string.reset)
            Confirm.DISCONNECT_SYNC -> Triple(R.string.disconnect_confirm, R.string.disconnect_body, R.string.disconnect)
        }
        AlertDialog(
            onDismissRequest = { confirm = null },
            title = { Text(stringResource(title)) },
            text = { Text(stringResource(body)) },
            confirmButton = {
                TextButton(onClick = {
                    confirm = null
                    when (which) {
                        Confirm.CLEAR_HISTORY -> vm.clearHistory()
                        Confirm.RESET_VAULT -> {
                            BiometricUnlock.disable(context, vm.engine)
                            biometric = false
                            vm.resetVault()
                        }
                        Confirm.DISCONNECT_SYNC -> vm.disconnectSync()
                    }
                }) { Text(stringResource(action), color = MaterialTheme.colorScheme.error) }
            },
            dismissButton = { TextButton(onClick = { confirm = null }) { Text(stringResource(R.string.cancel)) } },
        )
    }

    passcode?.let { mode -> PasscodeDialog(vm, mode, onDone = { passcode = null }) }
    passphrase?.let { remote -> SyncPassphraseDialog(vm, remote, onDone = { passphrase = null }) }
}

private suspend fun enableBiometric(activity: FragmentActivity, vm: AppViewModel): Boolean =
    runCatching { BiometricUnlock.enable(activity, vm.engine) }.getOrDefault(false).also { vm.refreshVault() }

// ----- Sync ------------------------------------------------------------------------------------

@Composable
private fun SyncSection(
    vm: AppViewModel,
    provider: SyncProvider,
    url: String,
    username: String,
    status: String?,
    onNeedsPassphrase: (RemoteState) -> Unit,
    onDisconnect: () -> Unit,
) {
    // iCloud and plain folders aren't reachable from Android; WebDAV covers Nextcloud, Synology, …
    var editingUrl by rememberSaveable(url) { mutableStateOf(url) }
    var editingUser by rememberSaveable(username) { mutableStateOf(username) }
    val password = rememberTextFieldState()
    val webdav = provider == SyncProvider.WEB_DAV

    Column(Modifier.padding(horizontal = 16.dp, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(
            stringResource(R.string.sync_summary),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
            val options = listOf(SyncProvider.NONE to R.string.sync_off, SyncProvider.WEB_DAV to R.string.sync_webdav)
            options.forEachIndexed { index, (value, label) ->
                SegmentedButton(
                    selected = provider == value || (value == SyncProvider.NONE && !webdav),
                    onClick = {
                        if (value == SyncProvider.NONE && webdav) onDisconnect()
                        if (value == SyncProvider.WEB_DAV && !webdav) {
                            vm.updateSettings { it.copy(sync = it.sync.copy(provider = SyncProvider.WEB_DAV)) }
                        }
                    },
                    shape = SegmentedButtonDefaults.itemShape(index, options.size),
                ) { Text(stringResource(label)) }
            }
        }
        if (webdav) {
            OutlinedTextField(
                editingUrl,
                { editingUrl = it.trim() },
                label = { Text(stringResource(R.string.webdav_url)) },
                placeholder = { Text("https://cloud.example.com/remote.php/dav/files/me/Copiera") },
                singleLine = true,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
                modifier = Modifier.fillMaxWidth(),
            )
            OutlinedTextField(
                editingUser,
                { editingUser = it.trim() },
                label = { Text(stringResource(R.string.webdav_username)) },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )
            SecretField(password, R.string.webdav_password, supportingText = stringResource(R.string.webdav_password_summary))
            status?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant) }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                Button(
                    enabled = editingUrl.startsWith("https://") || editingUrl.startsWith("http://"),
                    onClick = {
                        if (editingUrl != url || editingUser != username) {
                            vm.updateSettings {
                                it.copy(sync = it.sync.copy(webdavUrl = editingUrl, webdavUsername = editingUser.ifBlank { null }))
                            }
                        }
                        if (password.text.isNotEmpty()) {
                            vm.setWebDavPassword(password.text.toString())
                            password.clearText()
                        }
                        vm.syncNow(onNeedsPassphrase)
                    },
                ) { Text(stringResource(R.string.sync_now)) }
                OutlinedButton(onClick = onDisconnect) { Text(stringResource(R.string.disconnect)) }
            }
        }
    }
}

@Composable
private fun SyncPassphraseDialog(vm: AppViewModel, remote: RemoteState, onDone: () -> Unit) {
    val creating = remote == RemoteState.EMPTY
    val first = rememberTextFieldState()
    val second = rememberTextFieldState()
    var error by remember { mutableStateOf<String?>(null) }
    ClearOnEdit(first, second) { error = null }
    var busy by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val mismatch = stringResource(R.string.passcodes_differ)

    AlertDialog(
        onDismissRequest = onDone,
        properties = DialogProperties(securePolicy = SecureFlagPolicy.SecureOn),
        title = { Text(stringResource(if (creating) R.string.passphrase_create else R.string.passphrase_enter)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(stringResource(if (creating) R.string.passphrase_create_body else R.string.passphrase_enter_body))
                SecretField(first, R.string.passphrase)
                if (creating) SecretField(second, R.string.passphrase_repeat)
                error?.let { Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall) }
            }
        },
        confirmButton = {
            TextButton(
                enabled = !busy && first.text.length >= 8,
                onClick = {
                    if (creating && first.text.toString() != second.text.toString()) {
                        error = mismatch
                        return@TextButton
                    }
                    busy = true
                    scope.launch {
                        error = vm.setSyncPassphrase(first.text.toString())
                        busy = false
                        if (error == null) onDone()
                    }
                },
            ) { Text(stringResource(R.string.continue_action)) }
        },
        dismissButton = { TextButton(onClick = onDone) { Text(stringResource(R.string.cancel)) } },
    )
}

// ----- Passcode --------------------------------------------------------------------------------

enum class PasscodeMode { SETUP, CHANGE }

@Composable
fun PasscodeDialog(vm: AppViewModel, mode: PasscodeMode, onDone: () -> Unit) {
    val current = rememberTextFieldState()
    val first = rememberTextFieldState()
    val second = rememberTextFieldState()
    var error by remember { mutableStateOf<String?>(null) }
    ClearOnEdit(current, first, second) { error = null }
    var busy by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val mismatch = stringResource(R.string.passcodes_differ)

    AlertDialog(
        onDismissRequest = onDone,
        properties = DialogProperties(securePolicy = SecureFlagPolicy.SecureOn),
        title = { Text(stringResource(if (mode == PasscodeMode.SETUP) R.string.set_up_passcode else R.string.change_passcode)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                if (mode == PasscodeMode.SETUP) Text(stringResource(R.string.passcode_setup_body))
                if (mode == PasscodeMode.CHANGE) {
                    SecretField(current, R.string.current_passcode)
                }
                SecretField(first, R.string.new_passcode)
                SecretField(second, R.string.repeat_passcode)
                error?.let { Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall) }
            }
        },
        confirmButton = {
            TextButton(
                enabled = !busy && first.text.length >= 6 && (mode == PasscodeMode.SETUP || current.text.isNotEmpty()),
                onClick = {
                    if (first.text.toString() != second.text.toString()) {
                        error = mismatch
                        return@TextButton
                    }
                    busy = true
                    scope.launch {
                        error = when (mode) {
                            PasscodeMode.SETUP -> vm.setUpPasscode(first.text.toString())
                            PasscodeMode.CHANGE -> vm.changePasscode(current.text.toString(), first.text.toString())
                        }
                        busy = false
                        if (error == null) onDone()
                    }
                },
            ) { Text(stringResource(R.string.save)) }
        },
        dismissButton = { TextButton(onClick = onDone) { Text(stringResource(R.string.cancel)) } },
    )
}

/** Password-style field: obscured, no autocorrect or suggestions, excluded from autofill saving. */
@Composable
fun SecretField(
    state: TextFieldState,
    label: Int,
    modifier: Modifier = Modifier,
    supportingText: String? = null,
    isError: Boolean = false,
    onDone: (() -> Unit)? = null,
) {
    OutlinedSecureTextField(
        state = state,
        label = { Text(stringResource(label)) },
        supportingText = supportingText?.let { { Text(it) } },
        isError = isError,
        keyboardOptions = KeyboardOptions(
            keyboardType = KeyboardType.Password,
            imeAction = if (onDone != null) ImeAction.Done else ImeAction.Next,
        ),
        onKeyboardAction = onDone?.let { done -> { done() } },
        modifier = modifier.fillMaxWidth(),
    )
}

/** Calls [onEdit] whenever the user changes any of [states] (not on first composition). */
@Composable
fun ClearOnEdit(vararg states: TextFieldState, onEdit: () -> Unit) {
    LaunchedEffect(*states) {
        snapshotFlow { states.joinToString("\u0000") { it.text.toString() } }.drop(1).collect { onEdit() }
    }
}

// ----- Building blocks -------------------------------------------------------------------------

private fun LazyListScope.section(title: Int, content: @Composable () -> Unit) {
    item(key = title) {
        Column {
            Text(
                stringResource(title),
                style = MaterialTheme.typography.titleSmall,
                color = MaterialTheme.colorScheme.primary,
                modifier = Modifier.padding(start = 16.dp, end = 16.dp, top = 24.dp, bottom = 4.dp),
            )
            content()
        }
    }
}

@Composable
private fun SwitchRow(title: Int, summary: Int?, checked: Boolean, onChange: (Boolean) -> Unit) {
    ListItem(
        checked = checked,
        onCheckedChange = onChange,
        supportingContent = summary?.let { { Text(stringResource(it)) } },
        trailingContent = { Switch(checked = checked, onCheckedChange = null) },
    ) { Text(stringResource(title)) }
}

@Composable
private fun ClickRow(title: Int, summary: String?, onClick: () -> Unit) {
    ListItem(onClick = onClick, supportingContent = summary?.let { { Text(it) } }) { Text(stringResource(title)) }
}

@Composable
private fun <T> ChoiceDialog(
    title: Int,
    options: List<T>,
    selected: T,
    label: @Composable (T) -> String,
    onSelect: (T) -> Unit,
    onDismiss: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(title)) },
        text = {
            Column(Modifier.selectableGroup()) {
                options.forEach { option ->
                    Row(
                        Modifier
                            .fillMaxWidth()
                            .selectable(
                                selected = option == selected,
                                role = Role.RadioButton,
                                onClick = {
                                    onSelect(option)
                                    onDismiss()
                                },
                            )
                            .padding(vertical = 12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        RadioButton(selected = option == selected, onClick = null)
                        Text(label(option), modifier = Modifier.padding(start = 16.dp))
                    }
                }
            }
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.cancel)) } },
    )
}

@Composable
private fun maxItemsLabel(value: UInt): String =
    if (value == 0u) stringResource(R.string.unlimited) else pluralStringResource(R.plurals.items, value.toInt(), value.toInt())

@Composable
private fun minutesLabel(value: UInt, zero: Int = R.string.auto_lock_never): String = when {
    value == 0u -> stringResource(zero)
    value % 1_440u == 0u -> pluralStringResource(R.plurals.days, (value / 1_440u).toInt(), (value / 1_440u).toInt())
    value % 60u == 0u -> pluralStringResource(R.plurals.hours, (value / 60u).toInt(), (value / 60u).toInt())
    else -> pluralStringResource(R.plurals.minutes, value.toInt(), value.toInt())
}
