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


def n64_rom():
    """For the Nintendo 64: has its graphics chip fill the picture with red, over
    and over. It stands where a real game has Nintendo's own starting code."""
    import struct

    words = []
    lui = lambda r, n: words.append(0x3C000000 | r << 16 | n)
    ori = lambda r, n: words.append(0x34000000 | r << 21 | r << 16 | n)
    sw = lambda r, at, base: words.append(0xAC000000 | base << 21 | r << 16 | at)
    lw = lambda r, at, base: words.append(0x8C000000 | base << 21 | r << 16 | at)

    def put(value, at, base):
        lui(8, value >> 16), ori(8, value & 0xFFFF), sw(8, at, base)

    lui(9, 0xA440)  # the picture: 320 by 240, 16 bits, at 1 MB
    for at, value in ((0x00, 0x302), (0x04, 0x100000), (0x08, 320), (0x0C, 2), (0x14, 0x03E52239), (0x18, 525),
                      (0x1C, 0xC15), (0x20, 0x0C150C15), (0x24, 0x006C02EC), (0x28, 0x002501FF),
                      (0x2C, 0x000E0204), (0x30, 0x200), (0x34, 0x400)):
        put(value, at, 9)
    lui(10, 0xA020)  # what the graphics chip is asked to do, at 2 MB
    commands = (0xE7000000, 0, 0xED000000, 0x005003C0, 0xEF300000, 0, 0xFF10013F, 0x00100000,
                0xF7000000, 0xF801F801, 0xF64FC3BC, 0, 0xE7000000, 0, 0xE9000000, 0)
    for n, value in enumerate(commands):
        put(value, n * 4, 10)
    lui(11, 0xA410)
    again = len(words)
    put(1, 0x0C, 11), put(0x200000, 0, 11), put(0x200000 + 4 * len(commands), 4, 11)
    # Wait for the bottom of the picture (not below line 400), then for the top.
    for branch in (0x15800000, 0x11800000):
        lw(12, 0x10, 9)
        words.append(0)
        words.append(0x2D8C0000 | 400)  # is the line below 400?
        words.append(branch | (-4 & 0xFFFF))
        words.append(0)
    words.append(0x10000000 | (again - len(words) - 1) & 0xFFFF)
    words.append(0)
    rom = bytearray(0x100000)
    rom[:16] = struct.pack(">4I", 0x80371240, 0xF, 0x80000400, 0)
    rom[0x20:0x34] = b"TEST".ljust(20)
    rom[0x3B:0x3F] = b"NTEE"
    rom[0x40:0x40 + 4 * len(words)] = struct.pack(f">{len(words)}I", *words)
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
