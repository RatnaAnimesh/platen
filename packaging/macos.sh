#!/bin/sh
# Makes dist/Platen-VERSION.dmg. TARGETS=aarch64-apple-darwin skips the Intel half.
set -eu
cd "$(dirname "$0")/.."
export MACOSX_DEPLOYMENT_TARGET=11.0
version=${PLATEN_VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)}
app=dist/dmg/Platen.app/Contents
rm -rf dist
mkdir -p "$app/MacOS" "$app/Resources"
halves=
for target in ${TARGETS:-aarch64-apple-darwin x86_64-apple-darwin}; do
    cargo build --locked --release --bin platen --target "$target"
    halves="$halves target/$target/release/platen"
done
lipo -create $halves -output "$app/MacOS/platen"
cp packaging/platen.icns LICENSE-MIT LICENSE-APACHE "$app/Resources/"
python3 packaging/notices.py > "$app/Resources/THIRD-PARTY.txt"
sed "s/VERSION/$version/" packaging/Info.plist > "$app/Info.plist"
# Not notarised, which takes a paid Apple account; this signature is what Apple silicon needs to run it at all.
codesign --force --sign - dist/dmg/Platen.app
ln -s /Applications dist/dmg/Applications
hdiutil create -quiet -volname Platen -srcfolder dist/dmg -format UDZO "dist/Platen-$version.dmg"
