import SwiftUI

/// Mods between players: turned on only through the terms, as in the web launcher
/// (`launcher/ui/js/session-mods.js`; `terms` is raised together with `MOD_TERMS` there).
struct ModSharingRow: View {
    static let terms = 1

    @Environment(LauncherStore.self) private var store
    @State private var reading = false
    @State private var read = false

    private var on: Bool { (store.setting("mod_sharing")?.int ?? 0) >= Self.terms }

    var body: some View {
        LabeledRow("Share mods with other players") {
            Toggle("", isOn: Binding(get: { on }, set: { wanted in
                read = false
                reading = wanted
                if !wanted { store.set("mod_sharing", 0) }
            }))
            .labelsHidden()
            .toggleStyle(.launcher)
        }
        if reading {
            VStack(alignment: .leading, spacing: 12) {
                Text("Your bus goes to the players you meet, and theirs come to you, only where its author allows it with a file in the mod's folder. Paid and protected mods never go.")
                // (`take_host_mods` stays off here: there is no view of a session's mods to ask in)
                Text("In this launcher their buses are not downloaded yet: one you lack is shown as another bus.")
                Text("Free to download does not mean free to pass on. You answer for what leaves this computer: never add the author's file to a mod that is not yours.")
                Text("A game you host passes no mods on. Only dedicated servers do, and an admin there approves each bus first.")
                Text("Your bus is encrypted on its way and sealed on the server, but the key is there too: whoever runs that server can read its files.")
                Text("What comes from others is checked, kept apart from your own mods and never replaces them.")
                Text("You can turn this off at any time. If these terms change, you are asked again.")
                Toggle("I have read this and agree", isOn: $read).toggleStyle(.launcher)
                HStack(spacing: 8) {
                    Spacer()
                    Button("Cancel") { reading = false }.buttonStyle(.secondary)
                    Button("Turn on sharing") {
                        store.set("mod_sharing", Self.terms)
                        reading = false
                    }
                    .buttonStyle(.launcher(.primary))
                    .disabled(!read)
                }
            }
            .font(.inter(14)).foregroundStyle(Theme.text2)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}
