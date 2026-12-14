import CopieraKit
import CopieraShared
import Foundation
import Testing

private final class MemorySecrets: SecretStore, @unchecked Sendable {
    private var values: [String: Data] = [:]
    private let lock = NSLock()

    func get(key: String) -> Data? { lock.withLock { values[key] } }

    func set(key: String, value: Data) -> Bool {
        lock.withLock { values[key] = value }
        return true
    }

    func delete(key: String) { lock.withLock { values[key] = nil } }
}

private func makeEngine() throws -> CopieraEngine {
    let dir = FileManager.default.temporaryDirectory.appending(path: "copiera-tests-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    let config = EngineConfig(dataDir: dir.path(percentEncoded: false), platform: .apple)
    return try CopieraEngine(config: config, secrets: MemorySecrets())
}

/// The keyboard expands snippets with `SnippetTemplate`; the apps use the core. Both must agree.
@Suite struct SnippetTemplateTests {
    static let bodies = [
        "{{date}}", "{{time}}", "{{datetime}}", "{{ DATE:%d/%m/%Y }}", "{{datetime:%y%m%d-%H%M%S}}",
        "Привет {{clipboard}}, {{cursor}}!\n{{unknown}} {{ broken",
        "{{cursor}}a{{cursor}}", "{{date:%q %%}} 100%", "{{clipboard:x}} {{}} {{ }}", "👋🏽 {{cursor}}",
        "no placeholders", "{{Time:%H}}h", "{{date:%Y-%m-%d}}{{", "}}{{date}}", "{{{date}}}", "{{\u{301}date}}",
    ]

    @Test(arguments: bodies) func matchesTheCore(body: String) throws {
        let engine = try makeEngine()
        let snippet = try engine.saveSnippet(draft: SnippetDraft(title: "Test", body: body))
        let moments: [(Int64, Int)] = [(1_797_170_709_000, 60), (951_782_400_000, -300), (-86_400_001, 0)]
        for (now, offset) in moments {
            let core = try engine.expandSnippet(id: snippet.id, clipboardText: "CLIP", nowMs: now, utcOffsetMinutes: Int32(offset))
            let twin = SnippetTemplate.expand(body, clipboard: "CLIP", nowMs: now, utcOffsetMinutes: offset)
            #expect(twin.text == core.text)
            #expect(twin.cursorUTF16 == core.cursorUtf16.map(Int.init))
        }
    }

    @Test func emptyClipboard() {
        #expect(SnippetTemplate.expand("[{{clipboard}}]", clipboard: nil).text == "[]")
    }
}

@Suite struct KeyboardSnapshotTests {
    @Test func keepsOnlyTypableItems() throws {
        let engine = try makeEngine()
        for text in ["hello", "https://example.com", "4242 4242 4242 4242", String(repeating: "a", count: 10_001)] {
            _ = try engine.capture(request: CaptureRequest(text: text))
        }
        _ = try engine.saveSnippet(draft: SnippetDraft(title: "Signature", body: "— {{date}}"))

        let snapshot = KeyboardSnapshot.make(from: engine, showsHistory: true, savesNewCopies: true)
        #expect(Set(snapshot.clips.map(\.text)) == ["hello", "https://example.com"])
        #expect(snapshot.clips.first { $0.text.hasPrefix("https") }?.kind == .link)
        #expect(snapshot.snippets.map(\.body) == ["— {{date}}"])
        #expect(snapshot.savesNewCopies)

        let hidden = KeyboardSnapshot.make(from: engine, showsHistory: false, savesNewCopies: false)
        #expect(hidden.clips.isEmpty)
        #expect(hidden.snippets.count == 1)
        #expect(!hidden.hasSameContent(as: snapshot))
        #expect(snapshot.hasSameContent(as: KeyboardSnapshot.make(from: engine, showsHistory: true, savesNewCopies: true)))
    }

    @Test func pinnedItemsComeFirst() throws {
        let engine = try makeEngine()
        _ = try engine.capture(request: CaptureRequest(text: "old"))
        let old = try #require(try engine.history(query: HistoryQuery(limit: 1)).cards.first)
        try engine.setPinned(id: old.id, pinned: true)
        _ = try engine.capture(request: CaptureRequest(text: "new"))

        let snapshot = KeyboardSnapshot.make(from: engine, showsHistory: true, savesNewCopies: false)
        #expect(snapshot.clips.map(\.text) == ["old", "new"])
        #expect(snapshot.clips.first?.pinned == true)
    }
}
