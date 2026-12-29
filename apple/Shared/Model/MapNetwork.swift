import JavaScriptCore
import SwiftUI

/// A line as the map's network needs it: a place in this list is the line's colour.
struct NetworkLine: Decodable, Sendable {
    var name: String
    var termini: [String]
    var user_allowed: Bool
    var tours: [Tour]

    struct Tour: Decodable, Sendable {}
}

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
    private(set) var lines: [NetworkLine] = []
    private(set) var strands: [Strand] = []
    private(set) var ready = false
    private(set) var error: String?
    private(set) var box: (lo: CGPoint, hi: CGPoint)?
    /// The place of the line brought out over the others.
    var lit: Int?
    @ObservationIgnored private var find: JSValue?
    @ObservationIgnored private var drawn: (mpp: Double, strokes: [Stroke])?

    struct Strand: Decodable, Sendable { var p: [Double]; var side: Double; var on: [Int] }
    /// `line` -1: the edge under them all. `width` in points, `path` in map metres.
    struct Stroke { var line: Int; var width: Double; var path: Path }

    private struct Lines: Decodable, Sendable { var lines: [NetworkLine] }
    private struct Read: @unchecked Sendable { var strands: [Strand]; var find: JSValue? }

    /// `day`: the timetable's day, another one than `date` when the preparation starts the evening before.
    /// Without a date it is the one the duty would have on that map.
    init(map: String, date: String? = nil, day: String? = nil) {
        self.map = map
        self.date = date
        self.day = day
        Task { await load() }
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
            lines = try JSONDecoder().decode(Lines.self, from: list).lines.filter { $0.user_allowed && !$0.tours.isEmpty }
            let read = try await offMain {
                let net = try Bridge.api("route_map", ["map": map, "date": on, "trip": "", "surface": false, "network": true])
                return try Self.read(net, list)
            }
            strands = read.strands
            find = read.find
            box = Self.bounds(read.strands)
        } catch {
            self.error = error.localizedDescription
        }
        ready = true
    }

    nonisolated private static func read(_ net: Data, _ list: Data) throws -> Read {
        let js = SharedScript(SharedScript.network)
        let make = js.value("""
        (net, list) => {
          const strands = strandsOf(JSON.parse(net), JSON.parse(list).lines.filter((l) => l.user_allowed && l.tours.length));
          return [JSON.stringify(strands), (x, y, mpp, margin) => strandAt(strands, x, y, mpp, margin)];
        }
        """)
        let made = make?.call(withArguments: [String(decoding: net, as: UTF8.self), String(decoding: list, as: UTF8.self)])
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
        guard let i = find?.call(withArguments: [x, y, mpp, margin])?.toInt32(), lines.indices.contains(Int(i)) else { return nil }
        return Int(i)
    }

    // --- its paths, as strandPaths of network.js makes them ----------------------------------

    func strokes(_ mpp: Double) -> [Stroke] {
        if let d = drawn, d.mpp == mpp { return d.strokes }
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
        var path = Path()
        for s in strands where s.on.contains(line) { Self.beside(&path, s.p, 0) }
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
