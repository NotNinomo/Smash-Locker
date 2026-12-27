# where the dev scripts keep things; set these before running them to change it
H="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -W)"
export LOCKER_REAL="${LOCKER_REAL:-Z:/OpenSmash}"                     # the real install: only read
export LOCKER_GAME_ROOT="${LOCKER_DEV:-$LOCKER_REAL/mods/.locker/dev}" # the stand-in install the tests change
export LOCKER_TMP="${LOCKER_TMP:-$H/target/locker-dev}"
mkdir -p "$LOCKER_TMP"
export TMP="$LOCKER_TMP" TEMP="$LOCKER_TMP" TMPDIR="$LOCKER_TMP"
export npm_config_cache="$H/target/npm-cache"
TARGET="$(cd "$H" && cargo metadata --format-version 1 --no-deps 2>/dev/null | python -c "import json,sys; print(json.load(sys.stdin)['target_directory'].replace(chr(92),'/'))")"
