import AppKit
import Carbon.HIToolbox
import CopieraCore
import CopieraKit
import Observation

/// Selection, mode and keyboard handling for the panel.
@MainActor
@Observable
final class PanelState {
    enum Mode: String, CaseIterable, Identifiable {
        case history, snippets
        var id: String { rawValue }
    }

    let model: AppModel
    private let controller: AppController
    var mode: Mode = .history
    var selection = 0
    var showingUnlock = false
    private(set) var isVisible = false
    /// Bumped to move focus back to the search field.
    var focusToken = 0
    @ObservationIgnored var hide: () -> Void = {}
    @ObservationIgnored private var pendingPaste: (() -> Void)?

    init(model: AppModel, controller: AppController) {
        self.model = model
        self.controller = controller
    }

    var itemCount: Int { mode == .history ? model.cards.count : model.snippets.count }

    func willShow() {
        isVisible = true
        controller.monitor.checkAccess()
        model.search = ""
        model.filter = .all
        model.runMaintenance()
        model.reload()
        model.reloadSnippets()
        selection = 0
        focusToken += 1
    }

    func clampSelection() {
        selection = itemCount > 0 ? min(selection, itemCount - 1) : 0
    }

    func didHide() {
        isVisible = false
        showingUnlock = false
        pendingPaste = nil
    }

    // MARK: Actions

    func activate(_ index: Int, plainText: Bool = false) {
        selection = index
        switch mode {
        case .history:
            guard model.cards.indices.contains(index) else { return }
            paste(model.cards[index], plainText: plainText)
        case .snippets:
            guard model.snippets.indices.contains(index) else { return }
            pasteSnippet(model.snippets[index])
        }
    }

    func paste(_ card: ClipCard, plainText: Bool) {
        do {
            let content = try model.content(of: card)
            model.markUsed(card)
            controller.paste(content, plainText: plainText != model.settings.pastePlainText)
        } catch CopieraError.VaultLocked {
            pendingPaste = { [weak self] in self?.paste(card, plainText: plainText) }
            showingUnlock = true
        } catch {
            model.report(error)
        }
    }

    func unlocked() {
        showingUnlock = false
        let action = pendingPaste
        pendingPaste = nil
        action?()
    }

    private func pasteSnippet(_ snippet: Snippet) {
        let usesClipboard = snippet.body.range(of: "clipboard", options: .caseInsensitive) != nil
        let current = usesClipboard ? NSPasteboard.general.string(forType: .string) : nil
        guard let expansion = model.expand(snippet, clipboard: current) else { return }
        let content = ClipContent(text: expansion.text, html: nil, imagePath: nil, files: [], sensitive: false)
        controller.paste(content, plainText: true)
    }

    var selectedCard: ClipCard? {
        mode == .history && model.cards.indices.contains(selection) ? model.cards[selection] : nil
    }

    // MARK: Keyboard

    /// Returns true when the event was handled (the search field must not see it).
    func handleKey(_ event: NSEvent) -> Bool {
        let flags = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
        let command = flags.contains(.command)
        let shift = flags.contains(.shift)
        switch Int(event.keyCode) {
        case kVK_Escape:
            if !model.search.isEmpty { model.search = "" } else { hide() }
            return true
        case kVK_Return, kVK_ANSI_KeypadEnter:
            if itemCount > 0 { activate(selection, plainText: shift) }
            return true
        case kVK_LeftArrow:
            selection = max(selection - 1, 0)
            return true
        case kVK_RightArrow:
            selection = min(selection + 1, max(itemCount - 1, 0))
            if mode == .history, selection >= model.cards.count - 8 { model.loadMore() }
            return true
        case kVK_Tab:
            mode = mode == .history ? .snippets : .history
            if mode == .snippets { model.reloadSnippets(search: model.search.isEmpty ? nil : model.search) }
            selection = 0
            return true
        case kVK_Delete where command, kVK_ForwardDelete where command:
            if let card = selectedCard { model.delete(card) }
            return true
        default:
            break
        }
        guard command else { return false }
        if let digit = HotKey.digit(for: event), digit <= itemCount {
            activate(digit - 1, plainText: shift)
            return true
        }
        guard let chars = event.charactersIgnoringModifiers?.lowercased() else { return false }
        switch chars {
        case "p":
            if let card = selectedCard { model.togglePin(card) }
            return true
        case "f":
            focusToken += 1
            return true
        default:
            return false
        }
    }
}
