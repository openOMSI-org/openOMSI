import SwiftUI

private let lengths = [("any", "Any length"), ("short", "Up to 1.5 hours"), ("medium", "1.5 to 4 hours"), ("long", "More than 4 hours")]

private func options(_ list: [(String, String)]) -> [(value: String, label: String)] {
    list.map { (value: $0.0, label: NSLocalizedString($0.1, comment: "")) }
}

/// A random duty and the weekly roster, over the lines of the Drive page.
struct DutyTools: View {
    @Environment(LauncherStore.self) private var store
    @AppStorage("random_duty") private var saved = ""
    @State private var limits = false
    @State private var week = false
    @State private var rolling = false

    private var wish: DutyWish { (try? JSONDecoder().decode(DutyWish.self, from: Data(saved.utf8))) ?? DutyWish() }

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 8) { random; roster }.fixedSize()
            VStack(alignment: .leading, spacing: 8) { random; roster }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .onAppear { DriveData.shared.load() }
        .sheet(isPresented: $limits) { limitsSheet }
        .sheet(isPresented: $week) { RosterWeek { week = false }.launcherSheet(store) }
    }

    private var random: some View {
        HStack(spacing: 8) {
            roll
            Button { limits = true } label: { Image(systemName: "slider.horizontal.3") }
                .buttonStyle(.launcher(.plain, small: true)).help("Limits of the random duty").accessibilityLabel(Text("Limits of the random duty"))
        }
    }

    @ViewBuilder private var roster: some View {
        if store.choice.lan_mode != "join" {
            Button { week = true } label: { Label("Weekly roster", systemImage: "calendar") }.buttonStyle(.launcher(.plain, small: true))
        }
    }

    private var roll: some View {
        Button {
            rolling = true
            Task { await store.rollDuty(wish); rolling = false }
        } label: { Label("Random duty", systemImage: "dice.fill") }
            .buttonStyle(.launcher(.plain, small: true))
            .help("Picks a line, a tour, a trip and a bus that suits them")
            .disabled(rolling || store.snapshot.loading_lines || store.drivable.isEmpty || store.lists.vehicles.isEmpty)
    }

    private var limitsSheet: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Random duty").font(.inter(17, .semibold))
            Field("Start time") {
                SelectField(options: options([("any", "Any time"), ("now", "Within the next hour"), ("early", "Morning"), ("day", "Midday"), ("evening", "Evening"), ("night", "Night")]),
                            selection: wish.start, onChange: { v in change { $0.start = v } })
            }
            Field("Length of the duty") { SelectField(options: options(lengths), selection: wish.length, onChange: { v in change { $0.length = v } }) }
            ToggleRow(label: "Starred buses only", isOn: wish.starred) { v in change { $0.starred = v } }
            HStack(spacing: 8) {
                Spacer()
                Button("Close") { limits = false }.buttonStyle(.launcher(.plain, small: true))
                roll
            }
        }
        .padding(20).frame(minWidth: 340).background(Theme.surface.ignoresSafeArea())
        .overlay(alignment: .top) { StatusToast().padding(12) }
        .launcherSheet(store)
    }

    private func change(_ edit: (inout DutyWish) -> Void) {
        var next = wish
        edit(&next)
        if let data = try? JSONEncoder().encode(next) { saved = String(decoding: data, as: UTF8.self) }
    }
}

/// Keeps the marks of the chosen map's roster up to date with the driver's logbook.
private struct RosterMarks: ViewModifier {
    @Environment(LauncherStore.self) private var store

    func body(content: Content) -> some View {
        let trips = store.snapshot.profile?.trips ?? []
        content.onChange(of: "\(store.choice.map)|\(store.snapshot.profile?.name ?? "")|\(trips.count)|\(trips.map(\.time).max() ?? 0)", initial: true) {
            Rosters.shared.mark(store.choice.map, trips)
        }
    }
}

private struct ShiftText: View {
    var day: RosterDay

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            if let s = day.shift {
                HStack(spacing: 6) {
                    Text(plainKey(tr(Rosters.shared.kind(s)))).font(.inter(14, .semibold))
                    LineBadge(line: s.shows)
                    Text(verbatim: "/ \(s.number)").font(.inter(14))
                }
                .lineLimit(1)
                Text(verbatim: "\(longDate(day.date)) | \(hhmm(s.start)) - \(hhmm(s.end))").font(.inter(12.5)).foregroundStyle(Theme.text2).lineLimit(1)
                Text(verbatim: "\(s.from) → \(s.to)").font(.inter(12.5)).foregroundStyle(Theme.muted).lineLimit(1)
            } else {
                Text("Day off").font(.inter(14, .semibold))
                Text(verbatim: longDate(day.date)).font(.inter(12.5)).foregroundStyle(Theme.muted)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

private extension LauncherStore {
    /// (with the computer's date in force a shift can only be driven on its day)
    func canSetUp(_ day: RosterDay) -> Bool { (!realDate || day.date == choice.date) && map != nil && !lists.vehicles.isEmpty }
}

struct RosterWeek: View {
    @Environment(LauncherStore.self) private var store
    var close: () -> Void
    @State private var rosters = Rosters.shared
    @State private var shifts = 5
    @State private var length = "medium"
    @State private var replacing = false

    var body: some View {
        let map = store.choice.map
        let roster = rosters.of(map)
        PickerFrame(title: "Weekly roster") {
            Scroll {
                VStack(alignment: .leading, spacing: 14) {
                    Text(verbatim: "\(String(localized: "A week of shifts from this map's own timetable, from the date of the Drive page on.")) \(String(localized: "This free-drive roster is separate from Career's Your roster: skipping or swapping a shift costs nothing."))")
                        .font(.inter(13.5)).foregroundStyle(Theme.muted).fixedSize(horizontal: false, vertical: true)
                    ViewThatFits(in: .horizontal) {
                        HStack(alignment: .bottom, spacing: 12) { wishes; button(map, roster) }
                        VStack(alignment: .leading, spacing: 12) { HStack(spacing: 12) { wishes }; button(map, roster) }
                    }
                    if let roster {
                        VStack(spacing: 0) {
                            ForEach(Array(roster.days.enumerated()), id: \.element.date) { i, day in
                                row(day, i, next: i == roster.next)
                                if i < roster.days.count - 1 { Divider().overlay(Theme.surface3) }
                            }
                        }
                    }
                }
                .padding(.horizontal, 20).padding(.bottom, 12)
            }
        } foot: {
            Spacer()
            Button("Close", action: close).buttonStyle(.secondary)
        }
        .overlay(alignment: .top) { StatusToast().padding(12) }
        .modifier(RosterMarks())
        .onAppear { if let roster { shifts = roster.shifts; length = roster.length } }
        .confirm("Weekly roster", isPresented: $replacing) {
            Button("Propose a week") { propose() }
        } message: {
            Text("Propose a new week in place of this one?")
        }
    }

    @ViewBuilder
    private var wishes: some View {
        Field("Shifts a week") { SelectField(options: (1 ... 7).map { ("\($0)", "\($0)") }, selection: "\(shifts)", onChange: { shifts = Int($0) ?? 5 }) }.frame(width: 120)
        Field("Length of the duty") { SelectField(options: options(lengths), selection: length, onChange: { length = $0 }) }.frame(width: 200)
    }

    private func button(_ map: String, _ roster: Roster?) -> some View {
        HStack(spacing: 12) {
            Button { if roster?.next != nil { replacing = true } else { propose() } } label: { Label("Propose a week", systemImage: "calendar") }
                .buttonStyle(.launcher(roster == nil ? .primary : .plain)).disabled(rosters.step != nil || map.isEmpty)
            if let step = rosters.step {
                ProgressView().controlSize(.small).tint(Theme.accent)
                if step > 0 { Text(verbatim: "\(step + 1) / 7").font(.inter(13).monospacedDigit()).foregroundStyle(Theme.muted) }
            }
        }
        .fixedSize()
    }

    private func row(_ day: RosterDay, _ i: Int, next: Bool) -> some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 12) { ShiftText(day: day).frame(minWidth: 300); state(day, i, next) }
            VStack(alignment: .leading, spacing: 8) { ShiftText(day: day); HStack(spacing: 8) { state(day, i, next) } }
        }
        .padding(.vertical, 10)
        .opacity(day.shift == nil || day.shift?.state == "skipped" ? 0.6 : 1)
    }

    @ViewBuilder
    private func state(_ day: RosterDay, _ i: Int, _ next: Bool) -> some View {
        let map = store.choice.map
        if let s = day.shift {
            if !s.marks.isEmpty {
                let mean = Int((s.marks.map(\.total).reduce(0, +) / Double(s.marks.count)).rounded())
                HStack(spacing: 4) {
                    Text(verbatim: "\(mean)").font(.inter(14, .bold))
                    Text(verbatim: "\(s.marks.count) / \(s.trips)").font(.inter(13)).foregroundStyle(Theme.muted)
                }
                .monospacedDigit().help("Mark")
            }
            if s.state == "done" { Label("Done", systemImage: "checkmark").font(.inter(13, .medium)).foregroundStyle(Theme.ok) }
            if s.state.isEmpty {
                Button("Set up") { close(); Task { await store.setUpShift(i) } }
                    .buttonStyle(.launcher(next ? .primary : .plain, small: true)).disabled(rosters.step != nil || !store.canSetUp(day))
                icon("arrow.triangle.2.circlepath", "Swap") { swap(i) }.disabled(rosters.step != nil)
                icon("checkmark", "Done") { rosters.change(map, i) { $0.state = "done" } }
                Button("Skip") { rosters.change(map, i) { $0.state = "skipped" } }.buttonStyle(.launcher(.ghost, small: true))
            } else {
                icon("arrow.uturn.backward", "Undo") { rosters.change(map, i) { $0.state = "" } }
            }
        }
    }

    private func icon(_ symbol: String, _ label: LocalizedStringKey, _ action: @escaping () -> Void) -> some View {
        Button(action: action) { Image(systemName: symbol) }.buttonStyle(.launcher(.ghost, small: true)).help(label).accessibilityLabel(Text(label))
    }

    private func propose() {
        let (map, date) = (store.choice.map, store.choice.date)
        work("This map has no shifts for this week.") { try await rosters.propose(map, from: date, shifts: shifts, length: length) }
    }

    private func swap(_ i: Int) {
        let map = store.choice.map
        work("No duty of this map fits: allow another time or length.") { try await rosters.swap(map, i) }
    }

    private func work(_ none: String, _ run: @escaping @MainActor () async throws -> Bool) {
        Task {
            do {
                if try await !run() { store.say(tr(none), error: true) }
            } catch {
                store.say(error.localizedDescription, error: true)
            }
        }
    }
}

/// The next shift of the chosen map, on the Home page: nothing without a roster.
struct NextShift: View {
    @Environment(LauncherStore.self) private var store
    @State private var week = false

    var body: some View {
        if store.choice.lan_mode != "join", let roster = Rosters.shared.of(store.choice.map) {
            HStack(spacing: 14) {
                if let i = roster.next {
                    Text("Next shift").font(.inter(14, .semibold))
                    ShiftText(day: roster.days[i])
                    Button("Set up") { Task { await store.setUpShift(i) } }
                        .buttonStyle(.launcher(.primary, small: true)).disabled(!store.canSetUp(roster.days[i]))
                } else {
                    Text("All shifts of this week are done.").font(.inter(14, .semibold)).frame(maxWidth: .infinity, alignment: .leading)
                }
                Button("Weekly roster") { week = true }.buttonStyle(.launcher(.plain, small: true))
            }
            .padding(.horizontal, 16).padding(.vertical, 12)
            .surface()
            .modifier(RosterMarks())
            .sheet(isPresented: $week) { RosterWeek { week = false }.launcherSheet(store) }
        }
    }
}
