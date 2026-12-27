#!/bin/bash
# one file that runs anywhere: builds the interface, puts it in the app, and leaves dist/Smash Locker.exe
# (release.sh --build only builds, to try "$TARGET/release/locker.exe" first)
set -eo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/env.sh"
(cd "$H/ui" && npm run build)
(cd "$H" && cargo build --locked --release -p locker --features custom-protocol)
[ "$1" = --build ] && exit
mkdir -p "$H/dist"; cd "$H/dist"
# (Windows won't write over a program that's open, but lets it be renamed: the open one goes on until it's closed)
rm -f "Smash Locker (old "* 2>/dev/null || true
cp "$TARGET/release/locker.exe" "Smash Locker.new"
[ -e "Smash Locker.exe" ] && mv "Smash Locker.exe" "Smash Locker (old $$).exe"
mv "Smash Locker.new" "Smash Locker.exe"
rm -f "Smash Locker (old "* 2>/dev/null || true
ls -la
