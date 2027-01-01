import SwiftUI
#if os(iOS)
import SafariServices
#endif

/// What the friends list's core says (`omsi-launcher-api`'s friends.rs, `services/friends`).
struct FriendsState: Decodable, Equatable, Sendable {
    struct Online: Decodable, Equatable, Sendable {
        var playing: Bool
        var map: String
        var join: String?
    }

    struct Player: Decodable, Equatable, Identifiable, Sendable {
        var id, name: String
        var owns: Bool
        var online: Online?
    }

    struct Me: Decodable, Equatable, Sendable {
        var name, code: String
        var owns: Bool
    }

    struct Book: Decodable, Equatable, Sendable {
        var me: Me
        var friends, asks, asked, blocked: [Player]
    }

    var signed_in, join, checking, connected, lost: Bool
    var waiting, error, unproven: String?
    var list: Book?
    var refused: Int
    var why: String
}

extension LauncherStore {
    /// Keeps `friends` as the core knows it. A player who never signed in costs one look.
    func watchFriends() async {
        while !Task.isCancelled {
            let wanted = friends == nil || page == .friends || page == .profile || friends?.signed_in == true
            if wanted, !(inProcess && snapshot.in_game), let now = try? await offMain({ try Bridge.api(FriendsState.self, "friends_status") }) { take(friends: now) }
            try? await Task.sleep(for: .milliseconds(friends?.waiting != nil ? 500 : 2000))
        }
    }

    func friends(_ cmd: String, _ args: [String: Any] = [:]) {
        Task {
            if let now = await ask(FriendsState.self, "friends_" + cmd, args) { take(friends: now) }
        }
    }

    private func take(friends now: FriendsState) {
        let before = friends
        if now != before { friends = now }
        if let before, now.refused > before.refused { say(now.why, error: true) }
    }

    func joinFriend(_ code: String) {
        Task {
            guard let host = await ask(HostStatus.self, "server_query", ["address": code]) else { return }
            if host.max_players > 0, host.players >= host.max_players {
                say(tr("the session is full ({} players)", ["": "\(host.players)"]), error: true)
            } else {
                joinSession(code, map: installedMap(host.map)?.file)
            }
        }
    }
}

struct FriendsPage: View {
    @Environment(LauncherStore.self) private var store

    var body: some View {
        PageScroll("Friends", subtitle: "See who is online and join their session with one click.", maxWidth: 760) {
            if let st = store.friends {
                if !st.signed_in {
                    FriendsSignIn(st: st)
                } else if let book = st.list {
                    FriendsList(st: st, book: book)
                } else {
                    Card {
                        VStack(alignment: .leading, spacing: 14) {
                            if st.lost {
                                offlineNotice
                            } else {
                                HStack(spacing: 8) {
                                    ProgressView().controlSize(.small)
                                    Text("Connecting to the friends service...").font(.inter(13.5)).foregroundStyle(Theme.muted)
                                }
                            }
                            Button("Sign out") { store.friends("sign_out") }.buttonStyle(.launcher(.ghost, small: true))
                        }
                    }
                }
            } else {
                ProgressView().controlSize(.small)
            }
        }
        .onAppear { if store.friends?.signed_in == true, store.friends?.connected == false { store.friends("retry") } }
    }
}

@MainActor private var offlineNotice: some View {
    Notice(text: String(localized: "No connection to the friends service. It is tried again by itself."), kind: .warn)
}

struct SteamLogo: View {
    var size: CGFloat = 16
    var body: some View { Image("Steam").resizable().scaledToFit().frame(width: size, height: size).accessibilityHidden(true) }
}

/// On the Profile: the sign-in, or one quiet line under the driver once it is done.
struct SteamSignIn: View {
    @Environment(LauncherStore.self) private var store

    var body: some View {
        if let st = store.friends, !st.signed_in { FriendsSignIn(st: st) }
    }
}

struct SteamLine: View {
    @Environment(LauncherStore.self) private var store

    var body: some View {
        if let st = store.friends, st.signed_in {
            HStack(spacing: 8) {
                SteamLogo()
                Text(verbatim: st.list?.me.name ?? "Steam").font(.inter(12.5)).lineLimit(1)
                Button("Sign out") { store.friends("sign_out") }.buttonStyle(.launcher(.ghost, small: true))
            }
            .foregroundStyle(Theme.muted)
        }
    }
}

private struct FriendsSignIn: View {
    @Environment(LauncherStore.self) private var store
    var st: FriendsState
    @State private var name = ""

    var body: some View {
        Card("Sign in through Steam") {
            VStack(alignment: .leading, spacing: 14) {
                if let page = st.waiting {
                    waiting(page)
                } else {
                    Text("Your password is typed on Steam's own page. openOMSI only learns which Steam account is yours, and your friends never see it.")
                        .font(.inter(13.5)).fixedSize(horizontal: false, vertical: true)
                    Text("OMSI 2 from a box or another shop was activated on Steam too: sign in with that Steam account.")
                        .font(.inter(12.5)).foregroundStyle(Theme.muted).fixedSize(horizontal: false, vertical: true)
                    if let e = st.error { Notice(text: e, kind: .danger) }
                    Field("Name your friends see") { InputField(prompt: "", text: $name, onSubmit: signIn) }
                    HStack(spacing: 8) {
                        Button(action: signIn) { Label { Text("Sign in through Steam") } icon: { SteamLogo() } }.buttonStyle(.primary).disabled(name.isBlank)
                        Button("Privacy") { Platform.openURL("https://openomsi.org/privacy/") }.buttonStyle(.ghost)
                    }
                    Text("Session codes and servers work without signing in.").font(.inter(12.5)).foregroundStyle(Theme.muted)
                }
            }
        }
        .onAppear { if name.isEmpty { name = store.snapshot.config.profile } }
        #if os(iOS)
        .fullScreenCover(isPresented: Binding(get: { st.waiting != nil }, set: { _ in })) {
            if let url = st.waiting.flatMap(URL.init(string:)) {
                WebPage(url: url) { store.friends("cancel") }.ignoresSafeArea()
            }
        }
        #endif
    }

    @ViewBuilder private func waiting(_ page: String) -> some View {
        #if os(iOS)
        ProgressView().controlSize(.small)
        #else
        HStack(spacing: 8) {
            ProgressView().controlSize(.small)
            Text("Sign in on the Steam page that opened in your browser.").font(.inter(13.5))
        }
        HStack(spacing: 8) {
            Button { Platform.openURL(page) } label: { Label("Open the page again", systemImage: "arrow.up.right.square") }.buttonStyle(.launcher(.plain, small: true))
            Button("Cancel") { store.friends("cancel") }.buttonStyle(.launcher(.ghost, small: true))
        }
        #endif
    }

    private func signIn() {
        guard !name.isBlank else { return }
        store.friends("sign_in", ["name": name.asFriendName])
    }
}

private extension String {
    var isBlank: Bool { trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
    /// (the service takes 32 characters)
    var asFriendName: String { String(trimmingCharacters(in: .whitespacesAndNewlines).prefix(32)) }
}

#if os(iOS)
private struct WebPage: UIViewControllerRepresentable {
    var url: URL
    var closed: () -> Void

    func makeCoordinator() -> Closing { Closing(closed) }
    func makeUIViewController(context: Context) -> SFSafariViewController {
        let page = SFSafariViewController(url: url)
        page.dismissButtonStyle = .cancel
        page.delegate = context.coordinator
        return page
    }
    func updateUIViewController(_ page: SFSafariViewController, context: Context) {}

    final class Closing: NSObject, SFSafariViewControllerDelegate {
        let closed: () -> Void
        init(_ closed: @escaping () -> Void) { self.closed = closed }
        func safariViewControllerDidFinish(_ controller: SFSafariViewController) { closed() }
    }
}
#endif

private struct FriendRow<Actions: View>: View {
    var player: FriendsState.Player
    var note: String?
    var dot = false
    @ViewBuilder var actions: Actions

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 12) { who; Spacer(minLength: 8); HStack(spacing: 6) { actions } }
            VStack(alignment: .leading, spacing: 8) { who; HStack(spacing: 6) { actions } }
        }
        .padding(.vertical, 6)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private var who: some View {
        HStack(spacing: 12) {
            Avatar(name: player.name)
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 8) {
                    if dot { Circle().fill(player.online == nil ? Theme.muted : Theme.ok).frame(width: 8, height: 8).accessibilityHidden(true) }
                    Text(verbatim: player.name).font(.inter(14, .medium)).foregroundStyle(Theme.text).lineLimit(1)
                    if player.owns { OwnsTag() }
                }
                if let note { Text(verbatim: note).font(.inter(12.5)).foregroundStyle(Theme.muted).lineLimit(2) }
            }
        }
        .accessibilityElement(children: .combine)
    }
}

private struct OwnsTag: View {
    var body: some View { Tag(text: "Owns OMSI 2", kind: .ok).help("Steam confirmed that this player owns OMSI 2.") }
}

private struct FriendsList: View {
    @Environment(LauncherStore.self) private var store
    var st: FriendsState
    var book: FriendsState.Book
    @State private var code = ""
    @State private var newName: String?
    @State private var question: Question?

    enum Question {
        case remove(FriendsState.Player), block(FriendsState.Player), renew, delete
    }

    var body: some View {
        VStack(spacing: 16) {
            if !st.connected { offlineNotice }
            if !book.asks.isEmpty {
                Card("Friend requests") {
                    rows(book.asks) { p in
                        FriendRow(player: p) {
                            Button("Accept") { say("accept", p) }.buttonStyle(.launcher(.primary, small: true))
                            Button("Decline") { say("remove", p) }.buttonStyle(.launcher(.plain, small: true))
                            Button("Block") { question = .block(p) }.buttonStyle(.launcher(.ghost, small: true))
                        }
                    }
                }
            }
            Card("Friends") {
                if book.friends.isEmpty {
                    EmptyState(icon: "person.2.fill", text: "Nobody here yet. Give your friend code to a friend, or type theirs.")
                } else {
                    rows(sorted) { p in
                        FriendRow(player: p, note: doing(p.online), dot: true) {
                            if let code = p.online?.join {
                                Button { store.joinFriend(code) } label: { Label("Join", systemImage: "play.fill") }.buttonStyle(.launcher(.primary, small: true))
                            }
                            Button("Remove") { question = .remove(p) }.buttonStyle(.launcher(.ghost, small: true))
                            Button("Block") { question = .block(p) }.buttonStyle(.launcher(.ghost, small: true))
                        }
                    }
                }
            }
            add
            account
        }
        .confirm(asking, item: $question) { q in
            switch q {
            case .remove(let p): Button("Remove", role: .destructive) { say("remove", p) }
            case .block(let p): Button("Block", role: .destructive) { say("block", p) }
            case .renew: Button("New code", role: .destructive) { say(["do": "code"]) }
            case .delete: Button("Delete account", role: .destructive) { store.friends("delete") }
            }
            Button("Cancel", role: .cancel) {}
        } message: { q in
            switch q {
            case .remove: Text("You also disappear from their list.")
            case .block: Text("They no longer see you and cannot send you requests. They are not told.")
            case .renew: Text("The old code stops working. Your friends stay.")
            case .delete: Text("Your friends list is erased from the service at once. This cannot be undone.")
            }
        }
    }

    private var asking: LocalizedStringKey {
        switch question {
        case .remove(let p): "\(tr("Remove {name} from your friends?", ["name": p.name]))"
        case .block(let p): "\(tr("Block {name}?", ["name": p.name]))"
        case .renew: "Get a new friend code?"
        case .delete: "Delete your account?"
        case nil: ""
        }
    }

    private var add: some View {
        Card("Add a friend") {
            VStack(alignment: .leading, spacing: 14) {
                VStack(alignment: .leading, spacing: 6) {
                    Text("Your friend code").font(.inter(12.5, .medium)).foregroundStyle(Theme.text2)
                    HStack(spacing: 8) {
                        Text(verbatim: dashed).font(.system(size: 18, weight: .semibold, design: .monospaced)).textSelection(.enabled)
                        Button { copyText(dashed); store.say(String(localized: "Copied"), error: false) } label: { Label("Copy code", systemImage: "doc.on.doc") }
                            .buttonStyle(.launcher(.plain, small: true))
                        Button("New code") { question = .renew }.buttonStyle(.launcher(.ghost, small: true))
                    }
                }
                Field("Your friend's code") {
                    HStack(spacing: 8) {
                        InputField(prompt: "", text: $code, mono: true, onSubmit: request)
                        Button(action: request) { Label("Send a request", systemImage: "plus") }.buttonStyle(.primary).disabled(code.isBlank || !st.connected)
                    }
                }
                rows(book.asked) { p in
                    FriendRow(player: p, note: String(localized: "Waiting for an answer")) {
                        Button("Cancel") { say("remove", p) }.buttonStyle(.launcher(.plain, small: true))
                    }
                }
            }
        }
    }

    private var account: some View {
        Card("Your account") {
            VStack(alignment: .leading, spacing: 14) {
                if let name = newName {
                    HStack(spacing: 8) {
                        InputField(prompt: "Name your friends see", text: Binding(get: { name }, set: { newName = $0 }), onSubmit: rename)
                        Button("Save", action: rename).buttonStyle(.primary).disabled(name.isBlank)
                        Button("Cancel") { newName = nil }.buttonStyle(.secondary)
                    }
                } else {
                    HStack(spacing: 8) {
                        Text(verbatim: book.me.name).font(.inter(14, .semibold)).lineLimit(1)
                        if book.me.owns { OwnsTag() }
                        Button("Rename") { newName = book.me.name }.buttonStyle(.launcher(.ghost, small: true))
                    }
                }
                if !book.me.owns {
                    HStack(spacing: 12) {
                        Text(verbatim: st.unproven ?? String(localized: "Show your friends that you own OMSI 2: Steam confirms it.")).font(.inter(12.5)).foregroundStyle(Theme.muted)
                            .frame(maxWidth: .infinity, alignment: .leading)
                        if st.checking {
                            ProgressView().controlSize(.small)
                            Text("Checking…").font(.inter(12.5)).foregroundStyle(Theme.muted)
                        } else {
                            Button("Check my copy") { store.friends("verify") }.buttonStyle(.launcher(.plain, small: true))
                        }
                    }
                }
                ToggleRow(label: "Friends can join the sessions I host", help: "They see a Join button, without needing the code. An ordinary session leads them to your internet address, one in streamer mode does not.", isOn: st.join) { store.friends("join", ["on": $0]) }
                if !book.blocked.isEmpty {
                    Field("Blocked players") {
                        rows(book.blocked) { p in
                            FriendRow(player: p) { Button("Unblock") { say("remove", p) }.buttonStyle(.launcher(.plain, small: true)) }
                        }
                    }
                }
                HStack(spacing: 8) {
                    Button("Sign out") { store.friends("sign_out") }.buttonStyle(.launcher(.plain, small: true))
                    Button("Delete account") { question = .delete }.buttonStyle(.launcher(.danger, small: true))
                }
            }
        }
    }

    private func rows<Row: View>(_ players: [FriendsState.Player], @ViewBuilder _ row: @escaping (FriendsState.Player) -> Row) -> some View {
        VStack(spacing: 2) { ForEach(players) { row($0) } }
    }

    /// Those first who can be joined, then who drives, who is there, and the others by name.
    private var sorted: [FriendsState.Player] {
        func rank(_ p: FriendsState.Player) -> Int { p.online.map { $0.join != nil ? 0 : $0.playing ? 1 : 2 } ?? 3 }
        return book.friends.sorted { (rank($0), $0.name.lowercased()) < (rank($1), $1.name.lowercased()) }
    }

    private func doing(_ o: FriendsState.Online?) -> String {
        guard let o else { return String(localized: "Offline") }
        if !o.playing { return String(localized: "Online") }
        if o.map.isEmpty { return String(localized: "Driving") }
        return tr("Driving on {map}", ["map": store.installedMap("maps/\(o.map)/global.cfg")?.title ?? o.map])
    }

    private var dashed: String { book.me.code.count == 8 ? "\(book.me.code.prefix(4))-\(book.me.code.suffix(4))" : book.me.code }

    private func say(_ what: String, _ p: FriendsState.Player) { say(["do": what, "id": p.id]) }
    private func say(_ message: [String: String]) { store.friends("say", ["message": message]) }

    private func request() {
        guard !code.isBlank else { return }
        say(["do": "ask", "code": code])
        code = ""
    }

    private func rename() {
        guard let name = newName, !name.isBlank else { return }
        say(["do": "name", "name": name.asFriendName])
        newName = nil
    }
}
