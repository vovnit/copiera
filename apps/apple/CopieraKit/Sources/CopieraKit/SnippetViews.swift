import CopieraCore
import SwiftUI

/// Snippet list with create / edit / delete, used in macOS Settings and the iOS Snippets tab.
public struct SnippetListView: View {
    @Environment(AppModel.self) private var model
    @State private var editing: EditingSnippet?
    @State private var search = ""

    public init() {}

    public var body: some View {
        List {
            if model.snippets.isEmpty {
                ContentUnavailableView(
                    "No Snippets",
                    systemImage: "text.badge.plus",
                    description: Text("Save text you type often. Placeholders like {{date}} and {{clipboard}} are filled in when you paste.")
                )
            }
            ForEach(model.snippets) { snippet in
                Button {
                    editing = EditingSnippet(draft: SnippetDraft(
                        id: snippet.id, title: snippet.title, body: snippet.body,
                        keyword: snippet.keyword, folder: snippet.folder
                    ))
                } label: {
                    VStack(alignment: .leading, spacing: 2) {
                        HStack {
                            Text(snippet.title).font(.headline)
                            if let k = snippet.keyword {
                                Text(k).font(.caption.monospaced()).foregroundStyle(.secondary)
                            }
                        }
                        Text(snippet.body).font(.callout).foregroundStyle(.secondary).lineLimit(2)
                    }
                }
                .buttonStyle(.plain)
                .swipeActions { Button("Delete", role: .destructive) { model.delete(snippet) } }
                .contextMenu { Button("Delete", role: .destructive) { model.delete(snippet) } }
            }
        }
        .searchable(text: $search)
        .onChange(of: search) { _, value in model.reloadSnippets(search: value.isEmpty ? nil : value) }
        .onDisappear {
            if !search.isEmpty {
                search = ""
                model.reloadSnippets()
            }
        }
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Button("New Snippet", systemImage: "plus") { editing = EditingSnippet(draft: SnippetDraft(title: "", body: "")) }
            }
        }
        .sheet(item: $editing) { item in SnippetEditor(draft: item.draft) }
    }
}

/// Sheet identity for the editor (a new draft has no id yet).
struct EditingSnippet: Identifiable {
    let id = UUID()
    var draft: SnippetDraft
}

struct SnippetEditor: View {
    @State var draft: SnippetDraft
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var error: String?

    var body: some View {
        NavigationStack {
            Form {
                TextField("Title", text: $draft.title)
                TextField("Keyword", text: optional(\.keyword), prompt: Text(verbatim: ";sig"))
                TextField("Folder", text: optional(\.folder))
                Section {
                    TextEditor(text: $draft.body)
                        .font(.body.monospaced())
                        .frame(minHeight: 160)
                } header: {
                    Text("Text")
                } footer: {
                    Text(verbatim: "{{date}} {{time}} {{date:%d/%m/%Y}} {{clipboard}} {{cursor}}")
                        .font(.caption.monospaced())
                }
                if let error { Text(error).foregroundStyle(.red) }
            }
            .formStyle(.grouped)
            .navigationTitle(draft.id == nil ? "New Snippet" : "Edit Snippet")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save") {
                        do {
                            try model.save(draft)
                            dismiss()
                        } catch {
                            self.error = AppModel.describe(error)
                        }
                    }
                    .disabled(draft.body.isEmpty)
                }
            }
        }
        #if os(macOS)
        .frame(minWidth: 460, minHeight: 420)
        #endif
    }

    private func optional(_ keyPath: WritableKeyPath<SnippetDraft, String?>) -> Binding<String> {
        Binding(
            get: { draft[keyPath: keyPath] ?? "" },
            set: { draft[keyPath: keyPath] = $0.isEmpty ? nil : $0 }
        )
    }
}
