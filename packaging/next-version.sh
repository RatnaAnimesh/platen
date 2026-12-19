#!/bin/sh
# The version to release next: the one in Cargo.toml, or if that is out already, the next after it.
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
if git rev-parse -q --verify "refs/tags/v$version" > /dev/null; then
    last=$(git tag --list "v${version%.*}.*" | sed 's/.*\.//' | sort -n | tail -1)
    version=${version%.*}.$((last + 1))
fi
echo "version=$version"
