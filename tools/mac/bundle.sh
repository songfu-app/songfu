#!/usr/bin/env bash
# Builds SongFu for macOS (universal: Apple Silicon and Intel) and packs it as a release (P20.4, D39):
#   dist/mac/SongFu.app                                  songfu, with quickrs-cli and quickrs-convert beside it in
#                                                        Contents/MacOS; the icon in Contents/Resources
#   dist/mac/SongFu-<ver>-macos-universal.zip            SongFu.app at the zip's root (the updater's asset name)
#   dist/mac/SongFu-<ver>-macos-universal.dmg            the same, to drag into Applications (skip: NO_DMG=1)
#   dist/mac/SHA256SUMS.txt                              `<sha256>  <file>` for the zip and the dmg
# Runs on a Mac (the GitHub macOS runner: .github/workflows/release-mac.yml) with Rust (rustup) and Xcode or its
# Command Line Tools. With SIGN_ID it is signed with that Developer ID (hardened runtime) and, with NOTARY_KEY,
# NOTARY_KEY_ID and NOTARY_ISSUER (an App Store Connect API key), notarised and stapled; without them it is signed
# ad hoc (`codesign -s -`): first open is right-click > Open.
# Based on the port that ran on the owner's Mac (2026-10-15, tools/package-mac.sh there).
#
#   tools/mac/bundle.sh                                     the public build (no `nux` feature)
#   FEATURES="qrs-app/nam qrs-app/nux qrs-cli/nux" tools/mac/bundle.sh  with the NUX MG-300 tile (private repo only)
set -euo pipefail
cd "$(dirname "$0")/../.."
root="$(pwd)"

export PATH="$HOME/.cargo/bin:$PATH"
export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-11.0}"

# signalsmith-stretch's bindgen needs libclang (the private repo's .cargo/config.toml names the Windows one; an
# environment variable wins over it)
find_libclang() {
    local dev
    dev="$(xcode-select -p 2>/dev/null || true)"
    for d in "${LIBCLANG_PATH:-}" \
        "$dev/Toolchains/XcodeDefault.xctoolchain/usr/lib" \
        "$dev/usr/lib" \
        /Library/Developer/CommandLineTools/usr/lib \
        "$(brew --prefix llvm 2>/dev/null || echo /nonexistent)/lib"; do
        if [ -n "$d" ] && [ -f "$d/libclang.dylib" ]; then
            echo "$d"
            return
        fi
    done
    echo "libclang.dylib not found: install Xcode or its Command Line Tools (xcode-select --install)" >&2
    exit 1
}
LIBCLANG_PATH="$(find_libclang)"
export LIBCLANG_PATH

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
[ -n "$version" ] || { echo "no version in Cargo.toml" >&2; exit 1; }
# NAM and TONE3000 are in the shared build (D179); FEATURES= (empty) builds without them
features="${FEATURES-qrs-app/nam}"
echo "SongFu $version for macOS (features: ${features:-none}, macOS $MACOSX_DEPLOYMENT_TARGET+)"

# both architectures, then one universal binary per program
targets=(aarch64-apple-darwin x86_64-apple-darwin)
bins=(songfu quickrs-cli quickrs-convert)
rustup target add "${targets[@]}" >/dev/null
for t in "${targets[@]}"; do
    cargo build --release --target "$t" -p qrs-app -p qrs-cli -p qrs-convert \
        --no-default-features ${features:+--features "$features"}
done
uni=target/universal-apple-darwin/release
mkdir -p "$uni"
for b in "${bins[@]}"; do
    lipo -create -output "$uni/$b" "target/${targets[0]}/release/$b" "target/${targets[1]}/release/$b"
    lipo -info "$uni/$b"
done

out=dist/mac
app="$out/SongFu.app"
rm -rf "$out"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
for b in "${bins[@]}"; do
    cp "$uni/$b" "$app/Contents/MacOS/$b"
done

# the icon: an iconset from the 1024 px png (sips + iconutil), else the committed .icns
icns="$app/Contents/Resources/SongFu.icns"
make_icns() {
    local set="$1/SongFu.iconset" s
    mkdir -p "$set"
    for s in 16 32 128 256 512; do
        sips -z $s $s assets/icons/songfu-icon.png --out "$set/icon_${s}x${s}.png" >/dev/null || return 1
        sips -z $((s * 2)) $((s * 2)) assets/icons/songfu-icon.png --out "$set/icon_${s}x${s}@2x.png" >/dev/null || return 1
    done
    iconutil -c icns "$set" -o "$icns"
}
tmp="$(mktemp -d)"
if make_icns "$tmp"; then
    echo "icon made from assets/icons/songfu-icon.png"
else
    cp assets/icons/songfu.icns "$icns"
fi
rm -rf "$tmp"

# run-time assets (the MG-300 pictures; fonts and icons are compiled in), only for a build that uses them
if [[ "$features" == *nux* ]] && [ -d assets/mg300 ]; then
    mkdir -p "$app/Contents/Resources/assets"
    cp -R assets/mg300 "$app/Contents/Resources/assets/"
fi

cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>SongFu</string>
  <key>CFBundleDisplayName</key><string>SongFu</string>
  <key>CFBundleIdentifier</key><string>app.songfu.SongFu</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleExecutable</key><string>songfu</string>
  <key>CFBundleIconFile</key><string>SongFu</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.music</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
  <key>NSMicrophoneUsageDescription</key><string>SongFu listens to your guitar (an audio interface, a Real Tone Cable or the microphone) to hear the notes you play.</string>
  <key>NSHumanReadableCopyright</key><string>SongFu, built on quickRS. MIT licence. Not affiliated with Ubisoft.</string>
</dict>
</plist>
EOF
plutil -lint "$app/Contents/Info.plist"
printf 'APPL????' > "$app/Contents/PkgInfo"

# the signature: the helpers first, then the bundle (so Gatekeeper and the microphone prompt see one app)
entitlements="$root/tools/mac/SongFu.entitlements"
sign() {
    if [ -n "${SIGN_ID:-}" ]; then
        codesign --force --sign "$SIGN_ID" --options runtime --timestamp --entitlements "$entitlements" "$1"
    else
        codesign --force --sign - --timestamp=none "$1"
    fi
}
for b in quickrs-cli quickrs-convert; do
    sign "$app/Contents/MacOS/$b"
done
sign "$app"
codesign --verify --deep --strict --verbose=2 "$app"

# notarisation: Apple checks the app, then its ticket is stapled on so it opens with no warning, even offline
notarize() {
    xcrun notarytool submit "$1" --key "$NOTARY_KEY" --key-id "$NOTARY_KEY_ID" --issuer "$NOTARY_ISSUER" \
        --wait --timeout 30m --output-format json | tee "$out/notary.json"
    echo
    grep -q '"status" *: *"Accepted"' "$out/notary.json" || {
        echo "notarisation not accepted; the log: xcrun notarytool log <id> with the same key" >&2
        exit 1
    }
    rm -f "$out/notary.json"
}
notarized=
if [ -n "${SIGN_ID:-}" ] && [ -n "${NOTARY_KEY:-}" ]; then
    (cd "$out" && ditto -c -k --keepParent SongFu.app notarize-app.zip)
    notarize "$out/notarize-app.zip"
    rm -f "$out/notarize-app.zip"
    xcrun stapler staple "$app"
    spctl --assess --type execute --verbose=2 "$app"
    notarized=1
fi

zip_name="SongFu-$version-macos-universal.zip"
dmg_name="SongFu-$version-macos-universal.dmg"
(cd "$out" && ditto -c -k --sequesterRsrc --keepParent SongFu.app "$zip_name")
sums=("$zip_name")
if [ -z "${NO_DMG:-}" ]; then
    stage="$(mktemp -d)"
    ditto "$app" "$stage/SongFu.app"
    ln -s /Applications "$stage/Applications"
    hdiutil create -volname "SongFu $version" -srcfolder "$stage" -ov -format UDZO "$out/$dmg_name" >/dev/null
    rm -rf "$stage"
    if [ -n "${SIGN_ID:-}" ]; then
        codesign --force --sign "$SIGN_ID" --timestamp "$out/$dmg_name"
    fi
    if [ -n "$notarized" ]; then
        notarize "$out/$dmg_name"
        xcrun stapler staple "$out/$dmg_name"
    fi
    sums+=("$dmg_name")
fi
(cd "$out" && shasum -a 256 "${sums[@]}" > SHA256SUMS.txt && cat SHA256SUMS.txt)
echo "built $root/$out"
