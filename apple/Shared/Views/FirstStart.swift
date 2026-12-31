#if os(macOS)
import AppKit
import SwiftUI

/// The first start on a Mac: OMSI 2 found, the game set up, the first drive one click away.
struct FirstStart: View {
    @Environment(LauncherStore.self) private var store
    @State private var step = 0
    @State private var missing: [String] = []
    @State private var steam = false
    @State private var level = ""
    @State private var reports = "ask"

    static let size = CGSize(width: 820, height: 700)

    private static let stops: [LocalizedStringKey] = ["OMSI 2", "Graphics", "Controls", "Driving", "Start"]

    var body: some View {
        ZStack {
            Theme.surface.ignoresSafeArea()
            VStack(spacing: 0) {
                banner
                route.padding(.horizontal, 24).padding(.top, 22).padding(.bottom, 8)
                switch step {
                case 0: find
                case 1 ... 3: AutoSetupSheet(stop: $step) { step = 4 }
                default: ready
                }
            }
            .ignoresSafeArea()
        }
        .onAppear {
            step = store.onboardingStep
            Self.resizeWindow(small: true)
        }
        .onDisappear { Self.resizeWindow(small: false) }
        .onDrop(of: [.fileURL], isTargeted: nil) { items in
            guard step == 0, let item = items.first else { return false }
            _ = item.loadObject(ofClass: URL.self) { url, _ in
                guard let url else { return }
                Task { @MainActor in take(url) }
            }
            return true
        }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            if step == 0, !store.snapshot.root_ok { store.act("root", ["path": ""]) }
        }
    }

    private static var frameBefore: NSRect?

    private static func resizeWindow(small: Bool) {
        // (the window's own minimum follows the page first)
        DispatchQueue.main.async {
            guard let window = NSApp.windows.first(where: { $0.canBecomeMain }), !window.styleMask.contains(.fullScreen),
                let screen = (window.screen ?? NSScreen.main)?.visibleFrame
            else { return }
            if small {
                frameBefore = window.frame
                window.setFrame(NSRect(x: screen.midX - size.width / 2, y: screen.midY - size.height / 2, width: size.width, height: size.height), display: true)
            } else {
                // (closed in the assistant, the window comes back at the assistant's size)
                window.setFrame(frameBefore.flatMap { $0.width > size.width ? $0 : nil } ?? screen, display: true)
                frameBefore = nil
            }
        }
    }

    private var banner: some View {
        Color.clear.frame(height: 160)
            .overlay { Image("FirstStart").resizable().scaledToFill() }
            .clipped()
            .overlay { LinearGradient(stops: [.init(color: Theme.surface.opacity(0), location: 0.6), .init(color: Theme.surface, location: 1)], startPoint: .top, endPoint: .bottom) }
            .overlay(alignment: .topTrailing) {
                Text(tr("Community photo by: \"{author}\"", ["author": "Neokill"])).font(.inter(11)).foregroundStyle(.white).shadow(color: .black.opacity(0.8), radius: 2, y: 1).padding(12)
            }
    }

    private var route: some View {
        HStack(alignment: .top, spacing: 0) {
            ForEach(Self.stops.indices, id: \.self) { i in
                VStack(spacing: 6) {
                    HStack(spacing: 0) {
                        line(shown: i > 0, done: i <= step)
                        Image(systemName: i < step ? "checkmark" : "bus.fill")
                            .font(.system(size: 12, weight: .bold))
                            .foregroundStyle(i <= step ? Theme.accentText : .clear)
                            .frame(width: 28, height: 28)
                            .background(i <= step ? Theme.accent : Theme.surface3, in: Circle())
                        line(shown: i < Self.stops.count - 1, done: i < step)
                    }
                    Text(Self.stops[i]).font(.inter(12, i == step ? .semibold : .regular)).foregroundStyle(i == step ? Theme.text : Theme.muted)
                }
                .accessibilityElement(children: .combine)
                .accessibilityAddTraits(i == step ? .isSelected : [])
            }
        }
    }

    private func line(shown: Bool, done: Bool) -> some View {
        Rectangle().fill(!shown ? .clear : done ? Theme.accent : Theme.surface3).frame(height: 4)
    }

    private func page<Content: View, Buttons: View>(_ title: LocalizedStringKey, @ViewBuilder content: () -> Content, @ViewBuilder buttons: () -> Buttons) -> some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(title).font(.inter(26, .bold))
            Scroll {
                VStack(alignment: .leading, spacing: 12) { content() }
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            HStack(spacing: 10) { buttons() }
        }
        .padding(24)
    }

    private var find: some View {
        page("Welcome to openOMSI") {
            if store.snapshot.root_ok {
                Label { Text("OMSI 2 was found.").font(.inter(15, .semibold)) } icon: { Image(systemName: "checkmark").foregroundStyle(Theme.ok) }
                Text(verbatim: store.snapshot.config.root).font(.inter(12.5)).foregroundStyle(Theme.muted).textSelection(.enabled)
                HStack(spacing: 10) {
                    StatTile(icon: "map.fill", value: count(store.snapshot.counts.maps), label: "Maps", ground: Theme.surface2)
                    StatTile(icon: "bus.fill", value: count(store.snapshot.counts.vehicles), label: "Buses", ground: Theme.surface2)
                }
                Button(action: choose) { Label("Choose another folder", systemImage: "folder.fill") }.buttonStyle(.ghost)
                incomplete
            } else {
                Text("openOMSI plays the content of your own copy of OMSI 2 (Steam or another copy): the game itself is not included.")
                    .font(.inter(14.5)).foregroundStyle(Theme.text2).fixedSize(horizontal: false, vertical: true)
                incomplete
                way("folder.fill", "I already have it: choose the folder", "Or drop the folder onto this window.", action: choose)
                way(nil, "Download from Steam", "Your own copy, from your Steam account") { steam.toggle() }
                if steam { SteamCard() }
                way("arrow.up.right.square", "I do not have OMSI 2 yet", "It is sold on Steam. Install it, then come back here: it is found by itself.") {
                    Platform.openURL("https://store.steampowered.com/app/252530/")
                }
                Button { store.act("root", ["path": ""]) } label: { Label("Check again", systemImage: "magnifyingglass") }.buttonStyle(.ghost)
            }
        } buttons: {
            Button("Not now", action: leave).buttonStyle(.ghost)
            Spacer()
            Button("Next") { step = 1 }.buttonStyle(.launcher(.primary, big: true)).disabled(!store.snapshot.root_ok)
        }
    }

    @ViewBuilder private var incomplete: some View {
        if !missing.isEmpty {
            Notice(text: String(localized: "This is not a complete OMSI 2 installation.") + "\n" + missing.joined(separator: ", "), kind: .danger)
        }
    }

    private func way(_ icon: String?, _ title: LocalizedStringKey, _ help: LocalizedStringKey, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack(spacing: 14) {
                Group { if let icon { Image(systemName: icon).font(.system(size: 20)) } else { SteamLogo(size: 20) } }.frame(width: 28).foregroundStyle(Theme.text2)
                VStack(alignment: .leading, spacing: 2) {
                    Text(title).font(.inter(14, .semibold))
                    Text(help).font(.inter(12.5)).foregroundStyle(Theme.muted).multilineTextAlignment(.leading)
                }
                Spacer(minLength: 0)
            }
            .padding(12)
            .frame(maxWidth: .infinity, minHeight: 58, alignment: .leading)
            .background(Theme.surface2, in: RoundedRectangle(cornerRadius: 8))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    private var ready: some View {
        page("All set!") {
            if let bus = store.bus, let map = store.map {
                Facts(rows: [("Map", map.title), ("Bus", bus.name)] + (level.isEmpty ? [] : [("Graphics", tr(level))]))
            } else {
                HStack(spacing: 8) {
                    ProgressView().controlSize(.small)
                    Text("Reading the buses…").font(.inter(12.5)).foregroundStyle(Theme.muted)
                }
            }
            CrashReportsChoice(value: $reports)
        } buttons: {
            Button("Back") { step = 3 }.buttonStyle(.secondary)
            Spacer()
            Button("See the launcher first", action: finish).buttonStyle(.ghost).disabled(reports == "ask")
            if let lesson = store.tutorials.first {
                Button("Start the tutorial") { finish(); store.tutorial(lesson.n) }.buttonStyle(.launcher(.plain, big: true)).disabled(reports == "ask")
            }
            Button("Start driving") {
                finish()
                store.act("free", ["on": true])
                store.start()
            }
            .buttonStyle(.launcher(.primary, big: true)).disabled(store.bus == nil || store.map == nil || reports == "ask")
        }
        .onAppear {
            store.loadTutorials()
            if reports == "ask" { reports = store.setting("crash_reports")?.string ?? "ask" }
            level = (try? Bridge.api(JSON.self, "auto_setup_status"))?["preset"]?.string ?? ""
        }
    }

    private func count(_ n: Int) -> String {
        store.snapshot.loading_content && n == 0 ? "…" : String(n)
    }

    private func choose() {
        Platform.pick(folder: true) { url in
            guard let url else { return }
            Task { @MainActor in take(url) }
        }
    }

    private func take(_ url: URL) {
        Task { @MainActor in
            _ = url.startAccessingSecurityScopedResource()
            switch await store.lookForGame(at: url.path) {
            case .found:
                _ = Platform.keepAccess(url)
                missing = []
            case .missing(let m):
                url.stopAccessingSecurityScopedResource()
                missing = m
            default:
                url.stopAccessingSecurityScopedResource()
            }
        }
    }

    private func finish() {
        store.set("crash_reports", reports)
        store.act("save_settings")
        leave()
    }

    private func leave() {
        let defaults = UserDefaults.standard
        defaults.set(true, forKey: "onboarded")
        // (without OMSI 2 the settings are still to be chosen, once it is there)
        if store.snapshot.root_ok { defaults.set(true, forKey: "auto-setup-offered") }
        store.closeOnboarding()
    }
}
#endif
