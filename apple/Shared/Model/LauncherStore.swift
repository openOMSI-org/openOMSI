import Foundation
import Observation
import SwiftUI

/// An entry of the sidebar; the pages of one share it as tabs.
struct MenuEntry: Identifiable {
    let title: LocalizedStringKey
    let icon: String
    var pages: [Page]
    var id: Page { pages[0] }
}

/// The launcher's pages.
enum Page: String, CaseIterable, Identifiable {
    case home, drive, career, depot, companies, multiplayer, friends, games, mods, plugins, timetable, addons, settings, controls, setup, tutorials, troubleshoot, profile
    var id: String { rawValue }

    /// The sidebar's entries, as the desktop launcher's (`launcher/ui/js/app.js`).
    static let menu: [MenuEntry] = [
        MenuEntry(title: "Home", icon: Page.home.icon, pages: [.home]),
        MenuEntry(title: "Drive", icon: Page.drive.icon, pages: [.drive]),
        MenuEntry(title: "Career", icon: Page.career.icon, pages: [.career]),
        MenuEntry(title: "Depot", icon: Page.depot.icon, pages: [.depot, .companies]),
        MenuEntry(title: "Multiplayer", icon: Page.multiplayer.icon, pages: [.multiplayer, .friends]),
        MenuEntry(title: "Running games", icon: Page.games.icon, pages: [.games]),
        MenuEntry(title: "Content", icon: Page.mods.icon, pages: [.mods, .plugins, .addons, .timetable]),
        MenuEntry(title: "Settings", icon: Page.settings.icon, pages: [.settings, .controls, .setup]),
        MenuEntry(title: "Help", icon: Page.tutorials.icon, pages: [.tutorials, .troubleshoot]),
    ]
    /// The headings of the phone's More.
    static let groups: [(title: LocalizedStringKey, pages: [Page])] = [
        ("Play", [.home, .drive, .career, .depot, .companies, .multiplayer, .friends, .games]),
        ("Content", [.mods, .plugins, .timetable, .addons]),
        ("Options", [.settings, .controls, .setup]),
        ("Help", [.tutorials, .troubleshoot]),
    ]

    var title: LocalizedStringKey {
        switch self {
        case .home: "Home"
        case .drive: "Drive"
        case .career: "Career"
        case .depot: "Depot"
        case .companies: "Companies"
        case .multiplayer: "Multiplayer"
        case .friends: "Friends"
        case .profile: "Profile"
        case .mods: "Mods"
        case .timetable: "Timetable"
        case .settings: "Settings"
        case .controls: "Controls"
        case .games: "Running games"
        case .tutorials: "Tutorials"
        case .setup: "Setup"
        case .plugins: "Plugins"
        case .addons: "Add-ons"
        case .troubleshoot: "Troubleshooting"
        }
    }

    /// SF Symbols (filled) in place of the Material Symbols the desktop launcher draws.
    var icon: String {
        switch self {
        case .home: "house.fill"
        case .drive: "bus.fill"
        case .career: "person.text.rectangle.fill"
        case .depot: "door.garage.closed"
        case .companies: "building.2.fill"
        case .multiplayer: "person.2.fill"
        case .friends: "person.crop.circle.fill.badge.checkmark"
        case .profile: "person.fill"
        case .mods: "puzzlepiece.extension.fill"
        case .timetable: "clock.fill"
        case .settings: "slider.horizontal.3"
        case .controls: "keyboard.fill"
        case .games: "gamecontroller.fill"
        case .tutorials: "book.fill"
        case .setup: "folder.fill"
        case .plugins: "powerplug.fill"
        case .addons: "globe"
        case .troubleshoot: "exclamationmark.triangle.fill"
        }
    }
}

/// The pickers opened from the Drive page's cards.
enum DrivePicker: String, Identifiable {
    case map, bus
    var id: String { rawValue }
}

/// What the launcher knows (the game's launcher state, through the bridge) and what the
/// pages have open. Ticked four times a second; the lists and lines are fetched again only
/// when the bridge says they changed.
@MainActor
@Observable
final class LauncherStore {
    var snapshot = Snapshot()
    var friends: FriendsState?
    var companyNotices: [CompanyNotice] = []
    var lists = Lists()
    var lines: [LineInfo] = [] { didSet { lineLists = LineLists(lines) } }
    private(set) var lineLists = LineLists()
    /// How the lines are listed: `map` or `shown` (by the number the buses show).
    var lineTab = UserDefaults.standard.string(forKey: "line_tab") ?? "map" { didSet { UserDefaults.standard.set(lineTab, forKey: "line_tab") } }
    private var shownLine: String?
    var overview: MapOverview?
    var overviewLoading = false
    /// The Drive page's map shows every line instead of the duty's route.
    var showNetwork = false
    private var network: MapNetwork?
    var tutorials: [Tutorial] = []
    var version = ""
    var build = ""
    var platform = ""
    var inProcess = false
    var storeBuild = false
    /// Not from the App Store (iPhone and iPad always are): its rule 4.8 may ask for another sign-in beside Steam.
    var hasFriends: Bool { ready && !storeBuild }
    var groups: [(title: LocalizedStringKey, pages: [Page])] {
        Page.groups.map { g in (g.title, g.pages.filter { $0 != .friends || hasFriends }) }
    }
    var menu: [MenuEntry] {
        Page.menu.compactMap { e in
            if e.id == .games, snapshot.instances.isEmpty, snapshot.ended.isEmpty, page != .games { return nil }
            var e = e
            e.pages.removeAll { $0 == .friends && !hasFriends }
            return e
        }
    }
    /// What waits on a page: running games, installs under way, friends who ask, problems found.
    func count(_ page: Page) -> Int {
        switch page {
        case .games: snapshot.instances.filter { $0.running != false }.count
        case .mods: snapshot.jobs.filter { !["done", "failed", "cancelled"].contains($0.state) }.count
        case .friends: friends?.list?.asks.count ?? 0
        case .companies: companyNotices.count
        case .troubleshoot: problems.count
        default: 0
        }
    }
    /// The App Store page of a newer version, until the player puts it aside.
    var storeUpdate: URL?
    var page: Page = .home
    /// The phone launcher's tab (drive, multiplayer, profile, mods, settings, more), the page
    /// opened from More, and the full-screen sheet open over Drive.
    var phoneTab = "drive"
    var phoneMore: Page?
    var phoneSheet: PhoneSheet?
    /// The Controls page's tab: keys or devices.
    var controlsTab = "keys"
    /// The controller the Controls page opens on.
    var padShown: String?
    /// The map or bus picker open over the Drive page.
    var picker: DrivePicker?
    /// A message of the Swift side itself (an action that failed), shown like the status.
    var notice: (text: String, error: Bool, at: Date)?
    /// Start was pressed: the game is on its way (an iPhone: until its window is in front).
    var starting = false
    var ready = false
    var onboarding = false
    var onboardingStep = 0

    private var timer: Timer?
    private var lastTick = Date()
    private var overviewKey = ""
    /// The line chosen on another map's network: taken once that map's timetable is read.
    private var wantedLine: String?
    @ObservationIgnored var dutyRolls = 0

    init() {}

    func open() {
        guard !ready else { return }
        do {
            let info = try JSONSerialization.jsonObject(with: Bridge.call("init")) as? [String: Any] ?? [:]
            version = info["version"] as? String ?? ""
            build = info["build"] as? String ?? ""
            platform = info["platform"] as? String ?? ""
            inProcess = info["in_process"] as? Bool ?? false
            storeBuild = info["store"] as? Bool ?? false
            ready = true
            if storeBuild { Task { if let page = await AppStoreUpdate.page() { storeUpdate = page } } }
        } catch {
            say(error.localizedDescription, error: true)
        }
        tick()
        timer = Timer.scheduledTimer(withTimeInterval: 0.25, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.tick() }
        }
        if hasFriends { Task { await watchFriends() } }
        Task { await watchCompanies() }
        if snapshot.root_ok == false { page = .setup }
        #if os(iOS)
        onboarding = ready && !snapshot.root_ok && snapshot.config.root.isEmpty
        #else
        if ready, !UserDefaults.standard.bool(forKey: "onboarded"), let st = try? Bridge.api(JSON.self, "auto_setup_status") {
            onboarding = st["new_player"]?.bool == true && st["done"]?.bool != true
        }
        #endif
        debugScript()
    }

    /// Looking at the launcher without a person at it (the Simulator, the CI):
    /// `OMSI_APPLE_PAGE=settings`, `games` (on a phone under
    /// More), `tab:more`, `picker:bus`, `sheet:trip` (a phone's sheet), `update` (the App Store's
    /// newer version); `OMSI_APPLE_START=<seconds>`
    /// presses Start then.
    private func debugScript() {
        let env = ProcessInfo.processInfo.environment
        if let p = env["OMSI_APPLE_PAGE"] {
            let parts = p.split(separator: ":").map(String.init)
            if parts.first != "onboarding" { onboarding = false }
            switch parts.first {
            case "tab": phoneTab = parts.count > 1 ? parts[1] : "drive"
            case "picker": picker = parts.count > 1 ? DrivePicker(rawValue: parts[1]) : nil
            case "sheet": phoneSheet = parts.count > 1 ? PhoneSheet(rawValue: parts[1]) : nil
            case "update": storeUpdate = URL(string: "itms-apps://apps.apple.com")
            case "onboarding":
                onboarding = true
                onboardingStep = parts.count > 1 ? Int(parts[1]) ?? 0 : 0
            default:
                if let pg = Page(rawValue: parts[0]) {
                    page = pg
                    show(pg)
                    if pg == .controls, parts.count > 1 { controlsTab = parts[1] }
                    if pg == .career { CareerModel.shared.open(parts.dropFirst()) }
                }
            }
        }
        if let s = env["OMSI_APPLE_START"], let t = Double(s) {
            Task { @MainActor in
                try? await Task.sleep(nanoseconds: UInt64(t * 1e9))
                self.start()
            }
        }
    }

    func tick() {
        guard ready else { return }
        let dt = min(1, Date().timeIntervalSince(lastTick))
        lastTick = Date()
        guard let s = try? Bridge.get(Snapshot.self, "tick", ["dt": dt]) else { return }
        let listsChanged = s.lists_rev != snapshot.lists_rev || lists.rev == 0
        let linesChanged = s.lines_rev != snapshot.lines_rev
        snapshot = s
        if listsChanged, let l = try? Bridge.get(Lists.self, "lists") {
            lists = l
        }
        if linesChanged || (lines.isEmpty && s.counts.lines > 0), let l = try? Bridge.get(LinesReply.self, "lines") {
            lines = l.lines
        }
        if let name = wantedLine, !s.loading_lines, !lines.isEmpty {
            wantedLine = nil
            chooseLine(name)
        }
        if !busOffered, let v = offeredVehicles.first { Bridge.act("select_bus", ["file": v.file]) }
        if starting && !s.in_game && s.status.error { starting = false }
        refreshOverviewIfNeeded()
        refreshNetwork()
    }

    // --- what the pages read -------------------------------------------------------------

    var choice: Choice { snapshot.choice }
    var bus: VehicleInfo? { lists.vehicles.first { $0.file == choice.bus } }
    var map: MapInfo? { lists.maps.first { $0.file == choice.map } }
    var line: LineInfo? { lines.first { $0.name == choice.line } }
    /// The lines to choose from: a place in this list is the line's colour.
    var drivable: [LineInfo] { lineLists.lines(lineTab) }
    /// The duty's line in that list: of those its tour has, the one chosen, else the one its next trip shows.
    var pickedLine: LineInfo? {
        guard lineLists.usesShown(lineTab) else { return line }
        guard let tour else { return nil }
        let its = lineLists.shown.filter { l in l.tours.contains { $0.id == tour.id && $0.owner == choice.line } }
        let i = tripAt(tour, Double(choice.time * 60))
        let now = tour.trips.indices.contains(i) ? tour.trips[i].shown : nil
        return its.first { $0.name == shownLine } ?? its.first { $0.shows == now } ?? its.first
    }
    /// The duty's route takes the colour of its line.
    var dutyColor: Color? {
        guard !choice.free, let name = pickedLine?.name else { return nil }
        return drivable.firstIndex { $0.name == name }.map { LineColors.at($0).ground }
    }
    var shownNetwork: MapNetwork? { showNetwork ? network : nil }
    var tour: TourInfo? { line?.tours.first { $0.id == choice.tour } ?? line?.tours.first { $0.number == choice.tour && $0.runs } ?? line?.tours.first { $0.number == choice.tour } }
    var firstTrip: TripInfo? {
        guard let t = tour else { return nil }
        let i = snapshot.first_trip ?? 0
        return t.trips.indices.contains(i) ? t.trips[i] : t.trips.first
    }
    var weather: WeatherInfo? { lists.weathers.first { $0.file == choice.weather } }

    func setting(_ key: String) -> JSON? { snapshot.settings[key] }
    func flag(_ key: String, _ fallback: Bool = false) -> Bool { snapshot.settings[key]?.bool ?? fallback }

    var status: (text: String, error: Bool)? {
        if let n = notice, Date().timeIntervalSince(n.at) < 8 { return (n.text, n.error) }
        let s = snapshot.status
        // (a message shows a few seconds, as the desktop launcher's toasts; an error stays)
        return s.text.isEmpty || (!s.error && s.age > 6) ? nil : (s.text, s.error)
    }

    var busTitle: String {
        guard let b = bus else { return choice.bus.isEmpty ? "No bus chosen" : choice.bus }
        let paint = choice.paint.isEmpty ? (b.default_paint?.isEmpty == false ? b.default_paint! : String(localized: "Default paint")) : choice.paint
        return "\(b.name) | \(paint)"
    }

    var dutyTitle: String {
        if choice.free { return String(localized: "Free drive") }
        guard let l = choice.line else { return String(localized: "Choose a line") }
        if let t = tour?.number { return tr("Line {line}, tour {tour}", ["line": l, "tour": t]) }
        return tr("Line {name}", ["name": l])
    }

    var weatherTitle: String {
        let w = choice.weather
        if w.isEmpty { return weather?.name ?? String(localized: "Natural weather") }
        if w == "cycle" { return String(localized: "Weather cycle") }
        if w == "tomorrow" { return "Tomorrow.io" }
        if w.hasPrefix("metar:") { return "METAR \(w.dropFirst(6))" }
        if w.hasPrefix("custom:") { return String(localized: "Custom weather") }
        return weather?.name ?? (w as NSString).lastPathComponent.replacingOccurrences(of: ".owt", with: "")
    }

    var dateTitle: String {
        let f = DateFormatter()
        f.dateFormat = "yyyy-MM-dd"
        guard let d = f.date(from: choice.date) else { return choice.date }
        f.dateStyle = .medium
        return f.string(from: d)
    }

    /// The trip a start takes: the one picked, else the one under way or the next at the
    /// start time (as the desktop launcher's `tripAt`).
    var startTrip: TripInfo? {
        guard let t = tour, !choice.free else { return nil }
        if let p = snapshot.picked_trip, let x = t.trips.first(where: { $0.index == p }) { return x }
        return firstTrip
    }

    /// The map's picture (`picture.jpg` beside its global.cfg), in the OMSI 2 folder or the
    /// content folder.
    func mapPicture(_ file: String) -> URL? {
        if let hit = pictureCache[file] { return hit }
        let dir = (file.replacingOccurrences(of: "\\", with: "/") as NSString).deletingLastPathComponent
        var bases = [snapshot.config.root]
        if let c = snapshot.content_dir { bases.append(c) }
        if let c = snapshot.mods?.content_dir { bases.append(c) }
        if !snapshot.data_dir.isEmpty { bases.append(snapshot.data_dir + "/builtin") }
        var found: URL?
        for b in bases where !b.isEmpty {
            for name in ["picture.jpg", "Picture.jpg", "picture.JPG"] {
                let u = URL(fileURLWithPath: b).appendingPathComponent(dir).appendingPathComponent(name)
                if FileManager.default.fileExists(atPath: u.path) { found = u; break }
            }
            if found != nil { break }
        }
        pictureCache[file] = .some(found)
        return found
    }

    @ObservationIgnored private var pictureCache: [String: URL?] = [:]

    // --- actions ---------------------------------------------------------------------------

    /// Opens a page in either layout: the sidebar's, or the phone's tab (the rest are under More).
    func show(_ to: Page) {
        page = to
        phoneTab = PhoneLauncher.tabs.contains { $0.id == to.rawValue } ? to.rawValue : "more"
        phoneMore = phoneTab == "more" ? to : nil
    }

    /// A command of the launcher's core off the main thread; what went wrong is said.
    func ask<T: Decodable & Sendable>(_ type: T.Type, _ cmd: String, _ args: [String: Any] = [:]) async -> T? {
        nonisolated(unsafe) let args = args
        do {
            return try await offMain { try Bridge.api(T.self, cmd, args) }
        } catch {
            say(error.localizedDescription, error: true)
            return nil
        }
    }

    func act(_ what: String, _ arg: [String: Any] = [:]) {
        if ["line", "tour", "pick_trip"].contains(what) { showNetwork = false }
        if ["line", "select_map"].contains(what) { wantedLine = nil }
        if let e = Bridge.act(what, arg) { say(e, error: true) }
        tick()
    }

    /// Takes a line of the map with the tour that leaves next.
    func chooseLine(_ name: String) {
        guard let l = drivable.first(where: { $0.name == name }) else { return }
        let now = Double(choice.time * 60)
        if l.shows != nil {
            guard let next = findTours(l, now: now, q: "", showEnded: true, keep: nil).shown.first else { return }
            shownLine = name
            return chooseTour(next.tour, next.trip, of: l)
        }
        act("line", ["line": name])
        if let t = findTours(l, now: now, q: "", showEnded: false, keep: nil).shown.first?.tour ?? l.tours.first(where: \.runs) ?? l.tours.first, t.runs {
            act("tour", ["tour": t.id])
        }
    }

    /// Takes a tour listed under `line`, at `trip` when given.
    func chooseTour(_ x: TourInfo, _ trip: TripInfo?, of line: LineInfo) {
        let owner = x.owner ?? line.name
        if owner != choice.line || choice.free { act("line", ["line": owner]) }
        act("tour", ["tour": x.id])
        if let trip { act("pick_trip", ["index": trip.index, "departure": trip.departure]) }
    }

    /// Takes a map, with one of its lines or with every line shown on it.
    func chooseMap(_ file: String, line: String? = nil) {
        showNetwork = line == nil
        let other = file != choice.map
        if other { act("select_map", ["file": file]) }
        guard let line else { return refreshNetwork() }
        if other || snapshot.loading_lines { wantedLine = line } else { chooseLine(line) }
    }

    func set(_ key: String, _ value: Any) {
        act("setting", ["key": key, "value": value])
    }

    func say(_ text: String, error: Bool) {
        let at = Date()
        notice = (text, error, at)
        // nothing else redraws the message once its time is over
        Task { @MainActor in
            try? await Task.sleep(for: .seconds(8))
            if notice?.at == at { notice = nil }
        }
    }

    func installedMap(_ file: String) -> MapInfo? {
        let file = file.replacingOccurrences(of: "\\", with: "/").lowercased()
        return lists.maps.first { $0.file.lowercased() == file }
    }

    /// The Drive page, ready to join the session with this code or address.
    func joinSession(_ code: String, map: String?) {
        if let map { act("select_map", ["file": map]) }
        act("lan", ["mode": "join", "addr": code])
        if code.contains(".") || code.contains(":") { act("server_ask", ["address": code, "every": 10]) }
        page = .drive
        phoneTab = "drive"
    }

    func start() {
        starting = true
        act("launch")
        Haptics.tap()
    }

    /// Starts with `duty`'s fields over what is chosen; false when it was refused.
    func start(duty: [String: Any]) -> Bool {
        starting = true
        if let e = Bridge.act("launch", ["duty": duty]) {
            starting = false
            say(e, error: true)
        }
        Haptics.tap()
        return starting
    }

    func continueLast(pick: Int) {
        starting = true
        act("launch_last", ["pick": pick])
    }

    func tutorial(_ n: Int) {
        starting = true
        act("launch_tutorial", ["n": n])
    }

    func loadTutorials() {
        if tutorials.isEmpty, let t = try? Bridge.get([Tutorial].self, "tutorials") { tutorials = t }
    }

    /// The map of the duty chosen, read again when the map, the date or the trip changed.
    func refreshOverviewIfNeeded() {
        let key = "\(choice.map)|\(choice.date)|\(firstTrip?.name ?? "")"
        guard key != overviewKey, !choice.map.isEmpty, !overviewLoading, !snapshot.loading_content else { return }
        overviewKey = key
        overviewLoading = true
        Task.detached(priority: .utility) {
            let o = try? Bridge.get(MapOverview.self, "map_overview")
            await MainActor.run {
                self.overview = o
                self.overviewLoading = false
            }
        }
    }

    func refreshNetwork() {
        let c = choice
        guard showNetwork, !c.map.isEmpty, !snapshot.loading_content else { return }
        if let n = network, n.map == c.map, n.date == c.date, n.day == c.prep_day { return n.list(lineTab) }
        network = MapNetwork(map: c.map, date: c.date, day: c.prep_day, tab: lineTab)
    }

    /// The whole settings as the launcher's core has just saved them.
    func take(settings: JSON) {
        if case .object(let o) = settings { act("settings", ["values": o.mapValues(\.any), "replace": true]) }
    }

    func closeOnboarding() {
        onboarding = false
        onboardingStep = 0
    }

    enum GameLook {
        case found, waiting, missing([String]), failed(String)
    }

    nonisolated static func findGame(at path: String?) -> GameLook {
        do {
            let data = try Bridge.call("find_root", path.map { ["path": $0] } ?? [:])
            let r = try JSONSerialization.jsonObject(with: data) as? [String: Any] ?? [:]
            if r["found"] as? Bool == true { return .found }
            guard let m = r["missing"] as? [String], !m.isEmpty else { return .waiting }
            return .missing(m)
        } catch {
            return .failed(error.localizedDescription)
        }
    }

    func lookForGame(at path: String? = nil) async -> GameLook {
        let r = await Task.detached(priority: .utility) { LauncherStore.findGame(at: path) }.value
        switch r {
        case .found: tick()
        case .failed(let e): say(e, error: true)
        default: break
        }
        return r
    }

    /// The game ended (an iPhone, an iPad): the launcher is in front again.
    func gameEnded() {
        starting = false
        tick()
    }
}
