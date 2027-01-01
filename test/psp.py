"""Runs in the test container: a tiny PSP program through the real program and
RetroArch, with OpenGL ES in software on a pretend screen."""

import os

from pretend import CARD, fail, log, middle, play
from rom import psp_program

STATE = CARD + "/Saves/States/PSP/Test.state.auto"
OPTIONS = CARD + "/Saves/Yinz/cores/PPSSPP/PPSSPP.opt"


def files(folder):
    return sorted(os.path.join(at, name) for at, _, names in os.walk(CARD + folder) for name in names)


open(CARD + "/Roms/PSP/Test.pbp", "wb").write(psp_program())
ours = files("/Yinz")

play("PSP/Test.pbp")
if "Core system files missing" in log() or "Content ran for a total of" not in log():
    fail("the program did not run with the emulator's own files")
if not os.path.exists(STATE):
    fail("leaving should save the exact spot")
red, green, blue = middle(STATE + ".png")
if red < 200 or green > 60 or blue > 60:
    fail(f"the picture should be red, not {red, green, blue}")
options = open(OPTIONS).read()
if 'ppsspp_auto_frameskip = "enabled"' not in options or 'ppsspp_frameskip = "1"' not in options:
    fail(f"the settings for speed are not in use:\n{options}")

# What the player changes stays, and the game goes on from its spot.
open(OPTIONS, "w").write(options.replace('ppsspp_frameskip = "1"', 'ppsspp_frameskip = "2"'))
play("PSP/Test.pbp")
if 'ppsspp_frameskip = "2"' not in open(OPTIONS).read():
    fail("a changed setting was put back")
if "Loading state" not in log() and "state.auto" not in log():
    fail("it should have carried on from its spot")
if files("/Yinz") != ours or files("/Bios"):
    fail(f"it should only write in Saves: {sorted(set(files('/Yinz')) ^ set(ours))} {files('/Bios')}")

print("ok: PSP in software: picture, settings, carrying on")
