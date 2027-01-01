#!/bin/sh
# Copyright (C) 2026 Yinzer Tech. GPL version 3 or later, like RetroArch.
# Build RetroArch and the cores into build/retroarch: arm64 for the Flip, arm32
# for the Minis and the A30.
#   retroarch/build.sh arm32         everything for the Minis
#   retroarch/build.sh arm64 mgba    only what is named
# Sources are kept in a Docker volume, so a second run only builds what changed.
set -eu
cd "$(dirname "$0")/.."
case ${1:-} in arm64 | arm32) bits=$1; shift ;; *) echo "usage: retroarch/build.sh arm64|arm32 [NAME...]"; exit 1 ;; esac
docker build -q -t "ramp-build-$bits" -f "retroarch/Dockerfile.$bits" retroarch >/dev/null
out="$PWD/build/retroarch/$bits"
mkdir -p "$out/cores" "$out/logs"
# Some are only for one of them, and say so at the end of their line.
names=${*:-$(awk -v bits="$bits" '!/^#/ && ($4 == "" || $4 == bits) { print $1 }' retroarch/versions.txt)}

build_one() {
	docker run --rm --cpus 5 -v "ramp-src-$bits:/src" -v "$out:/out" \
		-v "$PWD/retroarch:/recipe:ro" "ramp-build-$bits" sh "/recipe/build-one.sh" "$1" "$bits" \
		> "$out/logs/$1.log" 2>&1 && echo "built $1" || { echo "FAILED $1, see $out/logs/$1.log"; return 1; }
}

# Three at a time: enough to be quick without starving the computer.
failed=0
set -- $names
while [ $# -gt 0 ]; do
	pids=
	for _ in 1 2 3; do
		[ $# -gt 0 ] || break
		build_one "$1" & pids="$pids $!"
		shift
	done
	for pid in $pids; do wait "$pid" || failed=1; done
done
exit $failed
