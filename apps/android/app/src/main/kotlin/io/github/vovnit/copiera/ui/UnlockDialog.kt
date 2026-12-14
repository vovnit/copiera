package io.github.vovnit.copiera.ui

import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.text.input.selectAll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Fingerprint
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.SecureFlagPolicy
import androidx.fragment.app.FragmentActivity
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.vovnit.copiera.R
import io.github.vovnit.copiera.data.BiometricUnlock
import kotlinx.coroutines.launch

/**
 * Asks for the vault passcode. With biometric unlock on, the system prompt opens first and
 * the passcode field stays as the fallback.
 */
@Composable
fun UnlockDialog(vm: AppViewModel, onDismiss: () -> Unit) {
    val activity = LocalActivity.current as FragmentActivity
    val vault by vm.vault.collectAsStateWithLifecycle()
    val scope = rememberCoroutineScope()
    val passcode = rememberTextFieldState()
    var error by remember { mutableStateOf<String?>(null) }
    ClearOnEdit(passcode) { error = null }
    var busy by remember { mutableStateOf(false) }
    val focus = remember { FocusRequester() }
    val biometric = vault.deviceUnlockEnabled && BiometricUnlock.isEnabled(activity)

    fun tryBiometric() {
        scope.launch {
            if (BiometricUnlock.unlock(activity, vm.engine)) vm.unlocked() else focus.requestFocus()
        }
    }

    fun submit() {
        if (passcode.text.isEmpty() || busy) return
        busy = true
        scope.launch {
            val failure = vm.unlock(passcode.text.toString())
            busy = false
            if (failure == null) {
                vm.unlocked()
            } else {
                passcode.edit { selectAll() } // typing again replaces it
                error = failure
            }
        }
    }

    LaunchedEffect(Unit) { if (biometric) tryBiometric() else focus.requestFocus() }

    AlertDialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(securePolicy = SecureFlagPolicy.SecureOn),
        icon = { Icon(Icons.Outlined.Lock, contentDescription = null) },
        title = { Text(stringResource(R.string.unlock_title)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(stringResource(R.string.unlock_body))
                SecretField(
                    passcode,
                    R.string.passcode,
                    modifier = Modifier.focusRequester(focus),
                    supportingText = error,
                    isError = error != null,
                    onDone = ::submit,
                )
                if (vault.retryAfterSecs > 0u) {
                    Text(
                        stringResource(R.string.error_rate_limited, vault.retryAfterSecs.toLong()),
                        color = MaterialTheme.colorScheme.error,
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
            }
        },
        confirmButton = {
            TextButton(enabled = passcode.text.isNotEmpty() && !busy, onClick = ::submit) { Text(stringResource(R.string.unlock)) }
        },
        dismissButton = {
            if (biometric) {
                TextButton(onClick = ::tryBiometric) {
                    Icon(Icons.Outlined.Fingerprint, contentDescription = null)
                    Text(stringResource(R.string.use_biometrics))
                }
            } else {
                TextButton(onClick = onDismiss) { Text(stringResource(R.string.cancel)) }
            }
        },
    )
}

