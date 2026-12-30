import JavaScriptCore
import SwiftUI

/// Every line of a map over its roads (`launcher/ui/js/network.js`), read off the main thread
/// once a map and day.
@MainActor
@Observable
final class MapNetwork {
    let map: String
    let date: String?
    let day: String?
    /// The roads, when this is another map than the duty's.
    private(set) var overview: MapOverview?
    private(set) var lists = LineLists()
    /// `map` or `shown`, as `LauncherStore.lineTab`.
    private(set) var tab: String
    private(set) var strands: [Strand] = []
    private(set) var ready = false
    private(set) var error: String?
    private(set) var box: (lo: CGPoint, hi: CGPoint)?
    /// The place of the line brought out over the others.
    var lit: Int?
    @ObservationIgnored private var find: JSValue?
    @ObservationIgnored private var answers: (net: Data, list: Data)?
    @ObservationIgnored private var drawn: (mpp: Double, strokes: [Stroke])?
    @ObservationIgnored private var litWay: (line: Int, path: Path)?

    struct Strand: Decodable, Sendable { var p: [Double]; var side: Double; var on: [Int] }
    /// `line` -1: the edge under them all. `width` in points, `path` in map metres.
    struct Stroke { var line: Int; var width: Double; var path: Path }

    private struct Lines: Decodable, Sendable { var lines: [LineInfo] }
    private struct Read: @unchecked Sendable { var strands: [Strand]; var find: JSValue? }

    /// `day`: the timetable's day, another one than `date` when the preparation starts the evening before.
    /// Without a date it is the one the duty would have on that map.
    init(map: String, date: String? = nil, day: String? = nil, tab: String) {
        self.map = map
        self.date = date
        self.day = day
        self.tab = tab
        Task { await load() }
    }

    /// The lines in the order of their colours.
    var lines: [LineInfo] { lists.lines(tab) }

    /// Lists the lines the other way, and finds them on the roads again.
    func list(_ tab: String) {
        guard tab != self.tab else { return }
        self.tab = tab
        lit = nil
        guard ready, error == nil, lists.differ else { return }
        ready = false
        Task { await place() }
    }

    private func load() async {
        let (map, day) = (map, day)
        do {
            var date = date ?? ""
            if self.date == nil {
                let o = try await offMain { try Bridge.get(MapOverview.self, "map_overview", ["map": map]) }
                overview = o
                date = o.date ?? ""
            }
            let on = date
            let list = try await offMain { try Bridge.api("lines", ["map": map, "date": day ?? on]) }
            lists = try await offMain { LineLists(try JSONDecoder().decode(Lines.self, from: list).lines) }
            let net = try await offMain { try Bridge.api("route_map", ["map": map, "date": on, "trip": "", "surface": false, "network": true]) }
            answers = (net, list)
        } catch {
            self.error = error.localizedDescription
            ready = true
            return
        }
        await place()
    }

    private func place() async {
        guard let answers else { return }
        let (net, list) = answers
        while true {
            let (asked, names, shown) = (tab, lines.map(\.name), lists.usesShown(tab))
            let found = await Task.detached { Result { try Self.read(net, list, names, shown) } }.value
            guard asked == tab else { continue }
            if case .failure(let e) = found { error = e.localizedDescription }
            let read = try? found.get()
            strands = read?.strands ?? []
            find = read?.find
            box = Self.bounds(strands)
            (drawn, litWay) = (nil, nil)
            ready = true
            return
        }
    }

    nonisolated private static func read(_ net: Data, _ list: Data, _ names: [String], _ shown: Bool) throws -> Read {
        let js = SharedScript(SharedScript.network)
        let make = js.value("""
        (net, list, names, shown) => {
          const map = JSON.parse(list).lines.filter((l) => l.user_allowed && l.tours.length);
          const by = new Map((shown ? shownLines(map) : map).map((l) => [l.name, l]));
          const strands = strandsOf(JSON.parse(net), names.map((n) => by.get(n) || { tours: [] }));
          return [JSON.stringify(strands), (x, y, mpp, margin) => strandAt(strands, x, y, mpp, margin)];
        }
        """)
        let made = make?.call(withArguments: [String(decoding: net, as: UTF8.self), String(decoding: list, as: UTF8.self), names, shown])
        let text = made?.atIndex(0)?.toString() ?? ""
        return Read(strands: try JSONDecoder().decode([Strand].self, from: Data(text.utf8)), find: made?.atIndex(1))
    }

    nonisolated private static func bounds(_ strands: [Strand]) -> (lo: CGPoint, hi: CGPoint)? {
        var box: CGRect?
        for s in strands {
            for i in stride(from: 0, to: s.p.count - 1, by: 2) {
                let at = CGRect(x: s.p[i], y: s.p[i + 1], width: 0, height: 0)
                box = box?.union(at) ?? at
            }
        }
        return box.map { (CGPoint(x: $0.minX, y: $0.minY), CGPoint(x: $0.maxX, y: $0.maxY)) }
    }

    /// The place of the line at a point of the map (metres).
    func at(_ x: Double, _ y: Double, _ mpp: Double, margin: Double) -> Int? {
        guard ready, let i = find?.call(withArguments: [x, y, mpp, margin])?.toInt32(), lines.indices.contains(Int(i)) else { return nil }
        return Int(i)
    }

    // --- its paths, as strandPaths of network.js makes them ----------------------------------

    /// `moving`: during a zoom those of a scale close by do, so not every frame makes them all.
    func strokes(_ mpp: Double, moving: Bool = false) -> [Stroke] {
        if let d = drawn, d.mpp == mpp || (moving && abs(log2(d.mpp / mpp)) < 0.3) { return d.strokes }
        var paths: [Int: [Double: Path]] = [:]
        for s in strands {
            let n = Double(s.on.count), w = min(3.5, 15 / n)
            let p = Self.thinned(s.p, 5 * mpp)
            Self.beside(&paths[-1, default: [:]][w * n + 2, default: Path()], p, 0)
            for (k, line) in s.on.enumerated() {
                Self.beside(&paths[line, default: [:]][w, default: Path()], p, s.side * ((n - 1) / 2 - Double(k)) * w * mpp)
            }
        }
        let all = paths.sorted { $0.key < $1.key }.flatMap { line, of in of.map { Stroke(line: line, width: $0.key, path: $0.value) } }
        drawn = (mpp, all)
        return all
    }

    /// The whole way of one line, in the middle of its roads.
    func way(of line: Int) -> Path {
        if let w = litWay, w.line == line { return w.path }
        var path = Path()
        for s in strands where s.on.contains(line) { Self.beside(&path, s.p, 0) }
        litWay = (line, path)
        return path
    }

    nonisolated private static func thinned(_ p: [Double], _ least: Double) -> [Double] {
        guard p.count > 4 else { return p }
        var out = [p[0], p[1]]
        for i in stride(from: 2, to: p.count - 2, by: 2) where hypot(p[i] - out[out.count - 2], p[i + 1] - out[out.count - 1]) >= least {
            out += [p[i], p[i + 1]]
        }
        return out + p.suffix(2)
    }

    nonisolated private static func beside(_ path: inout Path, _ p: [Double], _ d: Double) {
        for i in stride(from: 0, to: p.count - 1, by: 2) {
            let a = max(i - 2, 0), b = min(i + 2, p.count - 2)
            let x = p[b] - p[a], y = p[b + 1] - p[a + 1]
            let l = hypot(x, y) == 0 ? 1 : hypot(x, y)
            let at = CGPoint(x: p[i] - y / l * d, y: p[i + 1] + x / l * d)
            if i == 0 { path.move(to: at) } else { path.addLine(to: at) }
        }
    }
}

/// The lines' colours, by their place in the list (`lineColor` of `network.js`).
@MainActor
enum LineColors {
    private static let all: [(ground: Color, text: Color)] = {
        let js = SharedScript(SharedScript.network)
        // (they come round again after 24)
        return (0 ..< 24).map { i in
            let c = js.call("lineColor", i)
            return (Color(css: c["color"]?.string ?? "") ?? Theme.text, Color(css: c["text"]?.string ?? "") ?? Theme.bg)
        }
    }()

    static func at(_ place: Int) -> (ground: Color, text: Color) { all[place % all.count] }
}
