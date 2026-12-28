import SwiftUI

/// Named sets of every key and controller setting (`launcher/ui/js/pages/input-profiles.js`); a bus can have its own.
struct InputProfiles: View {
    @Environment(LauncherStore.self) private var store
    var changed: () -> Void
    @State private var list = Reply()
    @State private var naming: Naming?
    @State private var name = ""
    @State private var deleting = false

    struct Reply: Decodable, Sendable {
        var active: String?
        var `default`: String?
        var profiles: [String] = []
        var buses: [String: String] = [:]
    }

    enum Naming: Identifiable { case copy, rename; var id: Self { self } }

    var body: some View {
        let active = list.active ?? ""
        let bus = store.choice.bus
        Card("Profile", hint: "A profile keeps every key and every controller setting. Before each drive the launcher switches to the bus's own profile, or to the default one.") {
            HStack(spacing: 8) {
                if !list.profiles.isEmpty {
                    SelectField(options: list.profiles.map { ($0, $0) }, selection: active, onChange: use).frame(maxWidth: 280)
                }
                Button { name = active.isEmpty ? "" : "\(active) 2"; naming = .copy } label: { Label("Duplicate", systemImage: "plus.square.on.square") }.buttonStyle(.launcher(.plain, small: true))
                if !active.isEmpty {
                    Button { name = active; naming = .rename } label: { Image(systemName: "pencil") }.buttonStyle(.launcher(.ghost, small: true)).help("Rename the profile").accessibilityLabel(Text("Rename the profile"))
                    if list.profiles.count > 1 {
                        Button { deleting = true } label: { Image(systemName: "trash") }.buttonStyle(.launcher(.ghost, small: true)).help("Delete").accessibilityLabel(Text("Delete"))
                    }
                }
                Spacer(minLength: 0)
            }
            if !active.isEmpty {
                ToggleRow(label: "Default for every bus", isOn: list.default == active) { on in run("input_profile_default", ["name": on ? active : NSNull()]) }
                if !bus.isEmpty {
                    ToggleRow(label: plainKey(tr("Use for {bus}", ["bus": busName(bus)])), isOn: list.buses[key(bus)] == active) { on in run("input_profile_assign", ["bus": bus, "name": on ? active : NSNull()]) }
                }
            }
            ForEach(list.buses.sorted { $0.key < $1.key }, id: \.key) { b, n in
                Text(verbatim: "\(busName(b)): \(n)").font(.inter(12.5)).foregroundStyle(Theme.muted)
            }
        }
        .task { if let r = await store.ask(Reply.self, "input_profiles") { list = r } }
        .sheet(item: $naming) { n in
            VStack(alignment: .leading, spacing: 14) {
                Text(n == .copy ? "Duplicate" : "Rename the profile").font(.inter(17, .semibold))
                Field("Profile name") { InputField(prompt: "", text: $name, onSubmit: { save(n) }) }
                HStack(spacing: 8) {
                    Spacer()
                    Button("Cancel") { naming = nil }.buttonStyle(.secondary)
                    Button("Save") { save(n) }.buttonStyle(.primary).disabled(name.trimmingCharacters(in: .whitespaces).isEmpty)
                }
            }
            .padding(20).frame(minWidth: 320).background(Theme.surface.ignoresSafeArea()).launcherSheet(store)
        }
        .confirm("Delete this profile?", isPresented: $deleting) {
            Button("Delete", role: .destructive) {
                // (the profile in use cannot be deleted: the default one, or another, takes its place first)
                guard let next = list.default.flatMap({ $0 == active ? nil : $0 }) ?? list.profiles.first(where: { $0 != active }) else { return }
                Task {
                    guard await ask("input_profile_switch", ["name": next]) else { return }
                    changed()
                    if await ask("input_profile_delete", ["name": active]) { inUse(next) }
                }
            }
        } message: {
            Text(verbatim: active)
        }
    }

    private func key(_ bus: String) -> String { bus.trimmingCharacters(in: .whitespaces).replacingOccurrences(of: "\\", with: "/").lowercased() }

    private func busName(_ file: String) -> String {
        store.lists.vehicles.first { key($0.file) == key(file) }?.name ?? file.stem
    }

    private func save(_ n: Naming) {
        let new = name.trimmingCharacters(in: .whitespaces)
        guard !new.isEmpty else { return }
        naming = nil
        if n == .rename { return run("input_profile_rename", ["old": list.active ?? "", "new": new]) }
        Task {
            guard await ask("input_profile_create", ["name": new]) else { return }
            changed()
            inUse(new)
        }
    }

    private func use(_ n: String) {
        Task {
            guard await ask("input_profile_switch", ["name": n]) else { return }
            changed()
            inUse(n)
        }
    }

    private func inUse(_ n: String) { store.say(tr("Profile {name} in use", ["name": n]), error: false) }
    private func run(_ cmd: String, _ args: [String: Any]) { Task { _ = await ask(cmd, args) } }

    private func ask(_ cmd: String, _ args: [String: Any]) async -> Bool {
        await Pads.shared.settle()
        guard let r = await store.ask(Reply.self, cmd, args) else { return false }
        list = r
        return true
    }
}
