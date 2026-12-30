#!/bin/sh
# Runs inside the container: fetch one entry of versions.txt and build it.
set -eu
name=$1
read -r _ commit makefile <<EOF
$(grep "^$name " /recipe/versions.txt)
EOF
mkdir -p "/src/$name"
cd "/src/$name"
[ -d .git ] || { git init -q; git remote add origin "https://github.com/libretro/$name"; }
if [ "$(git rev-parse -q --verify HEAD || true)" != "$commit" ]; then
	git fetch -q --depth 1 origin "$commit"
	git checkout -qf "$commit"
	git submodule update --init --depth 1 -q || true
fi

if [ "$name" = RetroArch ]; then
	# SDL opens the screen, so no desktop, KMS or Vulkan code. Nothing that
	# goes online by itself, and no menus that need artwork.
	./configure --enable-sdl2 --enable-opengles --enable-alsa --enable-udev \
		--enable-rgui --enable-networking --enable-command --enable-zlib --enable-7zip \
		--disable-sdl --disable-x11 --disable-wayland --disable-kms --enable-egl --disable-vulkan \
		--disable-opengl1 --disable-opengl_core --disable-oss --disable-pulse --disable-jack --disable-pipewire \
		--disable-materialui --disable-xmb --disable-ozone --disable-freetype --disable-ffmpeg --disable-mpv \
		--disable-qt --disable-discord --disable-cheevos --disable-netplaydiscovery --disable-translate \
		--disable-microphone --disable-cdrom --disable-v4l2 --disable-libusb --disable-hid
	# configure wants EGL for OpenGL ES, but only SDL uses it, and SDL finds it
	# by itself. Without this RetroArch would need the library by name too.
	# The keyboard library is only wanted because Debian's SDL brings it along.
	sed -i '/HAVE_EGL/d; /HAVE_XKBCOMMON/d' config.h config.mk
	make -j5
	strip -o /out/retroarch retroarch
elif [ "$name" = mgba ]; then
	cmake -S . -B out -DLIBMGBA_ONLY=ON -DBUILD_LIBRETRO=ON -DSKIP_LIBRARY=ON -DCMAKE_BUILD_TYPE=Release
	cmake --build out -j5
	strip -o /out/cores/mgba_libretro.so out/mgba_libretro.so
else
	cd "$(dirname "$makefile")"
	extra=
	[ "$name" = pcsx_rearmed ] && extra="DYNAREC=ari64"
	make -j5 -f "$(basename "$makefile")" platform=unix $extra
	for so in *_libretro.so; do strip -o "/out/cores/$so" "$so"; done
fi

# Their licences ask to be passed on with them.
mkdir -p /out/licences
cd "/src/$name"
for file in COPYING Copying LICENSE LICENSE.txt license.txt LICENSE.md copyright; do
	if [ -f "$file" ]; then cp "$file" "/out/licences/$name.txt"; break; fi
done
[ -f "/out/licences/$name.txt" ]
