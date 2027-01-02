# Ramp

Our own firmware for Miyoo handhelds, written in Rust. It runs from the SD card on
top of Miyoo's own system and never writes to the device: take the card out and
the handheld is back to stock. On screen it is called **Yinz**.

For the Flip and Flip V2, Mini, Mini Plus, Mini Flip and A30.

It works on a Flip V2, Mini, Mini Plus and A30. The Mini Flip and Neo Geo games are not tried on a
real one yet.

## Install

You need a microSD card and a computer with a card reader. Use a spare card, and keep the one that
is in the handheld now: putting it back brings back what you had.

### 1. Format the card

This erases it. It must be FAT32, because the handhelds can't read exFAT.

- **Mac:** in Disk Utility, choose View, Show All Devices, and pick the card itself. Erase it
  as MS-DOS (FAT) with the scheme Master Boot Record.
- **Windows:** right-click the card, Format, FAT32. If FAT32 isn't offered, which is usual above 32 GB, use
  a free tool such as [Rufus](https://rufus.ie), set to Non bootable and FAT32.

### 2. Copy Yinz onto it

Download `ramp.zip` from the newest [release](https://github.com/yinzer-tech/ramp/releases). One
download fits every handheld.

- **Mac:** use Terminal, with the card's own name in place of CARD:

      unzip -o ~/Downloads/ramp.zip -d "/Volumes/CARD"

  Safari may have unpacked the download already. If there is a folder `ramp` instead of the zip:

      cp -R ~/Downloads/ramp/. "/Volumes/CARD"

- **Windows:** right-click `ramp.zip`, Extract All, and choose the card itself, not a folder on it.

**Don't miss the hidden folder.** `.tmp_update` starts Yinz on most of the handhelds, and Finder
doesn't show it, so it is easily left behind. Press Shift-Command-. (full stop) in Finder to see it.
The card itself should hold `.tmp_update`, `miyoo355`, `Yinz`, `Roms`, `Bios` and `Apps`.

### 3. Add games and start

Copy games into the folders in `Roms`, listed under [Games](#games). Eject the card, and with the
handheld switched off, put it in and switch on.

**Flip and Flip V2.** Put the card in the right slot and leave the left one empty. These are the only ones
with Nintendo 64, PSP and Bluetooth.

**Mini Plus and Mini Flip.** Nothing special. The Mini Flip is not tried on a real one yet.

**Mini.** It has no Wi-Fi, so games and new versions are always copied on a computer. Volume and
brightness are on other buttons: see [Buttons](#buttons).

**A30.** Nothing special.

### If the handheld's own menu opens instead

Almost always, `.tmp_update` is missing or everything went into a folder on the card. Do step 2
again. It doesn't touch games or saves.

### New versions

With Wi-Fi, use [Check for Updates](#updates). Without, do step 2 again with the new download. Games
and saves stay as they are.

### Removing it

Switch off and take the card out. Nothing was written to the handheld.

## Games

| Console | Folder in `Roms` | Files |
|---|---|---|
| Game Boy | `GB` | gb, zip, 7z |
| Game Boy Color | `GBC` | gbc, gb, zip, 7z |
| Game Boy Advance | `GBA` | gba, zip, 7z |
| NES | `FC` | nes, unf, unif, zip, 7z |
| Super Nintendo | `SFC` | sfc, smc, zip, 7z |
| Genesis | `MD` | md, gen, smd, bin, zip, 7z |
| Master System | `MS` | sms, zip, 7z |
| Game Gear | `GG` | gg, zip, 7z |
| PlayStation | `PS` | chd, pbp, cue, m3u |
| Neo Geo Pocket and Color | `NGP` | ngp, ngc, zip, 7z |
| Neo Geo | `NEOGEO` | zip, 7z |
| Arcade | `ARCADE` | zip |
| Nintendo 64, on the Flip and Flip V2 only | `N64` | z64, n64, v64, zip, 7z |
| PSP, on the Flip and Flip V2 only | `PSP` | iso, cso, chd, pbp |

Yinz comes with no games or BIOS files.

- **PlayStation** games run better with your own BIOS file in `Bios`.
- **Neo Geo** needs the console's BIOS, `neogeo.zip`, in `NEOGEO` beside the games. The games must be
  a set for Final Burn Alpha 2012. The largest may not fit in the memory of a Mini.
- **Arcade** games must be a set for MAME 2003-Plus. Sets for other versions of MAME, or for
  FBNeo, often don't start. Later ones are slow on the Minis and the A30.
- **Nintendo 64** is too much for the Minis and the A30, so it isn't shown there. L2 is the Z button, the
  right stick the C buttons. It starts with settings for speed; change them in RetroArch's own
  menu, under Core Options.
- **PSP** is for the Flip only too, and needs no BIOS. Lighter games should run well; the heaviest
  probably won't reach full speed. The picture is wide, so there are black bars above and below. It
  skips a picture now and then when a game is slow: that is under Core Options as well. Games are
  large, so copy them to the card on a computer rather than with Send Games. What they save is in
  `Saves/Games/PSP`.
- Keep the short names of Neo Geo and arcade files, such as `mslug.zip`: the emulators go by them.
  The menu shows the real titles.

If a game goes straight back to the menu, `Saves/Yinz/retroarch.log` says which files it missed.

## Buttons

| Press | Does |
|---|---|
| Volume keys | Volume |
| Menu + volume keys | Brightness |
| Power, or closing the lid | Sleep. Power again, or opening the lid, wakes it |
| Power, held 2 seconds | Save the game and switch off |
| Menu, in a game | Save and open the game switcher |
| Menu, held in a game | RetroArch's own menu |

The Mini has no volume keys that Yinz can read. There, Menu + left or right is the volume, and
Menu + up or down the brightness. Unplug the charger before switching a Mini off: with one
connected it may start again.

The Minis can't really sleep: the game stops and the screen goes off, but the battery keeps
draining slowly. After 30 minutes asleep they save the game and switch off, unless they are
charging.

Switched off during a game, or out of battery? The next start goes straight back to it.

## Wi-Fi and sending games

For all but the Mini, which has no Wi-Fi.

Turn Wi-Fi on and pick a network in Settings. It sets the clock, and lets you copy games
without taking the card out: open Apps, then Send Games, and follow the screen on a computer
or phone on the same Wi-Fi. It only ever adds games, box art and BIOS files, and only while
that screen is open.

Turn Wi-Fi off when you don't need it: that saves about a fifth of the battery on a Flip.

Passwords are kept readable in `Saves/Yinz/wifi.conf` on the card, because Ramp doesn't write
to the handheld itself. Anyone holding the card can read them. Networks that need WPA3, a user
name, or that hide their name are not supported.

## Bluetooth

For the Flip and Flip V2.

Turn it on in Settings, put the headphones or controller in pairing mode, and press A on it in
the list. From then on it connects by itself. X forgets it. Like Wi-Fi, it uses the battery, and
the two share one chip, whose power is cut only when both are off.

- **Headphones:** the volume keys change their volume. Where sound goes is chosen when a game
  starts, so if they connect or go away during one, press Menu, then A, to carry on with the sound in the
  right place. Sound arrives a little late, and can stutter while Wi-Fi is on.
- **Controllers:** while one is connected when a game starts, it plays instead of the Flip's own
  buttons, whose Menu, volume and power buttons still work. Whether a controller works at all
  depends on the Flip's own system.

What is paired is kept in `Saves/Yinz/bluetooth.conf` on the card. Anyone holding the card can read
the keys in it.

## Updates

For all but the Mini, which has no Wi-Fi. Settings, then Check for Updates, looks for a newer
[release](https://github.com/yinzer-tech/ramp/releases), shows what changed, and asks before it
downloads. Yinz never looks by itself. It needs about 400 MB free on the card, and a battery
above 20% or the charger.

Only the `Yinz` folder and the two files that start it are replaced. Games, saves, settings, BIOS
files and apps stay as they are. If the new version doesn't start, the one before it comes back.

Every download is checked against the checksum GitHub publishes for it. The secure connection
uses [rustls-rustcrypto](https://github.com/RustCrypto/rustls-rustcrypto), a young library that
nobody has audited yet. Names are looked up at 1.1.1.1 or 8.8.8.8.

## If something goes wrong

`Saves/Yinz/log.txt` and `Saves/Yinz/retroarch.log` say what
happened, and `Saves/Yinz/wifi.log` about Wi-Fi. `log.txt` also covers Bluetooth. If the menu fails three times in a row, the handheld's own menu opens if it
can be found, and otherwise the handheld switches off.

## Work on it

    cargo run -p preview                 the screens in a window (arrows, A, B, X)
    cargo run -p preview -- 752x560      the same at the larger screen size
    cargo run -p preview -- shots        draw the pictures in shots/ again
    retroarch/build.sh arm64             RetroArch and its cores for the Flip, in Docker (first time only)
    retroarch/build.sh arm32             the same for the Minis and the A30
    ./build.sh                           pack build/ramp.zip, as a trial
    ./build.sh 0.1.0-6                   pack it for the release with that tag
    test/run                             pack it and run every check

`crates/ui` holds the screens and draws them into memory; it knows nothing about
devices. `crates/preview` shows them on a computer. `crates/device` is the handheld's
screen, buttons, sound level, battery, Wi-Fi and Bluetooth, `crates/send` is the page for sending games,
`crates/update` fetches new versions and puts them on the card, and `crates/session` runs the menu and the games on it. `card/` is copied onto the card as it is. `assets/` holds the drawings
(`icons.txt`), which console and app uses which (`systems.txt`, `apps.txt`), the
colours (`palettes.json`), the fonts, and the titles of Neo Geo and arcade games
(`titles-*.txt`, made by `retroarch/titles.py`).

## On the card

    Roms/GB/Game.gb             games, one folder per console:
                                GB GBC GBA FC SFC MD MS GG PS NGP NEOGEO ARCADE N64 PSP
    Roms/GB/Imgs/Game.png       box art, .png or .jpg
    Apps/Name/launch.sh         an app; app.json beside it can hold "name" and "description"
    Bios/                       system files some consoles need
    Saves/Games, Saves/States   what games save, and where you left off
    Saves/Yinz/                 settings, networks, paired devices, recents, favorites and logs

## Licence and credits

Free to use and change, never to sell. The code is under the
[PolyForm Noncommercial License](LICENSE), the drawings under
[CC BY-NC-SA 4.0](LICENSE-artwork). Everything in `retroarch/` is different: it is built into
RetroArch or builds it, so it is under the
[GPL, version 3](https://www.gnu.org/licenses/gpl-3.0.html) or later, like RetroArch.

- **RetroArch** and its cores (Gambatte, mGBA, FCEUmm, Snes9x, Genesis Plus GX, PCSX
  ReARMed, Beetle NGP, Final Burn Alpha 2012 for Neo Geo, MAME 2003-Plus, Mupen64Plus-Next) are built from github.com/libretro, and
  PPSSPP, for PSP, from [github.com/hrydgard/ppsspp](https://github.com/hrydgard/ppsspp), at the versions in
  [versions.txt](retroarch/versions.txt). They are unchanged, except that PPSSPP
  asks for OpenGL ES 3 instead of 2, RetroArch for the Flip asks for the version a core wants,
  and RetroArch for the
  Minis and the A30 has our own drivers for their screen, sound and buttons, in `retroarch/mini`. Each keeps its own licence, in `Yinz/licences`
  on the card.
- **Inter**, Copyright 2020 The Inter Project Authors, SIL Open Font License 1.1.
- **Droid Sans Fallback**, Copyright Google Corporation, Apache License 2.0. It covers
  Japanese and Chinese, but not Korean.
- **The Wi-Fi driver** for the Mini Plus and Mini Flip, `card/Yinz/mini/8188fu.ko`, is Realtek's
  for the RTL8188FU, version 5.7.4.2, under the [GPL, version 2](assets/8188fu-LICENSE.txt). It is
  the ready-made copy from Allium, not built here. Realtek's source for that version is
  [published by Milk-V](https://github.com/milkv-duo/duo-buildroot-sdk/tree/5b1a8a0bd87bed8eec38b1670c790a4041c50155/osdrv/extdrv/wireless/realtek/rtl8188f).
- [Allium](https://github.com/goweiwen/Allium) (MIT) showed how the Minis' battery, volume and
  backlight work, and where the Mini Flip's sound goes.
- [MinUI](https://github.com/shauninman/MinUI) and
  [steward-fu](https://steward-fu.github.io/website/handheld/miyoo_a30_cpp_joystick.htm) showed how
  the A30's screen, sound and stick work. Ramp contains none of their code.
- [Onion](https://github.com/OnionUI/Onion) inspired the layout. Ramp contains none of its
  code or artwork.
