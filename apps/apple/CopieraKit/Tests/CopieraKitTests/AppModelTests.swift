import CopieraKit
import Foundation
import Testing

private final class TestSecretStore: SecretStore, @unchecked Sendable {
    private var values: [String: Data] = [:]
    private let lock = NSLock()

    func get(key: String) -> Data? { lock.withLock { values[key] } }

    func set(key: String, value: Data) -> Bool {
        lock.withLock { values[key] = value }
        return true
    }

    func delete(key: String) { lock.withLock { values[key] = nil } }
}

@MainActor
private func makeModel() throws -> AppModel {
    let dir = FileManager.default.temporaryDirectory.appending(path: "copiera-model-tests-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    let config = EngineConfig(dataDir: dir.path(percentEncoded: false), platform: .apple)
    let engine = try CopieraEngine(config: config, secrets: TestSecretStore())
    return AppModel(engine: engine)
}

@Suite @MainActor struct AppModelTests {
    @Test func disconnectSyncRefreshesSettings() throws {
        let model = try makeModel()
        model.updateSettings {
            $0.sync.provider = .webDav
            $0.sync.webdavUrl = "https://example.com/dav"
        }
        #expect(model.settings.sync.provider == .webDav)

        model.disconnectSync()
        #expect(model.settings.sync.provider == .none)
        #expect(model.sync.phase == .disabled)

        // Subsequent unrelated setting change must not restore the disconnected provider.
        model.updateSettings { $0.pastePlainText = true }
        #expect(model.engine.settings().sync.provider == .none)
    }

    @Test func snippetSearchIsPreservedAcrossSaveAndDelete() throws {
        let model = try makeModel()
        try model.save(SnippetDraft(title: "Alpha", body: "first"))
        try model.save(SnippetDraft(title: "Beta", body: "second"))

        model.reloadSnippets(search: "Alpha")
        #expect(model.snippets.map(\.title) == ["Alpha"])

        try model.save(SnippetDraft(title: "Alpha Two", body: "third"))
        #expect(Set(model.snippets.map(\.title)) == ["Alpha", "Alpha Two"])

        let toDelete = try #require(model.snippets.first { $0.title == "Alpha" })
        model.delete(toDelete)
        #expect(model.snippets.map(\.title) == ["Alpha Two"])

        model.reloadSnippets()
        #expect(Set(model.snippets.map(\.title)) == ["Alpha Two", "Beta"])
    }

    @Test func keychainSecretStoreRoundtrip() {
        let store = KeychainSecretStore(service: "io.github.vovnit.copiera.tests.\(UUID().uuidString)")
        defer {
            store.delete(key: "webdav.password")
            store.delete(key: "sync.key")
        }
        #expect(store.get(key: "webdav.password") == nil)
        #expect(store.set(key: "webdav.password", value: Data("secret-1".utf8)))
        #expect(store.get(key: "webdav.password") == Data("secret-1".utf8))
        #expect(store.set(key: "webdav.password", value: Data("secret-2".utf8)))
        #expect(store.get(key: "webdav.password") == Data("secret-2".utf8))
        store.delete(key: "webdav.password")
        #expect(store.get(key: "webdav.password") == nil)

        #expect(store.set(key: "sync.key", value: Data([1, 2, 3, 4])))
        #expect(store.get(key: "sync.key") == Data([1, 2, 3, 4]))
        store.delete(key: "sync.key")
        #expect(store.get(key: "sync.key") == nil)
    }
}
