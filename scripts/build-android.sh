#!/bin/sh
# Build openOMSI for Android (arm64) as dist/android/openOMSI-<version>.apk: the game and
# its launcher in one app (NativeActivity + libopenomsi_game.so, see
# crates/omsi-app/src/android.rs). Needs Rust with the aarch64-linux-android target
# (rustup target add aarch64-linux-android), the Android SDK (platform 34+, build-tools,
# the NDK) and a JDK 17; see android/env.sh for where they are looked for.
#
#   scripts/build-android.sh            build the APK
#   scripts/build-android.sh install    ... and install it on the phone attached by USB (adb)
#   scripts/build-android.sh play       dist/android/openOMSI-<version>.aab for Google Play: no
#                                       updates of its own, no access to all files. Needs
#                                       BUNDLETOOL (bundletool's .jar) and the Android 16 platform
#   OPENOMSI_STORE=1 [OPENOMSI_PR=<n>] scripts/build-android.sh
#                                       an APK with the Play build's content folder, to test it
set -eu
cd "$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
export PATH="$HOME/.cargo/bin:$PATH"
. android/env.sh
[ -x "$CC_aarch64_linux_android" ] || { echo "The Android NDK was not found (set ANDROID_NDK_HOME)." >&2; exit 1; }
[ -f "$ANDROID_JAR" ] || { echo "No Android platform in $ANDROID_HOME/platforms (sdkmanager \"platforms;android-35\")." >&2; exit 1; }
[ -x "$BUILD_TOOLS/aapt" ] || { echo "No build-tools in $ANDROID_HOME (sdkmanager \"build-tools;35.0.0\")." >&2; exit 1; }
version="${OPENOMSI_VERSION:-$(sh scripts/version.sh 2>/dev/null || echo 0.0.0)}"
export OPENOMSI_VERSION="$version"
# the version code: the commit count (each release one higher)
code=$(git rev-list --count HEAD 2>/dev/null || echo 1)
play=
if [ "${1:-}" = play ]; then
    play=1
    export OPENOMSI_STORE=1
    [ -f "${BUNDLETOOL:-}" ] || { echo "Set BUNDLETOOL to bundletool's .jar (https://github.com/google/bundletool/releases)." >&2; exit 1; }
fi
# a pull request's test build (OPENOMSI_PR=<number>) is an app of its own, "openOMSI PR #N":
# it installs beside the release without replacing it or being refused for its signing key,
# and shares the openOMSI folder (settings, content) with it
package=org.openomsi.game
label=openOMSI
if [ -n "${OPENOMSI_PR:-}" ]; then package=org.openomsi.game.pr; label="openOMSI PR #$OPENOMSI_PR"; fi
target=aarch64-linux-android
build=android/build
rm -rf "$build"
mkdir -p "$build/classes" "$build/apk/lib/arm64-v8a" dist/android

# --- the native code
cargo rustc --locked --profile android --target "$target" -p omsi-app --lib --crate-type cdylib
so="target/$target/android/libopenomsi_game.so"
cp "$so" "$build/apk/lib/arm64-v8a/"
# every symbol the library needs must be in the system's libraries (Android loads it with
# BIND_NOW: one missing symbol and the app closes before its window opens)
sysroot="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/$HOST_TAG/sysroot/usr/lib/aarch64-linux-android/$ANDROID_API"
"$NDK_BIN/llvm-nm" -D "$so" | awk '$1 == "U" {print $2}' | sed 's/@.*//' | sort -u > "$build/needed.txt"
for l in libc libm libdl liblog libandroid libOpenSLES libaaudio libvulkan; do
    [ -f "$sysroot/$l.so" ] && "$NDK_BIN/llvm-nm" -D --defined-only "$sysroot/$l.so" | awk '{print $3}'
done | sed 's/@.*//' | sort -u > "$build/provided.txt"
missing=$(comm -23 "$build/needed.txt" "$build/provided.txt")
if [ -n "$missing" ]; then
    echo "libopenomsi_game.so needs symbols no system library of API $ANDROID_API has:" >&2
    echo "$missing" >&2
    exit 1
fi
# (a C++ dependency linked against the shared C++ library needs it beside it)
if "$NDK_BIN/llvm-readelf" -d "$so" | grep -q 'libc++_shared.so'; then
    cp "$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/$HOST_TAG/sysroot/usr/lib/aarch64-linux-android/libc++_shared.so" "$build/apk/lib/arm64-v8a/"
fi

# --- Google's in-app update library, in the Play build only: it tells when Play has a newer version
play_jars=
play_classpath=
if [ -n "$play" ]; then
    mkdir -p "$build/play"
    while read -r sum aar; do
        name=$(basename "$aar" .aar)
        curl -fsSL --retry 3 -o "$build/play/$name.aar" "https://dl.google.com/dl/android/maven2/com/google/android/$aar"
        echo "$sum  $build/play/$name.aar" | shasum -a 256 -c - >/dev/null
        unzip -p "$build/play/$name.aar" classes.jar > "$build/play/$name.jar"
        play_jars="$play_jars $build/play/$name.jar"
        play_classpath="$play_classpath:$build/play/$name.jar"
    done <<EOF
1565e9ef014f7cb7193f0462e4d817480aff4b333fc7f7e0052bb932cc28820d play/app-update/2.1.0/app-update-2.1.0.aar
4303255f152c59b954919bb471d14ee5fed2df783565dea8528b08083ba7342b play/core-common/2.0.3/core-common-2.0.3.aar
03465cf53680da23d3d4a3995c0329b7f73b211d38791ecb36e591febb896664 gms/play-services-tasks/18.0.2/play-services-tasks-18.0.2.aar
03ba15f386cf260bde72fc4010fb89a820c47d51ce63bc09297eabe6cce09bdd gms/play-services-basement/18.1.0/play-services-basement-18.1.0.aar
EOF
fi

# --- the activity (Java)
"$JAVA_HOME/bin/javac" -source 8 -target 8 -nowarn -Xlint:-options -encoding UTF-8 \
    -classpath "$ANDROID_JAR$play_classpath" -d "$build/classes" android/java/org/openomsi/game/*.java ${play:+android/play/org/openomsi/game/PlayUpdate.java}
"$BUILD_TOOLS/d8" --release --min-api 26 --lib "$ANDROID_JAR" --output "$build/apk" \
    $(find "$build/classes" -name '*.class') $play_jars

# --- the launcher page (the desktop launcher's, shown in a web view over the window)
mkdir -p "$build/assets/launcher"
cp -R launcher/ui "$build/assets/launcher/ui"
python3 scripts/stage-notices.py "$build/assets/notices"
[ -z "$play" ] || unzip -p "$build/play/app-update-2.1.0.aar" LICENSE > "$build/assets/notices/PLAY-CORE-LICENSE"

# --- the package
sed -e "s/@VERSION_CODE@/$code/" -e "s/@VERSION_NAME@/$version/" -e "s/android:label=\"openOMSI\"/android:label=\"$label\"/"     android/AndroidManifest.xml > "$build/AndroidManifest.xml"
key=android/debug.keystore
# (the CI signs with the same key every time when it is given as a secret: an update then
# installs over the last release)
if [ ! -f "$key" ] && [ -n "${ANDROID_KEYSTORE_B64:-}" ]; then
    printf '%s' "$ANDROID_KEYSTORE_B64" | base64 -d > "$key"
fi
if [ ! -f "$key" ]; then
    "$JAVA_HOME/bin/keytool" -genkeypair -keystore "$key" -storepass android -keypass android \
        -alias openomsi -keyalg RSA -keysize 2048 -validity 10000 \
        -dname "CN=openOMSI, O=openOMSI, C=DE" >/dev/null 2>&1
fi
if [ -n "$play" ]; then
    # (the Back key still comes as a key with target 36 only when the new callback is refused)
    sed -e '/permission\.\(REQUEST_INSTALL_PACKAGES\|POST_NOTIFICATIONS\|READ_EXTERNAL_STORAGE\|WRITE_EXTERNAL_STORAGE\|MANAGE_EXTERNAL_STORAGE\)"/d' \
        -e 's/android:targetSdkVersion="[0-9]*"/android:targetSdkVersion="36"/' \
        -e 's/android:allowBackup="false"/& android:enableOnBackInvokedCallback="false"/' \
        "$build/AndroidManifest.xml" > "$build/PlayManifest.xml"
    "$BUILD_TOOLS/aapt2" compile --dir android/res -o "$build/res.zip"
    "$BUILD_TOOLS/aapt2" link --proto-format --auto-add-overlay --manifest "$build/PlayManifest.xml" -I "$ANDROID_JAR" \
        -A "$build/assets" -o "$build/base.apk" "$build/res.zip"
    base="$build/base"
    mkdir -p "$base/manifest" "$base/dex"
    ( cd "$base" && "$JAVA_HOME/bin/jar" xf ../base.apk )
    mv "$base/AndroidManifest.xml" "$base/manifest/"
    cp "$build/apk/classes.dex" "$base/dex/"
    cp -R "$build/apk/lib" "$base/lib"
    "$JAVA_HOME/bin/jar" cMf "$build/base.zip" -C "$base" .
    aab="dist/android/openOMSI-$version.aab"
    rm -f "$aab"
    "$JAVA_HOME/bin/java" -jar "$BUNDLETOOL" build-bundle --modules="$build/base.zip" --output="$aab"
    "$JAVA_HOME/bin/jarsigner" -keystore "$key" -storepass android -keypass android "$aab" openomsi >/dev/null
    printf '\nopenOMSI %s for Google Play: %s (%s)\n' "$version" "$PWD/$aab" "$(du -h "$aab" | cut -f1)"
    exit 0
fi
"$BUILD_TOOLS/aapt" package -f --rename-manifest-package "$package" -M "$build/AndroidManifest.xml" -S android/res -A "$build/assets" -I "$ANDROID_JAR" -F "$build/unsigned.apk"
( cd "$build/apk" && "$BUILD_TOOLS/aapt" add ../unsigned.apk classes.dex lib/arm64-v8a/* >/dev/null )
"$BUILD_TOOLS/zipalign" -f -p 4 "$build/unsigned.apk" "$build/aligned.apk"
apk="dist/android/openOMSI-$version.apk"
"$BUILD_TOOLS/apksigner" sign --ks "$key" --ks-pass pass:android --key-pass pass:android \
    --ks-key-alias openomsi --out "$apk" "$build/aligned.apk"
rm -f "$apk.idsig"
printf '\nopenOMSI %s for Android: %s (%s)\n' "$version" "$PWD/$apk" "$(du -h "$apk" | cut -f1)"
if [ "${1:-}" = install ]; then
    "$ANDROID_HOME/platform-tools/adb" install -r "$apk"
fi
