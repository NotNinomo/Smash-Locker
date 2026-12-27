#!/bin/bash
# the engine from end to end on a fresh stand-in install, with a stand-in GameBanana. Prints ALL GOOD at the end.
. "$(dirname "${BASH_SOURCE[0]}")/env.sh"
(cd "$H" && cargo build -p locker-core 2>&1 | grep -E "^error" -A 12 | head -60)
python "$H/dev/devtree.py" "$LOCKER_REAL" "$LOCKER_GAME_ROOT" || exit 1
python "$H/dev/fixtures.py" "$LOCKER_GAME_ROOT/mods" "$LOCKER_TMP/fix" >/dev/null
python "$H/dev/mockgb.py" 5398 "$LOCKER_TMP/fix" > "$LOCKER_TMP/mock.log" 2>&1 & P=$!
LOCKER_GB=http://127.0.0.1:5398 timeout 100 "$TARGET/debug/e2e.exe" "$LOCKER_GAME_ROOT" "$LOCKER_TMP/fix" "$H/helper/arc_helper.py" 2>&1 | cut -c1-700
cat "$LOCKER_TMP/mock.log"; kill $P
