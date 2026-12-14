import AppKit
import CopieraCore
import CopieraKit

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    let model: AppModel
    let controller: AppController

    override init() {
        do {
            model = try AppModel.live()
        } catch {
            let alert = NSAlert()
            alert.messageText = String(localized: "Copiera cannot open its history")
            alert.informativeText = AppModel.describe(error)
            alert.runModal()
            exit(1)
        }
        controller = AppController(model: model)
        super.init()
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        controller.start()
    }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        controller.prepareForTermination()
        return .terminateNow
    }

    func applicationWillTerminate(_ notification: Notification) {
        model.lock()
    }
}
