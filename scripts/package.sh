#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
version=$(awk -F '"' '/^version = "/ { print $2; exit }' Cargo.toml)
mkdir -p dist
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
cargo build --locked --release -p worms3d-client

case "$(uname -s)" in
  Darwin)
    app="$stage/Wormland.app"
    install -d "$app/Contents/MacOS" "$app/Contents/Resources"
    install -m 755 "$CARGO_TARGET_DIR/release/worms3d" "$app/Contents/MacOS/worms3d"
    install -m 644 assets/branding/Wormland.icns "$app/Contents/Resources/Wormland.icns"
    cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "https://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>dev.clashcloud.wormland</string>
<key>CFBundleName</key><string>Wormland</string>
<key>CFBundleExecutable</key><string>worms3d</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleIconFile</key><string>Wormland.icns</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleVersion</key><string>$version</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
    plutil -lint "$app/Contents/Info.plist"
    codesign --force --sign - "$app"
    ditto -c -k --keepParent "$app" "dist/Wormland-$version-macos-$(uname -m).zip.tmp"
    mv -f "dist/Wormland-$version-macos-$(uname -m).zip.tmp" "dist/Wormland-$version-macos-$(uname -m).zip"
    ditto "$app" dist/Wormland.app
    ;;
  Linux)
    arch=$(dpkg --print-architecture)
    install -Dm755 "$CARGO_TARGET_DIR/release/worms3d" "$stage/usr/bin/worms3d"
    install -Dm644 assets/branding/wormland.png "$stage/usr/share/icons/hicolor/256x256/apps/wormland.png"
    install -Dm644 deploy/wormland.desktop "$stage/usr/share/applications/wormland.desktop"
    mkdir -p "$stage/DEBIAN"
    metadata="$stage/dependency-metadata"
    mkdir -p "$metadata/debian"
    printf 'Source: wormland\n\nPackage: wormland\nArchitecture: any\n' > "$metadata/debian/control"
    depends=$(cd "$metadata" && dpkg-shlibdeps -O -e"$stage/usr/bin/worms3d" | sed -n 's/^shlibs:Depends=//p')
    rm -r "$metadata"
    cat > "$stage/DEBIAN/control" <<CONTROL
Package: wormland
Version: $version
Architecture: $arch
Maintainer: Wormland <info@clashcloud.dev>
Depends: ${depends:+$depends, }libvulkan1, libxkbcommon-x11-0, libxrandr2, libxi6, libxcursor1
Section: games
Priority: optional
Description: Wormland 3D multiplayer game
CONTROL
    dpkg-deb --root-owner-group --build "$stage" "dist/wormland_${version}_${arch}.deb"
    ;;
  *) echo "Use scripts/package.ps1 on Windows." >&2; exit 1 ;;
esac
