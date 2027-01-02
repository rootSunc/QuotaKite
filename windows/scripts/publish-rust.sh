#!/bin/sh
# Stage just the two native programs and the same resources as the .NET app.
set -eu
cd "$(dirname "$0")/.."
version=$(tr -d '\r\n' < ../VERSION)
preview=$(tr -d '\r\n' < ../RUST_PREVIEW)
test "$preview" = "$version-rust.${preview##*.}"
numeric=$(echo "$version" | tr . ,)
dist=dist/rust
app="$dist/app"
rm -rf "$app"
mkdir -p "$app/ProviderIcons" "$app/claude-plugin/.claude-plugin" "$app/claude-plugin/hooks"
cp ../shared/ProviderIcons/*.png "$app/ProviderIcons/"
cp ../shared/opencode-switch.mjs "$app/"
cp ../shared/claude-plugin/.claude-plugin/*.json "$app/claude-plugin/.claude-plugin/"
cp ../shared/claude-plugin/hooks/hooks.json ../shared/claude-plugin/hooks/register.ts "$app/claude-plugin/hooks/"

# Use the Windows SDK on release runners. A GNU cross build can use a standalone
# resource compiler producing a COFF object instead of an MSVC .res file.
if [ -n "${RESINATOR:-}" ]; then
    target=x86_64-pc-windows-gnu
    CARGO_ENCODED_RUSTFLAGS=$(printf '%s\037%s' "--remap-path-prefix=$HOME=~" "--remap-path-prefix=$(cd .. && pwd)=.")
    export CARGO_ENCODED_RUSTFLAGS
else
    target=x86_64-pc-windows-msvc
    rc=$(command -v rc.exe || find "/c/Program Files (x86)/Windows Kits/10/bin" -ipath '*/x64/rc.exe' | sort -V | tail -1)
    test -f "$rc"
    CARGO_ENCODED_RUSTFLAGS=$(printf '%s\037%s\037%s' "-Ctarget-feature=+crt-static" \
        "--remap-path-prefix=$(cygpath -aw "$HOME")=~" "--remap-path-prefix=$(cygpath -aw ..)=.")
    export CARGO_ENCODED_RUSTFLAGS
fi
build_program() {
    crate=$1
    name=$2
    base="$dist/$crate-$preview"
    sed -e "s/@NUMERIC@/$numeric/g" -e "s/@VERSION@/$version/g" -e "s/@FILE@/$name/g" \
        -e "s/@PREVIEW@/$preview/g" Resources/QuotaKite.rc > "$base.rc"
    if [ "$target" = x86_64-pc-windows-msvc ]; then
        "$rc" -nologo -fo "$base.res" "$base.rc"
        resource=$(cygpath -aw "$base.res")
    else
        "$RESINATOR" -:no-preprocess -:target x86_64 -:output-format coff -fo "$base.obj" "$base.rc"
        resource="$PWD/$base.obj"
    fi
    cargo rustc --release --locked --target "$target" --target-dir ../target -p "$crate" --bin "$crate" \
        -- -C "link-arg=$resource"
    cp "../target/$target/release/$crate.exe" "$app/$name"
}
build_program qk-windows QuotaKite.exe
build_program qk-terminal QuotaKite.Terminal.exe
