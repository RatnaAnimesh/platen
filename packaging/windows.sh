#!/bin/sh
# Makes dist/platen-VERSION-windows-x86_64.zip. Run it in Git Bash.
set -eu
cd "$(dirname "$0")/.."
version=${PLATEN_VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)}
name="platen-$version-windows-x86_64"
# No separate runtime to install.
RUSTFLAGS="-C target-feature=+crt-static" cargo build --locked --release --bin platen
rm -rf dist
mkdir -p "dist/$name"
cp target/release/platen.exe LICENSE-MIT LICENSE-APACHE "dist/$name/"
python packaging/notices.py > "dist/$name/THIRD-PARTY.txt"
(cd dist && 7z a -bso0 "$name.zip" "$name")
