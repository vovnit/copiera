package io.github.vovnit.copiera.ui

import android.app.Application
import androidx.annotation.StringRes
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import io.github.vovnit.copiera.CopieraApp
import io.github.vovnit.copiera.R
import io.github.vovnit.copiera.core.CaptureRequest
import io.github.vovnit.copiera.core.Category
import io.github.vovnit.copiera.core.ClipCard
import io.github.vovnit.copiera.core.ClipContent
import io.github.vovnit.copiera.core.CopieraException
import io.github.vovnit.copiera.core.HistoryQuery
import io.github.vovnit.copiera.core.InputProblem
import io.github.vovnit.copiera.core.PageCursor
import io.github.vovnit.copiera.core.RemoteState
import io.github.vovnit.copiera.core.Settings
import io.github.vovnit.copiera.core.Snippet
import io.github.vovnit.copiera.core.SnippetDraft
import io.github.vovnit.copiera.core.SyncStatus
import io.github.vovnit.copiera.core.VaultStatus
import io.github.vovnit.copiera.core.VaultState
import io.github.vovnit.copiera.data.ClipboardAccess
import java.util.TimeZone
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.FlowPreview
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.debounce
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

enum class HistoryFilter(@param:StringRes val label: Int, val categories: List<Category> = emptyList()) {
    ALL(R.string.filter_all),
    PINNED(R.string.filter_pinned),
    TEXT(R.string.filter_text, listOf(Category.TEXT, Category.EMAIL, Category.PHONE)),
    LINKS(R.string.filter_links, listOf(Category.LINK)),
    CODE(R.string.filter_code, listOf(Category.CODE)),
    IMAGES(R.string.filter_images, listOf(Category.IMAGE)),
    FILES(R.string.filter_files, listOf(Category.FILE)),
    COLORS(R.string.filter_colors, listOf(Category.COLOR)),
    SENSITIVE(R.string.filter_sensitive),
}

/** Screen state for every tab. Engine calls run on [Dispatchers.IO]. */
@OptIn(FlowPreview::class)
class AppViewModel(application: Application) : AndroidViewModel(application) {
    private val app = application as CopieraApp
    val engine get() = app.engine

    private val _search = MutableStateFlow("")
    val search: StateFlow<String> = _search.asStateFlow()
    private val _filter = MutableStateFlow(HistoryFilter.ALL)
    val filter: StateFlow<HistoryFilter> = _filter.asStateFlow()
    private val _cards = MutableStateFlow<List<ClipCard>>(emptyList())
    val cards: StateFlow<List<ClipCard>> = _cards.asStateFlow()
    private val _snippets = MutableStateFlow<List<Snippet>>(emptyList())
    val snippets: StateFlow<List<Snippet>> = _snippets.asStateFlow()
    private val _settings = MutableStateFlow(engine.settings())
    val settings: StateFlow<Settings> = _settings.asStateFlow()
    private val _vault = MutableStateFlow(engine.vaultStatus())
    val vault: StateFlow<VaultStatus> = _vault.asStateFlow()
    private val _sync = MutableStateFlow(engine.syncStatus())
    val sync: StateFlow<SyncStatus> = _sync.asStateFlow()
    private val _messages = MutableSharedFlow<String>(extraBufferCapacity = 4)
    val messages: SharedFlow<String> = _messages.asSharedFlow()

    /** Set when an action needs the passcode; the UI shows the unlock dialog and retries. */
    private val _unlockRequest = MutableStateFlow<(() -> Unit)?>(null)
    val unlockRequest: StateFlow<(() -> Unit)?> = _unlockRequest.asStateFlow()

    private var next: PageCursor? = null
    private var lastClipboardSignature: Long? = null

    init {
        viewModelScope.launch {
            combine(_search.debounce(120), _filter, app.events.history) { search, filter, _ -> search to filter }
                .collect { (search, filter) -> reload(search, filter) }
        }
        viewModelScope.launch { app.events.vault.collect { status -> status?.let { _vault.value = it } } }
        viewModelScope.launch { app.events.sync.collect { status -> status?.let { _sync.value = it } } }
        reloadSnippets()
    }

    fun setSearch(value: String) { _search.value = value }
    fun setFilter(value: HistoryFilter) { _filter.value = value }

    private fun query(search: String, filter: HistoryFilter, after: PageCursor? = null) = HistoryQuery(
        search = search.ifBlank { null },
        categories = filter.categories,
        pinnedOnly = filter == HistoryFilter.PINNED,
        sensitiveOnly = filter == HistoryFilter.SENSITIVE,
        limit = PAGE,
        after = after,
    )

    private suspend fun reload(search: String = _search.value, filter: HistoryFilter = _filter.value) {
        val page = io { engine.history(query(search, filter)) } ?: return
        _cards.value = page.cards
        next = page.next
    }

    fun loadMore() {
        val cursor = next ?: return
        next = null
        viewModelScope.launch {
            val page = io { engine.history(query(_search.value, _filter.value, cursor)) } ?: return@launch
            _cards.value = _cards.value + page.cards
            next = page.next
        }
    }

    // ----- Capture ----------------------------------------------------------------------

    /** Called when the window gains focus: the only moment Android lets us read the clipboard. */
    fun captureClipboardIfNew() {
        val context = getApplication<Application>()
        val signature = ClipboardAccess.signature(context) ?: return
        if (signature == lastClipboardSignature) return
        lastClipboardSignature = signature
        val clip = runCatching { ClipboardAccess.read(context) }.getOrNull() ?: return
        viewModelScope.launch {
            io { ClipboardAccess.request(context, clip)?.let { engine.capture(it) } }
        }
    }

    fun capture(request: CaptureRequest) {
        viewModelScope.launch { io { engine.capture(request) } }
    }

    // ----- Item actions -------------------------------------------------------------------

    /** Copies the item; returns false when the vault must be unlocked first (handled here). */
    fun copy(card: ClipCard, plainText: Boolean = false) {
        viewModelScope.launch {
            try {
                val content = withContext(Dispatchers.IO) { engine.content(card.id) }
                write(content, plainText)
                io { engine.markUsed(card.id) }
                if (!ClipboardAccess.systemConfirmsCopy) _messages.tryEmit(text(R.string.copied))
            } catch (_: CopieraException.VaultLocked) {
                _unlockRequest.value = { copy(card, plainText) }
            } catch (e: CopieraException) {
                report(e)
            }
        }
    }

    private fun write(content: ClipContent, plainText: Boolean) {
        val context = getApplication<Application>()
        ClipboardAccess.write(context, content, plainText)
        lastClipboardSignature = ClipboardAccess.signature(context) // our own copy is not "new"
    }

    suspend fun contentOrNull(card: ClipCard): ClipContent? = io { engine.content(card.id) }

    fun togglePin(card: ClipCard) = act { engine.setPinned(card.id, !card.pinned) }
    fun toggleSensitive(card: ClipCard) = act { engine.setSensitive(card.id, card.sensitive == null) }
    fun delete(card: ClipCard) = act { engine.delete(card.id) }
    fun saveAsSnippet(card: ClipCard) = act {
        engine.snippetFromClip(card.id)
        reloadSnippets()
        _messages.tryEmit(text(R.string.snippet_saved))
    }

    fun clearHistory() = act { engine.clearHistory(false) }

    // ----- Snippets -------------------------------------------------------------------------

    fun reloadSnippets(search: String? = null) {
        viewModelScope.launch { _snippets.value = io { engine.snippets(search?.ifBlank { null }) } ?: emptyList() }
    }

    fun saveSnippet(draft: SnippetDraft) = act {
        engine.saveSnippet(draft)
        reloadSnippets()
    }

    fun deleteSnippet(snippet: Snippet) = act {
        engine.deleteSnippet(snippet.id)
        reloadSnippets()
    }

    fun copySnippet(snippet: Snippet) {
        viewModelScope.launch {
            val context = getApplication<Application>()
            val clipboard = ClipboardAccess.clipboard(context).primaryClip
                ?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(context)?.toString()
            val offset = TimeZone.getDefault().getOffset(System.currentTimeMillis()) / 60_000
            val expansion = io { engine.expandSnippet(snippet.id, clipboard, System.currentTimeMillis(), offset) } ?: return@launch
            write(ClipContent(text = expansion.text, html = null, imagePath = null, files = emptyList(), sensitive = false), true)
            if (!ClipboardAccess.systemConfirmsCopy) _messages.tryEmit(text(R.string.copied))
        }
    }

    // ----- Settings --------------------------------------------------------------------------

    fun updateSettings(change: (Settings) -> Settings) = act {
        val updated = change(_settings.value)
        engine.updateSettings(updated)
        _settings.value = updated
    }

    fun runMaintenance() = act { engine.runMaintenance() }

    // ----- Vault -------------------------------------------------------------------------------

    val isLocked: Boolean get() = _vault.value.state == VaultState.LOCKED

    suspend fun unlock(passcode: String): String? = try {
        withContext(Dispatchers.IO) { engine.vaultUnlock(passcode) }
        refreshVault()
        null
    } catch (e: CopieraException) {
        describe(e)
    }

    fun unlocked() {
        refreshVault()
        val retry = _unlockRequest.value
        _unlockRequest.value = null
        retry?.invoke()
    }

    fun cancelUnlock() { _unlockRequest.value = null }

    /** Shows the unlock dialog; [then] runs once the vault opens. */
    fun requestUnlockThen(then: () -> Unit = {}) { _unlockRequest.value = then }

    fun lock() {
        engine.vaultLock()
        refreshVault()
    }

    suspend fun setUpPasscode(passcode: String): String? = vaultCall { engine.vaultSetup(passcode) }

    suspend fun changePasscode(current: String, new: String): String? = vaultCall { engine.vaultChangePasscode(current, new) }

    fun resetVault() = act {
        engine.vaultReset()
        refreshVault()
    }

    private suspend fun vaultCall(block: () -> Unit): String? = try {
        withContext(Dispatchers.IO) { block() }
        refreshVault()
        null
    } catch (e: CopieraException) {
        describe(e)
    }

    fun refreshVault() {
        runCatching { engine.vaultStatus() }.getOrNull()?.let { _vault.value = it }
    }

    // ----- Sync --------------------------------------------------------------------------------

    fun syncNow(onNeedsPassphrase: (RemoteState) -> Unit) {
        viewModelScope.launch {
            val hasPassphrase = io { engine.syncHasPassphrase() } ?: false
            if (!hasPassphrase) {
                io { engine.syncRemoteState() }?.let(onNeedsPassphrase)
                return@launch
            }
            io { engine.syncNow() }
            _sync.value = engine.syncStatus()
        }
    }

    suspend fun setSyncPassphrase(passphrase: String): String? = try {
        withContext(Dispatchers.IO) {
            engine.syncSetPassphrase(passphrase)
            engine.syncNow()
        }
        _sync.value = engine.syncStatus()
        null
    } catch (e: CopieraException) {
        describe(e)
    }

    fun setWebDavPassword(password: String) = act { engine.syncSetWebdavPassword(password) }

    fun disconnectSync() = act {
        engine.syncDisconnect()
        _sync.value = engine.syncStatus()
    }

    // ----- Helpers -------------------------------------------------------------------------------

    private fun act(block: () -> Unit) {
        viewModelScope.launch { io(block) }
    }

    /** Runs an engine call off the main thread; reports errors and returns null on failure. */
    private suspend fun <T> io(block: () -> T): T? = withContext(Dispatchers.IO) {
        try {
            block()
        } catch (e: CopieraException) {
            report(e)
            null
        }
    }

    private fun report(e: CopieraException) {
        _messages.tryEmit(describe(e))
    }

    private fun text(@StringRes id: Int, vararg args: Any): String = getApplication<Application>().getString(id, *args)

    fun describe(e: CopieraException): String = when (e) {
        is CopieraException.VaultLocked -> text(R.string.error_locked)
        is CopieraException.VaultNotSetUp -> text(R.string.error_no_passcode)
        is CopieraException.WrongPasscode ->
            if (e.retryAfterSecs > 0u) text(R.string.error_rate_limited, e.retryAfterSecs.toLong()) else text(R.string.error_wrong_passcode)
        is CopieraException.RateLimited -> text(R.string.error_rate_limited, e.retryAfterSecs.toLong())
        is CopieraException.WeakPasscode -> text(R.string.error_weak_passcode)
        is CopieraException.WrongSyncPassphrase -> text(R.string.error_wrong_sync_passphrase)
        is CopieraException.SyncPassphraseRequired -> text(R.string.error_sync_passphrase_required)
        is CopieraException.SyncNotConfigured -> text(R.string.error_sync_off)
        is CopieraException.Network -> text(R.string.error_network, e.reason)
        is CopieraException.NotFound -> text(R.string.error_not_found)
        is CopieraException.DeviceKeyInvalid -> text(R.string.error_biometric_reset)
        is CopieraException.InvalidInput -> describe(e.problem)
        is CopieraException.Internal -> e.reason
    }

    private fun describe(problem: InputProblem): String = when (problem) {
        InputProblem.Shortcut -> text(R.string.error_input_shortcut)
        InputProblem.NotText -> text(R.string.error_input_not_text)
        InputProblem.VaultAlreadySetUp -> text(R.string.error_input_vault_set_up)
        InputProblem.EmptySnippet -> text(R.string.error_input_empty_snippet)
        InputProblem.KeywordHasSpaces -> text(R.string.error_input_keyword_spaces)
        is InputProblem.KeywordTaken -> text(R.string.error_input_keyword_taken, problem.keyword, problem.snippet)
        InputProblem.WebDavUrl -> text(R.string.error_input_webdav_url)
        InputProblem.UnsafePath -> text(R.string.error_input_unsafe_path)
        InputProblem.SecretStore -> text(R.string.error_input_secret_store)
    }

    private companion object {
        const val PAGE = 120u
    }
}
