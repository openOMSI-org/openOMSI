import AppKit
import SwiftUI

/// openOMSI on a Mac: this app is the launcher (SwiftUI); the game is the
/// `openomsi` program beside it in the bundle, which the launcher starts as a process of its
/// own for every drive, as on the other computers.
@main
struct OpenOMSIApp: App {
    @State private var store = LauncherStore()
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var delegate

    init() {
        AppLanguage.apply(home: FileManager.default.homeDirectoryForCurrentUser)
        Theme.registerFonts()
    }

    var body: some Scene {
        WindowGroup("openOMSI") {
            LauncherRoot()
                .environment(store)
                .frame(minWidth: store.onboarding ? FirstStart.size.width : 1080, minHeight: store.onboarding ? FirstStart.size.height : 680)
                .preferredColorScheme(.dark)
                .onAppear {
                    Platform.restoreAccess()
                    store.open()
                }
        }
        .windowStyle(.hiddenTitleBar)
        .windowToolbarStyle(.unifiedCompact)
        .defaultSize(NSScreen.main?.visibleFrame.size ?? CGSize(width: 1440, height: 880))
        .commands {
            CommandGroup(replacing: .newItem) {}
        }
    }
}

final class AppDelegate: NSObject, NSApplicationDelegate {
    func applicationWillTerminate(_ notification: Notification) { _ = try? Bridge.call("friends_end") }
    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { true }

    func applicationWillTerminate(_ notification: Notification) { DriveData.shared.saveNotesNow() }
}
