import CoreImage
import CoreImage.CIFilterBuiltins
import SwiftUI

/// OMSI 2 from the player's own Steam account (the commands `steam_*` of
/// `crates/omsi-launcher-api/src/steam.rs`): a QR code for the Steam app (on an iPhone,
/// which cannot scan its own screen, the account's name and password), the DLC on the account, then the download into a folder that becomes the OMSI 2 folder.
struct SteamCard: View {
    @Environment(LauncherStore.self) private var store
    @State private var st: SteamStatus?
    @State private var lib: SteamLibrary?
    @State private var libError = ""
    @State private var lang = SteamCard.defaultLanguage
    @State private var dlc: Set<Int> = []
    @State private var appliedFolder = ""
    @State private var name = ""
    @State private var password = ""
    @State private var code = ""

    static let languages: [(value: String, label: String)] = [
        ("english", "English"), ("german", "Deutsch"), ("french", "Français"), ("polish", "Polski"), ("hungarian", "Magyar"),
    ]

    static var defaultLanguage: String {
        switch Locale.current.language.languageCode?.identifier {
        case "de": "german"
        case "fr": "french"
        case "pl": "polish"
        case "hu": "hungarian"
        default: "english"
        }
    }

    private var running: Bool { ["preparing", "downloading"].contains(st?.download?.state ?? "") }
    private var signingIn: Bool { st?.login == "waiting" || st?.login == "scanned" }

    var body: some View {
        Card("OMSI 2 from Steam", hint: "Your own copy, from your Steam account") {
            VStack(alignment: .leading, spacing: 14) {
                if let st {
                    if st.available != true {
                        Notice(text: st.disabled_reason ?? String(localized: "Steam content downloads are temporarily disabled pending Valve authorization. Import an existing legitimate OMSI 2 installation instead."), kind: .warn)
                    } else if signingIn {
                        signIn(st)
                    } else if st.account == nil {
                        signedOut(st)
                    } else {
                        signedIn(st)
                    }
                } else {
                    ProgressView()
                }
            }
        }
        .task { await poll() }
    }

    // --- the states ------------------------------------------------------------------------

    @ViewBuilder private func signIn(_ st: SteamStatus) -> some View {
        let qr = VStack(spacing: 0) {
            if let url = st.qr_url, let image = Self.qrImage(url) {
                image.interpolation(.none).resizable().scaledToFit()
            } else {
                ProgressView()
            }
        }
        .frame(width: 220, height: 220)
        .padding(6)
        .background(Color.white, in: RoundedRectangle(cornerRadius: 8))
        let scan = Text("Open the Steam app on your phone, tap the Steam Guard button, then on the QR code button, and point it at this code. The code changes now and then; the one shown is always the right one.")
            .font(.inter(13.5)).foregroundStyle(Theme.text).fixedSize(horizontal: false, vertical: true)
        let cancel = Button("Cancel") { send("steam_login_cancel") }.buttonStyle(.secondary)
        let layout = Platform.isPhone ? AnyLayout(VStackLayout(alignment: .leading, spacing: 14)) : AnyLayout(HStackLayout(alignment: .top, spacing: 20))
        if let ways = st.`guard` {
            VStack(alignment: .leading, spacing: 14) {
                guardSteps(ways, wrong: st.wrong_code == true)
                cancel
            }
        } else {
            layout {
                qr
                VStack(alignment: .leading, spacing: 10) {
                    if st.login == "scanned" {
                        Notice(text: String(localized: "Scanned. Approve the sign-in in the Steam app."), icon: "checkmark.circle.fill")
                    } else {
                        scan
                    }
                    cancel
                }
            }
        }
    }

    /// What Steam Guard asks once Steam has taken the password.
    @ViewBuilder private func guardSteps(_ ways: [String], wrong: Bool) -> some View {
        if ways.isEmpty { ProgressView() }
        if ways.contains("app") {
            Notice(text: String(localized: "Open the Steam app and approve the sign-in, then come back here."))
        }
        if ways.contains("email_link") {
            Notice(text: String(localized: "Open the link in the e-mail from Steam, then come back here."))
        }
        if ways.contains("app_code") || ways.contains("email_code") {
            Text(ways.contains("app_code") ? "Type the code from the Steam app (Steam Guard) here." : "Steam sent you a code by e-mail. Type it here.")
                .font(.inter(13.5)).foregroundStyle(Theme.text).fixedSize(horizontal: false, vertical: true)
            if wrong {
                Notice(text: String(localized: "This code is not right. Try again."), kind: .danger)
            }
            InputField(prompt: "Steam Guard code", text: $code, onSubmit: sendCode)
                .textContentType(.oneTimeCode)
            Button("Continue", action: sendCode).buttonStyle(.secondary)
                .disabled(code.trimmingCharacters(in: .whitespaces).isEmpty)
        }
    }

    private func sendCode() {
        guard !code.trimmingCharacters(in: .whitespaces).isEmpty else { return }
        send("steam_login_code", ["code": code])
        code = ""
    }

    private func signInHere() {
        guard !name.trimmingCharacters(in: .whitespaces).isEmpty, !password.isEmpty else { return }
        send("steam_login_password", ["name": name, "password": password])
        password = ""
    }

    @ViewBuilder private func signedOut(_ st: SteamStatus) -> some View {
        Text(Platform.isPhone
            ? "Sign in with your Steam account: the OMSI 2 and the DLC on it are downloaded from Steam into a folder of their own. Your password goes to Steam only and is not kept."
            : "Sign in with the Steam app on your phone: the OMSI 2 and the DLC on your account are downloaded from Steam into a folder of their own. No password is typed into openOMSI.")
            .font(.inter(13.5)).foregroundStyle(Theme.text).fixedSize(horizontal: false, vertical: true)
        if st.login == "failed", let e = st.login_error {
            Notice(text: String(localized: String.LocalizationValue(e)), kind: .danger)
        }
        if Platform.isPhone {
            Field("Steam account name (not your e-mail address)") {
                InputField(prompt: "", text: $name).textContentType(.username)
            }
            Field("Password") {
                InputField(prompt: "", text: $password, secure: true, onSubmit: signInHere).textContentType(.password)
            }
            Button(action: signInHere) { Label { Text("Sign in to Steam") } icon: { SteamLogo() } }.buttonStyle(.primary)
                .disabled(name.trimmingCharacters(in: .whitespaces).isEmpty || password.isEmpty)
            Button("Scan a QR code from another phone instead") { send("steam_login") }.buttonStyle(.secondary)
        } else {
            Button { send("steam_login") } label: { Label { Text("Sign in with a QR code") } icon: { SteamLogo() } }.buttonStyle(.primary)
        }
    }

    @ViewBuilder private func signedIn(_ st: SteamStatus) -> some View {
        HStack {
            Text(String(localized: "Signed in to Steam as \(st.account ?? "")."))
                .font(.inter(13.5)).foregroundStyle(Theme.text)
            Spacer()
            Button("Sign out") {
                send("steam_logout")
                lib = nil
                dlc = []
            }
            .buttonStyle(.secondary).disabled(running)
        }
        if !libError.isEmpty {
            Notice(text: libError, kind: .danger)
        }
        if let lib {
            if !lib.owned {
                Notice(text: String(localized: "This Steam account does not own OMSI 2."), kind: .warn)
            } else {
                Field("Language") {
                    SelectField(options: Self.languages.filter { lib.languages.contains($0.value) }, selection: lang) { lang = $0 }
                        .disabled(running)
                }
                Field("What to download") {
                    VStack(alignment: .leading, spacing: 2) {
                        ToggleRow(label: "OMSI 2 - \(Self.gb(lib.base.size(lang)))", isOn: true) { _ in }.disabled(true)
                        ForEach(lib.dlc.filter(\.owned), id: \.app) { d in
                            ToggleRow(label: "\(d.shortName) - \(Self.gb(d.size.size(lang)))", isOn: dlc.contains(d.app)) { on in
                                if on { dlc.insert(d.app) } else { dlc.remove(d.app) }
                            }
                            .disabled(running)
                        }
                    }
                }
                Field("Folder", help: String(localized: "It becomes the OMSI 2 folder once the download is done. A download that was stopped goes on where it was.")) {
                    Text(st.default_folder).font(.inter(13)).foregroundStyle(Theme.text2).textSelection(.enabled)
                }
                if let d = st.download { downloadState(d) }
                if running {
                    Button("Stop") { send("steam_cancel") }.buttonStyle(.secondary)
                } else {
                    let total = lib.base.size(lang) + lib.dlc.filter { dlc.contains($0.app) }.reduce(0) { $0 + $1.size.size(lang) }
                    Button {
                        send("steam_download", ["language": lang, "dlc": Array(dlc)])
                    } label: {
                        Label(String(localized: "Download \(Self.gb(total))"), systemImage: "arrow.down.circle")
                    }
                    .buttonStyle(.primary)
                }
            }
        } else if libError.isEmpty {
            HStack(spacing: 8) { ProgressView(); Text("Reading the account…").font(.inter(13.5)).foregroundStyle(Theme.muted) }
        }
    }

    @ViewBuilder private func downloadState(_ d: SteamStatus.Download) -> some View {
        switch d.state {
        case "preparing":
            HStack(spacing: 8) { ProgressView(); Text("Getting the file lists from Steam…").font(.inter(13.5)).foregroundStyle(Theme.muted) }
        case "downloading":
            VStack(alignment: .leading, spacing: 6) {
                ProgressBar(value: d.total > 0 ? Double(d.done) / Double(d.total) : 0)
                Text("\(Self.gb(d.done)) / \(Self.gb(d.total)) · \(String(format: "%.1f", d.rate / 1e6)) MB/s")
                    .font(.inter(12)).foregroundStyle(Theme.muted).monospacedDigit()
            }
        case "done":
            Notice(text: String(localized: "Downloaded into \(d.folder)."), icon: "checkmark.circle.fill")
        case "cancelled":
            Notice(text: String(localized: "Stopped. Downloading again goes on where it was."))
        case "failed":
            Notice(text: d.message, kind: .danger)
        default:
            EmptyView()
        }
    }

    // --- the commands ----------------------------------------------------------------------

    private func send(_ cmd: String, _ args: [String: Any] = [:]) {
        do {
            st = try Bridge.api(SteamStatus.self, cmd, args)
        } catch {
            store.say(error.localizedDescription, error: true)
        }
    }

    /// The status twice a second while something runs, every few seconds otherwise; the
    /// account's library once signed in; a finished download made the OMSI 2 folder.
    private func poll() async {
        while !Task.isCancelled {
            if let s = await Self.off({ try Bridge.api(SteamStatus.self, "steam_status") }) {
                st = s
                if s.available != true {
                    lib = nil
                    libError = ""
                    return
                }
                if s.account != nil, lib == nil, libError.isEmpty {
                    do {
                        let l = try await Self.offThrowing { try Bridge.api(SteamLibrary.self, "steam_library") }
                        lib = l
                        dlc = Set(l.dlc.filter(\.owned).map(\.app))
                    } catch {
                        libError = error.localizedDescription
                    }
                }
                if s.account == nil { lib = nil; libError = "" }
                if let d = s.download, d.state == "done", appliedFolder != d.folder {
                    appliedFolder = d.folder
                    store.act("root", ["path": d.folder])
                    store.say(String(localized: "OMSI 2 was downloaded from Steam."), error: false)
                }
            }
            let busy = signingIn || running
            try? await Task.sleep(for: .milliseconds(busy ? 500 : 3000))
        }
    }

    private static func off<T: Sendable>(_ f: @escaping @Sendable () throws -> T) async -> T? {
        try? await offThrowing(f)
    }

    private static func offThrowing<T: Sendable>(_ f: @escaping @Sendable () throws -> T) async throws -> T {
        try await Task.detached(priority: .userInitiated) { try f() }.value
    }

    // --- helpers ---------------------------------------------------------------------------

    static func gb(_ b: Int64) -> String {
        String(format: b >= 10_000_000_000 ? "%.0f GB" : "%.1f GB", Double(b) / 1e9)
    }

    /// The QR code drawn here (CoreImage), crisp at any size.
    static func qrImage(_ text: String) -> Image? {
        let f = CIFilter.qrCodeGenerator()
        f.message = Data(text.utf8)
        f.correctionLevel = "M"
        guard let out = f.outputImage, let cg = CIContext().createCGImage(out, from: out.extent) else { return nil }
        return Image(decorative: cg, scale: 1)
    }
}

struct SteamStatus: Decodable, Sendable {
    struct Download: Decodable, Sendable {
        var folder: String
        var state: String
        var message: String
        var done: Int64
        var total: Int64
        var rate: Double
    }

    var available: Bool?
    var disabled_reason: String?
    var account: String?
    var login: String
    var qr_url: String?
    var `guard`: [String]?
    var wrong_code: Bool?
    var login_error: String?
    var download: Download?
    var default_folder: String
}

struct SteamLibrary: Decodable, Sendable {
    /// Bytes by language ("" for the depots of every language).
    struct Sizes: Decodable, Sendable {
        var bytes: [String: Int64]
        init(from decoder: Decoder) throws { bytes = try [String: Int64](from: decoder) }
        func size(_ lang: String) -> Int64 { (bytes[""] ?? 0) + (bytes[lang] ?? 0) }
    }

    struct Dlc: Decodable, Sendable {
        var app: Int
        var name: String
        var owned: Bool
        var size: Sizes
        var shortName: String { name.replacingOccurrences(of: #"^OMSI 2 Add-?on "#, with: "", options: [.regularExpression, .caseInsensitive]) }
    }

    var owned: Bool
    var languages: [String] = []
    var base = Sizes.empty
    var dlc: [Dlc] = []

    enum CodingKeys: String, CodingKey { case owned, languages, base, dlc }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        owned = try c.decode(Bool.self, forKey: .owned)
        languages = try c.decodeIfPresent([String].self, forKey: .languages) ?? []
        base = try c.decodeIfPresent(Sizes.self, forKey: .base) ?? .empty
        dlc = try c.decodeIfPresent([Dlc].self, forKey: .dlc) ?? []
    }
}

extension SteamLibrary.Sizes {
    static let empty: Self = {
        // (an empty one, for an account without OMSI 2)
        try! JSONDecoder().decode(Self.self, from: Data("{}".utf8))
    }()
}
