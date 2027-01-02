import CoreGraphics
import Foundation
import JavaScriptCore
import Observation

// What `crates/omsi-campaign` and `crates/omsi-company` answer, as far as the pages show it.

struct CareerNote: Codable, Hashable {
    var who: String
    var kind: String
    var vars: [String: String]
    var text: String?
}

struct CareerShift: Codable, Hashable {
    var kind: String
    var map: String
    var line: String
    var tour: String
    var number: String
    var first: Int
    var trips: Int
    var start: Double
    var end: Double
    var from: String
    var to: String
    var km: Double
    var leaves: [Double]
}

struct CareerIncident: Codable, Hashable {
    struct Answer: Codable, Hashable { var id: String; var text: String? }
    var note: CareerNote
    var answers: [Answer]
    var chosen: Int?
    var reply: CareerNote?
}

struct CareerGoal: Codable, Hashable { var id: String }

struct CareerDay: Codable, Identifiable {
    var date: String
    var shift: CareerShift?
    var others: [CareerShift]
    var goal: CareerGoal
    var incident: CareerIncident?
    var overtime: Bool
    var done: Bool
    var mark: Double?
    var id: String { date }
}

struct CareerTrip: Codable, Identifiable {
    var time: UInt64
    var terminus: String
    var mark: Double
    var marks: [String: Double?]
    var unfair: Bool
    var id: UInt64 { time }
}

struct CareerEntry: Codable {
    var kind: String
    var amount: Int
    var about = ""
}

struct CareerReport: Codable, Identifiable {
    struct Fleet: Codable { var trips: Int; var earned: Int; var spent: Int }
    var date: String
    var shift: CareerShift?
    var trips: [CareerTrip]
    var mark: Double?
    var goal: CareerGoal
    var goal_met: Bool
    var reputation: Int
    var trust: Int
    var entries: [CareerEntry]
    var word: CareerNote?
    var chapter: Int?
    var fleet: Fleet?
    var id: String { date }
}

struct CareerBusModel: Codable { var bus: String; var name: String; var electric: Bool?; var maker, link: String? }

struct FirmBus: Codable, Identifiable {
    var id: String
    var depot_bus: String
    var model: CareerBusModel
    var km: Double
    var condition: Double
    var clean: Double
    var inspected: String
    var leased: Bool
    var site: String
    var broken: Bool
}

struct FirmLot: Codable, Identifiable {
    var id: String
    var model: CareerBusModel
    var km: Double
    var condition: Double
    var price: Int
    var leased: Bool
}

struct FirmDriver: Codable, Identifiable {
    var id: String
    var name: String
    var character: String
    var skill: Double
    var morale: Double
    var wants: String
    var hours: String
    var wage: Int
    var contract: String
    var bus: String
    var trainee: Bool
}

struct FirmContract: Codable, Identifiable {
    var id: String
    var map: String
    var line: String
    var trip_pay: Int
    var trips_week: Int
    var aim: String
    var target: Double
    var bonus: Int
    var until: String
    var done_week: Int
    var marks: Double
    var marked: Int
}

struct FirmTender: Codable, Identifiable {
    var id: String
    var lines: [FirmContract]
    var closes: String
    var bid: String
}

struct FirmWeek: Codable {
    var from: String
    var income: [String: Int]
    var costs: [String: Int]
}

struct FirmSite: Codable, Identifiable {
    var id: String
    var name: String
    var places: Int
    var workshop: Bool
    var chargers: Bool
}

struct Firm: Codable {
    var company: String
    var founded: String
    var depots: [FirmSite]
    var buses: [FirmBus]
    var staff: [FirmDriver]
    var contracts: [FirmContract]
    var offers: [FirmContract]
    var market: [FirmLot]
    var applicants: [FirmDriver]
    var tenders: [FirmTender]
    var loan: Int
    var image: Double
    var week: FirmWeek
    var weeks: [FirmWeek]
    var places: Int { depots.reduce(0) { $0 + $1.places } }
}

struct CareerFile: Codable {
    struct Active: Codable {
        var shift: CareerShift
        var bus: String
        var trips: [CareerTrip]
        var evening: CareerIncident?
    }
    struct Mail: Codable, Identifiable { var id: UInt64; var note: CareerNote; var read: Bool }
    struct Line: Codable { var map: String; var line: String }
    struct Regular: Codable, Hashable { var name: String; var stop: String; var friend: Int }
    struct Stats: Codable {
        var shifts: Int
        var trips: Int
        var great_trips: Int
        var metres: Double
        var contracts_kept: Int
        var earned: Int
    }

    var id: String
    var map: String
    var date: String
    var minutes: Int
    var chapter: Int
    var money: Int
    var trust: Int
    var reputation: [String: Int]
    var own_line: String
    var favourite_bus: String
    var week: [CareerDay]
    var lines: [Line]
    var swaps: Int
    var answered: String
    var active: Active?
    var inbox: [Mail]
    var reports: [CareerReport]
    var ledger: [CareerEntry]
    var cast: [String: String]
    var regulars: [String: [Regular]]
    var stats: Stats
    var firm: Firm?
    var ending: String

    var today: CareerDay? { week.first { $0.date == date } }
}

struct CareerView: Decodable {
    struct Step: Decodable, Identifiable { var id: String; var have: Int; var need: Int }
    struct Prices: Decodable {
        var place: Int
        var workshop: Int
        var chargers: Int
        var depot: Int
        var training: Int
        var wash: Int
        var inspection: Int
        var repair_point: Int
        var credit: Int
        var currency: String
        var rate: Double
        var currencies: [String]
    }

    var career: CareerFile
    var progress: [Step]
    var endings: [String]
    var can_found: Bool
    var can_take_back: Bool
    var needs_week: Bool
    var good: Double
    var great: Double
    var prices: Prices
    var result: JSON?
}

struct Company: Decodable, Identifiable {
    struct FleetBus: Codable, Identifiable { var id: String; var bus: String; var paint: String; var number: String; var name: String }
    struct Line: Codable, Identifiable {
        var id: String
        var map: String
        var line: String
        var tour: String
        var days: Int
        var start: Int
        var end: Int
    }

    var id: String
    var name: String
    var description: String
    var color: String
    var logo: String?
    var fleet: [FleetBus]
    var lines: [Line]
}

extension Encodable {
    /// As JavaScript and the bridge take it.
    var plain: Any { (try? JSONSerialization.jsonObject(with: JSONEncoder().encode(self), options: .fragmentsAllowed)) ?? NSNull() }
}

/// Euros as the career counts them.
func cash(_ n: Int) -> String {
    (Double(n) * Money.rate).formatted(.currency(code: Money.currency).precision(.fractionLength(0)))
}

/// The currency of the company on the page.
enum Money {
    nonisolated(unsafe) static var currency = "EUR"
    nonisolated(unsafe) static var rate = 1.0

    @MainActor static func count(in prices: CareerView.Prices?) {
        (currency, rate) = (prices?.currency ?? "EUR", prices?.rate ?? 1)
    }

    static func names(_ codes: [String]) -> [(value: String, label: String)] {
        codes.map { (value: $0, label: "\(Locale.current.localizedString(forCurrencyCode: $0) ?? $0) (\($0))") }.sorted { $0.label.localizedCompare($1.label) == .orderedAscending }
    }
}

/// A day of the career's calendar ("1989-05-30"), at noon.
func careerDay(_ iso: String) -> Date {
    let p = iso.split(separator: "-").compactMap { Int($0) }
    guard p.count == 3 else { return .now }
    return Calendar(identifier: .gregorian).date(from: DateComponents(year: p[0], month: p[1], day: p[2], hour: 12)) ?? .now
}

func shortDate(_ iso: String) -> String { careerDay(iso).formatted(.dateTime.day().month(.abbreviated)) }

/// The career and the companies, as the page launcher's `career.js` keeps them; the rules are
/// Rust's, the words and sums `launcher/ui/js/career-model.js`'s.
@MainActor
@Observable
final class CareerModel {
    static let shared = CareerModel()

    private(set) var view: CareerView?
    private(set) var loaded = false
    private(set) var error: String?
    /// A game of the player's runs: beside the launcher, or in its place on an iPhone.
    var running = false
    private(set) var depot: [DepotBus] = []
    var companies: [Company] = []
    var company: String?
    var report: CareerReport?
    var tab = "today"
    var office = "accounts"
    @ObservationIgnored private var doing: Set<String> = []
    @ObservationIgnored private let script = SharedScript(SharedScript.career)

    /// `office:buses` of the picture tool and of `OMSI_APPLE_PAGE`.
    func open(_ parts: some Collection<String>) {
        if let t = parts.first { tab = t }
        if let o = parts.dropFirst().first { office = o }
    }

    // --- the shared script ---------------------------------------------------------------

    /// A table of `career-text.js`: the words of `key`, in the interface's language.
    func text(_ table: String, _ key: String) -> String {
        if let s = script.read(table)[key]?.string { return tr(s) }
        return key
    }

    func texts(_ table: String) -> [[String]] { script.read(table).list.map { $0.list.map { $0.string ?? "" } } }

    func ending(_ id: String) -> [String] { script.read("ENDINGS")[id]?.list.map { $0.string ?? "" } ?? [id, ""] }

    func words(_ note: CareerNote) -> String {
        let money: @convention(block) (Double) -> String = { cash(Int($0)) }
        return script.call("words", note.plain, view?.career.cast ?? [:], script.value("t") as Any, unsafeBitCast(money, to: AnyObject.self)).string ?? note.kind
    }

    func words(_ answer: CareerIncident.Answer, of note: CareerNote) -> String {
        words(CareerNote(who: note.who, kind: answer.id, vars: note.vars, text: answer.text))
    }

    func speaker(_ note: CareerNote) -> String { script.call("speaker", note.plain, view?.career.cast ?? [:]).string ?? "" }
    func role(_ note: CareerNote) -> String? { script.read("ROLES")[note.who]?.string.map { tr($0) } }

    func grade(_ mark: Double) -> String {
        script.call("gradeOf", mark, view?.good ?? 0, view?.great ?? 0).string.map { tr($0) } ?? ""
    }

    /// The player chooses a picture for a company; `then` gets it as `logo` makes it.
    func pickLogo(_ store: LauncherStore, then: @escaping (String) -> Void) {
        Platform.pick(folder: false, types: ["png", "jpg", "jpeg", "heic", "webp"]) { url in
            guard let url else { return }
            let path = Platform.importForInstall(url)
            defer { url.stopAccessingSecurityScopedResource() }
            guard let data = try? Data(contentsOf: URL(fileURLWithPath: path)), let image = CGImage.of(data) else {
                store.say(String(localized: "This file is not a picture the launcher can read."), error: true)
                return
            }
            guard let png = self.logo(image) else {
                store.say(String(localized: "This picture is too detailed for a logo. Try a simpler one."), error: true)
                return
            }
            then(png)
        }
    }

    func model(_ name: String, _ args: Any...) -> JSON { model(name, with: args) }
    func model(_ name: String, with args: [Any]) -> JSON { script.call(name, with: args) }

    /// The picture cut to a square small enough for a company's file, as a PNG in base64.
    func logo(_ image: CGImage) -> String? {
        let cut = model("coverCrop", image.width, image.height)
        let side = cut["side"]?.double ?? 0
        let square = CGRect(x: cut["sx"]?.double ?? 0, y: cut["sy"]?.double ?? 0, width: side, height: side)
        let render: @convention(block) (Double) -> String = { image.png(square, side: Int($0)) ?? "" }
        return model("fitLogo", unsafeBitCast(render, to: AnyObject.self)).string
    }

    // --- reading and doing ---------------------------------------------------------------

    func load(_ store: LauncherStore) async {
        do {
            view = try await offMain { try Bridge.api(CareerView?.self, "career_get") }
            error = nil
        } catch {
            self.error = tr(error.localizedDescription)
        }
        loaded = true
        if view?.needs_week == true { await act(store, "plan") }
    }

    func loadDepot() { depot = (try? Bridge.api(DepotReply.self, "depot_get"))?.buses ?? [] }

    func loadCompanies(_ store: LauncherStore) {
        do { companies = try Bridge.api([Company].self, "companies_get") } catch { store.say(tr(error.localizedDescription), error: true) }
    }

    func begin(_ store: LauncherStore, _ args: [String: Any]) async -> Bool {
        guard let v = await ask(store, "career_new", args) else { return false }
        view = v
        return true
    }

    /// Does something in the career; its answer, nil when it was refused or is being done already.
    @discardableResult
    func act(_ store: LauncherStore, _ op: String, _ args: [String: Any] = [:]) async -> JSON? {
        let key = "\(op) \(args.sorted { $0.key < $1.key })"
        guard doing.insert(key).inserted else { return nil }
        defer { doing.remove(key) }
        guard let v = await ask(store, "career_do", args.merging(["op": op]) { $1 }) else { return nil }
        view = v
        if ["buy", "sell", "service"].contains(op) { loadDepot() }
        return v?.result ?? .null
    }

    private func ask(_ store: LauncherStore, _ cmd: String, _ args: [String: Any]) async -> CareerView?? {
        nonisolated(unsafe) let args = args
        do {
            return .some(try await offMain { try Bridge.api(CareerView?.self, cmd, args) })
        } catch {
            store.say(tr(error.localizedDescription), error: true)
            return nil
        }
    }

    // --- the shift -----------------------------------------------------------------------

    func fitBuses(_ f: Firm, _ today: String) -> [FirmBus] {
        let ids = Set(model("fitBuses", f.plain, today).list.compactMap { $0["id"]?.string })
        return f.buses.filter { ids.contains($0.id) }
    }

    func name(_ b: FirmBus) -> String { kept(b)?.name ?? b.model.name }
    func kept(_ b: FirmBus) -> DepotBus? { depot.first { $0.id == b.depot_bus } }

    func startShift(_ store: LauncherStore, bus: String, fromDepot: Bool = false) async {
        guard let c = view?.career, let shift = c.today?.shift, let look = look(store, c, bus) else { return }
        guard await act(store, "go", ["bus": bus]) != nil else { return }
        if !drive(store, shift, c.date, done: 0, look, fromDepot: fromDepot) { await act(store, "stand_down") }
    }

    /// Back into the game: from the first trip of the shift that is still to drive.
    func resume(_ store: LauncherStore) {
        guard let c = view?.career, let a = c.active, let look = look(store, c, a.bus) else { return }
        _ = drive(store, a.shift, c.date, done: min(a.trips.count, a.shift.leaves.count - 1), look)
    }

    /// A shift of a shared company, with the bus chosen under Drive
    /// or the company's (`lent`), which stands in the player's depot by now.
    func driveShared(_ store: LauncherStore, _ shift: CareerShift, _ day: String, done: Int, lent: String, room: [String: String] = [:]) {
        loadDepot()
        let kept = depot.first { $0.id == lent }
        guard lent.isEmpty || kept != nil else { return store.say(String(localized: "This bus is not there any more"), error: true) }
        guard let v = store.vehicle(kept?.bus ?? store.choice.bus) else { return store.say(String(localized: "Choose a bus"), error: true) }
        _ = drive(store, shift, day, done: done, Look(file: v.file, kept: kept, lent: false), room: room)
    }

    private struct Look { var file: String; var kept: DepotBus?; var lent: Bool }

    /// The bus of a shift: one of the company's, or the model chosen under Drive.
    private func look(_ store: LauncherStore, _ c: CareerFile, _ id: String) -> Look? {
        let own = c.firm?.buses.first { $0.id == id }.flatMap(kept)
        guard id.isEmpty || own != nil,
              let v = store.lists.vehicles.first(where: { sameBusFile($0.file, own?.bus ?? store.choice.bus) })
        else {
            let reading = store.lists.vehicles.isEmpty && store.snapshot.loading_content
            store.say(reading ? String(localized: "Reading the buses…") : String(localized: "Choose a bus"), error: !reading)
            return nil
        }
        return Look(file: v.file, kept: own, lent: c.firm != nil && own == nil)
    }

    private func drive(_ store: LauncherStore, _ shift: CareerShift, _ day: String, done: Int, _ look: Look, fromDepot: Bool = false, room: [String: String] = [:]) -> Bool {
        let d = model("dutyOf", shift.plain, day, done)
        guard case .object(var extra)? = d["extra"], let choice = d["choice"] else { return false }
        store.act("lan", ["mode": "off"])
        store.act("select_map", ["file": shift.map])
        store.act("date", ["date": choice["date"]?.string ?? day])
        store.act("line", ["line": shift.line])
        store.act("time", ["minutes": choice["time"]?.int ?? 540])
        store.act("entry", ["entry": -1])
        store.act("select_bus", ["file": look.file])
        if look.kept != nil || look.lent {
            store.act("paint", ["paint": look.kept?.paint ?? ""])
            store.act("plate", ["plate": look.kept?.plate ?? ""])
            store.act("number", ["number": look.kept?.number ?? ""])
        }
        store.act("hof", ["hof": ""])
        if let b = look.kept { extra["depot"] = .string(b.id) }
        if fromDepot { extra["from_depot"] = .bool(true) }
        return store.start(duty: extra.mapValues(\.any).merging(room) { $1 })
    }

    /// The day ends: its report is shown, and a new week is planned when it is due.
    func endDay(_ store: LauncherStore) async {
        guard let r = await act(store, "end_day") else { return }
        report = (try? JSONEncoder().encode(r)).flatMap { try? JSONDecoder().decode(CareerReport.self, from: $0) }
        if view?.needs_week == true { await act(store, "plan") }
    }
}
