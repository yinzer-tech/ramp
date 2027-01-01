"""A pretend Miyoo A30. See handheld.py."""

import os, shutil, threading, time

import handheld
from handheld import *
from rom import add_new_consoles, try_new_consoles

handheld.SIDEWAYS = True
handheld.BUTTONS = "/dev/input/event3"
handheld.CHIP = "/usr/miyoo/lib/libasound.so.2"
POWER = "/dev/input/event0"
shutil.copytree("/usr/arm-linux-gnueabihf/lib", "/usr/miyoo/lib", symlinks=True)
os.symlink("/usr/miyoo/lib/ld-linux-armhf.so.3", "/lib/ld-linux-armhf.so.3")
library(handheld.CHIP, "-DSIDEWAYS")
os.makedirs("/dev/input", exist_ok=True)
open("/dev/fb0", "wb").write(bytes(SIZE * 3))
open("/dev/disp", "w").close()
for device in (handheld.BUTTONS, POWER):
    open(device, "w").close()
program("/usr/local/sbin/amixer", 'echo "$*" >> /tmp/mixer')
program("/usr/local/sbin/poweroff", "echo off > /tmp/off")
program("/usr/miyoo/bin/MainUI", "echo stock > /tmp/ended")
make_card()

# Started as stock does, where the menu can't open.
subprocess.run([CARD + "/.tmp_update/updater"], timeout=60)
log = read(CARD + "/Saves/Yinz/log.txt")
if "on a Miyoo A30\n" not in log or log.count("The menu ended by itself") != 3 or read("/tmp/ended") != "stock\n":
    fail("starting the card")

# The stick says where it is all the time, as on the real port.
os.mkfifo("/dev/ttyS0")
where = [128, 128]


def stick():
    port = os.open("/dev/ttyS0", os.O_RDWR | os.O_NONBLOCK)
    while True:
        try:
            os.write(port, bytes([0xFF, 0, 0, *where, 0xFE]))
        except BlockingIOError:
            pass
        time.sleep(0.02)


threading.Thread(target=stick, daemon=True).start()
# A Game Boy game has no use for a stick, unless it stands in for the d-pad.
open(CARD + "/Saves/Yinz/retroarch.cfg", "w").write('input_player1_analog_dpad_mode = "1"\n')
game = start("play", CARD, "GB/Test.gb")
if game.poll() is not None:
    fail("the game did not stay open")
for code in (57, 28):  # A, Start
    press(code)
where[1] = 60  # up
time.sleep(0.4)
where[1] = 128
time.sleep(0.3)
if not any(picture("a30-game")):
    fail("the screen is black")
before = len(read("/tmp/sound").splitlines())
time.sleep(1)
if len(read("/tmp/sound").splitlines()) - before < 5:
    fail("no sound")
if not os.path.exists("/tmp/recovered"):
    fail("the sound did not recover")
press(115, 0.1)  # volume up
wait_for("the volume", lambda: '"volume": 11' in read(CARD + "/Saves/Yinz/settings.json"))
wait_for("the mixer", lambda: "-q sset headphone volume 55%" in read("/tmp/mixer"))
time.sleep(0.7)
if picture("a30-message")[(470 * 640 + 630) * 3:][:3] != b"\x10\x10\x10":
    fail("no message at the bottom of the screen")
press(1, 1)  # hold Menu
time.sleep(1)
menu = picture("a30-menu")
if len(set(menu[i:i + 3] for i in range(0, len(menu), 3))) < 3:
    fail("the emulator's menu did not open")
press(1, 1)
check_saved(game)

# The consoles whose emulators came later.
seen = []


def quick(file):
    game = start("play", CARD, file)
    seen[:] = picture("a30-" + file.split("/")[0]),
    if game.poll() is None:
        press(1)
        try:
            game.wait(20)
        except subprocess.TimeoutExpired:
            fail("tapping Menu did not end " + file)
    return seen[0]


add_new_consoles(CARD)
try_new_consoles(quick, lambda: open(CARD + "/Saves/Yinz/retroarch.log", errors="replace").read(), fail)

# The power button is on a device of its own.
open(CARD + "/Saves/Yinz/playing", "w").write("GB/Test.gb")
game = start("session", CARD)
open(POWER, "ab").write(struct.pack("<iiHHi", 0, 0, 1, 116, 1))
wait_for("switching off", lambda: read("/tmp/off") == "off\n", 25)
os.killpg(game.pid, 9)
print("ok: starting, buttons, stick, picture, sound, volume, emulator menu, saving, new consoles, switching off")
