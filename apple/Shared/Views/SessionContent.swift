import SwiftUI

struct SessionMod: Decodable, Sendable {
    var path: String
    var installed: Bool
    var status: String
    var author: String
}

struct SessionContent: Decodable, Sendable {
    var ready: Bool
    var hashes_ready: Bool?
    var map: SessionMod?
    var buses: [SessionMod]
    var vehicles: [SessionMod]
    var parts: [SessionMod]
    var traffic: [SessionMod]
    var sounds: [SessionMod]

    struct Part: Identifiable {
        var id: String
        var title: LocalizedStringKey
        var mods: [SessionMod]
        var missing: [SessionMod] { mods.filter { !$0.installed } }
        var different: [SessionMod] { mods.filter { $0.status == "mismatch" } }
    }

    var sections: [Part] {
        [
            Part(id: "vehicles", title: "Server buses", mods: vehicles),
            Part(id: "buses", title: "Buses of the players", mods: buses),
            Part(id: "map", title: "Map", mods: map.map { [$0] } ?? []),
            Part(id: "parts", title: "Objects and splines of the map", mods: parts),
            Part(id: "sounds", title: "Sound folders", mods: sounds),
            Part(id: "traffic", title: "AI traffic", mods: traffic),
        ].filter { !$0.mods.isEmpty }
    }

    var comparing: Bool { hashes_ready == false || sections.contains { $0.mods.contains { $0.status == "checking" } } }
}

/// Under "The server offers none of the vehicles installed here": which ones it asks for.
struct MissingServerBuses: View {
    @Environment(LauncherStore.self) private var store
    @State private var showing = false

    var body: some View {
        let buses = store.snapshot.host_vehicles ?? []
        let shown = buses.prefix(5).joined(separator: ", ")
        let names = buses.count > 5 ? "\(shown) (+\(buses.count - 5))" : shown
        VStack(alignment: .leading, spacing: 8) {
            if !buses.isEmpty {
                Text(verbatim: tr("Required by this server: {buses}", ["buses": names]))
                    .font(.inter(12.5)).foregroundStyle(Theme.muted)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Button { showing = true } label: { Label("Show missing content", systemImage: "magnifyingglass") }
                .buttonStyle(.launcher(.plain, small: true))
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .sheet(isPresented: $showing) { SessionContentView(address: store.choice.lan_addr).launcherSheet(store) }
    }
}

/// What the session uses and what of it is missing or different here (`launcher/ui/js/session-mods.js`);
/// nothing is downloaded from here.
struct SessionContentView: View {
    private static let shown = 100
    private static let tries = 60

    var address: String
    @Environment(\.dismiss) private var dismiss
    @State private var content: SessionContent?
    @State private var problem = false
    @State private var late = false
    @State private var round = 0

    var body: some View {
        PickerFrame(title: "Mods of this session") {
            Scroll {
                VStack(alignment: .leading, spacing: 16) {
                    if problem { Notice(text: String(localized: "Could not read the server's content list."), kind: .warn) }
                    if let content {
                        ForEach(content.sections) { section($0) }
                        state(of: content)
                    } else if !problem {
                        LoadingRow(text: "Looking up what the map uses...")
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 20)
            }
        } foot: {
            Button { round += 1 } label: { Label("Check again", systemImage: "arrow.clockwise") }.buttonStyle(.secondary)
            Spacer()
            Button("Close") { dismiss() }.buttonStyle(.primary)
        }
        .task(id: round) { await look(refresh: round > 0) }
    }

    @ViewBuilder
    private func state(of content: SessionContent) -> some View {
        if !content.ready {
            if late {
                Text("The host could not say what its map uses.").font(.inter(13)).foregroundStyle(Theme.muted)
            } else {
                LoadingRow(text: "Looking up what the map uses...")
            }
        } else if content.comparing {
            if late {
                Text("Some versions could not be compared.").font(.inter(13)).foregroundStyle(Theme.muted)
            } else {
                LoadingRow(text: "Checking installed versions...")
            }
        }
    }

    private func section(_ part: SessionContent.Part) -> some View {
        let missing = part.missing
        let different = part.different
        let rows = missing + different
        return VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                Text(part.title).font(.inter(15, .semibold))
                Spacer(minLength: 8)
                Text(verbatim: summary(part, missing.count, different.count))
                    .font(.inter(12.5)).foregroundStyle(rows.isEmpty ? Theme.muted : Theme.warn)
            }
            ForEach(rows.prefix(Self.shown).indices, id: \.self) { row(rows[$0]) }
            if rows.count > Self.shown {
                Text(verbatim: tr("and {n} more", ["n": "\(rows.count - Self.shown)"])).font(.inter(12.5)).foregroundStyle(Theme.muted)
            }
        }
    }

    private func row(_ mod: SessionMod) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            VStack(alignment: .leading, spacing: 1) {
                Text(verbatim: mod.path).font(.inter(13.5))
                if !mod.author.isEmpty { Text(verbatim: mod.author).font(.inter(12)).foregroundStyle(Theme.muted) }
            }
            Spacer(minLength: 8)
            if mod.installed { Text("Different version").font(.inter(12.5)).foregroundStyle(Theme.warn) }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func summary(_ part: SessionContent.Part, _ missing: Int, _ different: Int) -> String {
        let all = "\(part.mods.count)"
        if missing > 0, different > 0 { return tr("{n} missing, {diff} different", ["n": "\(missing)", "diff": "\(different)"]) }
        if missing > 0 { return tr("{n} of {all} missing", ["n": "\(missing)", "all": all]) }
        if different > 0 { return tr("{diff} of {all} different version", ["diff": "\(different)", "all": all]) }
        if !late, part.mods.contains(where: { $0.status == "checking" }) { return tr("Checking versions...") }
        return tr("All {all} installed", ["all": all])
    }

    private func look(refresh: Bool) async {
        problem = false
        late = false
        let asked = address
        do {
            let host = try await offMain { try Bridge.api(HostStatus.self, "server_query", ["address": asked]) }
            let gateway = host.reached_at ?? asked
            for turn in 0..<Self.tries {
                let again = refresh && turn == 0
                let found = try await offMain { try Bridge.api(SessionContent.self, "session_mods", ["address": gateway, "refresh": again]) }
                try Task.checkCancellation()
                content = found
                if found.ready, !found.comparing { return }
                try await Task.sleep(nanoseconds: 1_000_000_000)
            }
            late = true
        } catch {
            guard !Task.isCancelled else { return }
            problem = true
            late = true
        }
    }
}
