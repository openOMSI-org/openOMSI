import SwiftUI

/// Drive in a large window, the desktop launcher's Big Map (`lay-bigmap` in `launcher/ui`): the
/// map fills the page, the duty, the day, the roadbook, the bus and Start stand on it.
struct BigMap: View {
    @Environment(LauncherStore.self) private var store
    var size: CGSize

    var body: some View {
        let left = min(400, max(300, size.width * 0.27)), right = min(330, max(250, size.width * 0.22))
        let tour = store.choice.free ? nil : store.tour
        ZStack {
            MapCanvas(inset: EdgeInsets(top: 90, leading: left + 80, bottom: 100, trailing: tour == nil ? 12 : right + 120), full: true, network: store.shownNetwork)
            HStack(alignment: .bottom, spacing: 12) {
                VStack(spacing: 12) {
                    Scroll { DutyPanel().padding(16) }
                        .frame(maxHeight: .infinity)
                        .floating()
                    BusThumb().floating()
                }
                .frame(width: left)
                VStack(spacing: 12) {
                    HStack(alignment: .top, spacing: 12) {
                        DayBar().floating().frame(maxWidth: 560).frame(maxWidth: .infinity)
                        if let tour { Roadbook(tour: tour).floating().frame(width: right) }
                    }
                    .frame(maxHeight: .infinity, alignment: .top)
                    StartBar().floating()
                }
            }
            .padding(12)
        }
        .padding(16)
    }
}

private extension View {
    func floating() -> some View {
        clipShape(RoundedRectangle(cornerRadius: Theme.radius, style: .continuous))
            .background { RoundedRectangle(cornerRadius: Theme.radius, style: .continuous).fill(Theme.surface).shadow(color: .black.opacity(0.3), radius: 12, y: 6) }
            .hairline(Theme.radius)
    }
}

private struct DutyPanel: View {
    @Environment(LauncherStore.self) private var store

    var body: some View {
        let c = store.choice
        let lines = store.drivable
        VStack(alignment: .leading, spacing: 14) {
            if c.lan_mode == "host" || c.lan_mode == "join" { MultiplayerDutyNotice() }
            ModSetOffer()
            mapRow
            if let m = store.map, c.lan_mode != "join" { NotesBox(kind: "map", file: m.file) }
            NetworkToggle()
            Segmented(items: [("line", "Timetable"), ("free", "Free drive")], selection: c.free ? "free" : "line", full: true) { store.act("free", ["on": $0 == "free"]) }
            if c.free {
                Text("Free driving: the bus starts where you chose, with the traffic and the timetable's buses around it, but no line of your own.")
                    .font(.inter(14)).foregroundStyle(Theme.muted).fixedSize(horizontal: false, vertical: true)
            } else if store.snapshot.loading_lines && store.lines.isEmpty {
                LoadingRow(text: "Reading the timetable…")
            } else if lines.isEmpty {
                DutyTools()
                Notice(text: String(localized: "This map has no lines to drive on this date. Choose a free drive, or another date."))
            } else {
                DutyTools()
                LineList(lines: lines)
                if let l = store.pickedLine { TourList(line: l) }
                DutyExtras(lines: store.lineLists.map)
            }
            StartAt()
        }
        .modifier(ModSetReading())
    }

    @ViewBuilder private var mapRow: some View {
        if let m = store.map {
            Button { store.picker = .map } label: {
                HStack(spacing: 12) {
                    MapPictureView(url: store.mapPicture(m.file)).frame(width: 96, height: 54)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(verbatim: m.title).font(.inter(15, .semibold)).lineLimit(1)
                        Text((m.installed == true ? String(localized: "Mod") + " - " : "") + tr("{n} entry points", ["n": "\(m.entry_points.count)"]))
                            .font(.inter(12.5)).foregroundStyle(Theme.muted).lineLimit(1)
                    }
                    Spacer(minLength: 0)
                    Image(systemName: "map.fill").foregroundStyle(Theme.text2)
                }
                .padding(8).fieldBackground().contentShape(Rectangle())
            }
            .buttonStyle(.padPlain)
            .help("Change map")
        } else if store.snapshot.loading_content {
            LoadingRow(text: "Reading the maps…")
        } else {
            Notice(text: String(localized: "No map is installed."), kind: .warn)
        }
    }
}

private struct DayBar: View {
    @Environment(LauncherStore.self) private var store
    @State private var more = false

    var body: some View {
        HStack(alignment: .bottom, spacing: 8) {
            Field("Start time") { TimeField() }.frame(width: 84)
            Field("Date") { DateField() }.frame(width: 164)
            Field("Weather") { WeatherSelect() }
            Button { more = true } label: { Image(systemName: "slider.horizontal.3") }.buttonStyle(.secondary)
                .help("Day & weather").accessibilityLabel(Text("Day & weather"))
        }
        .disabled(store.choice.lan_mode == "join")
        .padding(.horizontal, 12).padding(.vertical, 10)
        .sheet(isPresented: $more) {
            PickerFrame(title: "Day & weather") {
                Scroll {
                    HStack(alignment: .top, spacing: 16) { TimeCard(); ConditionsCard() }.padding(.horizontal, 20)
                }
            } foot: {
                Spacer()
                Button("Close") { more = false }.buttonStyle(.primary)
            }
            .launcherSheet(store)
        }
    }
}

private struct BusThumb: View {
    @Environment(LauncherStore.self) private var store
    @State private var more = false

    var body: some View {
        HStack(spacing: 12) {
            Group {
                if store.bus != nil, store.picker != .bus, !more { BusPreview(buttons: false) } else { Theme.surface2.overlay { Image(systemName: "bus").foregroundStyle(Theme.muted) } }
            }
            .frame(width: 132, height: 100)
            .clipShape(RoundedRectangle(cornerRadius: Theme.radiusSm, style: .continuous))
            VStack(alignment: .leading, spacing: 8) {
                VStack(alignment: .leading, spacing: 1) {
                    Text(verbatim: store.bus?.name ?? String(localized: store.snapshot.loading_content ? "Reading the buses…" : "No bus is installed.")).font(.inter(15, .semibold)).lineLimit(1)
                    if store.noServerBus {
                        Text("The server offers none of the vehicles installed here").font(.inter(12)).foregroundStyle(Theme.danger).lineLimit(2)
                        MissingServerBuses()
                    } else {
                        Text(verbatim: store.bus?.manufacturer ?? "").font(.inter(12.5)).foregroundStyle(Theme.muted).lineLimit(1)
                    }
                }
                if let b = store.bus { PaintSelect(bus: b, arrows: false) }
                HStack(spacing: 6) {
                    Button { store.picker = .bus } label: { Label("Change bus", systemImage: "bus.fill") }.disabled(store.offeredVehicles.isEmpty)
                    Button { more = true } label: { Image(systemName: "slider.horizontal.3") }.disabled(store.bus == nil)
                        .help("Vehicle settings & details").accessibilityLabel(Text("Vehicle settings & details"))
                }
                .buttonStyle(.launcher(.plain, small: true))
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(10)
        .sheet(isPresented: $more) {
            PickerFrame(title: "Vehicle settings & details") {
                Scroll { BusCard().padding(.horizontal, 20) }
            } foot: {
                Spacer()
                Button("Close") { more = false }.buttonStyle(.primary)
            }
            .launcherSheet(store)
        }
    }
}

/// The trips of the tour, the stops of the one a start takes under it, and what to type into the IBIS.
private struct Roadbook: View {
    @Environment(LauncherStore.self) private var store
    var tour: TourInfo

    var body: some View {
        let current = store.startTrip?.index
        let now = Double(store.choice.time * 60)
        VStack(alignment: .leading, spacing: 0) {
            VStack(alignment: .leading, spacing: 2) {
                SectionTitle("Roadbook")
                Text(tr("Tour {n}", ["n": tour.number])).font(.inter(15, .semibold)).lineLimit(1)
                Text("Click a trip to start with it").font(.inter(12.5)).foregroundStyle(Theme.muted)
            }
            .padding(.horizontal, 14).padding(.top, 6).padding(.bottom, 10)
            ScrollViewReader { proxy in
                Scroll {
                    LazyVStack(alignment: .leading, spacing: 2) {
                        ForEach(tour.trips, id: \.index) { x in
                            row(x, on: x.index == current, past: x.arrival < now - 60 && x.index != current).id(x.index)
                            if x.index == current { stops(x) }
                        }
                    }
                    .padding(.horizontal, 6)
                }
                .onAppear { if let current { proxy.scrollTo(current, anchor: .top) } }
                .onChange(of: "\(tour.id)|\(current ?? -1)") { if let current { withAnimation { proxy.scrollTo(current, anchor: .top) } } }
            }
            IbisBox(trip: store.startTrip).padding(10)
        }
        .frame(maxHeight: .infinity, alignment: .top)
    }

    private func row(_ x: TripInfo, on: Bool, past: Bool) -> some View {
        DutyPickRow(on: on, dim: past, action: { store.act("pick_trip", ["index": x.index, "departure": x.departure]) }) {
            VStack(alignment: .leading, spacing: 1) {
                Text(hhmm(x.departure)).font(.inter(14, .bold).monospacedDigit())
                Text(hhmm(x.arrival)).font(.inter(12).monospacedDigit()).foregroundStyle(Theme.muted)
            }
            .frame(width: 44, alignment: .leading)
            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 6) {
                    if isDepotRun(x) { Text("Depot run").font(.inter(12.5)).foregroundStyle(Theme.muted) } else if !x.shown.isEmpty { LineBadge(line: x.line) }
                    if x.km > 0 { Text(verbatim: String(format: "%.1f km", x.km)).font(.inter(12)).foregroundStyle(Theme.muted) }
                }
                Text(verbatim: "\(x.from) → \(x.terminus)").font(.inter(13)).lineLimit(2).multilineTextAlignment(.leading)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private func stops(_ x: TripInfo) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            ForEach(Array(x.served.enumerated()), id: \.offset) { i, s in
                HStack(spacing: 10) {
                    Text(hhmm(i == 0 && s.dep > 0 ? s.dep : s.arr > 0 ? s.arr : s.dep)).monospacedDigit().foregroundStyle(Theme.muted).frame(width: 40, alignment: .leading)
                    Circle().fill(i == 0 || i == x.served.count - 1 ? Theme.accent : Theme.surface4).frame(width: 7, height: 7)
                    Text(verbatim: s.name).lineLimit(1)
                }
                .font(.inter(12.5))
            }
        }
        .padding(.horizontal, 10).padding(.vertical, 8)
    }
}

private struct StartBar: View {
    @Environment(LauncherStore.self) private var store

    var body: some View {
        let c = store.choice
        let trip = store.startTrip
        let title = [store.bus?.name ?? String(localized: "No bus is installed."), store.dutyTitle, trip.map { "\(hhmm($0.departure)) - \(hhmm($0.arrival))" }].compactMap { $0 }.joined(separator: " | ")
        let place = store.map?.entry_points.first { $0.index == c.entry }.map { tr("starting at {place}", ["place": entryName($0)]) }
        let sub = ["\(c.hhmm), \(store.dateTitle)", store.weatherTitle, store.map?.title, place].compactMap { $0 }.joined(separator: " | ")
        HStack(spacing: 14) {
            if let trip, !isDepotRun(trip) { DestinationSign(number: trip.line, to: trip.terminus).frame(width: 190) }
            VStack(alignment: .leading, spacing: 3) {
                Text(verbatim: title).font(.inter(14.5, .semibold)).lineLimit(1).help(Text(verbatim: title))
                Text(verbatim: sub).font(.inter(12.5)).foregroundStyle(Theme.muted).lineLimit(1).help(Text(verbatim: sub))
                if let m = store.bus?.missing_packs, !m.isEmpty {
                    Text(tr("Parts of this bus come from packs that are not installed: {packs}", ["packs": m.joined(separator: ", ")])).font(.inter(12.5)).foregroundStyle(Theme.warn).lineLimit(1)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            StartActions()
        }
        .padding(12)
    }
}
