#!/bin/bash
# the real app on the stand-in install, with its window off to the side and a debugging port for shot.mjs.
# Needs `npm run dev` going in ui/ (a debug build loads the interface from there). app.sh [port]
. "$(dirname "${BASH_SOURCE[0]}")/env.sh"
export LOCKER_ASIDE=1
export WEBVIEW2_USER_DATA_FOLDER="$LOCKER_TMP/webview"   # (not the player's: two with different switches can't share one)
export WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=${1:-9333} --remote-allow-origins=* --disable-features=CalculateNativeWinOcclusion,msWebOOUI,msPdfOOUI,msSmartScreenProtection --disable-backgrounding-occluded-windows --disable-renderer-backgrounding"
exec "${LOCKER_BIN:-$TARGET/debug/locker.exe}"
