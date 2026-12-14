import CopieraCore
import CopieraKit
import SwiftUI

/// The bottom panel: search, filters, history/snippets switch and a horizontal strip of cards.
struct PanelView: View {
    @Environment(AppModel.self) private var model
    @Environment(AppController.self) private var controller
    @Environment(PanelState.self) private var state
    @Environment(\.openSettings) private var openSettings
    @FocusState private var searchFocused: Bool

    var body: some View {
        @Bindable var model = model
        @Bindable var state = state
        VStack(spacing: 10) {
            HStack(spacing: 12) {
                TextField("Search", text: $model.search, prompt: Text("Type to search"))
                    .textFieldStyle(.plain)
                    .font(.title3)
                    .focused($searchFocused)
                    .frame(minWidth: 180, maxWidth: 320)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 7)
                    .background(.quaternary, in: .capsule)
                if state.mode == .history {
                    FilterBar(selection: $model.filter)
                } else {
                    Spacer()
                }
                Picker("Show", selection: $state.mode) {
                    Image(systemName: "clock").tag(PanelState.Mode.history).accessibilityLabel("History")
                    Image(systemName: "text.badge.plus").tag(PanelState.Mode.snippets).accessibilityLabel("Snippets")
                }
                .pickerStyle(.segmented)
                .labelsHidden()
                .fixedSize()
                .help("History / Snippets (Tab)")
                Menu {
                    Button("Settings…") {
                        state.hide()
                        NSApp.activate()
                        openSettings()
                    }
                    Toggle("Pause Saving", isOn: Binding(
                        get: { !model.settings.captureEnabled },
                        set: { paused in model.updateSettings { $0.captureEnabled = !paused } }
                    ))
                    if model.vault.state == .unlocked { Button("Lock Sensitive Items") { model.lock() } }
                    Divider()
                    Button("Quit Copiera") { controller.quit() }
                } label: {
                    Image(systemName: "ellipsis.circle")
                }
                .menuStyle(.button)
                .buttonStyle(.borderless)
                .menuIndicator(.hidden)
                .fixedSize()
            }
            if controller.pasteboardAccessDenied {
                AccessBanner()
            }
            content
        }
        .padding(14)
        .glassEffect(.regular, in: .rect(cornerRadius: 26))
        .onChange(of: state.focusToken, initial: true) { searchFocused = true }
        .onChange(of: model.search) { _, value in
            state.selection = 0
            if state.mode == .snippets { model.reloadSnippets(search: value.isEmpty ? nil : value) }
        }
        .onChange(of: model.filter) { state.selection = 0 }
        .onChange(of: state.mode) { _, mode in
            state.selection = 0
            if mode == .snippets { model.reloadSnippets(search: model.search.isEmpty ? nil : model.search) }
        }
        .onChange(of: model.cards.count) { state.clampSelection() }
        .onChange(of: model.snippets.count) { state.clampSelection() }
        .sheet(isPresented: $state.showingUnlock) {
            UnlockView { state.unlocked() }
                .environment(model)
        }
        .alert("Copiera", isPresented: Binding(get: { state.isVisible && model.message != nil }, set: { if !$0 { model.message = nil } })) {
            Button("OK") { model.message = nil }
        } message: {
            Text(model.message ?? "")
        }
    }

    @ViewBuilder
    private var content: some View {
        switch state.mode {
        case .history where model.cards.isEmpty:
            if model.search.isEmpty && model.filter == .all {
                ContentUnavailableView("Nothing Copied Yet", systemImage: "list.clipboard",
                                       description: Text("Copy something and it appears here."))
                    .frame(maxHeight: .infinity)
            } else {
                ContentUnavailableView("No Matches", systemImage: "magnifyingglass",
                                       description: Text("Try another search or filter."))
                    .frame(maxHeight: .infinity)
            }
        case .history:
            strip(count: model.cards.count) { index in
                let card = model.cards[index]
                CardView(card: card, shortcutIndex: index, isSelected: index == state.selection)
                    .contextMenu { CardMenu(card: card, index: index) }
                    .onAppear { if index == model.cards.count - 1 { model.loadMore() } }
            }
        case .snippets where model.snippets.isEmpty:
            ContentUnavailableView("No Snippets", systemImage: "text.badge.plus",
                                   description: Text("Create snippets in Settings, or right-click an item › Save as Snippet."))
                .frame(maxHeight: .infinity)
        case .snippets:
            strip(count: model.snippets.count) { index in
                SnippetCardView(snippet: model.snippets[index], isSelected: index == state.selection)
            }
        }
    }

    private func strip<Card: View>(count: Int, @ViewBuilder card: @escaping (Int) -> Card) -> some View {
        ScrollViewReader { proxy in
            ScrollView(.horizontal) {
                LazyHStack(spacing: 10) {
                    ForEach(0..<count, id: \.self) { index in
                        card(index)
                            .frame(width: 230)
                            .id(index)
                            .onTapGesture { state.activate(index) }
                    }
                }
                .padding(.horizontal, 2)
                .padding(.vertical, 4)
            }
            .scrollIndicators(.never)
            .onChange(of: state.selection) { _, index in
                withAnimation(.snappy(duration: 0.15)) { proxy.scrollTo(index, anchor: .center) }
            }
        }
    }
}

private struct CardMenu: View {
    let card: ClipCard
    let index: Int
    @Environment(AppModel.self) private var model
    @Environment(PanelState.self) private var state

    var body: some View {
        Button("Paste") { state.activate(index) }
        Button("Paste as Plain Text") { state.activate(index, plainText: true) }
        Divider()
        Button(card.pinned ? "Unpin" : "Pin") { model.togglePin(card) }
        Button(card.sensitive == nil ? "Mark as Sensitive" : "Mark as Not Sensitive") { model.toggleSensitive(card) }
        Button("Save as Snippet") { model.saveAsSnippet(card) }
        Divider()
        Button("Delete", role: .destructive) { model.delete(card) }
    }
}

/// Shown when macOS paste privacy blocks background reads.
private struct AccessBanner: View {
    var body: some View {
        HStack {
            Image(systemName: "hand.raised.fill").foregroundStyle(.orange)
            Text("Copiera can’t see new copies. Allow it in System Settings › Privacy & Security › Paste from Other Apps.")
                .font(.callout)
            Spacer()
            Button("Open Settings") {
                if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Pasteboard") {
                    NSWorkspace.shared.open(url)
                }
            }
        }
        .padding(10)
        .background(.orange.opacity(0.12), in: .rect(cornerRadius: 12))
    }
}
