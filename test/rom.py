"""Tiny games for the tests."""


def rom():
    """Writes to its save memory which buttons it has seen, over and over."""
    code = bytes([
        0x3E, 0x0A, 0xEA, 0x00, 0x00,  # switch the save memory on
        0xAF, 0xEA, 0x00, 0xA0, 0xEA, 0x01, 0xA0,  # nothing seen yet
        # 015C: buttons
        0x3E, 0x10, 0xE0, 0x00, 0xF0, 0x00, 0xF0, 0x00, 0x2F, 0xE6, 0x0F, 0x21, 0x00, 0xA0, 0xB6, 0x77,
        # directions
        0x3E, 0x20, 0xE0, 0x00, 0xF0, 0x00, 0xF0, 0x00, 0x2F, 0xE6, 0x0F, 0x21, 0x01, 0xA0, 0xB6, 0x77,
        0xC3, 0x5C, 0x01,
    ])
    rom = bytearray(0x8000)
    rom[0x100:0x104] = bytes([0x00, 0xC3, 0x50, 0x01])
    rom[0x134:0x138] = b"TEST"
    rom[0x147], rom[0x149] = 0x03, 0x02  # a cartridge with a battery and 8 KB
    rom[0x150:0x150 + len(code)] = code
    rom[0x14D] = -sum(b + 1 for b in rom[0x134:0x14D]) & 0xFF
    return bytes(rom)


def pocket_rom():
    """For the Neo Geo Pocket Color: fills the screen with red, and nothing else."""
    code = bytes([
        0xF1, 0xE0, 0x83, 0x02, 0x0F, 0x00,  # the first background colour is red
        0xF1, 0x18, 0x81, 0x00, 0x80,  # show it
        0x68, 0xFE,  # stay here
    ])
    rom = bytearray(b"\xFF" * 0x80000)
    rom[0:28] = b"COPYRIGHT BY SNK CORPORATION"
    rom[0x1C:0x24] = bytes([0x40, 0x00, 0x20, 0x00, 0, 0, 0, 0x10])  # starts at 0x40, in colour
    rom[0x24:0x40] = b"TEST".ljust(12) + bytes(16)
    rom[0x40:0x40 + len(code)] = code
    return bytes(rom)


def add_new_consoles(card):
    """One game for each console whose emulator came later. The zips are empty, as
    those games can't be made up: their emulators should load and say so."""
    import os, zipfile

    for file in ("NGP/Test.ngc", "NEOGEO/mslug.zip", "ARCADE/pacman.zip"):
        path = f"{card}/Roms/{file}"
        os.makedirs(os.path.dirname(path), exist_ok=True)
        if file.endswith(".zip"):
            zipfile.ZipFile(path, "w").close()
        else:
            open(path, "wb").write(pocket_rom())


def try_new_consoles(play, log, fail):
    """`play` starts a game, lets it run, leaves it, and may return the picture."""
    picture = play("NGP/Test.ngc")
    if "Content ran for a total of" not in log():
        fail("the Neo Geo Pocket game did not run")
    middle = (240 * 640 + 320) * 3
    if picture and not (picture[middle] > 200 and picture[middle + 1] < 60):
        fail(f"the Neo Geo Pocket game should be red, not {picture[middle:middle + 3].hex()}")
    for file, core, says in (("NEOGEO/mslug.zip", "fbalpha2012_neogeo", "NeoGeo BIOS missing"),
                             ("ARCADE/pacman.zip", "mame2003_plus", "Required files are missing")):
        play(file)
        if f"{core}_libretro.so" not in log() or says not in log():
            fail(f"{file} should be tried with {core}, which should say: {says}")
