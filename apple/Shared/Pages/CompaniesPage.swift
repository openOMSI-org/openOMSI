import ImageIO
import SwiftUI
import UniformTypeIdentifiers

extension CGImage {
    static func of(_ data: Data) -> CGImage? {
        CGImageSourceCreateWithData(data as CFData, nil).flatMap { CGImageSourceCreateImageAtIndex($0, 0, nil) }
    }

    /// This square of the picture as a PNG of `side` pixels, in base64.
    func png(_ square: CGRect, side: Int) -> String? {
        guard let part = cropping(to: square),
              let ctx = CGContext(data: nil, width: side, height: side, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        else { return nil }
        ctx.interpolationQuality = .high
        ctx.draw(part, in: CGRect(x: 0, y: 0, width: side, height: side))
        let data = NSMutableData()
        guard let small = ctx.makeImage(), let out = CGImageDestinationCreateWithData(data, UTType.png.identifier as CFString, 1, nil) else { return nil }
        CGImageDestinationAddImage(out, small, nil)
        return CGImageDestinationFinalize(out) ? (data as Data).base64EncodedString() : nil
    }
}

extension Color {
    /// `#rrggbb`.
    init?(css: String?) {
        guard let css, css.count == 7, let n = UInt32(css.dropFirst(), radix: 16) else { return nil }
        self.init(hex: n)
    }

    var css: String {
        let c = resolve(in: EnvironmentValues())
        return "#" + [c.red, c.green, c.blue].map { String(format: "%02x", Int((min(1, max(0, $0)) * 255).rounded())) }.joined()
    }
}

/// Companies (`launcher/ui/js/pages/companies.js`): a name, a logo, a fleet and the lines a
/// company runs, kept on this device.
struct CompaniesPage: View {
    @Environment(LauncherStore.self) private var store
    @Environment(\.compactLayout) private var compact
    @State private var m = CareerModel.shared
    @State private var naming = false
    @State private var name = ""

    var body: some View {
        let c = m.companies.first { $0.id == m.company } ?? m.companies.first
        PageScroll("Companies", subtitle: "Companies are saved on this computer. Your career can run one of them.", maxWidth: 1200) {
            Actions {
                Button { importIt() } label: { Label("Import...", systemImage: "folder.fill") }.buttonStyle(.secondary)
                Button { name = ""; naming = true } label: { Label("New company", systemImage: "plus") }.buttonStyle(.primary)
            }
        } content: {
            if m.companies.isEmpty {
                Block { EmptyState(icon: "building.2.fill", text: "Your companies show up here once created.") }
            } else if compact {
                list(c)
                if let c { CompanyDetail(c: c).id(c.id) }
            } else {
                HStack(alignment: .top, spacing: 16) {
                    list(c).frame(width: 280)
                    if let c { VStack(alignment: .leading, spacing: 16) { CompanyDetail(c: c).id(c.id) } }
                }
            }
            SharedCompanies()
        }
        .task { m.loadCompanies(store) }
        .alert("New company", isPresented: $naming) {
            TextField("Grand Paris Bus", text: $name)
            Button("Cancel", role: .cancel) {}
            Button("Save") { create() }.disabled(name.trimmingCharacters(in: .whitespaces).isEmpty)
        }
    }

    private func list(_ c: Company?) -> some View {
        VStack(spacing: 2) {
            ForEach(m.companies) { x in
                Button { m.company = x.id } label: {
                    HStack(spacing: 12) {
                        CompanyLogo(logo: x.logo, color: x.color, size: 40)
                        VStack(alignment: .leading, spacing: 1) {
                            Text(verbatim: x.name).font(.inter(14, .semibold)).lineLimit(1)
                            Text(verbatim: tr("{buses} buses, {lines} lines", ["buses": "\(x.fleet.count)", "lines": "\(x.lines.count)"])).font(.inter(12.5)).foregroundStyle(Theme.muted).lineLimit(1)
                        }
                        Spacer(minLength: 0)
                    }
                    .padding(10)
                    .background(x.id == c?.id ? Theme.accentSoft : .clear, in: RoundedRectangle(cornerRadius: Theme.radiusSm, style: .continuous))
                    .contentShape(Rectangle())
                }
                .buttonStyle(.padPlain).accessibilityAddTraits(x.id == c?.id ? .isSelected : [])
            }
        }
        .padding(8)
        .frame(maxWidth: .infinity)
        .background(Theme.surface, in: RoundedRectangle(cornerRadius: Theme.radius, style: .continuous))
    }

    private func create() {
        Task {
            guard let id = await store.ask(String.self, "company_create", ["name": name.trimmingCharacters(in: .whitespaces)]) else { return }
            m.loadCompanies(store)
            m.company = id
        }
    }

    private func importIt() {
        Platform.pick(folder: false) { url in
            guard let url else { return }
            Task {
                guard let id = await store.ask(String.self, "company_import", ["path": Platform.importForInstall(url)]) else { return }
                m.loadCompanies(store)
                m.company = id
                store.say(String(localized: "Company imported."), error: false)
            }
        }
    }
}

private struct CompanyDetail: View {
    var c: Company
    @Environment(LauncherStore.self) private var store
    @State private var m = CareerModel.shared
    @State private var name = ""
    @State private var description = ""
    @State private var color = Color.clear
    @State private var adding = false
    @State private var removing = false

    private static let fleetMax = 200
    private static let linesMax = 100

    var body: some View {
        Block(title: "Company") {
            HStack(spacing: 16) {
                CompanyLogo(logo: c.logo, color: c.color, size: 88)
                VStack(alignment: .leading, spacing: 8) {
                    Button { chooseLogo() } label: { Label("Choose a picture...", systemImage: "photo") }.buttonStyle(.launcher(.plain, small: true))
                    if c.logo != nil { Button { logo(nil) } label: { Label("Remove the picture", systemImage: "trash") }.buttonStyle(.launcher(.plain, small: true)) }
                }
            }
            Field("Name") { Typed(text: c.name, prompt: "Company name") { if !$0.isEmpty { save(["name": $0]) } } }
            ColorPicker("Colour", selection: $color, supportsOpacity: false)
                .onAppear { color = Color(css: c.color) ?? Theme.accent }
                .task(id: color) {
                    // (the picker tells every step of a drag)
                    guard color != .clear, (try? await Task.sleep(for: .milliseconds(400))) != nil, color.css != c.color.lowercased() else { return }
                    save(["color": color.css])
                }
            Field("Description") { Typed(text: c.description, prompt: "Description") { save(["description": $0]) } }
        }
        Block(title: "Fleet", hint: "\(c.fleet.count) / \(Self.fleetMax)") {
            if c.fleet.isEmpty { EmptyState(icon: "bus.fill", text: "The buses of the company show up here. Each can have its own livery and fleet number.") }
            Rows(items: c.fleet) { bus($0) }
            Button { adding = true } label: { Label("Add a bus", systemImage: "plus") }.buttonStyle(.secondary).disabled(store.lists.vehicles.isEmpty || c.fleet.count >= Self.fleetMax)
        }
        Block(title: "Lines", hint: "\(c.lines.count) / \(Self.linesMax)") {
            if c.lines.isEmpty { EmptyState(icon: "point.topleft.down.to.point.bottomright.curvepath.fill", text: "The lines the company runs, and the days and hours it runs them.") }
            Rows(items: c.lines) { line($0) }
            Button { addLine() } label: { Label("Add a line", systemImage: "plus") }.buttonStyle(.secondary).disabled(c.lines.count >= Self.linesMax)
        }
        Actions {
            Button { export() } label: { Label("Export the company...", systemImage: "square.and.arrow.down") }.buttonStyle(.secondary)
            Button { removing = true } label: { Label("Delete the company", systemImage: "trash") }.buttonStyle(.destructive)
        }
        .sheet(isPresented: $adding) {
            DepotBusPicker { file, paint in
                let v = store.vehicle(file)
                saveFleet(c.fleet + [.init(id: "", bus: file, paint: paint, number: "", name: v?.name ?? file.stem)])
            }
            .launcherSheet(store)
        }
        .confirm("Delete the company", isPresented: $removing) {
            Button("Delete", role: .destructive) {
                Task {
                    _ = await store.ask(JSON.self, "company_remove", ["id": c.id])
                    m.company = nil
                    m.loadCompanies(store)
                }
            }
        } message: {
            Text(verbatim: tr("{name} is deleted from this computer, with its fleet and its lines. A copy you exported stays where you saved it.", ["name": c.name]))
        }
    }

    private func grid<V: View>(@ViewBuilder _ content: () -> V) -> some View {
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 170), spacing: 12, alignment: .bottom)], alignment: .leading, spacing: 12) { content() }
    }

    private func bus(_ x: Company.FleetBus) -> some View {
        let v = store.vehicle(x.bus)
        let offered = m.model("numberOptions", ["numbers": v?.numbers ?? []], m.model("otherNumbers", c.fleet.plain, x.id).any).list.compactMap { $0.list.first?.string }
        let numbers = offered + (x.number.isEmpty || offered.contains(x.number) ? [] : [x.number])
        return VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 10) {
                Image(systemName: "bus.fill").foregroundStyle(Theme.muted)
                Text(verbatim: v?.name ?? x.bus.stem).font(.inter(14.5, .semibold)).lineLimit(1)
                if v == nil { Text("not installed").font(.inter(12.5)).foregroundStyle(Theme.muted) }
                Spacer(minLength: 6)
                Button { saveFleet(c.fleet.filter { $0.id != x.id }) } label: { Image(systemName: "trash") }.buttonStyle(.launcher(.danger, small: true)).accessibilityLabel(Text("Remove from the fleet"))
            }
            grid {
                Field("Livery") { SelectField(options: store.liveries(x.bus), selection: x.paint, onChange: { p in patch(x) { $0.paint = p } }).disabled(v == nil) }
                Field("Fleet number") {
                    if offered.isEmpty { Typed(text: x.number, prompt: "None") { n in patch(x) { $0.number = n } } } else {
                        SelectField(options: [(value: "", label: String(localized: "None"))] + numbers.map { (value: $0, label: $0) }, selection: x.number, onChange: { n in patch(x) { $0.number = n } })
                    }
                }
                Field("Name") { Typed(text: x.name, prompt: "Name (e.g. my Citaro)") { n in patch(x) { $0.name = n } } }
            }
        }
    }

    private func line(_ x: Company.Line) -> some View {
        let known = store.mapOptions
        let maps = known + (x.map.isEmpty || known.contains { $0.value == x.map } ? [] : [(value: x.map, label: depotMapName(x.map))])
        return VStack(alignment: .leading, spacing: 10) {
            grid {
                Field("Map") { SelectField(options: maps, selection: x.map, onChange: { v in patch(x) { $0.map = v } }, placeholder: "Choose a map") }
                Field("Line") { Typed(text: x.line, prompt: "42") { v in if !v.isEmpty { patch(x) { $0.line = v } } } }
                Field("Tour (empty: every tour)") { Typed(text: x.tour, prompt: "") { v in patch(x) { $0.tour = v } } }
                Field("First departure") { Typed(text: time(x.start), prompt: "06:00") { v in if let n = minutes(v) { patch(x) { $0.start = n } } } }
                Field("Last departure") { Typed(text: time(x.end), prompt: "22:00") { v in if let n = minutes(v) { patch(x) { $0.end = n } } } }
            }
            HStack(spacing: 4) {
                days(x)
                Spacer(minLength: 6)
                Button { saveLines(c.lines.filter { $0.id != x.id }) } label: { Image(systemName: "trash") }.buttonStyle(.launcher(.danger, small: true)).accessibilityLabel(Text("Remove the line"))
            }
        }
    }

    private func days(_ x: Company.Line) -> some View {
        ForEach(0 ..< 7, id: \.self) { i in
            // (1 January 2024 was a Monday)
            let day = careerDay("2024-01-0\(i + 1)")
            let on = m.model("hasDay", x.days, i).bool == true
            Button { patch(x) { $0.days = m.model("toggleDay", x.days, i).int ?? x.days } } label: {
                Text(verbatim: day.formatted(.dateTime.weekday(.narrow))).font(.inter(13, .semibold)).foregroundStyle(on ? Theme.accentText : Theme.text2)
                    .frame(width: 32, height: 32).background(on ? Theme.accent : Theme.surface2, in: RoundedRectangle(cornerRadius: 6, style: .continuous))
                    .contentShape(Rectangle())
            }
            .buttonStyle(.padPlain)
            .accessibilityLabel(Text(verbatim: day.formatted(.dateTime.weekday(.wide)))).accessibilityAddTraits(on ? .isSelected : [])
        }
    }

    private func time(_ n: Int) -> String { m.model("toTime", n).string ?? "" }
    private func minutes(_ s: String) -> Int? { m.model("fromTime", s).int }

    // --- saving --------------------------------------------------------------------------

    /// Changes the company; the page shows what the file holds then, also when it was refused.
    private func save(_ patch: [String: Any]) {
        Task {
            _ = await store.ask(JSON.self, "company_update", ["id": c.id, "patch": patch])
            m.loadCompanies(store)
        }
    }

    private func saveFleet(_ all: [Company.FleetBus]) { save(["fleet": all.plain]) }
    private func saveLines(_ all: [Company.Line]) { save(["lines": all.plain]) }

    private func patch(_ x: Company.FleetBus, _ change: (inout Company.FleetBus) -> Void) {
        var x = x
        change(&x)
        saveFleet(c.fleet.map { $0.id == x.id ? x : $0 })
    }

    private func patch(_ x: Company.Line, _ change: (inout Company.Line) -> Void) {
        var x = x
        change(&x)
        saveLines(c.lines.map { $0.id == x.id ? x : $0 })
    }

    private func addLine() {
        guard case .object(var x) = m.model("newLine", store.map?.file ?? store.lists.maps.first?.file ?? "") else { return }
        x["line"] = .string("\(c.lines.count + 1)")
        save(["lines": (c.lines.plain as? [Any] ?? []) + [JSON.object(x).any]])
    }

    private func logo(_ png: String?) {
        Task {
            _ = await store.ask(JSON.self, "company_logo", ["id": c.id, "logo": png ?? NSNull()])
            m.loadCompanies(store)
        }
    }

    private func chooseLogo() {
        Platform.pick(folder: false, types: ["png", "jpg", "jpeg", "heic", "webp"]) { url in
            guard let url else { return }
            let path = Platform.importForInstall(url)
            defer { url.stopAccessingSecurityScopedResource() }
            guard let data = try? Data(contentsOf: URL(fileURLWithPath: path)), let image = CGImage.of(data) else {
                store.say(String(localized: "This file is not a picture the launcher can read."), error: true)
                return
            }
            guard let png = m.logo(image) else {
                store.say(String(localized: "This picture is too detailed for a logo. Try a simpler one."), error: true)
                return
            }
            logo(png)
        }
    }

    private func export() {
        Platform.pick(folder: true) { url in
            guard let url else { return }
            Task {
                let folder = Platform.importForInstall(url)
                defer { url.stopAccessingSecurityScopedResource() }
                if let file = await store.ask(String.self, "company_export", ["id": c.id, "folder": folder]) { store.say(tr("Saved as {file}", ["file": file]), error: false) }
            }
        }
    }
}

/// A text field that tells its text once the player is done with it.
private struct Typed: View {
    var text: String
    var prompt: LocalizedStringKey
    var done: (String) -> Void
    @State private var typed = ""
    @FocusState private var focused: Bool

    var body: some View {
        InputField(prompt: prompt, text: $typed) { tell() }
            .focused($focused)
            .onChange(of: text, initial: true) { typed = text }
            .onChange(of: focused) { if !focused { tell() } }
    }

    private func tell() {
        let now = typed.trimmingCharacters(in: .whitespacesAndNewlines)
        if now != text { done(now) }
    }
}
