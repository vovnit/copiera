import CopieraShared
import SwiftUI
import UIKit

/// History and snippets above a row of basic keys. The system draws the keyboard background; the
/// keys use the same light fills as the system keyboard's.
struct KeyboardView: View {
    @Bindable var model: KeyboardModel
    let controller: UIInputViewController

    var body: some View {
        VStack(spacing: 6) {
            topBar
            Group {
                switch model.content {
                case .needsFullAccess: FullAccessHint(model: model)
                case .needsApp:
                    Hint(title: "Open Copiera Once", systemImage: "arrow.up.forward.app",
                         message: "Your history and snippets appear here after you open Copiera.")
                case .ready:
                    switch model.tab {
                    case .history: history
                    case .snippets: snippetList
                    }
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            bottomRow
        }
        .padding(.horizontal, 6)
        .padding(.top, 6)
        .padding(.bottom, 4)
    }

    // MARK: Top bar

    private var topBar: some View {
        HStack(spacing: 8) {
            if let notice = model.notice {
                Label { Text(notice) } icon: { Image(systemName: "list.clipboard") }
                    .font(.subheadline.weight(.semibold))
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .transition(.opacity)
            } else {
                Picker("Show", selection: $model.tab) {
                    Text("History").tag(KeyboardModel.Tab.history)
                    Text("Snippets").tag(KeyboardModel.Tab.snippets)
                }
                .pickerStyle(.segmented)
                .fixedSize()
                .disabled(model.content != .ready)
                Spacer(minLength: 0)
            }
            Button {
                model.saveClipboard()
            } label: {
                Label("Save Clipboard", systemImage: "square.and.arrow.down.on.square")
                    .labelStyle(.iconOnly)
                    .frame(width: 44, height: 32)
            }
            .buttonStyle(KeyStyle())
            .disabled(!model.hasFullAccess)
        }
        .frame(height: 34)
        .animation(.default, value: model.notice == nil)
    }

    // MARK: Lists

    private static let columns = [GridItem(.flexible(), spacing: 6), GridItem(.flexible(), spacing: 6)]

    @ViewBuilder private var history: some View {
        if !model.showsHistory {
            Hint(title: "History Is Hidden", systemImage: "eye.slash",
                 message: "Show it in Copiera › Settings › Keyboard. Your snippets are still here.")
        } else if model.clips.isEmpty {
            Hint(title: "Nothing Copied Yet", systemImage: "list.clipboard",
                 message: "What you copy appears here after Copiera saves it.")
        } else {
            ScrollView {
                LazyVGrid(columns: Self.columns, spacing: 6) {
                    ForEach(model.clips) { clip in
                        Button { model.insert(clip) } label: { ClipKey(clip: clip) }
                            .buttonStyle(KeyStyle())
                    }
                }
            }
            .scrollIndicators(.hidden)
        }
    }

    @ViewBuilder private var snippetList: some View {
        if model.snippets.isEmpty {
            Hint(title: "No Snippets Yet", systemImage: "text.badge.plus",
                 message: "Create snippets in Copiera to type them here.")
        } else {
            ScrollView {
                LazyVGrid(columns: Self.columns, spacing: 6) {
                    ForEach(model.snippets) { snippet in
                        Button { model.insert(snippet) } label: { SnippetKey(snippet: snippet) }
                            .buttonStyle(KeyStyle())
                    }
                }
            }
            .scrollIndicators(.hidden)
        }
    }

    // MARK: Bottom row

    private var bottomRow: some View {
        HStack(spacing: 6) {
            if model.needsGlobeKey {
                NextKeyboardButton(controller: controller)
                    .frame(width: 44)
                    .background(KeyStyle.fill(pressed: false), in: KeyStyle.shape)
            }
            Button { model.insertSpace() } label: {
                Text("space").frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            .buttonStyle(KeyStyle())
            Button { model.deleteBackward() } label: {
                Label("Delete", systemImage: "delete.left")
                    .labelStyle(.iconOnly)
                    .frame(width: 52)
                    .frame(maxHeight: .infinity)
            }
            .buttonStyle(KeyStyle())
            .buttonRepeatBehavior(.enabled)
            Button { model.insertReturn() } label: {
                Label("Return", systemImage: "return")
                    .labelStyle(.iconOnly)
                    .frame(width: 52)
                    .frame(maxHeight: .infinity)
            }
            .buttonStyle(KeyStyle())
        }
        .frame(height: 42)
    }
}

// MARK: - Pieces

private struct ClipKey: View {
    let clip: KeyboardSnapshot.Clip

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: 4) {
                Image(systemName: clip.kind.systemImage)
                    .foregroundStyle(.secondary)
                    .accessibilityHidden(true)
                if let title = clip.title {
                    Text(title).fontWeight(.semibold).lineLimit(1)
                }
                Spacer(minLength: 0)
                if clip.pinned {
                    Image(systemName: "pin.fill")
                        .foregroundStyle(.orange)
                        .accessibilityLabel("Pinned Item")
                }
            }
            .font(.caption)
            Text(clip.preview)
                .font(.footnote)
                .lineLimit(clip.title == nil ? 2 : 1)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 6)
        .frame(height: 58, alignment: .top)
        .accessibilityElement(children: .combine)
        .accessibilityHint("Types this item")
    }
}

private struct SnippetKey: View {
    let snippet: KeyboardSnapshot.Snippet

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: 4) {
                Text(snippet.title).fontWeight(.semibold).lineLimit(1)
                Spacer(minLength: 0)
                if let keyword = snippet.keyword {
                    Text(keyword).foregroundStyle(.secondary).lineLimit(1)
                }
            }
            .font(.caption)
            Text(KeyboardSnapshot.Clip.preview(of: snippet.body))
                .font(.footnote)
                .foregroundStyle(.secondary)
                .lineLimit(1)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 6)
        .frame(height: 58, alignment: .top)
        .accessibilityElement(children: .combine)
        .accessibilityHint("Types this snippet")
    }
}

/// Without Full Access the keyboard can only type what it knows by itself.
private struct FullAccessHint: View {
    let model: KeyboardModel

    var body: some View {
        VStack(spacing: 8) {
            Hint(title: "Allow Full Access", systemImage: "lock.open",
                 message: "To show your history and snippets, turn on Settings › General › Keyboard › Keyboards › Copiera › Allow Full Access. Copiera never sends what you type.")
            HStack(spacing: 6) {
                Button { model.insertDate() } label: {
                    Label("Today’s Date", systemImage: "calendar").frame(maxWidth: .infinity, minHeight: 34)
                }
                Button { model.insertTime() } label: {
                    Label("Time", systemImage: "clock").frame(maxWidth: .infinity, minHeight: 34)
                }
            }
            .font(.footnote)
            .buttonStyle(KeyStyle())
        }
    }
}

private struct Hint: View {
    let title: LocalizedStringResource
    let systemImage: String
    let message: LocalizedStringResource

    var body: some View {
        VStack(spacing: 4) {
            Label { Text(title) } icon: { Image(systemName: systemImage) }
                .font(.subheadline.weight(.semibold))
            Text(message)
                .font(.footnote)
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
        }
        .padding(.horizontal, 12)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .accessibilityElement(children: .combine)
    }
}

/// Keys look like the system keyboard's: a light rounded fill that dims while pressed.
private struct KeyStyle: ButtonStyle {
    static let shape = RoundedRectangle(cornerRadius: 9, style: .continuous)

    static func fill(pressed: Bool) -> Color {
        Color(uiColor: .systemBackground).opacity(pressed ? 0.45 : 0.8)
    }

    func makeBody(configuration: Configuration) -> some View {
        Key(configuration: configuration)
    }

    private struct Key: View {
        let configuration: ButtonStyleConfiguration
        @Environment(\.isEnabled) private var isEnabled

        var body: some View {
            configuration.label
                .foregroundStyle(isEnabled ? HierarchicalShapeStyle.primary : HierarchicalShapeStyle.tertiary)
                .background(KeyStyle.fill(pressed: configuration.isPressed), in: KeyStyle.shape)
                .contentShape(KeyStyle.shape)
        }
    }
}

/// The globe key must be a UIKit control: iOS shows the keyboard list from its touch events.
private struct NextKeyboardButton: UIViewRepresentable {
    let controller: UIInputViewController

    func makeUIView(context: Context) -> UIButton {
        var configuration = UIButton.Configuration.plain()
        configuration.image = UIImage(systemName: "globe")
        configuration.baseForegroundColor = .label
        let button = UIButton(configuration: configuration)
        button.addTarget(controller, action: #selector(UIInputViewController.handleInputModeList(from:with:)), for: .allTouchEvents)
        button.accessibilityLabel = String(localized: "Next Keyboard")
        return button
    }

    func updateUIView(_ button: UIButton, context: Context) {}
}

private extension KeyboardSnapshot.Clip {
    var preview: String { Self.preview(of: text) }

    /// One line of the start of the text: whitespace runs become single spaces.
    static func preview(of text: String) -> String {
        text.prefix(300).split(whereSeparator: \.isWhitespace).joined(separator: " ")
    }
}

private extension KeyboardSnapshot.Clip.Kind {
    var systemImage: String {
        switch self {
        case .text: "text.alignleft"
        case .link: "link"
        case .code: "chevron.left.forwardslash.chevron.right"
        case .color: "paintpalette"
        case .email: "envelope"
        case .phone: "phone"
        }
    }
}
