#!/bin/sh
# openOMSI for iPhone, iPad and Mac: the game library (Rust) and the Swift app around it
# (apple/, an Xcode project made by XcodeGen from apple/project.yml). Needs Xcode, Rust
# (https://rustup.rs) and XcodeGen (brew install xcodegen).
#
#   scripts/build-apple.sh project                 the Xcode project (apple/openOMSI.xcodeproj)
#   scripts/build-apple.sh rust ios|ios-sim|macos  the game library (and on a Mac the game program)
#   scripts/build-apple.sh sim [device]            build for the iOS Simulator, install, start
#   scripts/build-apple.sh mac                     dist/apple/openOMSI.app (signed when a team is set)
#   scripts/build-apple.sh ipa                     dist/apple/openOMSI.ipa (an App Store build)
#   scripts/build-apple.sh mac-store               dist/apple/store/openOMSI.pkg (the Mac App Store, Apple silicon)
#   scripts/build-apple.sh shots <out> WxH [pages] the Swift launcher's pages as PNG files
#
# Signing: OPENOMSI_TEAM_ID (the Apple Developer team), and for the App Store / notarising
# an App Store Connect API key: OPENOMSI_ASC_KEY_ID, OPENOMSI_ASC_ISSUER, OPENOMSI_ASC_KEY
# (the .p8 file). Without a team the apps are built unsigned (the Simulator needs none).
# OPENOMSI_RUST_TARGET is cargo's target folder (default: target); OPENOMSI_MAC_ARCHS the
# Mac's architectures ("arm64 x86_64" for a release; the Mac's own by default).
set -eu
root="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:$PATH"
target_dir="${OPENOMSI_RUST_TARGET:-${CARGO_TARGET_DIR:-$root/target}}"
export CARGO_TARGET_DIR="$target_dir"
profile="${OPENOMSI_RUST_PROFILE:-release}"
version="${OPENOMSI_VERSION:-$(sh "$root/scripts/version.sh" 2>/dev/null || echo 0.0.0)}"
export OPENOMSI_VERSION="$version"
# the store wants numbers only (a test build's -pr<number> left out); the build number is the
# commit count, as every upload needs a higher one
marketing="${version%%-*}"
build_number="$(git -C "$root" rev-list --count HEAD 2>/dev/null || echo 1)"
team="${OPENOMSI_TEAM_ID:-}"
dist="$root/dist/apple"
apple="$root/apple"

cargo_flags() {
    [ "$profile" = release ] && echo "--release" || true
}

rust() {
    case "$1" in
    ios)
        rustup target add aarch64-apple-ios >/dev/null
        IPHONEOS_DEPLOYMENT_TARGET=18.0 cargo rustc --locked $(cargo_flags) --manifest-path "$root/crates/omsi-app/Cargo.toml" --lib --crate-type staticlib --target aarch64-apple-ios
        ;;
    ios-sim)
        rustup target add aarch64-apple-ios-sim >/dev/null
        IPHONEOS_DEPLOYMENT_TARGET=18.0 cargo rustc --locked $(cargo_flags) --manifest-path "$root/crates/omsi-app/Cargo.toml" --lib --crate-type staticlib --target aarch64-apple-ios-sim
        ;;
    macos)
        archs="${OPENOMSI_MAC_ARCHS:-$(uname -m)}"
        libs=""
        games=""
        for a in $archs; do
            case "$a" in arm64 | aarch64) t=aarch64-apple-darwin ;; *) t=x86_64-apple-darwin ;; esac
            rustup target add "$t" >/dev/null
            MACOSX_DEPLOYMENT_TARGET=15.0 cargo rustc --locked $(cargo_flags) --manifest-path "$root/crates/omsi-app/Cargo.toml" --lib --crate-type staticlib --target "$t"
            MACOSX_DEPLOYMENT_TARGET=11.0 cargo build --locked $(cargo_flags) --manifest-path "$root/Cargo.toml" -p omsi-app -p omsi-launcher-core --target "$t"
            libs="$libs $target_dir/$t/$profile/libopenomsi_game.a"
            games="$games $target_dir/$t/$profile/openomsi"
        done
        out="$target_dir/universal-apple-darwin/$profile"
        mkdir -p "$out"
        # shellcheck disable=SC2086
        lipo -create $libs -output "$out/libopenomsi_game.a"
        # shellcheck disable=SC2086
        lipo -create $games -output "$out/openomsi"
        launchers=""
        for a in $archs; do
            case "$a" in arm64 | aarch64) t=aarch64-apple-darwin ;; *) t=x86_64-apple-darwin ;; esac
            launchers="$launchers $target_dir/$t/$profile/openomsi-launcher"
        done
        # shellcheck disable=SC2086
        lipo -create $launchers -output "$out/openomsi-launcher"
        ;;
    *)
        echo "rust: ios, ios-sim or macos" >&2
        exit 2
        ;;
    esac
}

# Called by Xcode before the Swift sources are built (the project's build phase).
rust_for_xcode() {
    [ "${OPENOMSI_SKIP_RUST:-}" = 1 ] && exit 0
    case "${PLATFORM_NAME:-}" in
    iphoneos) rust ios ;;
    iphonesimulator) rust ios-sim ;;
    macosx) rust macos ;;
    *) echo "unknown platform ${PLATFORM_NAME:-}" >&2; exit 2 ;;
    esac
}

# Called by Xcode after the Mac app is linked: the game program and the Steam library go
# beside the launcher in Contents/MacOS, signed as the app is.
embed_game() {
    dir="$TARGET_BUILD_DIR/$EXECUTABLE_FOLDER_PATH"
    src="$target_dir/universal-apple-darwin/$profile"
    cp "$src/openomsi" "$dir/openomsi"
    cp "$src/openomsi-launcher" "$dir/openomsi-launcher"
    cp "$root/assets/steam_redist/libsteam_api.dylib" "$dir/"
    identity="${EXPANDED_CODE_SIGN_IDENTITY:-}"
    if [ -n "$identity" ] && [ "$identity" != "-" ]; then
        ent="$apple/macOS/openOMSI.entitlements"
        [ "${OPENOMSI_STORE:-}" = 1 ] && ent="$apple/macOS/openomsi-game-AppStore.entitlements"
        codesign --force --options runtime --timestamp --sign "$identity" "$dir/libsteam_api.dylib"
        for b in openomsi openomsi-launcher; do
            codesign --force --options runtime --timestamp --entitlements "$ent" --sign "$identity" "$dir/$b"
        done
    else
        codesign --force --sign - "$dir/libsteam_api.dylib" "$dir/openomsi" "$dir/openomsi-launcher" 2>/dev/null || true
    fi
}

project() {
    command -v xcodegen >/dev/null || { echo "Install XcodeGen: brew install xcodegen" >&2; exit 1; }
    # (project.yml takes the version and the team from the environment)
    OPENOMSI_MARKETING_VERSION="$marketing" OPENOMSI_BUILD_NUMBER="$build_number" OPENOMSI_TEAM_ID="$team" \
        xcodegen generate --quiet --spec "$apple/project.yml" --project "$apple"
}

xcb() {
    xcodebuild -project "$apple/openOMSI.xcodeproj" OPENOMSI_RUST_TARGET="$target_dir" OPENOMSI_RUST_PROFILE="$profile" "$@"
}

sim() {
    device="${1:-iPhone 17 Pro}"
    rust ios-sim
    project
    xcb -scheme openOMSI-iOS -configuration Release -sdk iphonesimulator -destination "platform=iOS Simulator,name=$device" \
        -derivedDataPath "$dist/derived" OPENOMSI_SKIP_RUST=1 CODE_SIGNING_ALLOWED=NO build
    app="$dist/derived/Build/Products/Release-iphonesimulator/openOMSI.app"
    xcrun simctl boot "$device" 2>/dev/null || true
    xcrun simctl install "$device" "$app"
    xcrun simctl launch "$device" org.openomsi.openomsi
}

mac() {
    rust macos
    project
    mkdir -p "$dist"
    if [ -n "$team" ]; then
        archive "${OPENOMSI_MAC_STORE_PROFILE:+Developer ID Application}" "" \
            -scheme openOMSI-macOS -configuration Release -archivePath "$dist/openOMSI-macOS.xcarchive" OPENOMSI_SKIP_RUST=1
        cat > "$dist/export-mac.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>method</key><string>developer-id</string>
<key>teamID</key><string>$team</string>
$(mac_export_signing developer-id)
</dict></plist>
EOF
        xcb -exportArchive -archivePath "$dist/openOMSI-macOS.xcarchive" -exportPath "$dist" -exportOptionsPlist "$dist/export-mac.plist" $(asc_auth)
        if [ -n "${OPENOMSI_ASC_KEY_ID:-}" ]; then
            ditto -c -k --keepParent "$dist/openOMSI.app" "$dist/openOMSI-notarize.zip"
            xcrun notarytool submit "$dist/openOMSI-notarize.zip" --key "$OPENOMSI_ASC_KEY" --key-id "$OPENOMSI_ASC_KEY_ID" --issuer "$OPENOMSI_ASC_ISSUER" --wait
            xcrun stapler staple "$dist/openOMSI.app"
            rm -f "$dist/openOMSI-notarize.zip"
        fi
    else
        xcb -scheme openOMSI-macOS -configuration Release -derivedDataPath "$dist/derived" ARCHS="${OPENOMSI_MAC_ARCHS:-$(uname -m)}" OPENOMSI_SKIP_RUST=1 CODE_SIGN_IDENTITY=- build
        rm -rf "$dist/openOMSI.app"
        cp -R "$dist/derived/Build/Products/Release/openOMSI.app" "$dist/"
    fi
    printf '\nopenOMSI %s for Mac: %s\n' "$version" "$dist/openOMSI.app"
}

# The App Store Connect API key, for xcodebuild's automatic signing on a machine that is
# signed in to no Apple account (the CI).
asc_auth() {
    if [ -n "${OPENOMSI_ASC_KEY_ID:-}" ]; then
        echo "-allowProvisioningUpdates -authenticationKeyPath $OPENOMSI_ASC_KEY -authenticationKeyID $OPENOMSI_ASC_KEY_ID -authenticationKeyIssuerID $OPENOMSI_ASC_ISSUER"
    fi
}

# An archive signed with an installed certificate ($1) and profile ($2). Automatic signing, when
# $1 is empty, makes a new development certificate on every CI machine until the account is full.
archive() {
    identity="$1"; prov="$2"; shift 2
    if [ -n "$identity" ]; then
        xcb "$@" CODE_SIGN_STYLE=Manual CODE_SIGN_IDENTITY="$identity" PROVISIONING_PROFILE_SPECIFIER="$prov" archive
    else
        xcb "$@" $(asc_auth) archive
    fi
}

# Export signing with a distribution certificate and profile installed beforehand
# (OPENOMSI_IOS_PROFILE, the profile's name): cloud signing needs an Admin API key.
ios_export_signing() {
    if [ -n "${OPENOMSI_IOS_PROFILE:-}" ]; then
        printf '<key>signingStyle</key><string>manual</string>\n<key>signingCertificate</key><string>Apple Distribution</string>\n<key>provisioningProfiles</key><dict><key>org.openomsi.openomsi</key><string>%s</string></dict>\n' "$OPENOMSI_IOS_PROFILE"
    else
        echo '<key>signingStyle</key><string>automatic</string>'
    fi
}

# The Mac exports, the same way: the Developer ID certificate, or for the Mac App Store the
# Apple Distribution and Mac Installer certificates with OPENOMSI_MAC_STORE_PROFILE.
mac_export_signing() {
    if [ -z "${OPENOMSI_MAC_STORE_PROFILE:-}" ]; then
        echo '<key>signingStyle</key><string>automatic</string>'
    elif [ "$1" = developer-id ]; then
        printf '<key>signingStyle</key><string>manual</string>\n<key>signingCertificate</key><string>Developer ID Application</string>\n'
    else
        printf '<key>signingStyle</key><string>manual</string>\n<key>signingCertificate</key><string>Apple Distribution</string>\n<key>installerSigningCertificate</key><string>3rd Party Mac Developer Installer</string>\n<key>provisioningProfiles</key><dict><key>org.openomsi.openomsi</key><string>%s</string></dict>\n' "$OPENOMSI_MAC_STORE_PROFILE"
    fi
}

ipa() {
    [ -n "$team" ] || { echo "An App Store build needs OPENOMSI_TEAM_ID" >&2; exit 1; }
    rust ios
    project
    mkdir -p "$dist"
    archive "${OPENOMSI_IOS_PROFILE:+Apple Distribution}" "${OPENOMSI_IOS_PROFILE:-}" \
        -scheme openOMSI-iOS -configuration Release -destination "generic/platform=iOS" -archivePath "$dist/openOMSI-iOS.xcarchive" OPENOMSI_SKIP_RUST=1
    cat > "$dist/export-ios.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>method</key><string>app-store-connect</string>
<key>teamID</key><string>$team</string>
$(ios_export_signing)
<key>destination</key><string>export</string>
</dict></plist>
EOF
    xcb -exportArchive -archivePath "$dist/openOMSI-iOS.xcarchive" -exportPath "$dist" -exportOptionsPlist "$dist/export-ios.plist" $(asc_auth)
    printf '\nopenOMSI %s for iPhone and iPad: %s\n' "$version" "$dist/openOMSI.ipa"
}

mac_store() {
    [ -n "$team" ] || { echo "A Mac App Store build needs OPENOMSI_TEAM_ID" >&2; exit 1; }
    export OPENOMSI_STORE=1
    # Apple silicon only: the store no longer asks for Intel from macOS 13 on
    OPENOMSI_MAC_ARCHS=arm64
    rust macos
    project
    mkdir -p "$dist"
    archive "${OPENOMSI_MAC_STORE_PROFILE:+Apple Distribution}" "${OPENOMSI_MAC_STORE_PROFILE:-}" \
        -scheme openOMSI-macOS -configuration Release -archivePath "$dist/openOMSI-macOS-store.xcarchive" OPENOMSI_SKIP_RUST=1 OPENOMSI_STORE=1 ARCHS=arm64 \
        CODE_SIGN_ENTITLEMENTS=macOS/openOMSI-AppStore.entitlements
    cat > "$dist/export-mac-store.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>method</key><string>app-store-connect</string>
<key>teamID</key><string>$team</string>
$(mac_export_signing store)
<key>destination</key><string>export</string>
</dict></plist>
EOF
    xcb -exportArchive -archivePath "$dist/openOMSI-macOS-store.xcarchive" -exportPath "$dist/store" -exportOptionsPlist "$dist/export-mac-store.plist" $(asc_auth)
}

shots() {
    out="$1"; size="$2"; shift 2
    rust macos
    bin="$target_dir/launcher-shots"
    src="$target_dir/universal-apple-darwin/$profile"
    mkdir -p "$target_dir/launcher-shots-src"
    cp "$apple/Tools/LauncherShots.swift" "$target_dir/launcher-shots-src/main.swift"
    xcrun swiftc -O -target "$(uname -m)-apple-macos15.0" -import-objc-header "$apple/Shared/Bridge/openomsi.h" \
        "$apple"/Shared/*/*.swift "$apple/macOS/Platform.swift" "$target_dir/launcher-shots-src/main.swift" \
        -L "$src" -lopenomsi_game -L "$root/assets/steam_redist" -lsteam_api -lc++ -liconv \
        -framework Accelerate -framework AudioUnit -framework CoreAudio -framework QuartzCore -framework Metal \
        -framework ApplicationServices -framework CoreGraphics -framework CoreVideo -framework Carbon -framework AppKit \
        -framework GameController -framework IOKit -o "$bin"
    cp "$root/assets/steam_redist/libsteam_api.dylib" "$root"/launcher/ui/js/pages/{settings-*,device-match,dead-zones,action-names,controller-model,wheel-to-test,tour-lists}.js "$root"/launcher/ui/js/{network,career-text,career-model,company-model,shared-company-model}.js "$target_dir/"
    OPENOMSI_FONTS="$apple/Resources/Fonts" OMSI_BACKGROUND=1 OMSI_NO_UPDATE=1 "$bin" "$out" "$size" 12 "$@"
}

cmd="${1:-}"
[ $# -gt 0 ] && shift
case "$cmd" in
project) project ;;
rust) rust "$@" ;;
rust-for-xcode) rust_for_xcode ;;
embed-game) embed_game ;;
sim) sim "$@" ;;
mac) mac ;;
ipa) ipa ;;
mac-store) mac_store ;;
shots) shots "$@" ;;
*)
    sed -n '2,20p' "$0"
    exit 2
    ;;
esac
