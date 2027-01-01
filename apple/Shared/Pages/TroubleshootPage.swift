import SwiftUI

/// What is wrong with a bus, a pack or an install, read from what the launcher holds already.
struct Problem: Identifiable, Hashable {
    enum Kind: String { case bus, pack, mod, general }
    struct Issue: Hashable { var code: String; var error = false; var text: String; var items: [String] = [] }
    var kind: Kind
    var target: String
    var name: String
    var issues: [Issue]
    var id: String { "\(kind.rawValue):\(target)" }
    var keys: [String] { issues.map { "\(id):\($0.code)" } }
    var errors: Int { issues.filter(\.error).count }
}

extension LauncherStore {
    var problems: [Problem] {
        var out: [Problem] = []
        for j in snapshot.jobs where j.state == "failed" {
            out.append(Problem(kind: .mod, target: "\(j.id)", name: j.name, issues: [.init(code: "install", error: true, text: j.message.isEmpty ? String(localized: "failed") : j.message, items: j.warnings)]))
        }
        for w in snapshot.mods?.waiting ?? [] {
            out.append(Problem(kind: .pack, target: w, name: w, issues: [.init(code: "waiting", text: String(localized: "Packs installed before the bus they belong to: they go in once it is there."))]))
        }
        for v in lists.vehicles {
            guard let packs = v.missing_packs, !packs.isEmpty else { continue }
            out.append(Problem(kind: .bus, target: v.file, name: v.name.isEmpty ? v.file : v.name, issues: [.init(code: "packs", text: tr("Parts of this bus come from packs that are not installed: {packs}", ["packs": packs.joined(separator: ", ")]))]))
        }
        if let w = snapshot.mods?.hof_warnings, !w.isEmpty {
            out.append(Problem(kind: .general, target: "hof", name: String(localized: "Map HOF issue"), issues: [.init(code: "hof", text: String(localized: "Some map HOF files could not be added. Check launcher.log for details."), items: w)]))
        }
        return out.sorted { ($0.errors > 0 ? 0 : 1, $0.name) < ($1.errors > 0 ? 0 : 1, $1.name) }
    }
}

/// Troubleshooting (`launcher/ui/js/pages/troubleshoot.js`); the model test and the caches are for computers.
struct TroubleshootPage: View {
    @Environment(LauncherStore.self) private var store
    @State private var tab = "overview"
    @State private var bus = ""

    var body: some View {
        PageScroll("Troubleshooting", subtitle: "Packs waiting for their bus, buses missing parts, map HOF files and failed installs. Install what is missing, then scan again.") {
            if store.platform != "ios" {
                UnderlineTabs(items: [("overview", "Overview"), ("content", "Model test")], selection: $tab)
            }
            if tab == "content" {
                ModelTest(bus: bus).id(bus)
                LiveLog()
            } else {
                LastGame()
                Problems(check: store.platform == "ios" ? nil : { bus = $0; tab = "content" })
                if store.platform != "ios" { CacheCard() }
            }
        }
    }
}

private struct LastGame: View {
    @Environment(LauncherStore.self) private var store
    @State private var game: Game?
    @State private var read = false
    @State private var applied: Set<String> = []

    struct Game: Decodable, Sendable {
        var at: Double
        var findings: [Finding]
        var report: String
        var answered: Bool
        var issue: String
    }

    struct Finding: Decodable, Sendable {
        var level, text, evidence: String
        var items: [String]
        var fix: Fix?
    }

    struct Fix: Decodable, Sendable {
        var key: String
        var value: JSON
        var label: String
    }

    var body: some View {
        Card("Last game", actions: game.map { g in
            AnyView(Text(verbatim: Date(timeIntervalSince1970: g.at).formatted(.relative(presentation: .named))).font(.inter(12.5)).foregroundStyle(Theme.muted))
        }) {
            if let game {
                if game.findings.isEmpty { EmptyState(icon: "checkmark", text: "No known problem was found in the last game. If something went wrong, copy the report and ask for help with it.") }
                ForEach(Array(game.findings.enumerated()), id: \.offset) { _, f in row(f) }
                Text("No answer that helps? Open a GitHub issue: the report and the end of the log are already in it. Read it through before you send it.").font(.inter(12.5)).foregroundStyle(Theme.muted).fixedSize(horizontal: false, vertical: true)
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 8) { buttons(game) }
                    VStack(alignment: .leading, spacing: 8) { buttons(game) }
                }
            } else if read {
                EmptyState(icon: "info.circle", text: "No game has left a log yet.")
            } else {
                ProgressView().controlSize(.small)
            }
        }
        .task {
            game = await store.ask(Game?.self, "last_game") ?? nil
            read = true
        }
    }

    @ViewBuilder
    private func buttons(_ game: Game) -> some View {
        Button {
            copyText(game.report)
            Platform.openURL(game.issue)
        } label: { Label("Report on GitHub", systemImage: "arrow.up.forward.square") }
            .buttonStyle(.launcher(game.answered ? .plain : .primary, small: true))
        Button("Copy report") {
            copyText(game.report)
            store.say(String(localized: "The report is copied: paste it into a GitHub issue or a message."), error: false)
        }.buttonStyle(.launcher(.plain, small: true))
    }

    @ViewBuilder
    private func row(_ f: Finding) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Notice(text: f.text, kind: f.level == "error" ? .danger : f.level == "warn" ? .warn : .info)
            ForEach(Array(f.items.enumerated()), id: \.offset) { _, x in
                Text(verbatim: "• \(x)").font(.inter(12.5)).foregroundStyle(Theme.text2).textSelection(.enabled).fixedSize(horizontal: false, vertical: true)
            }
            Text(verbatim: f.evidence).font(.inter(12)).foregroundStyle(Theme.muted).textSelection(.enabled).fixedSize(horizontal: false, vertical: true)
            if let fix = f.fix, !applied.contains(fix.key), let value = (fix.value.string as Any?) ?? fix.value.bool {
                Button(fix.label) {
                    store.set(fix.key, value)
                    applied.insert(fix.key)
                    store.say(String(localized: "Saved. It counts from the next start of the game."), error: false)
                }.buttonStyle(.launcher(.primary, small: true))
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

private struct Problems: View {
    @Environment(LauncherStore.self) private var store
    var check: ((String) -> Void)?
    @State private var show = "all"
    @State private var query = ""
    @State private var open: String?
    @State private var scanning = false
    @State private var scanned: Date?
    @State private var resolved = 0

    var body: some View {
        let all = store.problems
        let kinds = Dictionary(grouping: all, by: Self.filter)
        let kind = kinds[show] == nil ? "all" : show
        let shown = (kind == "all" ? all : kinds[kind] ?? []).filter { query.isEmpty || "\($0.name) \($0.target)".localizedCaseInsensitiveContains(query) }
        Card("Problems by content", actions: AnyView(Button { Task { await scan() } } label: { Label(scanning ? "Scanning..." : "Scan again", systemImage: "arrow.clockwise") }.buttonStyle(.launcher(.primary, small: true)).disabled(scanning))) {
            if let scanned { Text(verbatim: tr("Last scan: {when}", ["when": scanned.formatted(.relative(presentation: .named))])).font(.inter(12.5)).foregroundStyle(Theme.muted) }
            if resolved > 0 { Notice(text: tr("{n} problems resolved since the last scan", ["n": "\(resolved)"])) }
            if !all.isEmpty {
                Scroll(.horizontal) {
                    Segmented(items: [("all", "All"), ("bus", "Buses"), ("pack", "Packs"), ("other", "Other")].filter { $0.0 == "all" || kinds[$0.0] != nil }, selection: kind) { show = $0 }
                }
                .scrollIndicators(.never)
                SearchField(prompt: "Search...", text: $query)
            }
            if shown.isEmpty { EmptyState(icon: "checkmark", text: all.isEmpty ? "No problems found." : "Nothing matches.") }
            LazyVStack(spacing: 4) {
                ForEach(shown) { p in
                    ListItem(title: p.name, subtitle: p.issues.first?.text ?? "", icon: Self.icon(p.kind), selected: open == p.id) { open = open == p.id ? nil : p.id } trailing: {
                        Tag(text: p.errors > 0 ? "\(String(localized: "errors")): \(p.errors)" : "\(String(localized: "warnings")): \(p.issues.count)", kind: p.errors > 0 ? .danger : .warn)
                    }
                    if open == p.id { detail(p) }
                }
            }
        }
    }

    private func detail(_ p: Problem) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            ForEach(p.issues, id: \.code) { i in
                Text(verbatim: i.text).font(.inter(13)).textSelection(.enabled).fixedSize(horizontal: false, vertical: true)
                ForEach(Array(i.items.prefix(50).enumerated()), id: \.offset) { _, t in
                    Text(verbatim: "• \(t)").font(.inter(12.5)).foregroundStyle(Theme.muted).textSelection(.enabled)
                }
            }
            if p.kind == .mod {
                Button("Clear finished") { _ = try? Bridge.api("mods_clear_finished"); store.act("mods") }.buttonStyle(.launcher(.plain, small: true))
            }
            if p.kind == .bus, let check {
                Button { check(p.target) } label: { Label("Check in model test", systemImage: "bus") }.buttonStyle(.launcher(.plain, small: true))
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.leading, 44).padding(.trailing, 12).padding(.bottom, 10)
    }

    private static func filter(_ p: Problem) -> String { p.kind == .bus || p.kind == .pack ? p.kind.rawValue : "other" }
    private static func icon(_ k: Problem.Kind) -> String {
        switch k {
        case .bus: "bus.fill"
        case .pack: "puzzlepiece.fill"
        case .mod: "arrow.down.circle"
        case .general: "exclamationmark.triangle.fill"
        }
    }

    private func scan() async {
        scanning = true
        let before = Set(store.problems.flatMap(\.keys))
        store.act("reload")
        store.act("mods")
        repeat { try? await Task.sleep(for: .milliseconds(400)) } while store.snapshot.loading_content && !Task.isCancelled
        let now = Set(store.problems.flatMap(\.keys))
        resolved = before.subtracting(now).count
        scanned = Date()
        scanning = false
        store.say(tr("{n} problems resolved, {m} left", ["n": "\(resolved)", "m": "\(now.count)"]), error: false)
    }
}

private struct CacheCard: View {
    @Environment(LauncherStore.self) private var store
    @State private var usage: Usage?
    @State private var busy = false
    @State private var clearing: String?

    struct Usage: Decodable, Sendable {
        var local_bytes, local_limit, lan_bytes, lan_limit, reclaimed_local, reclaimed_lan: UInt64
        var busy, server_store: Bool
    }

    var body: some View {
        let locked = busy || usage?.busy != false
        Card("Disk cache and multiplayer downloads", hint: "Soft limits: active downloads may temporarily exceed them, then older files are removed when safe.") {
            if let u = usage {
                line("Local cache", "Maps, processed textures and other rebuildable data", u.local_bytes, u.local_limit)
                line("Multiplayer downloads", "Sealed files reused across sessions", u.lan_bytes, u.lan_limit)
                if u.busy { Notice(text: String(localized: "Close all running games to clean cached files.")) }
                if u.server_store { Notice(text: String(localized: "Server vehicle files are protected by the server retention policy.")) }
                if u.reclaimed_local + u.reclaimed_lan > 0 { Text(verbatim: "\(String(localized: "Freed")): \(formatBytes(u.reclaimed_local + u.reclaimed_lan))").font(.inter(12.5)).foregroundStyle(Theme.muted) }
            } else {
                HStack(spacing: 8) { ProgressView().controlSize(.small); Text("Checking cache size...").foregroundStyle(Theme.muted) }
            }
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 8) { buttons(locked) }
                VStack(alignment: .leading, spacing: 8) { buttons(locked) }
            }
        }
        .task { await read() }
        .confirm("Clear downloaded cache?", item: $clearing) { scope in
            Button("Clear cache", role: .destructive) { clean(scope, true) }
        } message: { _ in
            Text("Cached files can be downloaded or rebuilt again. Installed mods, saves and settings will not be removed. Close the game first.")
        }
    }

    @ViewBuilder
    private func buttons(_ locked: Bool) -> some View {
        Button("Refresh usage") { Task { await read() } }.buttonStyle(.launcher(.plain, small: true)).disabled(busy)
        Button("Clean to limits") { clean("both", false) }.buttonStyle(.launcher(.plain, small: true)).disabled(locked)
        Button("Clear local cache...") { clearing = "local" }.buttonStyle(.launcher(.danger, small: true)).disabled(locked)
        Button("Clear multiplayer downloads...") { clearing = "lan" }.buttonStyle(.launcher(.danger, small: true)).disabled(locked)
    }

    private func line(_ title: LocalizedStringKey, _ text: LocalizedStringKey, _ bytes: UInt64, _ limit: UInt64) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack { Text(title).font(.inter(14, .medium)); Spacer(); Text(verbatim: "\(formatBytes(bytes)) / \(formatBytes(limit))").font(.inter(13)).foregroundStyle(Theme.text2) }
            ProgressBar(value: limit > 0 ? min(1, Double(bytes) / Double(limit)) : 0)
            Text(text).font(.inter(12.5)).foregroundStyle(Theme.muted)
        }
    }

    private func read() async { if let u = await store.ask(Usage.self, "storage_status") { usage = u } }

    private func clean(_ scope: String, _ clear: Bool) {
        busy = true
        Task {
            if let u = await store.ask(Usage.self, "storage_cleanup", ["scope": scope, "clear": clear]) {
                usage = u
                store.say(String(localized: "Cache cleanup completed."), error: false)
            }
            busy = false
        }
    }
}

/// Any content loaded by the game program itself (`openomsi --check`), every complaint of its loaders listed.
private struct ModelTest: View {
    @Environment(LauncherStore.self) private var store
    @State var bus: String
    @State private var kind = "bus"
    @State private var map = ""
    @State private var mod = ""
    @State private var path = ""
    @State private var deep = false
    @State private var busy = false
    @State private var result: Result?
    @State private var everything = false
    @State private var part: String?

    struct Result: Decodable, Sendable {
        var ok: Bool
        var errors: Int?
        var warnings: Int?
        var findings: [Finding]?
        var summary: JSON?
        var file: String?
        var seconds: Double?
        var log_lines: Int?
    }

    struct Finding: Decodable, Hashable, Sendable {
        var level: String
        var part: String?
        var text: String
        var what: String?
        var hint: String?
    }

    var body: some View {
        Card("Model test", hint: "Anything loaded the way the game loads it - a bus with the parts coupled behind it, a map with every tile, object and spline it places, a mod, a scenery object, a spline, a human, a weather or a mesh - and every warning of its files listed, with what it names that is not there. Edit the content, press Check again: the list is fresh each time.") {
            Scroll(.horizontal) {
                Segmented(items: [("bus", "Bus"), ("map", "Map"), ("mod", "Installed mod"), ("path", "File or folder")], selection: kind) { kind = $0; result = nil }
            }
            .scrollIndicators(.never)
            HStack(spacing: 8) {
                switch kind {
                case "bus": SelectField(options: store.lists.vehicles.map { ($0.file, "\($0.name) (\($0.file.stem))") }, selection: bus, onChange: { bus = $0 }, placeholder: "Choose a bus")
                case "map": SelectField(options: store.lists.maps.map { ($0.file, $0.title) }, selection: map, onChange: { map = $0 }, placeholder: "Choose a map")
                case "mod": SelectField(options: mods.map { ($0.id, $0.name) }, selection: mod, onChange: { mod = $0 })
                default:
                    InputField(prompt: "A .bus, .ovh, .sco, .sli, .hum, .owt, .o3d, a map's global.cfg, or a folder or .zip", text: $path)
                    Button("File…") { Platform.pick(folder: false) { if let u = $0 { path = Platform.importForInstall(u) } } }.buttonStyle(.secondary)
                    Button("Folder…") { Platform.pick(folder: true) { if let u = $0 { path = Platform.importForInstall(u) } } }.buttonStyle(.secondary)
                }
                Button(busy ? "Checking…" : "Check") { Task { await run() } }.buttonStyle(.primary).disabled(busy || target.isEmpty)
            }
            if kind != "bus" { ToggleRow(label: "Load every object and spline of a map whole: models, meshes and textures (slower)", isOn: deep) { deep = $0 } }
        }
        .onAppear {
            if bus.isEmpty { bus = store.choice.bus }
            map = store.choice.map
            mod = mods.first?.id ?? ""
        }
        if let result { report(result) }
    }

    private var mods: [ModEntry] { (store.snapshot.mods?.installed ?? []).filter { $0.enabled && !$0.paths.isEmpty } }

    private var target: String {
        switch kind {
        case "bus": bus
        case "map": map
        case "mod": mods.first { $0.id == mod }?.paths.joined(separator: "\n") ?? ""
        default: path.trimmingCharacters(in: .whitespaces)
        }
    }

    private func run() async {
        busy = true
        part = nil
        if let r = await store.ask(Result.self, "content_check", ["path": target, "deep": deep && kind != "bus"]) { result = r }
        busy = false
    }

    @ViewBuilder
    private func report(_ r: Result) -> some View {
        let items = r.summary?["items"]?.list ?? []
        let findings = (r.findings ?? []).filter { f in (everything || f.level != "info") && (part.map { f.part == $0 || (f.part ?? "").hasPrefix($0 + " ") } ?? true) }
        if r.ok {
            Notice(text: tr("Loaded without errors: {name}", ["name": r.summary?["name"]?.string ?? r.file ?? ""]) + ((r.warnings ?? 0) > 0 ? " · " + tr("{n} warnings", ["n": "\(r.warnings ?? 0)"]) : ""))
        } else {
            Notice(text: tr("It did not load cleanly: {n} errors, {w} warnings", ["n": "\(r.errors ?? 0)", "w": "\(r.warnings ?? 0)"]), kind: .danger)
        }
        Card("Summary") {
            Facts(rows: facts(r))
            Text(verbatim: [String(format: "%.1f s", r.seconds ?? 0), tr("{n} log lines", ["n": "\(r.log_lines ?? 0)"]), r.file ?? ""].joined(separator: " · ")).font(.inter(12.5)).foregroundStyle(Theme.muted).textSelection(.enabled)
        }
        if !items.isEmpty {
            Card("What it holds", actions: part == nil ? nil : AnyView(Button("Show all") { part = nil }.buttonStyle(.launcher(.plain, small: true)))) {
                LazyVStack(spacing: 4) {
                    ForEach(Array(items.enumerated()), id: \.offset) { _, it in
                        let file = it["file"]?.string ?? ""
                        let name = file.split(separator: "/").last.map(String.init) ?? file
                        ListItem(title: it["summary"]?["name"]?.string ?? file, subtitle: file, selected: part == name) { part = part == name ? nil : name } trailing: {
                            Tag(text: tr(it["kind"]?.string ?? ""), kind: it["ok"]?.bool == true ? .ok : .danger)
                        }
                    }
                }
            }
        }
        Card("Findings", actions: AnyView(Toggle(isOn: $everything) { Text("Everything the loaders said").font(.inter(12.5)) }.toggleStyle(.launcher))) {
            if findings.isEmpty { Text("Nothing to report.").foregroundStyle(Theme.muted) }
            LazyVStack(alignment: .leading, spacing: 10) {
                ForEach(Array(findings.prefix(2000).enumerated()), id: \.offset) { _, f in
                    HStack(alignment: .top, spacing: 10) {
                        Tag(text: tr(f.level), kind: f.level == "error" ? .danger : f.level == "warn" ? .warn : .plain)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(verbatim: f.text).font(.inter(13.5, .medium))
                            Text(verbatim: [f.part, f.what, f.hint].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · ")).font(.inter(12)).foregroundStyle(Theme.muted)
                        }
                        .textSelection(.enabled).fixedSize(horizontal: false, vertical: true)
                    }
                }
            }
        }
    }

    /// The figures the check gives, whatever the kind; the lists are drawn on their own.
    private func facts(_ r: Result) -> [(String, String)] {
        let names = [("meshes", "meshes"), ("triangles", "triangles"), ("materials", "materials"), ("textures", "textures"), ("vertices", "vertices"), ("variables", "script variables"), ("profiles", "profiles"), ("paths", "paths"),
                     ("tiles", "tiles"), ("tiles_missing", "tiles missing"), ("objects", "objects"), ("splines", "splines"), ("files_missing", "not installed"), ("files_broken", "unreadable"), ("entry_points", "entry points")]
        var rows = names.compactMap { k, l in r.summary?[k]?.int.map { (tr(l), "\($0)") } }
        if let n = r.summary?["textures_missing"]?.int, n > 0 { rows.append((tr("textures"), tr("{n} missing", ["n": "\(n)"]))) }
        if case .object(let counts) = r.summary?["counts"] { rows += counts.sorted { $0.key < $1.key }.map { (tr($0.key), "\($0.value.int ?? 0)") } }
        return rows
    }
}

/// The running game's warnings as they come.
private struct LiveLog: View {
    @Environment(LauncherStore.self) private var store
    @State private var lines: [String] = []
    @State private var everything = false
    @State private var skip = 0

    var body: some View {
        let pid = store.snapshot.instances.first { $0.running != false }?.pid
        let kept = lines.filter { everything || $0.contains("WARN") || $0.contains("ERROR") || $0.contains("panicked") }
        Card("Live, from the running game", actions: AnyView(HStack(spacing: 10) {
            Toggle(isOn: $everything) { Text("Everything").font(.inter(12.5)) }.toggleStyle(.launcher)
            Button("Clear") { skip = kept.count }.buttonStyle(.launcher(.plain, small: true)).disabled(pid == nil)
        })) {
            if pid == nil {
                Text("No game runs. Start one on the Drive page with the content you work on; its warnings appear here as they happen.").foregroundStyle(Theme.muted)
            } else if kept.count <= skip {
                Text(verbatim: tr("Nothing yet from the game ({pid}).", ["pid": "\(pid ?? 0)"])).foregroundStyle(Theme.muted)
            } else {
                LogBlock(text: kept.dropFirst(skip).joined(separator: "\n"))
            }
        }
        .onChange(of: everything) { skip = 0 }
        .task(id: pid) {
            lines = []
            skip = 0
            while let pid, !Task.isCancelled {
                if let l = try? await offMain({ try Bridge.api([String].self, "game_log", ["pid": pid, "lines": 600]) }) { lines = l }
                try? await Task.sleep(for: .seconds(2))
            }
        }
    }
}
