#!/bin/sh
# Installs Platen for the current user. To remove it, delete these three files.
set -eu
cd "$(dirname "$0")"
install -Dm755 platen ~/.local/bin/platen
install -Dm644 platen.png ~/.local/share/icons/hicolor/256x256/apps/platen.png
install -Dm644 platen.desktop ~/.local/share/applications/platen.desktop
echo "Installed. Find Platen in your applications, or run: ~/.local/bin/platen"
