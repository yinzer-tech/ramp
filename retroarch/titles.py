#!/usr/bin/env python3
# Copyright (C) 2026 Yinzer Tech. GPL version 3 or later, like RetroArch.
"""Real titles for games whose files have short names, such as mslug.zip, from
the source of the emulators that play them. Run it after changing their version
in versions.txt and building them:
  for list in neogeo arcade; do
    docker run --rm -v ramp-src-arm64:/src:ro -v "$PWD/retroarch:/recipe:ro" ramp-build-arm64 \\
      python3 /recipe/titles.py $list > assets/titles-$list.txt
  done
Each line is name=title. One without a title is not a game, but a BIOS."""

import io, re, sys, zipfile
import xml.etree.ElementTree as ET

titles = {}
if sys.argv[1] == "neogeo":
    source = open("/src/fbalpha2012_neogeo/src/burn/drv/neogeo/d_neogeo.cpp", encoding="latin-1").read()
    source = re.sub(r"/\*.*?\*/|//[^\n]*", "", source, flags=re.S)
    for body in re.findall(r"^struct BurnDriverD? \w+ = \{(.*?)^\};", source, re.S | re.M):
        name, title = re.match(r'\s*"(\w+)",.*?"[^"]*",\s*"((?:[^"\\]|\\.)*)"', body, re.S).groups()
        # Cartridge numbers, such as (NGM-001)(NGH-001), say nothing to a player.
        title = re.sub(r"\s*\((?:NG[MH]-[^)]*)\)", "", title.replace("\\0", "")).strip()
        # The console itself has no BIOS named before its year.
        titles[name] = "" if name in ("neogeo", "neocdz") else title
else:
    data = zipfile.ZipFile("/src/mame2003-plus-libretro/metadata/mame2003-plus-roms.zip")
    for game in ET.parse(io.BytesIO(data.read("mame2003-plus-roms.xml"))).getroot().iter("game"):
        titles[game.get("name")] = "" if game.get("runnable") == "no" else game.findtext("description").strip()
for name, title in sorted(titles.items()):
    print(f"{name}={title}")
