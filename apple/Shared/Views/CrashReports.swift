import SwiftUI

private struct ReportsPreview: View {
    @State private var example = true
    @State private var reports: [String] = []

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if !reports.isEmpty {
                Text(example ? "Nothing is waiting. After a crash, a report of this computer would look like this:" : "These reports are waiting to be sent:")
                    .font(.inter(13)).foregroundStyle(Theme.text2)
            }
            ForEach(Array(reports.enumerated()), id: \.offset) { LogBlock(text: $0.element) }
        }
        .task {
            guard let data = try? await offMain({ try Bridge.api("crash_reports_preview") }),
                  let seen = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return }
            example = seen["example"] as? Bool ?? true
            reports = (seen["reports"] as? [Any] ?? []).compactMap {
                (try? JSONSerialization.data(withJSONObject: $0, options: [.prettyPrinted, .sortedKeys])).map { String(decoding: $0, as: UTF8.self) }
            }
        }
    }
}

/// For players already set up, once; `crash_reports` is "ask" until then.
struct CrashReportsQuestion: ViewModifier {
    @Environment(LauncherStore.self) private var store
    @State private var preview = false

    private var asking: Bool {
        store.ready && !store.onboarding && !store.starting && store.snapshot.root_ok && !store.snapshot.in_game
            && store.snapshot.crash == nil && store.setting("crash_reports")?.string == "ask"
    }

    func body(content: Content) -> some View {
        content.overlay {
            if asking {
                ZStack {
                    Color(red: 8 / 255, green: 9 / 255, blue: 11 / 255).opacity(0.6).ignoresSafeArea()
                    VStack(alignment: .leading, spacing: 14) {
                        Text("Help fix crashes?").font(.inter(17, .semibold))
                        ScrollView {
                            VStack(alignment: .leading, spacing: 12) {
                                Label("Anonymous, encrypted, and only if you say yes.", systemImage: "lock.fill").font(.inter(14, .semibold)).foregroundStyle(Theme.text)
                                Text("When a game ends on an error, openOMSI can send the project a short technical report. Reports of the last 30 days are included.")
                                Text("A report holds only: how and where the program failed, how long the game ran, the version of openOMSI, the system, the type of processor, the memory, the graphics card and its driver, the graphics preset, the map and the bus.")
                                Text("The map and the bus are sent under the name of their folder: a person's name in it is sent too. Someone could also guess whose report it is from a rare graphics card with a rare map.")
                                Text("Never sent: your files, the log, the chat or an identifier. openOMSI never adds your name. Your internet address is not stored, and reports are deleted after 30 days. You can change this at any time in the settings.")
                                HStack {
                                    Button("See exactly what is sent") { preview.toggle() }.buttonStyle(.ghost)
                                    Button("Privacy") { Platform.openURL("https://openomsi.org/privacy/") }.buttonStyle(.ghost)
                                }
                                if preview { ReportsPreview() }
                            }
                            .font(.inter(14)).foregroundStyle(Theme.text2)
                            .frame(maxWidth: .infinity, alignment: .leading)
                        }
                        .scrollBounceBehavior(.basedOnSize)
                        .frame(maxHeight: preview ? 460 : 260)
                        HStack(spacing: 8) {
                            Spacer()
                            Button("No thanks") { answer("off") }.buttonStyle(.secondary)
                            Button("Send reports") { answer("on") }.buttonStyle(.launcher(.primary))
                        }
                    }
                    .padding(20)
                    .frame(maxWidth: 560)
                    .surface(radius: 10)
                    .padding(24)
                }
                .padLayer(3)
            }
        }
    }

    private func answer(_ value: String) {
        store.set("crash_reports", value)
        store.act("save_settings")
    }
}

/// The same question on the last page of the first start: `value` stays "ask" until one is pressed.
struct CrashReportsChoice: View {
    @Binding var value: String
    @State private var preview = false

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Help fix crashes?").font(.inter(15, .semibold))
            Label("Anonymous, encrypted, and only if you say yes.", systemImage: "lock.fill").font(.inter(13, .semibold))
            Text("If a game ends on an error, openOMSI can send the project a short technical report. Never your files, chat or an identifier. openOMSI never adds your name. Reports are deleted after 30 days, and you can change your answer in the settings.")
                .font(.inter(13)).foregroundStyle(Theme.text2).fixedSize(horizontal: false, vertical: true)
            Text("A report holds only: how and where the program failed, how long the game ran, the version of openOMSI, the system, the type of processor, the memory, the graphics card and its driver, the graphics preset, the map and the bus.")
                .font(.inter(13)).foregroundStyle(Theme.text2).fixedSize(horizontal: false, vertical: true)
            Text("The map and the bus are sent under the name of their folder: a person's name in it is sent too. Someone could also guess whose report it is from a rare graphics card with a rare map.")
                .font(.inter(13)).foregroundStyle(Theme.text2).fixedSize(horizontal: false, vertical: true)
            HStack(spacing: 8) {
                pick("on", "Yes").buttonStyle(.launcher(value == "off" ? .plain : .primary))
                pick("off", "No").buttonStyle(.launcher(.plain))
            }
            HStack(spacing: 8) {
                Button("See exactly what is sent") { preview.toggle() }.buttonStyle(.ghost)
                Button("Privacy") { Platform.openURL("https://openomsi.org/privacy/") }.buttonStyle(.ghost)
            }
            if preview { ReportsPreview() }
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Theme.surface2, in: RoundedRectangle(cornerRadius: 8))
    }

    private func pick(_ answer: String, _ label: LocalizedStringKey) -> some View {
        Button { value = answer } label: {
            HStack(spacing: 6) {
                if value == answer { Image(systemName: "checkmark") }
                Text(label)
            }
        }
        .accessibilityAddTraits(value == answer ? .isSelected : [])
    }
}

struct CrashReportsRow: View {
    @Environment(LauncherStore.self) private var store
    @State private var open = false

    var body: some View {
        LabeledRow("Send crash reports") {
            Toggle("", isOn: Binding(get: { store.setting("crash_reports")?.string == "on" }, set: { store.set("crash_reports", $0 ? "on" : "off") }))
                .labelsHidden()
                .toggleStyle(.launcher)
        }
        Button("See exactly what is sent") { open.toggle() }.buttonStyle(.ghost)
        if open { ReportsPreview() }
    }
}
