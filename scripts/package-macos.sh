#!/usr/bin/env bash
# Builds Cherry Git.app and a signed disk image (DMG) for macOS.
#
# Usage: scripts/package-macos.sh
#
# Environment (all optional):
#   CODESIGN_IDENTITY  Signing identity. Default: the first "Developer ID
#                      Application" identity in the keychain, or "-" (ad-hoc)
#                      when there is none.
#   NOTARY_PROFILE     notarytool keychain profile. When set, the DMG is
#                      notarized and stapled so other Macs open it without a
#                      Gatekeeper warning. Create one with:
#                        xcrun notarytool store-credentials <profile> \
#                          --apple-id <id> --team-id <team> --password <app-specific>
#   BUNDLE_ID          CFBundleIdentifier. Default: com.cherrygit.app
#   MIN_MACOS          LSMinimumSystemVersion. Default: 11.0
#
# Output: target/dist/Cherry Git-<version>-<arch>.dmg, plus the in-app update
# archive target/dist/cherry-git-<version>-macos-<arch>.zip and its checksum
# line (<zip>.sha256) for the release's SHA256SUMS file (see
# docs/decisions/0030-auto-updates.md). <arch> is aarch64 or x86_64 there.
set -euo pipefail

APP_NAME="Cherry Git"
EXECUTABLE="cherry-git"
BUNDLE_ID="${BUNDLE_ID:-com.cherrygit.app}"
MIN_MACOS="${MIN_MACOS:-11.0}"

if [[ "$(uname -s)" != "Darwin" ]]; then
    echo "error: macOS packaging must run on macOS" >&2
    exit 1
fi

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

VERSION="$(cargo metadata --no-deps --format-version 1 \
    | /usr/bin/python3 -c 'import json,sys; print(next(p["version"] for p in json.load(sys.stdin)["packages"] if p["name"]=="cherry-git"))')"
ARCH="$(uname -m)"
DIST="$ROOT/target/dist"
STAGE="$DIST/stage"
APP="$STAGE/$APP_NAME.app"
DMG="$DIST/$APP_NAME-$VERSION-$ARCH.dmg"
# Release archives name Apple silicon "aarch64" (Rust's name), not "arm64".
UPDATE_ARCH="$ARCH"
if [[ "$ARCH" == "arm64" ]]; then
    UPDATE_ARCH="aarch64"
fi
UPDATE_ZIP="$DIST/cherry-git-$VERSION-macos-$UPDATE_ARCH.zip"

if [[ -z "${CODESIGN_IDENTITY:-}" ]]; then
    CODESIGN_IDENTITY="$(security find-identity -v -p codesigning \
        | sed -n 's/.*"\(Developer ID Application:[^"]*\)".*/\1/p' | head -n 1)"
    CODESIGN_IDENTITY="${CODESIGN_IDENTITY:--}"
fi

echo "==> Building release binary ($VERSION, $ARCH)"
MACOSX_DEPLOYMENT_TARGET="$MIN_MACOS" cargo build --release --locked -p cherry-git

echo "==> Assembling $APP_NAME.app"
rm -rf "$STAGE" "$DMG"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "target/release/$EXECUTABLE" "$APP/Contents/MacOS/$EXECUTABLE"

ICONSET="$DIST/AppIcon.iconset"
rm -rf "$ICONSET"
mkdir -p "$ICONSET"
SOURCE_ICON="assets/icons/app-icon-1024.png"
for size in 16 32 128 256 512; do
    sips -z "$size" "$size" "$SOURCE_ICON" --out "$ICONSET/icon_${size}x${size}.png" >/dev/null
    double=$((size * 2))
    sips -z "$double" "$double" "$SOURCE_ICON" --out "$ICONSET/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/AppIcon.icns"
rm -rf "$ICONSET"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>$APP_NAME</string>
    <key>CFBundleDisplayName</key>
    <string>$APP_NAME</string>
    <key>CFBundleExecutable</key>
    <string>$EXECUTABLE</string>
    <key>CFBundleIdentifier</key>
    <string>$BUNDLE_ID</string>
    <key>CFBundleIconFile</key>
    <string>AppIcon</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>$VERSION</string>
    <key>CFBundleVersion</key>
    <string>$VERSION</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>LSMinimumSystemVersion</key>
    <string>$MIN_MACOS</string>
    <key>LSApplicationCategoryType</key>
    <string>public.app-category.developer-tools</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSSupportsAutomaticGraphicsSwitching</key>
    <true/>
</dict>
</plist>
PLIST

echo "==> Signing with: $CODESIGN_IDENTITY"
SIGN_ARGS=(--force --sign "$CODESIGN_IDENTITY")
if [[ "$CODESIGN_IDENTITY" != "-" ]]; then
    # Hardened runtime and a secure timestamp are required for notarization.
    SIGN_ARGS+=(--options runtime --timestamp)
fi
codesign "${SIGN_ARGS[@]}" "$APP"
codesign --verify --strict --verbose=2 "$APP"

echo "==> Creating DMG"
ln -s /Applications "$STAGE/Applications"
hdiutil create -volname "$APP_NAME" -srcfolder "$STAGE" -ov -format UDZO "$DMG" >/dev/null
if [[ "$CODESIGN_IDENTITY" != "-" ]]; then
    codesign --force --sign "$CODESIGN_IDENTITY" --timestamp "$DMG"
fi

if [[ -n "${NOTARY_PROFILE:-}" ]]; then
    if [[ "$CODESIGN_IDENTITY" == "-" ]]; then
        echo "error: notarization needs a Developer ID identity, not ad-hoc signing" >&2
        exit 1
    fi
    echo "==> Notarizing (this can take a few minutes)"
    xcrun notarytool submit "$DMG" --keychain-profile "$NOTARY_PROFILE" --wait
    xcrun stapler staple "$DMG"
    spctl --assess --type open --context context:primary-signature --verbose "$DMG"
    # The DMG's notarization covers the app inside; staple it too, so the
    # update archive opens offline without a Gatekeeper check.
    xcrun stapler staple "$APP"
else
    echo "note: NOTARY_PROFILE not set; the DMG is signed but not notarized."
    echo "      Other Macs show a Gatekeeper warning on first launch."
fi

echo "==> Creating update archive"
rm -f "$UPDATE_ZIP"
# ditto keeps permissions, links, and the code signature.
ditto -c -k --keepParent "$APP" "$UPDATE_ZIP"
(cd "$DIST" && shasum -a 256 "$(basename "$UPDATE_ZIP")" > "$(basename "$UPDATE_ZIP").sha256")

rm -rf "$STAGE"
echo "==> Done: $DMG"
echo "    Update archive: $UPDATE_ZIP (checksum line in $UPDATE_ZIP.sha256)"
