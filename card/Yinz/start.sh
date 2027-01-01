#!/bin/sh
# Start Yinz. If that fails, open the handheld's own menu, or else switch off.
yinz=$(cd "$(dirname "$0")" && pwd)
card=$(dirname "$yinz")
logs="$card/Saves/Yinz"
mkdir -p "$logs"
[ -f "$logs/log.txt" ] && mv -f "$logs/log.txt" "$logs/log-before.txt"

# After an update (crates/update): a version is `untried` until its first start and
# `trying` until it has shown that it works. Starting once more before that, or
# giving up, means it doesn't, so the one before it comes back.
go_back() {
	[ -f "$yinz/trying" ] && [ -f "$card/Yinz.old/start.sh" ] || return 0
	# Files copied by hand since then are not the update. It is empty if the power
	# went just after it got its name.
	[ ! -s "$yinz/trying" ] || [ "$(cat "$yinz/trying")" = "$(cat "$yinz/version")" ] || return 0
	cd / && rm -rf "$card/Yinz.bad"
	mv "$yinz" "$card/Yinz.bad" && sync && mv "$card/Yinz.old" "$yinz" && sync
	rm -rf "$card/Yinz.bad"
	echo "The update didn't start, so this is the version before it" > "$logs/update.txt"
	exec /bin/sh "$yinz/start.sh"
}
go_back
[ -f "$yinz/untried" ] && mv -f "$yinz/untried" "$yinz/trying" && sync

# Run from memory, so that the program itself doesn't keep the card busy.
case $(uname -m) in aarch64) bits=arm64 ;; *) bits=arm32 ;; esac
rm -f /tmp/yinz-program
cp "$yinz/$bits/yinz" /tmp/yinz-program && chmod +x /tmp/yinz-program
cd /
/tmp/yinz-program session "$card" > "$logs/log.txt" 2>&1
# 10 is how it asks for this, after putting an update on the card.
[ $? = 10 ] && exec /bin/sh "$yinz/start.sh"
go_back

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
