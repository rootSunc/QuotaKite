#!/bin/sh
# Install a previously built app. Tests can pass a disposable Applications directory.
set -eu
cd "$(dirname "$0")/.."
dest=${1:-/Applications}
target="$dest/QuotaKite.app"
if [ "$dest" = /Applications ] && pgrep -x QuotaKite >/dev/null; then
    echo "Quit QuotaKite before installing." >&2
    exit 1
fi
stage=$(mktemp -d "$dest/.quotakite.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
app="$stage/QuotaKite.app"
ditto "${2:-dist/QuotaKite.app}" "$app"
codesign --verify --deep --strict "$app"
# Swap whole bundles after verification. The old bundle leaves with the staging directory.
xcrun swift - "$app" "$target" "Contents/Info.plist" <<'SWIFT'
import Foundation
let args = CommandLine.arguments
let target = args[2]
func version(_ path: String) -> [Int] {
    let url = URL(fileURLWithPath: path).appendingPathComponent(args[3])
    guard let data = try? Data(contentsOf: url),
          let info = try? PropertyListSerialization.propertyList(from: data, format: nil) as? [String: Any],
          info["CFBundleIdentifier"] as? String == "local.quotakite",
          let release = info["CFBundleShortVersionString"] as? String,
          let build = info["CFBundleVersion"] as? String else {
        fputs("Unexpected app at \(path)\n", stderr)
        exit(1)
    }
    return [release, build].flatMap { value -> [Int] in
        let parts = value.components(separatedBy: ".")
        let numbers = parts.compactMap { Int($0) }
        guard numbers.count == parts.count, numbers.count <= 4 else { exit(1) }
        return numbers + Array(repeating: 0, count: 4 - numbers.count)
    }
}
let next = version(args[1])
var entry = stat()
let exists = lstat(target, &entry) == 0
if exists {
    guard (entry.st_mode & S_IFMT) == S_IFDIR, entry.st_uid == getuid(),
          !next.lexicographicallyPrecedes(version(target)) else {
        fputs("Unsafe destination or newer app at \(target)\n", stderr)
        exit(1)
    }
}
if renamex_np(args[1], target, UInt32(exists ? RENAME_SWAP : RENAME_EXCL)) != 0 {
    perror("Cannot replace app")
    exit(1)
}
SWIFT
