#!/bin/bash
# Sign the regular Release archives, including those reused from a main build.
# Run only on the approved Mac runner. Never run the downloaded app.
set -euo pipefail
umask 077
case "$ARCH" in arm64|x64) ;; *) exit 2 ;; esac
[[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+(\.[0-9]+)?$ ]] || exit 2
base="openOMSI-$VERSION-macos-$ARCH"
input="$PWD/in/$base.zip"
out="$PWD/signed"
[ -f "$input" ] || { echo "Missing $base.zip" >&2; exit 1; }
mkdir -p "$out"
tmp=$(mktemp -d "$RUNNER_TEMP/openomsi-sign.XXXXXXXX")
kc="$tmp/release.keychain-db"
trap 'security delete-keychain "$kc" >/dev/null 2>&1 || true; rm -rf "$tmp"' EXIT

# Keep the signing identity on this runner and out of both archives.
printf '%s' "$DEVELOPER_ID_P12" | base64 -D > "$tmp/cert.p12"
printf '%s' "$ASC_KEY" | base64 -D > "$tmp/AuthKey.p8"
unset DEVELOPER_ID_P12 ASC_KEY
password=$(openssl rand -hex 32)
security create-keychain -p "$password" "$kc"
security set-keychain-settings -lut 3600 "$kc"
security unlock-keychain -p "$password" "$kc"
security import "$tmp/cert.p12" -k "$kc" -P "$MAC_P12_PASSWORD" -T /usr/bin/codesign
unset MAC_P12_PASSWORD
rm "$tmp/cert.p12"
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$password" "$kc" >/dev/null
identity=$(security find-identity -v -p codesigning "$kc" | awk '/"Developer ID Application: / {print $2}')
[[ "$identity" =~ ^[A-Fa-f0-9]{40}$ ]] || { echo "Expected one Developer ID Application identity" >&2; exit 1; }

ditto -x -k "$input" "$tmp/stage"
app="$tmp/stage/openOMSI.app"
bin="$app/Contents/MacOS"
ent=apple/macOS/openOMSI.entitlements
sign() {
    codesign --keychain "$kc" --force --timestamp --sign "$identity" "$@"
}
notarize() {
    xcrun notarytool submit "$1" --key "$tmp/AuthKey.p8" --key-id "$ASC_KEY_ID" \
        --issuer "$ASC_ISSUER_ID" --wait --timeout 30m --output-format json > "$tmp/status.json"
    [ "$(plutil -extract status raw "$tmp/status.json")" = Accepted ] || {
        echo "Notarization failed for $(basename "$1")" >&2
        exit 1
    }
    xcrun stapler staple "$2"
    xcrun stapler validate "$2"
}
sign --options runtime "$bin/libsteam_api.dylib"
bundle_id=io.github.turbo-devv.openomsi
# (a reused build from before openomsi-launcher was dropped still holds it)
for helper in openomsi-launcher openomsi-launcher-app; do
    [ "$helper" = openomsi-launcher ] && [ ! -e "$bin/$helper" ] && continue
    sign --options runtime --identifier "$bundle_id.$helper" --entitlements "$ent" "$bin/$helper"
done
sign --options runtime --identifier "$bundle_id" --entitlements "$ent" "$bin/openomsi"
sign --options runtime --entitlements "$ent" "$app"
codesign --verify --deep --strict "$app"
ditto -c -k --keepParent "$app" "$tmp/notary.zip"
notarize "$tmp/notary.zip" "$app"
spctl --assess --type execute "$app"
(cd "$tmp/stage" && ditto -c -k --sequesterRsrc . "$out/$base.zip")
sh scripts/macos/make-dmg.sh "$app" "$out/$base.dmg"
sign "$out/$base.dmg"
notarize "$out/$base.dmg" "$out/$base.dmg"
