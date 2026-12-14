#!/usr/bin/env bash
# Builds dist/ArchiveWiki.app (+ .dmg)
set -euo pipefail
cd "$(dirname "$0")/.."
MINIMUM_MACOS=12.0
fail() { echo "ERROR: $*" >&2; exit 1; }
for dir in build resources dist; do
  [[ ! -L "$dir" && ( ! -e "$dir" || -d "$dir" ) ]] || fail "$dir must be a real directory"
done
APP_VERSION="$(bash scripts/version.sh version)"
DMG_NAME="$(bash scripts/version.sh artifact)"
for output in "dist/$DMG_NAME" "dist/$DMG_NAME.sha256" "dist/ArchiveWiki.dmg"; do
  [[ ! -L "$output" && ( ! -e "$output" || -f "$output" ) ]] || fail "$output must be a regular file"
done
BUILD_NUMBER="$(bash scripts/version.sh build)"
SOURCE_COMMIT=unknown
SOURCE_DIRTY=true
if commit="$(git rev-parse --verify HEAD 2>/dev/null)" && [[ "$commit" =~ ^[a-f0-9]{40}$ ]]; then
  SOURCE_COMMIT="$commit"
  if status="$(git -c core.fsmonitor=false status --porcelain)" && [[ -z "$status" ]]; then
    SOURCE_DIRTY=false
  fi
fi
bash scripts/fetch-deps.sh
python3 scripts/render-user-guide.py --check
cargo build --release --locked

APP="dist/ArchiveWiki.app"
rm -rf "$APP"; mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/archivewiki "$APP/Contents/MacOS/"
cp resources/php "$APP/Contents/Resources/php"
cp -R resources/dokuwiki "$APP/Contents/Resources/dokuwiki"
cp THIRD_PARTY_NOTICES.md "$APP/Contents/Resources/"
cp docs/USER_GUIDE.html "$APP/Contents/Resources/ArchiveWiki User Guide.html"
# Curated DokuWiki plugins (copied into the wiki once on first launch)
mkdir -p "$APP/Contents/Resources/plugins"
cp -R vendor/plugins/. "$APP/Contents/Resources/plugins/"
# Small helper for the app lock (Touch ID / password prompt via LocalAuthentication)
swiftc -target "arm64-apple-macosx${MINIMUM_MACOS}" -swift-version 5 -O \
  -o "$APP/Contents/Resources/auth-helper" helper/auth.swift

# Refuse to package any arm64 executable that needs a newer macOS than Info.plist advertises.
for binary in "$APP/Contents/MacOS/archivewiki" "$APP/Contents/Resources/php" "$APP/Contents/Resources/auth-helper"; do
  minimum="$(vtool -arch arm64 -show-build "$binary" | awk '
    $1 == "cmd" { command = $2 }
    $1 == "minos" || (command == "LC_VERSION_MIN_MACOSX" && $1 == "version") { print $2 }
  ')"
  if [[ ! "$minimum" =~ ^[0-9]+[.][0-9]+([.][0-9]+)?$ ]] || ! awk -v actual="$minimum" -v limit="$MINIMUM_MACOS" '
    BEGIN {
      split(actual, have, ".")
      split(limit, supported, ".")
      for (part = 1; part <= 3; part++) {
        if (have[part] + 0 < supported[part] + 0) exit 0
        if (have[part] + 0 > supported[part] + 0) exit 1
      }
    }
  '; then
    echo "ERROR: ${binary##*/} declares minimum macOS ${minimum:-unknown}; this app supports macOS $MINIMUM_MACOS." >&2
    exit 1
  fi
done

ICON_KEY=""
if [ -f assets/icon.png ]; then   # optional: 1024x1024 PNG
  S=build/AppIcon.iconset; rm -rf "$S"; mkdir -p "$S"
  for sz in 16 32 128 256 512; do
    sips -z $sz $sz assets/icon.png --out "$S/icon_${sz}x${sz}.png" >/dev/null
    sips -z $((sz*2)) $((sz*2)) assets/icon.png --out "$S/icon_${sz}x${sz}@2x.png" >/dev/null
  done
  iconutil -c icns "$S" -o "$APP/Contents/Resources/AppIcon.icns"
  rm -rf "$S"
  ICON_KEY="<key>CFBundleIconFile</key><string>AppIcon</string>"
fi

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>ArchiveWiki</string>
  <key>CFBundleDisplayName</key><string>ArchiveWiki</string>
  <key>CFBundleIdentifier</key><string>app.archivewiki.desktop</string>
  <key>CFBundleExecutable</key><string>archivewiki</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$APP_VERSION</string>
  <key>CFBundleVersion</key><string>$BUILD_NUMBER</string>
  <key>ArchiveWikiSourceCommit</key><string>$SOURCE_COMMIT</string>
  <key>ArchiveWikiSourceDirty</key><$SOURCE_DIRTY/>
  <key>LSMinimumSystemVersion</key><string>$MINIMUM_MACOS</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
  $ICON_KEY
</dict></plist>
PLIST

codesign --force --sign - "$APP/Contents/Resources/php"   # sign the helper binary explicitly
codesign --force --sign - "$APP/Contents/Resources/auth-helper"
codesign --force --deep --sign - "$APP"
# Disk image with the app plus a shortcut to /Applications, so the user can drag-and-drop to install
STAGE="$(mktemp -d build/dmg.XXXXXXXX)"
DMG_STAGE="$(mktemp -d dist/.archivewiki-dmg.XXXXXXXX)"
trap 'rm -rf "$STAGE" "$DMG_STAGE"' EXIT
ditto "$APP" "$STAGE/ArchiveWiki.app"
ln -s /Applications "$STAGE/Applications"
hdiutil create -volname "ArchiveWiki" -srcfolder "$STAGE" -format UDZO "$DMG_STAGE/$DMG_NAME" >/dev/null
# The checksum names the versioned installer exactly, so it remains usable after download.
(cd "$DMG_STAGE" && shasum -a 256 "$DMG_NAME" > "$DMG_NAME.sha256")
# Replace output names only with freshly completed regular files. Do not
# truncate an existing sidecar or disk image (which may be a hard link).
mv -f "$DMG_STAGE/$DMG_NAME" "dist/$DMG_NAME"
mv -f "$DMG_STAGE/$DMG_NAME.sha256" "dist/$DMG_NAME.sha256"
# Preserve the legacy local filename without duplicating the disk image on disk.
rm -f "dist/ArchiveWiki.dmg"
ln "dist/$DMG_NAME" "dist/ArchiveWiki.dmg"
echo "Built: $APP"
echo "       dist/$DMG_NAME"
echo "       dist/$DMG_NAME.sha256"
echo "Version $APP_VERSION (build $BUILD_NUMBER)"
