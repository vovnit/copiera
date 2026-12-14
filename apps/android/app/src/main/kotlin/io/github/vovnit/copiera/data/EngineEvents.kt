package io.github.vovnit.copiera.data

import io.github.vovnit.copiera.core.EngineObserver
import io.github.vovnit.copiera.core.SyncStatus
import io.github.vovnit.copiera.core.VaultStatus
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** Engine callbacks (any thread) as state flows for Compose. */
class EngineEvents : EngineObserver {
    private val _history = MutableStateFlow(0L)
    private val _vault = MutableStateFlow<VaultStatus?>(null)
    private val _sync = MutableStateFlow<SyncStatus?>(null)

    /** Bumped on every history change; collectors reload. */
    val history: StateFlow<Long> = _history.asStateFlow()
    val vault: StateFlow<VaultStatus?> = _vault.asStateFlow()
    val sync: StateFlow<SyncStatus?> = _sync.asStateFlow()

    override fun historyChanged() {
        _history.value += 1
    }

    override fun vaultChanged(status: VaultStatus) {
        _vault.value = status
        _history.value += 1 // locked cards look different
    }

    override fun syncChanged(status: SyncStatus) {
        _sync.value = status
    }
}
