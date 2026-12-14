import CopieraCore
import CopieraShared
import Foundation
import Observation

extension ClipCard: Identifiable {}
extension Snippet: Identifiable {}

/// What the history is filtered by. Mirrors the chips in every UI.
public enum HistoryFilter: String, CaseIterable, Identifiable, Sendable {
    case all, pinned, text, links, code, images, files, colors, sensitive

    public var id: String { rawValue }

    public var title: LocalizedStringResource {
        switch self {
        case .all: "All"
        case .pinned: "Pinned"
        case .text: "Text"
        case .links: "Links"
        case .code: "Code"
        case .images: "Images"
        case .files: "Files"
        case .colors: "Colors"
        case .sensitive: "Sensitive"
        }
    }

    public var systemImage: String {
        switch self {
        case .all: "square.grid.2x2"
        case .pinned: "pin"
        case .text: CopieraCore.Category.text.systemImage
        case .links: CopieraCore.Category.link.systemImage
        case .code: CopieraCore.Category.code.systemImage
        case .images: CopieraCore.Category.image.systemImage
        case .files: CopieraCore.Category.file.systemImage
        case .colors: CopieraCore.Category.color.systemImage
        case .sensitive: "lock"
        }
    }

    func apply(to query: inout HistoryQuery) {
        switch self {
        case .all: break
        case .pinned: query.pinnedOnly = true
        case .sensitive: query.sensitiveOnly = true
        case .text: query.categories = [.text, .email, .phone]
        case .links: query.categories = [.link]
        case .code: query.categories = [.code]
        case .images: query.categories = [.image]
        case .files: query.categories = [.file]
        case .colors: query.categories = [.color]
        }
    }
}

/// The single source of truth for Apple UIs. Engine calls that can take long (Argon2 unlock,
/// sync) run off the main actor; queries are sub-millisecond and run inline.
@MainActor
@Observable
public final class AppModel {
    public let engine: CopieraEngine

    public private(set) var cards: [ClipCard] = []
    public private(set) var snippets: [Snippet] = []
    public private(set) var vault: VaultStatus
    public private(set) var sync: SyncStatus
    public private(set) var settings: Settings
    /// User-facing error for the current screen; views show it as an alert or banner.
    public var message: String?
    /// Called on the main actor after the history or the snippets change, whatever changed them
    /// (this device, sync, an extension's inbox). The iOS app refreshes the keyboard snapshot here.
    @ObservationIgnored public var onContentChange: (@MainActor () -> Void)?

    public var search = "" {
        didSet { if search != oldValue { reload() } }
    }

    public var filter: HistoryFilter = .all {
        didSet { if filter != oldValue { reload() } }
    }

    private var nextPage: PageCursor?
    private var snippetSearch: String?
    private var observer: Observer?
    private static let pageSize: UInt32 = 120

    public init(engine: CopieraEngine) {
        self.engine = engine
        vault = (try? engine.vaultStatus()) ?? VaultStatus(state: .notSetUp, deviceUnlockEnabled: false, retryAfterSecs: 0)
        sync = engine.syncStatus()
        settings = engine.settings()
        let observer = Observer()
        self.observer = observer
        engine.setObserver(observer: observer)
        observer.model = self
        reload()
        reloadSnippets()
    }

    /// Opens the engine in the standard location with Keychain-backed secrets.
    public static func live(platformTransport: (any SyncTransport)? = nil) throws -> AppModel {
        let config = EngineConfig(dataDir: AppGroup.dataDirectory.path(percentEncoded: false), platform: .apple)
        let engine = try CopieraEngine(config: config, secrets: KeychainSecretStore())
        let transport: any SyncTransport = platformTransport ?? ICloudDriveTransport()
        engine.setPlatformTransport(transport: transport)
        return AppModel(engine: engine)
    }

    // MARK: History

    public func reload() {
        var query = HistoryQuery(search: search.isEmpty ? nil : search, limit: Self.pageSize)
        filter.apply(to: &query)
        do {
            let page = try engine.history(query: query)
            cards = page.cards
            nextPage = page.next
        } catch {
            report(error)
        }
    }

    /// Call when the last visible card appears.
    public func loadMore() {
        guard let cursor = nextPage else { return }
        var query = HistoryQuery(search: search.isEmpty ? nil : search, limit: Self.pageSize, after: cursor)
        filter.apply(to: &query)
        if let page = try? engine.history(query: query) {
            cards += page.cards
            nextPage = page.next
        }
    }

    @discardableResult
    public func capture(_ request: CaptureRequest) -> CaptureResult? {
        do {
            return try engine.capture(request: request)
        } catch {
            report(error)
            return nil
        }
    }

    /// The full content for pasting. Throws `CopieraError.VaultLocked` for protected items.
    public func content(of card: ClipCard) throws -> ClipContent {
        try engine.content(id: card.id)
    }

    public func markUsed(_ card: ClipCard) { try? engine.markUsed(id: card.id) }
    public func togglePin(_ card: ClipCard) { perform { try engine.setPinned(id: card.id, pinned: !card.pinned) } }
    public func delete(_ card: ClipCard) { perform { try engine.delete(id: card.id) } }
    public func rename(_ card: ClipCard, to title: String?) { perform { try engine.rename(id: card.id, title: title) } }

    public func toggleSensitive(_ card: ClipCard) {
        perform { _ = try engine.setSensitive(id: card.id, sensitive: card.sensitive == nil) }
    }

    @discardableResult
    public func clearHistory() -> UInt32 {
        do {
            return try engine.clearHistory(includePinned: false)
        } catch {
            report(error)
            return 0
        }
    }

    public func saveAsSnippet(_ card: ClipCard) {
        perform { _ = try engine.snippetFromClip(clipId: card.id) }
        reloadSnippets(search: snippetSearch)
        onContentChange?()
    }

    // MARK: Snippets

    public func reloadSnippets(search: String? = nil) {
        snippetSearch = search
        snippets = (try? engine.snippets(search: search)) ?? []
    }

    public func save(_ draft: SnippetDraft) throws {
        _ = try engine.saveSnippet(draft: draft)
        reloadSnippets(search: snippetSearch)
        onContentChange?()
    }

    public func delete(_ snippet: Snippet) {
        perform { try engine.deleteSnippet(id: snippet.id) }
        reloadSnippets(search: snippetSearch)
        onContentChange?()
    }

    /// Expands placeholders ({{date}}, {{clipboard}}…) with the current time zone.
    public func expand(_ snippet: Snippet, clipboard: String?) -> Expansion? {
        let now = Int64(Date().timeIntervalSince1970 * 1000)
        let offset = Int32(TimeZone.current.secondsFromGMT() / 60)
        return try? engine.expandSnippet(id: snippet.id, clipboardText: clipboard, nowMs: now, utcOffsetMinutes: offset)
    }

    // MARK: Settings

    public func updateSettings(_ change: (inout Settings) -> Void) {
        var copy = settings
        change(&copy)
        guard copy != settings else { return }
        do {
            try engine.updateSettings(settings: copy)
            settings = copy
        } catch {
            report(error)
        }
    }

    public func runMaintenance() {
        _ = try? engine.runMaintenance()
        refreshVault()
    }

    // MARK: Vault

    public var isLocked: Bool { vault.state == .locked }

    public func unlock(passcode: String) async throws {
        let engine = engine
        try await Task.detached(priority: .userInitiated) { try engine.vaultUnlock(passcode: passcode) }.value
        refreshVault()
    }

    public func unlockWithBiometrics() async -> Bool {
        guard vault.deviceUnlockEnabled else { return false }
        let ok = await DeviceUnlock.unlock(engine: engine, reason: String(localized: "Unlock sensitive items"))
        refreshVault()
        return ok
    }

    public func lock() {
        engine.vaultLock()
        refreshVault()
    }

    public func setUpPasscode(_ passcode: String) async throws {
        let engine = engine
        try await Task.detached(priority: .userInitiated) { try engine.vaultSetup(passcode: passcode) }.value
        refreshVault()
    }

    public func changePasscode(current: String, new: String) async throws {
        let engine = engine
        try await Task.detached(priority: .userInitiated) {
            try engine.vaultChangePasscode(current: current, newPasscode: new)
        }.value
        refreshVault()
    }

    @discardableResult
    public func resetVault() -> UInt32 {
        DeviceUnlock.disable(engine: engine)
        let n = (try? engine.vaultReset()) ?? 0
        refreshVault()
        return n
    }

    public func setBiometricUnlock(_ on: Bool) {
        do {
            if on { try DeviceUnlock.enable(engine: engine) } else { DeviceUnlock.disable(engine: engine) }
        } catch {
            report(error)
        }
        refreshVault()
    }

    func refreshVault() {
        if let status = try? engine.vaultStatus() { vault = status }
    }

    // MARK: Sync

    public func syncNow(reportErrors: Bool = true) async {
        let engine = engine
        do {
            _ = try await Task.detached(priority: .utility) { try engine.syncNow() }.value
        } catch CopieraError.SyncPassphraseRequired, CopieraError.SyncNotConfigured {
            // Shown through `sync.phase`; Settings asks for the passphrase.
        } catch {
            if reportErrors { report(error) }
        }
        sync = engine.syncStatus()
    }

    public func remoteState() async throws -> RemoteState {
        let engine = engine
        return try await Task.detached { try engine.syncRemoteState() }.value
    }

    public func setSyncPassphrase(_ passphrase: String) async throws {
        let engine = engine
        try await Task.detached(priority: .userInitiated) { try engine.syncSetPassphrase(passphrase: passphrase) }.value
        await syncNow()
    }

    @discardableResult
    public func setWebDAVPassword(_ password: String) -> Bool {
        do {
            try engine.syncSetWebdavPassword(password: password)
            return true
        } catch {
            report(error)
            return false
        }
    }

    public func disconnectSync() {
        perform { try engine.syncDisconnect() }
        settings = engine.settings()
        sync = engine.syncStatus()
    }

    public var hasSyncPassphrase: Bool { (try? engine.syncHasPassphrase()) ?? false }

    // MARK: Errors

    private func perform(_ body: () throws -> Void) {
        do { try body() } catch { report(error) }
    }

    public func report(_ error: Error) {
        message = Self.describe(error)
    }

    public static func describe(_ error: Error) -> String {
        guard let error = error as? CopieraError else { return error.localizedDescription }
        switch error {
        case .VaultLocked: return String(localized: "Unlock sensitive items first.")
        case .VaultNotSetUp: return String(localized: "Set up a passcode first.")
        case .WrongPasscode(let wait) where wait > 0, .RateLimited(let wait):
            return String(localized: "Too many attempts. Try again in \(Int(wait)) seconds.")
        case .WrongPasscode: return String(localized: "Wrong passcode.")
        case .WeakPasscode: return String(localized: "Use at least 6 characters.")
        case .WrongSyncPassphrase: return String(localized: "Wrong sync passphrase.")
        case .SyncPassphraseRequired: return String(localized: "Enter your sync passphrase in Settings.")
        case .SyncNotConfigured: return String(localized: "Sync is off.")
        case .Network(let message): return String(localized: "Network error: \(message)")
        case .NotFound: return String(localized: "This item no longer exists.")
        case .DeviceKeyInvalid: return String(localized: "Biometric unlock was reset. Use your passcode.")
        case .InvalidInput(let problem): return describe(problem)
        case .Internal(let message): return message
        }
    }

    public static func describe(_ problem: InputProblem) -> String {
        switch problem {
        case .shortcut: String(localized: "Choose a shortcut with ⌘, ⌥ or ⌃.")
        case .notText: String(localized: "Only text items can do this.")
        case .vaultAlreadySetUp: String(localized: "A passcode is already set up.")
        case .emptySnippet: String(localized: "Enter the snippet text.")
        case .keywordHasSpaces: String(localized: "Keywords can’t contain spaces.")
        case .keywordTaken(let keyword, let snippet): String(localized: "The keyword “\(keyword)” is already used by “\(snippet)”.")
        case .webDavUrl: String(localized: "Enter a server address that starts with https://.")
        case .unsafePath: String(localized: "The synced data is damaged.")
        case .secretStore: String(localized: "The Keychain couldn’t store the secret.")
        }
    }

    // MARK: Engine events

    fileprivate func engineEvent(_ event: Observer.Event) {
        switch event {
        case .history:
            reload()
            reloadSnippets(search: snippetSearch)
            onContentChange?()
        case .vault(let status):
            vault = status
            reload() // locked cards change appearance
        case .sync(let status): sync = status
        }
    }
}

/// Bridges engine callbacks (any thread) to the main actor.
private final class Observer: EngineObserver, @unchecked Sendable {
    enum Event: Sendable {
        case history
        case vault(VaultStatus)
        case sync(SyncStatus)
    }

    @MainActor weak var model: AppModel?

    private func post(_ event: Event) {
        Task { @MainActor [weak self] in self?.model?.engineEvent(event) }
    }

    func historyChanged() { post(.history) }
    func vaultChanged(status: VaultStatus) { post(.vault(status)) }
    func syncChanged(status: SyncStatus) { post(.sync(status)) }
}
