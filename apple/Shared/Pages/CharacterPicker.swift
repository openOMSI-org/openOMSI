import ImageIO
import SwiftUI

/// A driver's character. The list and its order are the launcher's (`launcher/ui/js/characters.js`):
/// the pictures are cut from one sheet by their places in it.
struct DriverCharacter: Identifiable {
    var id: String
    var name: String
    var face: CGImage?

    static let all: [DriverCharacter] = {
        let groups = [
            ("Man", "Male_Adult_01 Male_Adult_02 Male_Adult_03 Male_Adult_04 Male_Adult_05 Male_Adult_06 Male_Adult_07 Male_Adult_08 Male_Adult_09 Male_Adult_10 Male_Adult_11 Male_Adult_12 Male_Adult_13 Male_Adult_14 Male_Adult_16 Male_Adult_17 Male_Adult_18 Male_Adult_20"),
            ("Woman", "Female_Adult_01 Female_Adult_02 Female_Adult_03 Female_Adult_04 Female_Adult_05 Female_Adult_06 Female_Adult_07 Female_Adult_08 Female_Adult_09 Female_Adult_11 Female_Adult_12 Female_Adult_13 Female_Adult_14 Female_Adult_15 Female_Adult_17"),
            ("Businessman", "Business_Male_01 Business_Male_02 Business_Male_03 Business_Male_04 Business_Male_05 Business_Male_06 Business_Male_07"),
            ("Businesswoman", "Business_Female_01 Business_Female_02 Business_Female_03 Business_Female_04"),
            ("Police officer", "Police_Male_01"),
            ("Security guard", "Security_Male_01 Security_Female_01"),
            ("Medical staff", "Medical_Male_02 Medical_Female_03"),
            ("Construction worker", "Construction_Male_01 Construction_Male_07 Construction_Male_08 Construction_Female_01"),
            ("Athlete", "Sports_Male_04 Sports_Female_02"),
            ("Courier", "Delivery_Male_01"),
            ("Gardener", "Gardener_Male_01"),
            ("Lumberjack", "Wood_Male_01")
        ]
        let columns = 12
        let people = groups.flatMap { what, ids in
            ids.split(separator: " ").enumerated().map { (id: String($1), name: "\(NSLocalizedString(what, comment: "")) \($0 + 1)") }
        }
        let sheet = Bundle.main.url(forResource: "characters", withExtension: "webp")
            .flatMap { CGImageSourceCreateWithURL($0 as CFURL, nil) }
            .flatMap { CGImageSourceCreateImageAtIndex($0, 0, nil) }
        let rows = (people.count + columns - 1) / columns
        return people.enumerated().map { at, p in
            let face = sheet.flatMap { s in
                let (w, h) = (s.width / columns, s.height / rows)
                // (a little inside: the compressed sheet bleeds the next picture over the edge)
                return s.cropping(to: CGRect(x: at % columns * w, y: at / columns * h, width: w, height: h).insetBy(dx: 3, dy: 3))
            }
            return DriverCharacter(id: p.id, name: p.name, face: face)
        }
    }()
}

private struct CharacterFace: View {
    var character: DriverCharacter?

    var body: some View {
        Group {
            if let face = character?.face {
                Image(decorative: face, scale: 1).resizable()
            } else {
                Theme.surface3.overlay { Text(verbatim: "?").font(.inter(20, .semibold)).foregroundStyle(Theme.muted) }
            }
        }
        .aspectRatio(6 / 7, contentMode: .fit)
        .accessibilityHidden(true)
    }
}

/// "Driver's character": who the player is at the wheel and on foot.
struct DriverCharacterRow: View {
    @Environment(LauncherStore.self) private var store
    @State private var open = false

    var body: some View {
        let set = store.setting("driver_character")?.string ?? ""
        let mine = DriverCharacter.all.first { $0.id == set }
        // (a figure file picked in the game)
        let file = ((set as NSString).lastPathComponent as NSString).deletingPathExtension
        let name = mine?.name ?? (file.isEmpty ? NSLocalizedString("The map's driver", comment: "") : file)
        LabeledRow("Driver's character", detail: NSLocalizedString("Who you are at the wheel and on foot, for the other players too. The high quality people are downloaded once (about 250 MB)", comment: "")) {
            Button { open = true } label: {
                HStack(spacing: 8) {
                    CharacterFace(character: mine).frame(height: 32).clipShape(RoundedRectangle(cornerRadius: 5, style: .continuous))
                    Text(name).font(.inter(14)).foregroundStyle(Theme.text).lineLimit(1)
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, 6)
                .frame(maxWidth: .infinity, minHeight: 42)
                .fieldBackground()
                .contentShape(Rectangle())
            }
            .buttonStyle(.padPlain)
        }
        .sheet(isPresented: $open) { CharacterPicker(mine: set).launcherSheet(store) }
    }
}

private struct CharacterPicker: View {
    @Environment(LauncherStore.self) private var store
    @Environment(\.dismiss) private var dismiss
    var mine: String
    @State private var search = ""

    var body: some View {
        let none = NSLocalizedString("The map's driver", comment: "")
        let q = search.trimmingCharacters(in: .whitespaces)
        let shown = DriverCharacter.all.filter { q.isEmpty || $0.name.localizedCaseInsensitiveContains(q) }
        let noneShown = q.isEmpty || none.localizedCaseInsensitiveContains(q)
        PickerFrame(title: "Driver's character") {
            VStack(alignment: .leading, spacing: 12) {
                SearchField(prompt: "Search", text: $search)
                Scroll {
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 96), spacing: 10)], spacing: 10) {
                        if noneShown { tile(nil, none) }
                        ForEach(shown) { tile($0, $0.name) }
                    }
                    .padding(2)
                    if shown.isEmpty && !noneShown { Text("Nothing found").foregroundStyle(Theme.muted).padding(8) }
                }
            }
            .padding(.horizontal, 20)
        } foot: {
            Spacer()
            Button("Close") { dismiss() }.buttonStyle(.secondary)
        }
    }

    private func tile(_ c: DriverCharacter?, _ name: String) -> some View {
        let id = c?.id ?? ""
        let shape = RoundedRectangle(cornerRadius: 10, style: .continuous)
        return Button {
            store.set("driver_character", id)
            dismiss()
        } label: {
            VStack(spacing: 6) {
                CharacterFace(character: c)
                Text(name).font(.inter(12.5, .medium)).foregroundStyle(Theme.text).lineLimit(2).padding(.horizontal, 6).padding(.bottom, 8)
            }
            .frame(maxWidth: .infinity)
            .background(Theme.surface2)
            .clipShape(shape)
            .overlay { shape.strokeBorder(Theme.accent, lineWidth: id == mine ? 2 : 0) }
        }
        .buttonStyle(.padPlain)
        .accessibilityAddTraits(id == mine ? .isSelected : [])
    }
}
