#!/bin/sh
# Pack build/ramp.zip: unzip it onto a FAT32 card. Run retroarch/build.sh first,
# for arm64 (the Flip) and arm32 (the Minis and the A30). For a release, give its tag:
#   ./build.sh 0.1.0-6
# Without one it is a trial, which any release counts as an update to.
set -eu
cd "$(dirname "$0")"
rm -rf build/zip build/ramp.zip
mkdir -p build/zip
cp -R card/ build/zip/
mkdir -p build/zip/Yinz/licences build/zip/Bios build/zip/Apps
for both in arm64:aarch64-unknown-linux-musl arm32:armv7-unknown-linux-musleabihf; do
	bits=${both%%:*} target=${both#*:}
	cargo build -q --release -p session --target "$target"
	mkdir -p "build/zip/Yinz/$bits/cores"
	cp "target/$target/release/yinz" "build/retroarch/$bits/retroarch" "build/zip/Yinz/$bits/"
	cp "build/retroarch/$bits/cores/"*_libretro.so "build/zip/Yinz/$bits/cores/"
done
# PPSSPP looks for its files in a folder of this name.
mkdir build/zip/Yinz/psp
cp -R build/retroarch/arm64/ppsspp build/zip/Yinz/psp/PPSSPP
echo "${1:-trial}" > build/zip/Yinz/version
cp LICENSE README.md retroarch/versions.txt build/zip/Yinz/
cp LICENSE-artwork assets/*-LICENSE.txt build/retroarch/arm64/licences/* build/zip/Yinz/licences/
for console in GB GBC GBA FC SFC MD MS GG PS NGP NEOGEO ARCADE N64 PSP; do mkdir -p "build/zip/Roms/$console/Imgs"; done
find build/zip -name .DS_Store -delete
(cd build/zip && zip -qrX ../ramp.zip .)
ls -lh build/ramp.zip
