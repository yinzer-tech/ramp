#!/bin/sh
# Copyright (C) 2026 Yinzer Tech. GPL version 3 or later, like RetroArch.
# Runs inside the container: fetch one entry of versions.txt and build it.
set -eu
name=$1
bits=$2
read -r _ commit makefile _ <<EOF
$(grep "^$name " /recipe/versions.txt)
EOF
mkdir -p "/src/$name"
cd "/src/$name"
from=libretro parts=
# PPSSPP's own repository has the core too. Of its many parts, only these are needed.
[ "$name" = ppsspp ] && from=hrydgard parts="--recursive ffmpeg ext"
[ -d .git ] || { git init -q; git remote add origin "https://github.com/$from/$name"; }
if [ "$(git rev-parse -q --verify HEAD || true)" != "$commit" ]; then
	git fetch -q --depth 1 origin "$commit"
	git checkout -qf "$commit"
	git submodule update --init --depth 1 -q $parts || true
fi

strip=strip
if [ "$bits" = arm32 ]; then
	# The Minis' and A30's processor, and nothing needed from them but the C library.
	export CROSS_COMPILE=arm-linux-gnueabihf-
	strip=${CROSS_COMPILE}strip
	export CC="${CROSS_COMPILE}gcc" CXX="${CROSS_COMPILE}g++" AR="${CROSS_COMPILE}ar"
	cpu="-mcpu=cortex-a7 -mfpu=neon-vfpv4 -mfloat-abi=hard"
	export CFLAGS="$cpu -include /recipe/mini/older.h"
	# Some of a core is only compiled while linking, so that needs to know too.
	export CXXFLAGS="$CFLAGS" LDFLAGS="$cpu -static-libgcc -static-libstdc++"
fi

if [ "$name" = RetroArch ] && [ "$bits" = arm32 ]; then
	# Our own screen, sound and buttons, in place of three that no Miyoo has.
	cp /recipe/mini/screen.c gfx/drivers/omap_gfx.c
	cp /recipe/mini/sound.c audio/drivers/oss.c
	cp /recipe/mini/buttons.c input/drivers_joypad/parport_joypad.c
	./configure --host=arm-linux-gnueabihf --enable-omap --enable-oss --enable-parport --enable-neon --enable-floathard \
		--enable-rgui --enable-networking --enable-command --enable-builtinzlib --enable-7zip \
		--disable-sdl --disable-sdl2 --disable-x11 --disable-wayland --disable-kms --disable-egl --disable-vulkan \
		--disable-opengl --disable-opengles --disable-opengl1 --disable-opengl_core --disable-alsa --disable-tinyalsa \
		--disable-audioio --disable-udev --disable-pulse --disable-jack --disable-pipewire --disable-rsound \
		--disable-materialui --disable-xmb --disable-ozone --disable-freetype --disable-ffmpeg --disable-mpv \
		--disable-qt --disable-discord --disable-cheevos --disable-netplaydiscovery --disable-translate \
		--disable-microphone --disable-cdrom --disable-v4l2 --disable-libusb --disable-hid --disable-ssl
	# Named like this it would be the handheld's own, not the one built in.
	sed -i 's/LIBS += -lstdc++$/LIBS +=/' Makefile.common
	make -j5 LINK="$CXX $LDFLAGS"
	$strip -o /out/retroarch retroarch
elif [ "$name" = RetroArch ]; then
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
	# It asks for a version of OpenGL ES before SDL can hear it. Nintendo 64 needs
	# version 3, so ask again. The others keep the one that SDL chooses.
	sdl=gfx/drivers_context/sdl_gl_ctx.c
	git checkout -q "$sdl"
	sed -i 's/^static enum gfx_ctx_api sdl_api .*/&\nstatic unsigned sdl_major;/
		s/^   sdl_api = api;/&\n   sdl_major = major;/
		s/^      unsigned display .*video_monitor_index;/&\n      if (sdl_major == 3)\n         sdl_ctx_bind_api(data, sdl_api, 3, 0);/' "$sdl"
	[ "$(grep -c sdl_major "$sdl")" = 3 ]
	make -j5
	strip -o /out/retroarch retroarch
elif [ "$name" = mgba ]; then
	extra=
	[ "$bits" = arm32 ] && extra="-DCMAKE_SYSTEM_NAME=Linux -DCMAKE_SYSTEM_PROCESSOR=armv7l"
	cmake -S . -B out -DLIBMGBA_ONLY=ON -DBUILD_LIBRETRO=ON -DSKIP_LIBRARY=ON -DCMAKE_BUILD_TYPE=Release $extra
	cmake --build out -- -j5
	$strip -o /out/cores/mgba_libretro.so out/mgba_libretro.so
elif [ "$name" = ppsspp ]; then
	# It asks for version 2 of OpenGL ES, and uses 3 only if it gets it anyway. Ask for 3.
	git checkout -q libretro/LibretroGLContext.h
	sed -i 's/HW_CONTEXT_OPENGLES2/HW_CONTEXT_OPENGLES3/' libretro/LibretroGLContext.h
	cmake -S . -B out -DCMAKE_BUILD_TYPE=Release -DLIBRETRO=ON -DUSING_GLES2=ON -DUSING_EGL=OFF \
		-DUSE_DISCORD=OFF -DUSE_MINIUPNPC=OFF
	cmake --build out --target ppsspp_libretro -- -j5
	strip -o /out/cores/ppsspp_libretro.so "$(find out -name ppsspp_libretro.so)"
	# What it needs beside it: fonts, tables, and fixes for single games.
	rm -rf /out/ppsspp
	mkdir /out/ppsspp
	for file in compat.ini flash0 knownfuncs.ini lang langregion.ini ppge_atlas.meta ppge_atlas.zim shaders vfpu; do
		cp -R "assets/$file" /out/ppsspp/
	done
else
	cd "$(dirname "$makefile")"
	extra= platform=unix
	case $name in
	pcsx_rearmed) extra="DYNAREC=ari64" ;;
	# Draws with OpenGL ES 3, on the Flip's graphics chip.
	mupen64plus-libretro-nx) platform=arm64_cortex_a53_gles3 ;;
	# These come with settings for exactly the processor in the Minis.
	beetle-ngp-libretro | fbalpha2012_neogeo | mame2003-plus-libretro)
		[ "$bits" = arm32 ] && platform=classic_armv7_a7 ;;
	esac
	make -j5 -f "$(basename "$makefile")" platform=$platform $extra
	for so in *_libretro.so; do $strip -o "/out/cores/$so" "$so"; done
fi

# Their licences ask to be passed on with them.
mkdir -p /out/licences
cd "/src/$name"
for file in COPYING Copying LICENSE LICENSE.txt LICENSE.TXT license.txt LICENSE.md copyright src/license.txt; do
	if [ -f "$file" ]; then cp "$file" "/out/licences/$name.txt"; break; fi
done
[ -f "/out/licences/$name.txt" ]
