import CopieraCore
import CopieraShared
import Foundation

extension KeyboardSnapshot {
    /// The keyboard's copy of the history: pinned items first, then the most recent ones. Leaves out
    /// sensitive and locked items, images, files, and text longer than `maxClipLength`.
    public static func make(from engine: CopieraEngine, showsHistory: Bool, savesNewCopies: Bool) -> KeyboardSnapshot {
        var clips: [Clip] = []
        if showsHistory {
            let textual: [CopieraCore.Category] = [.text, .link, .code, .color, .email, .phone]
            let pinned = (try? engine.history(query: HistoryQuery(categories: textual, pinnedOnly: true, limit: 40)))?.cards ?? []
            let recent = (try? engine.history(query: HistoryQuery(categories: textual, limit: 150)))?.cards ?? []
            var seen = Set<String>()
            for card in pinned + recent where clips.count < maxClips {
                guard seen.insert(card.id).inserted, card.sensitive == nil, !card.locked,
                      card.textLength > 0, card.textLength <= maxClipLength,
                      let kind = Clip.Kind(card.category),
                      let text = try? engine.content(id: card.id).text, !text.isEmpty
                else { continue }
                clips.append(Clip(id: card.id, kind: kind, text: text, title: card.title, pinned: card.pinned))
            }
        }
        let snippets = ((try? engine.snippets(search: nil)) ?? []).map {
            Snippet(id: $0.id, title: $0.title, keyword: $0.keyword, body: $0.body)
        }
        return KeyboardSnapshot(showsHistory: showsHistory, savesNewCopies: savesNewCopies, clips: clips, snippets: snippets)
    }
}

extension KeyboardSnapshot.Clip.Kind {
    init?(_ category: CopieraCore.Category) {
        switch category {
        case .text: self = .text
        case .link: self = .link
        case .code: self = .code
        case .color: self = .color
        case .email: self = .email
        case .phone: self = .phone
        case .image, .file: return nil
        }
    }
}
