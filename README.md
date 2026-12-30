# Ramp

Our own firmware for Miyoo handhelds, written in Rust. It runs from the SD card on
top of Miyoo's own system and never writes to the device: take the card out and
the handheld is back to stock. On screen it is called **Yinz**.

For the Flip and Flip V2, Mini, Mini Plus, Mini Flip and A30.

**Being tested on the Flip V2.** Nothing has been confirmed on a real handheld yet, and the
other models don't start it yet.

## Put it on a card

1. Format a card as FAT32 (called MS-DOS (FAT) on a Mac). A Flip can't read exFAT.
2. Unpack onto it, with the card's own name in place of CARD. Use this command, not
   Finder, which hides one of the folders:

       unzip build/ramp.zip -d /Volumes/CARD

3. Copy games into `Roms`, eject the card, and switch the handheld on with it in.

In a game, tap Menu to save and go back, or hold it for RetroArch's own menu. PlayStation
games run better with your own BIOS file in `Bios`.

If something goes wrong, `Saves/Yinz/log.txt` and `Saves/Yinz/retroarch.log` say what
happened. If the menu fails three times in a row, the handheld's own menu opens if it
can be found, and otherwise the handheld switches off.

## Work on it

    cargo run -p preview                 the screens in a window (arrows, A, B, X)
    cargo run -p preview -- 752x560      the same at the larger screen size
    cargo run -p preview -- shots        draw the pictures in shots/ again
    retroarch/build.sh                   RetroArch and its cores, in Docker (first time only)
    ./build.sh                           pack build/ramp.zip
    test/run                             pack it and run every check

`crates/ui` holds the screens and draws them into memory; it knows nothing about
devices. `crates/preview` shows them on a computer. `crates/device` is the handheld's
screen, buttons, sound level and battery, and `crates/session` runs the menu and the games
on it. `card/` is copied onto the card as it is. `assets/` holds the drawings
(`icons.txt`), which console and app uses which (`systems.txt`, `apps.txt`), the
colours (`palettes.json`) and the fonts.

## On the card

    Roms/GB/Game.gb             games, one folder per console:
                                GB GBC GBA FC SFC MD MS GG PS
    Roms/GB/Imgs/Game.png       box art, .png or .jpg
    Apps/Name/launch.sh         an app; app.json beside it can hold "name" and "description"
    Bios/                       system files some consoles need
    Saves/Games, Saves/States   what games save, and where you left off
    Saves/Yinz/                 settings, recents, favorites and logs

## Licence and credits

Free to use and change, never to sell. The code is under the
[PolyForm Noncommercial License](LICENSE), the drawings under
[CC BY-NC-SA 4.0](LICENSE-artwork).

- **RetroArch** and its cores (Gambatte, mGBA, FCEUmm, Snes9x, Genesis Plus GX, PCSX
  ReARMed) are built unchanged from github.com/libretro, at the versions in
  [versions.txt](retroarch/versions.txt). Each keeps its own licence, in `Yinz/licences`
  on the card.
- **Inter**, Copyright 2020 The Inter Project Authors, SIL Open Font License 1.1.
- **Droid Sans Fallback**, Copyright Google Corporation, Apache License 2.0. It covers
  Japanese and Chinese, but not Korean.
- [Onion](https://github.com/OnionUI/Onion) inspired the layout. Ramp contains none of its
  code or artwork.
