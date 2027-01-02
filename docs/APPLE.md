# openOMSI on iPhone, iPad and Mac

openOMSI runs on iPhone, iPad and Mac with a launcher made for Apple's systems. This page covers getting OMSI 2 onto the device, where files go, how the launcher is laid out, and what is still missing. The developer part at the end explains how the apps are built and released.

**iPhone and iPad:** [download openOMSI on the App Store](https://apps.apple.com/app/id6846588736).

## Requirements

| Device | Needed |
|---|---|
| iPhone, iPad | iOS / iPadOS 18.0 or newer |
| Mac | macOS 15 or newer |
| All | A complete copy of a PC installation of OMSI 2 |

One App ID covers iPhone, iPad and Mac. The app is free and holds no game content: it plays your own copy of OMSI 2, which you copy onto the device (about 4 GB without add-ons, check the free space first).

## Put OMSI 2 on an iPhone or iPad

The app's Documents folder is the content folder. The Files app shows it as **openOMSI**. On first start the launcher walks you through these ways:

**Video:** [Install OMSI 2 on iPhone and iPad](https://youtu.be/VZTSd5qt8XM) (2:09).

**From a Mac**

1. Connect the iPhone or iPad to the Mac with a cable.
2. In the Finder, select the device in the sidebar, then **Files**.
3. Drag the OMSI 2 folder onto **openOMSI**.

**From a Windows PC**

1. Install **Apple Devices** from the Microsoft Store (or iTunes).
2. Connect the device with a cable and open **Files** (File Sharing in iTunes).
3. Drag the OMSI 2 folder onto **openOMSI**.

**From a USB drive or iCloud Drive**

1. Copy the OMSI 2 folder onto the drive and plug it in.
2. In the launcher, choose the folder on the drive (**Setup**). The access is remembered for later starts.
3. Or copy the folder into **openOMSI** in the Files app; then the drive is no longer needed.

The folder to copy is the one that holds `Omsi.exe`, `maps` and `Vehicles`. On Steam: right-click OMSI 2, then **Manage → Browse local files**. Name the copy `OMSI 2`. The launcher finds it by itself once the copy is complete, and warns if the folder is not a complete installation.

## Files

| What | iPhone / iPad | Mac |
|---|---|---|
| OMSI 2, mods, screenshots | The app's Documents ("openOMSI" in Files) | The content folder beside the app, or `~/.openomsi/content` |
| Settings, profiles, sessions | `Library/Application Support/openOMSI` inside the app | `~/.openomsi` |
| `game.log` | `Library/Application Support/openOMSI` | `~/.openomsi` |
| `crash.log` | The app's Documents | `~/.openomsi` |
| Testing switches | `env.txt` in the content folder, one `OMSI_*=value` per line | Environment variables |

See [Environment variables](DEBUG_FLAGS.md) for the `OMSI_*` switches.

## The launcher

The launcher has the look and the pages of the desktop launcher ([Launcher and settings](LAUNCHER.md)). Its layout depends on the window's size, so Split View, Stage Manager and a folding phone change it as they change.

**Mac, iPad and wide windows.** A sidebar with one entry per subject, the pages of an entry as tabs above the page; your driver at the foot, which opens Profile. *Collapse the menu* keeps only its icons, and the launcher remembers it; until you choose, a window narrower than 1380 points starts that way. At 1040 points or less, the sidebar always shows icons only.

| Entry | Pages |
|---|---|
| Home, Drive, Career | One page each |
| Depot | Depot, Companies |
| Multiplayer | Multiplayer, Friends (not in App Store builds) |
| Running games | Only while a game runs, and for half an hour after it |
| Content | Mods, Plugins, Add-ons, Timetable |
| Settings | Settings, Controls, Setup |
| Help | Tutorials, Troubleshooting |

**Home** is the first page: the chosen map's picture (a community photo when it has none) with the duty as it stands, **Drive**, **Continue** and **Start the duty**, then what is installed, the other pages, what is new (not in App Store builds) and the graphics preset. The photo changes every 20 seconds, behind the other pages, and stays as it is while a game runs.

In a large window, **Drive** is the desktop launcher's *Big Map*: the map fills the page, and the duty, the day, the roadbook, the bus and **Start the duty** stand on it. When the page is under 1000 points wide or 640 high, Drive has the **Map**, **Bus**, **Duty**, **Time and weather** and **On the road** cards beside the summary (destination sign, **Start the duty**) and **Continue**. The map and bus pickers open as sheets.

The light theme, the other launcher layouts and the launcher size are only in the desktop launcher.

**Phone (narrower than 700 points or lower than 500).** A rail of icons: Drive, Multiplayer, Profile, Mods, Settings and More (every other page, in the same groups). Drive shows the bus with its destination sign and **Start** over it. The duty is a set of grouped rows; each opens a full-screen sheet:

- maps, buses and paints
- lines, tours, trips and start places, beside the route map
- time and date, set by steps
- weather

**With a gamepad (iPhone and iPad).** The launcher works without touching the screen:

| Button | What it does |
|---|---|
| D-pad, left stick | move a white ring from control to control; left and right change a slider |
| A | press the control with the ring |
| B | go back: close a sheet, leave a page of More |
| LB / RB | previous / next page |
| Menu / Options | start the drive |

Touching the screen puts the ring away; the next press on the gamepad brings it back. Typing a text, moving on the maps, opening a mod's list of files and the system's own windows (Files, for example) still take a finger or a keyboard.

**Settings** has the tabs, the order, the search and the favourites of the desktop launcher: both read the same list. **Controls** has the touch controls (iPhone and iPad), the key bindings, and the game controllers: setting up a wheel step by step, axes, buttons, force feedback and profiles for each bus.

**Only on some systems:**

- **Plugins → Browse** (the catalog) is not in the App Store builds: Apple does not allow an app to download code. Plugins put into the `Plugins` folder work.
- **Settings → AI Lists**, the **Model test** and the disk cache under **Troubleshooting** are on the Mac only, as on Android.

## Playing

- **iPhone and iPad:** the launcher and the game share one app. Press **Start** and the game opens in front of the launcher. **Quit** in the game menu returns to the launcher. Hold the device in landscape. The touch controls are the same as on Android: see [Touch controls](ANDROID.md#touch-controls).
- **Mac:** the app is the launcher. Every drive runs as a separate game program, as on Windows and Linux. Keyboard, mouse and game controllers work as described in [Driving](DRIVING.md).

On Apple silicon Macs, the Graphics settings offer Apple MetalFX upscaling and MetalFX frame generation. See [Graphics](GRAPHICS.md).

## Game Center

On an iPhone or iPad signed in to Game Center, **Profile → Game Center** shows:

- twelve achievements: kilometres, stops, tickets, hours and levels, a run on time and a smooth run;
- three leaderboards: the most stops on time in one run, the kilometres of the week, and the experience;
- from iOS 26, a challenge to your friends: the most stops on time in one run.

They are brought up to date when the launcher opens and after every drive, and count every run kept on the device, by any of its drivers.

## Updates

- **iPhone and iPad:** updates come through the store. The app never looks for updates itself.
- **Mac App Store build:** the same; the store updates it.
- **Mac, downloaded from the releases:** **Settings → General → Updates** sets the update check and the channel (Stable or Beta), looks for a new version and shows what is new in every release.

## Known gaps

- **Mac, downloaded build:** the launcher opens the release's page on GitHub instead of installing the update itself.

## For developers

### How it is put together

- **The game** is the same Rust library as on every system (`crates/omsi-app`, `openomsi_game`). It is built as a static library for `aarch64-apple-ios`, `aarch64-apple-ios-sim` and the Mac (`scripts/build-apple.sh rust …`), and linked into a Swift app (`apple/`).
- **iPhone and iPad** (`crates/omsi-app/src/ios.rs`): as on Android, the launcher and the game share one process.
  - `main.swift` calls `openomsi_ios_main`, which runs winit's event loop (UIKit's `UIApplicationMain`).
  - The app keeps UIKit's scene life cycle. Its scene delegate (`apple/iOS/SceneDelegate.swift`) shows the launcher in the scene's window.
  - For a drive, the game's window is put on the same scene in front of it (`apple.rs` ↔ `apple/iOS/GameHost.swift`). When the session ends, that window goes and the launcher is back.
- **Mac:** the app is the launcher (`apple/macOS/OpenOMSIApp.swift`). The game program `openomsi` lies beside it in `Contents/MacOS` and runs every drive as its own process. The app's own program is `openOMSI-Mac`, because a Mac's disk does not tell `openOMSI` from `openomsi`.
- **The launcher** (`apple/Shared`) is SwiftUI in the look and structure of the desktop launcher (`launcher/ui`):
  - the V2 colours of `theme-v2.css`: deep graphite with hairline edges, the wordmark's orange as the accent;
  - Inter for all text (`apple/Resources/Fonts`, with its licence);
  - radius 12 for cards and 8 for controls;
  - Liquid Glass only where the system draws it (the tab bar).
- The Swift launcher is only a view. What it knows and does is the game launcher's own `launcher::state::State`, read and changed through `apple_bridge.rs` (`openomsi_bridge(cmd, json)`). Its `api` command answers every command of the desktop launcher's page (`omsi-launcher-api`), as Android's web view gets them.
- The bus preview is drawn by the game's renderer (the launcher's showroom, off screen). The Drive page's map uses the same data as the game's city map (`mapview::overview`).
- The phone layout follows the phone launcher of the other systems (`launcher/ui/js/mobile`).
- Its texts are translated through the string catalog `apple/Resources/Localizable.xcstrings`.
- The key bindings page (`apple/Shared/Pages/KeysPage.swift`) edits the same `keyboard.cfg` as the other launchers.
- The settings, the names of the actions and the changes to a controller come from the web launcher's own files (`settings-*.js`, `action-names.js`, `controller-model.js`, `wheel-to-test.js` in `launcher/ui/js/pages`), and so does the place of every line on a map (`tour-lists.js`, `network.js`). `SharedScript.swift` runs them in JavaScriptCore. A setting added to `settings-schema.js` shows on Apple's systems by itself; its text needs `python3 apple/Tools/gen-strings.py`. The levels of the short Graphics page come from `graphics_levels.rs`, as in the web launcher. These files must stay free of browser code (`launcher/tests/settings-native.test.mjs` checks it).

- **Game Center:** `crates/omsi-launcher-core/src/achievements.rs` works out the achievements and the scores from the session files; `apple/iOS/GameCenter.swift` sends them to Game Center. What is entered in App Store Connect is in `apple/GameCenter/` (`achievements.json`, `leaderboards.json`), and `python3 apple/Tools/achievement-art.py <folder>` draws their pictures. An achievement added in the code has to be entered in App Store Connect too.

### Building

Needs Xcode 26 (with the iOS platform), Rust and XcodeGen (`brew install xcodegen`).

```bash
scripts/build-apple.sh sim                 # iOS Simulator: build, install, start
scripts/build-apple.sh mac                 # dist/apple/openOMSI.app
scripts/build-apple.sh project             # apple/openOMSI.xcodeproj to work in Xcode
OPENOMSI_TEAM_ID=XXXXXXXXXX scripts/build-apple.sh ipa        # App Store .ipa
OPENOMSI_TEAM_ID=XXXXXXXXXX scripts/build-apple.sh mac-store  # Mac App Store
scripts/build-apple.sh shots <dir> 1440x880 drive settings    # the launcher's pages as PNG
```

The Xcode project builds the Rust library itself before the Swift sources, through a build phase that calls `scripts/build-apple.sh rust-for-xcode`.

### Releasing (one-time setup)

1. **Apple Developer:** create the App ID `io.github.turbo-devv.openomsi` (one for iPhone, iPad and Mac). Give it the capabilities *Increased Memory Limit*, *Extended Virtual Addressing* and *Game Center*. For LAN sessions found by broadcast, also *Multicast Networking* (Apple grants it on request).
2. **App Store Connect:** create the app record (iOS and macOS), and an API key for the CI (**Users and Access → Integrations**, role App Manager).
3. **GitHub:** add the secrets `APPLE_TEAM_ID`, `ASC_KEY_ID`, `ASC_ISSUER_ID` and `ASC_KEY_P8_BASE64`. They live in the environment `app-store`. Its reviewer is asked for the builds, after a first approval in `app-store-approval`.
4. Run the *Apple* workflow (`.github/workflows/apple.yml`, started by hand). `platform` chooses `ios` (the .ipa, the default), `mac` (the Mac App Store package) or `all`, each platform in its own job. `upload` sends the result to App Store Connect. `notarized` also builds the notarised Mac app, kept as a file of the run. Promoting a beta starts it with `all`. When GitHub has no free Mac, `.github/workflows/apple_retry.yml` starts the refused jobs again; they ask for their approval again.

App Store builds never install updates or look for them on GitHub (`updater::STORE_BUILD`); iOS builds always count as store builds. A copy installed from the App Store asks Apple's public lookup at its start whether the store has a newer version, and then offers to open its page (`AppStoreUpdate.swift`); Apple can keep the old answer for up to a day. TestFlight and sideloaded copies do not ask. The Mac App Store game program uses `openomsi-game-AppStore.entitlements`. It inherits the launcher's sandbox, and with it the access to the OMSI 2 folder, the network and the microphone. macOS kills it at its start if that file holds any other sandbox right.
