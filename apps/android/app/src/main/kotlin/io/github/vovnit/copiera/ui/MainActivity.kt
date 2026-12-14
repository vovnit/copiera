package io.github.vovnit.copiera.ui

import android.app.StatusBarManager
import android.content.ComponentName
import android.graphics.drawable.Icon
import android.os.Build
import android.os.Bundle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.TextSnippet
import androidx.compose.material.icons.outlined.History
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.fragment.app.FragmentActivity
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.vovnit.copiera.R
import io.github.vovnit.copiera.capture.CaptureTileService

/** The only window: history grid, snippets and settings in a bottom navigation bar. */
class MainActivity : FragmentActivity() {
    private val vm: AppViewModel by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        // Clipboard history shouldn't show up in the recent-apps thumbnails.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) setRecentsScreenshotEnabled(false)
        val addTile = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) ::requestTile else null
        setContent { CopieraTheme { CopieraRoot(vm, addTile) } }
    }

    override fun onResume() {
        super.onResume()
        vm.runMaintenance() // retention, auto-lock, expiring unprotected secrets
    }

    /** Android hands the clipboard only to the focused app, so this is the moment to save it. */
    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus && vm.settings.value.captureEnabled) vm.captureClipboardIfNew()
    }

    private fun requestTile() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return
        getSystemService(StatusBarManager::class.java).requestAddTileService(
            ComponentName(this, CaptureTileService::class.java),
            getString(R.string.tile_label),
            Icon.createWithResource(this, R.drawable.ic_tile),
            mainExecutor,
        ) { }
        UiPrefs(this).captureTipDismissed = true
    }
}

private enum class Tab(val label: Int, val icon: ImageVector) {
    HISTORY(R.string.tab_history, Icons.Outlined.History),
    SNIPPETS(R.string.tab_snippets, Icons.AutoMirrored.Outlined.TextSnippet),
    SETTINGS(R.string.tab_settings, Icons.Outlined.Settings),
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun CopieraRoot(vm: AppViewModel, onAddTile: (() -> Unit)?) {
    var tab by rememberSaveable { mutableStateOf(Tab.HISTORY) }
    val snackbar = remember { SnackbarHostState() }
    val unlockRequest by vm.unlockRequest.collectAsStateWithLifecycle()

    LaunchedEffect(vm) { vm.messages.collect { snackbar.showSnackbar(it) } }

    Scaffold(
        topBar = {
            if (tab != Tab.HISTORY) TopAppBar(title = { Text(stringResource(tab.label)) })
        },
        bottomBar = {
            NavigationBar {
                Tab.entries.forEach { entry ->
                    NavigationBarItem(
                        selected = entry == tab,
                        onClick = { tab = entry },
                        icon = { Icon(entry.icon, contentDescription = null) },
                        label = { Text(stringResource(entry.label)) },
                    )
                }
            }
        },
        snackbarHost = { SnackbarHost(snackbar) },
    ) { padding ->
        val content = Modifier.padding(padding).consumeWindowInsets(padding)
        when (tab) {
            Tab.HISTORY -> HistoryScreen(vm, onAddTile, content)
            Tab.SNIPPETS -> SnippetsScreen(vm, content)
            Tab.SETTINGS -> SettingsScreen(vm, onAddTile, content)
        }
    }

    if (unlockRequest != null) UnlockDialog(vm, onDismiss = vm::cancelUnlock)
}
