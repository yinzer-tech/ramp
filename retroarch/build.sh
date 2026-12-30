#!/bin/sh
# Build RetroArch and the cores for the 64-bit devices into build/retroarch/arm64.
#   retroarch/build.sh               everything
#   retroarch/build.sh mgba          only what is named
# Sources are kept in a Docker volume, so a second run only builds what changed.
set -eu
cd "$(dirname "$0")/.."
docker build -q -t ramp-build-arm64 -f retroarch/Dockerfile.arm64 retroarch >/dev/null
out="$PWD/build/retroarch/arm64"
mkdir -p "$out/cores" "$out/logs"
names=${*:-$(grep -v '^#' retroarch/versions.txt | cut -d' ' -f1)}

build_one() {
	docker run --rm --cpus 5 -v ramp-src-arm64:/src -v "$out:/out" \
		-v "$PWD/retroarch:/recipe:ro" ramp-build-arm64 sh /recipe/build-one.sh "$1" \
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
