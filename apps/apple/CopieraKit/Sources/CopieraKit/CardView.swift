import CopieraCore
import SwiftUI

/// One history item. Used by the macOS panel (fixed size, horizontal strip) and the iOS grid.
public struct CardView: View {
    let card: ClipCard
    /// 0-based position; the first nine show their ⌘1…⌘9 quick-paste badge on macOS.
    let shortcutIndex: Int?
    let isSelected: Bool

    public init(card: ClipCard, shortcutIndex: Int? = nil, isSelected: Bool = false) {
        self.card = card
        self.shortcutIndex = shortcutIndex
        self.isSelected = isSelected
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            header
            content.frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            footer
        }
        .padding(12)
        .background(.background.secondary, in: .rect(cornerRadius: 16))
        .overlay {
            RoundedRectangle(cornerRadius: 16)
                .strokeBorder(isSelected ? Color.accentColor : .clear, lineWidth: 3)
        }
        .contentShape(.rect(cornerRadius: 16))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(card.accessibilityDescription)
        .accessibilityAddTraits(isSelected ? [.isButton, .isSelected] : .isButton)
    }

    private var header: some View {
        HStack(spacing: 6) {
            Image(systemName: card.sensitive != nil ? "lock.fill" : card.category.systemImage)
                .foregroundStyle(card.sensitive != nil ? .orange : .secondary)
            Text(card.sourceLabel).lineLimit(1)
            Spacer(minLength: 4)
            if card.pinned { Image(systemName: "pin.fill").foregroundStyle(.orange) }
            Text(card.lastUsedDate, format: .relative(presentation: .numeric, unitsStyle: .narrow))
        }
        .font(.caption)
        .foregroundStyle(.secondary)
    }

    @ViewBuilder
    private var content: some View {
        if let kind = card.sensitive {
            VStack(alignment: .leading, spacing: 6) {
                Spacer(minLength: 0)
                Text(card.preview).font(.title3.monospaced()).tracking(2).lineLimit(1)
                Text(verbatim: card.sensitiveHint.flatMap { $0.isEmpty ? nil : "\(String(localized: kind.title)) · \($0)" } ?? String(localized: kind.title))
                    .font(.caption).foregroundStyle(.secondary)
                if card.locked {
                    Label("Locked", systemImage: "lock").font(.caption2).foregroundStyle(.secondary)
                }
                Spacer(minLength: 0)
            }
        } else {
            switch card.category {
            case .image:
                if let path = card.thumbnailPath ?? card.imagePath {
                    ThumbnailView(path: path)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                        .clipShape(.rect(cornerRadius: 10))
                }
            case .color:
                VStack(alignment: .leading, spacing: 8) {
                    RoundedRectangle(cornerRadius: 10)
                        .fill(Color(hex: card.colorHex ?? "") ?? .black)
                        .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(.separator))
                    Text(card.colorHex ?? card.preview).font(.body.monospaced())
                }
            case .link:
                VStack(alignment: .leading, spacing: 4) {
                    if let host = card.linkHost { Text(host).font(.headline).lineLimit(1) }
                    Text(card.preview).font(.callout).foregroundStyle(.secondary).lineLimit(4)
                }
            case .file:
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(Array(card.fileNames.prefix(5).enumerated()), id: \.offset) { _, name in
                        Label(name, systemImage: "doc").lineLimit(1).font(.callout)
                    }
                    if card.fileNames.count > 5 {
                        Text("+\(card.fileNames.count - 5) more").font(.caption).foregroundStyle(.secondary)
                    }
                }
            case .code:
                Text(card.preview).font(.caption.monospaced()).lineLimit(9)
            default:
                Text(card.preview).font(.callout).lineLimit(8)
            }
        }
    }

    private var footer: some View {
        HStack {
            Text(card.infoLine)
            Spacer()
            #if os(macOS)
            if let i = shortcutIndex, i < 9 {
                Text(verbatim: "⌘\(i + 1)")
                    .padding(.horizontal, 6)
                    .background(.quaternary, in: .capsule)
            }
            #endif
        }
        .font(.caption2)
        .foregroundStyle(.secondary)
    }
}

/// Snippet card for the panel / grid.
public struct SnippetCardView: View {
    let snippet: Snippet
    let isSelected: Bool

    public init(snippet: Snippet, isSelected: Bool = false) {
        self.snippet = snippet
        self.isSelected = isSelected
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Label(snippet.title, systemImage: "text.badge.plus").font(.headline).lineLimit(1)
            Text(snippet.body).font(.callout).lineLimit(7)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            HStack {
                Text(snippet.folder ?? "")
                Spacer()
                if let keyword = snippet.keyword {
                    Text(keyword).font(.caption.monospaced())
                        .padding(.horizontal, 6).background(.quaternary, in: .capsule)
                }
            }
            .font(.caption2).foregroundStyle(.secondary)
        }
        .padding(12)
        .background(.background.secondary, in: .rect(cornerRadius: 16))
        .overlay {
            RoundedRectangle(cornerRadius: 16).strokeBorder(isSelected ? Color.accentColor : .clear, lineWidth: 3)
        }
        .contentShape(.rect(cornerRadius: 16))
        .accessibilityElement(children: .combine)
    }
}
