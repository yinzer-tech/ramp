#!/bin/sh
# Start Yinz. If that fails, open the handheld's own menu, or else switch off.
yinz=$(cd "$(dirname "$0")" && pwd)
card=$(dirname "$yinz")
logs="$card/Saves/Yinz"
mkdir -p "$logs"
[ -f "$logs/log.txt" ] && mv -f "$logs/log.txt" "$logs/log-before.txt"

# Run from memory, so that the program itself doesn't keep the card busy.
case $(uname -m) in aarch64) bits=arm64 ;; *) bits=arm32 ;; esac
cp "$yinz/$bits/yinz" /tmp/yinz-program && chmod +x /tmp/yinz-program
cd /
/tmp/yinz-program session "$card" > "$logs/log.txt" 2>&1

# Only here if it could not be kept running; log.txt says why. Stock's own start
# script would only come straight back to us, so go to its menu directly.
stock=/usr/miyoo/bin/MainUI
if [ -x "$stock" ]; then
	cd /usr/miyoo/bin && LD_LIBRARY_PATH=/usr/miyoo/lib:/usr/lib:/lib exec "$stock"
fi
if [ -x /customer/app/MainUI ]; then
	cd /customer/app && LD_LIBRARY_PATH=/customer/lib:/config/lib:/lib exec ./MainUI
fi
sync
poweroff
