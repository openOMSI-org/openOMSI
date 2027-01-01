import SwiftUI

struct Plugin: Decodable, Identifiable, Sendable {
    var name: String
    var title: String
    var kind: String
    var path: String
    var enabled: Bool
    var state: String?
    var error: String?
    var settings: [Setting]?
    var values: [String: JSON]?
    var access: Access?
    var catalog: String?
    var id: String { name + "/" + kind }

    /// The catalog's entry with a newer version of this plugin.
    func update(in entries: [PluginEntry]) -> PluginEntry? {
        guard let catalog else { return nil }
        let id = (name.hasSuffix("/") ? String(name.dropLast()) : name).lowercased()
        return entries.first { $0.update == true && $0.id == id && $0.installed == catalog }
    }

    struct Setting: Decodable, Sendable {
        var key: String
        var label: String?
        var type: String
        var `default`: JSON?
        var min: Double?
        var max: Double?
        var step: Double?
        var choices: [String]?
    }

    struct Access: Decodable, Sendable {
        var status: String?
        var fingerprint: String?
        var granted: Bool?
        var stale: Bool?
    }
}

struct PluginEntry: Decodable, Identifiable, Sendable {
    var id: String
    var name: String
    var version: String?
    var author: String?
    var description: String?
    var tags: [String]?
    var license: String?
    var installed: String?
    var update: Bool?
    var source: String?
    var removed: Bool?
    var official: Bool?

    private struct Reply: Decodable, Sendable { var plugins: [PluginEntry] }

    static func all() async throws -> [PluginEntry] {
        try await offMain { try Bridge.api(Reply.self, "plugin_catalog").plugins }
    }
}

struct PluginsStatus: Decodable, Sendable {
    var dirs: [String]
    var plugins: [Plugin]
    var trusted: [Trusted]?

    struct Trusted: Decodable, Sendable {
        var name: String
        var fingerprint: String
    }
}

/// Plugins (`launcher/ui/js/pages/plugins.js`): switch, check and set up the game's plugins; install reviewed ones.
struct PluginsPage: View {
    @Environment(LauncherStore.self) private var store
    @State private var tab = "installed"
    @State private var status: PluginsStatus?
    @State private var busy: Set<String> = []
    @State private var editing: Plugin?
    @State private var granting: Plugin?
    @State private var entries: [PluginEntry] = []

    private static let kinds = ["lua": "Lua", "oop": ".oop", "opl": "OMSI", "native": "Native"]

    var body: some View {
        PageScroll("Plugins", subtitle: "Lua and OMSI plugins in the game's plugins folders. One switched off here is left out of the next game; its files and settings stay.", maxWidth: 980) {
            if store.flag("disable_plugins") {
                Notice(text: String(localized: "Plugins are disabled in Settings, so none of them runs."), kind: .warn)
            }
            // (Apple's rules: an app from the store downloads no code)
            if !store.storeBuild {
                UnderlineTabs(items: [("installed", "Installed"), ("browse", "Browse")], selection: $tab)
            }
            if tab == "browse" { PluginCatalog { Task { await read() } } } else { installed }
        }
        .task { await read() }
        .task(id: versions) {
            if !store.storeBuild, !versions.isEmpty, let all = try? await PluginEntry.all() { entries = all }
        }
        .sheet(item: $editing) { p in
            PluginSettings(plugin: p) { Task { await read() } }.launcherSheet(store)
        }
        .confirm("Allow full access", item: $granting) { p in
            Button("Allow full access", role: .destructive) { access(p.name, p.title, true) }
        } message: { p in
            Text(verbatim: [
                tr("Give {name} full access?", ["name": p.title]),
                String(localized: "With full access a plugin leaves the sandbox: it can read and change every file of your account, use the network, run programs and change anything in the game. Only allow plugins you trust as much as a program you install."),
                String(localized: "The access is for the code the game checked last. If the plugin changes, the game asks again."),
                p.access?.fingerprint ?? "",
            ].joined(separator: "\n\n"))
        }
    }

    private var versions: [String] {
        (status?.plugins ?? []).compactMap { p in p.catalog.map { p.name + $0 } }
    }

    @ViewBuilder
    private var installed: some View {
        Card("Installed", actions: status?.dirs.first.map { dir in
            AnyView(Button { Platform.reveal(dir) } label: { Label("Plugins folder", systemImage: "folder") }.buttonStyle(.launcher(.plain, small: true)))
        }) {
            if let status {
                if status.plugins.isEmpty {
                    EmptyState(icon: Page.plugins.icon, text: "No plugin yet. Put a .lua file, a plugin folder or a .oop file into the plugins folder.")
                }
                ForEach(status.plugins) { row($0) }
            } else {
                ProgressView().controlSize(.small)
            }
        }
        let known = Set((status?.plugins ?? []).map { $0.name.lowercased() })
        let orphans = (status?.trusted ?? []).filter { !known.contains($0.name) }
        if !orphans.isEmpty {
            Card("Full access of plugins no longer here", hint: "Plugins you gave full access to that are not in the plugins folders now. Remove what you no longer need.") {
                ForEach(orphans, id: \.name) { o in
                    HStack {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(verbatim: o.name).font(.inter(14))
                            Text(verbatim: o.fingerprint).font(.inter(12)).foregroundStyle(Theme.muted).lineLimit(1).truncationMode(.middle).textSelection(.enabled)
                        }
                        Spacer()
                        icon("xmark", "Take full access away") { access(o.name, o.name, false) }
                    }
                }
            }
        }
    }

    private func row(_ p: Plugin) -> some View {
        let newer = p.update(in: entries)
        return HStack(alignment: .top, spacing: 12) {
            Image(systemName: p.enabled && p.state == "failed" ? "exclamationmark.triangle.fill" : Page.plugins.icon)
                .foregroundStyle(p.enabled && p.state == "failed" ? Theme.danger : Theme.text2).frame(width: 22).padding(.top, 2)
            VStack(alignment: .leading, spacing: 4) {
                Text(verbatim: p.title).font(.inter(14, .medium)).opacity(p.enabled ? 1 : 0.55)
                Text(verbatim: [Self.kinds[p.kind] ?? p.kind, p.catalog.map { "v\($0)" }, p.path].compactMap { $0 }.joined(separator: " - "))
                    .font(.inter(12)).foregroundStyle(Theme.muted).lineLimit(1).truncationMode(.middle)
                if let newer { Tag(text: "\(String(localized: "Update available")): \(p.catalog ?? "") → \(newer.version ?? "")", kind: .warn) }
                if p.enabled { state(p) }
                if let a = p.access { accessTag(a) }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            HStack(spacing: 4) {
                if busy.contains(p.name) { ProgressView().controlSize(.small) }
                if let newer {
                    Button { update(p, newer) } label: { Label("Update", systemImage: "arrow.down.circle") }.buttonStyle(.launcher(.primary, small: true))
                }
                if let a = p.access {
                    if a.granted == true {
                        icon("xmark", "Take full access away") { access(p.name, p.title, false) }
                    } else {
                        let checked = a.fingerprint?.isEmpty == false
                        icon("lock.open", checked ? "Allow full access" : "Start the game once with this plugin: it checks the plugin's code first") { granting = p }.disabled(!checked)
                    }
                }
                if p.settings?.isEmpty == false { icon("slider.horizontal.3", "Settings") { editing = p } }
                Toggle("", isOn: Binding(get: { p.enabled }, set: { toggle(p, $0) })).labelsHidden().toggleStyle(.launcher)
                    .accessibilityLabel(Text(verbatim: p.title))
            }
            .disabled(busy.contains(p.name))
        }
        .padding(.vertical, 4)
    }

    @ViewBuilder
    private func state(_ p: Plugin) -> some View {
        switch p.state {
        case "loaded": Tag(text: String(localized: "Ran in the last game"), kind: .ok)
        case "failed": Tag(text: String(localized: "Did not load in the last game"), kind: .danger)
        case "switched_off": Tag(text: String(localized: "Stopped in the last game after errors"), kind: .warn)
        default: EmptyView()
        }
        if let e = p.error, !e.isEmpty { Text(verbatim: e).font(.inter(12)).foregroundStyle(Theme.danger).textSelection(.enabled) }
    }

    private func accessTag(_ a: Plugin.Access) -> some View {
        if a.granted == true { return Tag(text: String(localized: "Full access"), kind: .warn) }
        if a.stale == true { return Tag(text: String(localized: "Code changed since full access was allowed"), kind: .danger) }
        return Tag(text: a.status == "denied" ? String(localized: "Full access denied in the last game") : String(localized: "Asks for full access"))
    }

    private func icon(_ name: String, _ label: LocalizedStringKey, _ action: @escaping () -> Void) -> some View {
        Button(action: action) { Image(systemName: name) }.buttonStyle(.launcher(.ghost, small: true)).help(label).accessibilityLabel(Text(label))
    }

    private func read() async { if let s = await store.ask(PluginsStatus.self, "plugins_status") { status = s } }

    private func run(_ name: String, _ cmd: String, _ args: [String: Any], _ done: String) {
        busy.insert(name)
        Task {
            if await store.ask(JSON.self, cmd, args) != nil { store.say(done, error: false) }
            await read()
            busy.remove(name)
        }
    }

    private func update(_ p: Plugin, _ entry: PluginEntry) {
        run(p.name, "plugin_install", ["id": entry.id], tr("{name} updated", ["name": p.title]))
    }

    private func toggle(_ p: Plugin, _ on: Bool) {
        run(p.name, "plugin_set_enabled", ["name": p.name, "on": on], tr(on ? "{name} switched on" : "{name} switched off", ["name": p.title]))
    }

    private func access(_ name: String, _ title: String, _ on: Bool) {
        run(name, "plugin_full_access", ["name": name, "on": on], tr(on ? "{name} has full access" : "{name} no longer has full access", ["name": title]))
    }
}

private struct PluginSettings: View {
    @Environment(LauncherStore.self) private var store
    @Environment(\.dismiss) private var dismiss
    var plugin: Plugin
    var saved: () -> Void
    @State private var values: [String: JSON] = [:]

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(verbatim: plugin.title).font(.inter(17, .semibold))
            Scroll {
                VStack(spacing: 12) { ForEach(plugin.settings ?? [], id: \.key) { control($0) } }
            }
            HStack(spacing: 8) {
                Spacer()
                Button("Cancel") { dismiss() }.buttonStyle(.secondary)
                Button("Save") {
                    Task {
                        guard await store.ask(JSON.self, "plugin_settings_save", ["name": plugin.name, "values": values.mapValues(\.any)]) != nil else { return }
                        store.say(String(localized: "Saved"), error: false)
                        saved()
                        dismiss()
                    }
                }.buttonStyle(.primary)
            }
        }
        .padding(20)
        .frame(minWidth: 320, idealWidth: 480, minHeight: 300)
        .background(Theme.surface.ignoresSafeArea())
        .onAppear {
            for s in plugin.settings ?? [] {
                let kept = plugin.values?[s.key]
                values[s.key] = (kept == .null ? nil : kept) ?? s.default ?? .null
            }
        }
    }

    @ViewBuilder
    private func control(_ s: Plugin.Setting) -> some View {
        let label = plainKey(s.label ?? s.key)
        switch s.type {
        case "bool":
            LabeledRow(label) { Toggle("", isOn: Binding(get: { values[s.key]?.bool == true }, set: { values[s.key] = .bool($0) })).labelsHidden().toggleStyle(.launcher) }
        case "number":
            let low = s.min ?? 0, high = max(s.max ?? 100, low), step = s.step.flatMap { $0 > 0 ? $0 : nil }
            SliderField(label: label, value: values[s.key]?.double ?? low, range: low ... high, step: step ?? max((high - low) / 100, 0.0001), format: { String(format: "%g", ($0 * 1000).rounded() / 1000) }) { values[s.key] = .number($0) }
        case "choice":
            LabeledRow(label) { SelectField(options: (s.choices ?? []).map { (value: $0, label: $0) }, selection: values[s.key]?.string ?? "", onChange: { values[s.key] = .string($0) }) }
        default:
            LabeledRow(label) { InputField(prompt: "", text: Binding(get: { values[s.key]?.string ?? "" }, set: { values[s.key] = .string(String($0.prefix(256))) })) }
        }
    }
}

/// The plugins of openOMSI-org/openOMSI-Plugins, to install, update or remove.
private struct PluginCatalog: View {
    @Environment(LauncherStore.self) private var store
    @Environment(\.compactLayout) private var compact
    var changed: () -> Void
    @State private var list: [PluginEntry]?
    @State private var error = ""
    @State private var pictures: [String: String] = [:]
    @State private var query = ""
    @State private var busy: Set<String> = []
    @State private var installing: PluginEntry?
    @State private var removing: PluginEntry?

    var body: some View {
        let shown = (list ?? []).filter { p in query.isEmpty || ([p.name, p.author ?? "", p.description ?? ""] + (p.tags ?? [])).joined(separator: " ").localizedCaseInsensitiveContains(query) }
        VStack(alignment: .leading, spacing: 14) {
            Text("Reviewed, open source plugins of the openOMSI plugin catalog.").font(.inter(13)).foregroundStyle(Theme.muted)
            SearchField(prompt: "Search...", text: $query)
            if !error.isEmpty {
                Notice(text: error, kind: .danger)
                Button { Task { await read() } } label: { Label("Refresh", systemImage: "arrow.clockwise") }.buttonStyle(.secondary)
            } else if list == nil {
                ProgressView().controlSize(.small)
            } else if shown.isEmpty {
                EmptyState(icon: Page.plugins.icon, text: "No plugin matches.")
            }
            LazyVGrid(columns: [GridItem(.adaptive(minimum: compact ? 260 : 280), spacing: 16, alignment: .top)], spacing: 16) {
                ForEach(shown) { card($0) }
            }
        }
        .task {
            await read()
            if let p = try? await offMain({ try Bridge.api([String: String].self, "plugin_pictures") }) { pictures = p }
        }
        .confirm("Install", item: $installing) { p in
            Button("Install") { install(p) }
        } message: { p in
            Text(verbatim: tr("Install {name}?", ["name": p.name]) + "\n\n" + String(localized: "Plugins run code in your game. The catalog's plugins are open source and read by the openOMSI maintainers before they are added; you can read the code first."))
        }
        .confirm("Remove", item: $removing) { p in
            Button("Remove", role: .destructive) { run(p, "plugin_remove", tr("{name} removed", ["name": p.name])) }
        } message: { p in
            Text(verbatim: tr("Remove {name}?", ["name": p.name]) + "\n\n" + String(localized: "Its files, settings and saved data are deleted."))
        }
    }

    private func card(_ p: PluginEntry) -> some View {
        Card {
            DataPicture(url: pictures[p.id], icon: Page.plugins.icon).frame(height: 130).frame(maxWidth: .infinity).clipShape(RoundedRectangle(cornerRadius: 6))
            HStack(spacing: 6) {
                Text(verbatim: p.name).font(.inter(15, .semibold))
                Text(verbatim: p.version ?? p.installed ?? "").font(.inter(12)).foregroundStyle(Theme.muted)
                if p.official == true { Image(systemName: "checkmark.seal.fill").foregroundStyle(Theme.accent).accessibilityLabel(Text("Official openOMSI plugin")) }
            }
            if let a = p.author, p.removed != true { Text(verbatim: tr("by {author}", ["author": a])).font(.inter(12)).foregroundStyle(Theme.muted) }
            Text(verbatim: p.removed == true ? String(localized: "This plugin was taken out of the catalog. It stays in your game until you remove it.") : p.description ?? "")
                .font(.inter(13)).foregroundStyle(Theme.text2).fixedSize(horizontal: false, vertical: true)
            if p.update == true { Tag(text: "\(String(localized: "Update available")): \(p.installed ?? "") → \(p.version ?? "")", kind: .warn) }
            HStack(spacing: 8) {
                if p.removed == true {
                    Tag(text: String(localized: "No longer in the catalog"), kind: .warn)
                } else if p.installed == nil || p.update == true {
                    Button { if p.installed == nil { installing = p } else { install(p) } } label: { Label(p.installed == nil ? "Install" : "Update", systemImage: "arrow.down.circle") }
                        .buttonStyle(.launcher(.primary, small: true))
                } else {
                    Tag(text: String(localized: "Installed"), kind: .ok)
                }
                if busy.contains(p.id) { ProgressView().controlSize(.small) }
                Spacer()
                if let s = p.source { Button { Platform.openURL(s) } label: { Image(systemName: "chevron.left.forwardslash.chevron.right") }.buttonStyle(.launcher(.ghost, small: true)).help("Read the code").accessibilityLabel(Text("Read the code")) }
                if p.installed != nil { Button { removing = p } label: { Image(systemName: "trash") }.buttonStyle(.launcher(.ghost, small: true)).help("Remove").accessibilityLabel(Text("Remove")) }
            }
            .disabled(busy.contains(p.id))
        }
    }

    private func read() async {
        error = ""
        do { list = try await PluginEntry.all() } catch { self.error = error.localizedDescription }
    }

    private func install(_ p: PluginEntry) {
        run(p, "plugin_install", tr(p.installed == nil ? "{name} installed" : "{name} updated", ["name": p.name]))
    }

    private func run(_ p: PluginEntry, _ cmd: String, _ done: String) {
        busy.insert(p.id)
        Task {
            if await store.ask(JSON.self, cmd, ["id": p.id]) != nil { store.say(done, error: false) }
            await read()
            changed()
            busy.remove(p.id)
        }
    }
}

/// A picture that came as a `data:` address, or an icon in its place.
struct DataPicture: View {
    var url: String?
    var icon: String

    var body: some View {
        ZStack {
            Theme.surface2
            if let image { image.resizable().scaledToFill() } else { Image(systemName: icon).font(.system(size: 24)).foregroundStyle(Theme.muted) }
        }
        .accessibilityHidden(true)
    }

    private var image: Image? {
        guard let url, url.hasPrefix("data:image/"), let comma = url.firstIndex(of: ","), let data = Data(base64Encoded: String(url[url.index(after: comma)...])) else { return nil }
        #if os(iOS)
        return UIImage(data: data).map { Image(uiImage: $0) }
        #else
        return NSImage(data: data).map { Image(nsImage: $0) }
        #endif
    }
}
