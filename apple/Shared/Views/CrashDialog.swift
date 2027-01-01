import SwiftUI

struct CrashReport: Decodable, Equatable {
    var what: String
    var tail: String

    var lost: Bool { what.contains("graphics device was lost") }
    var silent: Bool { what.contains("closed without a word") }

    func report(version: String, os: String) -> String {
        "openOMSI \(version) (\(os))\n\(what)\n\n\(tail)"
    }

    func issueURL(version: String, os: String) -> String {
        let gap = "\n...\n"
        let (machine, end) = tail.range(of: gap).map { (String(tail[..<$0.lowerBound]), String(tail[$0.upperBound...])) } ?? ("", tail)
        let about = machine.isEmpty ? "" : "The computer:\n```\n\(machine)\n```\n\n"
        let body = { (lines: [String]) in "openOMSI \(version) on \(os)\n\n```\n\(what)\n```\n\n\(about)The end of the log:\n```\n\(lines.joined(separator: "\n"))\n```\n" }
        let lines = end.components(separatedBy: "\n")
        let title = "Crash: \(String(what.prefix(80)))"
        let url = { (shown: Int) in "https://github.com/openOMSI-org/openOMSI/issues/new?title=\(encode(title))&body=\(encode(body(Array(lines.suffix(shown)))))" }
        // GitHub's sign-in page gets the address encoded once more, and fails on it from about 6000.
        var shown = 0
        while shown < lines.count, encode(url(shown + 1)).count <= 5000 { shown += 1 }
        return url(shown)
    }

    private func encode(_ s: String) -> String {
        s.addingPercentEncoding(withAllowedCharacters: CharacterSet(charactersIn: "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_.!~*'()")) ?? s
    }
}

struct CrashContent: View {
    @Environment(LauncherStore.self) private var store
    var crash: CrashReport

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(crash.what).font(.inter(14)).foregroundStyle(Theme.text).textSelection(.enabled)
            Text(hint).font(.inter(13.5)).foregroundStyle(Theme.text2).fixedSize(horizontal: false, vertical: true)
            if !crash.tail.isEmpty { LogBlock(text: crash.tail).frame(maxHeight: 220) }
        }
    }

    private var hint: LocalizedStringKey {
        if crash.lost && store.platform == "macos" { return "The graphics driver stopped the game. Updating the graphics driver usually helps; Settings → Graphics API can switch to OpenGL." }
        if crash.silent { return "The system closed the game while it was running, typically because the device ran out of memory (RAM). Lowering texture resolution or reducing AI traffic in Settings helps prevent memory exhaustion." }
        return "Copy the report (the end of the game's log), or open a GitHub issue with it: it tells what went wrong on this computer."
    }
}

struct CrashButtons: View {
    @Environment(LauncherStore.self) private var store
    var crash: CrashReport
    var close: () -> Void

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 8) { links; answers }
            VStack(alignment: .trailing, spacing: 8) { HStack(spacing: 8) { links }; HStack(spacing: 8) { answers } }
        }
    }

    @ViewBuilder private var links: some View {
        if crash.silent {
            Button { close(); store.page = .settings; store.phoneTab = "settings" } label: { Label("Settings", systemImage: "slider.horizontal.3") }.buttonStyle(.ghost)
        } else {
            Button { copyText(report); Platform.openURL(crash.issueURL(version: store.version, os: store.platform)) } label: { Label("Report on GitHub", systemImage: "arrow.up.forward.square") }.buttonStyle(.ghost)
        }
        Button("Troubleshooting") { close(); store.show(.troubleshoot) }.buttonStyle(.ghost)
    }

    @ViewBuilder private var answers: some View {
        Button { copyText(report); store.say(String(localized: "The report is copied: paste it into a GitHub issue or a message."), error: false) } label: { Label("Copy report", systemImage: "doc.on.doc") }
            .buttonStyle(.primary)
        Button("Close", action: close).buttonStyle(.secondary)
    }

    private var report: String { crash.report(version: store.version, os: store.platform) }
}
