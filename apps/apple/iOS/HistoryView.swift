import CopieraCore
import CopieraKit
import SwiftUI
import UniformTypeIdentifiers

/// Grid of cards. Tap copies; long-press for more. Search and filters at the top.
struct HistoryView: View {
    @Environment(AppModel.self) private var model
    @Environment(ClipboardWatcher.self) private var watcher
    @State private var copiedID: String?
    @State private var unlockFor: ClipCard?
    @State private var detail: ClipCard?
    @State private var settingUpPasscode = false
    @AppStorage("passcodeOfferDismissed") private var passcodeOfferDismissed = false

    private let columns = [GridItem(.adaptive(minimum: 160, maximum: 260), spacing: 12)]

    var body: some View {
        @Bindable var model = model
        NavigationStack {
            ScrollView {
                if watcher.hasNewContent { NewClipboardBanner() }
                if showPasscodeOffer {
                    PasscodeOfferBanner(setUp: { settingUpPasscode = true }, dismiss: { passcodeOfferDismissed = true })
                }
                if model.cards.isEmpty {
                    emptyState
                        .padding(.top, 48)
                } else {
                    LazyVGrid(columns: columns, spacing: 12) {
                        ForEach(model.cards) { card in
                            CardView(card: card)
                                .frame(height: card.category == .image ? 200 : 170)
                                .overlay(alignment: .center) { if copiedID == card.id { CopiedBadge() } }
                                .onTapGesture { copy(card) }
                                .contextMenu { menu(for: card) }
                                .onAppear { if card.id == model.cards.last?.id { model.loadMore() } }
                        }
                    }
                    .padding(.horizontal)
                    .animation(.default, value: model.cards.map(\.id))
                }
            }
            .navigationTitle("Clipboard")
            .searchable(text: $model.search, prompt: "Search history")
            .safeAreaInset(edge: .top) {
                FilterBar(selection: $model.filter)
                    .padding(.horizontal)
                    .padding(.bottom, 6)
            }
            .refreshable { await model.syncNow() }
            .sheet(item: $unlockFor) { card in
                UnlockView { copy(card) }
                    .presentationDetents([.medium])
            }
            .sheet(item: $detail) { card in ClipDetailView(card: card) }
            .sheet(isPresented: $settingUpPasscode) { PasscodeSheet(mode: .setUp) }
            .sensoryFeedback(.success, trigger: copiedID)
        }
    }

    /// Offered once, when the first sensitive item shows up and nothing protects it yet.
    private var showPasscodeOffer: Bool {
        !passcodeOfferDismissed && model.vault.state == .notSetUp && model.cards.contains { $0.sensitive != nil }
    }

    @ViewBuilder
    private var emptyState: some View {
        if model.search.isEmpty && model.filter == .all {
            ContentUnavailableView {
                Label("Nothing Saved Yet", systemImage: "list.clipboard")
            } description: {
                Text("Copy something, then open Copiera — or share to Copiera from any app.")
            }
        } else if model.search.isEmpty {
            ContentUnavailableView("No Matches", systemImage: "magnifyingglass",
                                   description: Text("Try another search or filter."))
        } else {
            ContentUnavailableView.search(text: model.search)
        }
    }

    @ViewBuilder
    private func menu(for card: ClipCard) -> some View {
        Button("Copy", systemImage: "doc.on.doc") { copy(card) }
        if card.sensitive == nil {
            Button("Open", systemImage: "arrow.up.left.and.arrow.down.right") { detail = card }
            if let text = try? model.content(of: card).text {
                ShareLink(item: text) { Label("Share", systemImage: "square.and.arrow.up") }
            }
        }
        Button(card.pinned ? "Unpin" : "Pin", systemImage: card.pinned ? "pin.slash" : "pin") { model.togglePin(card) }
        Button(card.sensitive == nil ? "Mark as Sensitive" : "Mark as Not Sensitive",
               systemImage: card.sensitive == nil ? "lock" : "lock.open") { model.toggleSensitive(card) }
        Button("Save as Snippet", systemImage: "text.badge.plus") { model.saveAsSnippet(card) }
        Divider()
        Button("Delete", systemImage: "trash", role: .destructive) { model.delete(card) }
    }

    private func copy(_ card: ClipCard) {
        do {
            let content = try model.content(of: card)
            watcher.write(content)
            model.markUsed(card)
            copiedID = card.id
            Task {
                try? await Task.sleep(for: .seconds(1.2))
                if copiedID == card.id { copiedID = nil }
            }
        } catch CopieraError.VaultLocked {
            unlockFor = card
        } catch {
            model.report(error)
        }
    }
}

private struct CopiedBadge: View {
    var body: some View {
        Label("Copied", systemImage: "checkmark.circle.fill")
            .font(.headline)
            .padding(.horizontal, 14)
            .padding(.vertical, 8)
            .glassEffect(.regular, in: .capsule)
            .transition(.scale.combined(with: .opacity))
    }
}

/// Suggests a passcode for sensitive items; without one they are deleted after a while.
private struct PasscodeOfferBanner: View {
    let setUp: () -> Void
    let dismiss: () -> Void
    @Environment(AppModel.self) private var model

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Label("Protect sensitive items", systemImage: "lock.shield").font(.headline)
            Text("Copiera hid a password or key. Set a passcode to keep such items encrypted; without one they are deleted after \(Int(model.settings.unprotectedSensitiveTtlMinutes)) minutes.")
                .font(.subheadline)
                .foregroundStyle(.secondary)
            HStack {
                Spacer()
                Button("Not Now", action: dismiss).buttonStyle(.borderless)
                Button("Set Up Passcode", action: setUp).buttonStyle(.borderedProminent)
            }
        }
        .padding()
        .glassEffect(.regular, in: .rect(cornerRadius: 20))
        .padding(.horizontal)
        .padding(.bottom, 8)
    }
}

/// Offered when the clipboard changed and automatic reading is off. The system Paste button
/// reads the clipboard without a permission prompt because the user tapped it.
private struct NewClipboardBanner: View {
    @Environment(AppModel.self) private var model
    @Environment(ClipboardWatcher.self) private var watcher

    var body: some View {
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 2) {
                Text("New on the clipboard").font(.headline)
                Text("Tap Paste to save it to your history.").font(.subheadline).foregroundStyle(.secondary)
            }
            Spacer()
            PasteButton(supportedContentTypes: ClipboardWatcher.supportedTypes) { providers in
                Task { @MainActor in
                    if let request = await ClipboardWatcher.read(providers) { model.capture(request) }
                    watcher.markSeen()
                }
            }
            .labelStyle(.iconOnly)
            .buttonBorderShape(.capsule)
            Button("Dismiss", systemImage: "xmark") { watcher.markSeen() }
                .labelStyle(.iconOnly)
                .buttonStyle(.borderless)
                .foregroundStyle(.secondary)
        }
        .padding()
        .glassEffect(.regular, in: .rect(cornerRadius: 20))
        .padding(.horizontal)
        .padding(.bottom, 8)
    }
}

/// Full view of a non-sensitive item with selectable text.
private struct ClipDetailView: View {
    let card: ClipCard
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            ScrollView {
                let content = try? model.content(of: card)
                VStack(alignment: .leading, spacing: 12) {
                    if let path = content?.imagePath, let image = UIImage(contentsOfFile: path) {
                        Image(uiImage: image).resizable().scaledToFit().clipShape(.rect(cornerRadius: 12))
                    }
                    if let text = content?.text {
                        Text(text)
                            .font(card.category == .code ? .body.monospaced() : .body)
                            .textSelection(.enabled)
                    }
                    ForEach(content?.files ?? [], id: \.self) { Label($0, systemImage: "doc") }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding()
            }
            .navigationTitle(card.sourceLabel)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
        }
    }
}
