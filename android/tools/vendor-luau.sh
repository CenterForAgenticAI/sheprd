#!/usr/bin/env bash
# Vendors the parts of Luau that :core-luau builds (no JIT, no type checker)
# into core-luau/src/main/cpp/luau. Pinned by version and checksum: bump both
# to update, then run the module's tests.
set -euo pipefail

version="0.745"
sha256="53c22773bace6cabbabaead576fbc08d11a0317fce11a3dbf9d027dda6849248"

target="$(cd "$(dirname "$0")/.." && pwd)/core-luau/src/main/cpp/luau"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

curl -fsSL "https://github.com/luau-lang/luau/archive/refs/tags/$version.tar.gz" -o "$work/luau.tgz"
echo "$sha256  $work/luau.tgz" | shasum -a 256 -c - >/dev/null
tar xzf "$work/luau.tgz" -C "$work"
source="$work/luau-$version"

rm -rf "$target"
mkdir -p "$target"
for part in Ast Bytecode Common Compiler VM; do
    cp -R "$source/$part" "$target/$part"
done
cp "$source/LICENSE.txt" "$source/lua_LICENSE.txt" "$target/"
echo "$version" > "$target/VERSION"
echo "Vendored Luau $version"
