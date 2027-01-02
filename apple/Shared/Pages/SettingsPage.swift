import SwiftUI

/// The Settings page: the rows of `SettingsSchema`, every change saved at once.
struct SettingsPage: View {
    @Environment(LauncherStore.self) private var store
    @Environment(\.compactLayout) private var compact
    @AppStorage("settings-tab") private var tab = "graphics"
    @AppStorage("settings-group") private var group = ""
    @AppStorage("settings-favourites") private var favourites = ""
    @State private var query = ""
    @State private var page = SettingsSchema.Page()
    @State private var facts = SettingsFacts()

    private struct Key: Equatable {
        var settings: [String: JSON]
        var tab, group, favourites, query: String
        var facts: SettingsFacts
    }

    private var simple: Bool { page.simple == true }
    private var view: String { store.setting("settings_view")?.string == "advanced" ? "advanced" : "simple" }
    private var searching: Bool { !query.trimmingCharacters(in: .whitespaces).isEmpty }

    var body: some View {
        PageScroll("Settings", subtitle: "Every change is saved at once; the game reads them when it starts.") {
            SearchField(prompt: "Search all settings", text: $query)
            HStack {
                Segmented(items: [("simple", "Simple"), ("advanced", "Advanced")], selection: view) { store.set("settings_view", $0) }
                Spacer(minLength: 0)
            }
            if !searching {
                UnderlineTabs(items: [("favourites", "Favourite settings")] + page.tabs.map { ($0.id, plainKey($0.label)) }, selection: Binding(get: { page.tab }, set: { tab = $0; group = "" }))
                if page.tab != "favourites", !simple, page.groups.count > 1 {
                    SettingsGroups(groups: page.groups, selection: page.group) { group = $0 }
                }
                if page.tab == "graphics", simple || page.group == "quality" { Card { AutoSetupBlock() } }
            }
            if page.tab == "ailists", !searching {
                AiListsView()
            } else {
                rows
                if simple { advanced }
            }
        }
        .task { facts = await SettingsFacts.read() }
        .onChange(of: Key(settings: store.snapshot.settings, tab: tab, group: group, favourites: favourites, query: query, facts: facts), initial: true) { _, k in
            var view: [String: Any] = ["tab": k.tab, "group": k.group, "query": k.query, "favourites": k.favourites]
            view["levels"] = SettingsSchema.shared.levels(k.settings["graphics"]?.string ?? "")
            if k.settings["settings_view"]?.string != "advanced" {
                view["defaults"] = SettingsSchema.shared.defaults
            }
            page = SettingsSchema.shared.page(k.settings, facts.env(store), view)
        }
    }

    private var rows: some View {
        let named = searching || page.tab == "favourites"
        let place = simple ? page.tabs.first { $0.id == page.tab } : page.groups.first { $0.id == page.group }
        let title: LocalizedStringKey = searching ? "Search results" : page.tab == "favourites" ? "Favourite settings" : plainKey(place?.label ?? "")
        let count = page.rows.filter(\.control).count
        return Card(title, actions: simple ? nil : AnyView(Text(tr("{n} options", ["n": "\(count)"])).font(.inter(12.5)).foregroundStyle(Theme.muted))) {
            if page.rows.isEmpty {
                EmptyState(icon: searching ? "magnifyingglass" : "star", title: searching ? "No setting matches this search" : "No favourite settings yet", text: searching ? "Try a setting name or its English key." : "Use the star beside a setting to keep it here.")
            }
            ForEach(page.rows) { row in
                VStack(alignment: .leading, spacing: 2) {
                    if named { Text(verbatim: row.advanced == true ? "\(row.path) · \(String(localized: "Advanced"))" : row.path).font(.inter(11.5)).foregroundStyle(Theme.muted) }
                    HStack(spacing: 8) {
                        SettingRow(row: row)
                        if row.control, row.steps == nil, !(simple && page.tab == "graphics") { star(row) }
                    }
                }
            }
        }
        .id("\(page.tab)/\(page.group)/\(searching)/\(simple)")
    }

    private var advanced: some View {
        HStack(spacing: 12) {
            Group {
                if let n = page.changed, n > 0 { Text(verbatim: tr("Advanced settings changed: {n}", ["n": "\(n)"])) } else { Text("Every single setting, for fine tuning") }
            }.font(.inter(12.5)).foregroundStyle(Theme.muted).fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 0)
            Button { store.set("settings_view", "advanced") } label: { Label("Advanced settings", systemImage: "slider.horizontal.3") }.buttonStyle(.secondary)
        }
    }

    private func star(_ row: SettingsSchema.Row) -> some View {
        let on = page.favourites?.contains(row.id) == true
        return Button { favourites = SettingsSchema.shared.star(favourites, row.id) } label: {
            Image(systemName: on ? "star.fill" : "star").font(.system(size: 13)).foregroundStyle(on ? Theme.accent : Theme.muted)
                .frame(width: compact ? 34 : 26, height: compact ? 44 : 30).contentShape(Rectangle())
        }
        .buttonStyle(.padPlain)
        .accessibilityLabel(Text(verbatim: tr(on ? "Remove from favourites: {name}" : "Add to favourites: {name}", ["name": row.label])))
    }
}

/// What the rows need beside the settings: the languages, and the choices only this device knows.
struct SettingsFacts: Equatable {
    var languages: [[String: String]] = []
    var choices: [String: [[String]]] = [:]

    static func read() async -> SettingsFacts {
        var f = SettingsFacts()
        struct Language: Decodable { var code: String; var name: String? }
        f.languages = ((try? Bridge.get([Language].self, "languages")) ?? []).map { ["code": $0.code, "name": $0.name ?? $0.code] }
        for key in ["voice_input_device", "ui_theme_pack"] {
            f.choices[key] = try? await offMain { try Bridge.api([[String]].self, "setting_choices", ["key": key]) }
        }
        return f
    }

    @MainActor
    func env(_ store: LauncherStore) -> [String: Any] {
        ["platform": store.platform, "store": store.storeBuild, "languages": languages, "choices": choices]
    }
}

/// The parts of a settings tab, on one line that scrolls where it is too long.
struct SettingsGroups: View {
    var groups: [SettingsSchema.Named]
    var selection: String
    var onChange: (String) -> Void

    var body: some View {
        Scroll(.horizontal) {
            Segmented(items: groups.map { ($0.id, plainKey($0.label)) }, selection: selection, onChange: onChange)
        }
        .scrollIndicators(.never)
    }
}

/// The rows of these settings, for another page (Controls).
struct SettingRows: View {
    @Environment(LauncherStore.self) private var store
    var keys: [String]

    init(_ keys: String...) { self.keys = keys }

    var body: some View {
        ForEach(SettingsSchema.shared.page(store.snapshot.settings, SettingsFacts().env(store), ["keys": keys]).rows) { SettingRow(row: $0) }
    }
}

/// A text as it is, already in the player's language: no lookup, no Markdown.
func plainKey(_ text: String) -> LocalizedStringKey { "\(text)" }

/// One row of the settings schema.
struct SettingRow: View {
    @Environment(LauncherStore.self) private var store
    var row: SettingsSchema.Row

    var body: some View {
        switch row.type {
        case "section": SectionTitle(plainKey(row.label)).padding(.top, 8)
        case "note": Text(verbatim: row.label).font(.inter(12.5)).foregroundStyle(Theme.muted).fixedSize(horizontal: false, vertical: true)
        case "select":
            LabeledRow(plainKey(row.label), detail: row.help, warn: row.warn) {
                SelectField(options: options, selection: row.value ?? "", onChange: change)
            }
        case "toggle":
            LabeledRow(plainKey(row.label), detail: row.help, warn: row.warn) {
                Toggle("", isOn: Binding(get: { row.on == true }, set: change)).labelsHidden().toggleStyle(.launcher)
                    .accessibilityLabel(Text(verbatim: row.label))
            }
        case "slider":
            SliderField(label: plainKey(row.label), value: row.number ?? 0, range: (row.min ?? 0) ... max(row.max ?? 1, row.min ?? 0), step: row.step ?? 0.01, format: { SettingsSchema.shared.format(row, $0) }, help: row.help.isEmpty ? nil : row.help) { change(($0 * 10000).rounded() / 10000) }
                .padding(.vertical, 2)
        case "text": SettingText(row: row)
        case "button":
            HStack {
                Button(action: press) { Label(plainKey(row.label), systemImage: row.controls == nil ? "arrow.counterclockwise" : row.controls == 1 ? "gamecontroller" : "keyboard") }.buttonStyle(.secondary)
                Spacer()
            }
        default: custom
        }
    }

    private var options: [(value: String, label: String)] {
        let list = (row.options ?? []).filter { $0.count > 1 }.map { (value: $0[0], label: $0[1]) }
        let now = row.value ?? ""
        return now.isEmpty || list.contains { $0.value == now } ? list : list + [(value: now, label: now)]
    }

    private func change(_ value: Any) {
        store.act("settings", ["values": SettingsSchema.shared.change(row, store.snapshot.settings, value)])
    }

    private func press() {
        if let tab = row.controls {
            store.controlsTab = tab == 1 ? "devices" : "keys"
            store.show(.controls)
        } else {
            change("")
        }
    }

    @ViewBuilder
    private var custom: some View {
        let phone = store.platform == "ios"
        switch row.key {
        case "preset": PresetRow(mode: store.setting("graphics")?.string ?? "vanilla_plus")
        case "optimise": OptimiseBlock()
        case "profiles": GraphicsProfiles()
        case "radio": RadioStations()
        case "corner": CornerRow(fallback: phone ? "top-center" : "bottom-left", phone: phone)
        case "driver_character": DriverCharacterRow()
        case "theme":
            LabeledRow("Interface theme") {
                SelectField(options: [(value: "dark", label: String(localized: "Dark")), (value: "light", label: String(localized: "Light theme"))], selection: store.setting("ui_theme")?.string ?? "dark") { store.act("settings", ["values": ["ui_theme": $0]]) }
            }
        case "version": VersionRow()
        case "reset": ResetRow()
        case "crash_reports": CrashReportsRow()
        case "mod_sharing": ModSharingRow()
        case "support": SupportRow()
        default: EmptyView()
        }
    }
}

/// A text of the settings file, kept once the field is left; `check` names the command that reads it first.
struct SettingText: View {
    @Environment(LauncherStore.self) private var store
    var row: SettingsSchema.Row
    @State private var text = ""
    @FocusState private var focused: Bool

    var body: some View {
        LabeledRow(plainKey(row.label), detail: row.help) {
            InputField(prompt: plainKey(row.placeholder ?? ""), text: $text, onSubmit: keep).focused($focused)
        }
        .onChange(of: row.value ?? "", initial: true) { _, v in text = v }
        .onChange(of: focused) { _, on in if !on { keep() } }
        .onDisappear(perform: keep)
    }

    private func keep() {
        let stored = row.value ?? ""
        guard text != stored else { return }
        do {
            if let check = row.check, !check.isEmpty { text = try Bridge.api(String.self, check, ["text": text]) }
            if text != stored { store.set(row.key, text) }
        } catch {
            store.say(error.localizedDescription, error: true)
            text = stored
        }
    }
}

struct VersionRow: View {
    @Environment(LauncherStore.self) private var store

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if !store.storeBuild { UpdateRow() }
            HStack {
                Text(verbatim: "openOMSI \(store.version) (\(store.build))").font(.inter(12)).foregroundStyle(Theme.muted)
                Spacer()
                Button("Privacy") { Platform.openURL("https://openomsi.org/privacy/") }.buttonStyle(.ghost)
            }
        }
    }
}

struct ResetRow: View {
    @Environment(LauncherStore.self) private var store
    @State private var confirming = false

    var body: some View {
        HStack {
            Button { confirming = true } label: { Label("Reset all settings...", systemImage: "arrow.counterclockwise") }
                .buttonStyle(.destructive)
            Spacer()
        }
        .confirm("Reset every setting?", isPresented: $confirming) {
            Button("Reset", role: .destructive, action: reset)
        } message: {
            Text("Graphics, sound, controllers and game settings go back to how they came. The language, the drivers, the key bindings and the game folder stay.")
        }
    }

    private func reset() {
        do {
            guard var defaults = try JSONSerialization.jsonObject(with: Bridge.api("settings_defaults")) as? [String: Any] else { return }
            if let l = store.setting("language") { defaults["language"] = l.any }
            store.act("settings", ["values": defaults, "replace": true])
            store.act("save_settings")
            store.say(String(localized: "Every setting is back to how it came."), error: false)
        } catch {
            store.say(error.localizedDescription, error: true)
        }
    }
}

struct SupportRow: View {
    @Environment(LauncherStore.self) private var store

    var body: some View {
        HStack {
            Button("Export diagnostics") {
                do {
                    let path = try Bridge.get(String.self, "act", ["do": "diagnostics"])
                    store.say(tr("Support package saved: {path}", ["path": path]), error: false)
                    Platform.reveal(path)
                } catch {
                    store.say(error.localizedDescription, error: true)
                }
            }
            .buttonStyle(.secondary)
            Spacer()
        }
    }
}

struct CornerRow: View {
    @Environment(LauncherStore.self) private var store
    var fallback: String
    var phone = false

    var body: some View {
        let cur = store.setting("navigator_corner")?.string ?? fallback
        LabeledRow("Corner") {
            HStack {
                Spacer(minLength: 0)
                Grid(horizontalSpacing: 6, verticalSpacing: 6) {
                    if phone {
                        GridRow { corner("top-left", "Top left", cur); corner("top-center", "Centre", cur); corner("top-right", "Top right", cur) }
                        GridRow { corner("bottom-left", "Bottom left", cur); Color.clear; corner("bottom-right", "Bottom right", cur) }
                    } else {
                        GridRow { corner("top-left", "Top left", cur); corner("top-right", "Top right", cur) }
                        GridRow { corner("bottom-left", "Bottom left", cur); corner("bottom-right", "Bottom right", cur) }
                    }
                }
                .padding(5)
                .frame(width: phone ? 150 : 110, height: 64)
                .background(Theme.surface2, in: RoundedRectangle(cornerRadius: 6, style: .continuous))
            }
        }
    }

    private func corner(_ value: String, _ label: LocalizedStringKey, _ cur: String) -> some View {
        Button { store.set("navigator_corner", value) } label: {
            RoundedRectangle(cornerRadius: 3, style: .continuous).fill(cur == value ? Theme.accent : Theme.surface3)
        }
        .buttonStyle(.padPlain)
        .accessibilityLabel(Text(label))
        .accessibilityAddTraits(cur == value ? .isSelected : [])
        .help(Text(label))
    }
}

/// The quality presets, Low to Ultra (`graphics_presets`; each sets the graphics mode too): the one
/// the settings match now, else "Custom".
struct PresetRow: View {
    @Environment(LauncherStore.self) private var store
    var mode: String
    @State private var presets: [(String, [String: JSON])] = []
    @State private var loadedFor = ""

    var body: some View {
        LabeledRow("Quality preset") {
            SelectField(options: presets.map { (value: $0.0, label: $0.0) } + [(value: "custom", label: String(localized: "Custom"))], selection: current, onChange: { name in
                if let p = presets.first(where: { $0.0 == name }) {
                    store.act("settings", ["values": p.1.mapValues(\.any)])
                }
            })
        }
        .onAppear(perform: load)
        .onChange(of: mode) { _, _ in load() }
    }

    private var current: String {
        presets.first { p in p.1.allSatisfy { k, v in matches(store.setting(k), v) } }?.0 ?? "custom"
    }

    private func matches(_ a: JSON?, _ b: JSON) -> Bool {
        guard let a else { return false }
        if a == b { return true }
        if let x = a.double, let y = b.double { return abs(x - y) < 1e-6 }
        return a.string == b.string
    }

    private func load() {
        guard loadedFor != mode else { return }
        loadedFor = mode
        struct P: Decodable { var name: String; var values: [String: JSON] }
        presets = ((try? Bridge.get([P].self, "graphics_presets", ["mode": mode])) ?? []).map { ($0.name, $0.values) }
    }
}

/// The graphics settings saved under a name, loaded again in one go.
struct GraphicsProfiles: View {
    @Environment(LauncherStore.self) private var store
    @State private var names: [String] = []
    @State private var selected = ""
    @State private var name = ""
    @State private var confirmDelete = false

    var body: some View {
        VStack(spacing: 8) {
            LabeledRow("Saved profile") {
                SelectField(options: names.isEmpty ? [(value: "", label: String(localized: "No saved profiles"))] : names.map { (value: $0, label: $0) }, selection: selected, onChange: { selected = $0; name = $0 })
            }
            HStack {
                Button { store.act("graphics_profile_load", ["name": selected]) } label: { Label("Load", systemImage: "square.and.arrow.down") }
                    .buttonStyle(.launcher(.plain, wide: true)).disabled(selected.isEmpty)
                Button { confirmDelete = true } label: { Label("Delete", systemImage: "trash") }
                    .buttonStyle(.launcher(.danger, wide: true)).disabled(selected.isEmpty)
            }
            HStack {
                InputField(prompt: "Profile name", text: $name)
                Button { store.act("graphics_profile_save", ["name": name]); reload() } label: { Label("Save", systemImage: "square.and.arrow.down.on.square") }
                    .buttonStyle(.primary).disabled(name.trimmingCharacters(in: .whitespaces).isEmpty)
            }
        }
        .onAppear(perform: reload)
        .confirm("Delete", isPresented: $confirmDelete) {
            Button("Delete", role: .destructive) { store.act("graphics_profile_delete", ["name": selected]); reload() }
        } message: {
            Text(verbatim: selected)
        }
    }

    private func reload() {
        names = ((try? Bridge.get([String: JSON].self, "graphics_profiles")) ?? [:]).keys.sorted()
        if !names.contains(selected) { selected = names.first ?? "" }
    }
}
