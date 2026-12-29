import SwiftUI

/// A map of the picker with all its lines (`launcher/ui/js/pages/network-view.js`): one chosen, on
/// the map or in the list, is the duty's.
struct NetworkPreview: View {
    @Environment(LauncherStore.self) private var store
    var map: MapInfo
    var back: () -> Void
    var chosen: () -> Void
    @State private var network: MapNetwork?

    var body: some View {
        HStack(alignment: .top, spacing: 14) {
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 8) {
                    Button(action: back) { Label("Back", systemImage: "chevron.left") }.buttonStyle(.launcher(.plain, small: true))
                    Text(verbatim: map.title).font(.inter(15, .semibold)).lineLimit(1)
                }
                Text("Click a line to drive it.").font(.inter(13)).foregroundStyle(Theme.muted)
                LineTabs(differ: network?.lists.differ ?? false)
                if let e = network?.error { Notice(text: e, kind: .danger) }
                Scroll {
                    LazyVStack(spacing: 2) {
                        if let network {
                            if !network.ready && network.lines.isEmpty { LoadingRow(text: "Reading the timetable…") }
                            ForEach(Array(network.lines.enumerated()), id: \.offset) { i, l in
                                DutyPickRow(on: network.lit == i, action: { take(l) }) {
                                    LineBadge(line: l.name, place: i)
                                    Text(verbatim: l.termini.joined(separator: " - ")).font(.inter(13.5)).foregroundStyle(Theme.text2).lineLimit(1)
                                }
                                .onHover { network.lit = $0 ? i : nil }
                            }
                        }
                    }
                    .padding(4)
                }
                .frame(maxHeight: .infinity)
                .fieldBackground()
                Button { take(nil) } label: { Label("Choose this map", systemImage: "checkmark") }.buttonStyle(.primary)
            }
            .frame(width: 280)
            MapCanvas(network: network, onLine: take)
        }
        .padding(.horizontal, 20)
        .task(id: map.file) { network = MapNetwork(map: map.file, tab: store.lineTab) }
    }

    private func take(_ line: LineInfo?) {
        store.chooseMap(map.file, line: line?.name)
        chosen()
    }
}

/// The lines of the duty's map beside the phone's list of them.
struct LineNetworkPanel: View {
    @Environment(LauncherStore.self) private var store
    var chosen: () -> Void
    @State private var network: MapNetwork?

    var body: some View {
        let c = store.choice
        MapCanvas(network: network, legend: false) { l in
            if l.name != store.pickedLine?.name { store.chooseLine(l.name) }
            chosen()
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .task(id: "\(c.map)|\(c.date)") { network = MapNetwork(map: c.map, date: c.date, day: c.prep_day, tab: store.lineTab) }
    }
}

struct NetworkToggle: View {
    @Environment(LauncherStore.self) private var store
    var body: some View {
        if store.map != nil {
            ToggleRow(label: "Show every line on the map", isOn: store.showNetwork) { store.showNetwork = $0; store.refreshNetwork() }
        }
    }
}
