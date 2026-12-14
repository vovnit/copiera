import BackgroundTasks
import CopieraCore
import CopieraKit
import SwiftUI

@main
struct CopieraiOSApp: App {
    @State private var model: AppModel?
    @State private var startupError: String?
    @State private var watcher = ClipboardWatcher()
    @Environment(\.scenePhase) private var scenePhase

    static let refreshTask = "io.github.vovnit.copiera.refresh"

    init() {
        do {
            let model = try AppModel.live()
            _model = State(initialValue: model)
            KeyboardFeed.shared.attach(model)
            #if COPIERA_SIDELOAD
            BackgroundCapture.shared.attach(model)
            BackgroundCapture.shared.resumeIfEnabled()
            #endif
        } catch {
            _startupError = State(initialValue: AppModel.describe(error))
        }
    }

    var body: some Scene {
        WindowGroup {
            if let model {
                RootView()
                    .environment(model)
                    .environment(watcher)
                    .onChange(of: scenePhase, initial: true) { _, phase in handle(phase, model: model) }
            } else {
                ContentUnavailableView("Copiera Can’t Open Its History", systemImage: "exclamationmark.triangle",
                                       description: Text(startupError ?? ""))
            }
        }
        .backgroundTask(.appRefresh(Self.refreshTask)) {
            await Self.backgroundRefresh(model: model)
        }
    }

    private func handle(_ phase: ScenePhase, model: AppModel) {
        switch phase {
        case .active:
            Inbox.drain(into: model.engine)
            model.runMaintenance()
            model.reload()
            watcher.check(model: model)
            if model.settings.sync.provider != .none { Task { await model.syncNow(reportErrors: false) } }
            #if COPIERA_SIDELOAD
            Task { await BackgroundCapture.shared.refresh() }
            #endif
        case .background:
            // The keyboard is usually opened next, in another app.
            KeyboardFeed.shared.publish()
            Self.scheduleRefresh()
        default:
            break
        }
    }

    static func scheduleRefresh() {
        let request = BGAppRefreshTaskRequest(identifier: refreshTask)
        request.earliestBeginDate = .now.addingTimeInterval(30 * 60)
        try? BGTaskScheduler.shared.submit(request)
    }

    /// Imports shared items, applies retention and syncs while the app is in the background.
    @MainActor
    static func backgroundRefresh(model existing: AppModel? = nil) async {
        scheduleRefresh()
        guard let model = existing ?? (try? AppModel.live()) else { return }
        Inbox.drain(into: model.engine)
        model.runMaintenance()
        if model.settings.sync.provider != .none { await model.syncNow(reportErrors: false) }
        KeyboardFeed.shared.publish(from: model.engine)
    }
}

struct RootView: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        TabView {
            Tab("History", systemImage: "list.clipboard") { HistoryView() }
            Tab("Snippets", systemImage: "text.badge.plus") {
                NavigationStack { SnippetListView().navigationTitle("Snippets") }
            }
            Tab("Settings", systemImage: "gearshape") { IOSSettingsView() }
        }
        .alert("Copiera", isPresented: Binding(get: { model.message != nil }, set: { if !$0 { model.message = nil } })) {
            Button("OK") { model.message = nil }
        } message: {
            Text(model.message ?? "")
        }
    }
}
