#!/usr/bin/env bash
# Build Bromos.app, a macOS app bundle with the Bromos icon, so Finder,
# Launchpad, the Dock and Desktop aliases show it.
#
#   tools/bundle-macos.sh              crug skin  -> target/bundle/Bromos.app
#   tools/bundle-macos.sh --shrug      multicolour (shrug) skin instead
#   tools/bundle-macos.sh --install    also copy it to ~/Applications
#
# The icon comes from docs/logo/bromos-icon.svg (rendered with Quick Look,
# packed with iconutil: both ship with macOS).
set -euo pipefail
cd "$(dirname "$0")/.."
[ "$(uname -s)" = Darwin ] || { echo "macOS only" >&2; exit 1; }

BIN=bromos PKG=bromos INSTALL=0
for a in "$@"; do
  case "$a" in
    --shrug) BIN=bromos-shrug PKG=bromos-shrug ;;
    --install) INSTALL=1 ;;
    *) echo "unknown option: $a" >&2; exit 2 ;;
  esac
done

cargo build --release -p "$PKG"
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)

APP=target/bundle/Bromos.app
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "target/release/$BIN" "$APP/Contents/MacOS/Bromos"

# icon: SVG -> 1024px PNG -> every iconset size -> .icns
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
qlmanage -t -s 1024 -o "$TMP" docs/logo/bromos-icon.svg >/dev/null 2>&1
SRC="$TMP/bromos-icon.svg.png"
[ -f "$SRC" ] || { echo "could not render the icon" >&2; exit 1; }
SET="$TMP/Bromos.iconset"
mkdir "$SET"
for s in 16 32 128 256 512; do
  sips -z $s $s "$SRC" --out "$SET/icon_${s}x${s}.png" >/dev/null
  d=$((s * 2))
  sips -z $d $d "$SRC" --out "$SET/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$SET" -o "$APP/Contents/Resources/Bromos.icns"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleDevelopmentRegion</key><string>English</string>
  <key>CFBundleExecutable</key><string>Bromos</string>
  <key>CFBundleIconFile</key><string>Bromos</string>
  <key>CFBundleIdentifier</key><string>audio.bromos.lab</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleName</key><string>Bromos</string>
  <key>CFBundleDisplayName</key><string>Bromos</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
printf 'APPL????' > "$APP/Contents/PkgInfo"
# ad-hoc signature so a local build opens
codesign --force --sign - "$APP" >/dev/null 2>&1 || true
echo "built $APP ($BIN)"

if [ "$INSTALL" = 1 ]; then
  mkdir -p "$HOME/Applications"
  rm -rf "$HOME/Applications/Bromos.app"
  cp -R "$APP" "$HOME/Applications/"
  echo "installed ~/Applications/Bromos.app"
fi
