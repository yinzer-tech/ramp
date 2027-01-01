"""Runs in the test container: a tiny Nintendo 64 game through the real program and
RetroArch, with OpenGL ES 3 in software on a pretend screen."""

import os

from pretend import CARD, fail, log, middle, play
from rom import n64_rom

STATE = CARD + "/Saves/States/N64/Test.state.auto"
OPTIONS = CARD + "/Saves/Yinz/cores/Mupen64Plus-Next/Mupen64Plus-Next.opt"

open(CARD + "/Roms/N64/Test.z64", "wb").write(n64_rom())
play("N64/Test.z64")
if "Requesting OpenGLES3 context" not in log() or "Version: OpenGL ES 3" not in log():
    fail("it should draw with OpenGL ES 3")
if not os.path.exists(STATE):
    fail("leaving should save the exact spot")
red, green, blue = middle(STATE + ".png")
if red < 200 or green > 60 or blue > 60:
    fail(f"the picture should be red, not {red, green, blue}")
options = open(OPTIONS).read()
if '43screensize = "320x240"' not in options or 'ThreadedRenderer = "True"' not in options:
    fail(f"the settings for speed are not in use:\n{options}")

# What the player changes stays, and the game goes on from its spot.
open(OPTIONS, "w").write(options.replace('"320x240"', '"640x480"'))
play("N64/Test.z64")
if '43screensize = "640x480"' not in open(OPTIONS).read():
    fail("a changed setting was put back")
if "Loading state" not in log() and "state.auto" not in log():
    fail("it should have carried on from its spot")

print("ok: Nintendo 64 in software: picture, settings, carrying on")
