#!/bin/sh
# Pack build/ramp.zip: unzip it onto a FAT32 card. Run retroarch/build.sh first.
set -eu
cd "$(dirname "$0")"
target=aarch64-unknown-linux-musl
cargo build -q --release -p session --target "$target"
rm -rf build/zip build/ramp.zip
mkdir -p build/zip
cp -R card/ build/zip/
mkdir -p build/zip/Yinz/arm64/cores build/zip/Yinz/licences build/zip/Bios build/zip/Apps
cp "target/$target/release/yinz" build/retroarch/arm64/retroarch build/zip/Yinz/arm64/
cp build/retroarch/arm64/cores/*_libretro.so build/zip/Yinz/arm64/cores/
cp LICENSE README.md retroarch/versions.txt build/zip/Yinz/
cp LICENSE-artwork assets/*-LICENSE.txt build/retroarch/arm64/licences/* build/zip/Yinz/licences/
for console in GB GBC GBA FC SFC MD MS GG PS; do mkdir -p "build/zip/Roms/$console/Imgs"; done
find build/zip -name .DS_Store -delete
(cd build/zip && zip -qrX ../ramp.zip .)
ls -lh build/ramp.zip
