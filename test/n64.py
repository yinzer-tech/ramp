"""Runs in the test container: a tiny Nintendo 64 game through the real program and
RetroArch, with OpenGL ES 3 in software on a pretend screen."""

import os, shutil, struct, subprocess, sys, time, zlib

from gamepad import Pad
from rom import n64_rom

CARD = "/tmp/card"
LOG = CARD + "/Saves/Yinz/retroarch.log"
STATE = CARD + "/Saves/States/N64/Test.state.auto"
OPTIONS = CARD + "/Saves/Yinz/cores/Mupen64Plus-Next/Mupen64Plus-Next.opt"


def log():
    return open(LOG, errors="replace").read() if os.path.exists(LOG) else ""


def fail(why):
    sys.exit(f"{log()[-6000:]}\nFAILED: {why}")


def middle(path):
    """The colour in the middle of a PNG."""
    data = open(path, "rb").read()
    width, height, _, kind = struct.unpack(">IIBB", data[16:26])
    step = {2: 3, 6: 4}[kind]
    at, packed = 8, b""
    while at < len(data):
        size, name = struct.unpack(">I4s", data[at:at + 8])
        packed += data[at + 8:at + 8 + size] if name == b"IDAT" else b""
        at += size + 12
    raw, before = zlib.decompress(packed), bytearray(width * step)
    for y in range(height // 2):
        start = y * (width * step + 1)
        how, row = raw[start], bytearray(raw[start + 1:start + 1 + width * step])
        for x in range(len(row)):
            a, b = row[x - step] if x >= step else 0, before[x]
            c = before[x - step] if x >= step else 0
            near = min((abs(b - c), 0, a), (abs(a - c), 1, b), (abs(a + b - 2 * c), 2, c))[2]
            row[x] = row[x] + (0, a, b, (a + b) // 2, near)[how] & 255
        before = row
    return tuple(before[width // 2 * step:][:3])


def play(file, seconds=6):
    """Play it for a while, and leave with Menu."""
    game = subprocess.Popen([CARD + "/Yinz/arm64/yinz", "play", CARD, file])
    time.sleep(seconds)
    if game.poll() is not None:
        fail(f"{file} did not stay open")
    pad.press(1, 316)
    try:
        if game.wait(8):
            fail(f"{file} ended with an error")
    except subprocess.TimeoutExpired:
        fail(f"{file} did not end")


shutil.copytree("/zip", CARD)
open(CARD + "/Roms/N64/Test.z64", "wb").write(n64_rom())
# A desktop's screen in place of the Flip's. Everything else is as on a Flip.
programs = CARD + "/Yinz/arm64/"
os.rename(programs + "retroarch", programs + "real")
open(programs + "retroarch", "w").write(
    f'#!/bin/sh\nunset LD_LIBRARY_PATH\nexport SDL_VIDEODRIVER=x11 DISPLAY=:9\nexec {programs}real "$@"\n')
os.chmod(programs + "retroarch", 0o755)
config = CARD + "/Yinz/flip.cfg"
text = open(config).read()
# Nothing here gives a window the focus, without which RetroArch pauses.
open(config, "w").write(text.replace('audio_driver = "alsa"', 'audio_driver = "null"') + 'pause_nonactive = "false"\n')
subprocess.Popen(["Xvfb", ":9", "-screen", "0", "640x480x24"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
pad = Pad()
time.sleep(1)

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
