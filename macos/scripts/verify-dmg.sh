#!/bin/sh
# Run on a clean Mac so SwiftPM cannot resolve resources in the original build tree.
set -eu
cd "$(dirname "$0")/.."
version=$(cat ../VERSION)
source_icons="$PWD/../shared/ProviderIcons"
app_icon="$PWD/Resources/AppIcon.icns"
if [ "${1:-}" = rust ]; then
    preview=$(cat ../RUST_PREVIEW)
    cd dist/rust
else
    cd dist
fi
shasum -a 256 -c QuotaKite.dmg.sha256
hdiutil verify QuotaKite.dmg

work=$(mktemp -d)
volume="$work/volume"
app="$work/QuotaKite.app"
cleanup() {
    if [ -d "$volume/QuotaKite.app" ]; then hdiutil detach "$volume"; fi
    rm -rf "$work"
}
trap cleanup EXIT
mkdir "$volume"
hdiutil attach -nobrowse -readonly -mountpoint "$volume" QuotaKite.dmg
test "$(readlink "$volume/Applications")" = /Applications
ditto "$volume/QuotaKite.app" "$app"
hdiutil detach "$volume"

# Exercise the installed copy after ejecting the installer.
cd "$work"
bin="$app/Contents/MacOS/QuotaKite"
codesign --verify --deep --strict "$app"
for arch in arm64 x86_64; do lipo -archs "$bin" | grep -qw "$arch"; done
for key in CFBundleShortVersionString CFBundleVersion; do
    test "$(plutil -extract "$key" raw "$app/Contents/Info.plist")" = "$version"
done
test "$(plutil -extract CFBundleIdentifier raw "$app/Contents/Info.plist")" = local.quotakite
if [ -n "${preview:-}" ]; then
    test "$(plutil -extract QuotaKitePreview raw "$app/Contents/Info.plist")" = "$preview"
    "$bin" --ui-test --demo
fi
for file in .claude-plugin/marketplace.json .claude-plugin/plugin.json hooks/hooks.json hooks/register.ts; do
    cmp "$source_icons/../claude-plugin/$file" "$app/Contents/Resources/claude-plugin/$file"
done
cmp "$app_icon" "$app/Contents/Resources/AppIcon.icns"
cmp "$source_icons/../opencode-switch.mjs" "$app/Contents/Resources/opencode-switch.mjs"
for icon in "$source_icons"/*.png; do
    cmp "$icon" "$app/Contents/Resources/ProviderIcons/$(basename "$icon")"
done

for language in en zh; do
    mkdir "$language"
    set -- --png "$language" --demo
    if [ "$language" = zh ]; then set -- "$@" --zh; fi
    env -i HOME="$HOME" PATH=/usr/bin:/bin "$bin" "$@"
    for theme in light dark; do
        for view in menubar menubar-update panel panel-expanded tokens tokens-hover settings-general settings-accounts settings-terminal settings-integrations; do
            test -s "$language/$view-$theme.png"
        done
        if cmp -s "$language/tokens-$theme.png" "$language/tokens-hover-$theme.png"; then
            echo "Missing hover change ($language, $theme)" >&2
            exit 1
        fi
    done
    echo "Verified bundled icons and both themes ($language)"
done
