#!/bin/sh
# Makes dist/platen-VERSION-linux-ARCH.tar.gz.
set -eu
cd "$(dirname "$0")/.."
version=${PLATEN_VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)}
name="platen-$version-linux-$(uname -m)"
cargo build --locked --release --bin platen
rm -rf dist
mkdir -p "dist/$name"
cp target/release/platen packaging/platen.desktop packaging/platen.png packaging/install.sh LICENSE-MIT LICENSE-APACHE "dist/$name/"
python3 packaging/notices.py > "dist/$name/THIRD-PARTY.txt"
tar -C dist -czf "dist/$name.tar.gz" "$name"
