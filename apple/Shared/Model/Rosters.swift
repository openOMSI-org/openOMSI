import Foundation
import Observation

/// The limits of a random duty, kept as `random-duty.js` keeps them.
struct DutyWish: Codable {
    var start = "any"
    var length = "any"
    var starred = false
}

struct DutyFound: Decodable, Sendable { var line: String; var tour: String; var trip: Int }

struct Shift: Codable, Sendable {
    struct Mark: Codable, Sendable { var time: Double; var total: Double }

    var line: String
    var tour: String
    var number: String
    var shows: String
    var trip: Int
    var start: Double
    var end: Double
    var from: String
    var to: String
    var trips: Int
    var since: Double
    var marks: [Mark]
    var state: String
}

/// A day of the roster, written as `roster.js` writes it: the shift's fields beside the date, none on a day off.
struct RosterDay: Codable, Sendable {
    var date: String
    var shift: Shift?

    init(date: String, shift: Shift?) {
        self.date = date
        self.shift = shift
    }

    init(from decoder: Decoder) throws {
        date = try decoder.container(keyedBy: AnyKey.self).decode(String.self, forKey: AnyKey("date"))
        shift = try? Shift(from: decoder)
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: AnyKey.self)
        try c.encode(date, forKey: AnyKey("date"))
        try shift?.encode(to: encoder)
    }
}

struct Roster: Codable, Sendable {
    var shifts: Int
    var length: String
    var days: [RosterDay]

    /// The place of the next shift to drive.
    var next: Int? { days.firstIndex { $0.shift?.state.isEmpty == true } }
}

/// `random-duty.js` and `roster.js` on a timetable as the bridge sends it.
enum DutyScript {
    static func open() -> SharedScript {
        let js = SharedScript(SharedScript.duty)
        _ = js.value("globalThis.tourId = (tour) => tour.id")
        return js
    }

    static func random(_ lines: Data, start: String, length: String, now: Int) throws -> DutyFound? {
        try open().decode(DutyFound?.self, """
        (data, start, length, now) => {
          const found = randomDuty(JSON.parse(data).lines, { start, length, now });
          return JSON.stringify(found && { line: found.line.name, tour: found.tour.id, trip: found.trip.index });
        }
        """, String(decoding: lines, as: UTF8.self), start, length, now)
    }

    static func shift(_ lines: Data, at: Int, of: Int, length: String) throws -> Shift? {
        try open().decode(Shift?.self, "(data, at, of, length) => JSON.stringify(shiftOf(JSON.parse(data).lines, at, of, length))",
                          String(decoding: lines, as: UTF8.self), at, of, length)
    }

    static func other(_ lines: Data, length: String) throws -> Shift? {
        try open().decode(Shift?.self, """
        (data, length) => {
          const found = randomDuty(JSON.parse(data).lines, { length });
          return JSON.stringify(found && shift(found));
        }
        """, String(decoding: lines, as: UTF8.self), length)
    }
}

/// The weekly rosters, one per map.
@MainActor
@Observable
final class Rosters {
    static let shared = Rosters()
    private(set) var all: [String: Roster]
    /// The day of the week being read.
    private(set) var step: Int?
    @ObservationIgnored private let js = DutyScript.open()

    private init() {
        all = (try? JSONDecoder().decode([String: Roster].self, from: Data((UserDefaults.standard.string(forKey: "rosters") ?? "").utf8))) ?? [:]
    }

    func of(_ map: String) -> Roster? { all[favKey(map)] }

    private func keep(_ map: String, _ roster: Roster) {
        all[favKey(map)] = roster
        if let data = try? JSONEncoder().encode(all) { UserDefaults.standard.set(String(decoding: data, as: UTF8.self), forKey: "rosters") }
    }

    func change(_ map: String, _ i: Int, _ edit: (inout Shift) -> Void) {
        guard var roster = of(map), roster.days.indices.contains(i), var shift = roster.days[i].shift else { return }
        edit(&shift)
        roster.days[i].shift = shift
        keep(map, roster)
    }

    func kind(_ shift: Shift) -> String { js.call("kindOf", shift.start).string ?? "" }

    /// Gives the shifts the marks of the trips in the driver's logbook.
    func mark(_ map: String, _ trips: [Trip]) {
        guard var roster = of(map), let days = try? JSONEncoder().encode(roster.days) else { return }
        let mine = trips.filter { favKey($0.map) == favKey(map) }.map { ["line": $0.line, "tour": $0.tour, "time": $0.time, "total": $0.total] as [String: Any] }
        let marked = try? js.decode([RosterDay]?.self, """
        (data, trips) => {
          const days = JSON.parse(data), marked = withMarks(days, trips);
          return JSON.stringify(marked === days ? null : marked);
        }
        """, String(decoding: days, as: UTF8.self), mine)
        guard let marked = marked ?? nil else { return }
        roster.days = marked
        keep(map, roster)
    }

    /// Puts a new week in place of the map's; false when its timetable has no shift for it.
    func propose(_ map: String, from date: String, shifts: Int, length: String) async throws -> Bool {
        defer { step = nil }
        let work = js.call("workDays", shifts).list.map { $0.bool == true }
        let of = work.count { $0 }
        var at = 0
        var days: [RosterDay] = []
        for (i, works) in work.enumerated() {
            step = i
            let day = js.call("daysAfter", date, i).string ?? date
            let place = at
            let shift = works ? try await offMain { try DutyScript.shift(Bridge.api("lines", ["map": map, "date": day]), at: place, of: of, length: length) } : nil
            if works { at += 1 }
            days.append(RosterDay(date: day, shift: shift))
        }
        guard days.contains(where: { $0.shift != nil }) else { return false }
        keep(map, Roster(shifts: shifts, length: length, days: days))
        return true
    }

    /// Another shift for the day at `i`; false when there is none.
    func swap(_ map: String, _ i: Int) async throws -> Bool {
        guard let roster = of(map) else { return true }
        step = 0
        defer { step = nil }
        let (day, length) = (roster.days[i].date, roster.length)
        guard let other = try await offMain({ try DutyScript.other(Bridge.api("lines", ["map": map, "date": day]), length: length) }) else { return false }
        change(map, i) { $0 = other }
        return true
    }
}

extension LauncherStore {
    func rollDuty(_ wish: DutyWish) async {
        let sync = flag("time_sync"), joining = choice.lan_mode == "join"
        let clock = Calendar(identifier: .gregorian).dateComponents([.hour, .minute], from: Date())
        let now = sync && !joining ? (clock.hour ?? 0) * 60 + (clock.minute ?? 0) : choice.time
        // (a clock that runs by itself: only a duty of now can be driven on time)
        let start = realTime || sync || joining ? "now" : wish.start
        do {
            let found = try await offMain { try DutyScript.random(Bridge.call("lines"), start: start, length: wish.length, now: now * 60) }
            guard let found, await setUpDuty(line: found.line, tour: found.tour, trip: found.trip, starred: wish.starred) != nil else {
                return say(String(localized: "No duty of this map fits: allow another time or length."), error: true)
            }
        } catch {
            say(error.localizedDescription, error: true)
        }
    }

    /// Takes a trip of the timetable with a bus that suits it. Nil: it is not in the timetable; false: something else was chosen meanwhile.
    private func setUpDuty(line name: String, tour id: String, trip index: Int, starred: Bool) async -> Bool? {
        guard let line = lines.first(where: { $0.name == name }), let tour = line.tours.first(where: { $0.id == id }),
              let trip = tour.trips.first(where: { $0.index == index }) else { return nil }
        dutyRolls += 1
        let mine = dutyRolls
        let (map, date) = (choice.map, choice.date)
        var given: [TourBus] = []
        if !tour.ai_group.isEmpty {
            given = (try? await offMain { try Bridge.api([TourBus].self, "tour_buses", ["map": map, "group": tour.ai_group, "date": date]) }) ?? []
        }
        guard mine == dutyRolls, map == choice.map, date == choice.date else { return false }
        let bus = busForDuty(given, starred: starred)
        if let bus { takeBus(bus.vehicle, paint: bus.paint, number: bus.number) }
        chooseTour(tour, trip, of: line)
        let shown = trip.line.isEmpty ? line.name : trip.line
        say(bus == nil ? String(localized: "None of these buses can drive on this map: your bus stays.")
            : "\(String(localized: "Line")) \(shown) | \(String(localized: "Tour")) \(tour.number) | \(hhmm(trip.departure))", error: false)
        return true
    }

    /// One of the buses the timetable gives the tour, else any the map takes (`busForDuty` of `random-duty.js`).
    private func busForDuty(_ given: [TourBus], starred: Bool) -> (vehicle: VehicleInfo, paint: String, number: String)? {
        let modes = map?.transport ?? []
        let fit = offeredVehicles.filter { v in
            (!starred || DriveData.shared.starred(v.file)) && v.missing_packs?.isEmpty != false
                && (modes.isEmpty || modes.contains { v.transport?.contains($0) == true })
        }
        if let g = given.compactMap({ $0.installed(in: fit) }).randomElement() { return g }
        return fit.randomElement().map { ($0, ([""] + $0.paints).randomElement() ?? "", "") }
    }

    func takeBus(_ v: VehicleInfo, paint: String, number: String) {
        let other = v.file != choice.bus
        if other { act("select_bus", ["file": v.file]) }
        act("paint", ["paint": paint])
        // (another bus has drawn a number of its own)
        if !number.isEmpty || !other { act("number", ["number": number]) }
        if choice.hof_manual { act("hof", ["hof": ""]) }
    }

    /// The Drive page set up for the shift at `i` of the map's roster.
    func setUpShift(_ i: Int) async {
        let map = choice.map
        guard let day = Rosters.shared.of(map)?.days[i], let shift = day.shift else { return }
        if choice.date != day.date || choice.prep_day != nil { act("date", ["date": day.date]) }
        while snapshot.loading_lines { try? await Task.sleep(for: .milliseconds(100)) }
        guard choice.map == map, choice.date == day.date else { return }
        switch await setUpDuty(line: shift.line, tour: shift.tour, trip: shift.trip, starred: false) {
        case nil: say(String(localized: "This shift is no longer in the timetable: swap it for another."), error: true)
        case false?: break
        case true?:
            Rosters.shared.change(map, i) { $0.since = Date().timeIntervalSince1970.rounded(.down) }
            show(.drive)
        }
    }
}
