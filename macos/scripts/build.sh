#!/bin/sh
# scripts/build.sh      Build dist/QuotaKite.app for this Mac.
# scripts/build.sh dmg  Build a universal app and package dist/QuotaKite.dmg.
# scripts/build.sh dmg rust  Package the opt-in build under dist/rust.
# Set SIGN_IDENTITY for Developer ID signing. The default is ad hoc signing.
set -e
cd "$(dirname "$0")/.."
if [ "$1" = dmg ]; then archs="arm64 x86_64"; dmg=1; else archs=$(uname -m); dmg=; fi
# Build separately to avoid Xcode 16 language version errors on universal builds.
build_quota_kite() {
    swift build -c release --product QuotaKite --arch "$arch" --scratch-path ".build/$arch-release" \
        -Xswiftc -DQUOTAKITE_APP "$@"
}
dist=dist
if [ "$2" = rust ]; then
    dist=dist/rust
    preview=$(cat ../RUST_PREVIEW)
    test "$preview" = "$(cat ../VERSION)-rust.${preview##*.}"
    export MACOSX_DEPLOYMENT_TARGET=14.0
    CARGO_ENCODED_RUSTFLAGS=$(printf '%s\037%s' "--remap-path-prefix=$HOME=~" "--remap-path-prefix=$(cd .. && pwd)=.")
    export CARGO_ENCODED_RUSTFLAGS
fi
set --
for arch in $archs; do
    if [ "$dist" = dist/rust ]; then
        target="$arch-apple-darwin"
        if [ "$arch" = arm64 ]; then target=aarch64-apple-darwin; fi
        cargo build --locked --release --target "$target" --target-dir ../target -p qk-macos
        set -- "$@" "../target/$target/release/qk-macos"
    else
        build_quota_kite
        bin=$(build_quota_kite --show-bin-path)
        set -- "$@" "$bin/QuotaKite"
    fi
done
app=$dist/QuotaKite.app
resources="$app/Contents/Resources"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$resources/ProviderIcons" "$resources/claude-plugin"
lipo -create "$@" -output "$app/Contents/MacOS/QuotaKite"
strip -x "$app/Contents/MacOS/QuotaKite"
cp Resources/Info.plist "$app/Contents/"
for key in CFBundleShortVersionString CFBundleVersion; do plutil -replace $key -string "$(cat ../VERSION)" "$app/Contents/Info.plist"; done
if [ "$dist" = dist/rust ]; then
    plutil -insert QuotaKitePreview -string "$preview" "$app/Contents/Info.plist"
fi
# The app owns its resources, independent of SwiftPM's build directory and bundle layout.
cp Resources/AppIcon.icns "$resources/"
cp ../shared/opencode-switch.mjs "$resources/"
cp ../shared/ProviderIcons/*.png "$resources/ProviderIcons/"
cp -R ../shared/claude-plugin/.claude-plugin ../shared/claude-plugin/hooks "$resources/claude-plugin/"
rm -rf "$resources/claude-plugin/.claude-plugin/types"
if [ -n "$SIGN_IDENTITY" ]; then codesign --force --options runtime --timestamp --sign "$SIGN_IDENTITY" "$app"; else codesign --force --sign - "$app"; fi
echo "$app"
[ -n "$dmg" ] || exit 0

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
ditto "$app" "$stage/QuotaKite.app"
ln -s /Applications "$stage/Applications"
hdiutil create -quiet -volname QuotaKite -srcfolder "$stage" -format UDZO -ov "$dist/QuotaKite.dmg"
(cd "$dist" && shasum -a 256 QuotaKite.dmg | tee QuotaKite.dmg.sha256)
