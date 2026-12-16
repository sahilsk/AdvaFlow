#!/usr/bin/env bash
# Builds Adva-Flow in release mode, wraps it in Adva-Flow.app and makes a DMG.
# Usage: scripts/make-dmg.sh            -> dist/Adva-Flow-<version>.dmg
# Signing: set CODESIGN_IDENTITY to a "Developer ID Application: ..." identity to
# sign for distribution; without it the app is ad-hoc signed (fine on your own Mac).
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION="${VERSION:-$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -1)}"
IDENTITY="${CODESIGN_IDENTITY:--}"
DIST="dist"
APP="$DIST/Adva-Flow.app"
DMG="$DIST/Adva-Flow-$VERSION.dmg"

echo "==> Building Adva-Flow $VERSION"
cargo build --release

echo "==> Making $APP"
rm -rf "$APP" "$DMG"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/adva-flow "$APP/Contents/MacOS/adva-flow"
sed "s/__VERSION__/$VERSION/g" packaging/Info.plist > "$APP/Contents/Info.plist"
printf 'APPL????' > "$APP/Contents/PkgInfo"

echo "==> Signing ($IDENTITY)"
SIGN_ARGS=(--force --sign "$IDENTITY")
if [ "$IDENTITY" != "-" ]; then
  SIGN_ARGS+=(--options runtime --timestamp)
fi
codesign "${SIGN_ARGS[@]}" "$APP"
codesign --verify --verbose=2 "$APP"

echo "==> Making $DMG"
STAGE="$(mktemp -d)"
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
hdiutil create -volname "Adva-Flow" -srcfolder "$STAGE" -ov -format UDZO "$DMG" >/dev/null
rm -rf "$STAGE"
echo "==> Done: $DMG"
